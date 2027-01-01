// ZM Core v3.1 -- games.js (game profiles, launchers, companion apps, per-game power mode)
// FIX #111/#151/#189: one power-mode path only. Modes come from oem_pizza.js (window.ZMPower) and each
//                     game stores a real device mode id, or "keep".
// FIX #150: no inline onclick handlers. Buttons carry data-gm actions, and colors and images are checked.
// FIX #201: suggests clean game names and visual covers from the .exe (PE metadata), game folders,
//           local AppID files, and Steam matches so the user picks with 1 click or inputs manually.
(function () {
"use strict";
const OFFLINE_KW = [
  "elden","sekiro","souls","bloodborne","cyberpunk","witcher","god of war","ragnarok",
  "tsushima","red dead","baldur","hollow knight","silksong","hades","black myth","wukong",
  "spider-man","resident evil","alan wake","starfield","persona","metaphor","final fantasy",
  "lies of p","armored core","expedition 33","kingdom come","hogwarts","stray","celeste","undertale","stalker"
];
// FIX #154/#303: nearby test servers for known online games (story games default to offline unless matched or ticked)
const PARIS = { host: "dynamodb.eu-west-3.amazonaws.com:443", region: "Paris, France (AWS)" };
const FRANKFURT = { host: "dynamodb.eu-central-1.amazonaws.com:443", region: "Frankfurt, Germany (AWS)" };
const PING_PRESETS = [
  { keys: ["league","lol","tft","teamfight","2xko","valorant","runeterra","lor","bacon"], at: PARIS },
  { keys: ["fc","fc 24","fc 25","fc 26","fc24","fc25","fc26","fifa","ea sports","apex","battlefield"], at: FRANKFURT },
  { keys: ["cs2","counter-strike","counter strike","dota","deadlock"], at: FRANKFURT },
  { keys: ["fortnite","rocket league","fall guys"], at: FRANKFURT },
  { keys: ["overwatch","warzone","call of duty","diablo","world of warcraft","hearthstone"], at: PARIS },
  { keys: ["marvel rivals","naraka","pubg","tarkov","rust","path of exile"], at: FRANKFURT },
  { keys: ["rainbow six","siege","xdefiant","the finals","delta force","fragpunk"], at: FRANKFURT },
  { keys: ["genshin","honkai","star rail","wuthering","wuwa","zenless","zzz"], at: FRANKFURT },
  { keys: ["destiny 2","warframe","helldivers","street fighter 6","tekken 8","brawlhalla","smite","paladins","ffxiv","guild wars","roblox"], at: FRANKFURT }
];
const CSS = `
.launchers-strip { display:flex; align-items:center; gap:6px; flex-wrap:wrap; }
.launcher-pill { display:inline-flex; align-items:center; height:29px; background:rgba(255,255,255,0.035); border:1px solid var(--line); border-radius:calc(var(--radius)*0.72); overflow:hidden; transition:0.12s ease; }
.launcher-pill:hover { border-color:rgba(var(--accent-rgb),0.55); background:rgba(var(--accent-rgb),0.08); }
.launcher-main-btn { height:100%; padding:0 9px; display:inline-flex; align-items:center; gap:6px; font-size:11.5px; font-weight:600; color:var(--ink); white-space:nowrap; }
.launcher-cfg-btn { height:100%; min-width:24px; padding:0 5px; display:inline-flex; align-items:center; justify-content:center; border-left:1px solid var(--line); color:var(--ink-muted); font-size:11px; }
.launcher-cfg-btn:hover { color:var(--ink); background:rgba(255,255,255,0.08); }
.ln-ico-img { width:16px; height:16px; object-fit:contain; border-radius:3px; flex-shrink:0; }
.ln-dot { width:6px; height:6px; border-radius:50%; background:var(--ink-muted); opacity:0.5; }
.ln-dot.on { background:var(--ok); opacity:1; }
.game-tile { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:var(--radius); overflow:hidden; display:flex; flex-direction:column; transition:border-color 0.14s ease; }
.game-tile:hover { border-color:rgba(var(--accent-rgb),0.55); }
.game-cover { height:66px; background-size:cover; background-position:center; position:relative; display:flex; align-items:flex-end; justify-content:space-between; padding:8px 10px; border-bottom:1px solid var(--line); }
.game-cover::before { content:""; position:absolute; inset:0; background:linear-gradient(180deg,rgba(0,0,0,0.12) 0%,rgba(10,12,16,0.84) 100%); }
.game-cover > * { position:relative; z-index:1; }
.game-body { padding:10px; display:flex; flex-direction:column; gap:8px; flex:1; }
.linked-sites-wrap { display:flex; flex-wrap:wrap; gap:4px; }
.game-icon-badge { width:32px; height:32px; border-radius:7px; object-fit:contain; background:rgba(8,10,14,0.72); border:1px solid rgba(255,255,255,0.18); padding:2px; flex-shrink:0; }
.game-icon-fallback { width:32px; height:32px; border-radius:7px; display:inline-flex; align-items:center; justify-content:center; background:rgba(8,10,14,0.72); border:1px solid var(--accent); font-family:var(--font-mono); font-size:11px; font-weight:800; flex-shrink:0; }
.icon-preview-box { width:44px; height:44px; border-radius:9px; background:rgba(0,0,0,0.38); border:1px solid var(--line); display:flex; align-items:center; justify-content:center; flex-shrink:0; overflow:hidden; }
.cover-preview-box { width:84px; height:44px; border-radius:8px; background:rgba(0,0,0,0.38); border:1px solid var(--line); background-size:cover; background-position:center; display:flex; align-items:center; justify-content:center; flex-shrink:0; overflow:hidden; font-size:10px; color:var(--ink-muted); }
.gm-status-line { font-size:11px; color:var(--accent); min-height:16px; margin-top:2px; }
.gm-lbl { font-size:11.5px; color:var(--ink-soft); margin-bottom:4px; }
.gm-sec { border-top:1px solid var(--line); padding-top:10px; }
.gm-cand-panel { background:rgba(0,0,0,0.28); border:1px solid var(--line); border-radius:8px; padding:8px 9px; display:flex; flex-direction:column; gap:7px; }
.gm-cand-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(225px,1fr)); gap:6px; max-height:178px; overflow-y:auto; }
.gm-cand-card { display:flex; align-items:center; gap:8px; padding:5px 7px; border-radius:7px; background:rgba(255,255,255,0.03); border:1px solid var(--line); text-align:left; transition:border-color 0.12s ease; }
.gm-cand-card:hover { border-color:rgba(var(--accent-rgb),0.65); background:rgba(var(--accent-rgb),0.07); }
.gm-cand-thumb { width:72px; height:36px; border-radius:5px; background:rgba(0,0,0,0.45); border:1px solid rgba(255,255,255,0.08); object-fit:cover; flex-shrink:0; }
`;
const EDIT_SVG = `<svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z"/></svg>`;

let scanCache = [], tempIcon = "", tempCover = "", tempComps = [], tempSites = new Set(), pendingSites = [];
let modalCandidates = [], modalClues = [], candReqSeq = 0;
let userToggledOnline = false, busyDialog = false, launchBusy = false;

// ======================= HELPERS =======================
const $ = (id) => document.getElementById(id);
const escH = (s) => String(s == null ? "" : s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/\x22/g, "&quot;").replace(/\x27/g, "&#39;");
const low = (s) => String(s || "").trim().toLowerCase();
const simpleKey = (s) => low(s).replace(/[^a-z0-9]+/g, "");
const isUri = (p) => /^[a-z][a-z0-9+.-]*:\/\//i.test(String(p || "").trim());
const safeColor = (c) => /^#[0-9a-fA-F]{6}$/.test(String(c || "")) ? String(c) : "#76b900";
const safeImg = (u) => /^(data:image\/|https:\/\/)/i.test(String(u || "").trim()) ? String(u).trim() : "";
const cssUrl = (u) => "url('" + safeImg(u).replace(/[\\'"()\s]/g, (ch) => "%" + ch.charCodeAt(0).toString(16).padStart(2, "0")) + "')";
const tryRust = async (cmd, args) => {
  const r = await window.rustTry(cmd, args);
  if (r && r.ok) return { ok: true, value: r.value, error: "" };
  const e = r && r.error;
  return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};
function modalMsg(msg) { setStatus(msg); const el = $("gm-modal-msg"); if (el) el.textContent = msg; }
// FIX #155: a mistyped address no longer stops the page with an error
function parseSite(raw) {
  try {
    const u = new URL(cleanUrl(String(raw || "").trim()));
    return (u.protocol === "https:" || u.protocol === "http:") ? u : null;
  } catch (e) { return null; }
}
const siteHost = (raw) => { const u = parseSite(raw); return u ? u.hostname.replace(/^www\./, "") : ""; };
async function iconFor(path) {
  if (!path || isUri(path) || !window.isRustEngine()) return "";
  const r = await tryRust("extract_file_icon", { targetPath: path });
  return r.ok ? safeImg(r.value) : "";
}
const fileTitle = (p) => String(p).split(/[\\/]/).pop().replace(/\.(exe|lnk|url)$/i, "");
const isGenericStem = (s) => {
  const k = simpleKey(String(s || "").replace(/-(win64|win32|wingdk)-shipping$/i, ""));
  return !k || ["game","client","launcher","launch","play","start","shipping","main","unrealgame","ue4game","ue5game","bootstrappackagedgame","application"].includes(k);
};

// Only one Windows file picker at a time.
async function pickExe(message) {
  if (busyDialog || !window.isRustEngine()) return "";
  busyDialog = true;
  try {
    if (message) modalMsg(message);
    const r = await tryRust("pick_exe_file");
    if (!r.ok) { modalMsg("Could not open the file picker: " + r.error); return ""; }
    if (!r.value && message) modalMsg("");
    return r.value || "";
  } finally { busyDialog = false; }
}
async function pickImage(message) {
  if (busyDialog || !window.isRustEngine()) return "";
  busyDialog = true;
  try {
    modalMsg(message);
    const r = await tryRust("pick_image_file");
    if (!r.ok) { modalMsg("Could not open the image: " + r.error); return ""; }
    if (!r.value) modalMsg("");
    return r.value || "";
  } finally { busyDialog = false; }
}
// FIX #155: the first click asks, the second click within 3 seconds deletes
function armedClick(btn, askText) {
  if (btn.dataset.armed === "1") return true;
  const old = btn.innerHTML;
  btn.dataset.armed = "1";
  btn.textContent = askText;
  setTimeout(() => { if (btn.isConnected) { btn.dataset.armed = ""; btn.innerHTML = old; } }, 3000);
  return false;
}
function resizeDataUrl(dataUrl, maxDim, mime, quality) {
  return new Promise((resolve) => {
    if (!dataUrl) return resolve("");
    const img = new Image();
    img.onload = () => {
      const c = document.createElement("canvas");
      const asIcon = mime === "image/png" && maxDim <= 128;
      const s = asIcon ? Math.min(maxDim / img.width, maxDim / img.height) : Math.min(1, maxDim / Math.max(img.width, img.height));
      const w = Math.max(1, Math.round(img.width * s)), h = Math.max(1, Math.round(img.height * s));
      c.width = asIcon ? maxDim : w;
      c.height = asIcon ? maxDim : h;
      c.getContext("2d").drawImage(img, Math.round((c.width - w) / 2), Math.round((c.height - h) / 2), w, h);
      resolve(c.toDataURL(mime || "image/jpeg", quality || 0.82));
    };
    img.onerror = () => resolve("");
    img.src = dataUrl;
  });
}
function hasTitlePhrase(normTitle, phrase) {
  const words = " " + String(normTitle || "").replace(/[^a-z0-9]+/g, " ").trim() + " ";
  const target = " " + String(phrase || "").toLowerCase().replace(/[^a-z0-9]+/g, " ").trim() + " ";
  return target.trim() !== "" && words.includes(target);
}
// FIX #303: only known online/multiplayer titles default to online=true; unknown story games stay offline
// unless Steam metadata or the user marks them as online.
function inferOnlineAndPing(gameName) {
  const n = low(gameName);
  if (!n || OFFLINE_KW.some((k) => hasTitlePhrase(n, k))) return { isOnline: false, host: "", region: "" };
  const hit = PING_PRESETS.find((p) => p.keys.some((k) => hasTitlePhrase(n, k)));
  if (!hit) return { isOnline: false, host: "", region: "" };
  return { isOnline: true, host: hit.at.host, region: hit.at.region };
}
window.inferOnlineAndPing = inferOnlineAndPing;

// ======================= POWER MODE PER GAME =======================
const isKeep = (raw) => ["", "keep", "none", "off"].includes(low(raw));
function powerInfo(raw) {
  if (isKeep(raw)) return null;
  const opt = window.ZMPower ? window.ZMPower.resolve(raw) : null;
  if (opt) return { id: opt.id, label: opt.label, color: safeColor(opt.color) };
  if (window.ZMPower && window.ZMPower.ready()) return null;
  return { id: String(raw), label: "Saved power mode", color: "#9ca5b5" };
}
function fillPowerSelect(raw) {
  const sel = $("gm-power"); if (!sel) return;
  const modes = (window.ZMPower && window.ZMPower.ready()) ? window.ZMPower.modes() : [];
  const cur = powerInfo(raw);
  const opts = [{ id: "keep", label: "Keep current mode" }].concat(modes);
  if (cur && !opts.some((o) => o.id === cur.id)) opts.push(cur);
  sel.innerHTML = opts.map((o) => `<option value="${escH(o.id)}">${escH(o.label)}</option>`).join("");
  sel.value = cur ? cur.id : "keep";
  sel.dataset.raw = sel.value;
}

// ======================= PAGE AND DIALOG MARKUP =======================
function injectDom() {
  if (!$("zm-games-css")) {
    const st = document.createElement("style");
    st.id = "zm-games-css"; st.textContent = CSS;
    document.head.appendChild(st);
  }
  const pg = $("page-games");
  if (pg) {
    pg.innerHTML = `<div class="card" style="display:flex;flex-direction:column;gap:10px;">
<div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:10px;">
<div><div style="font-weight:700;font-size:14px;">My Games</div>
<div class="sec-sub">Start a game together with its companion apps, websites and power mode.</div></div>
<button type="button" class="btn btn-accent" data-gm="editGame" data-id="">+ Add Game</button>
</div>
<div class="launchers-strip" id="games-launchers-strip" style="border-top:1px solid var(--line);padding-top:9px;"></div>
</div>
<div class="grid-auto" id="full-games-grid"></div>`;
  }
  const modals = $("modals-mount");
  if (!modals || $("game-modal")) return;
  const w = document.createElement("div");
  w.innerHTML = `<div class="modal-bg" id="game-modal">
<div class="modal-box" style="max-width:575px;">
<div class="sec-head">
<div><span class="sec-title" id="game-modal-title">Add Game</span><div class="gm-status-line" id="gm-modal-msg"></div></div>
<button type="button" class="btn btn-sm" data-gm="closeGame">Close</button>
</div>
<input type="hidden" id="gm-id" />
<div style="display:flex;flex-direction:column;gap:10px;">
<div><div class="gm-lbl">Game File or Shortcut</div>
<div style="display:flex;gap:5px;">
<input type="text" class="inp" id="gm-path" placeholder="Choose the game's .exe or shortcut (detects real name & covers)" style="flex:1;min-width:0;" />
<button type="button" class="btn btn-accent btn-sm" data-gm="browseExe">Browse</button>
</div>
</div>
<div class="grid-2">
<div><div class="gm-lbl">Game Name (pick below or type manually)</div>
<div style="display:flex;gap:5px;">
<input type="text" class="inp" id="gm-name" dir="auto" placeholder="League of Legends, 2XKO, Elden Ring..." style="flex:1;min-width:0;" />
<button type="button" class="btn btn-sm" data-gm="findCandidates" title="Suggest game names and covers from the .exe, folder and Steam">Suggest</button>
</div>
</div>
<div><div class="gm-lbl">Power Mode When Playing</div><select class="sel" id="gm-power" style="width:100%;"></select></div>
</div>
<div id="gm-candidates-box" style="display:none;"></div>
<div class="grid-2">
<div><div class="gm-lbl">Icon</div>
<div style="display:flex;align-items:center;gap:7px;">
<div class="icon-preview-box" id="gm-icon-preview"></div>
<div style="display:flex;flex-wrap:wrap;gap:4px;">
<button type="button" class="btn btn-sm" data-gm="autoIcon">Use Game Icon</button>
<button type="button" class="btn btn-sm" data-gm="pickIcon">Choose Image</button>
<button type="button" class="btn btn-sm" id="gm-clear-icon" data-gm="clearIcon" title="Remove icon" style="display:none;">&times;</button>
</div>
</div>
</div>
<div><div class="gm-lbl">Cover and Color</div>
<div style="display:flex;gap:6px;align-items:center;">
<div class="cover-preview-box" id="gm-cover-preview">No cover</div>
<input type="color" id="gm-color" value="#76b900" title="Accent color" />
<div style="display:flex;flex-wrap:wrap;gap:4px;flex:1;">
<button type="button" class="btn btn-sm" data-gm="pickCover">File</button>
<button type="button" class="btn btn-sm" data-gm="toggleCoverUrl" title="Paste an https:// cover image link">URL</button>
<button type="button" class="btn btn-sm" id="gm-clear-cover" data-gm="clearCover" title="Remove cover" style="display:none;">&times;</button>
</div>
</div>
<div id="gm-cover-url-row" style="display:none;gap:5px;margin-top:5px;">
<input type="text" class="inp" id="gm-cover-url-inp" placeholder="https://.../cover.jpg" style="flex:1;min-width:0;height:26px;font-size:11px;" />
<button type="button" class="btn btn-accent btn-sm" data-gm="applyCoverUrl">Apply</button>
</div>
</div>
</div>
<label style="display:flex;align-items:center;gap:7px;font-size:12px;cursor:pointer;">
<input type="checkbox" id="gm-online" checked />
<span>Online game (adds it to the Ping tab)</span>
</label>
<div class="gm-sec">
<div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:4px;">
<span class="sec-title">Companion Apps</span>
<button type="button" class="btn btn-sm" data-gm="browseComp">+ Browse Any App</button>
</div>
<div class="sec-sub" style="margin-bottom:7px;">These open with the game. Apps that are already running are skipped.</div>
<div id="gm-companions-checklist" style="display:flex;flex-wrap:wrap;gap:5px;"></div>
</div>
<div class="gm-sec">
<div class="sec-title" style="margin-bottom:4px;">Websites</div>
<div id="gm-suggested-box" style="margin-bottom:8px;"></div>
<div id="gm-sites-checklist" style="display:flex;flex-wrap:wrap;gap:5px;margin-bottom:8px;"></div>
<div style="display:flex;flex-wrap:wrap;gap:5px;">
<input type="text" class="inp" id="gm-inline-site-name" placeholder="Name" style="flex:1 1 110px;min-width:0;" />
<input type="text" class="inp" id="gm-inline-site-url" placeholder="https://..." style="flex:2 1 150px;min-width:0;" />
<button type="button" class="btn btn-sm" data-gm="addSite">+ Add</button>
</div>
</div>
<div><div class="gm-lbl">Notes</div><textarea class="txt" id="gm-notes" style="width:100%;min-height:52px;" placeholder="Builds, settings or reminders"></textarea></div>
<div style="display:flex;justify-content:flex-end;gap:8px;margin-top:4px;">
<button type="button" class="btn" data-gm="closeGame">Cancel</button>
<button type="button" class="btn btn-accent" data-gm="saveGame">Save Game</button>
</div>
</div>
</div></div>
<div class="modal-bg" id="scan-games-modal">
<div class="modal-box" style="max-width:550px;">
<div class="sec-head"><span class="sec-title">Games Found on This PC</span><button type="button" class="btn btn-sm" data-gm="closeScan">Done</button></div>
<div id="scan-games-body" style="display:flex;flex-direction:column;gap:6px;max-height:360px;overflow-y:auto;"></div>
</div>
</div>`;
  while (w.firstElementChild) modals.appendChild(w.firstElementChild);
  ["game-modal", "scan-games-modal"].forEach((id) => {
    $(id).addEventListener("click", (ev) => { if (ev.target === ev.currentTarget) closeModal(id); });
  });
  $("gm-name").addEventListener("input", () => window.onGameModalNameInput());
  $("gm-name").addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") { ev.preventDefault(); loadGameCandidates($("gm-path").value.trim(), $("gm-name").value.trim(), false); }
  });
  $("gm-path").addEventListener("change", () => {
    const p = $("gm-path").value.trim();
    if (p) {
      window.captureIconFromCurrentPath();
      loadGameCandidates(p, $("gm-name").value.trim(), !$("gm-name").value.trim());
    }
  });
  $("gm-color").addEventListener("input", () => renderCoverPrev());
  $("gm-cover-url-inp").addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") { ev.preventDefault(); applyManualCoverUrl(); }
  });
  $("gm-online").addEventListener("change", () => { userToggledOnline = true; });
  $("gm-power").addEventListener("change", (ev) => { ev.target.dataset.raw = ev.target.value; });

  // CSP-safe fallback if a remote cover thumbnail fails to load
  document.addEventListener("error", (ev) => {
    const t = ev.target;
    if (t && t.tagName === "IMG" && t.classList && t.classList.contains("gm-cand-thumb")) {
      t.style.visibility = "hidden";
    }
  }, true);
}

