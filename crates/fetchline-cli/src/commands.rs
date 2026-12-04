// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
//! Command implementations. Every view shares one vocabulary: two-space
//! gutter, accent headings, muted labels, colour-coded status text.

use std::io::Write;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::render::{
    bar, eta, fit, human, pad, pad_left, percent, rate, rule, truncate, visible_len,
};
use crate::theme::{s, width, Tone};
use crate::client;

/// Progress columns: bar, then a right-aligned percentage.
const COL_PCT_EXTRA: usize = 7; // " " + "100.0%"
const COL_ID: usize = 2;
const COL_SPEED: usize = 12;
const COL_STATUS: usize = 11;
const GAP: usize = 2;
const GUTTER: usize = 2;

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

fn status_tone(status: &str) -> Tone {
    match status {
        "active" => Tone::Accent,
        "completed" => Tone::Ok,
        "failed" => Tone::Err,
        "paused" => Tone::Warn,
        "cancelled" => Tone::Muted,
        "queued" => Tone::Soft,
        _ => Tone::Muted,
    }
}

fn label_for(status_filter: Option<&str>) -> &'static str {
    match status_filter.unwrap_or("") {
        "active" => "ACTIVE TRANSFERS",
        "queued" => "QUEUED TRANSFERS",
        "paused" => "PAUSED TRANSFERS",
        "completed" => "COMPLETED TRANSFERS",
        "failed" => "FAILED TRANSFERS",
        "cancelled" => "CANCELLED TRANSFERS",
        _ => "DOWNLOADS",
    }
}

fn num(value: &Value) -> i64 {
    value.as_i64().unwrap_or(-1)
}

fn status_of(row: &Value) -> String {
    row["status"].as_str().unwrap_or("?").to_string()
}

fn total_of(row: &Value) -> Option<u64> {
    row["totalBytes"].as_u64()
}

fn done_of(row: &Value) -> u64 {
    row["downloadedBytes"].as_u64().unwrap_or(0)
}

fn speed_of(row: &Value) -> f64 {
    row["speedBps"].as_f64().unwrap_or(0.0)
}

fn eta_of(row: &Value) -> String {
    let done = done_of(row);
    match (total_of(row), speed_of(row)) {
        (Some(total), speed) if speed >= 1.0 && total > done => {
            eta((total - done) as f64 / speed)
        }
        _ => "—".into(),
    }
}

/// `~`-shortened absolute path, so destinations stay readable.
fn shorten(path: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() && path.starts_with(&home) {
            return format!("~{}", &path[home.len()..]);
        }
    }
    path.to_string()
}

/// Success line: accent tick, then the message.
fn say_ok(message: &str) {
    let st = s();
    println!("  {}  {}", st.tone(Tone::Ok, "✓"), st.text(message));
}

fn say_err(message: &str) {
    let st = s();
    println!("  {}  {}", st.tone(Tone::Err, "✗"), st.muted(message));
}

/// `Label ········ DONE  41ms`
fn step(label: &str, dots_to: usize, done: &str, elapsed: Option<Duration>) {
    let st = s();
    let label_len = visible_len(label);
    let dots = dots_to.saturating_sub(label_len);
    let dot_text: String = ".".repeat(dots);
    let timing = match elapsed {
        Some(d) => st.muted(&format!("{:>4}ms", d.as_millis().min(9999))),
        None => st.muted("    "),
    };
    println!(
        "  {} {} {} {}",
        st.text(label),
        st.dim(&dot_text),
        st.tone(Tone::Ok, done),
        timing
    );
}

// ---------------------------------------------------------------------------
// fetchline list [--status S] [--watch]
// ---------------------------------------------------------------------------

