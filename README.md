<!-- Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0 -->
# fetchline

**Linux-first download manager** with segmented downloads, daemon control,
and a choice of terminal or desktop UI. Share the same M3 colour scheme
and CLI flags across both front-ends.

Dark, space-leaning palette (`#080d1b` background, `#78cfff` accent).

## Quick Start

### Install the CLI command (recommended)

```sh
# User install (no sudo needed)
bash <(curl -fsSL https://raw.githubusercontent.com/samakshkambxj/fetchline/main/scripts/install_fetchline.sh)

# Or manual install from this repo
cd /path/to/fetchline
cargo build --release -p fetchline
cp target/release/fetchline ~/.local/bin/fetchline
export PATH="$HOME/.local/bin:$PATH"
```

### Launch the GUI application

```sh
# Method 1: Directly from installed binary
fetchline-app

# Method 2: Via the CLI launcher (shows start banner first)
fetchline  # then the GUI window appears

# Method 3: From the debug build
/home/leon/Devv/fetchline/target/debug/fetchline-app
```

### Launch the text-based CLI

```sh
fetchline              # start banner + daemon status
fetchline --cli        # full text-based CLI mode
fetchline --cli list   # show downloads list
fetchline --cli add url # add a new download
```

## CLI Reference

```sh
fetchline                       start-up screen + daemon status
fetchline --cli                 text-based CLI mode
fetchline --cli list            # show all downloads
fetchline --cli add <url>      # add a new download
fetchline --cli info <id>     # detailed view with segments
fetchline --cli pause|resume|cancel|retry <id>
fetchline --rm <id>          # remove download
fetchline --status           # daemon status
fetchline --clear           # clear completed downloads
fetchline --shutdown       # stop the daemon
fetchline --help           # show help text
fetchline --version        # show version (0.1.0)
fetchline --no-color     # disable colour output
fetchline --ascii        # ASCII-only output (no Unicode glyphs)
```

## Layout

- `crates/fetchline-core/` — engine, probe, SQLite store, IPC, proxy layer
- `crates/fetchline-daemon/` — `fetchlined`, the queue over a Unix socket
- `crates/fetchline-cli/` — `fetchline`, the terminal client
- `src-tauri/` — Tauri 2 shell and its invoke handlers
- `ui/` — desktop window (plain HTML/CSS/JS, no framework)
- `scripts/` — packaging and local test tooling
- `docs/` — roadmap, IPC protocol, resume-state format

## Build

```sh
cargo build --workspace          # core, daemon, CLI, app
cargo test --workspace           # 29 tests, no display needed
scripts/bundle-sidecar.sh        # builds fetchlined into src-tauri/binaries/
cargo run -p fetchline-app       # desktop window
```

The app starts `fetchlined` on first launch; the CLI does the same on its
first real command.

## Colour behaviour

Colour follows `NO_COLOR`, `--no-color` and whether stdout is a terminal;
`--ascii` drops Unicode glyphs. Exit codes: `0` success, `1` runtime
error, `2` usage error.

## Desktop

The desktop application uses Material 3 Expressive design with the shared
colour palette. Sidebar navigation (Overview, All Downloads, Active,
Queued, Completed, Failed, Categories, Settings) plus download lists with
filename, source, progress, speed, size, ETA and status. Per-row actions:
pause / resume / cancel / retry / details. Settings shows only what the
daemon actually stores — download location, default connections, global
speed limit. Everything else is listed as `Planned`. When the daemon cannot
be reached the window says so instead of showing placeholder statistics.

## Docs

- `docs/ROADMAP.md` — milestone plan and current status
- `docs/IPC.md` — socket protocol, actions, row fields
- `docs/STATE.md` — `.state.json` resume format

Apache-2.0. See `LICENSE`.
EOF
"]

- `crates/fetchline-core/` — engine, probe, SQLite store, IPC, proxy layer
- `crates/fetchline-daemon/` — `fetchlined`, the queue over a Unix socket
- `crates/fetchline-cli/` — `fetchline`, the terminal client
- `src-tauri/` — Tauri 2 shell and its invoke handlers
- `ui/` — desktop window (plain HTML/CSS/JS, no framework)
- `browser/` — Chromium + Firefox extensions (planned, M4)
- `scripts/` — packaging and local test tooling
- `docs/` — roadmap, IPC protocol, resume-state format

## Build

```sh
cargo build --workspace          # core, daemon, CLI, app
cargo test --workspace           # 30 tests, no display needed
scripts/bundle-sidecar.sh        # builds fetchlined into src-tauri/binaries/
cargo run -p fetchline-app       # desktop window
```

The app starts `fetchlined` on first launch; the CLI does the same on its
first real command.

## CLI

```
fetchline                       start-up screen: version, OS, daemon, queue
fetchline list [--status S] [--watch]
fetchline add <url>... [--connections N] [--dir PATH] [--category NAME]
fetchline info <id>             progress, segments, speed, ETA, verification
fetchline pause|resume|cancel|retry <id>
fetchline rm <id> [--delete-files]
fetchline clear | status | shutdown
```

Colour follows `NO_COLOR`, `--no-color` and whether stdout is a terminal;
`--ascii` drops Unicode glyphs. Exit codes: `0` success, `1` runtime
error, `2` usage error.

## Desktop

Sidebar (Overview, All Downloads, Active, Queued, Completed, Failed,
Categories, Settings) plus a list with filename, source, progress, speed,
size, ETA and status; per-row pause / resume / cancel / retry / details.

Settings shows only what the daemon actually stores — download location,
default connections, global speed limit. Everything else is listed as
`Planned`. When the daemon cannot be reached the window says so instead of
showing placeholder statistics.

## Docs

- `docs/ROADMAP.md` — milestone plan and current status
- `docs/IPC.md` — socket protocol, actions, row fields
- `docs/STATE.md` — `.state.json` resume format

Apache-2.0. See `LICENSE`.
