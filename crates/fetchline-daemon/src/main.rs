// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
//! fetchlined: queue daemon. Owns the SQLite store, runs up to
//! `MAX_ACTIVE` transfers, serves the Unix-socket JSON protocol.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fetchline_core::download::{CANCELLED, Control, Engine, PAUSED, state_path_for};
use fetchline_core::ipc::{self, MAX_MESSAGE};
use fetchline_core::library;
use fetchline_core::probe::domain_of;
use fetchline_core::store::{self, Store};

const MAX_ACTIVE: usize = 3;

/// Rolling throughput sample for one active transfer (bytes/sec, EMA).
#[derive(Clone, Copy)]
struct Speed {
    bytes: u64,
    at: Instant,
    bps: f64,
}

/// Settings the daemon understands. Anything else is rejected so a
/// misbehaving client cannot poison the settings table.
const SETTING_KEYS: &[&str] = &["download_dir", "connections", "speed_limit_bps"];

struct Daemon {
    db: PathBuf,
    controls: Mutex<HashMap<i64, Arc<Control>>>,
    shutdown: Mutex<bool>,
    speeds: Mutex<HashMap<i64, Speed>>,
    /// Process start, for the uptime shown on the About screen.
    started: Instant,
}

impl Daemon {
    fn store(&self) -> Result<Store, String> {
        Store::open(&self.db)
    }

    fn active_count(&self) -> usize {
        self.controls.lock().unwrap().len()
    }