pub fn cmd_list(args: &[String]) -> Result<(), String> {
    let mut status: Option<String> = None;
    let mut watch = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--status" | "-s" => {
                i += 1;
                status = Some(
                    args.get(i)
                        .ok_or_else(|| "--status needs a value".to_string())?
                        .clone(),
                );
            }
            "--watch" | "-w" => watch = true,
            other => return Err(format!("list: unknown option {other}")),
        }
        i += 1;
    }

    let fetch = |status: &Option<String>| -> Result<Vec<Value>, String> {
        let mut req = serde_json::json!({"action": "list"});
        if let Some(s) = status {
            req["status"] = s.as_str().into();
        }
        client::rows(&req)
    };

    if watch && s().interactive {
        let mut printed = 0usize;
        loop {
            let rows = fetch(&status)?;
            let lines = frame(&rows, status.as_deref());
            if printed > 0 {
                // Rewind and repaint in place — no scrolling flood.
                print!("\x1b[{printed}A");
            }
            for line in &lines {
                print!("\x1b[2K{line}\n");
            }
            let _ = std::io::stdout().flush();
            printed = lines.len();
            std::thread::sleep(Duration::from_millis(600));
        }
    }

    let rows = fetch(&status)?;
    for line in frame(&rows, status.as_deref()) {
        // Redirected output keeps no trailing padding.
        println!("{}", line.trim_end());
    }
    Ok(())
}

/// One static frame: heading, aligned table, totals.
fn frame(rows: &[Value], status: Option<&str>) -> Vec<String> {
    let st = s();
    let w = width();
    let mut out = Vec::new();

    let active = rows
        .iter()
        .filter(|r| status_of(r) == "active")
        .count();
    let right = if rows.is_empty() {
        "0 items".to_string()
    } else {
        let mut text = format!("{} item{}", rows.len(), if rows.len() == 1 { "" } else { "s" });
        if active > 0 {
            text.push_str(&format!(" · {active} active"));
        }
        text
    };
    out.push(String::new());
    out.push(crate::banner::section(label_for(status), Some(&right)));
    out.push(String::new());

    if rows.is_empty() {
        let empty = match status {
            Some(s) => format!("No {s} downloads."),
            None => "No downloads here.".to_string(),
        };
        out.push(format!("  {}", st.muted(&empty)));
        if status.is_none() {
            out.push(format!(
                "  {}",
                st.dim("queue one with: fetchline add https://example.com/file.iso")
            ));
        }
        return out;
    }

    // Column budget, degrading with terminal width.
    let bar_w = if w >= 92 {
        12
    } else if w >= 76 {
        8
    } else {
        6
    };
    let show_speed = w >= 78;
    let show_status = w >= 62;
    let mut used = GUTTER + COL_ID + GAP + bar_w + COL_PCT_EXTRA + GAP;
    if show_speed {
        used += COL_SPEED + GAP;
    }
    if show_status {
        used += COL_STATUS + GAP;
    }
    let name_w = w.saturating_sub(used).max(10);

    // Each cell is painted first, then padded, so trailing whitespace can
    // be trimmed when output is redirected.
    let mut header = format!("  {}  ", pad_left(&st.muted("ID"), COL_ID));
    header.push_str(&pad(&st.muted("NAME"), name_w));
    header.push_str(&format!("  {}", pad(&st.muted("PROGRESS"), bar_w + COL_PCT_EXTRA)));
    if show_speed {
        header.push_str(&format!("  {}", pad_left(&st.muted("SPEED"), COL_SPEED)));
    }
    if show_status {
        header.push_str(&format!("  {}", pad(&st.muted("STATUS"), COL_STATUS)));
    }
    out.push(header);
    out.push(format!("  {}", rule(w.saturating_sub(GUTTER))));

    for row in rows {
        let status_text = status_of(row);
        let tone = status_tone(&status_text);
        let pct = percent(done_of(row), total_of(row));
        let name = row["filename"].as_str().unwrap_or("?");

        let mut line = format!("  {}  ", pad_left(&format!("{:02}", num(&row["id"]).max(0)), COL_ID));
        line.push_str(&fit(name, name_w));
        line.push_str(&format!(
            "  {} {}",
            bar(pct, bar_w, tone),
            pad_left(
                &pct.map(|p| format!("{p:5.1}%")).unwrap_or_else(|| "     —".into()),
                6
            )
        ));
        if show_speed {
            let speed = if status_text == "active" {
                rate(speed_of(row))
            } else {
                "—".into()
            };
            line.push_str(&format!("  {}", pad_left(&speed, COL_SPEED)));
        }
        if show_status {
            line.push_str(&format!(
                "  {}",
                pad(&st.tone(tone, &status_text.to_uppercase()), COL_STATUS)
            ));
        }
        out.push(line);
    }

    out.push(format!("  {}", rule(w.saturating_sub(GUTTER))));

    let total_bps: f64 = rows.iter().map(speed_of).sum();
    let transferred: u64 = rows.iter().map(done_of).sum();
    let stat = |label: &str, value: &str, tone: Tone| {
        let right_text = st.tone(tone, value);
        let pad_to = w
            .saturating_sub(GUTTER + visible_len(label) + visible_len(&right_text))
            .max(1);
        format!("  {}{}{}", st.muted(label), " ".repeat(pad_to), right_text)
    };
    if total_bps >= 1.0 {
        out.push(stat("TOTAL SPEED", &rate(total_bps), Tone::Accent));
    }
    out.push(stat("TRANSFERRED", &human(transferred), Tone::Text));
    out
}