// ======================= LAUNCHERS =======================
function renderLaunchersBars() {
  const html = state.launchers.map((ln) => {
    const ok = Boolean(ln.path && ln.path.trim()), id = escH(ln.id), name = escH(ln.name);
    const ico = safeImg(ln.icon)
      ? `<img src="${escH(safeImg(ln.icon))}" class="ln-ico-img" alt="" />`
      : `<span class="site-badge" style="color:${safeColor(ln.color)};">${escH(ln.badge || badgeFromName(ln.name))}</span>`;
    return `<div class="launcher-pill"><button type="button" class="launcher-main-btn" data-gm="openLauncher" data-id="${id}" title="${ok ? "Open " : "Find "}${name}">${ico}<span>${name}</span><span class="ln-dot ${ok ? "on" : ""}"></span></button>` +
      `<button type="button" class="launcher-cfg-btn" data-gm="relinkLauncher" data-id="${id}" title="Choose the file for ${name}">${EDIT_SVG}</button>` +
      `<button type="button" class="launcher-cfg-btn" data-gm="removeLauncher" data-id="${id}" title="Remove ${name}">&times;</button></div>`;
  }).join("") +
    `<button type="button" class="btn btn-sm" data-gm="addLauncher">+ Launcher</button><button type="button" class="btn btn-sm" data-gm="openScan">Scan PC Games</button>`;
  ["home-launchers-strip", "games-launchers-strip"].forEach((id) => { const el = $(id); if (el) el.innerHTML = html; });
}
window.openOrLinkLauncher = async (id, relink) => {
  const ln = state.launchers.find((x) => x.id === id);
  if (!ln) return;
  if (!ln.path || !ln.path.trim() || relink) {
    const p = await pickExe();
    if (!p) return;
    ln.path = p;
    ln.icon = (await iconFor(p)) || ln.icon || "";
    saveState(); renderLaunchersBars(); setStatus("Linked " + ln.name + ".");
    if (relink) return;
  }
  const r = await tryRust("launch_single", { target: ln.path });
  setStatus(r.ok ? ("Opening " + ln.name + "...") : ("Could not open " + ln.name + ": " + r.error));
};
window.addCustomLauncher = async () => {
  const p = await pickExe();
  if (!p) return;
  const nm = fileTitle(p);
  state.launchers.push({ id: "ln_" + Date.now(), name: nm, fullName: nm, path: p, icon: await iconFor(p), badge: badgeFromName(nm), color: "#76b900" });
  saveState(); renderLaunchersBars(); setStatus("Added " + nm + ".");
};
function removeLauncher(id) {
  const ln = state.launchers.find((x) => x.id === id);
  if (!ln) return;
  state.launchers = state.launchers.filter((x) => x.id !== id);
  if (!Array.isArray(state.launchersRemoved)) state.launchersRemoved = [];
  if (!state.launchersRemoved.includes(id)) state.launchersRemoved.push(id);
  saveState(); renderLaunchersBars(); setStatus("Removed " + ln.name + ".");
}