    /// Persisted setting, `None` when unset or blank (blank = cleared).
    fn setting(&self, key: &str) -> Option<String> {
        self.store()
            .ok()
            .and_then(|s| s.setting_get(key).ok())
            .flatten()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    fn handle(&self, req: serde_json::Value) -> serde_json::Value {
        let action = req.get("action").and_then(|v| v.as_str()).unwrap_or("");
        match action {
            "add" => self.add(&req),
            "list" => self.list(&req),
            "status" => self.status(&req),
            "detail" => self.detail(&req),
            "probe" => self.probe(&req),
            "settings" => self.settings(),
            "set_setting" => self.set_setting(&req),
            "about" => self.about(),
            "pause" => self.pause(&req),
            "resume" => self.resume(&req),
            "cancel" => self.cancel(&req),
            "retry" => self.retry(&req),
            "remove" => self.remove(&req),
            "clear" => self.clear(),
            "shutdown" => {
                *self.shutdown.lock().unwrap() = true;
                ok()
            }
            _ => err("unknown action"),
        }
    }

    fn add(&self, req: &serde_json::Value) -> serde_json::Value {
        let url = match req.get("url").and_then(|v| v.as_str()) {
            Some(u) if u.starts_with("http://") || u.starts_with("https://") => u,
            _ => return err("url must start with http:// or https://"),
        };
        // Falls back to the persisted default when the client omits it.
        let connections = req
            .get("connections")
            .and_then(|v| v.as_u64())
            .or_else(|| self.setting("connections").and_then(|v| v.parse().ok()))
            .unwrap_or(8)
            .clamp(1, 16);
        let scheduled_at = req.get("scheduled_at").and_then(|v| v.as_i64());
        let sha256 = match req.get("sha256").and_then(|v| v.as_str()) {
            Some(s) if !s.is_empty() => match validate_sha256(s) {
                Ok(h) => Some(h),
                Err(e) => return err(&e),
            },
            _ => None,
        };
        let filename_override = req
            .get("filename")
            .and_then(|v| v.as_str())
            .and_then(library::sanitize_filename);
        let category = match req.get("category").and_then(|v| v.as_str()) {
            Some(c) if !c.is_empty() => match valid_category(c) {
                true => Some(c.to_string()),
                false => return err("unknown category"),
            },
            _ => None,
        };
        let store = match self.store() {
            Ok(s) => s,
            Err(e) => return err(&e),
        };
        match store.exists_live(url) {
            Ok(true) => return err("url is already queued or running"),
            Err(e) => return err(&e),
            _ => {}
        }
        // Probe for filename/total before queueing.
        let engine = match Engine::new() {
            Ok(e) => e,
            Err(e) => return err(&e),
        };
        let probe = match engine.probe(url) {
            Ok(p) => p,
            Err(e) => return err(&e),
        };
        let home = match ipc::home_dir() {
            Ok(h) => h,
            Err(e) => return err(&e),
        };
        let base = match req.get("dir").and_then(|v| v.as_str()) {
            Some(d) => {
                if !Path::new(d).is_absolute() {
                    return err("destination must be an absolute path");
                }
                PathBuf::from(d)
            }
            None => self
                .setting("download_dir")
                .map(PathBuf::from)
                .unwrap_or_else(|| library::download_base(&home)),
        };
        // Client-supplied names are untrusted; fall back to the header,
        // then the URL, then a fixed name.
        let filename = filename_override
            .or_else(|| library::sanitize_filename(&probe.filename))
            .or_else(|| library::sanitize_filename(&fetchline_core::probe::filename_from_url(url)))
            .unwrap_or_else(|| "download.bin".to_string());
        let output = match &category {
            Some(c) => library::resolve_in(&base.join(library::APP_DIR).join(c), &filename),
            None => library::resolve_output(&base, &filename),
        };
        if let Some(parent) = output.parent() {
            if std::fs::create_dir_all(parent).is_err() {
                return err("cannot create download directory");
            }
        }
        match store.add(
            url,
            &output.to_string_lossy(),
            &filename,
            connections,
            scheduled_at,
            sha256.as_deref(),
        ) {
            Ok(id) => serde_json::json!({"ok": true, "id": id}),
            Err(e) => err(&e),
        }
    }

    /// HEAD probe on demand: the CLI and the add dialog use this to show
    /// the real filename and size before anything is queued.
    fn probe(&self, req: &serde_json::Value) -> serde_json::Value {
        let url = match req.get("url").and_then(|v| v.as_str()) {
            Some(u) if u.starts_with("http://") || u.starts_with("https://") => u,
            _ => return err("url must start with http:// or https://"),
        };
        let engine = match Engine::new() {
            Ok(e) => e,
            Err(e) => return err(&e),
        };
        match engine.probe(url) {
            Ok(p) => serde_json::json!({
                "ok": true,
                "probe": {
                    "filename": p.filename,
                    "totalBytes": p.total_bytes,
                    "supportsRanges": p.supports_ranges,
                    "etag": p.etag,
                    "domain": domain_of(url),
                }
            }),
            Err(e) => err(&e),
        }
    }

    /// One transfer in full: row, per-segment progress from `state.json`.
    fn detail(&self, req: &serde_json::Value) -> serde_json::Value {
        let id = match req.get("id").and_then(|v| v.as_i64()) {
            Some(i) => i,
            None => return err("missing id"),
        };
        let row = match self.store().and_then(|s| s.get(id)) {
            Ok(Some(d)) => d,
            Ok(None) => return err("unknown download id"),
            Err(e) => return err(&e),
        };
        let sp = state_path_for(Path::new(&row.output));
        let mut segments = Vec::new();
        let mut has_state = false;
        if let Ok(raw) = std::fs::read_to_string(&sp) {
            if let Ok(st) = serde_json::from_str::<fetchline_core::state::DownloadState>(&raw) {
                has_state = true;
                segments = st
                    .segments
                    .iter()
                    .map(|s| {
                        serde_json::json!({
                            "index": s.index,
                            "start": s.start,
                            "end": s.end,
                            "total": s.end.saturating_sub(s.start) + 1,
                            "done": s.done,
                        })
                    })
                    .collect();
            }
        }
        serde_json::json!({
            "ok": true,
            "download": self.row_json(&row),
            "segments": segments,
            "hasState": has_state,
        })
    }

    fn settings(&self) -> serde_json::Value {
        let store = match self.store() {
            Ok(s) => s,
            Err(e) => return err(&e),
        };
        let get = |k: &str| store.setting_get(k).ok().flatten().filter(|v| !v.is_empty());
        serde_json::json!({
            "ok": true,
            "settings": {
                "downloadDir": get("download_dir"),
                "connections": get("connections").and_then(|v| v.parse::<u64>().ok()),
                "speedLimitBps": get("speed_limit_bps").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0),
            }
        })
    }

    fn about(&self) -> serde_json::Value {
        serde_json::json!({
            "ok": true,
            "app": "fetchline",
            "version": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        })
    }