// ---------------------------------------------------------------------------
// fetchline info <id>
// ---------------------------------------------------------------------------

pub fn cmd_info(args: &[String]) -> Result<(), String> {
    let st = s();
    let w = width();
    let id: i64 = args
        .first()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "info needs a download id".to_string())?;

    let resp = client::check(client::call(&serde_json::json!({"action": "detail", "id": id}))?)?;
    let row = &resp["download"];
    if row.is_null() {
        return Err("unknown download id".into());
    }
    let status_text = status_of(row);
    let tone = status_tone(&status_text);
    let segments = resp["segments"].as_array().cloned().unwrap_or_default();

    let name = row["filename"].as_str().unwrap_or("?").to_string();
    let total = total_of(row);
    let done = done_of(row);
    let pct = percent(done, total);
    let speed = speed_of(row);
    let eta_text = eta_of(row);

    let mut lines = Vec::new();
    lines.push(String::new());
    lines.push(format!(
        "  {}  {}",
        st.bold(&st.accent(&format!("TRANSFER #{id:02}"))),
        st.tone(tone, &status_text.to_uppercase())
    ));
    lines.push(String::new());

    let label_w = 13;
    let field = |lines: &mut Vec<String>, key: &str, value: String, tone: Tone| {
        lines.push(format!(
            "    {}  {}",
            pad(&st.muted(&key.to_uppercase()), label_w),
            st.tone(tone, &value)
        ));
    };

    field(&mut lines, "file", name, Tone::Text);
    field(
        &mut lines,
        "source",
        row["domain"].as_str().unwrap_or("?").to_string(),
        Tone::Text,
    );
    field(
        &mut lines,
        "destination",
        shorten(row["output"].as_str().unwrap_or("?")),
        Tone::Text,
    );
    field(
        &mut lines,
        "category",
        row["category"].as_str().unwrap_or("Other").to_string(),
        Tone::Soft,
    );
    lines.push(String::new());
    // Progress is built by hand: the bar carries its own colour runs.
    lines.push(format!(
        "    {}  {} {}",
        pad(&st.muted("PROGRESS"), label_w),
        bar(pct, 18, tone),
        st.tone(
            tone,
            &pct.map(|p| format!("{p:5.1}%")).unwrap_or_else(|| "     —".into())
        )
    ));
    field(
        &mut lines,
        "downloaded",
        match total {
            Some(t) => format!("{} of {}", human(done), human(t)),
            None => format!("{} of unknown", human(done)),
        },
        Tone::Text,
    );
    field(
        &mut lines,
        "speed",
        if status_text == "active" { rate(speed) } else { "—".into() },
        Tone::Accent,
    );
    field(&mut lines, "eta", eta_text, Tone::Text);
    field(
        &mut lines,
        "connections",
        row["connections"].as_u64().unwrap_or(0).to_string(),
        Tone::Text,
    );
    field(&mut lines, "verification", verify_text(row), verify_tone(row));
    if let Some(error) = row["error"].as_str().filter(|e| !e.is_empty()) {
        field(&mut lines, "error", error.to_string(), Tone::Err);
    }

    if !segments.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "  {}",
            st.bold(&st.accent("SEGMENTS"))
        ));
        lines.push(String::new());
        lines.extend(segment_grid(&segments, w));
    }

    lines.push(String::new());
    lines.push(format!(
        "  {}",
        st.dim(&format!(
            "fetchline pause {id} · resume {id} · cancel {id} · retry {id}"
        ))
    ));

    for line in lines {
        println!("{line}");
    }
    Ok(())
}