// ======================= GAME CARDS =======================
function buildGameCardHtml(g, detailed) {
  const id = escH(g.id), color = safeColor(g.color), cover = safeImg(g.cover), icon = safeImg(g.icon);
  const bg = cover ? `background-image:${cssUrl(cover)}` : `background:linear-gradient(135deg, ${color}33, rgba(15,18,25,0.95))`;
  const sites = (g.siteIds || []).map((sid) => state.sites.find((s) => s.id === sid)).filter(Boolean);
  const comps = g.companionApps || [], pwr = powerInfo(g.power);
  const ico = icon
    ? `<img src="${escH(icon)}" class="game-icon-badge" alt="" />`
    : `<span class="game-icon-fallback" style="border-color:${color};color:${color};">${escH(badgeFromName(g.name))}</span>`;
  const tags = (pwr ? `<span class="mini-tag" style="border-color:${pwr.color}55;color:${pwr.color};" title="Power mode when playing">${escH(pwr.label)}</span>` : "") +
    comps.map((c) => `<span class="mini-tag">+ ${escH(c.name)}</span>`).join("") +
    (g.online === false ? `<span class="mini-tag">Offline</span>` : `<span class="mini-tag" style="color:var(--ok);">Online</span>`);
  const chips = sites.map((s) => `<button type="button" class="chip" data-gm="openSite" data-id="${escH(s.id)}" data-game="${id}">${escH(s.name)}</button>`).join("") +
    `<button type="button" class="chip" data-gm="newSite" data-game="${id}">+ Site</button>`;
  const canRun = Boolean((g.path && g.path.trim()) || comps.length);
  const runTxt = (g.path && comps.length) ? `Play + ${comps.length} App${comps.length > 1 ? "s" : ""}` : (g.path ? "Play" : `Open Apps (${comps.length})`);
  return `<div class="game-tile"><div class="game-cover" style="${escH(bg)};border-top:2px solid ${color};">` +
    `<div style="display:flex;align-items:center;gap:8px;min-width:0;">${ico}<span dir="auto" style="font-weight:700;font-size:13.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">${escH(g.name)}</span></div>` +
    `<button type="button" class="icon-btn" style="width:24px;height:24px;background:rgba(0,0,0,0.48);flex-shrink:0;" data-gm="editGame" data-id="${id}" title="Edit game">${EDIT_SVG}</button></div>` +
    `<div class="game-body"><div style="display:flex;flex-wrap:wrap;gap:4px;align-items:center;">${tags}</div><div class="linked-sites-wrap">${chips}</div>` +
    (detailed && g.notes ? `<div class="sec-sub" style="background:rgba(0,0,0,0.25);padding:6px 8px;border-radius:6px;white-space:pre-line;">${escH(g.notes)}</div>` : "") +
    `<div style="display:flex;gap:6px;margin-top:auto;padding-top:4px;">` +
    (canRun ? `<button type="button" class="btn btn-accent btn-sm" style="flex:1;" data-gm="play" data-id="${id}">${escH(runTxt)}</button>` : `<button type="button" class="btn btn-sm" style="flex:1;" data-gm="editGame" data-id="${id}">Choose Game File</button>`) +
    (sites.length ? `<button type="button" class="btn btn-sm" style="flex:1;" data-gm="sitesOnly" data-id="${id}">Sites</button>` : "") +
    (detailed ? `<button type="button" class="btn btn-danger btn-sm" data-gm="deleteGame" data-id="${id}" title="Delete game">&times;</button>` : "") + `</div></div></div>`;
}
function renderGamesViews() {
  const homeLn = $("home-launchers-mount"), homeGm = $("home-games-mount"), fullGrid = $("full-games-grid");
  const empty = `<div class="sec-sub">No games yet. Click Scan PC Games, or add one yourself.</div>`;
  if (homeLn) {
    homeLn.style.display = "";
    homeLn.innerHTML = `<div class="card" style="padding:9px 12px;"><div class="launchers-strip" id="home-launchers-strip"></div></div>`;
  }
  if (homeGm) {
    homeGm.style.display = "";
    homeGm.innerHTML = `<div class="card"><div class="sec-head"><span class="sec-title">My Games</span><div style="display:flex;gap:6px;"><button type="button" class="btn btn-sm" data-gm="editGame" data-id="">+ Add Game</button><button type="button" class="btn btn-sm" data-gm="manage">Manage All</button></div></div><div class="grid-auto">${state.games.map((g) => buildGameCardHtml(g, false)).join("") || empty}</div></div>`;
  }
  if (fullGrid) fullGrid.innerHTML = state.games.map((g) => buildGameCardHtml(g, true)).join("") || empty;
  renderLaunchersBars();
}