    fn set_setting(&self, req: &serde_json::Value) -> serde_json::Value {
        let key = match req.get("key").and_then(|v| v.as_str()) {
            Some(k) if SETTING_KEYS.contains(&k) => k,
            _ => return err("unknown setting"),
        };
        let value = match req.get("value").and_then(|v| v.as_str()) {
            Some(v) => v.trim(),
            None => return err("missing value"),
        };
        match key {
            "download_dir" => {
                if !value.is_empty() && !Path::new(value).is_absolute() {
                    return err("download location must be an absolute path");
                }
            }
            "connections" => {
                if value
                    .parse::<u64>()
                    .map(|n| !(1..=16).contains(&n))
                    .unwrap_or(true)
                {
                    return err("connections must be between 1 and 16");
                }
            }
            "speed_limit_bps" => {
                if value.parse::<u64>().is_err() {
                    return err("speed limit must be bytes per second");
                }
            }
            _ => {}
        }
        match self.store().and_then(|s| s.setting_set(key, value)) {
            Ok(()) => ok(),
            Err(e) => err(&e),
        }
    }

    fn list(&self, req: &serde_json::Value) -> serde_json::Value {
        let status = req.get("status").and_then(|v| v.as_str());
        match self.store().and_then(|s| s.list(status)) {
            Ok(rows) => {
                let items: Vec<_> = rows.iter().map(|r| self.row_json(r)).collect();
                serde_json::json!({"ok": true, "downloads": items})
            }
            Err(e) => err(&e),
        }
    }

    fn status(&self, req: &serde_json::Value) -> serde_json::Value {
        let id = match req.get("id").and_then(|v| v.as_i64()) {
            Some(i) => i,
            None => return err("missing id"),
        };
        match self.store().and_then(|s| s.get(id)) {
            Ok(Some(d)) => serde_json::json!({"ok": true, "download": self.row_json(&d)}),
            Ok(None) => err("unknown download id"),
            Err(e) => err(&e),
        }
    }

    fn pause(&self, req: &serde_json::Value) -> serde_json::Value {
        let id = match req.get("id").and_then(|v| v.as_i64()) {
            Some(i) => i,
            None => return err("missing id"),
        };
        if let Some(ctrl) = self.controls.lock().unwrap().get(&id) {
            ctrl.pause();
            return serde_json::json!({"ok": true});
        }
        // Not running: mark a queued row paused directly.
        match self.store().and_then(|s| {
            let row = s.get(id)?;
            if row.map(|d| d.status.as_str() == store::QUEUED).unwrap_or(false) {
                s.set_status(id, store::PAUSED, None)?;
                Ok(true)
            } else {
                Ok(false)
            }
        }) {
            Ok(true) => serde_json::json!({"ok": true}),
            Ok(false) => err("download is not running or queued"),
            Err(e) => err(&e),
        }
    }

    fn resume(&self, req: &serde_json::Value) -> serde_json::Value {
        let id = match req.get("id").and_then(|v| v.as_i64()) {
            Some(i) => i,
            None => return err("missing id"),
        };
        match self.store().and_then(|s| {
            let row = s.get(id)?;
            match row.map(|d| d.status) {
                Some(st) if st == store::PAUSED => {
                    s.set_status(id, store::QUEUED, None)?;
                    Ok(true)
                }
                _ => Ok(false),
            }
        }) {
            Ok(true) => serde_json::json!({"ok": true}),
            Ok(false) => err("only paused downloads can resume (use retry for failed)"),
            Err(e) => err(&e),
        }
    }

    fn cancel(&self, req: &serde_json::Value) -> serde_json::Value {
        let id = match req.get("id").and_then(|v| v.as_i64()) {
            Some(i) => i,
            None => return err("missing id"),
        };
        if let Some(ctrl) = self.controls.lock().unwrap().get(&id) {
            ctrl.cancel();
            return serde_json::json!({"ok": true});
        }
        match self.store().and_then(|s| {
            let row = s.get(id)?;
            match row {
                Some(d) if d.status != store::COMPLETED => {
                    cleanup_files(&d.output);
                    s.set_status(id, store::CANCELLED, None)?;
                    Ok(true)
                }
                _ => Ok(false),
            }
        }) {
            Ok(true) => serde_json::json!({"ok": true}),
            Ok(false) => err("nothing to cancel"),
            Err(e) => err(&e),
        }
    }

    fn retry(&self, req: &serde_json::Value) -> serde_json::Value {
        let id = match req.get("id").and_then(|v| v.as_i64()) {
            Some(i) => i,
            None => return err("missing id"),
        };
        match self.store().and_then(|s| s.retry(id)) {
            Ok(true) => serde_json::json!({"ok": true}),
            Ok(false) => err("only failed or cancelled downloads can retry"),
            Err(e) => err(&e),
        }
    }

