(function () {
// FIX #91/#92: raw pixel heuristics stay removed.
// FIX #202: 2XKO (20+ Hit Combo) via local Windows.Media.Ocr.
// FIX #203: TFT (3-Star 4-Cost & 5-Cost Only + Next Combat Round) via DataDragon + OCR.
// FIX #204: Souls / Boss-Fight games (Start/Stop full recording: Boss HP bar -> Victory / YOU DIED).
// FIX #207: EA FC / FIFA (Goals — Both Sides) via scoreboard delta + goal-banner OCR.
// FIX #212: Configurable Clip Storage GB limit + Warn Only / Auto-Delete Oldest rotation.
const OUTPLAYED_CATALOG = [
{ id: "lol", names: ["league of legends","lol","leagueclient","league client"], exeHint: "League of Legends.exe", badge: "Riot Live Client API", cooldown: 7, delay: 1800, events: [
["kill","Champion Kills",1],["multikill","Multi-Kills",1],["first_blood","First Blood",1],["objective","Dragon / Baron",1],["structure","Turrets",0],["victory","Victory",1],["death","Deaths",0]
]},
{ id: "tft", names: ["teamfight tactics","tft","tft teamfight tactics","teamfight tactics tft"], exeHint: "League of Legends.exe", badge: "Riot API + 3\u2605 4/5-Cost OCR", cooldown: 20, delay: 800, events: [
["tft_3star_45","3\u2605 4/5-Cost + Round",1],["victory","Victory",1]
]},
{ id: "cs2", names: ["counter strike 2","counter strike","cs2","cs 2","csgo","cs go","counter strike global offensive"], exeHint: "cs2.exe", badge: "Valve Game State Integration", isCs2: true, cooldown: 5, delay: 1200, events: [
["kill","Kills",1],["multikill","Multi-Kills",1],["headshot","Headshots",1],["bomb_plant","Bomb Plant",1],["bomb_defuse","Bomb Defuse",1],["death","Deaths",0]
]},
{ id: "twoxko", names: ["2xko","lion","project l"], exeHint: "Lion-Win64-Shipping.exe", badge: "Local OCR (Borderless)", cooldown: 8, delay: 500, events: [
["combo20","20+ Hit Combo",1]
]},
{ id: "fifa", names: ["ea sports fc 26","ea sports fc 25","ea sports fc 24","ea sports fc","fc 26","fc 25","fc 24","fc26","fc25","fc24","fifa 23","fifa 22","fifa 21","fifa"], exeHint: "FC25.exe", badge: "Goal OCR (Both Sides)", cooldown: 18, delay: 1400, events: [
["goal_both","Goals (Both Sides)",1]
]},
{ id: "eldenring", isSouls: true, names: ["elden ring"], exeHint: "eldenring.exe", badge: "Souls Boss Recorder (Alt+F9)", cooldown: 10, delay: 0, events: [
["boss_win","Boss Defeated",1],["boss_fail","YOU DIED Attempt",1]
]},
{ id: "sekiro", isSouls: true, names: ["sekiro","sekiro shadows die twice"], exeHint: "sekiro.exe", badge: "Souls Boss Recorder (Alt+F9)", cooldown: 10, delay: 0, events: [
["boss_win","Boss Defeated",1],["boss_fail","YOU DIED Attempt",1]
]},
{ id: "ds3", isSouls: true, names: ["dark souls iii","dark souls 3"], exeHint: "DarkSoulsIII.exe", badge: "Souls Boss Recorder (Alt+F9)", cooldown: 10, delay: 0, events: [
["boss_win","Boss Defeated",1],["boss_fail","YOU DIED Attempt",1]
]},
{ id: "liesofp", isSouls: true, names: ["lies of p"], exeHint: "LOP-Win64-Shipping.exe", badge: "Souls Boss Recorder (Alt+F9)", cooldown: 10, delay: 0, events: [
["boss_win","Boss Defeated",1],["boss_fail","YOU DIED Attempt",1]
]},
{ id: "wukong", isSouls: true, names: ["black myth wukong","black myth"], exeHint: "b1-win64-shipping.exe", badge: "Souls Boss Recorder (Alt+F9)", cooldown: 10, delay: 0, events: [
["boss_win","Boss Defeated",1],["boss_fail","YOU DIED Attempt",1]
]},
{ id: "ac6", isSouls: true, names: ["armored core vi","armored core vi fires of rubicon","armored core 6"], exeHint: "armoredcore6.exe", badge: "Souls Boss Recorder (Alt+F9)", cooldown: 10, delay: 0, events: [
["boss_win","Boss Defeated",1],["boss_fail","YOU DIED Attempt",1]
]}
];
const DEFAULT_TPL = { id: "", names: [], exeHint: "", badge: "Manual clips only", cooldown: 7, delay: 1400, events: [] };
const SUPPORTED_TEXT = "League of Legends, TFT (3\u2605 4/5-Cost), CS2, 2XKO (20+ Combo), EA FC / FIFA (Goals), and Souls Boss Games";
const CLIP_LENGTHS = [
[10,"10 sec"],[15,"15 sec"],[20,"20 sec"],[30,"30 sec (Standard)"],[45,"45 sec"],[60,"60 sec (1 Min)"],[90,"90 sec (1.5 Min)"],[120,"120 sec (2 Min)"],[0,"Full Buffer (No Trim)"]
];
const CLIP_STORAGE_LIMITS = [
[0,"Unlimited"],[5,"5 GB"],[10,"10 GB"],[20,"20 GB"],[50,"50 GB"],[100,"100 GB"]
];
const CLIP_STORAGE_MODES = [
["warn","Warn Only"],["rotate","Auto-Delete Oldest"]
];
const RECORDER_HELP = {
nvidia: "Turn on Instant Replay in NVIDIA App (Alt+Z) and set its length to at least 2 min for TFT 3\u2605 rounds. Highlights use Alt+F10; Souls Boss fights use Start/Stop Recording (Alt+F9) for unlimited fight length.",
gamebar: "Turn on background recording in Windows Settings > Gaming > Captures. Highlights use Win+Alt+G; Souls Boss fights use Win+Alt+R.",
obs: "In OBS, start Replay Buffer (Ctrl+Shift+S) for highlights and set Start/Stop Recording to Ctrl+Shift+R for Souls Boss fights.",
medal: "Keep Medal running with clip hotkey F8 for highlights and F9 for Souls Boss full recording."
};
const POLL_EVERY_MS = 2000;
const DEG = "\u00B0";
const CSS_TEXT = [
".fx-sb { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:10px; }",
".fx-r { display:flex; flex-wrap:wrap; align-items:center; gap:6px; }",
".fx-c { display:flex; flex-direction:column; gap:8px; }",
".perf-kpi-grid { display:grid; grid-template-columns:repeat(auto-fit,minmax(200px,1fr)); gap:var(--pad); }",
".kpi-card { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:var(--radius); padding:11px 12px; display:flex; flex-direction:column; gap:6px; }",
".kpi-top { display:flex; align-items:center; justify-content:space-between; gap:6px; }",
".kpi-lbl { font-size:10.5px; font-weight:700; text-transform:uppercase; letter-spacing:0.05em; color:var(--ink-muted); }",
".kpi-val { font-family:var(--font-mono); font-size:21px; font-weight:800; line-height:1.05; color:var(--ink); }",
".kpi-sub { font-size:11px; color:var(--ink-soft); white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }",
".proc-row { display:flex; align-items:center; justify-content:space-between; padding:5px 8px; border-radius:6px; background:rgba(0,0,0,0.24); border:1px solid rgba(255,255,255,0.05); font-size:11.5px; }",
".live-pill { display:inline-flex; align-items:center; gap:6px; padding:3px 9px; border-radius:99px; font-size:11px; font-weight:700; border:1px solid var(--line); background:rgba(255,255,255,0.04); color:var(--ink-soft); }",
".live-pill.on { border-color:rgba(34,197,94,0.5); background:rgba(34,197,94,0.14); color:var(--ok); }",
".op-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(min(100%,295px),1fr)); gap:10px; }",
".op-card { background:rgba(255,255,255,0.028); border:1px solid var(--line); border-radius:var(--radius); padding:11px; display:flex; flex-direction:column; gap:8px; transition:border-color 0.14s ease; }",
".op-card:hover { border-color:rgba(var(--accent-rgb),0.55); }",
".op-card.off { opacity:0.62; }",
".evt-wrap { display:flex; flex-wrap:wrap; gap:5px; }",
".tl-row { display:flex; align-items:center; justify-content:space-between; gap:8px; padding:6px 9px; border-radius:7px; background:rgba(0,0,0,0.26); border:1px solid var(--line); font-size:11.5px; }",
".clip-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(min(100%,235px),1fr)); gap:10px; }",
".clip-card { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:calc(var(--radius)*0.85); padding:10px; display:flex; flex-direction:column; gap:7px; transition:border-color 0.14s ease; }",
".clip-card:hover { border-color:rgba(var(--accent-rgb),0.55); }"
].join("\n");
const $ = (id) => document.getElementById(id);
const escH = (s) => String(s == null ? "" : s).replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/\x27/g,"&#39;");
const noteStatus = (m) => { if (typeof window.setStatus === "function") window.setStatus(m); };
const setTxt = (id, v) => { const el = $(id); if (el && el.textContent !== String(v)) el.textContent = v; };
const setBar = (id, pct) => { const el = $(id); if (el) el.style.width = Math.max(0, Math.min(100, Number(pct) || 0)) + "%"; };
const tryRust = async (cmd, args) => {
const r = await window.rustTry(cmd, args);
if (r && r.ok) return { ok: true, value: r.value, error: "" };
const e = r && r.error;
return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};
const normName = (s) => String(s || "").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();
const hudSync = () => { if (window.__HUD_V4__) window.__HUD_V4__.syncVis(); };
const matchTpl = (name) => {
const n = normName(name);
if (!n) return DEFAULT_TPL;
return OUTPLAYED_CATALOG.find((it) => it.names.includes(n)) || DEFAULT_TPL;
};
window.matchOutplayedTemplate = matchTpl;
let rulesDirty = false;
function buildCustomSoulsTpl(name, exeHint) {
return {
id: "souls_" + normName(name).replace(/\s+/g, "_"),
isSouls: true,
names: [normName(name)],
exeHint: String(exeHint || "").trim(),
badge: "Souls Boss Recorder (Alt+F9)",
cooldown: 10,
delay: 0,
events: [["boss_win","Boss Defeated",1],["boss_fail","YOU DIED Attempt",1]]
};
}
function buildRule(tpl, src) {
const valid = new Set(tpl.events.map((e) => e[0]));
const events = Array.isArray(src.events)
? src.events.filter((k, i, a) => valid.has(k) && a.indexOf(k) === i)
: tpl.events.filter((e) => e[2]).map((e) => e[0]);
return {
game_id: String(src.game_id || ("op_" + tpl.id)),
game_name: String(src.game_name).trim(),
tpl_id: tpl.id,
exe_hint: (function () { const rawH = String(src.exe_hint || "").trim(); return (!rawH || /riotclientservices|riotclientux|\.(lnk|url)$|:\/\//i.test(rawH)) ? String(tpl.exeHint || "") : rawH; })(),
badge: tpl.badge,
is_cs2: Boolean(tpl.isCs2),
is_souls: Boolean(tpl.isSouls),
opt_in: true,
mode: (src.opt_in === true && src.mode === "auto") ? "auto" : "off",
catalog: tpl.events.map(([k, l]) => ({ key: k, label: l })),
events: events,
cooldown_sec: Number(src.cooldown_sec) || tpl.cooldown,
post_delay_ms: typeof src.post_delay_ms === "number" ? src.post_delay_ms : tpl.delay
};
}
function normalizeOutplayedRules() {
const src = Array.isArray(state.outplayedRules) ? state.outplayedRules : [];
const seen = new Set(), out = [];
src.forEach((r) => {
if (!r || typeof r !== "object" || !r.game_name) return;
let tpl = matchTpl(r.game_name);
if (tpl === DEFAULT_TPL && (r.is_souls || (Array.isArray(r.events) && (r.events.includes("boss_win") || r.events.includes("boss_fail"))))) {
tpl = buildCustomSoulsTpl(r.game_name, r.exe_hint);
}
if (tpl === DEFAULT_TPL || seen.has(tpl.id)) return;
seen.add(tpl.id);
out.push(buildRule(tpl, r));
});
if (JSON.stringify(src) !== JSON.stringify(out)) rulesDirty = true;
state.outplayedRules = out;
if (!Array.isArray(state.outplayedRemoved)) state.outplayedRemoved = [];
}
function ensurePerfState() {
if (!state.clipsConfig || typeof state.clipsConfig !== "object") state.clipsConfig = {};
if (!RECORDER_HELP[state.clipsConfig.backend]) state.clipsConfig.backend = "nvidia";
if (typeof state.clipsConfig.durationSec !== "number" || isNaN(state.clipsConfig.durationSec)) state.clipsConfig.durationSec = 30;
if (typeof state.clipsConfig.customFolder !== "string") state.clipsConfig.customFolder = "";
if (typeof state.clipsConfig.maxStorageGb !== "number" || isNaN(state.clipsConfig.maxStorageGb)) state.clipsConfig.maxStorageGb = 0;
if (state.clipsConfig.storageMode !== "rotate") state.clipsConfig.storageMode = "warn";
state.hotkeys = Object.assign({ main: "Alt+Shift+Z", sidePanel: "Alt+Shift+P", overlay: "Alt+Shift+O", clip: "Alt+Shift+C", quickJump: "Ctrl+K" }, state.hotkeys || {});
normalizeOutplayedRules();
}
let clipsList = [], freeBusy = false, captureBusy = false, hotkeyBusy = false;
let activeSaveDir = "", lastSeenSessionClips = -1;
let pollTimer = null, loopId = 0, loopRunning = false;
function ensureGameInOutplayed(gObj, explicit, forceSouls) {
if (!gObj || !gObj.name) return "unsupported";
let tpl = matchTpl(gObj.name);
if (tpl === DEFAULT_TPL && forceSouls) {
tpl = buildCustomSoulsTpl(gObj.name, gObj.path || gObj.exeHint || "");
}
if (tpl === DEFAULT_TPL) return "unsupported";
if (state.outplayedRules.some((r) => r.tpl_id === tpl.id)) return "exists";
if (state.outplayedRemoved.includes(tpl.id)) {
if (!explicit) return "removed";
state.outplayedRemoved = state.outplayedRemoved.filter((x) => x !== tpl.id);
}
state.outplayedRules.push(buildRule(tpl, { game_id: gObj.id, game_name: gObj.name, exe_hint: gObj.path || gObj.exeHint || "" }));
return "added";
}
async function syncAllGamesToOutplayed(pushToRust) {
ensurePerfState();
let added = false;
(state.games || []).concat(state.offlineGames || []).forEach((g) => {
if (g && ensureGameInOutplayed({ id: g.id, name: g.name, path: g.path || "" }, false, false) === "added") added = true;
});
if (added || rulesDirty) { rulesDirty = false; saveState(); }
renderOutplayedCards();
if (pushToRust && window.isRustEngine()) {
const res = await tryRust("sync_outplayed_rules", {
rules: state.outplayedRules.map((r) => ({
game_id: r.game_id, game_name: r.game_name, exe_hint: r.exe_hint || "", mode: r.mode === "auto" ? "auto" : "off",
events: r.events, cooldown_sec: r.cooldown_sec, post_delay_ms: r.post_delay_ms
}))
});
if (!res.ok) { noteStatus("Auto-Clip rules could not be applied: " + res.error); return false; }
}
return true;
}
window.syncAllGamesToOutplayed = syncAllGamesToOutplayed;
async function importScannedSupportedGames() {
const res = await tryRust("scan_pc_apps");
if (!res.ok || !Array.isArray(res.value)) return { ok: false, count: 0, error: res.error };
let count = 0;
res.value.filter((x) => x && x.category === "game").forEach((g) => {
if (ensureGameInOutplayed({ id: g.id, name: g.name, path: g.path || "" }, false, false) === "added") count++;
});
if (count) saveState();
return { ok: true, count: count, error: "" };
}
window.scanPcForOutplayedGames = async () => {
if (!window.isRustEngine()) { await syncAllGamesToOutplayed(false); return; }
noteStatus("Looking for supported games...");
const res = await importScannedSupportedGames();
if (!(await syncAllGamesToOutplayed(true))) return;
if (!res.ok) { noteStatus("Game scan failed: " + (res.error || "no result")); return; }
noteStatus(res.count > 0 ? ("Added " + res.count + " game(s). Auto-Clip is Off until you switch it on.") : "No new supported games found. Auto-Clip supports " + SUPPORTED_TEXT + ".");
};
window.quickAddGameToOutplayed = async (ev) => {
if (ev) ev.preventDefault();
const inp = $("op-quick-game-inp"), nm = inp ? inp.value.trim() : "";
const asSoulsEl = $("op-quick-souls-chk");
const forceSouls = Boolean(asSoulsEl && asSoulsEl.checked);
if (!nm) return;
const matchGm = (state.games || []).find((g) => normName(g.name) === normName(nm));
const result = ensureGameInOutplayed({ id: (matchGm && matchGm.id) || ("op_" + Date.now()), name: nm, path: (matchGm && matchGm.path) || "" }, true, forceSouls);
if (result === "unsupported") {
noteStatus("Tick 'Boss Game' next to Add Game to track any custom boss-fight game, or pick " + SUPPORTED_TEXT + ".");
return;
}
inp.value = "";
if (asSoulsEl) asSoulsEl.checked = false;
saveState();
if (!(await syncAllGamesToOutplayed(true))) return;
noteStatus(result === "added" ? ("Added " + nm + ". Auto-Clip is Off until you switch it on.") : (nm + " is already in the list."));
};
window.setOutplayedGameMode = async (idx, mode) => {
const r = state.outplayedRules[idx]; if (!r) return;
r.mode = mode === "auto" ? "auto" : "off";
const label = r.game_name + " Auto-Clip: " + (r.mode === "auto" ? "On" : "Off");
saveState();
if (await syncAllGamesToOutplayed(true)) noteStatus(label);
};
window.toggleOutplayedEvent = async (idx, ek) => {
const r = state.outplayedRules[idx]; if (!r) return;
const p = r.events.indexOf(ek); if (p >= 0) r.events.splice(p, 1); else r.events.push(ek);
saveState(); await syncAllGamesToOutplayed(true);
};
window.removeOutplayedRule = async (idx) => {
const r = state.outplayedRules[idx]; if (!r) return;
if (!state.outplayedRemoved.includes(r.tpl_id)) state.outplayedRemoved.push(r.tpl_id);
state.outplayedRules.splice(idx, 1);
saveState();
if (await syncAllGamesToOutplayed(true)) noteStatus(r.game_name + " removed from Auto-Clip. Type its name to add it again.");
};
window.testFireOutplayedEvent = async (idx) => {
const r = state.outplayedRules[idx]; if (!r || !window.isRustEngine()) return;
const fk = r.events[0] || (r.catalog[0] && r.catalog[0].key) || "kill";
const found = r.catalog.find((c) => c.key === fk);
const lbl = found ? found.label : "Highlight";
noteStatus("Saving a test clip for " + r.game_name + "...");
const res = await tryRust("simulate_game_event", { gameName: r.game_name, eventKey: fk, eventLabel: lbl + " (test)" });
noteStatus(res.ok ? (res.value || "Test finished.") : ("Test failed: " + res.error));
await window.pollPerfOnce(false);
setTimeout(window.refreshSavedClipsGallery, 900);
};
window.setupCs2GsiNow = async () => {
if (!window.isRustEngine()) return;
const res = await tryRust("install_cs2_gsi_config");
if (!res.ok) { noteStatus("CS2 link failed: " + res.error); return; }
noteStatus(res.value ? ("CS2 link installed. Restart CS2 if it is open. File: " + res.value) : "The CS2 config folder was not found on this PC.");
};
function renderOutplayedCards() {
const box = $("op-rules-grid"); if (!box) return;
if (!state.outplayedRules.length) {
box.innerHTML = '<div class="sec-sub">No games here yet. Add LoL, TFT, CS2, 2XKO, EA FC / FIFA, or any Souls/Boss game above.</div>';
return;
}
box.innerHTML = state.outplayedRules.map((r, i) => {
const onSet = new Set(r.events);
const modeBtns = [["auto","Auto"],["off","Off"]].map(([m, t]) => '<button type="button" class="seg-btn' + (r.mode === m ? " active" : "") + '" data-onclick="setOutplayedGameMode(' + i + ',\'' + m + '\')">' + t + '</button>').join("");
const evChips = r.catalog.map((ev) => '<button type="button" class="chip' + (onSet.has(ev.key) ? " active" : "") + '" data-onclick="toggleOutplayedEvent(' + i + ',\'' + escH(ev.key) + '\')"><span>' + (onSet.has(ev.key) ? "&#10003; " : "+ ") + escH(ev.label) + '</span></button>').join("");
const csBtn = r.is_cs2 ? '<button type="button" class="btn btn-sm" style="height:21px;font-size:10.5px;" data-onclick="setupCs2GsiNow()">Link CS2</button>' : "";
return '<div class="op-card' + (r.mode === "off" ? " off" : "") + '"><div class="fx-sb" style="gap:6px;"><div style="min-width:0;"><div style="font-weight:700;font-size:13px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">' + escH(r.game_name) + '</div><span class="mini-tag" style="color:var(--accent);">' + escH(r.badge) + '</span></div><div class="fx-r" style="gap:4px;"><div class="seg-group">' + modeBtns + '</div><button type="button" class="icon-btn" style="width:22px;height:22px;" title="Remove from Auto-Clip" data-onclick="removeOutplayedRule(' + i + ')">&times;</button></div></div><div class="sec-sub" style="font-size:10.5px;">Moments to clip when Auto is on:</div><div class="evt-wrap">' + evChips + '</div><div class="fx-sb" style="gap:6px;margin-top:auto;padding-top:4px;border-top:1px solid var(--line);"><span class="sec-sub" style="font-size:10px;">' + (r.is_souls ? "Full Boss Start/Stop" : ("Cooldown: " + (Number(r.cooldown_sec) || 6) + "s")) + '</span><div class="fx-r" style="gap:5px;">' + csBtn + '<button type="button" class="btn btn-sm" style="height:21px;font-size:10.5px;" title="Presses your recorder shortcut once" data-onclick="testFireOutplayedEvent(' + i + ')">Test Save</button></div></div></div>';
}).join("");
}
function paintRecorderHelp() {
setTxt("pf-recorder-help", RECORDER_HELP[state.clipsConfig.backend] || RECORDER_HELP.nvidia);
}
function paintStorageBadge(usedMb, limitGb, warnTxt) {
const el = $("pf-clip-storage-badge"); if (!el) return;
const gb = (Number(usedMb) || 0) / 1024;
const lim = Number(limitGb) || Number(state.clipsConfig.maxStorageGb) || 0;
if (warnTxt) {
el.textContent = warnTxt;
el.style.color = "var(--warn)";
el.style.borderColor = "var(--warn)";
} else if (lim > 0) {
el.textContent = gb.toFixed(1) + " / " + lim + " GB";
el.style.color = gb > lim * 0.85 ? "var(--warn)" : "var(--ink-soft)";
el.style.borderColor = "";
} else {
el.textContent = gb > 0 ? (gb.toFixed(1) + " GB used") : "Storage: Unlimited";
el.style.color = "var(--ink-soft)";
el.style.borderColor = "";
}
}
function paintFolderSubtitle(firstFilePath) {
const lbl = $("pf-clips-folder-lbl"); if (!lbl) return;
const cf = String(state.clipsConfig.customFolder || "").trim();
if (cf) {
activeSaveDir = cf; lbl.style.color = "var(--accent)"; lbl.textContent = "New clips are saved to: " + cf;
} else {
lbl.style.color = "";
if (firstFilePath) {
const norm = String(firstFilePath).replace(/\//g, "\\"), cut = norm.lastIndexOf("\\");
if (cut > 2) activeSaveDir = norm.slice(0, cut);
}
lbl.textContent = "Captures folder: " + (activeSaveDir || "Detected from your recorder");
}
const rst = $("btn-reset-auto-folder"); if (rst) rst.style.display = cf ? "" : "none";
}
function injectPerfDom() {
ensurePerfState();
if (!$("zm-perf-css")) {
const st = document.createElement("style"); st.id = "zm-perf-css"; st.textContent = CSS_TEXT; document.head.appendChild(st);
}
const page = $("page-perf");
if (page) {
const cc = state.clipsConfig, hk = state.hotkeys, curDur = Number(cc.durationSec), curLim = Number(cc.maxStorageGb);
const lenOptsHtml = CLIP_LENGTHS.map(([v, t]) => '<option value="' + v + '"' + (curDur === v ? " selected" : "") + '>' + escH(t) + '</option>').join("");
const limOptsHtml = CLIP_STORAGE_LIMITS.map(([v, t]) => '<option value="' + v + '"' + (curLim === v ? " selected" : "") + '>' + escH(t) + '</option>').join("");
const modeOptsHtml = CLIP_STORAGE_MODES.map(([v, t]) => '<option value="' + v + '"' + (cc.storageMode === v ? " selected" : "") + '>' + escH(t) + '</option>').join("");
const beOptsHtml = [["nvidia","NVIDIA Instant Replay"],["gamebar","Xbox Game Bar (Win+Alt+G)"],["obs","OBS Replay Buffer (Ctrl+Shift+S)"],["medal","Medal (F8)"]]
.map(([v, t]) => '<option value="' + v + '"' + (cc.backend === v ? " selected" : "") + '>' + t + '</option>').join("");
page.innerHTML =
'<div class="card fx-sb"><div><div style="font-weight:700;font-size:14px;">Performance, HUD &amp; Clips</div>' +
'<div class="sec-sub">Live hardware readings, an on-screen HUD (' + escH(hk.overlay) + '), and clips trimmed to the length you choose.</div></div>' +
'<div class="fx-r"><button type="button" class="btn" id="btn-ov-drag" data-onclick="toggleHudUnlockDrag()">Move HUD</button>' +
'<button type="button" class="btn" id="btn-ov-toggle" data-onclick="togglePerfOverlayUi()">Show HUD</button>' +
'<button type="button" class="btn btn-accent" id="btn-free-ram" data-onclick="runFreeUpResources()" title="Closes the web tab inside ZM Core. Other programs are not touched.">Free Up Resources</button></div></div>' +
'<div class="perf-kpi-grid">' +
'<div class="kpi-card"><div class="kpi-top"><span class="kpi-lbl">CPU</span><span class="mini-tag" id="pf-cpu-tag">--</span></div><div class="kpi-val" id="pf-cpu-val">--%</div><div class="pbar"><div class="pbar-fill" id="pf-cpu-bar" style="width:0%"></div></div><div class="kpi-sub" id="pf-disp-sub">Waiting for the first reading...</div></div>' +
'<div class="kpi-card"><div class="kpi-top"><span class="kpi-lbl">GPU</span><span class="mini-tag" id="pf-gpu-temp">--</span></div><div class="kpi-val" id="pf-gpu-val">--%</div><div class="pbar"><div class="pbar-fill" id="pf-gpu-bar" style="width:0%"></div></div><div class="kpi-sub" id="pf-gpu-name">Waiting for the first reading...</div></div>' +
'<div class="kpi-card"><div class="kpi-top"><span class="kpi-lbl">System Memory</span><span class="mini-tag" id="pf-ram-pct">--%</span></div><div class="kpi-val" id="pf-ram-val">-- / -- GB</div><div class="pbar"><div class="pbar-fill" id="pf-ram-bar" style="width:0%"></div></div><div class="kpi-sub">RAM in use by the whole PC</div></div>' +
'<div class="kpi-card"><div class="kpi-top"><span class="kpi-lbl">ZM Core Memory</span><span class="mini-tag" id="pf-pwr-tag">--</span></div><div class="kpi-val" id="pf-zm-val">-- MB</div><div class="kpi-sub" id="pf-free-note">The app and its web views</div></div>' +
'</div>' +
'<div class="grid-2">' +
'<div class="card fx-c" id="hud-studio-card"></div>' +
'<div class="card fx-c">' +
'<div class="sec-head" style="margin-bottom:2px;"><span class="sec-title">Programs Using the Most RAM</span><button type="button" class="btn btn-sm" data-onclick="pollPerfOnce(true)">Refresh</button></div>' +
'<div id="pf-top-procs" class="fx-c" style="gap:5px;"><div class="sec-sub">Checking running programs...</div></div>' +
'<div style="border-top:1px solid var(--line);padding-top:8px;margin-top:auto;"><div class="sec-title" style="margin-bottom:5px;">This Session</div>' +
'<div id="pf-timeline-box" class="fx-c" style="gap:5px;max-height:210px;overflow-y:auto;"><div class="sec-sub">No clips saved in this session yet.</div></div></div>' +
'</div>' +
'</div>' +
'<div class="card fx-c" style="gap:10px;">' +
'<div class="fx-sb"><div><div class="fx-r" style="gap:8px;"><span class="sec-title">Clips &amp; Auto-Clip</span><span class="live-pill" id="pf-active-game-badge">Standby</span></div>' +
'<div class="sec-sub" id="pf-clip-note" style="margin-top:3px;">Auto-Clip is off for every game until you switch it on.</div></div>' +
'<div class="fx-r"><button type="button" class="btn btn-sm" data-onclick="scanPcForOutplayedGames()">Find Supported Games</button>' +
'<button type="button" class="btn btn-accent" id="btn-save-clip-now" data-onclick="manualCaptureClipNow()">Save Clip Now (' + escH(hk.clip) + ')</button></div></div>' +
'<div class="fx-sb" style="border-top:1px solid var(--line);border-bottom:1px solid var(--line);padding:9px 0;">' +
'<div class="fx-r" style="gap:8px;"><span class="sec-title">Recorder:</span>' +
'<select class="sel" id="pf-clip-backend" data-onchange="updateClipsSettings()" style="padding:5px 9px;font-size:12px;">' + beOptsHtml + '</select>' +
'<span class="sec-title" style="margin-left:4px;">Clip Length:</span>' +
'<select class="sel" id="pf-clip-duration" data-onchange="updateClipsSettings()" style="padding:5px 9px;font-size:12px;">' + lenOptsHtml + '</select>' +
'<span class="sec-title" style="margin-left:4px;">Storage Cap:</span>' +
'<select class="sel" id="pf-clip-limit" data-onchange="updateClipsSettings()" style="padding:5px 9px;font-size:12px;" title="Max space for saved clips">' + limOptsHtml + '</select>' +
'<select class="sel" id="pf-clip-limit-mode" data-onchange="updateClipsSettings()" style="padding:5px 9px;font-size:12px;" title="Action when storage cap is reached">' + modeOptsHtml + '</select></div>' +
'<form data-onsubmit="quickAddGameToOutplayed(event)" class="fx-r" style="flex:1 1 260px;justify-content:flex-end;min-width:min(100%,260px);">' +
'<input type="text" class="inp" id="op-quick-game-inp" placeholder="LoL, TFT, CS2, 2XKO, EA FC or Souls" style="flex:1 1 165px;min-width:0;padding:4px 8px;font-size:11.5px;" />' +
'<label style="display:inline-flex;align-items:center;gap:4px;font-size:11px;color:var(--ink-soft);cursor:pointer;" title="Treat this game as a Souls boss-fight game (Start/Stop Recording)"><input type="checkbox" id="op-quick-souls-chk" />Boss Game</label>' +
'<button type="submit" class="btn btn-sm">Add Game</button></form></div>' +
'<div class="sec-sub" id="pf-recorder-help"></div>' +
'<div class="op-grid" id="op-rules-grid"></div>' +
'</div>' +
'<div class="card fx-c" style="gap:10px;">' +
'<div class="sec-head" style="margin-bottom:0;"><div><div class="fx-r" style="gap:8px;"><span class="sec-title">Saved Clips</span><span class="mini-tag" id="pf-clip-storage-badge">Storage: Unlimited</span></div><div class="sec-sub" id="pf-clips-folder-lbl"></div></div>' +
'<div class="fx-r"><button type="button" class="btn btn-sm" id="btn-reset-auto-folder" data-onclick="resetDefaultClipsFolder()">Reset Default Folder</button>' +
'<button type="button" class="btn btn-sm" data-onclick="chooseCustomClipsFolder()">Set Folder</button>' +
'<button type="button" class="btn btn-sm" data-onclick="openClipsFolderExplorer()">Open in Explorer</button>' +
'<button type="button" class="btn btn-sm" data-onclick="refreshSavedClipsGallery()">Refresh Clips</button></div></div>' +
'<div class="clip-grid" id="pf-clips-grid"><div class="sec-sub">Turn on your recorder, then click <b>Save Clip Now</b>.</div></div>' +
'</div>';
}
const modals = $("modals-mount");
if (modals && !$("clip-player-modal")) {
const w = document.createElement("div");
w.innerHTML = '<div class="modal-bg" id="clip-player-modal" data-backdrop="closeClipPlayer"><div class="modal-box" style="max-width:740px;"><div class="sec-head"><span class="sec-title" id="clip-player-title">Clip Preview</span><div class="fx-r"><button type="button" class="btn btn-sm" id="clip-player-reveal">Show in Explorer</button><button type="button" class="btn btn-sm" data-onclick="closeClipPlayer()">Close</button></div></div><video id="clip-video-el" controls style="width:100%;max-height:430px;background:#000;border-radius:8px;outline:none;"></video></div></div>';
modals.appendChild(w.firstElementChild);
}
hudSync();
renderOutplayedCards();
paintRecorderHelp();
paintStorageBadge(0, state.clipsConfig.maxStorageGb, "");
paintFolderSubtitle("");
}
async function pushClipsConfigToRust() {
if (!window.isRustEngine()) return { ok: true, value: "", error: "" };
ensurePerfState();
const cc = state.clipsConfig;
const res = await tryRust("sync_clips_config", {
backend: cc.backend,
customFolder: String(cc.customFolder || "").trim(),
durationSec: Number(cc.durationSec),
maxStorageGb: Number(cc.maxStorageGb) || 0,
storageMode: cc.storageMode === "rotate" ? "rotate" : "warn"
});
if (res.ok && typeof res.value === "string" && res.value) { activeSaveDir = res.value; paintFolderSubtitle(""); }
return res;
}
window.updateClipsSettings = async () => {
const beEl = $("pf-clip-backend"), durEl = $("pf-clip-duration"), limEl = $("pf-clip-limit"), modeEl = $("pf-clip-limit-mode");
if (beEl) state.clipsConfig.backend = beEl.value;
if (durEl) state.clipsConfig.durationSec = Number(durEl.value);
if (limEl) state.clipsConfig.maxStorageGb = Number(limEl.value) || 0;
if (modeEl) state.clipsConfig.storageMode = modeEl.value === "rotate" ? "rotate" : "warn";
saveState(); paintRecorderHelp();
const res = await pushClipsConfigToRust(), dur = state.clipsConfig.durationSec, lim = state.clipsConfig.maxStorageGb;
if (!res.ok) { noteStatus("Clip settings could not be applied: " + res.error); return; }
const capTxt = lim > 0 ? (" Storage cap: " + lim + " GB (" + (state.clipsConfig.storageMode === "rotate" ? "auto-delete oldest" : "warn only") + ").") : "";
noteStatus((dur > 0
? ("Clips trimmed to ~" + dur + "s.")
: "Clips keep full recorder length.") + capTxt);
setTimeout(window.refreshSavedClipsGallery, 500);
};
window.chooseCustomClipsFolder = async () => {
if (!window.isRustEngine()) return;
const res = await tryRust("pick_clips_folder");
if (!res.ok) { noteStatus("Could not open the folder picker: " + res.error); return; }
const clean = String(res.value || "").trim();
if (!clean) return;
state.clipsConfig.customFolder = clean; activeSaveDir = clean; saveState();
paintFolderSubtitle("");
const pushed = await pushClipsConfigToRust();
await window.refreshSavedClipsGallery();
noteStatus(pushed.ok ? ("New clips will be saved to: " + clean) : ("The folder could not be applied: " + pushed.error));
};
window.resetDefaultClipsFolder = async () => {
state.clipsConfig.customFolder = ""; activeSaveDir = ""; saveState();
paintFolderSubtitle("");
const pushed = await pushClipsConfigToRust();
await window.refreshSavedClipsGallery();
noteStatus(pushed.ok ? "Clips now stay in your recorder's own folder." : ("The folder could not be reset: " + pushed.error));
};
window.openClipsFolderExplorer = async (specificPath) => {
if (!window.isRustEngine()) return;
const clean = typeof specificPath === "string" ? specificPath.trim() : "";
const res = await tryRust("open_clip_in_explorer", { targetPath: clean || String(state.clipsConfig.customFolder || "").trim() || activeSaveDir || "" });
if (!res.ok) noteStatus("Could not open the folder: " + res.error);
};
window.manualCaptureClipNow = async () => {
if (!window.isRustEngine() || captureBusy) return;
captureBusy = true; setTxt("btn-save-clip-now", "Saving...");
try {
const res = await tryRust("trigger_clip_capture", { backend: state.clipsConfig.backend || "nvidia" });
const note = res.ok ? res.value : ("Clip could not be saved: " + res.error);
if (note) { noteStatus(note); setTxt("pf-clip-note", note); }
await window.pollPerfOnce(false);
setTimeout(window.refreshSavedClipsGallery, 700);
} finally {
captureBusy = false;
setTxt("btn-save-clip-now", "Save Clip Now (" + (state.hotkeys.clip || "Alt+Shift+C") + ")");
}
};
window.refreshSavedClipsGallery = async () => {
const grid = $("pf-clips-grid"); if (!grid || !window.isRustEngine()) return;
const cf = String(state.clipsConfig.customFolder || "").trim();
const res = await tryRust("list_saved_clips", { customFolder: cf });
if (!res.ok) { grid.innerHTML = '<div class="sec-sub">Clips could not be listed: ' + escH(res.error) + '</div>'; return; }
clipsList = Array.isArray(res.value) ? res.value : [];
if (!clipsList.length) {
paintFolderSubtitle("");
grid.innerHTML = cf
? '<div class="sec-sub">No clips in <b style="color:var(--accent);">' + escH(cf) + '</b> yet. New clips will be moved here.</div>'
: '<div class="sec-sub">No clips found yet. Turn on your recorder, then click <b>Save Clip Now</b>.</div>';
return;
}
paintFolderSubtitle(clipsList[0].full_path);
grid.innerHTML = clipsList.map((c, i) => '<div class="clip-card"><div style="font-weight:700;font-size:12.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" title="' + escH(c.file_name) + '">' + escH(c.file_name) + '</div><div class="fx-sb" style="font-size:11px;color:var(--ink-soft);"><span>' + escH(c.modified_label) + '</span><span style="font-family:var(--font-mono);">' + escH(c.size_mb) + '</span></div><div class="fx-r" style="margin-top:auto;"><button type="button" class="btn btn-accent btn-sm" style="flex:1;" data-onclick="playSavedClipInApp(' + i + ')">Play Clip</button><button type="button" class="btn btn-sm" data-onclick="revealSavedClip(' + i + ')">Folder</button></div></div>').join("");
};
window.playSavedClipInApp = (idx) => {
const c = clipsList[idx]; if (!c) return;
if (!c.stream_url) { noteStatus("This clip cannot be played inside ZM Core right now. Use Folder to open it."); return; }
const vid = $("clip-video-el");
setTxt("clip-player-title", c.file_name + " (" + c.size_mb + ")");
if ($("clip-player-reveal")) $("clip-player-reveal").onclick = () => window.openClipsFolderExplorer(c.full_path);
if (vid) { vid.src = c.stream_url; vid.play().catch(() => {}); }
if (typeof window.openModalEl === "function") window.openModalEl("clip-player-modal");
};
window.revealSavedClip = (idx) => { const c = clipsList[idx]; if (c && c.full_path) window.openClipsFolderExplorer(c.full_path); };
window.closeClipPlayer = () => { const vid = $("clip-video-el"); if (vid) { vid.pause(); vid.removeAttribute("src"); vid.load(); } if (typeof window.closeModal === "function") window.closeModal("clip-player-modal"); };
function paintCpuCard(d) {
const c = d.cpu || {}, tag = [], sub = [];
setTxt("pf-cpu-val", d.cpu_pct + "%");
setBar("pf-cpu-bar", d.cpu_pct);
if (c.clock_mhz > 0) tag.push(c.clock_mhz + " MHz");
if (c.has_temp) tag.push((c.temp_is_zone ? "Zone " : "") + c.temp_c + DEG + "C");
setTxt("pf-cpu-tag", tag.length ? tag.join(" / ") : "--");
if (d.fps > 0) sub.push((d.fps_is_game ? "Game FPS " : "Desktop FPS ") + d.fps + (d.fps_1pct_low > 0 ? (" (1% low " + d.fps_1pct_low + ")") : ""));
if (c.fps_drawn > d.fps) sub.push("Game draws " + c.fps_drawn + " FPS");
if (c.has_power) sub.push("CPU " + Number(c.power_w).toFixed(1) + " W");
if (d.display_hz > 0) sub.push(d.display_hz + " Hz display");
setTxt("pf-disp-sub", sub.length ? sub.join("  |  ") : "No extra CPU readings on this PC");
}
function paintGpuCard(d) {
const g = d.gpu || {}, ok = (flag) => Boolean(g.available) && g[flag] !== false;
setTxt("pf-gpu-val", ok("has_load") ? (g.load_pct + "%") : "--");
setBar("pf-gpu-bar", ok("has_load") ? g.load_pct : 0);
if (!g.available) {
setTxt("pf-gpu-temp", "--");
setTxt("pf-gpu-name", "No NVIDIA reading (the GPU may be switched off)");
return;
}
const tag = [], sub = [g.name || "NVIDIA GPU"];
if (ok("has_temp")) tag.push(g.temp_c + DEG + "C");
if (ok("has_power")) tag.push(Number(g.power_exact_w || g.power_w || 0).toFixed(1) + " W");
if (ok("has_clock")) sub.push(g.clock_mhz + " MHz");
if (ok("has_vram")) sub.push((g.vram_used_mb / 1024).toFixed(1) + " / " + (g.vram_total_mb / 1024).toFixed(0) + " GB VRAM");
setTxt("pf-gpu-temp", tag.length ? tag.join(" / ") : "--");
setTxt("pf-gpu-name", sub.join("  |  "));
}
window.pollPerfOnce = async (withProcs) => {
if (!window.isRustEngine()) return;
const d = await rustCall("get_perf_telemetry", { includeProcs: Boolean(withProcs) });
if (!d) return;
window.__LAST_TELEM__ = d;
paintCpuCard(d);
paintGpuCard(d);
paintStorageBadge(d.clip_storage_used_mb, d.clip_storage_limit_gb, d.clip_storage_warning);
setTxt("pf-ram-val", d.ram_used_gb + " / " + d.ram_total_gb + " GB");
setTxt("pf-ram-pct", d.ram_pct + "%");
setBar("pf-ram-bar", d.ram_pct);
const hasBat = d.battery_pct <= 100, pwr = $("pf-pwr-tag");
if (pwr) {
pwr.textContent = hasBat ? ((d.ac_plugged ? "Plugged in " : "Battery ") + d.battery_pct + "%") : "Plugged in";
pwr.style.color = (!d.ac_plugged && hasBat) ? "var(--warn)" : "var(--ok)";
}
if (withProcs && d.zm_ram_mb > 0) setTxt("pf-zm-val", d.zm_ram_mb + " MB");
const procBox = $("pf-top-procs");
if (withProcs && Array.isArray(d.top_procs) && procBox) {
const pHtml = d.top_procs.length
? d.top_procs.map((p) => '<div class="proc-row"><span style="font-weight:600;">' + escH(p.name) + '</span><span style="font-family:var(--font-mono);color:var(--ink-soft);">' + Number(p.ram_mb) + ' MB</span></div>').join("")
: '<div class="sec-sub">No program is using more than 25 MB.</div>';
if (procBox.dataset.sig !== pHtml) { procBox.dataset.sig = pHtml; procBox.innerHTML = pHtml; }
}
const ag = $("pf-active-game-badge");
if (ag) {
ag.classList.toggle("on", Boolean(d.active_game));
ag.textContent = (d.active_game ? ("Live: " + d.active_game + (d.active_player ? (" (" + d.active_player + ")") : "")) : "Standby") + " / " + d.session_clips_count + " clips this session";
}
if (d.last_clip_note && !captureBusy) setTxt("pf-clip-note", d.last_clip_note);
const tl = $("pf-timeline-box");
if (tl && Array.isArray(d.timeline) && d.timeline.length) {
const tHtml = d.timeline.map((t) => '<div class="tl-row"><div><b style="color:var(--accent);">[' + escH(t.game_name) + ']</b> ' + escH(t.event_label) + '</div><span style="font-family:var(--font-mono);font-size:10.5px;color:var(--ink-muted);">' + escH(t.time_label) + '</span></div>').join("");
if (tl.dataset.sig !== tHtml) { tl.dataset.sig = tHtml; tl.innerHTML = tHtml; }
}
if (typeof d.session_clips_count === "number") {
if (lastSeenSessionClips >= 0 && d.session_clips_count > lastSeenSessionClips) window.refreshSavedClipsGallery();
lastSeenSessionClips = d.session_clips_count;
}
const hud = window.__HUD_V4__;
if (hud) {
const oc = state.overlayConfig;
if (oc && typeof d.overlay_visible === "boolean" && oc.visible !== d.overlay_visible && !hud.isSettling()) {
oc.visible = d.overlay_visible;
hud.syncVis();
} else {
hud.onTick();
}
}
};
function stopPerfLoop() {
loopId++; loopRunning = false;
if (pollTimer) { clearTimeout(pollTimer); pollTimer = null; }
}
function startPerfLoop() {
stopPerfLoop();
const mine = loopId;
let tick = 0;
loopRunning = true;
window.refreshSavedClipsGallery();
const step = async () => {
if (mine !== loopId) return;
if (state.activePage !== "perf" || document.hidden) { stopPerfLoop(); return; }
try { await window.pollPerfOnce(tick % 2 === 0); } catch (e) { console.warn("Perf reading failed", e); }
tick++;
if (mine === loopId) pollTimer = setTimeout(step, POLL_EVERY_MS);
};
step();
}
document.addEventListener("visibilitychange", () => {
if (!document.hidden && state.activePage === "perf" && !loopRunning) startPerfLoop();
});
window.runFreeUpResources = async () => {
if (freeBusy || !window.isRustEngine()) return;
freeBusy = true; setTxt("btn-free-ram", "Working...");
try {
const res = await tryRust("free_up_resources");
const rep = res.value || {};
let msg = "Nothing to close: ZM Core has no web tab open. Other programs are never touched.";
if (!res.ok) msg = "Free Up Resources failed: " + res.error;
else if (rep.closed_tab) msg = "Closed the web tab." + (rep.freed_mb > 0 ? (" ZM Core now uses " + rep.freed_mb + " MB less.") : "");
noteStatus(msg);
if (res.ok && rep.closed_tab && rep.freed_mb > 0) setTxt("pf-free-note", "Last time: " + rep.freed_mb + " MB less");
await window.pollPerfOnce(true);
} finally { freeBusy = false; setTxt("btn-free-ram", "Free Up Resources"); }
};
window.trimZmOnly = window.runFreeUpResources;
window.applyCustomHotkeys = async () => {
if (hotkeyBusy) return;
const read = (id, def) => { const el = $(id); return (el && el.value.trim()) ? el.value.trim() : def; };
const want = {
main: read("hk-main-inp", "Alt+Shift+Z"),
overlay: read("hk-ov-inp", "Alt+Shift+O"),
clip: read("hk-clip-inp", "Alt+Shift+C")
};
const keys = [want.main, want.overlay, want.clip].map((x) => x.toLowerCase().replace(/\s+/g, ""));
if (keys.some((x) => x === "alt+z" || x === "alt+r" || x === "alt+f10")) {
noteStatus("Alt+Z, Alt+R and Alt+F10 are used by NVIDIA. Choose a different shortcut, such as Alt+Shift+C.");
return;
}
if (new Set(keys).size !== keys.length) {
noteStatus("Each shortcut must be different.");
return;
}
hotkeyBusy = true;
try {
const cur = {
main: state.hotkeys.main || "Alt+Shift+Z",
overlay: state.hotkeys.overlay || "Alt+Shift+O",
clip: state.hotkeys.clip || "Alt+Shift+C"
};
const errors = [];
if (window.isRustEngine()) {
const r1 = await tryRust("rebind_main_hotkey", { newShortcut: want.main });
if (r1.ok) cur.main = want.main; else errors.push("Window: " + r1.error);
const r2 = await tryRust("rebind_perf_hotkeys", { overlayShortcut: want.overlay, clipShortcut: cur.clip });
if (r2.ok) cur.overlay = want.overlay; else errors.push("HUD: " + r2.error);
const r3 = await tryRust("rebind_perf_hotkeys", { overlayShortcut: cur.overlay, clipShortcut: want.clip });
if (r3.ok) cur.clip = want.clip; else errors.push("Clip: " + r3.error);
} else {
Object.assign(cur, want);
}
state.hotkeys = cur; saveState();
injectPerfDom();
if (state.activePage === "perf") startPerfLoop();
noteStatus(errors.length
? ("Not changed, the old shortcut still works. " + errors.join(" | "))
: ("Hotkeys saved: Window " + cur.main + ", HUD " + cur.overlay + ", Clip " + cur.clip));
} finally { hotkeyBusy = false; }
};
if (window.ZM && typeof ZM.on === "function") {
ZM.on("hotkeysChanged", () => {
const hk = (window.ZMHotkeys && window.ZMHotkeys.get()) || state.hotkeys || {};
if (!captureBusy) setTxt("btn-save-clip-now", "Save Clip Now (" + (hk.clip || "Alt+Shift+C") + ")");
const sub = document.querySelector("#page-perf .card .sec-sub");
if (sub && sub.textContent.indexOf("on-screen HUD") >= 0) {
sub.textContent = "Live hardware readings, an on-screen HUD (" + (hk.overlay || "Alt+Shift+O") + "), and clips trimmed to the length you choose.";
}
});
ZM.on("gamesUpdated", () => syncAllGamesToOutplayed(true));
ZM.on("renderAll", () => syncAllGamesToOutplayed(false));
ZM.on("pageChange", (pid) => { if (pid === "perf") startPerfLoop(); else stopPerfLoop(); });
ZM.on("cmdItems", () => [
{ title: "Free Up Resources", tag: "Perf", run: () => { goPage("perf"); window.runFreeUpResources(); } },
{ title: "Show or Hide Performance HUD", tag: (state.hotkeys && state.hotkeys.overlay) || "Alt+Shift+O", run: () => window.togglePerfOverlayUi() },
{ title: "Move Performance HUD", tag: "HUD", run: () => { goPage("perf"); window.toggleHudUnlockDrag(); } },
{ title: "Save Clip Now", tag: (state.hotkeys && state.hotkeys.clip) || "Alt+Shift+C", run: () => window.manualCaptureClipNow() }
]);
}
async function applySavedHotkeysAtBoot() {
if (window.ZMHotkeys && typeof window.ZMHotkeys.syncToRustAtBoot === "function") { await window.ZMHotkeys.syncToRustAtBoot(); return; }
const hk = state.hotkeys, errors = [];
if (hk.main && hk.main !== "Alt+Shift+Z") {
const r = await tryRust("rebind_main_hotkey", { newShortcut: hk.main });
if (!r.ok) errors.push("Window: " + r.error);
}
if (hk.overlay && hk.overlay !== "Alt+Shift+O") {
const r = await tryRust("rebind_perf_hotkeys", { overlayShortcut: hk.overlay, clipShortcut: "" });
if (!r.ok) errors.push("HUD: " + r.error);
}
if (hk.clip && hk.clip !== "Alt+Shift+C") {
const r = await tryRust("rebind_perf_hotkeys", { overlayShortcut: "", clipShortcut: hk.clip });
if (!r.ok) errors.push("Clip: " + r.error);
}
if (errors.length) noteStatus("A saved shortcut could not be used, so its default is active. " + errors.join(" | "));
}
function bootPerfAndClips() {
try {
injectPerfDom();
setTimeout(async () => {
if (window.__ZM_RESTORING_BACKUP__) return;
if (window.isRustEngine()) {
await importScannedSupportedGames();
await syncAllGamesToOutplayed(true);
await pushClipsConfigToRust();
await applySavedHotkeysAtBoot();
} else {
await syncAllGamesToOutplayed(false);
}
if (state.activePage === "perf" && !loopRunning) startPerfLoop();
}, 420);
} catch (err) {
const p = $("page-perf");
if (p) p.innerHTML = '<div class="card"><div class="sec-title">The Performance tab could not start</div><div class="sec-sub">' + escH(err && err.message ? err.message : String(err)) + '</div></div>';
}
}
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bootPerfAndClips);
else bootPerfAndClips();
})();