// ======================= PC SCAN =======================
async function scanPc() {
  const r = await tryRust("scan_pc_apps");
  if (r.ok && Array.isArray(r.value)) { scanCache = r.value; return ""; }
  return r.error || "The scan returned nothing.";
}
async function syncDetectedFromPc() {
  if (!window.isRustEngine() || window.__ZM_RESTORING_BACKUP__) return;
  if (await scanPc()) return;
  const removed = Array.isArray(state.launchersRemoved) ? state.launchersRemoved : [];
  let changed = false;
  for (const d of scanCache) {
    if (!d.installed || !d.path) continue;
    if (d.category === "launcher") {
      const ln = state.launchers.find((x) => x.id === d.id);
      if (ln) {
        if (!ln.path || ln.path.startsWith("steam://")) { ln.path = d.path; changed = true; }
      } else if (!removed.includes(d.id) && !state.launchers.some((x) => low(x.path) === low(d.path))) {
        // FIX #152: installed launchers are added. Ones the user removed stay removed.
        state.launchers.push({ id: d.id, name: d.name, fullName: d.name, path: d.path, icon: "", badge: badgeFromName(d.name), color: "#76b900" });
        changed = true;
      }
    } else if (d.category === "companion") {
      const cp = state.companionCatalog.find((x) => x.id === d.id);
      if (!cp) { state.companionCatalog.push({ id: d.id, name: d.name, path: d.path, icon: "" }); changed = true; }
      else if (!cp.path) { cp.path = d.path; changed = true; }
    }
  }
  for (const item of [...state.launchers, ...state.companionCatalog, ...state.games]) {
    if (item.path && !item.icon && !isUri(item.path)) {
      const ic = await iconFor(item.path);
      if (ic) { item.icon = ic; changed = true; }
    }
  }
  if (changed) { saveState(); renderGamesViews(); }
}
const scannedGames = () => scanCache.filter((x) => x.category === "game");
window.openScanGamesModal = async (keepList) => {
  openModalEl("scan-games-modal");
  const body = $("scan-games-body");
  if (!body) return;
  if (!keepList) {
    body.innerHTML = `<div class="sec-sub">Looking for games...</div>`;
    const err = window.isRustEngine() ? await scanPc() : "ZM Core is not connected.";
    if (err) { body.innerHTML = `<div class="sec-sub">The scan failed: ${escH(err)}</div>`; return; }
  }
  const list = scannedGames();
  if (!list.length) {
    body.innerHTML = `<div class="sec-sub">No games were found automatically. Use Add Game, then Browse, to choose one yourself.</div>`;
    return;
  }
  body.innerHTML = list.map((g, i) => {
    const known = state.games.some((e) => low(e.name) === low(g.name) || (e.path && low(e.path) === low(g.path)));
    return `<div class="site-card"><div style="min-width:0;flex:1;"><div style="font-weight:600;">${escH(g.name)}</div><div class="sec-sub" style="font-family:var(--font-mono);font-size:10.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escH(g.path)}</div></div>` +
      `<div style="display:flex;gap:5px;flex-shrink:0;">` +
      `<button type="button" class="btn btn-sm" data-gm="reviewScanGame" data-idx="${i}" title="Pick from suggested covers & names or edit manually">Pick Name/Cover</button>` +
      `<button type="button" class="btn ${known ? "" : "btn-accent"} btn-sm" data-gm="importGame" data-idx="${i}">${known ? "Update" : "+ Add"}</button>` +
      `</div></div>`;
  }).join("");
};
// FIX #201: opens the Add/Edit dialog pre-filled with the scanned game's path and visual Name & Cover candidates
async function reviewScannedGameInModal(i) {
  const item = scannedGames()[i];
  if (!item) return;
  const ex = state.games.find((e) => low(e.name) === low(item.name) || (e.path && low(e.path) === low(item.path)));
  closeModal("scan-games-modal");
  window.openGameModal(ex ? ex.id : "");
  if (!ex) {
    $("gm-path").value = item.path || "";
    $("gm-name").value = item.name || "";
    window.onGameModalNameInput();
    const ic = await iconFor(item.path);
    if (ic) { tempIcon = ic; renderIconPrev(); }
    loadGameCandidates(item.path, item.name, true);
  }
}
window.importScannedGame = async (i) => {
  const item = scannedGames()[i];
  if (!item) return;
  const ic = await iconFor(item.path);
  let targetGame = state.games.find((e) => low(e.name) === low(item.name) || (e.path && low(e.path) === low(item.path)));
  const wasExisting = Boolean(targetGame);
  if (targetGame) {
    targetGame.path = item.path;
    if (ic) targetGame.icon = ic;
  } else {
    const meta = inferOnlineAndPing(item.name);
    // FIX #151: a new game keeps the current power mode until the user chooses one
    targetGame = { id: "g_" + Date.now() + "_" + i, name: item.name, color: "#76b900", cover: "", icon: ic, path: item.path, online: meta.isOnline, pingHost: meta.host, pingRegion: meta.region, companionApps: [], power: "keep", siteIds: [], notes: "" };
    state.games.push(targetGame);
  }
  saveState(); renderAll(); ZM.emit("gamesUpdated");
  window.openScanGamesModal(true);
  setStatus((wasExisting ? "Updated " : "Added ") + item.name + ".");

  // FIX #201: fetch verified cover in background if missing, without inventing unrelated game names
  if (window.isRustEngine() && !targetGame.cover) {
    const r = await tryRust("suggest_game_candidates", { targetPath: item.path, query: item.name });
    if (r.ok && r.value && Array.isArray(r.value.candidates) && r.value.candidates.length) {
      const top = r.value.candidates[0];
      const live = state.games.find((x) => x.id === targetGame.id);
      if (live && !live.cover && safeImg(top.cover_url)) {
        live.cover = safeImg(top.cover_url);
        saveState(); renderGamesViews();
      }
    }
  }
};