/// SHA-256 state, derived from the stored expectation and the outcome.
fn verify_text(row: &Value) -> String {
    let Some(expected) = row["sha256"].as_str().filter(|s| !s.is_empty()) else {
        return "not configured".into();
    };
    let _ = expected;
    match status_of(row).as_str() {
        "completed" => "sha256 verified".into(),
        "failed" if row["error"]
            .as_str()
            .map(|e| e.contains("sha256"))
            .unwrap_or(false) =>
        {
            "sha256 mismatch".into()
        }
        "failed" => "sha256 failed".into(),
        _ => "sha256 pending".into(),
    }
}

fn verify_tone(row: &Value) -> Tone {
    if row["sha256"].as_str().filter(|s| !s.is_empty()).is_none() {
        return Tone::Muted;
    }
    match status_of(row).as_str() {
        "completed" => Tone::Ok,
        "failed" => Tone::Err,
        _ => Tone::Soft,
    }
}

/// Segment bars packed into rows that fit the terminal.
fn segment_grid(segments: &[Value], width: usize) -> Vec<String> {
    let st = s();
    let cell = 2 + 1 + 10 + 1 + 3 + 2; // "01" + " " + bar(10) + " " + "100" + "  "
    let cols = ((width.saturating_sub(GUTTER)) / cell).max(1);
    let mut lines = Vec::new();
    for chunk in segments.chunks(cols) {
        let mut line = String::from("  ");
        for seg in chunk {
            let total = seg["total"].as_u64().unwrap_or(0);
            let done = seg["done"].as_u64().unwrap_or(0);
            let pct = percent(done, Some(total));
            let index = seg["index"].as_u64().unwrap_or(0);
            let tone = match pct {
                Some(p) if p >= 100.0 => Tone::Ok,
                Some(p) if p > 0.0 => Tone::Accent,
                _ => Tone::Muted,
            };
            let pct_text = pct.map(|p| format!("{p:3.0}")).unwrap_or("  —".into());
            line.push_str(&format!(
                "{} {} {}  ",
                st.muted(&format!("{:02}", index + 1)),
                bar(pct, 10, tone),
                st.dim(&pct_text),
            ));
        }
        lines.push(line.trim_end().to_string());
    }
    lines
}

// ---------------------------------------------------------------------------
// fetchline add <url>...
// ---------------------------------------------------------------------------

