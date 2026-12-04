<!-- Copyright 2026 Leon Sony (Jackson4Rocks) - SPDX-License-Identifier: Apache-2.0 -->
# fetchline

**fetchline** is a Linux-first download manager that lets you grab files fast — split into segments, resume after interruptions, and control everything from a friendly terminal or a clean desktop app.

Both front-ends share the same dark, space-leaning look (`#080d1b` background, `#78cfff` accent) and the same commands, so you can switch between them without relearning anything.

## What it does

- **Segmented downloads** — split files into parts and download them in parallel
- **Resume anywhere** — interrupted downloads pick up exactly where they left off
- **Daemon queue** — a background service (`fetchlined`) keeps downloads running even after you close the terminal
- **Two interfaces** — a compact terminal CLI and a full desktop window
- **Per-download control** — pause, resume, cancel, retry, or remove any download at any time

## Install

The quickest way is the one-line installer (no `sudo` needed):

```sh
bash <(curl -fsSL https://raw.githubusercontent.com/Jackson4Rocks/fetchline/main/install_fetchline.sh)
```

This installs the `fetchline` command to `~/.local/bin`. If that folder isn't already on your `PATH`, the installer will show you one line to add to your `.bashrc` or `.zshrc`.

### Alternative: system-wide install

If you want every user on the machine to use fetchline:

```sh
bash install_fetchline.sh --system
```

This needs `sudo` and installs to `/usr/local/bin`.

### From a local copy

If you already cloned the repo:

```sh
bash install_fetchline.sh --user
```

> No build steps are needed — the installer handles everything for you.

## Launch

### Desktop app (recommended)

```sh
fetchline-app
```

The window opens to an overview of your downloads. From there you can add, pause, resume, and manage everything visually.

### Terminal CLI

No arguments — shows the start-up screen with daemon status:

```sh
fetchline
```

Text-based mode:

```sh
fetchline --cli
```

## Everyday commands

```sh
# See all your downloads
fetchline list

# Watch downloads update live
fetchline list --watch

# Start a new download
fetchline add https://example.com/file.iso

# Use more segments for a faster download
fetchline add https://example.com/file.iso --connections 8

# Save to a specific folder
fetchline add https://example.com/file.iso --dir ~/Downloads

# Give it a category (e.g. "games", "isos")
fetchline add https://example.com/file.iso --category games

# See details for one download
fetchline info <id>

# Pause / resume / cancel / retry
fetchline pause <id>
fetchline resume <id>
fetchline cancel <id>
fetchline retry <id>

# Remove a download
fetchline rm <id>

# Remove and delete the partial files too
fetchline rm <id> --delete-files

# Clear finished downloads
fetchline clear

# Check daemon status
fetchline status

# Stop the background daemon
fetchline shutdown

# Help and version
fetchline --help
fetchline --version
```

## Desktop app

The desktop window has a sidebar with Overview, All Downloads, Active, Queued, Completed, Failed, Categories, and Settings. Each download row shows filename, source, progress, speed, size, ETA, and status, with pause / resume / cancel / retry / details buttons.

Settings shows only what the daemon actually stores — download location, default connections, and global speed limit. If the daemon can't be reached, the window tells you plainly instead of showing placeholder numbers.

## Tips

- The daemon starts automatically on first use — you don't need to start it yourself.
- Close the terminal; downloads keep running in the background.
- Colour output respects `NO_COLOR` and `--no-color`. Use `--ascii` for plain text without symbols.
- Exit codes: `0` success, `1` runtime error, `2` usage error.

## Special Thanks
Samaksh Kamboj - https://github.com/samakshkambxj/fetchline, the original project.

## Docs

- `docs/ROADMAP.md` — milestone plan and current status
- `docs/IPC.md` — socket protocol, actions, row fields
- `docs/STATE.md` — `.state.json` resume format

Apache-2.0. See `LICENSE`.