// ======================= NAME & COVER SUGGESTIONS (FIX #201) =======================
function renderCoverPrev() {
  const box = $("gm-cover-preview");
  if (!box) return;
  const src = safeImg(tempCover);
  const clr = safeColor($("gm-color") && $("gm-color").value);
  if (src) {
    box.style.backgroundImage = cssUrl(src);
    box.textContent = "";
  } else {
    box.style.backgroundImage = `linear-gradient(135deg, ${clr}44, rgba(15,18,25,0.95))`;
    box.textContent = "Color only";
  }
  if ($("gm-clear-cover")) $("gm-clear-cover").style.display = src ? "" : "none";
}
function applyManualCoverUrl() {
  const inp = $("gm-cover-url-inp");
  if (!inp) return;
  const valid = safeImg(inp.value);
  if (!valid) {
    modalMsg("Enter an https:// image link (or use File to pick from your PC).");
    return;
  }
  tempCover = valid;
  inp.value = "";
  $("gm-cover-url-row").style.display = "none";
  renderCoverPrev();
  modalMsg("Cover link applied.");
}
function renderCandidatesPanel(loadingText) {
  const box = $("gm-candidates-box");
  if (!box) return;
  if (loadingText) {
    box.style.display = "";
    box.innerHTML = `<div class="gm-cand-panel"><div class="sec-sub">${escH(loadingText)}</div></div>`;
    return;
  }
  if (!modalCandidates.length && !modalClues.length) {
    box.style.display = "none";
    box.innerHTML = "";
    return;
  }
  box.style.display = "";
  const cluesHtml = modalClues.length
    ? `<div style="display:flex;align-items:center;gap:5px;flex-wrap:wrap;"><span class="sec-sub" style="font-size:10.5px;">Names from files:</span>` +
      modalClues.map((c) => `<button type="button" class="chip" style="height:20px;font-size:10.5px;" data-gm="useClueName" data-name="${escH(c)}" title="Use this name">${escH(c)}</button>`).join("") +
      `</div>`
    : "";
  const cardsHtml = modalCandidates.length
    ? `<div class="gm-cand-grid">` + modalCandidates.map((c, idx) => {
        const img = safeImg(c.cover_url);
        const thumb = img
          ? `<img src="${escH(img)}" class="gm-cand-thumb" alt="" />`
          : `<div class="gm-cand-thumb" style="display:flex;align-items:center;justify-content:center;font-size:10px;color:var(--ink-muted);">No art</div>`;
        return `<div class="gm-cand-card">` +
          thumb +
          `<div style="min-width:0;flex:1;display:flex;flex-direction:column;gap:3px;">` +
          `<div dir="auto" style="font-weight:700;font-size:11.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" title="${escH(c.title)}">${escH(c.title)}</div>` +
          `<div class="sec-sub" style="font-size:10px;">${escH(c.source || "Match")}</div>` +
          `<div style="display:flex;gap:4px;margin-top:1px;">` +
          `<button type="button" class="btn btn-accent btn-sm" style="height:20px;padding:0 6px;font-size:10px;" data-gm="applyCand" data-idx="${idx}">Pick Both</button>` +
          (img ? `<button type="button" class="btn btn-sm" style="height:20px;padding:0 6px;font-size:10px;" data-gm="applyCandCover" data-idx="${idx}" title="Keep your typed name and use only this cover">Cover Only</button>` : "") +
          `</div></div></div>`;
      }).join("") + `</div>`
    : `<div class="sec-sub" style="font-size:11px;">No online covers matched. Type any name above or choose a cover file/URL manually.</div>`;

  box.innerHTML = `<div class="gm-cand-panel">` +
    `<div style="display:flex;align-items:center;justify-content:space-between;gap:6px;">` +
    `<span class="sec-sub" style="font-weight:600;color:var(--ink);">Suggested Names &amp; Covers (pick one or type your own)</span>` +
    `<button type="button" class="btn btn-sm" style="height:20px;padding:0 6px;font-size:10px;" data-gm="hideCandidates">Hide</button>` +
    `</div>` + cluesHtml + cardsHtml + `</div>`;
}
async function loadGameCandidates(pathVal, queryVal, autoApplyBest) {
  if (!window.isRustEngine()) return;
  const p = String(pathVal || "").trim();
  const q = String(queryVal || "").trim();
  if (!p && !q) {
    modalMsg("Choose a game .exe first or type part of the game's name, then click Suggest.");
    return;
  }
  const seq = ++candReqSeq;
  renderCandidatesPanel("Checking game files and searching for matching covers...");
  const r = await tryRust("suggest_game_candidates", {
    targetPath: p || null,
    query: q || null
  });
  if (seq !== candReqSeq) return;
  if (!r.ok || !r.value) {
    modalCandidates = []; modalClues = [];
    renderCandidatesPanel("");
    modalMsg("Could not load suggestions: " + (r.error || "Unknown error"));
    return;
  }
  const data = r.value;
  modalCandidates = Array.isArray(data.candidates) ? data.candidates : [];
  modalClues = Array.isArray(data.detected_clues) ? data.detected_clues : [];

  if (autoApplyBest) {
    const curName = $("gm-name").value.trim();
    const rawStem = p ? fileTitle(p) : "";
    if ((!curName || isGenericStem(curName) || low(curName) === low(rawStem)) && data.best_guess_name) {
      $("gm-name").value = data.best_guess_name;
      window.onGameModalNameInput();
    }
    if (!tempCover && modalCandidates.length) {
      const top = modalCandidates[0];
      if (safeImg(top.cover_url)) {
        tempCover = safeImg(top.cover_url);
        renderCoverPrev();
      }
      if (!userToggledOnline && !$("gm-id").value && typeof top.is_online === "boolean") {
        $("gm-online").checked = top.is_online;
      }
    }
  }
  renderCandidatesPanel("");
  if (modalCandidates.length) {
    modalMsg(`Found ${modalCandidates.length} suggestion${modalCandidates.length > 1 ? "s" : ""}. Pick any card below or type manually.`);
  } else if (modalClues.length) {
    modalMsg("Detected local file names. Click one below or type your own.");
  } else {
    modalMsg("No automatic match found — type the name manually or choose a cover image.");
  }
}
function applyCandidateChoice(idx, coverOnly) {
  const c = modalCandidates[idx];
  if (!c) return;
  if (!coverOnly && c.title) {
    $("gm-name").value = c.title;
    if (!userToggledOnline && typeof c.is_online === "boolean") {
      $("gm-online").checked = c.is_online;
    }
    window.onGameModalNameInput();
  }
  if (safeImg(c.cover_url)) {
    tempCover = safeImg(c.cover_url);
    renderCoverPrev();
  }
  modalMsg(coverOnly ? ("Applied cover from " + c.title + ".") : ("Selected " + c.title + "."));
}

