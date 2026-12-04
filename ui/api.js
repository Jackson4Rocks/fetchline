// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
// Backend bridge: the webview talks only to `window.fetchline`, which is
// either the Tauri invoke surface or an honest "no backend" stub.
//
// There is deliberately no mock/demo data here: when the daemon cannot be
// reached the UI says so instead of inventing download statistics.

function tauriInvokeFn() {
  if (typeof window.__TAURI_INVOKE__ === "function") {
    return (cmd, args) => window.__TAURI_INVOKE__(cmd, args);
  }
  const internals = window.__TAURI_INTERNALS__;
  if (internals && typeof internals.invoke === "function") {
    return (cmd, args) => internals.invoke(cmd, args);
  }
  const ns = window.__TAURI__;
  if (ns && ns.core && typeof ns.core.invoke === "function") {
    return (cmd, args) => ns.core.invoke(cmd, args);
  }
  return null;
}

// The daemon answers with `{ok:false, error}` for protocol-level failures;
// transport failures reject. Callers only ever see a rejection, so they
// never have to know which is which.
function checkResp(r) {
  if (Array.isArray(r)) {
    const bad = r.find((x) => x && x.ok === false);
    if (bad) throw new Error(bad.error || "daemon error");
    return r;
  }
  if (r && r.ok === false) throw new Error(r.error || "daemon error");
  return r;
}

class TauriBackend {
  constructor(invoke) {
    this.invoke = invoke;
    this.live = true;
    // The daemon has no push channel; poll while the window is visible.
    setInterval(() => {
      if (!document.hidden) document.dispatchEvent(new CustomEvent("fetchline:update"));
    }, 1000);
  }
  list(status) {
    return this.invoke("dl_list", { status: status || null }).then(checkResp);
  }
  add(opts) {
    return this
      .invoke("dl_add", {
        urls: [opts.url],
        connections: opts.connections ?? null,
        dir: opts.dir || null,
        category: opts.category || null,
        filename: opts.filename || null,
        sha256: opts.sha256 || null,
      })
      .then(checkResp);
  }
  act(action, id) {
    return this.invoke("dl_act", { action, id }).then(checkResp);
  }
  probe(url) {
    return this.invoke("dl_probe", { url }).then(checkResp);
  }
  detail(id) {
    return this.invoke("dl_detail", { id }).then(checkResp);
  }
  settings() {
    return this.invoke("dl_settings").then(checkResp);
  }
  setSetting(key, value) {
    return this.invoke("dl_set_setting", { key, value: String(value) }).then(checkResp);
  }
}

// Static preview (opening main.html outside the app shell): every call
// fails loudly, so the UI shows its real offline state rather than data
// that does not exist.
class NoBackend {
  constructor() {
    this.live = false;
    this.unavailable = "Tauri is not present in this window";
  }
  _fail() { return Promise.reject(new Error(this.unavailable)); }
  list() { return this._fail(); }
  add() { return this._fail(); }
  act() { return this._fail(); }
  probe() { return this._fail(); }
  detail() { return this._fail(); }
  settings() { return this._fail(); }
  setSetting() { return this._fail(); }
}

const invoke = tauriInvokeFn();
window.fetchline = invoke ? new TauriBackend(invoke) : new NoBackend();
