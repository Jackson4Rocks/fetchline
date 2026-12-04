// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
//! Daemon transport: one JSON request per Unix-socket connection, with
//! on-demand start-up for commands that need the daemon.

use std::path::PathBuf;
use std::time::Duration;

use fetchline_core::ipc;
use serde_json::Value;

/// Socket path, resolved from the environment.
pub fn socket() -> Result<PathBuf, String> {
    Ok(ipc::socket_path(&ipc::data_dir()?))
}

/// Contact the daemon if it is already up. Never starts anything — used
/// by read-only views (the start-up screen) that must not spawn a
/// background process just to render a status line.
pub fn try_call(req: &Value) -> Option<Value> {
    let sock = socket().ok()?;
    ipc::call(&sock, req).ok()
}

/// Call the daemon, spawning it first when the socket is absent.
pub fn call(req: &Value) -> Result<Value, String> {
    let sock = socket()?;
    match ipc::call(&sock, req) {
        Ok(v) => Ok(v),
        Err(_) => {
            spawn_daemon()?;
            ipc::call(&sock, req)
        }
    }
}

fn spawn_daemon() -> Result<(), String> {
    // Prefer a daemon next to this binary (dev target/ + installs),
    // then ~/.local/bin.
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("fetchlined"));
        }
    }
    if let Ok(home) = ipc::home_dir() {
        candidates.push(home.join(".local").join("bin").join("fetchlined"));
    }
    let bin = candidates.into_iter().find(|p| p.is_file()).ok_or(
        "fetchlined not found next to fetchline or in ~/.local/bin",
    )?;
    std::process::Command::new(&bin)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", bin.display()))?;
    let sock = ipc::socket_path(&ipc::data_dir()?);
    for _ in 0..50 {
        if sock.exists() {
            // Give accept() a moment to come up.
            std::thread::sleep(Duration::from_millis(50));
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("fetchlined did not come up".into())
}

/// Unwrap `{ok:true}` responses; keep the daemon's own error text.
pub fn check(resp: Value) -> Result<Value, String> {
    if resp.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        Ok(resp)
    } else {
        Err(resp
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("daemon error")
            .to_string())
    }
}

/// Rows from `list`, or an error when the daemon refuses.
pub fn rows(req: &Value) -> Result<Vec<Value>, String> {
    let resp = check(call(req)?)?;
    Ok(resp["downloads"].as_array().cloned().unwrap_or_default())
}
