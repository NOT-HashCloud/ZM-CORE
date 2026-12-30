// ZM Core v3.0 -- oem_pizza.js (Device power modes)
// Phase 1-2 fixes kept: #183 #184 #187 #58 #185 #186 #188 #190 #192 #63
// Phase 7:
//   #111/#189 window.ZMPower is the only way the app changes power modes (the old call is gone)
//   #191 previews are never saved and can never change the hardware
//   #150 no inline onclick handlers: buttons carry data-hp actions
(function () {
"use strict";

const LEGACY_STORAGE_KEYS = ["zm_auth_cols_v3_7"];
const VIEWS = [
  ["auto", "This laptop"],
  ["asus_tuf", "Preview: ASUS TUF"],
  ["lenovo", "Preview: Lenovo Legion"],
  ["windows_pc", "Preview: other PCs"]
];
const REFRESH_AFTER_MS = 20000;

const CSS_OEM_PIZZA = [
  ".oem-card { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:var(--radius); padding:12px 14px; display:flex; flex-direction:column; gap:9px; margin-bottom:var(--pad); }",
  ".oem-top { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:8px; }",
  ".oem-badge { display:inline-flex; align-items:center; gap:6px; padding:3px 10px; border-radius:99px; font-size:11px; font-weight:800; background:rgba(var(--accent-rgb),0.15); border:1px solid rgba(var(--accent-rgb),0.45); color:var(--accent); }",
  ".oem-modes { display:flex; flex-wrap:wrap; gap:6px; }",
  ".oem-btn { background:rgba(255,255,255,0.035); border:1.5px solid var(--line); color:var(--ink-soft); border-radius:calc(var(--radius)*0.8); padding:7px 13px; font-size:12px; font-weight:700; cursor:pointer; display:inline-flex; align-items:center; gap:7px; transition:border-color 0.14s ease, color 0.14s ease; }",
  ".oem-btn:hover:not([disabled]) { color:var(--ink); border-color:rgba(255,255,255,0.28); }",
  ".oem-btn.active { color:#fff; background:rgba(255,255,255,0.08); border-color:var(--m-clr,var(--accent)); box-shadow:inset 0 0 0 1px var(--m-clr,var(--accent)); }",
  ".oem-btn[disabled] { opacity:0.55; cursor:not-allowed; }",
  ".oem-dot { width:8px; height:8px; border-radius:50%; background:var(--m-clr,var(--accent)); display:inline-block; }",
  ".oem-note { font-size:11px; color:var(--warn); }",
].join("\n");

const $ = (id) => document.getElementById(id);
const escH = (s) => String(s == null ? "" : s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/\x22/g, "&quot;").replace(/\x27/g, "&#39;");
const safeColor = (c) => /^#[0-9a-fA-F]{6}$/.test(String(c || "")) ? String(c) : "#76b900";
const noteStatus = (m) => { if (typeof window.setStatus === "function") window.setStatus(m); };
const tryRust = async (cmd, args) => {
  const r = await window.rustTry(cmd, args);
  if (r && r.ok) return { ok: true, value: r.value, error: "" };
  const e = r && r.error;
  return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};

let device = null;        // this laptop's real profile
let preview = null;       // another laptop's profile, for looking only
let previewVendor = "auto";
let switchingModeId = "";
let detecting = false;
let lastDetectAt = 0;
function ensureCss() {
  if ($("zm-oem-pizza-css")) return;
  const st = document.createElement("style");
  st.id = "zm-oem-pizza-css";
  st.textContent = CSS_OEM_PIZZA;
  document.head.appendChild(st);
}

// FIX #183/#190/#191: remove leftovers from old versions once
function dropLegacyStorage() {
  LEGACY_STORAGE_KEYS.forEach((k) => { try { localStorage.removeItem(k); } catch (e) {} });
  if (!state || !state.ui) return;
  let changed = false;
  if ("lastOemMode" in state.ui) { delete state.ui.lastOemMode; changed = true; }
  if (state.ui.oemOverride && state.ui.oemOverride !== "auto") { state.ui.oemOverride = "auto"; changed = true; }
  if (changed) saveState();
}

// ======================= DEVICE POWER MODES =======================
function isKeep(v) {
  return ["", "none", "keep", "keep current", "unchanged", "off", "no change"].includes(String(v == null ? "" : v).trim().toLowerCase().replace(/_/g, " "));
}
// "asus_turbo", "lenovo-silent" and "ROG Turbo" from older versions become "turbo", "silent", "turbo"
function normToken(raw) {
  return String(raw == null ? "" : raw).trim().toLowerCase().replace(/[_-]+/g, " ").replace(/^(asus|rog|armoury|lenovo|legion)\s+/, "").trim();
}
// Finds this laptop's closest real mode for a saved mode name.
function resolveMode(raw) {
  if (!device || isKeep(raw)) return null;
  const modes = device.modes, v = normToken(raw);
  const byId = (...ids) => { for (const id of ids) { const m = modes.find((x) => x.id === id); if (m) return m; } return null; };
  const exact = modes.find((m) => m.id.toLowerCase() === v || m.label.toLowerCase() === v);
  if (exact) return exact;
  if (["balanced", "balance", "normal", "default", "recommended", "windows"].includes(v)) return byId("balance");
  if (["silent", "quiet", "cool", "eco", "saver", "power saver", "powersaver", "battery", "super battery"].includes(v)) return byId("silent", "quiet");
  if (["turbo", "turbo max", "ultimate", "extreme", "overdrive", "g mode", "gmode"].includes(v)) return byId("turbo", "performance");
  if (["performance", "high", "high performance", "high perf", "gaming"].includes(v)) return byId("performance", "balance");
  return null;
}

async function applyMode(raw) {
  if (!window.isRustEngine()) return { ok: false, message: "ZM Core is not connected." };
  if (!device) return { ok: false, message: "Power modes are still loading." };
  if (switchingModeId) return { ok: false, message: "A mode change is already in progress." };
  const opt = resolveMode(raw);
  if (!opt) return { ok: false, message: "This PC has no matching mode." };
  switchingModeId = opt.id;
  renderPowerCards();
  const r = await tryRust("apply_oem_power_mode", { modeId: opt.id });
  switchingModeId = "";
  lastDetectAt = Date.now();
  if (r.ok) device.active_mode = opt.id;
  renderPowerCards();
  return { ok: r.ok, label: opt.label, message: r.ok ? String(r.value || (opt.label + " is on.")) : r.error };
}

// FIX #111: the one shared entry point for every part of the app
window.ZMPower = {
  ready: () => Boolean(device),
  modes: () => device ? device.modes.slice() : [],
  resolve: resolveMode,
  isKeep: isKeep,
  apply: applyMode
};
async function switchFromUi(modeId) {
  noteStatus("Changing the power mode...");
  const r = await applyMode(modeId);
  noteStatus(r.ok ? r.message : ("Power mode not changed: " + r.message));
  return r;
}
window.switchOemDeviceMode = switchFromUi;
window.applyLaptopMode = switchFromUi;

function buildPowerCardHtml() {
  const p = preview || device, looking = Boolean(preview);
  const active = looking ? null : p.modes.find((m) => m.id === p.active_mode);
  const locked = looking || Boolean(switchingModeId);
  const btns = p.modes.map((m) =>
    '<button type="button" class="oem-btn' + (active && active.id === m.id ? " active" : "") + '"' + (locked ? " disabled" : "") +
    ' style="--m-clr:' + safeColor(m.color) + ';" title="' + escH(m.desc) + '" data-oem-mode="' + escH(m.id) + '">' +
    '<span class="oem-dot"></span><span>' + escH(m.label) + (switchingModeId === m.id ? " (changing...)" : "") + '</span></button>'
  ).join("");
  const opts = VIEWS.map(([val, lbl]) => '<option value="' + val + '"' + (previewVendor === val ? " selected" : "") + '>' + escH(lbl) + '</option>').join("");
  let note;
  if (looking) note = '<div class="oem-note">This is only a preview. Choose "This laptop" to change modes.</div>';
  else if (active) note = '<div class="sec-sub" style="font-size:11px;"><b style="color:' + safeColor(active.color) + ';">' + escH(active.label) + '</b> is on. ' + escH(active.desc) + '.</div>';
  else note = '<div class="sec-sub" style="font-size:11px;">The current mode is not known yet. Choose one to set it.</div>';
  return '<div class="oem-top">' +
      '<div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">' +
        '<span class="sec-title">Power Mode</span><span class="oem-badge">' + escH(p.software_name) + '</span>' +
        '<span class="sec-sub" style="font-size:11px;">' + escH(looking ? "" : p.hardware_model) + '</span>' +
      '</div>' +
      '<select class="sel" data-oem-view="1" style="padding:3px 8px;font-size:11px;max-width:200px;" title="See which modes another laptop would show">' + opts + '</select>' +
    '</div>' +
    '<div class="oem-modes">' + btns + '</div>' + note;
}

function renderPowerCards() {
  if (!device) return;
  ensureCss();
  ["page-home", "page-games"].forEach((pid) => {
    const page = $(pid); if (!page) return;
    const boxId = "zm-oem-switcher-" + pid;
    let box = $(boxId);
    if (!box) {
      box = document.createElement("div");
      box.id = boxId;
      box.className = "oem-card";
      page.insertBefore(box, page.firstElementChild);
      box.addEventListener("click", (ev) => {
        const b = ev.target.closest("[data-oem-mode]");
        if (b && !b.disabled) switchFromUi(b.dataset.oemMode);
      });
      box.addEventListener("change", (ev) => {
        if (ev.target && ev.target.matches("select[data-oem-view]")) changeView(ev.target.value);
      });
    }
    box.innerHTML = buildPowerCardHtml();
  });
}

async function refreshDevice() {
  if (!window.isRustEngine() || detecting || switchingModeId) return;
  detecting = true;
  try {
    const first = !device;
    const r = await tryRust("detect_oem_device_profile", { overrideVendor: "auto" });
    lastDetectAt = Date.now();
    if (!r.ok || !r.value || !Array.isArray(r.value.modes) || !r.value.modes.length) {
      if (first) noteStatus("Power modes could not be loaded: " + (r.error || "no modes were reported."));
      return;
    }
    if (switchingModeId) return;
    const same = JSON.stringify(device) === JSON.stringify(r.value);
    device = r.value;
    if (!same) renderPowerCards();
    if (first && window.ZM) ZM.emit("powerProfile");
  } finally { detecting = false; }
}
// Picks up changes made outside ZM Core, such as Fn+Q on a Legion.
function refreshIfOld() {
  if (device && !document.hidden && Date.now() - lastDetectAt > REFRESH_AFTER_MS) refreshDevice();
}

// ASUS modes are quick to read, so follow changes made in Armoury Crate, MyASUS or Creator Hub.
setInterval(() => {
  const onPage = state && (state.activePage === "home" || state.activePage === "games");
  if (device && String(device.vendor_id).startsWith("asus") && onPage && !preview && !document.hidden) refreshDevice();
}, 5000);

async function changeView(vendor) {
  previewVendor = VIEWS.some((v) => v[0] === vendor) ? vendor : "auto";
  preview = null;
  if (previewVendor !== "auto") {
    const wanted = previewVendor;
    const r = await tryRust("detect_oem_device_profile", { overrideVendor: wanted });
    if (previewVendor !== wanted) return;
    if (r.ok && r.value && Array.isArray(r.value.modes)) preview = r.value;
    else { previewVendor = "auto"; noteStatus("The preview could not be loaded: " + r.error); }
  }
  renderPowerCards();
}

// ======================= HOOKS & BOOT =======================
if (window.ZM && typeof ZM.on === "function") {
  ZM.on("renderAll", renderPowerCards);
  ZM.on("pageChange", (pid) => { if (pid === "home" || pid === "games") { renderPowerCards(); refreshIfOld(); } });
  ZM.on("cmdItems", () => !device ? [] : device.modes.map((m) => ({
    title: "Power mode: " + m.label, tag: "Power", run: () => switchFromUi(m.id)
  })));
}
window.addEventListener("focus", () => {
  if (state && (state.activePage === "home" || state.activePage === "games")) refreshIfOld();
});

async function bootOemAndPizza() {
  if (window.__ZM_RESTORING_BACKUP__) return;
  ensureCss();
  dropLegacyStorage();
  await refreshDevice();
}

if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bootOemAndPizza);
else bootOemAndPizza();
})();