// ======================= GAME DIALOG =======================
function renderIconPrev() {
  const box = $("gm-icon-preview"); if (!box) return;
  const src = safeImg(tempIcon);
  box.innerHTML = src
    ? `<img src="${escH(src)}" style="width:100%;height:100%;object-fit:contain;border-radius:8px;" alt="" />`
    : `<span style="font-weight:800;font-size:13px;color:var(--accent);">${escH(badgeFromName($("gm-name").value.trim() || "GM"))}</span>`;
  $("gm-clear-icon").style.display = src ? "" : "none";
}
function renderCompChecklist() {
  const box = $("gm-companions-checklist"); if (!box) return;
  const pre = [...state.companionCatalog, ...state.launchers];
  box.innerHTML = pre.map((p) => {
    const on = tempComps.some((c) => low(c.name) === low(p.name)), linked = Boolean(p.path && p.path.trim());
    return `<button type="button" class="chip ${on ? "active" : ""}" data-gm="toggleComp" data-id="${escH(p.id)}" title="${linked ? escH(p.path) : "Find " + escH(p.name)}"><span>${on ? "\u2713" : "+"} ${escH(p.name)}${(!linked && !on) ? " (find)" : ""}</span></button>`;
  }).join("") + tempComps.filter((c) => !pre.some((p) => low(p.name) === low(c.name))).map((c) =>
    `<button type="button" class="chip active" data-gm="removeComp" data-name="${escH(c.name)}"><span>\u2713 ${escH(c.name)} &times;</span></button>`
  ).join("");
}
function renderSiteChecklist() {
  const box = $("gm-sites-checklist"); if (!box) return;
  box.innerHTML = state.sites.concat(pendingSites).map((s) =>
    `<button type="button" class="chip ${tempSites.has(s.id) ? "active" : ""}" data-gm="toggleSite" data-id="${escH(s.id)}"><span>${tempSites.has(s.id) ? "\u2713" : "+"} ${escH(s.name)}</span></button>`
  ).join("");
}
function suggestedSites() {
  const q = low($("gm-name").value);
  if (!q) return [];
  const have = new Set(state.sites.concat(pendingSites).map((s) => siteHost(s.url)));
  return SUGGESTED_SITES_CATALOG.filter((it) => it.keys.some((k) => q.includes(k)) && !have.has(siteHost(it.url)));
}
function renderSiteSuggestions() {
  const box = $("gm-suggested-box"); if (!box) return;
  const list = suggestedSites();
  box.innerHTML = list.length
    ? `<div class="sec-sub" style="margin-bottom:4px;">Suggested for this game:</div><div style="display:flex;flex-wrap:wrap;gap:5px;">` +
      list.map((m) => `<button type="button" class="chip" style="border-color:var(--accent);" data-gm="suggestSite" data-name="${escH(m.name)}" data-url="${escH(m.url)}">+ ${escH(m.name)}</button>`).join("") + `</div>`
    : "";
}
window.onGameModalNameInput = () => {
  renderSiteSuggestions(); renderIconPrev();
  if (!userToggledOnline && !$("gm-id").value) $("gm-online").checked = inferOnlineAndPing($("gm-name").value).isOnline;
};
// FIX #155: new sites are kept aside and saved only if the game is saved
function addPendingSite(name, url) {
  const u = parseSite(url);
  if (!u) { modalMsg("That is not a valid web address."); return false; }
  const id = "s_" + Date.now() + "_" + pendingSites.length;
  pendingSites.push({ id: id, name: name || u.hostname.replace(/^www\./, ""), url: u.href, pinned: true });
  tempSites.add(id);
  renderSiteChecklist(); renderSiteSuggestions();
  return true;
}
window.addInlineSiteToGameModal = () => {
  const nInp = $("gm-inline-site-name"), uInp = $("gm-inline-site-url");
  if (!uInp.value.trim()) return;
  if (addPendingSite(nInp.value.trim(), uInp.value)) { nInp.value = ""; uInp.value = ""; }
};
window.openGameModal = (editId) => {
  const g = editId ? state.games.find((x) => x.id === editId) : null;
  candReqSeq++;
  modalCandidates = [];
  modalClues = [];
  userToggledOnline = Boolean(g);
  $("game-modal-title").textContent = g ? "Edit Game" : "Add Game";
  $("gm-id").value = g ? g.id : "";
  $("gm-name").value = g ? g.name : "";
  $("gm-color").value = safeColor(g && g.color);
  $("gm-path").value = g ? (g.path || "") : "";
  fillPowerSelect(g ? g.power : "keep");
  $("gm-online").checked = g ? (g.online !== false) : false;
  $("gm-notes").value = g ? (g.notes || "") : "";
  $("gm-inline-site-name").value = "";
  $("gm-inline-site-url").value = "";
  $("gm-cover-url-inp").value = "";
  $("gm-cover-url-row").style.display = "none";
  $("gm-modal-msg").textContent = "";
  tempIcon = g ? safeImg(g.icon) : "";
  tempCover = g ? safeImg(g.cover) : "";
  tempComps = g && Array.isArray(g.companionApps) ? JSON.parse(JSON.stringify(g.companionApps)) : [];
  tempSites = new Set(g ? (g.siteIds || []) : []);
  pendingSites = [];
  renderIconPrev(); renderCoverPrev(); renderCandidatesPanel("");
  renderCompChecklist(); renderSiteChecklist(); renderSiteSuggestions();
  openModalEl("game-modal");

  // FIX #201b: auto-repair stale misnamed Riot Client entries (e.g. --launch-product=bacon saved as "Twin Peaks")
  if (g && g.path && /--launch-product=(bacon|lion|2xko|league_of_legends|teamfighttactics|valorant)/i.test(g.path)) {
    const rm = /--launch-product=([a-z0-9_]+)/i.exec(g.path);
    const riotMap = { bacon: "Legends of Runeterra", lion: "2XKO", "2xko": "2XKO", league_of_legends: "League of Legends", teamfighttactics: "Teamfight Tactics", valorant: "VALORANT" };
    const realNm = rm && riotMap[rm[1].toLowerCase()];
    if (realNm && /twin\s*peaks/i.test(g.name || "")) {
      g.name = realNm; $("gm-name").value = realNm; tempCover = ""; renderCoverPrev(); saveState();
    }
  }
  // FIX #201: when editing a game, preload candidate options silently (never overwrites saved fields unless clicked)
  if (g && (g.path || g.name)) {
    loadGameCandidates(g.path || "", g.name || "", false);
  }
};
window.pickNativeExe = async () => {
  const p = await pickExe("Choose the game's .exe or shortcut...");
  if (!p) return;
  const prevName = $("gm-name").value.trim();
  $("gm-path").value = p;
  const ic = await iconFor(p);
  if (ic) tempIcon = ic;
  renderIconPrev();
  modalMsg("Inspecting " + p.split(/[\\/]/).pop() + " for game title and covers...");
  await loadGameCandidates(p, prevName, !prevName || isGenericStem(prevName));
  if (!$("gm-name").value.trim()) {
    $("gm-name").value = fileTitle(p);
    window.onGameModalNameInput();
  }
};
window.captureIconFromCurrentPath = async () => {
  if (!window.isRustEngine()) return;
  let p = $("gm-path").value.trim();
  const nm = low($("gm-name").value);
  if (!p && nm) {
    if (!scanCache.length) await scanPc();
    const match = scannedGames().find((x) => low(x.name) === nm);
    if (match) { p = match.path; $("gm-path").value = p; }
  }
  if (!p) { await window.pickNativeExe(); return; }
  const ic = await iconFor(p);
  if (ic) { tempIcon = ic; renderIconPrev(); modalMsg("Using the game's own icon."); }
  else modalMsg("No icon was found in that file. Use Choose Image instead.");
};
async function pickGameIcon() {
  const raw = await pickImage("Choose an icon...");
  if (!raw) return;
  const out = await resizeDataUrl(raw, 96, "image/png", 0.92);
  if (!out) { modalMsg("That image could not be read."); return; }
  tempIcon = out; renderIconPrev(); modalMsg("Icon changed.");
}
async function pickGameCover() {
  const raw = await pickImage("Choose a cover image...");
  if (!raw) return;
  const out = await resizeDataUrl(raw, 640, "image/jpeg", 0.82);
  if (!out) { modalMsg("That image could not be read."); return; }
  tempCover = out; renderCoverPrev(); modalMsg("Cover changed.");
}
async function toggleCompanion(id) {
  const p = [...state.companionCatalog, ...state.launchers].find((x) => x.id === id);
  if (!p) return;
  const idx = tempComps.findIndex((c) => low(c.name) === low(p.name));
  if (idx >= 0) { tempComps.splice(idx, 1); renderCompChecklist(); return; }
  if (!p.path) {
    const picked = await pickExe("Find " + p.name + "...");
    if (!picked) return;
    p.path = picked;
    p.icon = (await iconFor(picked)) || p.icon || "";
    saveState(); renderLaunchersBars();
  }
  tempComps.push({ id: p.id, name: p.name, path: p.path, icon: p.icon || "" });
  renderCompChecklist(); modalMsg("Added " + p.name + ".");
}
async function browseCompanion() {
  const p = await pickExe("Choose an app to open with the game...");
  if (!p) return;
  const base = fileTitle(p);
  if (tempComps.some((c) => low(c.name) === low(base))) { modalMsg(base + " is already added."); return; }
  tempComps.push({ id: "cp_" + Date.now(), name: base, path: p, icon: await iconFor(p) });
  renderCompChecklist(); modalMsg("Added " + base + ".");
}
window.saveGameProfile = async () => {
  const name = $("gm-name").value.trim();
  if (!name) { modalMsg("Enter a game name first."); return; }
  const id = $("gm-id").value || ("g_" + Date.now());
  const pathVal = $("gm-path").value.trim();
  const prev = state.games.find((x) => x.id === id) || {};
  const online = $("gm-online").checked, meta = inferOnlineAndPing(name);
  const obj = {
    ...prev, id, name, color: safeColor($("gm-color").value), cover: tempCover, icon: tempIcon, path: pathVal, online,
    manualOnlineOverride: userToggledOnline ? true : Boolean(prev.manualOnlineOverride),
    pingHost: online ? (prev.pingHost || meta.host || FRANKFURT.host) : "",
    pingRegion: online ? (prev.pingRegion || meta.region || FRANKFURT.region) : "",
    companionApps: tempComps, power: $("gm-power").value || "keep", siteIds: Array.from(tempSites), notes: $("gm-notes").value
  };
  const newSites = pendingSites.filter((s) => tempSites.has(s.id));
  pendingSites = [];
  if (!obj.icon && pathVal) obj.icon = await iconFor(pathVal);
  state.sites.push(...newSites);
  const idx = state.games.findIndex((x) => x.id === id);
  if (idx >= 0) state.games[idx] = obj; else state.games.push(obj);
  saveState(); closeModal("game-modal"); renderAll(); ZM.emit("gamesUpdated");
  setStatus("Saved " + name + ".");
};
window.deleteGame = (id) => {
  const g = state.games.find((x) => x.id === id);
  state.games = state.games.filter((x) => x.id !== id);
  saveState(); renderAll(); ZM.emit("gamesUpdated");
  if (g) setStatus("Deleted " + g.name + ".");
};