    fn remove(&self, req: &serde_json::Value) -> serde_json::Value {
        let id = match req.get("id").and_then(|v| v.as_i64()) {
            Some(i) => i,
            None => return err("missing id"),
        };
        if self.controls.lock().unwrap().contains_key(&id) {
            return err("download is running; cancel first");
        }
        let delete_files = req.get("delete_files").and_then(|v| v.as_bool()).unwrap_or(false);
        match self.store().and_then(|s| s.remove(id)) {
            Ok(Some(d)) => {
                if delete_files {
                    cleanup_files(&d.output);
                }
                serde_json::json!({"ok": true})
            }
            Ok(None) => err("unknown download id"),
            Err(e) => err(&e),
        }
    }

    fn clear(&self) -> serde_json::Value {
        match self.store().and_then(|s| s.clear_completed()) {
            Ok(n) => serde_json::json!({"ok": true, "removed": n}),
            Err(e) => err(&e),
        }
    }

    /// Spawn workers for due downloads and sync progress. Runs every tick.
    fn tick(daemon: &Arc<Daemon>) {
        // Progress: read each active transfer's state.json into the store.
        let ids: Vec<i64> = daemon.controls.lock().unwrap().keys().copied().collect();
        if let Ok(store) = daemon.store() {
            let mut speeds = daemon.speeds.lock().unwrap();
            for id in ids.iter().copied() {
                if let Ok(Some(row)) = store.get(id) {
                    let sp = state_path_for(Path::new(&row.output));
                    if let Ok(raw) = std::fs::read_to_string(&sp) {
                        if let Ok(st) = serde_json::from_str::<fetchline_core::state::DownloadState>(&raw) {
                            let done: u64 = st.segments.iter().map(|s| s.done).sum();
                            let _ = store.set_progress(id, done, st.total_bytes);
                            record_speed(&mut speeds, id, done);
                        }
                    }
                }
            }
            // Finished transfers have no throughput.
            speeds.retain(|id, _| ids.contains(id));
        }
        // Schedule: fill free worker slots with due rows.
        while daemon.active_count() < MAX_ACTIVE {
            let next = daemon.store().and_then(|s| Ok(s.due()?.into_iter().next()));
            match next {
                Ok(Some(row)) => {
                    if daemon.store().and_then(|s| s.set_status(row.id, store::ACTIVE, None)).is_err() {
                        break;
                    }
                    let ctrl = Arc::new(Control::new());
                    daemon.controls.lock().unwrap().insert(row.id, ctrl.clone());
                    let daemon = daemon.clone();
                    std::thread::spawn(move || worker(&daemon, row.id, ctrl));
                }
                _ => break,
            }
        }
    }
}

fn worker(daemon: &Arc<Daemon>, id: i64, ctrl: Arc<Control>) {
    let result = run_transfer(daemon, id, &ctrl);
    daemon.controls.lock().unwrap().remove(&id);
    let Ok(store) = daemon.store() else { return };
    match result {
        Ok(()) => {
            let _ = store.set_status(id, store::COMPLETED, None);
        }
        Err(e) if e == PAUSED => {
            let _ = store.set_status(id, store::PAUSED, None);
        }
        Err(e) if e == CANCELLED => {
            if let Ok(Some(row)) = store.get(id) {
                cleanup_files(&row.output);
            }
            let _ = store.set_status(id, store::CANCELLED, None);
        }
        Err(e) => {
            let _ = store.set_status(id, store::FAILED, Some(&e));
        }
    }
}

fn run_transfer(daemon: &Arc<Daemon>, id: i64, ctrl: &Arc<Control>) -> Result<(), String> {
    let store = daemon.store()?;
    let row = store.get(id)?.ok_or("download vanished")?;
    let output = PathBuf::from(&row.output);
    let limit: u64 = store
        .setting_get("speed_limit_bps")
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut engine = Engine::with_speed_limit(limit)?;
    engine.with_control(ctrl.clone());
    let sp = state_path_for(&output);
    let sha = row.sha256.as_deref();
    if sp.exists() {
        engine.resume(&sp, sha)?;
    } else {
        engine.download(&row.url, &output, row.connections, sha)?;
    }
    // Final progress sync so completed rows show full totals.
    if let Ok(meta) = std::fs::metadata(&output) {
        let _ = store.set_progress(id, meta.len(), Some(meta.len()));
    }
    Ok(())
}

