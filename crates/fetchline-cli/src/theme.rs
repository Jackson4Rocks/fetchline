// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
//! Terminal presentation: colour, width and character set.
//!
//! One palette shared with the desktop application. Colours degrade in
//! three steps: truecolor → ANSI bright → plain, and plain is forced by
//! `--no-color`, `NO_COLOR`, `TERM=dumb` and non-tty output.

use std::io::IsTerminal;
use std::sync::OnceLock;

pub type Rgb = (u8, u8, u8);

// Palette (see ui/tokens.css — keep both files in sync).
pub const ACCENT: Rgb = (120, 207, 255); // #78CFFF
pub const SECONDARY: Rgb = (137, 155, 219); // #899BDB
pub const TEXT: Rgb = (230, 237, 248); // #E6EDF8
pub const MUTED: Rgb = (137, 152, 176); // #8998B0
pub const OK: Rgb = (126, 231, 199);
pub const WARN: Rgb = (245, 206, 131);
pub const ERR: Rgb = (255, 129, 149);

/// Fallback codes for terminals without 24-bit colour.
const ANSI_ACCENT: u8 = 96;
const ANSI_SECONDARY: u8 = 94;
const ANSI_TEXT: u8 = 97;
const ANSI_MUTED: u8 = 90;
const ANSI_OK: u8 = 92;
const ANSI_WARN: u8 = 93;
const ANSI_ERR: u8 = 91;

/// Semantic colour roles used by tables and status lines.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Soft,
    Text,
    Muted,
    Ok,
    Warn,
    Err,
}

#[derive(Clone, Copy)]
pub struct Style {
    pub color: bool,
    pub truecolor: bool,
    pub unicode: bool,
    pub interactive: bool,
}

static STYLE: OnceLock<Style> = OnceLock::new();

/// Resolve terminal capabilities once, at start-up.
pub fn init(no_color: bool, ascii: bool) {
    let _ = STYLE.set(Style::detect(no_color, ascii));
}

pub fn s() -> &'static Style {
    STYLE.get_or_init(|| Style::detect(false, false))
}

impl Style {
    fn detect(no_color: bool, ascii: bool) -> Style {
        let tty = std::io::stdout().is_terminal();
        let no_color_env = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        let term = std::env::var("TERM").unwrap_or_default();
        let color = !no_color
            && !no_color_env
            && tty
            && term != "dumb"
            && std::env::var_os("FETCHLINE_NO_COLOR").is_none();
        let colorterm = std::env::var("COLORTERM").unwrap_or_default().to_ascii_lowercase();
        let truecolor = color
            && (colorterm == "truecolor"
                || colorterm == "24bit"
                || term.contains("truecolor")
                || term.contains("direct")
                || term == "xterm-kitty");
        // Non-tty output stays ASCII: it is meant for pipes and logs.
        let unicode = !ascii && tty && utf8_locale();
        Style { color, truecolor, unicode, interactive: tty }
    }

    fn paint(&self, rgb: Rgb, fallback: u8, text: &str) -> String {
        if !self.color {
            return text.to_string();
        }
        if self.truecolor {
            format!("\x1b[38;2;{};{};{}m{}\x1b[0m", rgb.0, rgb.1, rgb.2, text)
        } else {
            format!("\x1b[{fallback}m{text}\x1b[0m")
        }
    }

    pub fn tone(&self, tone: Tone, text: &str) -> String {
        match tone {
            Tone::Accent => self.paint(ACCENT, ANSI_ACCENT, text),
            Tone::Soft => self.paint(SECONDARY, ANSI_SECONDARY, text),
            Tone::Text => self.paint(TEXT, ANSI_TEXT, text),
            Tone::Muted => self.paint(MUTED, ANSI_MUTED, text),
            Tone::Ok => self.paint(OK, ANSI_OK, text),
            Tone::Warn => self.paint(WARN, ANSI_WARN, text),
            Tone::Err => self.paint(ERR, ANSI_ERR, text),
        }
    }

    pub fn accent(&self, text: &str) -> String {
        self.tone(Tone::Accent, text)
    }

    pub fn muted(&self, text: &str) -> String {
        self.tone(Tone::Muted, text)
    }

    pub fn text(&self, text: &str) -> String {
        self.tone(Tone::Text, text)
    }

    pub fn bold(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[1m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn dim(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[2m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }
}

fn utf8_locale() -> bool {
    for key in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(v) = std::env::var(key) {
            if v.is_empty() {
                continue;
            }
            return v.to_ascii_uppercase().contains("UTF");
        }
    }
    // No locale exported: assume a modern Linux terminal.
    true
}

/// Usable columns, re-read every frame so `--watch` follows resizes.
pub fn width() -> usize {
    ioctl_cols()
        .or_else(|| std::env::var("COLUMNS").ok().and_then(|v| v.parse().ok()))
        .unwrap_or(80)
        .clamp(40, 240)
}

fn ioctl_cols() -> Option<usize> {
    // # Safety: plain winsize ioctl on stdout; no aliases to the buffer.
    unsafe {
        let mut ws: libc::winsize = std::mem::zeroed();
        if libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws as *mut libc::winsize) == 0
            && ws.ws_col > 0
        {
            return Some(ws.ws_col as usize);
        }
    }
    None
}
