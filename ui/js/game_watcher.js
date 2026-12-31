// ZM Core v3.3 -- game_watcher.js
// FIX #230 (Choice 2-B): Automatic Game Watcher, Playtime Ledger & Time-to-Finish Tracker UI.
//   - Mounts "Game Watcher (Playtime & Finished)" sub-tab inside My Games (#page-games) plus a live
//     Now-Playing / Post-Session Completion banner on Home (#page-home).
//   - Auto-syncs My Games + Offline Games seeds to Rust, auto-discovers newly launched PC games,
//     tracks active hours (with 15m KB/Mouse + XInput Gamepad AFK pause), and records exact Time-to-Finish.
(function () {
"use strict";

const CSS = `
.gw-subnav { display:flex; align-items:center; justify-content:space-between; flex-wrap:wrap; gap:8px; margin-bottom:10px; }
.gw-kpis { display:grid; grid-template-columns:repeat(auto-fit,minmax(160px,1fr)); gap:8px; }
.gw-kpi { background:rgba(255,255,255,0.025); border:1px solid var(--line); border-radius:var(--radius); padding:9px 11px; display:flex; flex-direction:column; gap:2px; }
.gw-kpi-val { font-size:16px; font-weight:800; font-family:var(--font-mono); color:var(--ink); }
.gw-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(min(100%,280px),1fr)); gap:10px; }
.gw-card { background:rgba(255,255,255,0.028); border:1px solid var(--line); border-radius:var(--radius); padding:10px 12px; display:flex; flex-direction:column; gap:8px; }
.gw-card.done { border-color:rgba(34,197,94,0.52); background:rgba(34,197,94,0.05); }
.gw-card.live { border-color:var(--accent); background:rgba(var(--accent-rgb),0.07); }
.gw-pill { display:inline-flex; align-items:center; gap:5px; padding:2px 7px; border-radius:5px; font-size:10.5px; font-weight:700; border:1px solid var(--line); }
.gw-pill.done { color:#4ade80; border-color:rgba(34,197,94,0.5); background:rgba(34,197,94,0.12); }
.gw-pill.live { color:var(--accent); border-color:rgba(var(--accent-rgb),0.55); background:rgba(var(--accent-rgb),0.12); }
.gw-pill.auto { color:#38bdf8; border-color:rgba(56,189,248,0.45); background:rgba(56,189,248,0.10); }
.gw-banner { border:1px solid rgba(var(--accent-rgb),0.55); background:rgba(var(--accent-rgb),0.08); border-radius:var(--radius); padding:9px 12px; display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:8px; margin-bottom:10px; }
`;

let subTab = "library"; // "library" | "watcher"
let filterMode = "all"; // "all" | "playing" | "finished" | "discovered"
let editingKey = "";
let finishingKey = "";
let report = {
  active: { active: false, key: "", name: "", session_seconds: 0, total_seconds: 0, is_afk: false },
  prompt: null,
  entries: [],
  total_tracked_seconds: 0,
  finished_count: 0
};

const $ = (id) => document.getElementById(id);
const escH = (s) => (typeof window.esc === "function"
  ? window.esc(s)
  : String(s == null ? "" : s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/\x27/g, "&#39;"));

const tryRust = async (cmd, args) => {
  const r = await window.rustTry(cmd, args);
  if (r && r.ok) return { ok: true, value: r.value, error: "" };
  const e = r && r.error;
  return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};

function fmtDuration(sec) {
  const s = Math.max(0, Number(sec) || 0);
  if (s < 60) return s > 0 ? "< 1m" : "0m";
  const totalMins = Math.floor(s / 60);
  const hrs = Math.floor(totalMins / 60);
  const mins = totalMins % 60;
  if (hrs === 0) return mins + "m";
  return mins > 0 ? (hrs + "h " + mins + "m") : (hrs + "h");
}

function injectCss() {
  if ($("zm-gw-css")) return;
  const st = document.createElement("style");
  st.id = "zm-gw-css";
  st.textContent = CSS;
  document.head.appendChild(st);
}

async function syncLibrarySeedsToRust() {
  if (!window.isRustEngine()) return;
  const seeds = [];
  const offTitles = new Set(
    (state.offlineGames || [])
      .map((og) => String((og && og.name) || "").trim().toLowerCase())
      .filter(Boolean)
  );
  (state.games || []).forEach((g) => {
    if (g && g.id && g.name && g.path) {
      // FIX #286/#303: story games (or titles also listed in Offline Games without manual online override) stay "offline" so Mark Finished stays available.
      const inStoryLib = !g.manualOnlineOverride && offTitles.has(String(g.name).trim().toLowerCase());
      const isOff = g.online === false || inStoryLib;
      seeds.push({ id: String(g.id), name: String(g.name), path: String(g.path), kind: isOff ? "offline" : "online" });
    }
  });
  (state.offlineGames || []).forEach((g) => {
    if (g && g.id && g.name && g.path) {
      seeds.push({ id: String(g.id), name: String(g.name), path: String(g.path), kind: "offline" });
    }
  });
  await tryRust("sync_watched_library", { seeds: seeds });
}

async function refreshWatcherReport() {
  if (!window.isRustEngine()) return;
  const r = await tryRust("get_game_watcher_report");
  if (r.ok && r.value) {
    report = r.value;
    renderHomeWatcherBanner();
    updateSubNavLivePill();
    if (state.activePage === "games" && subTab === "watcher" && !editingKey && !finishingKey) {
      renderWatcherPanel();
    }
  }
}

function renderBannerHtml(act, pr) {
  const blocks = [];
  if (act && act.active) {
    blocks.push(
      `<div class="gw-banner">` +
      `<div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">` +
      `<span class="gw-pill live">${act.is_afk ? "AFK Paused" : "Playing Now"}</span>` +
      `<strong dir="auto">${escH(act.name)}</strong>` +
      `<span class="sec-sub">Session: <strong>${fmtDuration(act.session_seconds)}</strong> &middot; Total: <strong>${fmtDuration(act.total_seconds)}</strong></span></div>` +
      `<button type="button" class="btn btn-sm" data-gw="openWatcher">Open Game Watcher</button></div>`
    );
  }
  if (pr && pr.key) {
    blocks.push(
      `<div class="gw-banner" style="border-color:rgba(34,197,94,0.55);background:rgba(34,197,94,0.08);">` +
      `<div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">` +
      `<span class="gw-pill done">Session Complete</span>` +
      `<span dir="auto">Closed <strong>${escH(pr.name)}</strong> (${fmtDuration(pr.session_seconds)} session &middot; ${fmtDuration(pr.total_seconds)} total). Did you finish / beat the game?</span></div>` +
      `<div style="display:flex;gap:6px;">` +
      `<button type="button" class="btn btn-accent btn-sm" data-gw="quickFinishPrompt" data-key="${escH(pr.key)}">Mark Finished (${fmtDuration(pr.total_seconds)})</button>` +
      `<button type="button" class="btn btn-sm" data-gw="dismissPrompt" data-key="${escH(pr.key)}">Not Yet</button></div></div>`
    );
  }
  return blocks.join("");
}

function todayCardHtml() {
  const all = Array.isArray(report.today_games) ? report.today_games : [];
  const gaming = all.reduce((n, g) => n + (Number(g.seconds) || 0), 0);
  const games = all.filter((g) => g.seconds >= 1800);
  const top = games.length ? games[0].seconds : 1;
  const rows = games.map((g, i) =>
    `<div style="display:flex;align-items:center;gap:8px;">` +
    `<span dir="auto" style="flex:0 0 34%;font-size:12px;font-weight:600;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">${escH(g.name)}</span>` +
    `<div class="pbar" style="flex:1;"><div class="pbar-fill" style="width:${Math.max(4, Math.round(g.seconds / top * 100))}%;"></div></div>` +
    `<span style="font-family:var(--font-mono);font-size:11.5px;min-width:58px;text-align:right;">${fmtDuration(g.seconds)}</span>` +
    `${i === 0 ? '<span class="gw-pill live">Most played</span>' : ""}</div>`
  ).join("") || `<div class="sec-sub">No game has reached 30 minutes yet today.</div>`;
  return `<div class="card" style="display:flex;flex-direction:column;gap:9px;margin-bottom:10px;">` +
    `<div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;"><span class="sec-title">Today</span>` +
    `<span class="sec-sub">Screen time <strong>${fmtDuration(report.today_screen_seconds)}</strong> &middot; Gaming <strong>${fmtDuration(gaming)}</strong></span></div>${rows}</div>`;
}

// FIX #258: the last seven days. The whole bar is screen time, the coloured part is gaming.
function weekCardHtml() {
  const saved = Array.isArray(report.week) ? report.week : [];
  const days = [];
  for (let back = 6; back >= 0; back--) {
    const d = new Date();
    d.setDate(d.getDate() - back);
    const hit = saved.find((x) => x.date === window.localIsoDate(d)) || {};
    const gaming = Number(hit.game_seconds) || 0;
    const total = Math.max(Number(hit.screen_seconds) || 0, gaming);
    days.push({ name: d.toLocaleDateString("en-US", { weekday: "short" }), gaming: gaming, total: total });
  }
  const tallest = Math.max(1, ...days.map((d) => d.total));
  const bars = days.map((d) => {
    const full = Math.round(d.total / tallest * 70);
    const game = d.total ? Math.round(d.gaming / d.total * full) : 0;
    return `<div title="Screen ${fmtDuration(d.total)}, gaming ${fmtDuration(d.gaming)}" style="flex:1;display:flex;flex-direction:column;align-items:center;gap:4px;">` +
      `<div style="height:70px;width:100%;display:flex;align-items:flex-end;"><div style="width:100%;height:${full}px;background:rgba(255,255,255,0.14);border-radius:5px;overflow:hidden;display:flex;align-items:flex-end;">` +
      `<div style="width:100%;height:${game}px;background:var(--accent);"></div></div></div>` +
      `<span class="sec-sub" style="font-size:10.5px;">${d.name}</span></div>`;
  }).join("");
  const current = Number(report.break_minutes) || 0;
  const choices = [[0, "Off"], [60, "1 h"], [90, "1 h 30 m"], [120, "2 h"]].map(([mins, label]) =>
    `<button type="button" class="seg-btn ${current === mins ? "active" : ""}" data-gw="breakReminder" data-val="${mins}">${label}</button>`
  ).join("");
  return `<div class="card" style="display:flex;flex-direction:column;gap:9px;margin-bottom:10px;">` +
    `<div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;"><span class="sec-title">Last 7 Days</span>` +
    `<div style="display:flex;align-items:center;gap:6px;"><span class="sec-sub">Break reminder</span><div class="seg-group">${choices}</div></div></div>` +
    `<div style="display:flex;gap:8px;">${bars}</div></div>`;
}

// FIX #283: each part of Home has its own place, so the Home builder can move it.
function homeBlock(id) {
  let host = $(id);
  if (!host) {
    host = document.createElement("div");
    host.id = id;
    $("page-home").appendChild(host);
  }
  return host;
}

// FIX #309: only rewrite Home chart/banner DOM while on Home and only when rendered HTML actually changed.
function setHtmlIfChanged(el, html) {
  if (el && el.dataset.gwSig !== html) {
    el.dataset.gwSig = html;
    el.innerHTML = html;
  }
}

function renderHomeWatcherBanner() {
  injectCss();
  const home = $("page-home");
  if (!home || (state && state.activePage !== "home")) return;
  setHtmlIfChanged(homeBlock("gw-home-banner-host"), renderBannerHtml(report.active, report.prompt));
  setHtmlIfChanged(homeBlock("gw-home-today"), todayCardHtml());
  setHtmlIfChanged(homeBlock("gw-home-week"), weekCardHtml());
}

function updateSubNavLivePill() {
  const pill = $("gw-subnav-live");
  if (!pill) return;
  const act = report.active;
  if (act && act.active) {
    pill.style.display = "inline-flex";
    pill.textContent = (act.is_afk ? "AFK: " : "Playing: ") + act.name + " (" + fmtDuration(act.session_seconds) + ")";
  } else {
    pill.style.display = "none";
  }
}

function filteredEntries() {
  const list = Array.isArray(report.entries) ? report.entries : [];
  if (filterMode === "finished") return list.filter((e) => e.finished);
  if (filterMode === "playing") return list.filter((e) => !e.finished && e.total_seconds > 0);
  if (filterMode === "discovered") return list.filter((e) => e.auto_discovered);
  return list;
}

function renderWatcherPanel() {
  const host = $("gw-panel-host");
  if (!host) return;
  const list = filteredEntries();
  const allEntries = Array.isArray(report.entries) ? report.entries : [];
  const playedCount = allEntries.filter((e) => e.total_seconds > 0 || e.finished).length;
  const autoCount = allEntries.filter((e) => e.auto_discovered).length;

  const fltHtml = [
    ["all", "All (" + allEntries.length + ")"],
    ["playing", "In Progress"],
    ["finished", "Finished (" + (report.finished_count || 0) + ")"],
    ["discovered", "Auto-Discovered (" + autoCount + ")"]
  ].map(([id, lbl]) =>
    `<button type="button" class="chip ${filterMode === id ? "active" : ""}" data-gw="filter" data-val="${id}">${lbl}</button>`
  ).join("");

  const cardsHtml = list.map((e) => {
    const isLive = report.active && report.active.active && report.active.key === e.key;
    // FIX #281: online games never end, so they get an Online label and no Finished buttons.
    const canFinish = e.can_finish !== false;
    const isFin = canFinish && Boolean(e.finished);
    const inLibrary = (state.games || []).concat(state.offlineGames || []).some((g) => g && (g.id === e.linked_id || (g.name && g.name.toLowerCase() === e.name.toLowerCase())));

    let statusPill = "";
    if (isLive) statusPill = `<span class="gw-pill live">${report.active.is_afk ? "AFK Paused" : "Playing Now"}</span>`;
    else if (isFin) statusPill = `<span class="gw-pill done">Finished in ${fmtDuration(e.seconds_to_finish || e.total_seconds)}</span>`;
    else if (!canFinish) statusPill = `<span class="gw-pill auto">Online</span>`;
    else if (e.auto_discovered) statusPill = `<span class="gw-pill auto">Auto-Discovered</span>`;

    let inlineForm = "";
    if (finishingKey === e.key) {
      const defHrs = ((e.total_seconds || 0) / 3600).toFixed(1);
      inlineForm =
        `<div style="border-top:1px solid var(--line);padding-top:7px;display:flex;flex-direction:column;gap:6px;">` +
        `<div class="sec-sub">Confirm total hours taken to finish <strong>${escH(e.name)}</strong>:</div>` +
        `<div style="display:flex;gap:6px;flex-wrap:wrap;">` +
        `<input type="number" step="0.1" min="0.1" class="inp" id="gw-fin-hrs" value="${defHrs}" style="width:90px;height:26px;font-size:12px;" title="Hours to finish" />` +
        `<input type="text" class="inp" id="gw-fin-note" dir="auto" value="${escH(e.finish_note || "")}" placeholder="Optional note (e.g. NG+ / Ending / 100%)" style="flex:1;min-width:130px;height:26px;font-size:12px;" />` +
        `<button type="button" class="btn btn-accent btn-sm" data-gw="confirmFinish" data-key="${escH(e.key)}">Save Clear Time</button>` +
        `<button type="button" class="btn btn-sm" data-gw="cancelInline">Cancel</button></div></div>`;
    } else if (editingKey === e.key) {
      const curHrs = ((e.total_seconds || 0) / 3600).toFixed(1);
      inlineForm =
        `<div style="border-top:1px solid var(--line);padding-top:7px;display:flex;align-items:center;gap:6px;flex-wrap:wrap;">` +
        `<span class="sec-sub">Total hours:</span>` +
        `<input type="number" step="0.1" min="0" class="inp" id="gw-edit-hrs" value="${curHrs}" style="width:95px;height:26px;font-size:12px;" />` +
        `<button type="button" class="btn btn-accent btn-sm" data-gw="saveHours" data-key="${escH(e.key)}">Update</button>` +
        `<button type="button" class="btn btn-sm" data-gw="cancelInline">Cancel</button></div>`;
    }

    return `<div class="gw-card ${isFin ? "done" : ""} ${isLive ? "live" : ""}">` +
      `<div style="display:flex;align-items:flex-start;justify-content:space-between;gap:6px;">` +
      `<div style="min-width:0;"><div style="font-weight:700;font-size:13px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" dir="auto" title="${escH(e.name)}">${escH(e.name)}</div>` +
      `<div class="sec-sub" style="font-family:var(--font-mono);font-size:10px;">${escH(e.exe_name || "game.exe")}</div></div>` +
      `${statusPill}</div>` +

      `<div style="display:grid;grid-template-columns:repeat(3,1fr);gap:6px;background:rgba(0,0,0,0.24);padding:6px 8px;border-radius:6px;border:1px solid var(--line);font-size:11px;">` +
      `<div><div class="sec-sub" style="font-size:9.5px;">Total Time</div><div style="font-weight:700;font-family:var(--font-mono);">${fmtDuration(e.total_seconds)}</div></div>` +
      `<div><div class="sec-sub" style="font-size:9.5px;">Last Session</div><div style="font-weight:700;font-family:var(--font-mono);">${fmtDuration(isLive ? report.active.session_seconds : e.last_session_seconds)}</div></div>` +
      `<div><div class="sec-sub" style="font-size:9.5px;">Sessions</div><div style="font-weight:700;font-family:var(--font-mono);">${e.sessions_count || 0}</div></div></div>` +

      (e.last_played_date ? `<div class="sec-sub" style="font-size:10.5px;">First: ${escH(e.first_played_date || e.last_played_date)} &middot; Last: ${escH(e.last_played_date)}${isFin && e.finished_date ? (" &middot; Cleared: " + escH(e.finished_date)) : ""}</div>` : "") +
      (isFin && e.finish_note ? `<div style="font-size:11px;color:#86efac;" dir="auto">&ldquo;${escH(e.finish_note)}&rdquo;</div>` : "") +
      inlineForm +

      `<div style="display:flex;align-items:center;gap:5px;flex-wrap:wrap;margin-top:auto;padding-top:2px;">` +
      (!canFinish ? "" : isFin
        ? `<button type="button" class="btn btn-sm" data-gw="openFinish" data-key="${escH(e.key)}">Edit Clear</button>` +
          `<button type="button" class="btn btn-sm" data-gw="unfinish" data-key="${escH(e.key)}">Unmark</button>`
        : `<button type="button" class="btn btn-accent btn-sm" data-gw="openFinish" data-key="${escH(e.key)}">Mark Finished</button>`) +
      `<button type="button" class="btn btn-sm" data-gw="openEditHours" data-key="${escH(e.key)}">Edit Hours</button>` +
      (!inLibrary && e.exe_path ? `<button type="button" class="btn btn-sm" data-gw="promoteOffline" data-key="${escH(e.key)}" title="Add to Offline / Story Games">+ Story Lib</button>` : "") +
      `<button type="button" class="btn btn-danger btn-sm" style="margin-left:auto;padding:0 7px;" data-gw="removeEntry" data-key="${escH(e.key)}" title="Remove (and ignore this .exe if auto-discovered)">&times;</button>` +
      `</div></div>`;
  }).join("") || `<div class="card"><div class="sec-sub">No games match this filter yet. Launch any PC game and ZM Core will track your active playtime automatically.</div></div>`;

  host.innerHTML =
    renderBannerHtml(report.active, report.prompt) +
    `<div class="card" style="display:flex;flex-direction:column;gap:10px;margin-bottom:10px;">` +
    `<div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;">` +
    `<div><div style="font-weight:700;font-size:14px;">Automatic Game Watcher &amp; Completion Ledger</div>` +
    `<div class="sec-sub">Tracks library &amp; newly launched PC games automatically. Pauses after 15m without keyboard, mouse, or controller input.</div></div>` +
    `<button type="button" class="btn btn-sm" data-gw="refresh">Refresh</button></div>` +
    `<div class="gw-kpis">` +
    `<div class="gw-kpi"><span class="sec-sub">Total Logged Playtime</span><span class="gw-kpi-val">${fmtDuration(report.total_tracked_seconds)}</span></div>` +
    `<div class="gw-kpi"><span class="sec-sub">Games Played</span><span class="gw-kpi-val">${playedCount}</span></div>` +
    `<div class="gw-kpi"><span class="sec-sub">Games Finished</span><span class="gw-kpi-val" style="color:#4ade80;">${report.finished_count || 0}</span></div>` +
    `<div class="gw-kpi"><span class="sec-sub">Auto-Discovered</span><span class="gw-kpi-val">${autoCount}</span></div>` +
    `</div>` +
    `<div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">${fltHtml}</div></div>` +
    `<div class="gw-grid">${cardsHtml}</div>`;
}

function mountSubNavIntoGames() {
  injectCss();
  const page = $("page-games");
  if (!page) return;
  if ($("gw-subnav-bar")) {
    syncSubTabVisibility();
    return;
  }
  const bar = document.createElement("div");
  bar.id = "gw-subnav-bar";
  bar.className = "gw-subnav";
  bar.innerHTML =
    `<div class="seg-group">` +
    `<button type="button" class="seg-btn ${subTab === "library" ? "active" : ""}" data-gw="tab" data-val="library">My Games Library</button>` +
    `<button type="button" class="seg-btn ${subTab === "watcher" ? "active" : ""}" data-gw="tab" data-val="watcher">Playtime &amp; Completed</button>` +
    `</div>` +
    `<span class="gw-pill live" id="gw-subnav-live" style="display:none;"></span>`;

  const host = document.createElement("div");
  host.id = "gw-panel-host";
  host.style.display = "none";

  page.insertBefore(host, page.firstChild);
  page.insertBefore(bar, page.firstChild);
  syncSubTabVisibility();
  updateSubNavLivePill();
}

function syncSubTabVisibility() {
  const page = $("page-games");
  if (!page) return;
  const host = $("gw-panel-host");
  const isWatcher = subTab === "watcher";
  Array.from(page.children).forEach((el) => {
    if (el.id === "gw-subnav-bar") return;
    if (el.id === "gw-panel-host") {
      el.style.display = isWatcher ? "" : "none";
    } else {
      el.style.display = isWatcher ? "none" : "";
    }
  });
  document.querySelectorAll('#gw-subnav-bar [data-gw="tab"]').forEach((b) => {
    b.classList.toggle("active", b.dataset.val === subTab);
  });
  if (isWatcher && host) renderWatcherPanel();
}

document.addEventListener("click", async (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-gw]") : null;
  if (!el) return;
  const act = el.dataset.gw;

  if (act === "tab") {
    subTab = el.dataset.val === "watcher" ? "watcher" : "library";
    editingKey = "";
    finishingKey = "";
    syncSubTabVisibility();
    if (subTab === "watcher") refreshWatcherReport();
  } else if (act === "openWatcher") {
    subTab = "watcher";
    if (typeof window.goPage === "function") window.goPage("games");
    setTimeout(() => { mountSubNavIntoGames(); syncSubTabVisibility(); }, 30);
  } else if (act === "filter") {
    filterMode = el.dataset.val || "all";
    renderWatcherPanel();
  } else if (act === "refresh") {
    await syncLibrarySeedsToRust();
    await refreshWatcherReport();
    renderWatcherPanel();
  } else if (act === "openFinish") {
    finishingKey = el.dataset.key || "";
    editingKey = "";
    renderWatcherPanel();
  } else if (act === "openEditHours") {
    editingKey = el.dataset.key || "";
    finishingKey = "";
    renderWatcherPanel();
  } else if (act === "cancelInline") {
    editingKey = "";
    finishingKey = "";
    renderWatcherPanel();
  } else if (act === "confirmFinish") {
    const hrs = Math.max(0.05, parseFloat(($("gw-fin-hrs") && $("gw-fin-hrs").value) || "0") || 0);
    const note = ($("gw-fin-note") && $("gw-fin-note").value || "").trim();
    const mins = Math.round(hrs * 60);
    const r = await tryRust("mark_game_finished", {
      key: el.dataset.key,
      finished: true,
      note: note,
      overrideFinishMinutes: mins > 0 ? mins : null
    });
    finishingKey = "";
    if (r.ok && r.value) report = r.value;
    renderHomeWatcherBanner();
    renderWatcherPanel();
    setStatus(r.ok ? "Recorded game completion time!" : ("Not saved: " + r.error));
  } else if (act === "quickFinishPrompt") {
    const r = await tryRust("mark_game_finished", {
      key: el.dataset.key,
      finished: true,
      note: "",
      overrideFinishMinutes: null
    });
    if (r.ok && r.value) report = r.value;
    renderHomeWatcherBanner();
    if (state.activePage === "games" && subTab === "watcher") renderWatcherPanel();
    setStatus("Congrats on beating the game — completion time saved!");
  } else if (act === "dismissPrompt") {
    await tryRust("dismiss_closed_game_prompt", { key: el.dataset.key || "" });
    report.prompt = null;
    renderHomeWatcherBanner();
    if (state.activePage === "games" && subTab === "watcher") renderWatcherPanel();
  } else if (act === "breakReminder") {
    const r = await tryRust("set_break_reminder", { minutes: Number(el.dataset.val) || 0 });
    if (r.ok && r.value) report = r.value;
    renderHomeWatcherBanner();
    setStatus(r.ok ? "Break reminder saved." : ("Not saved: " + r.error));
  } else if (act === "unfinish") {
    const r = await tryRust("mark_game_finished", {
      key: el.dataset.key,
      finished: false,
      note: "",
      overrideFinishMinutes: null
    });
    if (r.ok && r.value) report = r.value;
    renderWatcherPanel();
  } else if (act === "saveHours") {
    const hrs = Math.max(0, parseFloat(($("gw-edit-hrs") && $("gw-edit-hrs").value) || "0") || 0);
    const r = await tryRust("adjust_game_playtime", {
      key: el.dataset.key,
      totalMinutes: Math.round(hrs * 60)
    });
    editingKey = "";
    if (r.ok && r.value) report = r.value;
    renderWatcherPanel();
    setStatus("Updated logged playtime.");
  } else if (act === "promoteOffline") {
    const ent = (report.entries || []).find((x) => x.key === el.dataset.key);
    if (!ent) return;
    if (!Array.isArray(state.offlineGames)) state.offlineGames = [];
    // FIX #303: use offline.js shelf ids ("played" / "playing") instead of invalid "Done" / "Playing", and avoid duplicates.
    const shelfStatus = ent.finished ? "played" : "playing";
    const existing = state.offlineGames.find((g) => g && String(g.name || "").trim().toLowerCase() === String(ent.name || "").trim().toLowerCase());
    if (existing) {
      if (ent.exe_path && !existing.path) existing.path = ent.exe_path;
      if (ent.finished) existing.status = "played";
      else if (!["playing", "want_to_play", "played"].includes(existing.status)) existing.status = "playing";
    } else {
      state.offlineGames.unshift({
        id: "of_" + Date.now(),
        name: ent.name,
        path: ent.exe_path || "",
        status: shelfStatus,
        rating: 0,
        genre: "",
        releaseDate: "",
        notifyRelease: false,
        notified: false,
        bannerDismissed: false,
        cover: "",
        comment: ent.finish_note || ""
      });
    }
    saveState();
    if (typeof window.renderOfflinePage === "function") window.renderOfflinePage();
    await syncLibrarySeedsToRust();
    await refreshWatcherReport();
    renderWatcherPanel();
    setStatus("Added " + ent.name + " to Offline Games (" + (shelfStatus === "played" ? "Played" : "Playing Now") + ").");
  } else if (act === "removeEntry") {
    if (typeof window.zmConfirmClick === "function" && !window.zmConfirmClick(el, "Hide?")) return;
    const ent = (report.entries || []).find((x) => x.key === el.dataset.key);
    const r = await tryRust("remove_watched_game", {
      key: el.dataset.key,
      ignoreFuture: Boolean(ent && ent.auto_discovered)
    });
    if (r.ok && r.value) report = r.value;
    renderWatcherPanel();
  }
});

function wrapGamesRender() {
  const orig = window.renderGamesPage;
  if (typeof orig === "function" && !orig._wrappedGw) {
    const wrapped = function () {
      orig.apply(this, arguments);
      mountSubNavIntoGames();
    };
    wrapped._wrappedGw = true;
    window.renderGamesPage = wrapped;
  }
  mountSubNavIntoGames();
}

ZM.on("pageChange", (pid) => {
  if (pid === "games") setTimeout(mountSubNavIntoGames, 20);
  if (pid === "home") setTimeout(renderHomeWatcherBanner, 20);
});
ZM.on("renderAll", () => {
  syncLibrarySeedsToRust();
  setTimeout(mountSubNavIntoGames, 30);
  setTimeout(renderHomeWatcherBanner, 30);
});
ZM.on("cmdItems", () => [
  {
    title: "Game Watcher: Playtime & Completed Games",
    tag: "Playtime",
    run: () => { subTab = "watcher"; goPage("games"); setTimeout(mountSubNavIntoGames, 30); }
  }
]);

document.addEventListener("DOMContentLoaded", () => {
  setTimeout(async () => {
    wrapGamesRender();
    await syncLibrarySeedsToRust();
    await refreshWatcherReport();
  }, 520);
  setInterval(() => {
    if (!document.hidden) refreshWatcherReport();
  }, 5000);
});
})();