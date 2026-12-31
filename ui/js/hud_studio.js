(function () {
// FIX #42: GPU voltage is gone everywhere. It was read from guessed memory positions.
// FIX #32: FPS counts desktop screen updates, so it is labelled "Desktop FPS".
const METRIC_GROUPS = [
{ key: "gpu", title: "Desktop FPS & GPU", color: "var(--accent)", items: [
["fps","Desktop FPS"],["fps_low","Desktop 1% Low"],["gpu","GPU Load %"],["temp","GPU Temp"],["gpu_clock","GPU Clock"],
["gpu_power","GPU Power"],["vram_clock","VRAM Clock"],["vram","VRAM GB"],["gpu_fan","GPU Fan %"]
]},
{ key: "cpu", title: "CPU", color: "#38bdf8", items: [
["cpu","CPU Load %"],["cpu_clock","CPU Clock"],["cpu_power","CPU Power"],["cpu_temp","CPU Temp"]
]},
{ key: "sys", title: "System & Laptop", color: "#f59e0b", items: [
["ram","System RAM %"],["hz","Display Hz"],["battery","AC / Battery"],["clock_time","Local Clock"]
]},
{ key: "net", title: "Network & Clips", color: "#22c55e", items: [
["ping","Ping"],["jitter","Jitter"],["clips","Session Clips"]
]}
];
const KNOWN_METRICS = new Set(METRIC_GROUPS.flatMap((g) => g.items.map((it) => it[0])));
const PRESET_MAP = {
fps_only: ["fps"],
nvidia_stats: ["fps","gpu","temp","gpu_clock","gpu_power","vram_clock","cpu","cpu_temp","cpu_clock","cpu_power"],
minimal: ["fps","gpu","temp","ping"],
esports: ["fps","cpu","gpu","temp","ping","jitter"],
basic: ["fps","cpu","gpu","temp","ram","ping"],
advanced: ["fps","gpu","gpu_clock","vram_clock","gpu_power","temp","vram","cpu","cpu_clock","cpu_power","cpu_temp"],
laptop: ["fps","cpu","cpu_temp","cpu_power","gpu","temp","gpu_power","ram","battery","clock_time"]
};
const BASE_DEFAULTS = {
visible: false, unlocked: false, preset: "nvidia_stats", backdrop: "nv_tiles", corner: "top-right",
layout: "horizontal", accentMode: "theme", scale: "md", opacity: 92, showGraphs: false, showBars: true,
clipToast: true, safeTopOffset: true, pollMs: 1200, customX: -1, customY: -1, columns: 2, labelMode: "full",
exactDecimals: true, tempAlert: true, noBg: false, bgColor: "#0b0e14", textColor: "#f8fafc", radiusPx: 16,
studioTab: "look"
};
const ACCENT_SWATCHES = [
["theme","Theme"],["#76b900","GeForce"],["#38bdf8","Cyan"],["#f59e0b","Amber"],["#ef4444","Crimson"],["#a855f7","Violet"],["#f8fafc","Ice"]
];
const BG_SWATCHES = [
["#0b0e14","Midnight"],["#000000","OLED Black"],["#111827","Slate"],["#0f172a","Deep Navy"],["#18181b","Carbon"]
];
const TXT_SWATCHES = [
["#f8fafc","White"],["#76b900","NVIDIA Green"],["#38bdf8","Cyan"],["#4ade80","Green"],["#fbbf24","Amber"],["#f472b6","Rose"]
];
const STUDIO_CSS = [
".hk-inp { width:106px; text-align:center; font-family:var(--font-mono); font-size:11px; padding:4px 6px !important; }",
".hud-stage { border:1px solid var(--line); display:flex; align-items:center; justify-content:center; position:relative; overflow:hidden; background:repeating-conic-gradient(#101521 0% 25%, #0a0e17 0% 50%) 50% / 18px 18px; border-radius:12px; padding:22px 12px 12px; min-height:112px; }",
".hud-stage-lbl { position:absolute; top:4px; left:9px; font-size:9.5px; font-weight:700; letter-spacing:0.06em; color:var(--ink-muted); text-transform:uppercase; }",
".sw-dot { width:20px; height:20px; border-radius:50%; border:2px solid rgba(255,255,255,0.18); cursor:pointer; display:inline-flex; align-items:center; justify-content:center; font-size:8.5px; font-weight:800; color:#fff; }",
".sw-dot.active { border-color:#fff; transform:scale(1.12); }",
".hud-tabs { display:grid; grid-template-columns:repeat(3,1fr); gap:5px; background:rgba(0,0,0,0.28); padding:4px; border-radius:9px; border:1px solid var(--line); }",
".hud-tab { background:transparent; border:none; color:var(--ink-soft); font-size:11.5px; font-weight:700; padding:6px 8px; border-radius:6px; cursor:pointer; transition:background 0.12s ease,color 0.12s ease; }",
".hud-tab:hover { color:var(--ink); }",
".hud-tab.active { background:rgba(var(--accent-rgb),0.18); color:var(--ink); box-shadow:inset 0 0 0 1px rgba(var(--accent-rgb),0.55); }",
".hud-pane { display:none; flex-direction:column; gap:8px; }",
".hud-pane.active { display:flex; }",
".pv-wrap { padding:8px 11px; display:inline-flex; flex-direction:column; gap:6px; max-width:100%; border:1.5px solid rgba(255,255,255,0.10); }",
".pv-wrap.nobg { background:transparent !important; border-color:transparent !important; text-shadow:1px 1px 0 #000,-1px -1px 0 #000,0 1px 3px #000; }",
".pv-tgrid { display:grid; gap:5px; }",
".pv-tile { background:rgba(255,255,255,0.055); border:1px solid rgba(255,255,255,0.07); padding:5px 9px; display:flex; flex-direction:column; gap:3px; min-width:86px; }",
".pv-wrap.nobg .pv-tile { background:transparent !important; border-color:transparent !important; padding:2px 5px; min-width:auto; }",
".pv-tl { font-size:8.5px; color:#9ca3af; font-weight:600; white-space:nowrap; }",
".pv-tv { font-size:13px; font-weight:800; white-space:nowrap; font-variant-numeric:tabular-nums; }",
".pv-tu { font-size:8.8px; opacity:0.82; margin-left:2px; font-weight:600; }",
".pv-row { display:flex; align-items:center; gap:9px; flex-wrap:wrap; font-family:var(--font-mono); }",
".mcat-box { width:100%; background:rgba(0,0,0,0.22); border:1px solid var(--line); border-radius:8px; padding:7px 9px; display:flex; flex-direction:column; gap:5px; }",
".mcat-hdr { display:flex; align-items:center; justify-content:space-between; font-size:10px; font-weight:800; text-transform:uppercase; letter-spacing:0.05em; }",
".clr-pick { width:26px; height:24px; padding:0; border:1px solid var(--line); border-radius:6px; background:transparent; cursor:pointer; }"
].join("\n");
const DEG = "\u00B0";
const $ = (id) => document.getElementById(id);
const escH = (s) => String(s == null ? "" : s).replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/\x22/g,"&quot;").replace(/\x27/g,"&#39;");
const noteStatus = (m) => { if (typeof window.setStatus === "function") window.setStatus(m); };
// FIX #135: colors can come from an imported backup, so only real #rrggbb values are used
const safeHex = (v, fallback) => /^#[0-9a-fA-F]{6}$/.test(String(v || "")) ? String(v) : fallback;
const numOr = (v, fallback) => { const n = Number(v); return (v == null || v === "" || isNaN(n)) ? fallback : n; };
const tryRust = async (cmd, args) => {
const r = await window.rustTry(cmd, args);
if (r && r.ok) return { ok: true, value: r.value, error: "" };
const e = r && r.error;
return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};
let previewSig = "", pendingPushes = 0, lastPushAt = 0, applyUiTimer = null;
function normMetrics(csv) {
const seen = new Set();
String(csv || "").split(",").forEach((x) => {
let t = x.trim();
if (t === "clock") t = "gpu_clock";
if (t === "power") t = "gpu_power";
if (KNOWN_METRICS.has(t)) seen.add(t);
});
return Array.from(seen);
}
function resolveAccent() {
const theme = safeHex(state.ui && state.ui.accent, "#76b900");
const mode = (state.overlayConfig && state.overlayConfig.accentMode) || "theme";
return mode === "theme" ? theme : safeHex(mode, theme);
}
function ensureV4State() {
if (!state.overlayConfig || typeof state.overlayConfig !== "object") state.overlayConfig = {};
const oc = state.overlayConfig;
let changed = false;
if (!oc.v40Migrated) {
Object.assign(oc, {
preset: "nvidia_stats", backdrop: "nv_tiles", columns: 2, labelMode: "full", exactDecimals: true, tempAlert: true,
noBg: false, bgColor: "#0b0e14", textColor: "#f8fafc", radiusPx: 16, studioTab: "look",
metrics: PRESET_MAP.nvidia_stats.join(","), v40Migrated: true
});
if (oc.corner === "free") { oc.corner = "top-right"; oc.customX = -1; oc.customY = -1; }
changed = true;
}
Object.keys(BASE_DEFAULTS).forEach((k) => {
if (oc[k] == null || typeof oc[k] !== typeof BASE_DEFAULTS[k] || (typeof oc[k] === "number" && isNaN(oc[k]))) oc[k] = BASE_DEFAULTS[k];
});
oc.bgColor = safeHex(oc.bgColor, BASE_DEFAULTS.bgColor);
oc.textColor = safeHex(oc.textColor, BASE_DEFAULTS.textColor);
if (oc.accentMode !== "theme") oc.accentMode = safeHex(oc.accentMode, "theme");
const list = normMetrics(oc.metrics);
oc.metrics = (list.length ? list : PRESET_MAP.nvidia_stats).join(",");
if (!Array.isArray(state.hudProfiles) || state.hudProfiles.length !== 3 || !state.hudProfiles.every((p) => p && p.v4)) {
state.hudProfiles = [
{ v4: 1, name: "NV Tiles", preset: "nvidia_stats", backdrop: "nv_tiles", layout: "horizontal", columns: 2, labelMode: "full", exactDecimals: true, tempAlert: true, noBg: false, bgColor: "#0b0e14", textColor: "#f8fafc", radiusPx: 16, showGraphs: false, showBars: true, scale: "md", opacity: 92, metrics: PRESET_MAP.nvidia_stats.join(",") },
{ v4: 1, name: "Numbers Only", preset: "minimal", backdrop: "nv_tiles", layout: "horizontal", columns: 4, labelMode: "numbers", exactDecimals: false, tempAlert: true, noBg: true, bgColor: "#0b0e14", textColor: "#76b900", radiusPx: 14, showGraphs: false, showBars: false, scale: "lg", opacity: 100, metrics: "fps,gpu,temp,ping" },
{ v4: 1, name: "Pro Grouped", preset: "advanced", backdrop: "grouped", layout: "horizontal", columns: 0, labelMode: "short", exactDecimals: true, tempAlert: true, noBg: false, bgColor: "#0a0e17", textColor: "#f8fafc", radiusPx: 18, showGraphs: true, showBars: true, scale: "md", opacity: 90, metrics: PRESET_MAP.advanced.join(",") }
];
changed = true;
}
if (changed) saveState();
return oc;
}
function activeMetricList(oc) {
if (PRESET_MAP[oc.preset]) return PRESET_MAP[oc.preset].slice();
const list = normMetrics(oc.metrics);
return list.length ? list : ["fps","cpu","gpu","temp","ping"];
}
// FIX #192: the preview shows your real readings, or "--" when there is none. No sample numbers.
function fmtPreviewItem(id, oc, d) {
const g = (d && d.gpu) || {}, c = (d && d.cpu) || {};
const ex = oc.exactDecimals !== false;
const full = oc.labelMode === "full";
const watts = (full && oc.labelMode !== "numbers") ? "Watts" : "W";
const gOk = (flag) => Boolean(g.available) && g[flag] !== false;
const mk = (grp, fullLbl, shortLbl, ok, value, unit, acc) => ({ id: id, grp: grp, l: full ? fullLbl : shortLbl, v: ok ? String(value) : "--", u: unit, acc: acc ? 1 : 0 });
switch (id) {
case "fps": return mk("gpu", (d && d.fps_is_game) ? "Game FPS" : "Desktop FPS", (d && d.fps_is_game) ? "G.FPS" : "D.FPS", d && d.fps > 0, d && d.fps, "FPS", true);
case "fps_low": return mk("gpu", (d && d.fps_is_game) ? "Game 1% Low" : "Desktop 1% Low", "1%L", d && d.fps_1pct_low > 0, d && d.fps_1pct_low, "FPS");
case "gpu": return mk("gpu", "GPU Load", "GPU", gOk("has_load"), g.load_pct, "%");
case "temp": return mk("gpu", "GPU Temp", "G.TMP", gOk("has_temp"), g.temp_c, DEG + "C");
case "gpu_clock": return mk("gpu", "GPU Clock", "G.CLK", gOk("has_clock"), g.clock_mhz, "MHz");
case "gpu_power": return mk("gpu", "GPU Power", "G.PWR", gOk("has_power"), Number(g.power_exact_w || g.power_w || 0).toFixed(ex ? 2 : 1), watts);
case "vram_clock": return mk("gpu", "VRAM Clock", "V.CLK", gOk("has_mem_clock"), g.mem_clock_mhz, "MHz");
case "vram": return mk("gpu", "VRAM Usage", "VRAM", gOk("has_vram"), (Number(g.vram_used_mb || 0) / 1024).toFixed(1), "GB");
case "gpu_fan": return mk("gpu", "GPU Fan", "FAN", gOk("has_fan"), g.fan_pct, "%");
case "cpu": return mk("cpu", "CPU Load", "CPU", d && typeof d.cpu_pct === "number", d && d.cpu_pct, "%");
case "cpu_clock": return mk("cpu", "CPU Clock", "C.CLK", c.clock_mhz > 0, c.clock_mhz, "MHz");
case "cpu_power": return mk("cpu", "CPU Power", "C.PWR", c.has_power, ex ? Number(c.power_w || 0).toFixed(1) : Math.round(c.power_w || 0), watts);
case "cpu_temp": return mk("cpu", c.temp_is_zone ? "CPU Zone Temp" : "CPU Temp", c.temp_is_zone ? "C.ZONE" : "C.TMP", c.has_temp, c.temp_c, DEG + "C");
case "ram": return mk("sys", "System RAM", "RAM", d && typeof d.ram_pct === "number", d && d.ram_pct, "%");
case "hz": return mk("sys", "Display Hz", "DISP", d && d.display_hz > 0, d && d.display_hz, "Hz");
case "battery": {
const has = Boolean(d && d.battery_pct <= 100);
return mk("sys", "Power", "BAT", Boolean(d), has ? ((d.ac_plugged ? "AC " : "BAT ") + d.battery_pct) : "AC", has ? "%" : "");
}
case "clock_time": return mk("sys", "Local Time", "TIME", d && d.clock_text, d && d.clock_text, "");
case "ping": return mk("sys", "Ping", "PING", false, "", "ms");
case "jitter": return mk("sys", "Jitter", "JIT", false, "", "ms");
case "clips": return mk("sys", "Session Clips", "CLIPS", Boolean(d), d ? (d.session_clips_count || 0) : 0, "");
}
return null;
}
function previewCols(oc, count) {
if (count <= 1 || oc.layout === "vertical") return 1;
const cols = Number(oc.columns) || 0;
if (cols > 0) return Math.min(cols, count);
if (count <= 3) return count;
if (count === 4) return 2;
if (count <= 6) return 3;
return count <= 8 ? 4 : 2;
}
function renderPreview(forceRebuild) {
const mount = $("ov-live-preview-mount"); if (!mount) return;
const oc = state.overlayConfig, acc = resolveAccent(), d = window.__LAST_TELEM__ || null;
const ents = activeMetricList(oc).map((id) => fmtPreviewItem(id, oc, d)).filter(Boolean);
const cCnt = previewCols(oc, ents.length);
const opVal = numOr(oc.opacity, 92);
const noBg = Boolean(oc.noBg || oc.backdrop === "text_only" || opVal <= 0);
const numsOnly = oc.labelMode === "numbers";
const rad = Math.max(0, Math.min(28, numOr(oc.radiusPx, 16)));
const trad = Math.round(rad * 0.62);
const bgc = oc.backdrop === "oled" ? "#000000" : safeHex(oc.bgColor, "#0b0e14");
const txtc = safeHex(oc.textColor, "#f8fafc");
const alpha = noBg ? 0 : Math.max(0, Math.min(1, opVal / 100));
const bgRgba = "rgba(" + [1, 3, 5].map((i) => parseInt(bgc.slice(i, i + 2), 16)).join(",") + "," + alpha.toFixed(3) + ")";
const isFree = oc.corner === "free" && Number(oc.customX) >= 0;
const posNote = isFree ? ("Custom position (" + Number(oc.customX) + "," + Number(oc.customY) + ")") : String(oc.corner || "top-right").replace("-", " ");
const gpuTitle = (d && d.gpu && d.gpu.available && d.gpu.name) ? String(d.gpu.name).replace("GeForce ", "") : "ZM HUD";
const sig = [oc.backdrop, oc.layout, oc.labelMode, noBg, rad, bgc, txtc, acc, alpha.toFixed(2), cCnt, posNote, gpuTitle, ents.map((e) => e.id + ":" + e.l + ":" + e.u).join(",")].join("|");
if (!forceRebuild && sig === previewSig) {
ents.forEach((e) => {
const el = mount.querySelector('[data-pv-num="' + e.id + '"]');
if (el && el.textContent !== e.v) el.textContent = e.v;
});
return;
}
previewSig = sig;
const bdrClr = (oc.backdrop === "glass" || oc.backdrop === "card_graph" || oc.backdrop === "neon") ? acc : "rgba(255,255,255,0.10)";
const wrapOpen = '<div class="pv-wrap' + (noBg ? " nobg" : "") + '" style="background:' + (noBg ? "transparent" : bgRgba) + ";color:" + txtc + ";border-radius:" + rad + "px;border-color:" + (noBg ? "transparent" : bdrClr) + ';">';
let bodyHtml = "";
if (oc.backdrop === "nv_tiles") {
const hdr = (numsOnly || noBg || ents.length <= 2) ? "" : ('<div class="fx-sb" style="font-size:9px;color:#94a3b8;padding:0 2px;"><b style="color:' + txtc + ';">Performance</b><span style="color:' + acc + ';">' + escH(gpuTitle) + '</span></div>');
bodyHtml = wrapOpen + hdr + '<div class="pv-tgrid" style="grid-template-columns:repeat(' + cCnt + ',max-content);">' +
ents.map((e) => '<div class="pv-tile" style="border-radius:' + trad + 'px;">' +
(numsOnly ? "" : ('<span class="pv-tl">' + escH(e.l) + '</span>')) +
'<span class="pv-tv" style="color:' + (e.acc ? acc : txtc) + ';"><span data-pv-num="' + e.id + '">' + escH(e.v) + '</span>' + (e.u ? '<span class="pv-tu">' + escH(e.u) + '</span>' : '') + '</span></div>'
).join("") + '</div></div>';
} else {
bodyHtml = wrapOpen + '<div class="pv-row">' +
(numsOnly ? "" : ('<span style="color:' + acc + ';font-weight:900;font-size:10px;">ZM</span>')) +
ents.map((e) => '<span style="font-size:11px;white-space:nowrap;">' +
(numsOnly ? "" : ('<span style="font-size:8.5px;color:#94a3b8;font-weight:700;margin-right:4px;">' + escH(e.l) + '</span>')) +
'<b style="color:' + (e.acc ? acc : txtc) + ';"><span data-pv-num="' + e.id + '">' + escH(e.v) + '</span>' + (e.u ? (" " + escH(e.u)) : "") + '</b></span>'
).join("") + '</div></div>';
}
mount.innerHTML = '<span class="hud-stage-lbl">Preview - ' + escH(posNote) + '</span>' + bodyHtml;
}
function segHtml(id, key, pairs) {
return '<div class="seg-group" id="' + id + '">' + pairs.map(([v, t]) =>
'<button type="button" class="seg-btn" data-val="' + v + '" data-onclick="setHudOpt(\'' + key + '\',\'' + v + '\')">' + t + '</button>'
).join("") + '</div>';
}
// FIX #181: this is now the only HUD studio. perf_clips.js just leaves an empty card for it.
function mountCard() {
const oc = ensureV4State();
if (!$("zm-hudv4-css")) {
const st = document.createElement("style");
st.id = "zm-hudv4-css"; st.textContent = STUDIO_CSS;
document.head.appendChild(st);
}
const card = $("hud-studio-card");
if (!card || card.dataset.mounted === "1") return;
card.dataset.mounted = "1";
previewSig = "";
const hk = state.hotkeys || {};
const row = (label, inner) => '<div class="opt-row" style="flex-wrap:wrap;"><span class="sec-sub">' + label + '</span>' + inner + '</div>';
const grp = (inner) => '<div class="fx-r">' + inner + '</div>';
card.innerHTML =
'<div class="fx-sb"><span class="sec-title">Performance HUD</span><div class="fx-r" id="ov-profiles-bar" style="gap:4px;"></div></div>' +
'<div class="hud-stage" id="ov-live-preview-mount"></div>' +
'<div class="hud-tabs">' +
'<button type="button" class="hud-tab" id="hud-tab-btn-look" data-onclick="switchHudStudioTab(\'look\')">Preset &amp; Layout</button>' +
'<button type="button" class="hud-tab" id="hud-tab-btn-style" data-onclick="switchHudStudioTab(\'style\')">Colors &amp; Shape</button>' +
'<button type="button" class="hud-tab" id="hud-tab-btn-sensors" data-onclick="switchHudStudioTab(\'sensors\')">Sensors &amp; Hotkeys</button>' +
'</div>' +
'<div class="hud-pane" id="hud-pane-look">' +
row("Preset", segHtml("ov-preset-grp","preset",[["fps_only","FPS Only"],["nvidia_stats","NV Stats"],["minimal","Minimal"],["esports","Esports"],["basic","Basic"],["advanced","Overclock"],["laptop","Laptop"],["custom","Custom"]])) +
row("Skin", segHtml("ov-bg-grp","backdrop",[["nv_strip","NV Strip"],["nv_tiles","NV Tiles"],["grouped","Grouped"],["glass","GeForce"],["card_graph","Pro Graph"],["oled","OLED"],["neon","Neon"],["split","Dual-Deck"]])) +
row("Text Style", grp(segHtml("ov-lblmode-grp","labelMode",[["full","Full Labels"],["short","Compact"],["numbers","Numbers Only"]]) +
'<button type="button" class="btn btn-sm" id="btn-ov-numsonly" data-onclick="applyNvidiaFloatingNumbers()" title="Numbers with no background">Floating Numbers</button>' +
'<button type="button" class="btn btn-sm" data-onclick="applyNvidiaReferenceStrip()" title="One transparent line: FPS | GPU | CPU">NVIDIA Strip</button>')) +
row("Columns &amp; Flow", grp(segHtml("ov-cols-grp","columns",[["0","Auto"],["1","1C"],["2","2C"],["3","3C"],["4","4C"],["5","5C"]]) +
segHtml("ov-layout-grp","layout",[["horizontal","Grid/Bar"],["vertical","Stack"]]))) +
row("Position", segHtml("ov-corner-grp","corner",[["top-left","Top-L"],["top-center","Top-M"],["top-right","Top-R"],["mid-left","Mid-L"],["mid-right","Mid-R"],["bottom-left","Bot-L"],["bottom-center","Bot-M"],["bottom-right","Bot-R"]])) +
'</div>' +
'<div class="hud-pane" id="hud-pane-style">' +
row("Background", '<button type="button" class="btn btn-sm" id="btn-ov-nobg" data-onclick="toggleHudBool(\'noBg\')">Remove Background</button>') +
row("Background Color", grp('<div id="ov-swatches-bg" class="fx-r" style="gap:5px;"></div><input type="color" class="clr-pick" id="ov-bg-picker" data-onchange="setHudBgColor(this.value)" title="Custom background color" />')) +
row("Text Color", grp('<div id="ov-swatches-txt" class="fx-r" style="gap:5px;"></div><input type="color" class="clr-pick" id="ov-txt-picker" data-onchange="setHudTextColor(this.value)" title="Custom text color" />')) +
row("Accent &amp; Border", grp('<div id="ov-swatches-acc" class="fx-r" style="gap:5px;"></div><input type="color" class="clr-pick" id="ov-acc-picker" data-onchange="setHudAccentColor(this.value)" title="Custom accent color" />')) +
row('Corner Roundness (<span id="ov-rad-lbl"></span>)', '<input type="range" id="ov-rad-slider" min="0" max="28" style="width:155px;" data-oninput="onOverlayRadiusSlide(this.value)" data-onchange="commitOverlayConfig()" />') +
row('Size &amp; Background Opacity (<span id="ov-op-lbl"></span>)', grp(segHtml("ov-scale-grp","scale",[["sm","S"],["md","M"],["lg","L"],["xl","XL"]]) +
'<input type="range" id="ov-op-slider" min="0" max="100" style="width:110px;" data-oninput="onOverlayOpacitySlide(this.value)" data-onchange="commitOverlayConfig()" />')) +
'</div>' +
'<div class="hud-pane" id="hud-pane-sensors">' +
'<div class="sec-sub">Desktop FPS counts screen updates, which can differ from a game\'s own FPS. A reading shows -- when your PC does not report it. Ping appears on the HUD itself.</div>' +
'<div id="ov-metrics-cats" class="fx-c" style="gap:6px;max-height:220px;overflow-y:auto;padding-right:2px;"></div>' +
row("Extras", '<div class="fx-r" style="gap:5px;">' +
'<button type="button" class="chip" id="ov-tog-exact" data-onclick="toggleHudBool(\'exactDecimals\')">Exact Decimals</button>' +
'<button type="button" class="chip" id="ov-tog-talert" data-onclick="toggleHudBool(\'tempAlert\')">Heat Warning</button>' +
'<button type="button" class="chip" id="ov-tog-bars" data-onclick="toggleHudBool(\'showBars\')">Load Bars</button>' +
'<button type="button" class="chip" id="ov-tog-graphs" data-onclick="toggleHudBool(\'showGraphs\')">Live Graphs</button>' +
'<button type="button" class="chip" id="ov-tog-toast" data-onclick="toggleHudBool(\'clipToast\')">Clip Message</button>' +
'<button type="button" class="chip" id="ov-tog-safe" data-onclick="toggleHudBool(\'safeTopOffset\')" title="Moves a top HUD below in-game scorebars">Safe Top +42px</button></div>') +
row("Update Speed", segHtml("ov-poll-grp","pollMs",[["600","0.6s"],["1200","1.2s"],["2500","2.5s"]])) +
row("Hotkeys", '<div class="fx-r" style="gap:5px;">' +
'<input type="text" class="inp hk-inp" id="hk-main-inp" value="' + escH(hk.main || "Alt+Shift+Z") + '" title="Show or hide ZM Core" />' +
'<input type="text" class="inp hk-inp" id="hk-ov-inp" value="' + escH(hk.overlay || "Alt+Shift+O") + '" title="Show or hide the HUD" />' +
'<input type="text" class="inp hk-inp" id="hk-clip-inp" value="' + escH(hk.clip || "Alt+Shift+C") + '" title="Save a clip" />' +
'<button type="button" class="btn btn-sm" data-onclick="applyCustomHotkeys()">Save</button></div>') +
'</div>';
syncControls();
}
function showTab(tabId) {
["look","style","sensors"].forEach((t) => {
const b = $("hud-tab-btn-" + t), p = $("hud-pane-" + t);
if (b) b.classList.toggle("active", t === tabId);
if (p) p.classList.toggle("active", t === tabId);
});
}
window.switchHudStudioTab = (tabId) => { state.overlayConfig.studioTab = tabId; saveState(); showTab(tabId); };
function syncTopButtons() {
const oc = state.overlayConfig, btn = $("btn-ov-toggle"), dBtn = $("btn-ov-drag");
if (btn) { btn.classList.toggle("active", Boolean(oc.visible)); btn.textContent = oc.visible ? "HUD: On" : ("Show HUD (" + ((state.hotkeys && state.hotkeys.overlay) || "Alt+Shift+O") + ")"); }
if (dBtn) { dBtn.classList.toggle("active", Boolean(oc.unlocked)); dBtn.textContent = oc.unlocked ? "Lock HUD" : "Move HUD"; }
}
function syncControls() {
const oc = ensureV4State();
syncTopButtons();
const transparent = Boolean(oc.noBg || oc.backdrop === "text_only");
const nobgBtn = $("btn-ov-nobg");
if (nobgBtn) { nobgBtn.classList.toggle("active", transparent); nobgBtn.textContent = transparent ? "Background Removed" : "Remove Background"; }
const numQuick = $("btn-ov-numsonly");
if (numQuick) numQuick.classList.toggle("active", Boolean(oc.labelMode === "numbers" && oc.noBg));
[["ov-preset-grp",oc.preset],["ov-corner-grp",oc.corner],["ov-layout-grp",oc.layout],["ov-bg-grp",oc.backdrop],["ov-scale-grp",oc.scale],["ov-poll-grp",oc.pollMs],["ov-cols-grp",oc.columns],["ov-lblmode-grp",oc.labelMode]].forEach(([gid, val]) => {
const g = $(gid); if (g) Array.from(g.querySelectorAll(".seg-btn")).forEach((b) => b.classList.toggle("active", b.getAttribute("data-val") === String(val)));
});
[["ov-tog-bars",oc.showBars],["ov-tog-graphs",oc.showGraphs],["ov-tog-toast",oc.clipToast],["ov-tog-safe",oc.safeTopOffset],["ov-tog-exact",oc.exactDecimals],["ov-tog-talert",oc.tempAlert]].forEach(([id, v]) => {
const el = $(id); if (el) el.classList.toggle("active", Boolean(v));
});
const setVal = (id, v) => { const el = $(id); if (el) el.value = v; };
const setTxt = (id, v) => { const el = $(id); if (el) el.textContent = v; };
setVal("ov-op-slider", oc.opacity); setTxt("ov-op-lbl", oc.opacity + "%");
setVal("ov-rad-slider", oc.radiusPx); setTxt("ov-rad-lbl", oc.radiusPx + "px");
setVal("ov-bg-picker", oc.bgColor); setVal("ov-txt-picker", oc.textColor); setVal("ov-acc-picker", resolveAccent());
const profBox = $("ov-profiles-bar");
if (profBox) {
profBox.innerHTML = state.hudProfiles.map((p, idx) =>
'<button type="button" class="btn btn-sm" data-onclick="loadHudProfile(' + idx + ')">' + escH(p.name || ("Slot " + (idx + 1))) + '</button>'
).join("") + '<button type="button" class="btn btn-sm" data-onclick="saveCurrentToHudProfile()">Save Slot</button>';
}
const renderSw = (boxId, list, curVal, fnName) => {
const bx = $(boxId); if (!bx) return;
bx.innerHTML = list.map(([val, lbl]) => {
const bg = val === "theme" ? safeHex(state.ui && state.ui.accent, "#76b900") : val;
const act = String(curVal).toLowerCase() === val.toLowerCase() ? " active" : "";
return '<button type="button" class="sw-dot' + act + '" style="background:' + bg + ';" title="' + lbl + '" data-onclick="' + fnName + '(\'' + val + '\')">' + (val === "theme" ? "A" : "") + '</button>';
}).join("");
};
renderSw("ov-swatches-acc", ACCENT_SWATCHES, oc.accentMode, "setHudAccentColor");
renderSw("ov-swatches-bg", BG_SWATCHES, oc.bgColor, "setHudBgColor");
renderSw("ov-swatches-txt", TXT_SWATCHES, oc.textColor, "setHudTextColor");
const catBox = $("ov-metrics-cats");
if (catBox) {
const act = new Set(activeMetricList(oc));
const small = 'class="btn btn-sm" style="height:19px;font-size:9.5px;padding:0 6px;"';
catBox.innerHTML = METRIC_GROUPS.map((grp) => {
const chips = grp.items.map(([id, lbl]) => {
const on = act.has(id);
return '<button type="button" class="chip' + (on ? " active" : "") + '" data-onclick="toggleHudMetric(\'' + id + '\')">' + (on ? "&#10003; " : "+ ") + escH(lbl) + '</button>';
}).join("");
return '<div class="mcat-box"><div class="mcat-hdr"><span style="color:' + grp.color + ';">' + escH(grp.title) + '</span>' +
'<div class="fx-r" style="gap:4px;"><button type="button" ' + small + ' data-onclick="setHudGroupAll(\'' + grp.key + '\',true)">All</button>' +
'<button type="button" ' + small + ' data-onclick="setHudGroupAll(\'' + grp.key + '\',false)">None</button></div></div>' +
'<div class="fx-r" style="gap:5px;">' + chips + '</div></div>';
}).join("");
}
showTab(oc.studioTab);
renderPreview(true);
}
async function pushHudToRust() {
if (!window.isRustEngine() || window.__ZM_RESTORING_BACKUP__) return true;
const oc = ensureV4State();
pendingPushes++;
try {
const res = await tryRust("sync_perf_overlay", {
visible: Boolean(oc.visible), unlocked: Boolean(oc.unlocked), preset: oc.preset, layout: oc.layout,
backdrop: oc.backdrop, accent: resolveAccent(), scale: oc.scale, metrics: activeMetricList(oc).join(","),
showGraphs: Boolean(oc.showGraphs), showBars: Boolean(oc.showBars), clipToast: Boolean(oc.clipToast),
safeTopOffset: Boolean(oc.safeTopOffset), pollMs: Math.max(500, Math.round(numOr(oc.pollMs, 1200))),
columns: Math.max(0, Math.round(numOr(oc.columns, 0))), labelMode: oc.labelMode,
exactDecimals: Boolean(oc.exactDecimals), tempAlert: Boolean(oc.tempAlert), noBg: Boolean(oc.noBg),
bgColor: oc.bgColor, textColor: oc.textColor, radiusPx: Math.max(0, Math.round(numOr(oc.radiusPx, 16))),
opacity: Math.max(0, Math.min(100, Math.round(numOr(oc.opacity, 92)))), corner: oc.corner,
customX: Math.round(numOr(oc.customX, -1)), customY: Math.round(numOr(oc.customY, -1))
});
if (!res.ok) noteStatus("The HUD could not be updated: " + res.error);
return res.ok;
} finally {
pendingPushes--;
lastPushAt = Date.now();
}
}
window.commitOverlayConfig = async () => {
ensureV4State();
saveState();
mountCard();
syncControls();
return pushHudToRust();
};
window.togglePerfOverlayUi = () => {
const oc = ensureV4State();
oc.visible = !oc.visible;
if (!oc.visible) oc.unlocked = false;
return window.commitOverlayConfig();
};
window.toggleHudUnlockDrag = async () => {
const oc = ensureV4State(), next = !oc.unlocked;
oc.visible = true; oc.unlocked = next;
if (!(await window.commitOverlayConfig())) return;
if (window.isRustEngine()) {
const res = await tryRust("control_overlay_drag", { action: next ? "unlock" : "lock" });
if (!res.ok) { noteStatus("The HUD could not be " + (next ? "unlocked" : "locked") + ": " + res.error); return; }
}
noteStatus(next ? "Drag the HUD where you want it, then click Lock on it." : "HUD locked. Clicks pass through it.");
};
window.setHudOpt = (k, v) => {
const oc = ensureV4State();
if (k === "pollMs") v = Number(v) || 1200;
if (k === "columns") v = Number(v) || 0;
if (k === "corner") { oc.unlocked = false; oc.customX = -1; oc.customY = -1; }
oc[k] = v;
window.commitOverlayConfig();
};
window.toggleHudBool = (k) => { const oc = ensureV4State(); oc[k] = !oc[k]; window.commitOverlayConfig(); };
window.applyNvidiaFloatingNumbers = () => {
const oc = ensureV4State();
oc.noBg = true;
oc.labelMode = "numbers";
if (oc.columns === 2) oc.columns = 4;
window.commitOverlayConfig();
noteStatus("HUD set to numbers with no background.");
};
// The NVIDIA Strip button called this function, but it did not exist, so the button did nothing.
window.applyNvidiaReferenceStrip = () => {
const oc = ensureV4State();
Object.assign(oc, { preset: "nvidia_stats", backdrop: "nv_strip", layout: "horizontal", labelMode: "full", noBg: true });
window.commitOverlayConfig();
noteStatus("HUD set to a single transparent line.");
};
window.setHudAccentColor = (v) => { ensureV4State().accentMode = v === "theme" ? "theme" : safeHex(v, "theme"); window.commitOverlayConfig(); };
window.setHudBgColor = (v) => { const oc = ensureV4State(); oc.bgColor = safeHex(v, oc.bgColor); oc.noBg = false; window.commitOverlayConfig(); };
window.setHudTextColor = (v) => { const oc = ensureV4State(); oc.textColor = safeHex(v, oc.textColor); window.commitOverlayConfig(); };
window.onOverlayOpacitySlide = (v) => {
state.overlayConfig.opacity = numOr(v, 92);
if ($("ov-op-lbl")) $("ov-op-lbl").textContent = state.overlayConfig.opacity + "%";
renderPreview(true);
};
window.onOverlayRadiusSlide = (v) => {
state.overlayConfig.radiusPx = numOr(v, 16);
if ($("ov-rad-lbl")) $("ov-rad-lbl").textContent = state.overlayConfig.radiusPx + "px";
renderPreview(true);
};
function useCustomMetrics(set) {
if (!set.size) set.add("fps");
state.overlayConfig.preset = "custom";
state.overlayConfig.metrics = Array.from(set).join(",");
window.commitOverlayConfig();
}
window.toggleHudMetric = (mid) => {
const s = new Set(activeMetricList(ensureV4State()));
if (s.has(mid)) s.delete(mid); else s.add(mid);
useCustomMetrics(s);
};
window.setHudGroupAll = (grpKey, enable) => {
const grp = METRIC_GROUPS.find((g) => g.key === grpKey); if (!grp) return;
const s = new Set(activeMetricList(ensureV4State()));
grp.items.forEach(([id]) => { if (enable) s.add(id); else s.delete(id); });
useCustomMetrics(s);
};
const PROFILE_KEYS = ["preset","backdrop","layout","columns","labelMode","exactDecimals","tempAlert","noBg","bgColor","textColor","radiusPx","showGraphs","showBars","scale","opacity","metrics","accentMode"];
window.loadHudProfile = (idx) => {
const p = state.hudProfiles && state.hudProfiles[idx]; if (!p) return;
const oc = ensureV4State();
PROFILE_KEYS.forEach((k) => { if (p[k] != null) oc[k] = p[k]; });
window.commitOverlayConfig();
noteStatus("Loaded HUD design: " + (p.name || ("Slot " + (idx + 1))));
};
window.saveCurrentToHudProfile = () => {
const slotStr = prompt("Save this HUD design into slot 1, 2 or 3:", "1");
if (!slotStr) return;
const idx = Math.max(0, Math.min(2, (parseInt(slotStr, 10) || 1) - 1));
const oc = ensureV4State();
const curName = (state.hudProfiles[idx] && state.hudProfiles[idx].name) || ("Slot " + (idx + 1));
const nm = (prompt("Name for this design:", curName) || curName).slice(0, 16);
const saved = { v4: 1, name: nm };
PROFILE_KEYS.forEach((k) => { saved[k] = oc[k]; });
saved.metrics = activeMetricList(oc).join(",");
state.hudProfiles[idx] = saved;
saveState(); syncControls();
noteStatus("Saved HUD design: " + nm);
};
window.onOverlayHotkeySynced = (vis) => {
const oc = ensureV4State();
oc.visible = Boolean(vis);
if (!vis) oc.unlocked = false;
saveState(); syncTopButtons();
};
window.onOverlayFreePosSaved = (x, y) => {
Object.assign(ensureV4State(), { corner: "free", customX: x, customY: y });
saveState(); syncControls();
};
window.onOverlayLockSynced = (unlocked, x, y) => {
const oc = ensureV4State();
oc.visible = true;
oc.unlocked = Boolean(unlocked);
if (typeof x === "number" && x >= 0) Object.assign(oc, { corner: "free", customX: x, customY: y });
saveState(); syncControls();
if (!unlocked) noteStatus("HUD position saved and locked.");
};
window.__HUD_V4__ = {
onTick: () => { mountCard(); renderPreview(false); },
syncVis: () => { mountCard(); syncTopButtons(); renderPreview(false); },
// True while a change is on its way, so an older reading cannot undo it
isSettling: () => pendingPushes > 0 || Date.now() - lastPushAt < 1500
};
if (window.ZM && typeof ZM.on === "function") {
ZM.on("applyUi", () => {
if (!$("hud-studio-card")) return;
mountCard(); syncControls();
clearTimeout(applyUiTimer);
applyUiTimer = setTimeout(pushHudToRust, 250);
});
}
function bootHud() {
if (window.__ZM_RESTORING_BACKUP__) return;
ensureV4State().unlocked = false;
mountCard();
// FIX #178: send the saved style even when the HUD is hidden, so the hotkey opens your design
setTimeout(pushHudToRust, 480);
}
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bootHud);
else bootHud();
})();