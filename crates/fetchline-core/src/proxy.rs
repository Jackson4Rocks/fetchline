// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
//! fetchline desktop shell: Tauri window plus thin invoke handlers.
//! Every command builds a protocol request (docs/IPC.md) and forwards it
//! to fetchlined over the Unix socket. No business logic lives here, so
//! this layer stays testable without a display or WebKit.

use crate::ipc;
use serde_json::Value;

/// Send one request to the daemon and return its raw response.
/// Transport errors (daemon down) surface as Err; protocol-level
/// `{ok:false}` passes through for the UI to display.
pub fn forward(req: &Value) -> Result<Value, String> {
    let sock = ipc::socket_path(&ipc::data_dir()?);
    ipc::call(&sock, req)
}

pub fn cmd_list(status: Option<String>) -> Result<Value, String> {
    let mut req = serde_json::json!({"action": "list"});
    if let Some(s) = status {
        req["status"] = s.into();
    }
    forward(&req)
}

/// Optional fields every client may send with `add`.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct AddOptions {
    /// Destination directory (absolute).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// Category directory name (`Video`, `ISO`, ...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Filename override; sanitized by the daemon before use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// Expected SHA-256 hex digest, verified on completion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Start time, unix seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_at: Option<i64>,
}

pub fn cmd_add(
    urls: Vec<String>,
    connections: Option<u64>,
    opts: AddOptions,
) -> Result<Value, String> {
    if urls.is_empty() || urls.len() > 100 {
        return Err("add needs 1-100 urls".into());
    }
    let mut results = Vec::new();
    for url in urls {
        let mut req = serde_json::json!({"action": "add", "url": url});
        if let Some(c) = connections {
            req["connections"] = c.clamp(1, 16).into();
        }
        if let Some(v) = &opts.dir {
            req["dir"] = v.as_str().into();
        }
        if let Some(v) = &opts.category {
            req["category"] = v.as_str().into();
        }
        if let Some(v) = &opts.filename {
            req["filename"] = v.as_str().into();
        }
        if let Some(v) = &opts.sha256 {
            req["sha256"] = v.as_str().into();
        }
        if let Some(v) = opts.scheduled_at {
            req["scheduled_at"] = v.into();
        }
        results.push(forward(&req)?);
    }
    Ok(Value::Array(results))
}

/// HEAD-probe a URL without queueing it (filename, size, range support).
pub fn cmd_probe(url: String) -> Result<Value, String> {
    forward(&serde_json::json!({"action": "probe", "url": url}))
}

/// Full detail for one transfer, including per-segment progress.
pub fn cmd_detail(id: i64) -> Result<Value, String> {
    forward(&serde_json::json!({"action": "detail", "id": id}))
}

pub fn cmd_settings() -> Result<Value, String> {
    forward(&serde_json::json!({"action": "settings"}))
}

pub fn cmd_set_setting(key: String, value: String) -> Result<Value, String> {
    forward(&serde_json::json!({"action": "set_setting", "key": key, "value": value}))
}

pub fn cmd_act(action: &str, id: i64) -> Result<Value, String> {
    match action {
        "pause" | "resume" | "cancel" | "retry" | "remove" | "status" => {}
        _ => return Err("unknown action".into()),
    }
    forward(&serde_json::json!({"action": action, "id": id}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_validates_batch_size() {
        let opts = AddOptions::default();
        assert!(cmd_add(vec![], Some(8), opts.clone()).is_err());
        assert!(cmd_add(vec!["x".into(); 101], Some(8), opts.clone()).is_err());
        // No connections requested: the daemon falls back to the default.
        assert!(cmd_add(vec![], None, opts).is_err());
    }

    #[test]
    fn act_rejects_unknown() {
        assert!(cmd_act("explode", 1).is_err());
    }

    #[test]
    fn add_options_serialize_cleanly() {
        let opts = AddOptions { dir: Some("/tmp".into()), ..AddOptions::default() };
        let v = serde_json::to_value(&opts).unwrap();
        assert_eq!(v, serde_json::json!({"dir": "/tmp"}));
    }
}