fn cleanup_files(output: &str) {
    let out = Path::new(output);
    let _ = std::fs::remove_file(out);
    let _ = std::fs::remove_file(state_path_for(out));
}

impl Daemon {
    /// Row as the wire sees it: state, progress, live throughput and the
    /// two fields clients derive for display (source host, category).
    fn row_json(&self, d: &store::Download) -> serde_json::Value {
        let bps = self
            .speeds
            .lock()
            .unwrap()
            .get(&d.id)
            .map(|s| s.bps)
            .unwrap_or(0.0);
        serde_json::json!({
            "id": d.id,
            "url": d.url,
            "output": d.output,
            "filename": d.filename,
            "status": d.status,
            "totalBytes": d.total_bytes,
            "downloadedBytes": d.downloaded_bytes,
            "connections": d.connections,
            "error": d.error,
            "scheduledAt": d.scheduled_at,
            "speedBps": bps,
            "domain": domain_of(&d.url),
            "category": library::category_for(&d.filename),
            "sha256": d.sha256,
        })
    }
}

/// Exponential-ish smoothing of observed throughput. Called from the
/// scheduler tick with the current transferred byte count.
fn record_speed(map: &mut HashMap<i64, Speed>, id: i64, done: u64) {
    let now = Instant::now();
    match map.get_mut(&id) {
        Some(s) => {
            let dt = now.duration_since(s.at).as_secs_f64();
            if dt >= 0.2 {
                let inst = done.saturating_sub(s.bytes) as f64 / dt;
                s.bps = if s.bps <= 0.0 { inst } else { s.bps * 0.6 + inst * 0.4 };
                s.bytes = done;
                s.at = now;
            }
        }
        None => {
            map.insert(id, Speed { bytes: done, at: now, bps: 0.0 });
        }
    }
}

/// Categories accepted from a client; mirrors `library::category_for`.
fn valid_category(name: &str) -> bool {
    matches!(
        name,
        "Video" | "Music" | "Images" | "Documents" | "Applications" | "Archives" | "ISO" | "Other"
    )
}

fn validate_sha256(value: &str) -> Result<String, String> {
    let v = value.trim().to_ascii_lowercase();
    if v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(v)
    } else {
        Err("sha256 must be 64 hex characters".into())
    }
}

fn ok() -> serde_json::Value {
    serde_json::json!({"ok": true})
}

fn err(msg: &str) -> serde_json::Value {
    serde_json::json!({"ok": false, "error": msg})
}

fn main() {
    if let Err(e) = run() {
        eprintln!("fetchlined: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let data_dir = ipc::data_dir()?;
    std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
    // Touch the store early so a corrupt DB fails fast, not mid-transfer.
    Store::open(&ipc::db_path(&data_dir))?;
    let sock = ipc::socket_path(&data_dir);
    if sock.exists() {
        std::fs::remove_file(&sock).map_err(|e| e.to_string())?;
    }
    let listener = UnixListener::bind(&sock).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    // Non-blocking accept so the scheduler tick runs without connections.
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;

    let daemon = Arc::new(Daemon {
        db: ipc::db_path(&data_dir),
        controls: Mutex::new(HashMap::new()),
        shutdown: Mutex::new(false),
        speeds: Mutex::new(HashMap::new()),
        started: Instant::now(),
    });

    loop {
        if *daemon.shutdown.lock().unwrap() {
            break;
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let daemon = daemon.clone();
                std::thread::spawn(move || {
                    let reply = read_request(&mut stream)
                        .map(|req| daemon.handle(req))
                        .unwrap_or_else(|e| err(&e));
                    if let Ok(bytes) = serde_json::to_vec(&reply) {
                        let _ = stream.write_all(&bytes);
                    }
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => eprintln!("fetchlined: accept: {e}"),
        }
        Daemon::tick(&daemon);
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = std::fs::remove_file(&sock);
    Ok(())
}

fn read_request(stream: &mut std::os::unix::net::UnixStream) -> Result<serde_json::Value, String> {
    let mut buf = Vec::new();
    stream
        .take(MAX_MESSAGE + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > MAX_MESSAGE {
        return Err("request too large".into());
    }
    serde_json::from_slice(&buf).map_err(|e| e.to_string())
}
