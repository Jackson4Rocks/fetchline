<!-- Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0 -->
# IPC envelope (Unix socket)

Path: `~/.local/share/fetchline/control.sock` (mode `0600`).
One JSON object per connection, max 1 MiB. No TCP listener.

Same envelope is used by `fetchline` (CLI), `fetchline-app` (Tauri
invoke handlers in `src-tauri/`) and any other local client.

## Requests

```json
{ "action": "add", "url": "https://example.com/f.zip", "connections": 8 }
{ "action": "add", "url": "…", "filename": "custom.iso", "category": "ISO",
  "dir": "/abs/path", "sha256": "…", "scheduled_at": 1765000000 }
{ "action": "probe", "url": "https://example.com/f.zip" }
{ "action": "list", "status": "active" }
{ "action": "status", "id": 3 }
{ "action": "detail", "id": 3 }
{ "action": "pause", "id": 3 }
{ "action": "resume", "id": 3 }
{ "action": "cancel", "id": 3 }
{ "action": "retry", "id": 3 }
{ "action": "remove", "id": 3, "delete_files": false }
{ "action": "clear" }
{ "action": "settings" }
{ "action": "set_setting", "key": "download_dir", "value": "/abs/path" }
{ "action": "shutdown" }
```

## Responses

```json
{ "ok": true, "id": 3 }
{ "ok": false, "error": "unknown download id" }
```

## Actions

| Action | Extra request fields | Response |
| --- | --- | --- |
| `add` | `url`, `connections?`, `filename?`, `category?`, `dir?`, `sha256?`, `scheduled_at?` | `{id}` |
| `probe` | `url` | `{probe}` — HEAD result, does not queue |
| `list` | `status?` (`queued/active/paused/completed/failed/cancelled`) | `{downloads: [row]}` |
| `status` | `id` | `{download: row}` |
| `detail` | `id` | `{download: row, segments: [seg], hasState: bool}` |
| `pause` / `resume` / `cancel` / `retry` | `id` | `{}` |
| `remove` | `id`, `delete_files?` | `{}` |
| `clear` | — | `{removed: n}` (completed only) |
| `settings` | — | `{settings: {downloadDir, connections, speedLimitBps}}` |
| `set_setting` | `key` (`download_dir` \| `connections` \| `speed_limit_bps`), `value` (string) | `{}` |
| `shutdown` | — | `{}` |

## Row (`row_json`)

Every list/status/detail row carries the same fields. `speedBps` is the
daemon's smoothed throughput (EMA updated on the scheduler tick), so the
CLI and the desktop UI report one number:

```json
{
  "id": 7,
  "url": "https://example.com/file.iso",
  "output": "/home/u/Downloads/fetchline/ISO/file.iso",
  "filename": "file.iso",
  "status": "active",
  "totalBytes": 2147483648,
  "downloadedBytes": 1308622848,
  "connections": 8,
  "error": null,
  "scheduledAt": null,
  "speedBps": 45298483.0,
  "domain": "example.com",
  "category": "ISO",
  "sha256": null
}
```

`probe` result: `{filename, totalBytes, supportsRanges, etag, domain}`.

`detail` segments: `{index, start, end, total, done}` read from the
download's `state.json` (see `docs/STATE.md`); `segments` is empty when
no state file exists yet.

## Rules

- Unknown `action` returns `ok: false`, never panics the daemon.
- `connections` clamps to 1–16; omitted falls back to the stored
  `connections` setting, then `8`.
- `filename` is sanitized (no separators, no `..`); `category` must be
  one of `Video Music Images Documents Applications Archives ISO Other`.
- `dir` must be absolute when present.
- `speed_limit_bps` must parse as an unsigned integer (bytes/second,
  `0` = unlimited); the limit applies to the whole daemon.
- `set_setting` rejects keys outside the three above, so a misbehaving
  client cannot poison the settings table.
- `add` refuses a URL that is already queued or running.
- Payloads over 1 MiB are rejected before parsing.