// ======================= PLAY =======================
window.activateGameProfile = async (gameId, launchApps) => {
  const g = state.games.find((x) => x.id === gameId);
  if (!g || launchBusy) return;
  launchBusy = true;
  try {
    const problems = [], comps = (g.companionApps || []).filter((c) => c.path);
    let opened = false;
    if (launchApps) {
      if (!isKeep(g.power) && window.ZMPower) {
        setStatus("Setting the power mode for " + g.name + "...");
        const m = await window.ZMPower.apply(g.power);
        if (!m.ok) problems.push("Power mode not changed: " + m.message);
      }
      if (window.sleepAllWeb) await window.sleepAllWeb(true);
      if (g.path || comps.length) {
        const r = await tryRust("launch_bundle", { mainTarget: g.path || "", companions: comps.map((c) => ({ name: c.name, path: c.path })) });
        if (r.ok) opened = true; else problems.push(r.error);
      }
    }
    if (g.siteIds && g.siteIds.length && window.openWebsite) window.openWebsite(g.siteIds[0], g.id);
    if (problems.length) setStatus((opened ? ("Opened " + g.name + ". ") : ("Problem with " + g.name + ". ")) + problems.join(" "));
    else if (opened) setStatus("Opened " + g.name + (comps.length ? (" with " + comps.map((c) => c.name).join(", ")) : "") + ".");
  } finally { launchBusy = false; }
};