pub fn cmd_add(args: &[String]) -> Result<(), String> {
    let mut urls: Vec<String> = Vec::new();
    let mut connections: Option<u64> = None;
    let mut dir: Option<String> = None;
    let mut category: Option<String> = None;
    let mut filename: Option<String> = None;
    let mut sha256: Option<String> = None;
    let mut at: Option<i64> = None;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].clone();
        let take = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "--connections" | "-c" => {
                let raw = take(&mut i)?;
                let n: u64 = raw
                    .parse()
                    .map_err(|_| format!("connections must be a number, got {raw}"))?;
                if !(1..=16).contains(&n) {
                    return Err("connections must be between 1 and 16".into());
                }
                connections = Some(n);
            }
            "--dir" | "-d" => dir = Some(take(&mut i)?),
            "--category" | "-C" => category = Some(take(&mut i)?),
            "--name" | "-n" => filename = Some(take(&mut i)?),
            "--sha256" => sha256 = Some(take(&mut i)?),
            "--at" => {
                let raw = take(&mut i)?;
                at = Some(
                    raw.parse()
                        .map_err(|_| format!("--at expects a unix timestamp, got {raw}"))?,
                );
            }
            other if other.starts_with('-') => {
                return Err(format!("add: unknown option {other}"))
            }
            other => urls.push(other.to_string()),
        }
        i += 1;
    }

    if urls.is_empty() {
        return Err("add needs at least one url".into());
    }
    if urls.len() > 100 {
        return Err("batch limit is 100 urls".into());
    }

    if urls.len() == 1 {
        return add_one(
            &urls[0],
            connections,
            dir.as_deref(),
            category.as_deref(),
            filename.as_deref(),
            sha256.as_deref(),
            at,
        );
    }

    // Batch: no ceremony, one result line per URL.
    let mut queued = 0usize;
    let mut skipped = 0usize;
    for url in &urls {
        match queue(url, connections, dir.as_deref(), category.as_deref(), filename.as_deref(), sha256.as_deref(), at) {
            Ok(id) => {
                say_ok(&format!("#{id:02}  {}", truncate(url, width().saturating_sub(10))));
                queued += 1;
            }
            Err(e) => {
                say_err(&format!("{} — {e}", truncate(url, width().saturating_sub(10))));
                skipped += 1;
            }
        }
    }
    println!();
    if queued > 0 {
        say_ok(&format!(
            "{queued} queued{}",
            if skipped > 0 {
                format!(" · {skipped} skipped")
            } else {
                String::new()
            }
        ));
    } else {
        return Err("nothing was queued".into());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn queue(
    url: &str,
    connections: Option<u64>,
    dir: Option<&str>,
    category: Option<&str>,
    filename: Option<&str>,
    sha256: Option<&str>,
    at: Option<i64>,
) -> Result<i64, String> {
    let mut req = serde_json::json!({"action": "add", "url": url});
    if let Some(c) = connections {
        req["connections"] = c.into();
    }
    if let Some(v) = dir {
        req["dir"] = v.into();
    }
    if let Some(v) = category {
        req["category"] = v.into();
    }
    if let Some(v) = filename {
        req["filename"] = v.into();
    }
    if let Some(v) = sha256 {
        req["sha256"] = v.into();
    }
    if let Some(v) = at {
        req["scheduled_at"] = v.into();
    }
    let resp = client::check(client::call(&req)?)?;
    Ok(resp["id"].as_i64().unwrap_or(-1))
}

/// Single-URL flow: every step does real work before it reports DONE.
#[allow(clippy::too_many_arguments)]
fn add_one(
    url: &str,
    connections: Option<u64>,
    dir: Option<&str>,
    category: Option<&str>,
    filename: Option<&str>,
    sha256: Option<&str>,
    at: Option<i64>,
) -> Result<(), String> {
    let st = s();
    let w = width();
    let dots_to = w.saturating_sub(24).clamp(12, 40);

    println!();
    println!(
        "  {}",
        st.bold(&st.accent("ADDING DOWNLOAD"))
    );
    println!();

    // 1. Validate the URL locally.
    let started = Instant::now();
    let host = {
        let rest = url
            .split_once("://")
            .filter(|(scheme, _)| *scheme == "http" || *scheme == "https")
            .map(|(_, rest)| rest)
            .ok_or_else(|| "url must start with http:// or https://".to_string())?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let userless = authority.rsplit('@').next().unwrap_or(authority);
        let host = userless.split(':').next().unwrap_or(userless).to_string();
        if host.is_empty() {
            return Err("url has no host".into());
        }
        host
    };
    step("Resolving URL", dots_to, "DONE", Some(started.elapsed()));

    // 2. Real HEAD probe through the daemon.
    let started = Instant::now();
    let probe_resp = client::check(client::call(&serde_json::json!({"action": "probe", "url": url}))?);
    let probe = match probe_resp {
        Ok(v) => v["probe"].clone(),
        Err(e) => {
            step("Checking server", dots_to, "FAIL", Some(started.elapsed()));
            return Err(e);
        }
    };
    step("Checking server", dots_to, "DONE", Some(started.elapsed()));

    // 3. Metadata the daemon reported.
    let started = Instant::now();
    let detected = probe["filename"].as_str().unwrap_or("download.bin").to_string();
    let size = probe["totalBytes"].as_u64();
    step("Reading file information", dots_to, "DONE", Some(started.elapsed()));

    // 4. Queue it.
    let started = Instant::now();
    let id = match queue(
        url,
        connections,
        dir,
        category,
        filename.or(Some(detected.as_str())),
        sha256,
        at,
    ) {
        Ok(id) => id,
        Err(e) => {
            step("Preparing download", dots_to, "FAIL", Some(started.elapsed()));
            return Err(e);
        }
    };
    step("Preparing download", dots_to, "DONE", Some(started.elapsed()));

    println!();
    say_ok(&format!(
        "Queued #{} — {}{}",
        id,
        filename.unwrap_or(&detected),
        match size {
            Some(t) => format!(" ({})", human(t)),
            None => String::new(),
        }
    ));
    println!(
        "  {}",
        st.dim(&format!("source {host} · watch it with: fetchline list --watch"))
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Single-id verbs: pause / resume / cancel / retry / rm
// ---------------------------------------------------------------------------

pub fn cmd_one(args: &[String], action: &str, verb: &str) -> Result<(), String> {
    let st = s();
    let id: i64 = args
        .first()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("{verb} needs a download id"))?;

    client::check(client::call(&serde_json::json!({"action": action, "id": id}))?)?;

    let name = client::call(&serde_json::json!({"action": "status", "id": id}))
        .ok()
        .and_then(|r| r["download"]["filename"].as_str().map(str::to_string));
    let past = match action {
        "pause" => "Paused",
        "resume" => "Resumed",
        "cancel" => "Cancelled",
        "retry" => "Requeued",
        _ => verb,
    };
    let tone = match action {
        "pause" => Tone::Warn,
        "cancel" => Tone::Muted,
        "retry" => Tone::Accent,
        _ => Tone::Ok,
    };
    match name {
        Some(n) => {
            println!(
                "  {}  {}  #{}  {}",
                st.tone(tone, "●"),
                st.tone(tone, &format!("{past:<9}")),
                st.text(&format!("{id:02}")),
                st.text(&n)
            );
        }
        None => {
            println!(
                "  {}  {}  #{}",
                st.tone(tone, "●"),
                st.tone(tone, &format!("{past:<9}")),
                st.text(&format!("{id:02}"))
            );
        }
    }
    Ok(())
}

pub fn cmd_rm(args: &[String]) -> Result<(), String> {
    let id: i64 = args
        .first()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "rm needs a download id".to_string())?;
    let delete_files = args.iter().any(|a| a == "--delete-files");
    client::check(client::call(
        &serde_json::json!({"action": "remove", "id": id, "delete_files": delete_files}),
    )?)?;
    say_ok(&format!("Removed #{id:02}"));
    Ok(())
}

pub fn cmd_clear() -> Result<(), String> {
    let resp = client::check(client::call(&serde_json::json!({"action": "clear"}))?)?;
    let removed = resp["removed"].as_u64().unwrap_or(0);
    say_ok(&format!(
        "Cleared {removed} completed download{}",
        if removed == 1 { "" } else { "s" }
    ));
    Ok(())
}

pub fn cmd_shutdown() -> Result<(), String> {
    client::check(client::call(&serde_json::json!({"action": "shutdown"}))?)?;
    say_ok("Daemon shutting down");
    Ok(())
}

// ---------------------------------------------------------------------------
// fetchline status
// ---------------------------------------------------------------------------

pub fn cmd_status() -> Result<(), String> {
    let st = s();
    let resp = client::check(client::call(&serde_json::json!({"action": "list"}))?)?;
    let items = resp["downloads"].as_array().cloned().unwrap_or_default();
    let count = |want: &str| {
        items
            .iter()
            .filter(|d| status_of(d) == want)
            .count()
    };

    println!();
    println!("  {}", st.bold(&st.accent("DAEMON")));
    println!();
    let label_w = 13;
    let field = |label: &str, value: String, tone: Tone| {
        println!(
            "    {}  {}",
            pad(&st.muted(&label.to_uppercase()), label_w),
            st.tone(tone, &value)
        );
    };
    field("state", "Running".into(), Tone::Ok);
    if let Ok(path) = client::socket() {
        field("socket", shorten(&path.to_string_lossy()), Tone::Text);
    }
    field("tracked", items.len().to_string(), Tone::Text);
    println!();
    field(
        "active",
        format!("{:02}", count("active")),
        if count("active") > 0 { Tone::Accent } else { Tone::Muted },
    );
    field(
        "queued",
        format!("{:02}", count("queued")),
        if count("queued") > 0 { Tone::Text } else { Tone::Muted },
    );
    field(
        "paused",
        format!("{:02}", count("paused")),
        if count("paused") > 0 { Tone::Warn } else { Tone::Muted },
    );
    field(
        "completed",
        format!("{:02}", count("completed")),
        if count("completed") > 0 { Tone::Ok } else { Tone::Muted },
    );
    field(
        "failed",
        format!("{:02}", count("failed")),
        if count("failed") > 0 { Tone::Err } else { Tone::Muted },
    );
    field(
        "cancelled",
        format!("{:02}", count("cancelled")),
        Tone::Muted,
    );
    println!();
    Ok(())
}

// ---------------------------------------------------------------------------
// Usage
// ---------------------------------------------------------------------------

pub fn usage(to_stderr: bool) {
    let st = s();
    let text = [
        format!("  {}", st.bold(&st.accent("FETCHLINE"))),
        format!("  {}", st.muted("Linux download manager")),
        String::new(),
        format!("  {}", st.text("usage")),
        format!("    {}", st.text("fetchline                     start-up screen")),
        format!(
            "    {}",
            st.text("fetchline list [--status S] [--watch]")
        ),
        format!(
            "    {}",
            st.text("fetchline add <url>... [--connections N] [--dir PATH]")
        ),
        format!(
            "    {}",
            st.text("                      [--category NAME] [--name FILE]")
        ),
        format!("    {}", st.text("fetchline info <id>")),
        format!(
            "    {}",
            st.text("fetchline pause|resume|cancel|retry <id>")
        ),
        format!("    {}", st.text("fetchline rm <id> [--delete-files]")),
        format!("    {}", st.text("fetchline clear | status | shutdown")),
        String::new(),
        format!("  {}", st.text("options")),
        format!(
            "    {}",
            st.muted("--no-color        disable colour (also honours NO_COLOR)")
        ),
        format!("    {}", st.muted("--ascii           ASCII-only output")),
        format!("    {}", st.muted("--version         print version")),
        String::new(),
    ];
    if to_stderr {
        eprintln!("{}", text.join("\n"));
    } else {
        println!("{}", text.join("\n"));
    }
}
