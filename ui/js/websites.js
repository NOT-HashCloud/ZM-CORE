// ZM Core v3.3 -- websites.js (companion websites shown inside ZM Core)
// FIX #150: no inline onclick handlers. Buttons carry data-web actions.
// FIX #156: the address you are on is remembered, so resizing or closing a dialog does not send you back.
// FIX #122: a floating window stays open while you use other tabs, and returns here when you close it.
// FIX #200: floated windows default to NOT kept on top, with a live Keep-on-Top toggle for every floated window.
// FIX #229: syncs webAutoHibernate ("Close When Leaving") to Rust so Alt+Shift+Z / Hide-to-Tray hides the
//           docked site via SW_HIDE without destroying or reloading it when Close When Leaving is Off.
(function () {
"use strict";
const CSS = `
.web-filter-bar { background:rgba(var(--bg-card-rgb),0.94); border-bottom:1px solid var(--line); padding:6px 10px; display:flex; align-items:center; gap:6px; overflow-x:auto; flex-shrink:0; }
.web-tabs-bar { background:rgba(0,0,0,0.28); border-bottom:1px solid var(--line); padding:5px 10px; display:flex; align-items:center; gap:5px; overflow-x:auto; flex-shrink:0; }
.wtab { height:26px; padding:0 10px; border-radius:calc(var(--radius)*0.65); background:rgba(255,255,255,0.03); border:1px solid var(--line); color:var(--ink-soft); font-size:11.5px; display:inline-flex; align-items:center; gap:6px; white-space:nowrap; flex-shrink:0; }
.wtab:hover { color:var(--ink); background:var(--bg-elev); }
.wtab.active { background:rgba(var(--accent-rgb),0.16); border-color:var(--accent); color:var(--ink); font-weight:600; }
.web-toolbar { background:rgba(var(--bg-card-rgb),0.88); border-bottom:1px solid var(--line); padding:5px 10px; display:flex; align-items:center; gap:6px; flex-shrink:0; flex-wrap:wrap; }
.web-floats-bar { background:rgba(0,0,0,0.34); border-bottom:1px solid var(--line); padding:5px 10px; display:flex; align-items:center; gap:8px; flex-shrink:0; flex-wrap:wrap; font-size:11.5px; }
.float-pill { display:inline-flex; flex-wrap:wrap; max-width:100%; align-items:center; gap:5px; padding:3px 7px; border-radius:calc(var(--radius)*0.65); background:rgba(255,255,255,0.04); border:1px solid var(--line); }
.web-url-form { display:flex; align-items:center; flex:1 1 220px; min-width:min(100%, 190px); gap:5px; }
.url-inp { flex:1 1 0%; min-width:0; width:0; height:26px; background:rgba(0,0,0,0.38); border:1px solid var(--line); border-radius:calc(var(--radius)*0.65); padding:0 10px; font-family:var(--font-mono); font-size:11.5px; color:var(--ink); }
.url-inp:focus { border-color:var(--accent); }
#web-stage { flex:1; position:relative; background:#080a0e; min-height:0; width:100%; }
.web-empty { position:absolute; inset:0; display:flex; flex-direction:column; align-items:center; justify-content:center; gap:10px; color:var(--ink-soft); text-align:center; padding:20px; }
.add-tile { border-style:dashed !important; justify-content:center !important; color:var(--ink-soft); }
`;
const ICON = {
  back: '<polyline points="15 18 9 12 15 6"/>',
  forward: '<polyline points="9 18 15 12 9 6"/>',
  reload: '<polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10"/>'
};

if (!Array.isArray(state.webHistory)) state.webHistory = [];
if (typeof state.webAutoHibernate !== "boolean") state.webAutoHibernate = true;

let current = { siteId: "", url: "", name: "" };
let opened = false;
let floating = false;
let floatLabel = "";
let floatingWindows = [];
let syncTimer = null;

const $ = (id) => document.getElementById(id);
const tryRust = async (cmd, args) => {
  const r = await window.rustTry(cmd, args);
  if (r && r.ok) return { ok: true, value: r.value, error: "" };
  const e = r && r.error;
  return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};
const safeColor = (c) => /^#[0-9a-fA-F]{6}$/.test(String(c || "")) ? String(c) : "#76b900";

// FIX #229: mirror webAutoHibernate to Rust AppConfigState so Alt+Shift+Z knows whether to keep the site alive
function syncAutoHibernateToRust() {
  if (!window.isRustEngine()) return;
  tryRust("set_web_auto_hibernate", { enable: Boolean(state.webAutoHibernate) });
}

function webAddress(raw) {
  try {
    const u = new URL(cleanUrl(raw));
    return (u.protocol === "https:" || u.protocol === "http:") && u.hostname ? u.href : "";
  } catch (e) { return ""; }
}
function hostName(url) {
  try { return new URL(url).hostname.replace(/^www\./, ""); } catch (e) { return String(url || ""); }
}
function armedClick(btn, askText) {
  if (btn.dataset.armed === "1") return true;
  const old = btn.innerHTML;
  btn.dataset.armed = "1";
  btn.textContent = askText;
  setTimeout(() => { if (btn.isConnected) { btn.dataset.armed = ""; btn.innerHTML = old; } }, 3000);
  return false;
}
const activeSite = () => state.sites.find((s) => s.id === state.activeSiteId) || null;

function recordHistory(name, url) {
  if (!url) return;
  const time = new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const last = state.webHistory[0];
  if (last && last.url === url) last.time = time;
  else state.webHistory.unshift({ name: name || hostName(url), url: url, time: time });
  state.webHistory = state.webHistory.slice(0, 40);
  saveState();
}

// ======================= PAGE AND DIALOG MARKUP =======================
function injectDom() {
  if (!$("zm-websites-css")) {
    const st = document.createElement("style");
    st.id = "zm-websites-css"; st.textContent = CSS;
    document.head.appendChild(st);
  }
  const navBtn = (act, title) => `<button type="button" class="icon-btn" data-web="nav" data-act="${act}" title="${title}"><svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2">${ICON[act]}</svg></button>`;
  const page = $("page-web");
  if (page) {
    page.innerHTML = `<div class="web-filter-bar" id="web-game-filters"></div>
<div class="web-tabs-bar" id="web-site-tabs"></div>
<div class="web-toolbar">${navBtn("back", "Back")}${navBtn("forward", "Forward")}${navBtn("reload", "Reload")}
<form id="web-url-form" class="web-url-form">
<input type="text" class="url-inp" id="web-url-bar" placeholder="Type an address or search" />
<button type="submit" class="btn btn-sm">Go</button>
</form>
<button type="button" class="btn btn-sm" id="btn-auto-hib" data-web="autoClose" title="When Off, hiding ZM Core to the tray or switching tabs keeps the site alive without reloading."></button>
<button type="button" class="btn btn-sm" id="btn-shield" data-web="shield" style="display:none;"></button>
<button type="button" class="btn btn-sm" data-web="closeSite">Close Site</button>
<button type="button" class="btn btn-sm" data-web="history">History</button>
<button type="button" class="btn btn-sm" data-web="float" title="Open this site in its own normal window (Keep on Top is optional)">Float</button>
<button type="button" class="btn btn-sm" data-web="manage">Edit</button>
<button type="button" class="btn btn-accent btn-sm" data-web="add">+ Add</button>
</div>
<div class="web-floats-bar" id="web-floats-bar" style="display:none;"></div>
<div id="web-stage"><div class="web-empty"><div style="font-weight:600;color:var(--ink);" id="web-stage-title"></div><div id="web-stage-actions" style="display:flex;gap:8px;flex-wrap:wrap;justify-content:center;"></div></div></div>`;
  }
  const modals = $("modals-mount");
  if (modals && !$("site-modal")) {
    const w = document.createElement("div");
    w.innerHTML = `<div class="modal-bg" id="site-modal"><div class="modal-box">
<div class="sec-head"><div><span class="sec-title">Add Website</span><div class="sec-sub" id="sm-msg" style="color:var(--warn);min-height:15px;"></div></div><button type="button" class="btn btn-sm" data-web="closeModal" data-id="site-modal">Close</button></div>
<div style="display:flex;flex-direction:column;gap:10px;">
<div><div class="sec-sub" style="margin-bottom:4px;">Address</div><input type="text" class="inp" id="sm-url" placeholder="metatft.com" style="width:100%;" /></div>
<div><div class="sec-sub" style="margin-bottom:4px;">Name</div><input type="text" class="inp" id="sm-name" placeholder="MetaTFT" style="width:100%;" /></div>
<div><div class="sec-sub" style="margin-bottom:4px;">Link to a game (optional)</div><select class="sel" id="sm-game" style="width:100%;"></select></div>
<label style="display:flex;align-items:center;gap:8px;font-size:12px;cursor:pointer;"><input type="checkbox" id="sm-pin" checked /> Show in the sidebar and on Home</label>
<div style="display:flex;justify-content:flex-end;gap:8px;"><button type="button" class="btn" data-web="closeModal" data-id="site-modal">Cancel</button><button type="button" class="btn btn-accent" data-web="saveSite">Add Website</button></div>
</div></div></div>
<div class="modal-bg" id="manage-sites-modal"><div class="modal-box">
<div class="sec-head"><span class="sec-title">Edit Websites</span><button type="button" class="btn btn-sm" data-web="closeModal" data-id="manage-sites-modal">Done</button></div>
<div id="manage-sites-body" style="display:flex;flex-direction:column;gap:6px;max-height:360px;overflow-y:auto;"></div>
</div></div>
<div class="modal-bg" id="web-history-modal"><div class="modal-box">
<div class="sec-head"><div><span class="sec-title">Website History</span><div class="sec-sub">Clearing this list does not sign you out of any site.</div></div>
<div style="display:flex;gap:6px;"><button type="button" class="btn btn-danger btn-sm" data-web="clearHistory">Clear</button><button type="button" class="btn btn-sm" data-web="closeModal" data-id="web-history-modal">Close</button></div></div>
<div id="web-history-body" style="display:flex;flex-direction:column;gap:6px;max-height:360px;overflow-y:auto;"></div>
</div></div>`;
    while (w.firstElementChild) modals.appendChild(w.firstElementChild);
    ["site-modal", "manage-sites-modal", "web-history-modal"].forEach((id) => {
      $(id).addEventListener("click", (ev) => { if (ev.target === ev.currentTarget) closeModal(id); });
    });
  }
  const form = $("web-url-form");
  if (form) form.addEventListener("submit", (ev) => { ev.preventDefault(); goToTyped($("web-url-bar").value); });
  const stage = $("web-stage");
  if (stage) new ResizeObserver(scheduleSync).observe(stage);
  window.addEventListener("resize", scheduleSync);
  paintAutoClose();
  paintStage();
}
function paintAutoClose() {
  const btn = $("btn-auto-hib"); if (!btn) return;
  btn.classList.toggle("active", state.webAutoHibernate);
  btn.textContent = "Close When Leaving: " + (state.webAutoHibernate ? "On" : "Off");
}

async function refreshFloatsBar() {
  if (!window.isRustEngine()) return;
  const r = await tryRust("web_nav", { navAction: "list_floats", targetUrl: "" });
  if (r.ok && r.value) {
    try {
      const parsed = JSON.parse(r.value);
      if (Array.isArray(parsed)) floatingWindows = parsed;
    } catch (e) { floatingWindows = []; }
  }
  paintFloatsBar();
  if (floating) paintStage();
}
function paintFloatsBar() {
  const bar = $("web-floats-bar");
  if (!bar) return;
  if (!floatingWindows.length) {
    bar.style.display = "none";
    if (bar.dataset.sig) { bar.dataset.sig = ""; bar.innerHTML = ""; }
    return;
  }
  bar.style.display = "flex";
  const html = `<span class="sec-sub" style="font-weight:600;">Floating (${floatingWindows.length}):</span>` +
    floatingWindows.map((f) => {
      const siteMatch = state.sites.find((s) => webAddress(s.url) === webAddress(f.url));
      const disp = (siteMatch && siteMatch.name) || f.title || hostName(f.url) || "Website";
      const onTop = Boolean(f.always_on_top);
      const shBtn = f.shield_on
        ? `<button type="button" class="btn btn-sm ${!f.shield_site_off ? "active" : ""}" style="height:21px;padding:0 7px;font-size:10.5px;" data-web="toggleFloatShield" data-label="${esc(f.label)}" title="Toggle Ad Shield for this floating site">${f.shield_site_off ? "Shield: Off" : ("Shield: " + (Number(f.shield_blocked) || 0))}</button>`
        : "";
      return `<div class="float-pill">` +
        `<span style="font-weight:600;max-width:130px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(disp)}</span>` +
        shBtn +
        `<button type="button" class="btn btn-sm ${onTop ? "btn-accent active" : ""}" style="height:21px;padding:0 7px;font-size:10.5px;" data-web="toggleFloatTop" data-label="${esc(f.label)}" title="Toggle Keep on Top for this floating window">Keep on Top: ${onTop ? "On" : "Off"}</button>` +
        `<button type="button" class="btn btn-sm" style="height:21px;padding:0 7px;font-size:10.5px;" data-web="focusFloat" data-label="${esc(f.label)}" title="Bring floating window to front">Focus</button>` +
        `<button type="button" class="btn btn-sm" style="height:21px;padding:0 7px;font-size:10.5px;" data-web="dockFloat" data-label="${esc(f.label)}" title="Move back inside ZM Core">Dock</button>` +
        `<button type="button" class="btn btn-sm" style="height:21px;padding:0 6px;font-size:11px;" data-web="closeFloat" data-label="${esc(f.label)}" title="Close floating window">&times;</button>` +
        `</div>`;
    }).join("");
  if (bar.dataset.sig !== html) { bar.dataset.sig = html; bar.innerHTML = html; }
}

function paintStage(message) {
  const title = $("web-stage-title"), actions = $("web-stage-actions");
  if (!title || !actions) return;
  let text = message || "", html = "";
  if (!text) {
    if (!window.isRustEngine()) text = "Websites open inside the ZM Core app.";
    else if (floating) {
      const fInfo = floatingWindows.find((f) => f.label === floatLabel);
      const onTop = Boolean(fInfo && fInfo.always_on_top);
      const shBtn = fInfo && fInfo.shield_on
        ? `<button type="button" class="btn btn-sm ${!fInfo.shield_site_off ? "active" : ""}" data-web="toggleFloatShield" data-label="${esc(floatLabel)}">${fInfo.shield_site_off ? "Shield: Off Here" : ("Shield: " + (Number(fInfo.shield_blocked) || 0) + " Blocked")}</button>`
        : "";
      text = (current.name || "This site") + " is open in its own window.";
      html =
        shBtn +
        `<button type="button" class="btn btn-sm ${onTop ? "btn-accent active" : ""}" data-web="toggleFloatTop" data-label="${esc(floatLabel)}">Keep on Top: ${onTop ? "On" : "Off"}</button>` +
        `<button type="button" class="btn btn-sm" data-web="focusFloat" data-label="${esc(floatLabel)}">Show Window</button>` +
        `<button type="button" class="btn btn-accent btn-sm" data-web="dock">Bring It Back Here</button>`;
    }
    else if (!state.sites.length && !current.url) { text = "No websites yet."; html = '<button type="button" class="btn btn-accent btn-sm" data-web="add">+ Add Website</button>'; }
    else if (!opened && current.url) { text = (current.name || "The site") + " is closed."; html = '<button type="button" class="btn btn-accent btn-sm" data-web="dock">Open Again</button>'; }
    else text = "Opening " + (current.name || "website") + "...";
  }
  if (title.textContent !== text) title.textContent = text;
  if (actions.dataset.sig !== html) { actions.dataset.sig = html; actions.innerHTML = html; }
}

// ======================= AD SHIELD (#257) =======================
async function refreshShield(toggleSite) {
  const btn = $("btn-shield");
  if (!btn || !window.isRustEngine()) return;
  const r = await tryRust("web_shield", { toggleSite: Boolean(toggleSite) });
  if (!r.ok) { if (toggleSite) setStatus("The shield could not be changed: " + r.error); return; }
  const s = r.value || {};
  btn.style.display = s.on && s.site ? "" : "none";
  btn.classList.toggle("active", !s.site_off);
  btn.textContent = s.site_off ? "Shield: Off Here" : "Shield: " + (Number(s.blocked) || 0) + " Blocked";
  btn.title = "Click to turn the shield " + (s.site_off ? "on" : "off") + " for " + s.site + ". " + (Number(s.rules) || 0) + " rules loaded.";
  if (toggleSite) setStatus("Shield is " + (s.site_off ? "off" : "on") + " for " + s.site + ".");
}
setInterval(() => {
  if (state.activePage !== "web" || document.hidden) return;
  if (opened && !floating) refreshShield(false);
  if (floatingWindows.length) refreshFloatsBar();
}, 3000);

// ======================= WEBSITE WINDOW =======================
function scheduleSync() {
  if (state.activePage !== "web" || floating || !opened) return;
  clearTimeout(syncTimer);
  syncTimer = setTimeout(syncWindow, 45);
}
async function syncWindow() {
  if (!window.isRustEngine() || floating) return;
  if (state.activePage !== "web" || anyModalOpen()) {
    if (opened) await tryRust("hide_web");
    return;
  }
  const stage = $("web-stage");
  if (!stage || !current.url) return;
  const r = stage.getBoundingClientRect();
  if (r.width < 20 || r.height < 20) return;
  opened = true;
  const vpW = document.documentElement.clientWidth || window.innerWidth || 0;
  const vpH = document.documentElement.clientHeight || window.innerHeight || 0;
  const res = await tryRust("open_or_sync_web", { siteId: current.siteId, url: current.url, x: r.left, y: r.top, w: r.width, h: r.height, vpW: vpW, vpH: vpH, visible: true });
  if (!res.ok) {
    opened = false;
    paintStage("This site could not be opened. " + res.error);
    setStatus("Website problem: " + res.error);
  }
}
window.syncWebBounds = syncWindow;

function show(siteId, url, name) {
  current = { siteId: siteId, url: url, name: name || hostName(url) };
  floating = false; floatLabel = "";
  opened = true;
  const bar = $("web-url-bar"); if (bar) bar.value = url;
  recordHistory(current.name, url);
  renderWebHeaders();
  paintStage();
  syncWindow();
}
function showCurrentOrFirst() {
  refreshFloatsBar();
  if (floating) { paintStage(); return; }
  const site = activeSite() || (current.url ? null : state.sites[0]);
  if (site && current.siteId !== site.id && current.siteId !== "typed") {
    state.activeSiteId = site.id;
    const url = webAddress(site.url);
    if (!url) { paintStage("The address saved for " + site.name + " is not valid."); renderWebHeaders(); return; }
    show(site.id, url, site.name);
    return;
  }
  if (current.url) {
    opened = true;
    paintStage();
    syncWindow();
  } else {
    paintStage();
  }
}
async function leaveWeb() {
  if (!opened || floating || !window.isRustEngine()) return;
  if (state.webAutoHibernate) { opened = false; await tryRust("sleep_web", { keepActive: false }); }
  else await tryRust("hide_web");
}
async function goToTyped(raw) {
  if (!String(raw || "").trim()) return;
  const url = webAddress(raw);
  if (!url) { setStatus("That is not a valid web address."); return; }
  state.activeSiteId = "";
  show("typed", url, "");
}

window.openWebsite = (siteId, filterGameId) => {
  const site = state.sites.find((s) => s.id === siteId);
  if (!site) return;
  const url = webAddress(site.url);
  if (!url) { setStatus("The address saved for " + site.name + " is not valid."); return; }
  if (filterGameId) state.webGameFilter = filterGameId;
  const again = opened && !floating && state.activePage === "web" && current.siteId === site.id;
  state.activeSiteId = site.id;
  current = { siteId: site.id, url: url, name: site.name };
  floating = false;
  saveState();
  if (state.activePage !== "web") goPage("web");
  if (again) { tryRust("web_nav", { navAction: "navigate", targetUrl: url }); $("web-url-bar").value = url; return; }
  show(site.id, url, site.name);
};
window.openSiteInDock = window.openWebsite;

window.navWeb = async (act) => {
  const r = await tryRust("web_nav", { navAction: act, targetUrl: "" });
  if (!r.ok) setStatus(r.error);
};
window.floatCurrentSite = async () => {
  if (!opened || floating) return;
  const r = await tryRust("web_nav", { navAction: "undock", targetUrl: "" });
  if (!r.ok) { setStatus("The site could not be moved to its own window: " + r.error); return; }
  floating = true; opened = false; floatLabel = String(r.value || "");
  await refreshFloatsBar();
  paintStage();
  setStatus(current.name + " is in its own window (Keep on Top is Off by default).");
};
window.toggleFloatingSiteTop = async (label) => {
  const lbl = String(label || floatLabel || "");
  if (!lbl) return;
  const r = await tryRust("web_nav", { navAction: "toggle_float_top", targetUrl: lbl });
  if (!r.ok) { setStatus("Could not change Keep on Top: " + r.error); return; }
  const nowTop = r.value === "1";
  await refreshFloatsBar();
  setStatus(nowTop ? "Floating window pinned on top." : "Floating window no longer stays on top.");
};
async function dockFloatingWindow(label) {
  const lbl = String(label || floatLabel || "");
  if (!lbl) return;
  const fInfo = floatingWindows.find((f) => f.label === lbl);
  const stage = $("web-stage");
  const rect = stage ? stage.getBoundingClientRect() : { left: 0, top: 0, width: 0, height: 0 };
  const vpW = document.documentElement.clientWidth || window.innerWidth || 0;
  const vpH = document.documentElement.clientHeight || window.innerHeight || 0;
  const r = await tryRust("redock_web", { label: lbl, x: rect.left, y: rect.top, w: rect.width, h: rect.height, vpW: vpW, vpH: vpH });
  if (!r.ok) {
    await refreshFloatsBar();
    if (lbl === floatLabel) { floating = false; floatLabel = ""; }
    paintStage();
    setStatus("Could not bring that window back: " + r.error);
    return;
  }
  const exactUrl = String(r.value || (fInfo && fInfo.url) || current.url || "");
  const normUrl = webAddress(exactUrl) || exactUrl;
  const matchSite = state.sites.find((s) => webAddress(s.url) === normUrl);
  if (matchSite) {
    state.activeSiteId = matchSite.id;
    current = { siteId: matchSite.id, url: exactUrl, name: matchSite.name };
    saveState();
  } else {
    state.activeSiteId = "";
    current = { siteId: "typed", url: exactUrl, name: (fInfo && fInfo.title) || hostName(exactUrl) };
  }
  floating = false;
  floatLabel = "";
  opened = true;
  const bar = $("web-url-bar");
  if (bar && exactUrl) bar.value = exactUrl;
  await refreshFloatsBar();
  renderWebHeaders();
  paintStage();
  refreshShield(false);
  requestAnimationFrame(() => syncWindow());
  setTimeout(syncWindow, 90);
  setStatus((current.name || "Website") + " moved back inside ZM Core without reloading.");
}

// FIX #229: called by Rust hide_to_tray ONLY when Close When Leaving is ON
window.onDockedWebClosedByTray = () => {
  if (!floating) {
    opened = false;
    paintStage();
  }
};

window.onWebWindowClosed = (label) => {
  const closedLbl = String(label || "");
  floatingWindows = floatingWindows.filter((f) => f.label !== closedLbl);
  paintFloatsBar();
  if (!floating || closedLbl !== floatLabel) return;
  floating = false; floatLabel = ""; opened = false;
  if (state.activePage === "web" && !anyModalOpen()) showCurrentOrFirst(); else paintStage();
};
window.sleepAllWeb = async (keepActive) => {
  if (keepActive || !window.isRustEngine()) return;
  if (!opened) { setStatus(floating ? "That site is in its own window. Close it there or in the Floating bar." : "No site is open."); return; }
  opened = false;
  const r = await tryRust("sleep_web", { keepActive: false });
  paintStage();
  setStatus(r.ok ? "Closed the site. Your logins stay saved." : ("The site could not be closed: " + r.error));
};

// ======================= LISTS =======================
function filteredSites() {
  const g = state.webGameFilter === "all" ? null : state.games.find((x) => x.id === state.webGameFilter);
  if (!g) return state.sites;
  const linked = state.sites.filter((s) => (g.siteIds || []).includes(s.id));
  return linked.length ? linked : state.sites;
}
window.setWebFilter = (filterId) => {
  state.webGameFilter = filterId;
  saveState();
  const list = filteredSites();
  if (list.length && !list.some((s) => s.id === state.activeSiteId)) window.openWebsite(list[0].id);
  else renderWebHeaders();
};
function renderWebHeaders() {
  const fBar = $("web-game-filters"), tBar = $("web-site-tabs");
  if (!fBar || !tBar) return;
  const games = state.games.filter((g) => (g.siteIds || []).some((id) => state.sites.some((s) => s.id === id)));
  const onAll = !games.some((g) => g.id === state.webGameFilter);
  fBar.style.display = games.length ? "" : "none";
  fBar.innerHTML = `<button type="button" class="chip ${onAll ? "active" : ""}" data-web="filter" data-id="all">All Sites (${state.sites.length})</button>` +
    games.map((g) => `<button type="button" class="chip ${state.webGameFilter === g.id ? "active" : ""}" data-web="filter" data-id="${esc(g.id)}"><span style="width:7px;height:7px;border-radius:50%;background:${safeColor(g.color)};display:inline-block;"></span>${esc(g.name)}</button>`).join("");
  tBar.style.display = state.sites.length ? "" : "none";
  tBar.innerHTML = filteredSites().map((s) => `<button type="button" class="wtab ${s.id === state.activeSiteId ? "active" : ""}" data-web="open" data-id="${esc(s.id)}">${esc(s.name)}</button>`).join("");
}
function renderHomeSites() {
  const mount = $("home-sites-mount"); if (!mount) return;
  mount.style.display = "";
  mount.innerHTML = `<div class="card"><div class="sec-head"><span class="sec-title">Websites</span><button type="button" class="btn btn-sm" data-web="add">+ Add Website</button></div><div class="grid-auto">` +
    state.sites.filter((s) => s.pinned).map((s) => `<button type="button" class="site-card" data-web="open" data-id="${esc(s.id)}" data-filter="all"><div style="display:flex;align-items:center;gap:8px;min-width:0;"><span class="site-badge">${esc(badgeFromName(s.name))}</span><span style="font-weight:600;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">${esc(s.name)}</span></div><span style="color:var(--accent);font-size:11px;font-weight:600;">Open</span></button>`).join("") +
    (state.sites.some((s) => s.pinned) ? "" : `<button type="button" class="site-card add-tile" data-web="add">+ Add Website</button>`) + `</div></div>`;
}

window.openSiteModal = (gameId) => {
  $("sm-name").value = "";
  $("sm-url").value = "";
  $("sm-msg").textContent = "";
  $("sm-pin").checked = true;
  $("sm-game").innerHTML = `<option value="">No game</option>` + state.games.map((g) => `<option value="${esc(g.id)}">${esc(g.name)}</option>`).join("");
  $("sm-game").value = state.games.some((g) => g.id === gameId) ? gameId : "";
  openModalEl("site-modal");
  setTimeout(() => $("sm-url").focus(), 40);
};
window.saveWebsiteModal = () => {
  const typed = $("sm-url").value.trim(), url = typed.includes(".") ? webAddress(typed) : "";
  if (!url) { $("sm-msg").textContent = "Enter a web address, such as metatft.com."; return; }
  const gid = $("sm-game").value;
  let site = state.sites.find((s) => webAddress(s.url) === url);
  const isNew = !site;
  if (isNew) {
    site = { id: "s_" + Date.now(), name: $("sm-name").value.trim() || hostName(url), url: url, pinned: $("sm-pin").checked };
    state.sites.push(site);
  }
  const g = state.games.find((x) => x.id === gid);
  if (g) {
    if (!Array.isArray(g.siteIds)) g.siteIds = [];
    if (!g.siteIds.includes(site.id)) g.siteIds.push(site.id);
  }
  saveState(); closeModal("site-modal"); renderAll();
  window.openWebsite(site.id, gid || "all");
  if (!isNew) setStatus("You already have " + site.name + ".");
};
window.openManageSitesModal = () => {
  $("manage-sites-body").innerHTML = state.sites.map((s) =>
    `<div class="site-card"><div style="min-width:0;flex:1;"><div style="font-weight:600;">${esc(s.name)}</div><div class="sec-sub" style="font-family:var(--font-mono);font-size:11px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(s.url)}</div></div>` +
    `<div style="display:flex;gap:5px;"><button type="button" class="btn btn-sm" data-web="pin" data-id="${esc(s.id)}">${s.pinned ? "Unpin" : "Pin"}</button><button type="button" class="btn btn-danger btn-sm" data-web="deleteSite" data-id="${esc(s.id)}">Delete</button></div></div>`
  ).join("") || `<div class="sec-sub">No websites yet.</div>`;
  openModalEl("manage-sites-modal");
};
function togglePin(id) {
  const s = state.sites.find((x) => x.id === id); if (!s) return;
  s.pinned = !s.pinned;
  saveState(); renderAll(); window.openManageSitesModal();
}
async function deleteSite(id) {
  state.sites = state.sites.filter((s) => s.id !== id);
  state.games.forEach((g) => { g.siteIds = (g.siteIds || []).filter((x) => x !== id); });
  if (state.activeSiteId === id) state.activeSiteId = "";
  saveState();
  if (current.siteId === id) {
    current = { siteId: "", url: "", name: "" };
    if (opened) { opened = false; floating = false; await tryRust("sleep_web", { keepActive: false }); }
  }
  renderAll(); paintStage(); window.openManageSitesModal();
}
window.openWebHistoryModal = () => {
  $("web-history-body").innerHTML = state.webHistory.map((h, i) =>
    `<button type="button" class="site-card" data-web="reopen" data-idx="${i}"><div style="min-width:0;flex:1;"><div style="font-weight:600;">${esc(h.name)}</div><div class="sec-sub" style="font-family:var(--font-mono);font-size:10.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(h.url)}</div></div><span class="mini-tag">${esc(h.time || "")}</span></button>`
  ).join("") || `<div class="sec-sub">No websites opened yet.</div>`;
  openModalEl("web-history-modal");
};
function reopenHistory(idx) {
  const item = state.webHistory[idx];
  if (!item) { closeModal("web-history-modal"); return; }
  const site = state.sites.find((s) => webAddress(s.url) === webAddress(item.url));
  if (!site) {
    const url = webAddress(item.url);
    if (!url) { setStatus("That address is not valid."); return; }
    state.activeSiteId = "";
    current = { siteId: "typed", url: url, name: item.name };
    floating = false;
  }
  closeModal("web-history-modal");
  if (site) window.openWebsite(site.id);
  else { if (state.activePage !== "web") goPage("web"); show("typed", current.url, item.name); }
}

// ======================= CLICKS AND EVENTS =======================
const CLICK = {
  nav: (d) => window.navWeb(d.act),
  autoClose: () => {
    state.webAutoHibernate = !state.webAutoHibernate;
    saveState();
    paintAutoClose();
    syncAutoHibernateToRust();
    setStatus(state.webAutoHibernate
      ? "Close When Leaving: On (closes site on tab switch or tray hide to save RAM)."
      : "Close When Leaving: Off (site stays alive without reloading on Alt+Shift+Z or tab switch).");
  },
  closeSite: () => window.sleepAllWeb(false),
  shield: () => refreshShield(true),
  history: () => window.openWebHistoryModal(),
  clearHistory: (d, el) => { if (armedClick(el, "Clear all?")) { state.webHistory = []; saveState(); window.openWebHistoryModal(); } },
  reopen: (d) => reopenHistory(Number(d.idx)),
  float: () => window.floatCurrentSite(),
  toggleFloatTop: (d) => window.toggleFloatingSiteTop(d.label),
  toggleFloatShield: async (d) => {
    if (!d.label) return;
    const r = await tryRust("web_shield", { toggleSite: true, targetLabel: d.label });
    if (!r.ok) { setStatus("The shield could not be changed: " + r.error); return; }
    const s = r.value || {};
    await refreshFloatsBar();
    setStatus("Shield is " + (s.site_off ? "off" : "on") + " for " + (s.site || "this site") + ".");
  },
  focusFloat: (d) => { if (d.label) tryRust("web_nav", { navAction: "focus_float", targetUrl: d.label }); },
  dockFloat: (d) => dockFloatingWindow(d.label),
  closeFloat: async (d) => {
    if (!d.label) return;
    await tryRust("web_nav", { navAction: "close_float", targetUrl: d.label });
    if (d.label === floatLabel) { floating = false; floatLabel = ""; }
    await refreshFloatsBar();
    paintStage();
  },
  dock: () => {
    if (floatLabel) { dockFloatingWindow(floatLabel); return; }
    floating = false; floatLabel = "";
    if (current.url) show(current.siteId, current.url, current.name); else showCurrentOrFirst();
  },
  manage: () => window.openManageSitesModal(),
  add: () => window.openSiteModal(),
  saveSite: () => window.saveWebsiteModal(),
  closeModal: (d) => closeModal(d.id),
  filter: (d) => window.setWebFilter(d.id),
  open: (d) => window.openWebsite(d.id, d.filter),
  pin: (d) => togglePin(d.id),
  deleteSite: (d, el) => { if (armedClick(el, "Delete?")) deleteSite(d.id); }
};
document.addEventListener("click", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-web]") : null;
  const fn = el && CLICK[el.dataset.web];
  if (fn) fn(el.dataset, el);
});
ZM.on("pageChange", (pid) => { if (pid === "web") { if (!anyModalOpen()) showCurrentOrFirst(); } else leaveWeb(); });
ZM.on("modalOpen", () => { if (opened && !floating && window.isRustEngine()) tryRust("hide_web"); });
ZM.on("modalClose", (_id, stillOpen) => { if (state.activePage === "web" && !stillOpen && opened) syncWindow(); });
ZM.on("applyUi", scheduleSync);
window.addEventListener("focus", () => {
  if (state.activePage === "web" && !floating && !anyModalOpen() && document.hasFocus()) {
    if (opened) scheduleSync();
    else if (current.url) showCurrentOrFirst();
  }
});
ZM.on("renderAll", () => { paintAutoClose(); syncAutoHibernateToRust(); renderHomeSites(); renderWebHeaders(); });
ZM.on("cmdItems", () => [
  { title: "Close the Open Website", tag: "Websites", run: () => window.sleepAllWeb(false) },
  { title: "Website History", tag: "Websites", run: () => window.openWebHistoryModal() }
]);
function bootWebsites() {
  injectDom();
  syncAutoHibernateToRust();
  renderHomeSites();
  renderWebHeaders();
  refreshFloatsBar();
}
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bootWebsites);
else bootWebsites();
})();