// ======================= CLICKS =======================
// Actions go through window.* where autoadd_sync.js adds its own steps to them.
const CLICK = {
  editGame: (d) => window.openGameModal(d.id),
  closeGame: () => closeModal("game-modal"),
  closeScan: () => closeModal("scan-games-modal"),
  saveGame: () => window.saveGameProfile(),
  deleteGame: (d, el) => { if (armedClick(el, "Delete?")) window.deleteGame(d.id); },
  play: (d) => window.activateGameProfile(d.id, true),
  sitesOnly: (d) => window.activateGameProfile(d.id, false),
  manage: () => goPage("games"),
  openSite: (d) => { if (window.openWebsite) window.openWebsite(d.id, d.game); },
  newSite: (d) => { if (window.openSiteModal) window.openSiteModal(d.game); },
  openLauncher: (d) => window.openOrLinkLauncher(d.id, false),
  relinkLauncher: (d) => window.openOrLinkLauncher(d.id, true),
  removeLauncher: (d, el) => { if (armedClick(el, "Remove?")) removeLauncher(d.id); },
  addLauncher: () => window.addCustomLauncher(),
  openScan: () => window.openScanGamesModal(),
  importGame: (d) => window.importScannedGame(Number(d.idx)),
  reviewScanGame: (d) => reviewScannedGameInModal(Number(d.idx)),
  browseExe: () => window.pickNativeExe(),
  findCandidates: () => loadGameCandidates($("gm-path").value.trim(), $("gm-name").value.trim(), false),
  applyCand: (d) => applyCandidateChoice(Number(d.idx), false),
  applyCandCover: (d) => applyCandidateChoice(Number(d.idx), true),
  useClueName: (d) => { if (d.name) { $("gm-name").value = d.name; window.onGameModalNameInput(); modalMsg("Using name: " + d.name); } },
  hideCandidates: () => { const b = $("gm-candidates-box"); if (b) b.style.display = "none"; },
  autoIcon: () => window.captureIconFromCurrentPath(),
  pickIcon: () => pickGameIcon(),
  clearIcon: () => { tempIcon = ""; renderIconPrev(); },
  pickCover: () => pickGameCover(),
  toggleCoverUrl: () => {
    const row = $("gm-cover-url-row");
    if (!row) return;
    const show = row.style.display === "none";
    row.style.display = show ? "flex" : "none";
    if (show) setTimeout(() => $("gm-cover-url-inp").focus(), 30);
  },
  applyCoverUrl: () => applyManualCoverUrl(),
  clearCover: () => { tempCover = ""; renderCoverPrev(); },
  browseComp: () => browseCompanion(),
  toggleComp: (d) => toggleCompanion(d.id),
  removeComp: (d) => { tempComps = tempComps.filter((c) => c.name !== d.name); renderCompChecklist(); },
  toggleSite: (d) => { if (tempSites.has(d.id)) tempSites.delete(d.id); else tempSites.add(d.id); renderSiteChecklist(); },
  suggestSite: (d) => addPendingSite(d.name, d.url),
  addSite: () => window.addInlineSiteToGameModal()
};
document.addEventListener("click", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-gm]") : null;
  const fn = el && CLICK[el.dataset.gm];
  if (fn) fn(el.dataset, el);
});

ZM.on("renderAll", renderGamesViews);
// The device's real modes arrive a moment after start-up.
ZM.on("powerProfile", () => {
  renderGamesViews();
  const sel = $("gm-power");
  if (sel && sel.dataset.raw) fillPowerSelect(sel.dataset.raw);
});
ZM.on("cmdItems", () => [
  { title: "Add New Game", tag: "Games", run: () => window.openGameModal() },
  { title: "Scan PC for Installed Games", tag: "Games", run: () => window.openScanGamesModal() }
]);
function healUnverifiedStoryGames() {
  if (!Array.isArray(state.games) || window.__ZM_RESTORING_BACKUP__) return;
  let healed = false;
  state.games.forEach((g) => {
    if (!g || g.online === false || g.manualOnlineOverride || g.onlineVerified) return;
    if (!inferOnlineAndPing(g.name).isOnline) {
      g.online = false;
      g.pingHost = "";
      g.pingRegion = "";
      healed = true;
    }
  });
  if (healed) saveState();
}
function bootGames() {
  healUnverifiedStoryGames();
  injectDom(); renderGamesViews();
  setTimeout(() => { syncDetectedFromPc().catch((e) => console.warn("[ZM Scan]", e)); }, 220);
}
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bootGames);
else bootGames();
})();