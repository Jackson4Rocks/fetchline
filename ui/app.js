// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
// fetchline desktop window: views, rendering, dialogs, settings.
//
// Everything on screen comes from the daemon through `window.fetchline`
// (see api.js). No placeholder rows, no invented statistics: if a call
// fails the UI reports it and shows "—".
//
// Rendering is reconciliation-based: a refresh only touches the parts
// whose content actually changed, so the list never re-mounts itself once
// per second (that was visible as flicker).

(() => {
  "use strict";

  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));

  const CATEGORY_ICONS = {
    Video: "i-movie",
    Music: "i-music",
    Images: "i-image",
    Documents: "i-article",
    Applications: "i-apps",
    Archives: "i-archive",
    ISO: "i-disc",
    Other: "i-package",
  };

  const STATUS_LABEL = {
    queued: "Queued",
    active: "Active",
    paused: "Paused",
    completed: "Completed",
    failed: "Failed",
    cancelled: "Cancelled",
  };

  const VIEW_META = {
    home: ["Home", ""],
    all: ["All downloads", ""],
    active: ["Active", ""],
    queued: ["Queued", ""],
    completed: ["Completed", ""],
    failed: ["Failed", ""],
    categories: ["Categories", ""],
    settings: ["Settings", "Preferences stored by the fetchlined daemon"],
  };

  const EMPTY = {
    home: ["Nothing running", "Add a link and Fetchline will queue it here."],
    all: ["No downloads yet", "Add your first link to start a library."],
    active: ["No active transfers", "Running downloads appear here."],
    queued: ["Queue is empty", "Waiting downloads line up here."],
    completed: ["Nothing completed yet", "Finished downloads land here."],
    failed: ["No failures", "Interrupted transfers show up here for a retry."],
  };

  const state = {
    items: [],
    counts: {},
    known: false, // daemon answered at least once
    view: "home",
    search: "",
    settings: null,
    detailId: null,
    detail: null,
    log: new Map(), // id -> [[time, text]] observed in this window
    prevStatus: new Map(),
    lastRefresh: 0,
    refreshing: false,
    lastSettings: 0,
  };

  /* ---------------------------------------------------------------- */
  /* Formatting                                                        */
  /* ---------------------------------------------------------------- */

  function human(bytes, digits = 1) {
    if (bytes === null || bytes === undefined || Number.isNaN(bytes)) return "—";
    const units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let v = Number(bytes);
    let u = 0;
    while (v >= 1024 && u < units.length - 1) {
      v /= 1024;
      u += 1;
    }
    return `${u === 0 ? v : v.toFixed(v >= 100 ? 0 : digits)} ${units[u]}`;
  }

  function speed(bps) {
    if (!bps || bps < 1) return "—";
    return `${human(bps)}/s`;
  }

  function pct(d) {
    if (!d.totalBytes) return null;
    return Math.min(100, (d.downloadedBytes / d.totalBytes) * 100);
  }

  function etaText(d) {
    if (d.status !== "active" || !d.totalBytes || !d.speedBps) return null;
    const left = (d.totalBytes - d.downloadedBytes) / d.speedBps;
    if (!Number.isFinite(left) || left < 0) return null;
    if (left < 60) return `${Math.max(1, Math.round(left))}s left`;
    if (left < 3600) return `${Math.round(left / 60)}m left`;
    const h = Math.floor(left / 3600);
    const m = Math.round((left % 3600) / 60);
    return `${h}h ${m}m left`;
  }

  function domainOf(url) {
    try {
      return new URL(url).host.replace(/^www\./, "");
    } catch {
      return url;
    }
  }

  // Entity table built from character codes: writing literal quote
  // entities inline keeps getting mangled, numeric codes never do.
  function esc(s) {
    return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => {
      const code = c.charCodeAt(0);
      if (code === 38) return "&";
      if (code === 60) return "<";
      if (code === 62) return ">";
      if (code === 34) return String.fromCharCode(38, 35, 51, 52, 59);
      return String.fromCharCode(38, 35, 57, 57, 59);
    });
  }

  const icon = (name, cls = "ic") =>
    `<svg class="${cls}" aria-hidden="true"><use href="#${name}"/></svg>`;

  /* ---------------------------------------------------------------- */
  /* Diff helpers — nothing is rewritten unless it changed             */
  /* ---------------------------------------------------------------- */

  function setHtml(el, html) {
    if (!el) return;
    if (el.dataset.sig === html) return;
    el.innerHTML = html;
    el.dataset.sig = html;
  }

  function setText(el, text) {
    if (!el) return;
    if (el.textContent !== text) el.textContent = text;
  }

  /* ---------------------------------------------------------------- */
  /* Session log (observed transitions only)                           */
  /* ---------------------------------------------------------------- */

  function logLine(id, text) {
    if (!state.log.has(id)) state.log.set(id, []);
    const arr = state.log.get(id);
    arr.push([new Date().toLocaleTimeString([], { hour12: false }), text]);
    if (arr.length > 60) arr.shift();
    if (state.detailId === id) renderDetailLog();
  }

  function observe(items) {
    items.forEach((d) => {
      const prev = state.prevStatus.get(d.id);
      if (prev && prev !== d.status) logLine(d.id, `${prev} → ${d.status}`);
      state.prevStatus.set(d.id, d.status);
    });
  }

  /* ---------------------------------------------------------------- */
  /* Navigation                                                        */
  /* ---------------------------------------------------------------- */

  const LIST_VIEWS = {
    all: null,
    active: ["active"],
    queued: ["queued", "paused"],
    completed: ["completed"],
    failed: ["failed", "cancelled"],
  };

  function switchView(next) {
    state.view = next;
    $$(".nav-item").forEach((b) => {
      if (b.dataset.view === next) b.setAttribute("aria-current", "page");
      else b.removeAttribute("aria-current");
    });
    $$(".view").forEach((v) => {
      const on = v.id === `view-${next}`;
      v.hidden = !on;
      if (on) {
        v.classList.remove("view-enter");
        void v.offsetWidth; // restart the transition
        v.classList.add("view-enter");
      }
    });
    const [title, sub] = VIEW_META[next] || ["", ""];
    setText($("#view-title"), title);
    renderSub();
    render();
  }

  function renderSub() {
    const c = state.counts;
    if (!state.known) {
      setText($("#view-sub"), "Waiting for fetchlined…");
      return;
    }
    const n = (v) => (v === undefined ? "—" : v);
    const map = {
      home: `${n(c.active)} active · ${n(c.queued)} queued · ${n(c.completed)} completed`,
      all: `${n(c.all)} downloads tracked by the daemon`,
      active: `${n(c.active)} transfers running`,
      queued: `${n(c.queued)} waiting in the queue`,
      completed: `${n(c.completed)} finished files`,
      failed: `${n(c.failed)} need attention`,
      categories: `${n(c.all)} downloads grouped by type`,
    };
    setText($("#view-sub"), map[state.view] ?? VIEW_META[state.view][1]);
  }

  /* ---------------------------------------------------------------- */
  /* Rows                                                              */
  /* ---------------------------------------------------------------- */

  function glyphFor(d) {
    const key = d.category || d.filename || "";
    return CATEGORY_ICONS[key] || CATEGORY_ICONS.Other || "i-package";
  }

  function actionsFor(d) {
    const btn = (action, ic, label) =>
      `<button class="ibtn" type="button" data-act="${action}" data-id="${d.id}" title="${label}" aria-label="${label}">${icon(ic)}</button>`;
    switch (d.status) {
      case "active":
        return btn("pause", "i-pause", "Pause") + btn("cancel", "i-close", "Cancel");
      case "paused":
      case "queued":
        return btn("resume", "i-play", "Resume") + btn("cancel", "i-close", "Cancel");
      case "failed":
      case "cancelled":
        return btn("retry", "i-retry", "Retry") + btn("remove", "i-trash", "Remove");
      case "completed":
        return btn("remove", "i-trash", "Remove");
      default:
        return "";
    }
  }

  function rowInner(d) {
    const p = pct(d);
    const eta = etaText(d);
    const status = STATUS_LABEL[d.status] || d.status;
    const sizes = d.totalBytes
      ? `${human(d.downloadedBytes)} / ${human(d.totalBytes)}`
      : human(d.downloadedBytes);

    return `<div class="cell-file">
        <span class="glyph">${icon(glyphFor(d))}</span>
        <div class="file-text">
          <div class="file-name" title="${esc(d.filename)}">${esc(d.filename)}</div>
          <div class="file-meta">
            ${icon("i-link")}
            <span>${esc(d.domain || domainOf(d.url))}</span>
            <span class="sep">·</span>
            <span>${esc(d.category || "Other")}</span>
          </div>
        </div>
      </div>

      <div class="cell-progress">
        <div class="m-progress">
          <div class="m-progress-fill ${d.status}" style="width:${
            p === null ? (d.status === "active" ? 4 : 0) : p.toFixed(1)
          }%"></div>
        </div>
        <div class="progress-text">
          <span class="pct">${p === null ? "—" : `${p.toFixed(1)}%`}</span>
          <span>${esc(status)}</span>
          <span class="sizes">${sizes}</span>
        </div>
      </div>

      <div class="cell-num speed">
        ${d.status === "active" ? speed(d.speedBps) : "—"}
        <span class="sub">${eta ? esc(eta) : "ETA"}</span>
      </div>

      <div class="cell-num">
        ${d.totalBytes ? human(d.totalBytes) : "—"}
        <span class="sub">${esc(d.connections ? `${d.connections} conn` : "")}</span>
      </div>

      <div class="cell-actions">
        ${actionsFor(d)}
        <button class="ibtn" type="button" data-act="details" data-id="${d.id}" title="Details" aria-label="Details">${icon("i-info")}</button>
      </div>`;
  }

  const LIST_HEAD = `<div class="list-head" aria-hidden="true">
        <span>File</span><span>Progress</span><span style="text-align:right">Speed</span>
        <span style="text-align:right">Size</span><span></span>
      </div>`;

  function emptyHtml(title, desc) {
    return `<div class="empty">
      ${icon("i-download")}
      <h3>${esc(title)}</h3>
      <p>${esc(desc)}</p>
      <button class="btn btn-filled" type="button" data-act="open-add" style="margin-top:10px">
        ${icon("i-add")} Add download
      </button>
    </div>`;
  }

  // Reconcile `rows` into `container`: update in place, insert what is new,
  // drop what is gone. Existing rows are never re-created, so no element
  // loses hover/focus and no animation replays on a plain refresh.
  function reconcile(container, rows) {
    const existing = new Map();
    Array.from(container.children).forEach((el) => {
      if (el.classList.contains("row")) existing.set(Number(el.dataset.id), el);
    });
    const seen = new Set();

    rows.forEach((d, i) => {
      const id = Number(d.id);
      seen.add(id);
      const cls = `row st-${d.status}`;
      let el = existing.get(id);
      if (!el) {
        el = document.createElement("article");
        el.className = `${cls} row-enter`;
        el.dataset.id = String(d.id);
        el.dataset.status = d.status;
        el.innerHTML = rowInner(d);
        el.dataset.sig = rowInner(d);
      } else {
        const statusChanged = el.dataset.status !== d.status;
        if (statusChanged) {
          el.dataset.status = d.status;
          el.className = cls;
          el.classList.add("row-changed");
          setTimeout(() => el.classList.remove("row-changed"), 640);
        }
        const html = rowInner(d);
        if (el.dataset.sig !== html) {
          el.innerHTML = html;
          el.dataset.sig = html;
        }
      }
      const current = container.children[i];
      if (current !== el) container.insertBefore(el, current || null);
    });

    Array.from(container.children).forEach((el) => {
      if (el.classList.contains("row") && !seen.has(Number(el.dataset.id))) el.remove();
    });
  }

  // `host` renders `headHtml` above a reconciled row list.
  function paint(host, headHtml, rows, empty) {
    if (!rows.length) {
      host.dataset.mode = "empty";
      setHtml(host, empty ? emptyHtml(empty[0], empty[1]) : "");
      return;
    }
    if (host.dataset.mode !== "shell") {
      host.innerHTML = `<div class="m-head"></div><div class="rows"></div>`;
      host.dataset.mode = "shell";
    }
    setHtml(host.querySelector(".m-head"), headHtml);
    reconcile(host.querySelector(".rows"), rows);
  }

  /* ---------------------------------------------------------------- */
  /* Home                                                              */
  /* ---------------------------------------------------------------- */

  function renderHome() {
    const items = state.items;
    const c = state.counts;
    const known = state.known;

    const active = items.filter((d) => d.status === "active");
    const waiting = items.filter((d) => d.status === "paused" || d.status === "queued");
    const done = items
      .filter((d) => d.status === "completed")
      .slice()
      .sort((a, b) => b.id - a.id);
    const bad = items.filter((d) => d.status === "failed" || d.status === "cancelled");

    const totalBps = active.reduce((s, d) => s + (d.speedBps || 0), 0);

    // Expressive heading built from real state.
    let title = "Your queue";
    let sub = "Segmented transfers, one daemon, no surprises.";
    if (!known) {
      title = "Backend unavailable";
      sub = "Start fetchlined to see live transfers. Nothing below is invented data.";
    } else if (active.length) {
      title = active.length === 1 ? "One transfer in motion" : `${active.length} transfers in motion`;
      sub = waiting.length
        ? `${waiting.length} more waiting in the queue, ${c.completed || 0} finished so far.`
        : `${c.completed || 0} finished, ${c.failed || 0} need attention.`;
    } else if (bad.length) {
      title = "Queue needs attention";
      sub = `${bad.length} transfer${bad.length === 1 ? "" : "s"} failed or was cancelled. Retry them from the list below.`;
    } else if (items.length) {
      title = "Queue is clear";
      sub = `Nothing running right now — ${c.completed || 0} completed downloads on disk.`;
    }
    setText($("#hero-title"), title);
    setText($("#hero-sub"), sub);

    setText($("#hero-speed"), totalBps ? human(totalBps) : "0");
    setText($("#hero-speed-unit"), totalBps ? "MiB/s" : "idle");

    // Meter: bytes in flight vs their total, not a decorative gradient.
    const bytes = active.reduce((s, d) => s + (d.downloadedBytes || 0), 0);
    const total = active.reduce((s, d) => s + (d.totalBytes || 0), 0);
    const fill = $("#hero-meter-fill");
    const cls = `m-progress-fill ${total && bytes >= total ? "completed" : ""}`;
    if (fill.className !== cls) fill.className = cls;
    const w = total ? `${Math.min(100, (bytes / total) * 100).toFixed(1)}%` : "0%";
    if (fill.style.width !== w) fill.style.width = w;

    // Compact stats strip (real values only).
    const stats = [
      ["i-download", known ? c.all ?? 0 : "—", "Tracked"],
      ["i-active", known ? c.active ?? 0 : "—", "Active"],
      ["i-queued", known ? c.queued ?? 0 : "—", "Queued"],
      ["i-completed", known ? c.completed ?? 0 : "—", "Completed"],
      ["i-failed", known ? c.failed ?? 0 : "—", "Failed"],
      ["i-storage", known ? human(items.reduce((s, d) => s + (d.downloadedBytes || 0), 0)) : "—", "Transferred"],
    ];
    setHtml(
      $("#home-stats"),
      stats
        .map(([ic, v, l]) => `<span class="stat">${icon(ic)}<b>${esc(String(v))}</b> ${esc(l)}</span>`)
        .join("")
    );

    // Queue summary card.
    const qrows = [
      ["i-active", "Running", known ? c.active ?? 0 : "—"],
      ["i-queued", "Waiting", known ? c.queued ?? 0 : "—"],
      ["i-completed", "Completed", known ? c.completed ?? 0 : "—"],
      ["i-failed", "Failed", known ? c.failed ?? 0 : "—"],
    ];
    setHtml(
      $("#queue-rows"),
      qrows
        .map(
          ([ic, k, v]) =>
            `<div class="queue-row">${icon(ic)}<span>${k}</span><span class="value">${esc(String(v))}</span></div>`
        )
        .join("")
    );

    // Transfer slots (daemon runs MAX_ACTIVE concurrently).
    const busy = active.length;
    setHtml(
      $("#cap-dots"),
      known
        ? Array.from({ length: 6 }, (_, i) =>
            `<span class="cap-dot ${i < busy ? "on" : ""}">${i + 1}</span>`
          ).join("")
        : `<span class="cap-dot">—</span>`
    );
    setText(
      $("#cap-legend"),
      known
        ? `${busy} of 3 slots busy · ${active.length + waiting.length} downloads in flight`
        : "Daemon unreachable"
    );

    setHtml(
      $("#daemon-rows"),
      [
        ["i-lock", "Socket", known ? "connected" : "unreachable"],
        ["i-speed", "Limit", state.settings ? limitText(state.settings.speedLimitBps) : "—"],
        ["i-info", "Rows", known ? `${items.length} tracked` : "—"],
      ]
        .map(
          ([ic, k, v]) =>
            `<div class="queue-row">${icon(ic)}<span>${k}</span><span class="value">${esc(v)}</span></div>`
        )
        .join("")
    );

    // Sections
    const failHead = $("#home-fail-head");
    if (failHead) failHead.hidden = !bad.length;

    if (known) {
      paint($("#home-active"), "", active, EMPTY.home);
      setHtml($("#home-active-meta"), active.length ? `${active.length} running` : "");
      paint($("#home-done"), "", done.slice(0, 4), null);
      setHtml($("#home-done-meta"), done.length ? `${done.length} total` : "");
      paint($("#home-fail"), "", bad.slice(0, 4), null);
      setHtml($("#home-fail-meta"), bad.length ? `${bad.length} total` : "");
    } else {
      paint($("#home-active"), "", [], EMPTY.home);
      setHtml($("#home-active-meta"), "");
      paint($("#home-done"), "", [], null);
      setHtml($("#home-done-meta"), "");
      paint($("#home-fail"), "", [], null);
      setHtml($("#home-fail-meta"), "");
    }
  }

  /* ---------------------------------------------------------------- */
  /* List / categories / settings renderers                            */
  /* ---------------------------------------------------------------- */

  function matches(d) {
    if (!state.search) return true;
    const q = state.search.toLowerCase();
    return (
      (d.filename || "").toLowerCase().includes(q) ||
      (d.url || "").toLowerCase().includes(q) ||
      (d.domain || "").toLowerCase().includes(q) ||
      (d.category || "").toLowerCase().includes(q)
    );
  }

  function renderList(view) {
    const host = $("#view-" + view);
    const allowed = LIST_VIEWS[view];
    const rows = state.items.filter(
      (d) => (!allowed || allowed.includes(d.status)) && matches(d)
    );
    if (!state.known) {
      host.dataset.mode = "empty";
      setHtml(host, emptyHtml("Backend unavailable", "Start fetchlined, then press Retry in the banner above."));
      return;
    }
    const head = rows.length
      ? `<div class="section-head" style="margin-top:8px">
           <h2>${esc(VIEW_META[view][0])}</h2>
           <span class="meta">${rows.length} item${rows.length === 1 ? "" : "s"}${
             state.search ? " matching search" : ""
           }</span>
         </div>${LIST_HEAD}`
      : "";
    paint(host, head, rows, EMPTY[view]);
  }

  function renderCategories() {
    const known = state.known;
    const groups = new Map();
    state.items
      .filter(matches)
      .forEach((d) => {
        const k = d.category || "Other";
        if (!groups.has(k)) groups.set(k, { count: 0, bytes: 0, active: 0, failed: 0 });
        const g = groups.get(k);
        g.count += 1;
        g.bytes += d.downloadedBytes || 0;
        if (d.status === "active") g.active += 1;
        if (d.status === "failed") g.failed += 1;
      });
    const rows = [...groups.entries()].sort((a, b) => b[1].count - a[1].count);

    setText($("#cat-meta"), known ? `${rows.length} ${rows.length === 1 ? "category" : "categories"}` : "—");
    setHtml(
      $("#cat-list"),
      rows.length
        ? rows
            .map(([name, g]) => {
              const status = g.active
                ? ["chip-active", `${g.active} running`]
                : g.failed
                  ? ["chip-failed", `${g.failed} failed`]
                  : ["chip-completed", "idle"];
              return `<article class="m-list-item cat-item">
                <span class="glyph glyph-category">${icon(CATEGORY_ICONS[name] || "i-folder")}</span>
                <div class="m-list-content">
                  <div class="m-list-headline">${esc(name)}</div>
                  <div class="m-list-support">${esc(human(g.bytes))} transferred</div>
                </div>
                <div class="m-list-trailing">
                  <span class="chip">${g.count} item${g.count === 1 ? "" : "s"}</span>
                  <span class="chip ${status[0]}"><span class="chip-dot"></span>${status[1]}</span>
                </div>
              </article>`;
            })
            .join("")
        : emptyHtml(
            known ? "No categories yet" : "Backend unavailable",
            known
              ? "Downloads are grouped by file type."
              : "Start fetchlined, then press Retry in the banner above."
          )
    );
  }

  function renderBadges() {
    const c = state.counts;
    const map = { all: c.all ?? 0, active: c.active ?? 0, queued: c.queued ?? 0, failed: c.failed ?? 0 };
    $$("[data-badge]").forEach((el) => {
      const v = map[el.dataset.badge];
      if (v && v > 0) {
        setText(el, v > 99 ? "99+" : String(v));
        el.hidden = false;
      } else {
        el.hidden = true;
      }
    });
  }

  /* ---------------------------------------------------------------- */
  /* Settings                                                          */
  /* ---------------------------------------------------------------- */

  const LIMIT_MAX_INDEX = 60;

  function limitBps(i) {
    return i <= 0 ? 0 : Math.round(131072 * Math.pow(2, (i - 1) / 4));
  }

  function limitIndex(bps) {
    if (!bps) return 0;
    let best = 0;
    let bd = Infinity;
    for (let i = 1; i <= LIMIT_MAX_INDEX; i += 1) {
      const d = Math.abs(Math.log(limitBps(i) / bps));
      if (d < bd) {
        bd = d;
        best = i;
      }
    }
    return best;
  }

  function limitText(bps) {
    return bps ? `${human(bps)}/s` : "Unlimited";
  }

  function paintSlider() {
    const el = $("#set-limit");
    const i = Number(el.value);
    el.style.setProperty("--fill", `${(i / LIMIT_MAX_INDEX) * 100}%`);
    setText($("#limit-chip"), limitText(limitBps(i)));
  }

  function renderSettings() {
    const s = state.settings;
    const dir = $("#set-dir");
    if (!s) {
      if (document.activeElement !== dir && dir.value) dir.value = "";
      dir.placeholder = state.known ? "default" : "backend unavailable";
      return;
    }
    if (document.activeElement !== dir && dir.value !== (s.downloadDir || "")) {
      dir.value = s.downloadDir || "";
    }
    setSegmented("#set-connections", String(s.connections ?? 8));
    const slider = $("#set-limit");
    if (document.activeElement !== slider) {
      const idx = limitIndex(s.speedLimitBps);
      if (Number(slider.value) !== idx) slider.value = idx;
    }
    paintSlider();
  }

  function setSegmented(sel, value) {
    $$(sel + " button").forEach((b) => {
      const want = b.dataset.value === value;
      const has = b.getAttribute("aria-pressed") === "true";
      if (want !== has) {
        if (want) b.setAttribute("aria-pressed", "true");
        else b.removeAttribute("aria-pressed");
      }
    });
  }

  function pressedValue(sel) {
    const b = $(sel + ' button[aria-pressed="true"]');
    return b ? b.dataset.value : null;
  }

  function applyTheme() {
    const scheme = localStorage.getItem("fetchline.scheme") || "dark";
    const accent = localStorage.getItem("fetchline.accent") || "default";
    document.body.dataset.scheme = scheme;
    document.body.dataset.accent = accent;
    setSegmented("#set-scheme", scheme);
    setSegmented("#set-accent", accent);
  }

  /* ---------------------------------------------------------------- */
  /* Detail sheet                                                      */
  /* ---------------------------------------------------------------- */

  const RING_C = 2 * Math.PI * 52;

  function verificationHtml(d) {
    const v = d && (d.verification || d.verify);
    if (v && v.state === "verified")
      return `<div class="verify ok">${icon("i-check")}<div><b>Checksum verified</b><br>SHA-256 matches the expected value.</div></div>`;
    if (v && (v.state === "failed" || v.state === "mismatch"))
      return `<div class="verify bad">${icon("i-warning")}<div><b>Checksum mismatch</b><br>The downloaded bytes do not match the expected SHA-256.</div></div>`;
    if (d && d.sha256)
      return `<div class="verify">${icon("i-lock")}<div><b>SHA-256 expected</b><br><code>${esc(
        String(d.sha256).slice(0, 32)
      )}…</code> — verified once the transfer completes.</div></div>`;
    return `<div class="verify">${icon("i-info")}<div><b>No checksum provided</b><br>The server or the add request did not supply a SHA-256 value.</div></div>`;
  }

  function renderDetailLog() {
    const host = $("#detail-log");
    if (!host) return;
    const lines = state.log.get(state.detailId) || [];
    setHtml(
      host,
      lines.length
        ? lines.map(([t, msg]) => `<div><b>${esc(t)}</b> ${esc(msg)}</div>`).join("")
        : `<div>No state changes observed in this window yet.</div>`
    );
    host.scrollTop = host.scrollHeight;
  }

  function detailSegs(d) {
    return (state.detail && state.detail.segments) || [];
  }

  function renderDetail() {
    const d = state.detail && state.detail.download;
    if (!d) return;
    const p = pct(d);

    setText($("#detail-title"), d.filename);
    setText(
      $("#detail-sub"),
      `${d.domain || domainOf(d.url)} · ${STATUS_LABEL[d.status] || d.status} · ${d.url}`
    );

    const arc = $("#detail-arc");
    arc.setAttribute("stroke-dasharray", String(RING_C));
    arc.setAttribute("stroke-dashoffset", String(RING_C * (1 - (p || 0) / 100)));
    const arcCls = `arc ${d.status}`;
    if (arc.getAttribute("class") !== arcCls) arc.setAttribute("class", arcCls);
    setText($("#detail-pct"), p === null ? "—" : `${p.toFixed(1)}%`);

    setHtml(
      $("#detail-facts"),
      [
        ["Status", STATUS_LABEL[d.status] || d.status],
        ["Size", d.totalBytes ? `${human(d.downloadedBytes)} / ${human(d.totalBytes)}` : human(d.downloadedBytes)],
        ["Speed", d.status === "active" ? speed(d.speedBps) : "—"],
        ["ETA", etaText(d) || "—"],
        ["Connections", String(d.connections ?? "—")],
        ["Category", d.category || "Other"],
        ["Source", d.domain || domainOf(d.url)],
        ["Destination", d.output || "—"],
      ]
        .map(
          ([k, v]) =>
            `<div class="fact"><div class="k">${esc(k)}</div><div class="v" title="${esc(v)}">${esc(v)}</div></div>`
        )
        .join("")
    );

    // Structural blocks only rebuild when their structure changes.
    const segs = detailSegs(d);
    const blockSig = [d.status, segs.length, d.error ? 1 : 0].join("|");
    const blocks = $("#detail-blocks");
    if (blocks.dataset.sig !== blockSig) {
      const segHtml = segs
        .map((s) => {
          const total = s.total || s.end - s.start + 1;
          const done = s.done ?? 0;
          const q = total ? (done / total) * 100 : 0;
          return `<div class="seg">
            <span>Seg ${s.index + 1}</span>
            <div class="m-progress"><div class="m-progress-fill ${
              q >= 100 ? "completed" : ""
            }" style="width:${q.toFixed(1)}%"></div></div>
            <span class="pct">${q.toFixed(0)}%</span>
          </div>`;
        })
        .join("");

      const out = [];
      if (d.error) {
        out.push(`<div class="card" style="background:var(--md-palette-error-container);color:var(--md-palette-on-error-container)">
          <div class="card-section-title">Last error</div>
          <div style="font:var(--md-sys-typescale-body-m)">${esc(d.error)}</div>
        </div>`);
      }
      out.push(`<div class="card card-filled">
        <div class="card-section-title">Segments</div>
        <div class="segments">${
          segHtml ||
          `<div class="m-list-support">No segment state yet — the daemon writes it as bytes land.</div>`
        }</div>
      </div>`);
      out.push(`<div class="card card-filled">
        <div class="card-section-title">Verification</div>
        ${verificationHtml(d)}
      </div>`);
      out.push(`<div class="card card-filled">
        <div class="card-section-title">Session log</div>
        <p class="m-list-support" style="margin-bottom:10px">Transitions observed by this window.</p>
        <div class="log" id="detail-log"></div>
      </div>`);
      blocks.innerHTML = out.join("");
      blocks.dataset.sig = blockSig;
      renderDetailLog();
    }

    // Contextual actions for this state.
    const acts = [];
    const add = (action, label, cls) =>
      acts.push(`<button class="btn ${cls}" type="button" data-act="${action}" data-id="${d.id}">${label}</button>`);
    if (d.status === "active") {
      add("pause", "Pause", "btn-tonal");
      add("cancel", "Cancel", "btn-outlined btn-danger");
    } else if (d.status === "paused" || d.status === "queued") {
      add("resume", "Resume", "btn-filled");
      add("cancel", "Cancel", "btn-outlined btn-danger");
    } else if (d.status === "failed" || d.status === "cancelled") {
      add("retry", "Retry", "btn-filled");
      add("remove", "Remove", "btn-outlined btn-danger");
    } else if (d.status === "completed") {
      add("remove", "Remove from list", "btn-tonal");
    }
    setHtml(
      $("#detail-actions"),
      `<span class="spacer"></span>` +
        acts.join("") +
        `<button class="btn btn-text" type="button" data-act="close-detail">Close</button>`
    );
  }

  async function openDetail(id) {
    state.detailId = id;
    $("#detail-scrim").hidden = false;
    const blocks = $("#detail-blocks");
    delete blocks.dataset.sig; // force a rebuild for this download
    try {
      state.detail = await window.fetchline.detail(id);
    } catch (e) {
      const fallback = state.items.find((d) => d.id === id);
      if (!fallback) {
        closeDetail();
        snack(`Detail failed: ${e.message}`);
        return;
      }
      state.detail = { download: fallback, segments: [] };
    }
    renderDetail();
  }

  function closeDetail() {
    $("#detail-scrim").hidden = true;
    state.detailId = null;
    state.detail = null;
  }

  /* ---------------------------------------------------------------- */
  /* Snackbar                                                          */
  /* ---------------------------------------------------------------- */

  let snackTimer = null;
  function snack(text, actionLabel, onAction) {
    const bar = $("#snackbar");
    setText($("#snack-text"), text);
    const btn = $("#snack-action");
    if (actionLabel) {
      btn.hidden = false;
      btn.textContent = actionLabel;
      btn.onclick = () => {
        bar.hidden = true;
        onAction && onAction();
      };
    } else {
      btn.hidden = true;
      btn.onclick = null;
    }
    bar.hidden = false;
    clearTimeout(snackTimer);
    snackTimer = setTimeout(() => (bar.hidden = true), 4200);
  }

  /* ---------------------------------------------------------------- */
  /* Actions                                                           */
  /* ---------------------------------------------------------------- */

  async function act(action, id) {
    const label =
      { pause: "paused", resume: "resumed", cancel: "cancelled", retry: "retried", remove: "removed" }[
        action
      ] || action;
    logLine(id, `user: ${action}`);
    try {
      await window.fetchline.act(action, id);
      if (state.detailId === id) {
        if (action === "remove") closeDetail();
        else {
          try {
            state.detail = await window.fetchline.detail(id);
          } catch {
            /* keep the previous snapshot */
          }
          renderDetail();
        }
      }
      snack(`Download #${id} ${label}`);
      await refresh(true);
    } catch (e) {
      snack(`${action} failed: ${e.message}`);
      await refresh(true);
    }
  }

  /* ---------------------------------------------------------------- */
  /* Add download                                                      */
  /* ---------------------------------------------------------------- */

  let probeTimer = null;

  function openAdd() {
    $("#add-scrim").hidden = false;
    $("#add-url").value = "";
    $("#add-filename").value = "";
    const hint = $("#add-url-hint");
    hint.classList.remove("error");
    hint.querySelector("span").textContent = "Only http and https links are supported.";
    setSegmented("#add-connections", String(state.settings?.connections ?? 8));
    if (state.settings && state.settings.downloadDir && !$("#add-dest").value) {
      $("#add-dest").value = state.settings.downloadDir;
    }
    setTimeout(() => $("#add-url").focus(), 60);
  }

  function closeAdd() {
    $("#add-scrim").hidden = true;
  }

  async function probe() {
    const url = $("#add-url").value.trim();
    const hint = $("#add-url-hint");
    const span = hint.querySelector("span");
    if (!url.startsWith("http")) {
      hint.classList.remove("error");
      span.textContent = "Only http and https links are supported.";
      return;
    }
    span.textContent = "Checking the server…";
    try {
      const r = await window.fetchline.probe(url);
      const p = r.probe || r;
      const parts = [];
      if (p.filename) parts.push(p.filename);
      if (p.totalBytes) parts.push(human(p.totalBytes));
      parts.push(p.supportsRanges ? "range requests" : "single connection");
      if (p.domain) parts.push(p.domain);
      span.textContent = `Server says: ${parts.join(" · ")}`;
      hint.classList.remove("error");
      if (p.filename && !$("#add-filename").value) $("#add-filename").value = p.filename;
    } catch (e) {
      hint.classList.add("error");
      span.textContent = `Probe failed: ${e.message}`;
    }
  }

  async function submitAdd(ev) {
    ev.preventDefault();
    const url = $("#add-url").value.trim();
    if (!url) return;
    const btn = $("#add-start");
    btn.disabled = true;
    const prev = btn.innerHTML;
    btn.textContent = "Starting…";
    try {
      const r = await window.fetchline.add({
        url,
        filename: $("#add-filename").value.trim() || null,
        dir: $("#add-dest").value.trim() || null,
        category: $("#add-category").value,
        connections: Number(pressedValue("#add-connections") || 8),
        sha256: null,
      });
      const id = Array.isArray(r) ? r[0]?.id : r.id;
      logLine(id, "added by user");
      closeAdd();
      snack(id ? `Download #${id} queued` : "Download queued");
      await refresh(true);
    } catch (e) {
      snack(`Add failed: ${e.message}`);
    } finally {
      btn.disabled = false;
      btn.innerHTML = prev;
    }
  }

  /* ---------------------------------------------------------------- */
  /* Refresh loop                                                      */
  /* ---------------------------------------------------------------- */

  function computeCounts(items) {
    const c = { all: items.length, active: 0, queued: 0, completed: 0, failed: 0 };
    items.forEach((d) => {
      if (d.status === "active") c.active += 1;
      else if (d.status === "queued" || d.status === "paused") c.queued += 1;
      else if (d.status === "completed") c.completed += 1;
      else if (d.status === "failed" || d.status === "cancelled") c.failed += 1;
    });
    return c;
  }

  function render() {
    renderBadges();
    renderSub();
    if (state.view === "home") renderHome();
    else if (LIST_VIEWS[state.view]) renderList(state.view);
    else if (state.view === "categories") renderCategories();
    else if (state.view === "settings") renderSettings();
    if (state.detailId && state.detail) {
      const cur = state.items.find((d) => d.id === state.detailId);
      if (cur) {
        const same = cur.status === state.detail.download.status;
        state.detail.download = { ...state.detail.download, ...cur };
        if (!same) renderDetail();
        else renderDetail();
      }
    }
  }

  async function refresh(force = false) {
    const now = Date.now();
    // One in-flight call, at most ~1/sec: the app shell and the interval
    // both ask for refreshes, and two full renders per second is wasted.
    if (state.refreshing || (!force && now - state.lastRefresh < 900)) return;
    state.refreshing = true;
    state.lastRefresh = now;
    try {
      const res = await window.fetchline.list();
      const items = (res && res.downloads) || res || [];
      state.items = items;
      state.counts = computeCounts(items);
      state.known = true;
      $("#banner").hidden = true;
      observe(items);
    } catch (e) {
      state.known = false;
      $("#banner").hidden = false;
      setText($("#banner-hint"), `${e.message} · start fetchlined, then retry`);
    } finally {
      state.refreshing = false;
    }
    render();
  }

  async function loadSettings() {
    const now = Date.now();
    if (now - state.lastSettings < 3000) return;
    state.lastSettings = now;
    try {
      const r = await window.fetchline.settings();
      state.settings = r.settings || r;
      renderSettings();
      if (state.view === "home") renderHome();
    } catch {
      if (state.settings) {
        state.settings = null;
        renderSettings();
      }
    }
  }

  /* ---------------------------------------------------------------- */
  /* Wiring                                                            */
  /* ---------------------------------------------------------------- */

  function boot() {
    applyTheme();

    document.addEventListener("fetchline:update", () => refresh());
    setInterval(() => refresh(), 1000);
    setInterval(loadSettings, 5000);
    refresh(true);
    loadSettings();

    // Navigation
    document.addEventListener("click", (ev) => {
      const nav = ev.target.closest(".nav-item");
      if (nav && nav.dataset.view) {
        switchView(nav.dataset.view);
        return;
      }
      const goto = ev.target.closest("[data-goto]");
      if (goto) {
        switchView(goto.dataset.goto);
        return;
      }
      const actBtn = ev.target.closest("[data-act]");
      if (actBtn) {
        const { act: action, id } = actBtn.dataset;
        if (action === "open-add") return openAdd();
        if (action === "close-detail") return closeDetail();
        if (action === "details") return openDetail(Number(id));
        return act(action, Number(id));
      }
      // Open details by clicking a row body.
      const row = ev.target.closest(".row");
      if (row && !ev.target.closest("button")) openDetail(Number(row.dataset.id));
    });

    // Search
    $("#search").addEventListener("input", (e) => {
      const v = e.target.value.trim();
      if (v === state.search) return;
      state.search = v;
      render();
    });

    // Add dialog
    $("#btn-add").addEventListener("click", openAdd);
    $("#hero-add").addEventListener("click", openAdd);
    $("#add-close").addEventListener("click", closeAdd);
    $("#add-cancel").addEventListener("click", closeAdd);
    $("#add-form").addEventListener("submit", submitAdd);
    $("#add-url").addEventListener("input", () => {
      clearTimeout(probeTimer);
      probeTimer = setTimeout(probe, 500);
    });
    $("#add-connections").addEventListener("click", (e) => {
      const b = e.target.closest("button[data-value]");
      if (b) setSegmented("#add-connections", b.dataset.value);
    });

    // Detail dialog
    $("#detail-close").addEventListener("click", closeDetail);

    // Scrim click closes
    $$(".scrim").forEach((s) =>
      s.addEventListener("mousedown", (e) => {
        if (e.target === s) s.hidden = true;
      })
    );
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        $("#add-scrim").hidden = true;
        closeDetail();
      }
      if (e.key === "/" && document.activeElement !== $("#search")) {
        e.preventDefault();
        $("#search").focus();
      }
    });

    // Banner retry
    $("#banner-retry").addEventListener("click", () => {
      state.lastRefresh = 0;
      refresh(true);
      loadSettings();
    });

    // Settings controls
    $("#set-connections").addEventListener("click", async (e) => {
      const b = e.target.closest("button[data-value]");
      if (!b || !state.settings) return;
      setSegmented("#set-connections", b.dataset.value);
      try {
        await window.fetchline.setSetting("connections", b.dataset.value);
        state.settings.connections = Number(b.dataset.value);
        snack(`Default connections: ${b.dataset.value}`);
      } catch (err) {
        snack(`Could not save: ${err.message}`);
        renderSettings();
      }
    });

    $("#set-dir-save").addEventListener("click", async () => {
      const v = $("#set-dir").value.trim();
      if (!v) return;
      try {
        await window.fetchline.setSetting("download_dir", v);
        if (state.settings) state.settings.downloadDir = v;
        snack("Download location saved");
      } catch (err) {
        snack(`Could not save: ${err.message}`);
      }
      state.lastSettings = 0;
      loadSettings();
    });

    $("#set-limit").addEventListener("input", paintSlider);
    $("#set-limit").addEventListener("change", async (e) => {
      const bps = limitBps(Number(e.target.value));
      try {
        await window.fetchline.setSetting("speed_limit_bps", String(bps));
        if (state.settings) state.settings.speedLimitBps = bps;
        snack(`Speed limit: ${limitText(bps)}`);
        paintSlider();
      } catch (err) {
        snack(`Could not save: ${err.message}`);
        renderSettings();
      }
    });

    $("#set-scheme").addEventListener("click", (e) => {
      const b = e.target.closest("button[data-value]");
      if (!b) return;
      localStorage.setItem("fetchline.scheme", b.dataset.value);
      applyTheme();
    });

    $("#set-accent").addEventListener("click", (e) => {
      const b = e.target.closest("button[data-value]");
      if (!b) return;
      localStorage.setItem("fetchline.accent", b.dataset.value);
      applyTheme();
    });

    switchView("home");
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot);
  else boot();
})();
