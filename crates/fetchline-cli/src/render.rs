// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
//! Formatting primitives: sizes, rates, ETA, progress bars and aligned
//! columns. Every helper is width-aware and emits plain text when colour
//! is disabled.

use crate::theme::{s, Tone};

const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB"];

/// `1536` → `1.5 KiB`.
pub fn human(bytes: u64) -> String {
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u + 1 < UNITS.len() {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

/// `42.8 MiB/s`; anything below 1 B/s is an em dash (idle, queued, done).
pub fn rate(bps: f64) -> String {
    if !bps.is_finite() || bps < 1.0 {
        return "—".into();
    }
    format!("{}/s", human(bps as u64))
}

/// `00:12`, `01:03`, `12:03:45`.
pub fn eta(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 || secs > 100.0 * 365.0 * 86400.0 {
        return "—".into();
    }
    let total = secs.round() as u64;
    let (h, m, sec) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{sec:02}")
    } else {
        format!("{m:02}:{sec:02}")
    }
}

pub fn percent(done: u64, total: Option<u64>) -> Option<f64> {
    let total = total.filter(|t| *t > 0)?;
    Some((done as f64 / total as f64 * 100.0).clamp(0.0, 100.0))
}

/// Progress bar. `tone` tints the filled part; the track stays muted.
pub fn bar(pct: Option<f64>, width: usize, tone: Tone) -> String {
    let st = s();
    if width == 0 {
        return String::new();
    }
    let pct = pct.unwrap_or(0.0).clamp(0.0, 100.0);
    let exact = pct / 100.0 * width as f64;
    let full = exact.floor() as usize;
    let frac = exact - full as f64;

    let mut fill = String::new();
    if st.unicode {
        for _ in 0..full {
            fill.push('█');
        }
        if full < width && frac > 0.0 {
            const PARTIAL: [char; 8] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];
            fill.push(PARTIAL[(frac * 8.0) as usize % 8]);
        }
        let rest = width - visible_len(&fill);
        let track: String = "░".repeat(rest);
        st.tone(tone, &fill) + &st.muted(&track)
    } else {
        let filled = if frac >= 0.5 { full + 1 } else { full };
        let head: String = "#".repeat(filled.min(width));
        let tail: String = "-".repeat(width.saturating_sub(filled));
        st.tone(tone, &head) + &st.muted(&tail)
    }
}

/// A hairline rule spanning `width` columns.
pub fn rule(width: usize) -> String {
    let ch = if s().unicode { '─' } else { '-' };
    let line: String = std::iter::repeat(ch).take(width).collect();
    s().muted(&line)
}

/// Section heading: accent, tracked, with a muted count on the right.
pub fn heading(title: &str, right: Option<&str>) -> String {
    let st = s();
    let width = crate::theme::width();
    let title = st.bold(&st.accent(title));
    match right {
        Some(r) => {
            let pad = width.saturating_sub(visible_len(&title) + visible_len(r) + 4);
            format!("  {}{}{}", title, " ".repeat(pad), st.muted(r))
        }
        None => format!("  {title}"),
    }
}

/// Length in terminal cells, ignoring ANSI escape sequences.
pub fn visible_len(s: &str) -> usize {
    let mut width = 0;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // CSI … final byte.
            while let Some(&n) = chars.peek() {
                chars.next();
                if n.is_ascii_alphabetic() || n == 'm' {
                    break;
                }
            }
            continue;
        }
        width += char_width(c);
    }
    width
}

/// East-Asian wide characters occupy two cells; combining marks zero.
fn char_width(c: char) -> usize {
    let cp = c as u32;
    let wide = matches!(cp,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1FAFF);
    let zero = matches!(cp, 0x200B..=0x200F | 0xFE00..=0xFE0F | 0x0300..=0x036F);
    if zero {
        0
    } else if wide {
        2
    } else {
        1
    }
}

/// Right-pad to `w` cells (adds nothing when already wider).
pub fn pad(s: &str, w: usize) -> String {
    let len = visible_len(s);
    if len >= w {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(w - len))
    }
}

/// Left-pad to `w` cells.
pub fn pad_left(s: &str, w: usize) -> String {
    let len = visible_len(s);
    if len >= w {
        s.to_string()
    } else {
        format!("{}{s}", " ".repeat(w - len))
    }
}

/// Truncate to `w` cells, keeping an ellipsis when it must cut.
pub fn truncate(s: &str, w: usize) -> String {
    if visible_len(s) <= w {
        return s.to_string();
    }
    if w == 0 {
        return String::new();
    }
    let ellipsis = if crate::theme::s().unicode { "…" } else { ".." };
    let keep = w.saturating_sub(visible_len(ellipsis));
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let cw = char_width(c);
        if used + cw > keep {
            break;
        }
        out.push(c);
        used += cw;
    }
    out.push_str(ellipsis);
    out
}

/// Left-align in `w` cells, truncating when the text is wider.
pub fn fit(s: &str, w: usize) -> String {
    pad(&truncate(s, w), w)
}
