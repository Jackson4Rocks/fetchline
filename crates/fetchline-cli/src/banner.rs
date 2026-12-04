// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
//! Start-up screen: mark, product identity, live daemon summary.
//!
//! Read-only: if `fetchlined` happens to be running we show real queue
//! counts, otherwise we say so instead of starting a process just to
//! print a status line.

use crate::render::{pad, rule};
use crate::theme::{s, Tone};
use crate::{client, theme};

/// A descending chevron inside an orbit, ringed by a couple of stars.
/// 16 cells wide, five lines. The ASCII variant swaps the arrow head.
const MARK: [&str; 5] = [
    "    *       ___ ",
    "           /   \\",
    "   *       \\ | /",
    "            \\|/ ",
    "  .          ▼  ",
];
const MARK_ASCII: [&str; 5] = [
    "    *       ___ ",
    "           /   \\",
    "   *       \\ | /",
    "            \\|/ ",
    "  .          v  ",
];

const MARK_GUTTER: usize = 18;
const RULE_PAD: usize = 4; // rule sits inside the two-space gutter

/// Print the status screen.
pub fn print() -> Result<(), String> {
    let st = s();
    let width = theme::width();
    let mark = if st.unicode { &MARK } else { &MARK_ASCII };

    println!();
    for (i, line) in mark.iter().enumerate() {
        let suffix = match i {
            0 => format!("  {}", st.bold(&st.accent("F E T C H L I N E"))),
            1 => format!("  {}", st.muted("Linux download manager")),
            _ => String::new(),
        };
        println!("{}{suffix}", pad(line, MARK_GUTTER));
    }
    println!();

    let rules = width.saturating_sub(RULE_PAD);
    println!("  {}", rule(rules));
    println!();

    let label_w = 11;
    for (label, value, tone) in summary_rows() {
        let label = st.muted(&label.to_uppercase());
        println!("    {}  {}", pad(&label, label_w), st.tone(tone, &value));
    }

    println!();
    println!("  {}", rule(rules));
    println!();
    println!(
        "  {}",
        st.muted("fetchline list   fetchline add <url>   fetchline info <id>")
    );
    println!();
    Ok(())
}

/// Section heading: accent, tracked, muted count on the right.
pub fn section(title: &str, right: Option<&str>) -> String {
    crate::render::heading(title, right)
}

/// Version, system, daemon state, active and queued transfers.
fn summary_rows() -> Vec<(&'static str, String, Tone)> {
    let mut rows = vec![
        ("Version", env!("CARGO_PKG_VERSION").to_string(), Tone::Text),
        ("System", system_line(), Tone::Text),
    ];
    match client::try_call(&serde_json::json!({"action": "list"})) {
        Some(resp) if resp.get("ok").and_then(|v| v.as_bool()) == Some(true) => {
            let items = resp["downloads"].as_array().cloned().unwrap_or_default();
            let count = |want: &str| {
                items
                    .iter()
                    .filter(|d| d["status"].as_str() == Some(want))
                    .count()
            };
            let (active, queued, paused, failed, completed) = (
                count("active"),
                count("queued"),
                count("paused"),
                count("failed"),
                count("completed"),
            );
            rows.push(("Daemon", "Running".into(), Tone::Ok));
            rows.push((
                "Active",
                format!("{active:02}"),
                if active > 0 { Tone::Accent } else { Tone::Text },
            ));
            rows.push((
                "Queued",
                format!("{queued:02}"),
                if queued > 0 { Tone::Text } else { Tone::Muted },
            ));
            if paused + failed > 0 {
                rows.push((
                    "Attention",
                    format!("{paused:02} paused · {failed:02} failed"),
                    if failed > 0 { Tone::Err } else { Tone::Warn },
                ));
            }
            if completed > 0 {
                rows.push(("Completed", format!("{completed:02}"), Tone::Muted));
            }
        }
        _ => {
            rows.push(("Daemon", "Not running".into(), Tone::Muted));
            rows.push(("Active", "—".into(), Tone::Muted));
            rows.push(("Queued", "—".into(), Tone::Muted));
        }
    }
    rows
}

fn system_line() -> String {
    let arch = std::env::consts::ARCH;
    if let Ok(os_release) = std::fs::read_to_string("/etc/os-release") {
        for line in os_release.lines() {
            if let Some(value) = line.strip_prefix("PRETTY_NAME=") {
                let name = value.trim().trim_matches('"').to_string();
                if !name.is_empty() {
                    return format!("{name} ({arch})");
                }
            }
        }
    }
    format!("{} ({arch})", std::env::consts::OS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::visible_len;

    #[test]
    fn marks_align_and_stay_inside_the_gutter() {
        assert_eq!(MARK.len(), MARK_ASCII.len());
        for (u, a) in MARK.iter().zip(MARK_ASCII.iter()) {
            assert_eq!(visible_len(u), visible_len(a), "variants differ: {u:?} {a:?}");
            assert!(visible_len(u) <= MARK_GUTTER, "too wide: {u:?}");
        }
    }
}
