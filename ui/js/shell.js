// ZM Core v3.1 -- shell.js (event bus, tabs, clock and greeting, dialogs, Home widgets)
// Earlier fixes kept: #149 #145 #147 #177 #143 #157 #185 #176 #150 #168 #174
// FIX #198: editable Gacha Pity Counter (custom max pity cap + quick presets 60/70/80/90/120,
//           direct editable current pull count, -1/+1/+10/reset, inline banner rename, focus-safe updates)
window.ZM = {
  hooks: {},
  on(evt, fn) {
    if (typeof fn !== "function") return;
    (this.hooks[evt] = this.hooks[evt] || []).push(fn);
  },
  emit(evt, ...args) {
    (this.hooks[evt] || []).slice().forEach((fn) => {
      try { fn(...args); } catch (e) { console.warn("[ZM Hook]", evt, e); }
    });
  }
};

// ================= SHARED HELPERS =================
window.esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
window.hexToRgb = (hex) => {
  const h = String(hex || "#76b900").replace("#", "");
  const n = parseInt(h.length === 3 ? h.split("").map((x) => x + x).join("") : h, 16);
  return isNaN(n) ? "118, 185, 0" : `${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}`;
};
window.badgeFromName = (nm) => {
  const w = String(nm || "").trim().split(/\s+/).filter(Boolean);
  if (!w.length) return "ZM";
  return (w.length > 1 ? Array.from(w[0])[0] + Array.from(w[1])[0] : Array.from(w[0]).slice(0, 2).join("")).toUpperCase();
};
window.cleanUrl = (u) => {
  const v = String(u || "").trim();
  if (!v) return "https://www.google.com";
  if (/^https?:\/\//i.test(v)) return v;
  if (v.includes(".") && !v.includes(" ")) return "https://" + v;
  return "https://duckduckgo.com/?q=" + encodeURIComponent(v);
};
window.setStatus = (msg) => {
  const el = document.getElementById("status-txt");
  if (el) el.textContent = msg;
};
// FIX #168: today's date on this PC as YYYY-MM-DD
window.localIsoDate = (d) => {
  const t = d || new Date();
  return `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, "0")}-${String(t.getDate()).padStart(2, "0")}`;
};
// FIX #155: the first click asks, the second click within 3 seconds does it
window.zmConfirmClick = (btn, askText) => {
  if (btn.dataset.armed === "1") return true;
  const old = btn.innerHTML;
  btn.dataset.armed = "1";
  btn.textContent = askText;
  setTimeout(() => { if (btn.isConnected) { btn.dataset.armed = ""; btn.innerHTML = old; } }, 3000);
  return false;
};

// ================= CLOCK & GREETING =================
window.computeGreetingForHour = function (hr) {
  if (hr >= 5 && hr < 12) return "Good morning";
  if (hr >= 12 && hr < 17) return "Good afternoon";
  if (hr >= 17 && hr < 22) return "Good evening";
  return "Late night session";
};
window.refreshTimeGreeting = function () {
  const now = new Date(), hr = now.getHours(), min = now.getMinutes();
  const custom = String(state.ui.customGreeting || "").trim();
  const full = `${custom || computeGreetingForHour(hr)}, ${state.ui.userName || "Player"}`;
  const clock = `${hr % 12 === 0 ? 12 : hr % 12}:${String(min).padStart(2, "0")} ${hr >= 12 ? "PM" : "AM"}`;
  [["home-greeting", full], ["banner-greeting", full], ["live-clock-txt", clock]].forEach(([id, txt]) => {
    const el = document.getElementById(id);
    if (el && el.textContent !== txt) el.textContent = txt;
  });
  ZM.emit("clockTick", localIsoDate(now), hr, min);
};

// ================= WINDOW BUTTON STATE (FIX #147/#177) =================
window.syncWindowButtons = function () {
  const mini = document.getElementById("btn-mini-win");
  if (mini) mini.classList.toggle("active", Boolean(state.ui.miniMode));
  const pin = document.getElementById("btn-pin-top");
  if (pin) pin.classList.toggle("active", Boolean(state.ui.pinnedTop));
};

// ================= LAYOUT =================
// Colors, corners, spacing and text size are applied by customize_vault.js on the "applyUi" event.
window.applyUi = function () {
  const u = state.ui;
  const root = document.documentElement.style;
  root.setProperty("--photo-dim", (Math.max(0, Math.min(100, Number(u.photoDim) || 0)) / 100).toFixed(2));
  root.setProperty("--glass-blur", Math.max(0, Math.min(30, Number(u.blur) || 0)) + "px");
  const fonts = {
    sans: '"Segoe UI Variable", "Segoe UI", "Inter", system-ui, sans-serif',
    tech: '"Bahnschrift", "Segoe UI Semibold", system-ui, sans-serif',
    mono: '"Cascadia Mono", "JetBrains Mono", "Consolas", monospace'
  };
  root.setProperty("--font-ui", fonts[u.fontFamily] || fonts.sans);
  const rail = { compact: 192, normal: 204, spacious: 218, relaxed: 218 }[u.density] || 204;
  root.setProperty("--rail-w", rail + "px");

  document.body.classList.toggle("card-solid", u.cardStyle === "solid");
  document.body.classList.toggle("card-oled", u.cardStyle === "oled");
  document.body.classList.toggle("card-outline", u.cardStyle === "outline");
  document.body.classList.toggle("nav-mini", u.navMode === "mini");
  document.body.classList.toggle("nav-right", u.navMode === "right");
  document.body.classList.toggle("nav-top", u.navMode === "top");

  const photo = state.photos.find((p) => p.id === u.activePhotoId);
  const photoUrl = photo && /^data:image\/[a-z+.-]+;base64,[A-Za-z0-9+/=]+$/i.test(String(photo.data || "")) ? `url("${photo.data}")` : "";
  const bgEl = document.getElementById("bg-photo"), bannerEl = document.getElementById("hero-banner");
  const full = Boolean(photoUrl && u.photoMode === "full"), banner = Boolean(photoUrl && u.photoMode === "banner");
  document.body.classList.toggle("photo-banner", banner);
  if (bgEl) { bgEl.style.backgroundImage = full ? photoUrl : "none"; bgEl.style.opacity = full ? "1" : "0"; }
  if (bannerEl) bannerEl.style.backgroundImage = banner ? photoUrl : "none";

  const badgeEl = document.getElementById("ui-badge");
  if (badgeEl) badgeEl.textContent = u.badge || "ZM CORE";

  const navBox = document.getElementById("nav-tabs-box");
  if (navBox && Array.isArray(u.tabOrder)) {
    u.tabOrder.forEach((tid) => {
      const b = Array.from(navBox.querySelectorAll(".nav-btn[data-page]")).find((x) => x.dataset.page === tid);
      if (b) navBox.appendChild(b);
    });
  }
  const hidden = new Set(u.hiddenTabs || []);
  document.querySelectorAll(".nav-btn[data-page]").forEach((btn) => {
    const pid = btn.dataset.page;
    btn.style.display = (pid !== "home" && pid !== "customize" && hidden.has(pid)) ? "none" : "";
  });

  const show = (id, on) => { const el = document.getElementById(id); if (el) el.style.display = on ? "" : "none"; };
  show("widget-notes", u.showNotes);
  show("widget-gacha", u.showGacha);
  show("home-widgets-row", u.showNotes || u.showGacha);

  syncWindowButtons();
  refreshTimeGreeting();
  ZM.emit("applyUi");
};

window.renderAll = function () {
  const railPins = document.getElementById("rail-pins");
  if (railPins) {
    railPins.innerHTML = state.sites.filter((s) => s.pinned).map((s) =>
      `<button type="button" class="nav-btn" data-shell="openSite" data-id="${esc(s.id)}" title="${esc(s.name)}">` +
      `<span class="site-badge">${esc(badgeFromName(s.name))}</span>` +
      `<span class="nav-text" dir="auto" style="overflow:hidden;text-overflow:ellipsis;">${esc(s.name)}</span></button>`
    ).join("");
  }
  renderGachaWidget();
  ZM.emit("renderAll");
};

// ================= TABS & DIALOGS =================
window.anyModalOpen = () => Boolean(document.querySelector(".modal-bg.open"));
window.openModalEl = function (id) {
  ZM.emit("modalOpen", id);
  const el = document.getElementById(id);
  if (el) el.classList.add("open");
  document.body.classList.add("modal-open");
};
window.closeModal = function (id) {
  const el = document.getElementById(id);
  if (el) el.classList.remove("open");
  const open = anyModalOpen();
  document.body.classList.toggle("modal-open", open);
  ZM.emit("modalClose", id, open);
};
window.goPage = function (pageId) {
  // Unknown or removed pages fall back to Home instead of a blank screen.
  if (!pageId || !document.getElementById("page-" + pageId)) pageId = "home";
  state.activePage = pageId;
  saveState();
  document.querySelectorAll(".nav-btn[data-page]").forEach((b) => b.classList.toggle("active", b.dataset.page === pageId));
  document.querySelectorAll(".page").forEach((p) => p.classList.toggle("active", p.id === "page-" + pageId));
  ZM.emit("pageChange", pageId);
};
window.toggleIconRail = function () {
  state.ui.navMode = state.ui.navMode === "mini" ? "left" : "mini";
  saveState(); applyUi();
};
window.__zmSyncMiniFromRust = function (mini) {
  const next = Boolean(mini);
  state.ui.miniMode = next;
  state.ui.navMode = next ? "mini" : "left";
  saveState(); applyUi();
};
window.toggleMiniWindow = async function () {
  const next = !state.ui.miniMode;
  const r = window.isRustEngine() ? await rustTry("set_compact_window", { mini: next }) : { ok: true };
  if (!r.ok) { setStatus("The window size could not be changed: " + r.error); return; }
  window.__zmSyncMiniFromRust(next);
};

// ================= KEYBOARD SHORTCUTS CHANGER (FIX #318 & #319) =================
(function () {
  const DEFS = [
    { key: "main", label: "Show / Hide ZM Core", shortLabel: "Window", desc: "Brings ZM Core to the front or hides it to the system tray from anywhere.", scope: "Global", def: "Alt+Shift+Z" },
    { key: "sidePanel", label: "Side Panel Mode", shortLabel: "Side Panel", desc: "Switches between the narrow 440px side panel and full window from anywhere.", scope: "Global", def: "Alt+Shift+P" },
    { key: "overlay", label: "Show / Hide Performance HUD", shortLabel: "HUD", desc: "Shows or hides the in-game FPS, temperature and ping overlay.", scope: "Global", def: "Alt+Shift+O" },
    { key: "clip", label: "Save Instant Clip", shortLabel: "Clip", desc: "Saves a highlight clip immediately while playing.", scope: "Global", def: "Alt+Shift+C" },
    { key: "quickJump", label: "Quick Jump Search", shortLabel: "Jump", desc: "Opens the search box for tabs, games, websites and actions inside ZM Core.", scope: "In App", def: "Ctrl+K" }
  ];
  const CODE_MAP = {
    Space: "Space", Tab: "Tab", Backspace: "Backspace", Insert: "Insert", Delete: "Delete",
    Home: "Home", End: "End", PageUp: "PageUp", PageDown: "PageDown",
    ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right",
    Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backslash: "\\",
    Semicolon: ";", Quote: "\x27", Backquote: "\x60", Comma: ",", Period: ".", Slash: "/"
  };
  const BLOCKED_CHORDS = new Set([
    "alt+f4", "alt+tab", "ctrl+alt+delete", "ctrl+c", "ctrl+v", "ctrl+x", "ctrl+a",
    "ctrl+z", "ctrl+y", "ctrl+r", "ctrl+shift+r", "f5", "ctrl+t", "ctrl+n",
    "ctrl+=", "ctrl++", "ctrl+-", "ctrl+0"
  ]);
  const NVIDIA_CHORDS = new Set(["alt+z", "alt+r", "alt+f10"]);

  let recKey = "";
  let busy = false;
  let msgText = "";
  let msgErr = false;
  let bootSynced = false;

  function ensureCss() {
    if (document.getElementById("zm-hotkeys-css")) return;
    const st = document.createElement("style");
    st.id = "zm-hotkeys-css";
    st.textContent = [
      ".zm-hk-row { display:flex; align-items:center; justify-content:space-between; gap:10px; flex-wrap:wrap; padding:8px 0; border-top:1px solid var(--line); }",
      ".zm-hk-meta { flex:1 1 190px; min-width:0; }",
      ".zm-hk-title { display:flex; align-items:center; gap:6px; flex-wrap:wrap; font-size:12.5px; font-weight:600; color:var(--ink); }",
      ".zm-hk-scope { font-size:10px; padding:1px 6px; border-radius:99px; border:1px solid var(--line); color:var(--ink-soft); font-family:var(--font-mono); }",
      ".zm-hk-ctrls { display:flex; align-items:center; gap:6px; flex-wrap:wrap; flex-shrink:0; }",
      ".zm-hk-btn { font-family:var(--font-mono); font-weight:700; min-width:118px; justify-content:center; }",
      ".zm-hk-btn.recording { border-color:var(--accent) !important; background:rgba(var(--accent-rgb), 0.18) !important; color:var(--ink) !important; box-shadow:0 0 0 2px rgba(var(--accent-rgb), 0.25); }",
      ".zm-hk-msg { font-size:11.5px; padding:6px 9px; border-radius:calc(var(--radius) * 0.65); border:1px solid var(--line); background:rgba(255,255,255,0.03); }",
      ".zm-hk-msg.err { border-color:rgba(244,63,94,0.55); color:#fda4af; background:rgba(244,63,94,0.09); }",
      ".zm-hk-msg.ok { border-color:rgba(var(--accent-rgb),0.55); color:var(--ink); background:rgba(var(--accent-rgb),0.09); }"
    ].join("\\n");
    document.head.appendChild(st);
  }

  function normCmp(s) {
    return String(s || "").toLowerCase().replace(/\\s+/g, "");
  }

  function getHotkeys() {
    if (!state.hotkeys || typeof state.hotkeys !== "object") state.hotkeys = {};
    const out = {};
    DEFS.forEach((d) => {
      const v = typeof state.hotkeys[d.key] === "string" ? state.hotkeys[d.key].trim() : "";
      out[d.key] = v || d.def;
      state.hotkeys[d.key] = out[d.key];
    });
    return out;
  }

  function isModifierOnly(e) {
    return e.key === "Control" || e.key === "Shift" || e.key === "Alt" || e.key === "Meta";
  }

  function mainKeyFromEvent(e) {
    if (!e || isModifierOnly(e)) return "";
    const code = String(e.code || "");
    let m = /^Key([A-Z])$/.exec(code);
    if (m) return m[1];
    m = /^Digit([0-9])$/.exec(code);
    if (m) return m[1];
    m = /^F([1-9]|1[0-9]|2[0-4])$/i.exec(code) || /^F([1-9]|1[0-9]|2[0-4])$/i.exec(String(e.key || ""));
    if (m) return "F" + m[1];
    if (CODE_MAP[code]) return CODE_MAP[code];
    const k = String(e.key || "");
    if (k === " ") return "Space";
    if (k.length === 1 && /^[a-z0-9]$/i.test(k)) return k.toUpperCase();
    return "";
  }

  function modifierPrefix(e) {
    const parts = [];
    if (e.ctrlKey || e.metaKey) parts.push("Ctrl");
    if (e.altKey) parts.push("Alt");
    if (e.shiftKey) parts.push("Shift");
    return parts;
  }

  function matchesEvent(e, shortcutStr) {
    const raw = String(shortcutStr || "").trim();
    if (!raw) return false;
    const tokens = raw.split("+").map((t) => t.trim()).filter(Boolean);
    if (!tokens.length) return false;
    let wCtrl = false, wAlt = false, wShift = false, main = "";
    tokens.forEach((t) => {
      const low = t.toLowerCase();
      if (low === "ctrl" || low === "control" || low === "cmd" || low === "command" || low === "super") wCtrl = true;
      else if (low === "alt" || low === "option") wAlt = true;
      else if (low === "shift") wShift = true;
      else main = low;
    });
    if (!main) return false;
    if (Boolean(e.ctrlKey || e.metaKey) !== wCtrl || Boolean(e.altKey) !== wAlt || Boolean(e.shiftKey) !== wShift) return false;
    const pressed = mainKeyFromEvent(e).toLowerCase();
    return Boolean(pressed) && pressed === main;
  }

  function setFeedback(txt, isErr) {
    msgText = txt || "";
    msgErr = Boolean(isErr);
    if (msgText) setStatus(msgText);
    document.querySelectorAll("[data-zmhk-msg]").forEach((el) => {
      el.textContent = msgText;
      el.style.display = msgText ? "" : "none";
      el.className = "zm-hk-msg " + (msgErr ? "err" : "ok");
    });
  }

  function syncRecorderButtonsDom(livePreview) {
    const hk = getHotkeys();
    document.querySelectorAll("[data-zmhk=\"record\"]").forEach((btn) => {
      const k = btn.dataset.key;
      const active = recKey === k;
      btn.classList.toggle("recording", active);
      btn.textContent = active ? (livePreview || "Press keys... (Esc)") : (hk[k] || "");
    });
  }

  function syncLabelsDom() {
    ensureCss();
    const hk = getHotkeys();
    const eng = document.getElementById("engine-txt");
    if (eng) {
      eng.textContent = (window.isRustEngine() ? "ZM Core v3.6.3 \\u00b7 " : "") +
        "Alt+1..8 Tabs \\u00b7 " + hk.sidePanel + " Side Panel \\u00b7 " + hk.main + " Show/Hide";
    }
    const miniBtn = document.getElementById("btn-mini-win");
    if (miniBtn) miniBtn.title = "Side Panel Mode (" + hk.sidePanel + ")";
    document.querySelectorAll("[data-shell=\"quickJump\"]").forEach((pill) => {
      pill.title = "Quick jump (" + hk.quickJump + ")";
      Array.from(pill.querySelectorAll("kbd, span")).forEach((sp) => {
        if (sp.children.length === 0 && !sp.classList.contains("search-label-wrap") && /^(ctrl|alt|shift|f\\d)/i.test(sp.textContent.trim())) {
          sp.textContent = hk.quickJump;
        }
      });
    });
    document.querySelectorAll("button").forEach((b) => {
      const t = (b.textContent || "").trim();
      if (/^Jump\\s*\\([^)]+\\)$/.test(t)) b.textContent = "Jump (" + hk.quickJump + ")";
    });
    syncRecorderButtonsDom("");
  }

  function validateChord(targetKey, combo, mainToken, hasCtrlOrAlt) {
    const isFnKey = /^F([1-9]|1[0-9]|2[0-4])$/i.test(mainToken);
    if (!isFnKey && !hasCtrlOrAlt) {
      return "Hold Ctrl or Alt with that key (or press F1-F12) so normal typing is not blocked.";
    }
    const low = normCmp(combo);
    if (/^alt\\+[1-8]$/.test(low)) {
      return "Alt+1 through Alt+8 are reserved for switching tabs.";
    }
    if (BLOCKED_CHORDS.has(low)) {
      return combo + " is used for standard Windows or editing actions. Pick another combination.";
    }
    if (targetKey !== "quickJump" && NVIDIA_CHORDS.has(low)) {
      return "Alt+Z, Alt+R and Alt+F10 are used by NVIDIA Overlay. Try adding Shift.";
    }
    const hk = getHotkeys();
    for (const d of DEFS) {
      if (d.key !== targetKey && normCmp(hk[d.key]) === low) {
        return combo + " is already assigned to " + d.label + ".";
      }
    }
    return "";
  }

  async function stopRustRecordingMode() {
    if (window.isRustEngine()) {
      await rustTry("set_hotkey_recording", { active: false });
    }
  }

  async function startRecording(key) {
    if (busy) return;
    if (recKey === key) { cancelRecording(); return; }
    recKey = key;
    syncRecorderButtonsDom("");
    if (window.isRustEngine()) {
      await rustTry("set_hotkey_recording", { active: true });
    }
  }

  function cancelRecording(quiet) {
    if (!recKey) return;
    recKey = "";
    syncRecorderButtonsDom("");
    stopRustRecordingMode();
    if (!quiet) setFeedback("Shortcut change canceled.", false);
  }

  async function applySingle(key, nextCombo, customNote) {
    const defObj = DEFS.find((d) => d.key === key);
    if (!defObj || busy) return false;
    busy = true;
    recKey = "";
    try {
      const hk = getHotkeys();
      if (window.isRustEngine()) {
        let r = { ok: true };
        if (key === "main") {
          r = await rustTry("rebind_main_hotkey", { newShortcut: nextCombo });
        } else if (key === "sidePanel") {
          r = await rustTry("rebind_side_panel_hotkey", { newShortcut: nextCombo });
        } else if (key === "overlay") {
          r = await rustTry("rebind_perf_hotkeys", { overlayShortcut: nextCombo, clipShortcut: hk.clip });
        } else if (key === "clip") {
          r = await rustTry("rebind_perf_hotkeys", { overlayShortcut: hk.overlay, clipShortcut: nextCombo });
        }
        if (!r.ok) {
          setFeedback("Could not bind " + nextCombo + " (another program may be using it): " + r.error, true);
          return false;
        }
      }
      state.hotkeys[key] = nextCombo;
      saveState();
      setFeedback(customNote || ("Saved shortcut: " + defObj.label + " is now " + nextCombo + "."), false);
      syncLabelsDom();
      ZM.emit("hotkeysChanged", getHotkeys());
      return true;
    } finally {
      await stopRustRecordingMode();
      busy = false;
      syncLabelsDom();
    }
  }

  async function resetOne(key) {
    const d = DEFS.find((x) => x.key === key);
    if (!d) return;
    await applySingle(key, d.def, "Reset " + d.label + " to " + d.def + ".");
  }

  async function resetAll() {
    if (busy) return;
    recKey = "";
    for (const d of DEFS) {
      const cur = getHotkeys()[d.key];
      if (normCmp(cur) !== normCmp(d.def)) {
        await applySingle(d.key, d.def, "Reset all keyboard shortcuts to defaults.");
      }
    }
    setFeedback("All keyboard shortcuts are set to their defaults.", false);
    ZM.emit("hotkeysChanged", getHotkeys());
  }

  async function syncToRustAtBoot() {
    if (bootSynced || !window.isRustEngine() || window.__ZM_RESTORING_BACKUP__) return;
    bootSynced = true;
    const hk = getHotkeys();
    const errs = [];
    if (hk.main !== "Alt+Shift+Z") {
      const r = await rustTry("rebind_main_hotkey", { newShortcut: hk.main });
      if (!r.ok) errs.push("Window: " + r.error);
    }
    if (hk.sidePanel !== "Alt+Shift+P") {
      const r = await rustTry("rebind_side_panel_hotkey", { newShortcut: hk.sidePanel });
      if (!r.ok) errs.push("Side Panel: " + r.error);
    }
    if (hk.overlay !== "Alt+Shift+O") {
      const r = await rustTry("rebind_perf_hotkeys", { overlayShortcut: hk.overlay, clipShortcut: "" });
      if (!r.ok) errs.push("HUD: " + r.error);
    }
    if (hk.clip !== "Alt+Shift+C") {
      const r = await rustTry("rebind_perf_hotkeys", { overlayShortcut: "", clipShortcut: hk.clip });
      if (!r.ok) errs.push("Clip: " + r.error);
    }
    syncLabelsDom();
    if (errs.length) setFeedback("A saved shortcut was busy, so its default stayed active: " + errs.join(" | "), true);
  }

  function renderCardHtml() {
    ensureCss();
    const hk = getHotkeys();
    const anyCustom = DEFS.some((d) => normCmp(hk[d.key]) !== normCmp(d.def));
    const rows = DEFS.map((d) => {
      const cur = hk[d.key];
      const isRec = recKey === d.key;
      const isCustom = normCmp(cur) !== normCmp(d.def);
      return `<div class="zm-hk-row">` +
        `<div class="zm-hk-meta"><div class="zm-hk-title"><span>${esc(d.label)}</span><span class="zm-hk-scope">${esc(d.scope)}</span></div>` +
        `<div class="sec-sub">${esc(d.desc)}</div></div>` +
        `<div class="zm-hk-ctrls">` +
        `<button type="button" class="btn btn-sm zm-hk-btn ${isRec ? "recording" : ""}" data-zmhk="record" data-key="${d.key}" title="Click, then press a new key combination">${esc(isRec ? "Press keys... (Esc)" : cur)}</button>` +
        (isCustom ? `<button type="button" class="btn btn-sm" data-zmhk="reset" data-key="${d.key}" title="Restore default (${esc(d.def)})">Reset</button>` : "") +
        `</div></div>`;
    }).join("");
    return `<div class="card s5-c" id="zm-hotkeys-card">` +
      `<div class="s5-sb"><div><div class="sec-title">Keyboard Shortcuts</div>` +
      `<div class="sec-sub">Click any shortcut button, then press your new key combination (Esc to cancel). Tab keys Alt+1..8 stay fixed.</div></div>` +
      (anyCustom ? `<button type="button" class="btn btn-sm" data-zmhk="resetAll">Reset All</button>` : "") +
      `</div>` +
      `<div data-zmhk-msg="1" class="zm-hk-msg ${msgErr ? "err" : "ok"}" style="${msgText ? "" : "display:none;"}">${esc(msgText)}</div>` +
      rows + `</div>`;
  }

  function renderHudStudioRowHtml() {
    ensureCss();
    const hk = getHotkeys();
    return ["main", "sidePanel", "overlay", "clip"].map((k) => {
      const d = DEFS.find((x) => x.key === k);
      const isRec = recKey === k;
      return `<button type="button" class="btn btn-sm zm-hk-btn ${isRec ? "recording" : ""}" style="min-width:0;" data-zmhk="record" data-key="${k}" title="${esc(d.label)} (click to change)">` +
        `${esc(d.shortLabel)}: ${esc(isRec ? "Press keys..." : hk[k])}</button>`;
    }).join("") + `<button type="button" class="btn btn-sm" data-zmhk="openSettings" title="Open full Keyboard Shortcuts settings">All Shortcuts</button>`;
  }

  function openSettings() {
    if (typeof window.__zmOpenCustomizeHotkeys === "function") {
      window.__zmOpenCustomizeHotkeys();
      return;
    }
    goPage("customize");
  }

  window.addEventListener("keydown", (e) => {
    if (!recKey) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
      cancelRecording(false);
      return;
    }
    const mods = modifierPrefix(e);
    if (isModifierOnly(e)) {
      syncRecorderButtonsDom(mods.length ? (mods.join("+") + "+...") : "Press keys... (Esc)");
      return;
    }
    const main = mainKeyFromEvent(e);
    if (!main) {
      setFeedback("That key is not supported as a shortcut. Try a letter, number, Space, arrow, or F1-F12.", true);
      return;
    }
    const combo = mods.concat([main]).join("+");
    const problem = validateChord(recKey, combo, main, Boolean(e.ctrlKey || e.metaKey || e.altKey));
    if (problem) {
      setFeedback(problem, true);
      syncRecorderButtonsDom("");
      return;
    }
    applySingle(recKey, combo);
  }, true);

  window.addEventListener("keyup", (e) => {
    if (!recKey) return;
    const mods = modifierPrefix(e);
    syncRecorderButtonsDom(mods.length ? (mods.join("+") + "+...") : "Press keys... (Esc)");
  }, true);

  document.addEventListener("mousedown", (ev) => {
    if (!recKey) return;
    const recBtn = ev.target && ev.target.closest ? ev.target.closest("[data-zmhk=\"record\"]") : null;
    if (!recBtn) cancelRecording(true);
  }, true);

  document.addEventListener("click", (ev) => {
    const el = ev.target && ev.target.closest ? ev.target.closest("[data-zmhk]") : null;
    if (!el) return;
    const act = el.dataset.zmhk;
    if (act === "record") startRecording(el.dataset.key);
    else if (act === "reset") resetOne(el.dataset.key);
    else if (act === "resetAll") resetAll();
    else if (act === "openSettings") openSettings();
  });

  window.ZMHotkeys = {
    DEFS: DEFS,
    get: getHotkeys,
    matchesEvent: matchesEvent,
    syncLabelsDom: syncLabelsDom,
    syncToRustAtBoot: syncToRustAtBoot,
    renderCardHtml: renderCardHtml,
    renderHudStudioRowHtml: renderHudStudioRowHtml,
    cancelRecording: () => cancelRecording(true),
    openSettings: openSettings
  };
})();
window.togglePinOverlay = async function () {
  const next = !state.ui.pinnedTop;
  const r = window.isRustEngine() ? await rustTry("set_pin_top", { pinned: next }) : { ok: true };
  if (!r.ok) { setStatus("This could not be changed: " + r.error); return; }
  state.ui.pinnedTop = next;
  saveState(); syncWindowButtons();
  setStatus(next ? "ZM Core stays above other windows." : "ZM Core no longer stays on top.");
};

// ================= GACHA WIDGET (FIX #198) =================
const GACHA_CAP_PRESETS = [60, 70, 80, 90, 120];
function ensureGachaCss() {
  if (document.getElementById("zm-gacha-css")) return;
  const st = document.createElement("style");
  st.id = "zm-gacha-css";
  st.textContent = `
.gacha-name-inp { height:22px; padding:0 5px; font-weight:600; font-size:12px; color:var(--ink); background:transparent; border:1px solid transparent; border-radius:5px; min-width:70px; flex:1; }
.gacha-name-inp:hover { border-color:var(--line); background:rgba(255,255,255,0.03); }
.gacha-name-inp:focus { border-color:var(--accent); background:rgba(0,0,0,0.35); outline:none; }
.gacha-num-inp { width:50px; height:22px; padding:0 5px; text-align:center; font-family:var(--font-mono); font-size:11.5px; font-weight:700; color:var(--ink); background:rgba(0,0,0,0.34); border:1px solid var(--line); border-radius:5px; -moz-appearance:textfield; }
.gacha-num-inp::-webkit-outer-spin-button, .gacha-num-inp::-webkit-inner-spin-button { -webkit-appearance:none; margin:0; }
.gacha-num-inp:focus { border-color:var(--accent); outline:none; }
.gacha-cap-chip { height:19px; padding:0 6px; font-size:10px; font-family:var(--font-mono); border-radius:5px; border:1px solid var(--line); background:rgba(255,255,255,0.03); color:var(--ink-soft); cursor:pointer; }
.gacha-cap-chip:hover { color:var(--ink); border-color:rgba(var(--accent-rgb),0.55); }
.gacha-cap-chip.active { background:rgba(var(--accent-rgb),0.18); border-color:var(--accent); color:var(--ink); font-weight:700; }
`;
  document.head.appendChild(st);
}
function clampPulls(v) {
  const n = Math.round(Number(v));
  return isFinite(n) ? Math.max(0, Math.min(9999, n)) : 0;
}
function clampCap(v) {
  const n = Math.round(Number(v));
  return isFinite(n) && n >= 1 ? Math.min(9999, n) : 80;
}
function updateGachaLiveDom(idx) {
  const b = state.gacha && state.gacha[idx];
  if (!b) return;
  const cap = clampCap(b.cap), pulls = clampPulls(b.pulls);
  const left = Math.max(0, cap - pulls);
  const pct = Math.min(100, Math.round((pulls / cap) * 100));
  const bar = document.querySelector(`[data-gacha-bar="${idx}"]`);
  if (bar) bar.style.width = pct + "%";
  const leftEl = document.querySelector(`[data-gacha-left="${idx}"]`);
  if (leftEl) leftEl.textContent = left === 0 ? "At pity!" : `${left} to pity`;
  document.querySelectorAll(`[data-shell="setCap"][data-idx="${idx}"]`).forEach((chip) => {
    chip.classList.toggle("active", Number(chip.dataset.arg) === cap);
  });
}
function renderGachaWidget() {
  ensureGachaCss();
  const box = document.getElementById("home-gacha-list");
  if (!box) return;
  if (!Array.isArray(state.gacha)) state.gacha = [];
  box.innerHTML = state.gacha.map((b, i) => {
    const cap = clampCap(b.cap), pulls = clampPulls(b.pulls);
    b.cap = cap; b.pulls = pulls;
    const left = Math.max(0, cap - pulls);
    const pct = Math.min(100, Math.round((pulls / cap) * 100));
    const btn = (act, txt, d, cls, ttl) => `<button type="button" class="btn ${cls || ""} btn-sm" data-shell="${act}" data-idx="${i}" data-arg="${d}"${ttl ? ` title="${esc(ttl)}"` : ""}>${txt}</button>`;
    const capChips = GACHA_CAP_PRESETS.map((p) =>
      `<button type="button" class="gacha-cap-chip ${cap === p ? "active" : ""}" data-shell="setCap" data-idx="${i}" data-arg="${p}" title="Set max pity to ${p}">${p}</button>`
    ).join("");
    return `<div style="background:rgba(255,255,255,0.03);border:1px solid var(--line);border-radius:8px;padding:8px 10px;display:flex;flex-direction:column;gap:6px;">` +
      `<div style="display:flex;justify-content:space-between;align-items:center;gap:6px;">` +
      `<input type="text" class="gacha-name-inp" dir="auto" data-shell-gacha="name" data-idx="${i}" value="${esc(b.name || "Banner")}" title="Click to rename this banner" />` +
      `<button type="button" class="chip" style="height:20px;font-size:10px;flex-shrink:0;" data-shell="guarantee" data-idx="${i}" title="Toggle 50/50 or Guaranteed">${b.guaranteed ? "Guaranteed" : "50/50"}</button>` +
      btn("removePity", "&times;", "", "", "Remove banner") + `</div>` +
      `<div style="display:flex;align-items:center;gap:5px;flex-wrap:wrap;">` +
      `<span class="sec-sub" style="font-size:11px;">Pulls</span>` +
      `<input type="number" min="0" max="9999" class="gacha-num-inp" data-shell-gacha="pulls" data-idx="${i}" value="${pulls}" title="Current pull count (type any number)" />` +
      `<span class="sec-sub" style="font-family:var(--font-mono);font-size:11.5px;">/</span>` +
      `<input type="number" min="1" max="9999" class="gacha-num-inp" data-shell-gacha="cap" data-idx="${i}" value="${cap}" title="Max hard pity (type any number, e.g. 70, 80, 90, 120)" />` +
      `<span class="sec-sub" style="font-size:11px;">Max</span>` +
      `<span class="sec-sub" data-gacha-left="${i}" style="margin-left:auto;font-family:var(--font-mono);font-size:11px;font-weight:600;color:var(--ink);">${left === 0 ? "At pity!" : `${left} to pity`}</span></div>` +
      `<div class="pbar"><div class="pbar-fill" data-gacha-bar="${i}" style="width:${pct}%"></div></div>` +
      `<div style="display:flex;justify-content:space-between;align-items:center;gap:6px;flex-wrap:wrap;">` +
      `<div style="display:flex;gap:4px;">` +
      btn("pity", "-1", -1, "", "Subtract 1 pull") +
      btn("pity", "+1", 1, "", "Add 1 pull") +
      btn("pity", "+10", 10, "", "Add 10 pulls") +
      btn("pity", "Got 5\u2605", 0, "btn-accent", "Reset pulls to 0") + `</div>` +
      `<div style="display:flex;align-items:center;gap:3px;" title="Quick max-pity presets (or type any number above)">` +
      `<span class="sec-sub" style="font-size:10px;margin-right:2px;">Cap:</span>` + capChips + `</div></div></div>`;
  }).join("") || `<div class="sec-sub">Type a banner name above (for example "Genshin 90" or "WuWa 80") and click + to start counting.</div>`;
}
window.renderGachaWidget = renderGachaWidget;
function saveGacha() { saveState(); renderGachaWidget(); }
function addPityBanner() {
  if (!Array.isArray(state.gacha)) state.gacha = [];
  const inp = document.getElementById("new-banner-inp");
  const raw = inp ? inp.value.trim() : "";
  // Support optional trailing cap shorthand like "Genshin 90" or "Weapon 70", or default to 80 (editable on card).
  let nm = raw || `Banner ${state.gacha.length + 1}`;
  let cap = 80;
  const m = /^(.+?)\s+(\d{2,4})$/.exec(raw);
  if (m && m[1].trim()) {
    nm = m[1].trim();
    cap = clampCap(m[2]);
  }
  state.gacha.push({ name: nm, pulls: 0, cap: cap, guaranteed: false });
  if (inp) inp.value = "";
  saveGacha();
}

// ================= QUICK JUMP (CTRL+K) =================
let cmdResults = [];
window.openCmdModal = function () {
  openModalEl("cmd-modal");
  const inp = document.getElementById("cmd-search-inp");
  inp.value = "";
  renderCmdList("");
  setTimeout(() => inp.focus(), 30);
};
function renderCmdList(q) {
  const query = q.trim().toLowerCase();
  let all = [
    ...NAV_TABS_META.map((t) => ({ title: `Tab: ${t.label}`, tag: t.hotkey, run: () => goPage(t.id) })),
    ...state.games.map((g) => ({ title: `Game: ${g.name}`, tag: "Play", run: () => window.activateGameProfile ? activateGameProfile(g.id, true) : goPage("games") })),
    ...state.sites.map((s) => ({ title: `Website: ${s.name}`, tag: "Open", run: () => window.openWebsite ? openWebsite(s.id) : goPage("web") })),
    { title: "Toggle Side Panel Mode", tag: (window.ZMHotkeys ? ZMHotkeys.get().sidePanel : "Alt+Shift+P"), run: () => window.toggleMiniWindow() },
    { title: "Customize Keyboard Shortcuts", tag: "Hotkeys", run: () => { if (window.ZMHotkeys) ZMHotkeys.openSettings(); } },
    { title: "Hide ZM Core to the Tray", tag: (window.ZMHotkeys ? ZMHotkeys.get().main : "Alt+Shift+Z"), run: () => rustWin("tray") }
  ];
  (ZM.hooks.cmdItems || []).forEach((fn) => { try { all = all.concat(fn() || []); } catch (e) { console.warn("[ZM Jump]", e); } });
  cmdResults = query ? all.filter((x) => x.title.toLowerCase().includes(query)) : all;
  document.getElementById("cmd-list").innerHTML = cmdResults.map((it, i) =>
    `<button type="button" class="site-card" style="padding:7px 10px;" data-shell="cmd" data-idx="${i}"><span dir="auto">${esc(it.title)}</span><span class="chip" style="height:19px;font-size:10px;">${esc(it.tag)}</span></button>`
  ).join("") || `<div class="sec-sub">Nothing matches.</div>`;
}
window.execCmdItem = (i) => { const it = cmdResults[i]; closeModal("cmd-modal"); if (it) it.run(); };

// ================= CLICKS & GACHA INPUTS =================
const SHELL_CLICK = {
  win: (d) => rustWin(d.arg),
  quickJump: () => openCmdModal(),
  rail: () => toggleIconRail(),
  mini: () => toggleMiniWindow(),
  pin: () => togglePinOverlay(),
  go: (d) => goPage(d.arg),
  openSite: (d) => { if (window.openWebsite) openWebsite(d.id, "all"); else goPage("web"); },
  cmd: (d) => execCmdItem(Number(d.idx)),
  addPity: () => addPityBanner(),
  pity: (d) => {
    const b = state.gacha[Number(d.idx)];
    if (!b) return;
    const n = Number(d.arg);
    b.pulls = n === 0 ? 0 : clampPulls((Number(b.pulls) || 0) + n);
    saveGacha();
  },
  setCap: (d) => {
    const b = state.gacha[Number(d.idx)];
    if (!b) return;
    b.cap = clampCap(d.arg);
    saveGacha();
  },
  guarantee: (d) => { const b = state.gacha[Number(d.idx)]; if (b) { b.guaranteed = !b.guaranteed; saveGacha(); } },
  removePity: (d, el) => { if (zmConfirmClick(el, "Remove?")) { state.gacha.splice(Number(d.idx), 1); saveGacha(); } }
};
document.addEventListener("click", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-shell]") : null;
  const fn = el && SHELL_CLICK[el.dataset.shell];
  if (fn) fn(el.dataset, el);
});
// FIX #198: focus-safe live updates while typing current pulls, custom pity cap, or banner name
document.addEventListener("input", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-shell-gacha]") : null;
  if (!el || !Array.isArray(state.gacha)) return;
  const idx = Number(el.dataset.idx);
  const b = state.gacha[idx];
  if (!b) return;
  const field = el.dataset.shellGacha;
  if (field === "pulls") {
    if (el.value === "") return;
    b.pulls = clampPulls(el.value);
    saveState();
    updateGachaLiveDom(idx);
  } else if (field === "cap") {
    if (el.value === "" || Number(el.value) < 1) return;
    b.cap = clampCap(el.value);
    saveState();
    updateGachaLiveDom(idx);
  } else if (field === "name") {
    b.name = el.value;
    saveState();
  }
});
document.addEventListener("change", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-shell-gacha]") : null;
  if (!el || !Array.isArray(state.gacha)) return;
  const idx = Number(el.dataset.idx);
  const b = state.gacha[idx];
  if (!b) return;
  const field = el.dataset.shellGacha;
  if (field === "pulls") {
    b.pulls = clampPulls(el.value);
    el.value = String(b.pulls);
    updateGachaLiveDom(idx);
  } else if (field === "cap") {
    b.cap = clampCap(el.value);
    el.value = String(b.cap);
    updateGachaLiveDom(idx);
  } else if (field === "name") {
    b.name = String(el.value || "").trim() || `Banner ${idx + 1}`;
    el.value = b.name;
  }
  saveState();
});
document.addEventListener("keydown", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-shell-gacha]") : null;
  if (el && ev.key === "Enter") { ev.preventDefault(); el.blur(); }
});

// ================= START =================
document.addEventListener("DOMContentLoaded", () => {
  document.querySelectorAll(".nav-btn[data-page]").forEach((btn) => {
    btn.onclick = () => goPage(btn.dataset.page);
  });
  const dragZone = document.getElementById("topbar-drag-zone");
  if (dragZone) dragZone.addEventListener("mousedown", (ev) => rustDrag(ev));

  // FIX #143: notes are saved while typing and again when you click away
  const notesEl = document.getElementById("home-notes");
  if (notesEl) {
    notesEl.value = state.homeNotes || "";
    notesEl.oninput = () => { state.homeNotes = notesEl.value; saveState(); };
    notesEl.onblur = () => { if (typeof window.flushSaveState === "function") window.flushSaveState(); else saveState(); };
  }
  window.addEventListener("beforeunload", () => {
    if (typeof window.flushSaveState === "function") window.flushSaveState({ flushMirror: true });
  });
  const bannerInp = document.getElementById("new-banner-inp");
  if (bannerInp) bannerInp.onkeydown = (e) => { if (e.key === "Enter") addPityBanner(); };

  const cmdModal = document.getElementById("cmd-modal");
  if (cmdModal) cmdModal.addEventListener("click", (ev) => { if (ev.target === cmdModal) closeModal("cmd-modal"); });
  const cmdInp = document.getElementById("cmd-search-inp");
  if (cmdInp) {
    cmdInp.oninput = (e) => renderCmdList(e.target.value);
    cmdInp.onkeydown = (e) => { if (e.key === "Enter" && cmdResults.length) { e.preventDefault(); execCmdItem(0); } };
  }

  document.addEventListener("keydown", (e) => {
    const k = (e.key || "").toLowerCase(), mod = e.ctrlKey || e.metaKey;
    // FIX #185/#318: block page reload and Edge browser new-tab/new-window chords
    if (e.key === "F5" || (mod && (k === "r" || k === "t" || k === "n"))) { e.preventDefault(); return; }
    // FIX #157: block UI zoom keys
    if (mod && (k === "=" || k === "+" || k === "-" || k === "0")) { e.preventDefault(); return; }
    const hk = window.ZMHotkeys ? ZMHotkeys.get() : { quickJump: "Ctrl+K", sidePanel: "Alt+Shift+P" };
    if (window.ZMHotkeys && ZMHotkeys.matchesEvent(e, hk.quickJump)) { e.preventDefault(); openCmdModal(); return; }
    if (e.key === "Escape") { document.querySelectorAll(".modal-bg.open").forEach((m) => closeModal(m.id)); return; }
    if (!window.isRustEngine() && window.ZMHotkeys && ZMHotkeys.matchesEvent(e, hk.sidePanel)) {
      e.preventDefault();
      window.toggleMiniWindow();
      return;
    }
    if (e.altKey && !e.ctrlKey && !e.shiftKey && /^[1-9]$/.test(e.key)) {
      const tab = NAV_TABS_META[Number(e.key) - 1];
      if (tab) { e.preventDefault(); goPage(tab.id); }
    }
  });
  // FIX #157: block Ctrl+mouse-wheel zoom
  window.addEventListener("wheel", (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });

  window.addEventListener("focus", refreshTimeGreeting);
  document.addEventListener("visibilitychange", () => { if (!document.hidden) refreshTimeGreeting(); });
  setInterval(refreshTimeGreeting, 30000);
  ZM.on("pageChange", syncWindowButtons);
  ZM.on("applyUi", () => { if (window.ZMHotkeys) ZMHotkeys.syncLabelsDom(); });

  if (window.ZMHotkeys) ZMHotkeys.syncLabelsDom();
  if (window.isRustEngine()) {
    rustCall("set_close_to_tray", { enable: state.ui.closeToTray !== false });
    // FIX #147: re-apply saved window settings (Rust forgets them on every restart)
    if (state.ui.pinnedTop) rustCall("set_pin_top", { pinned: true });
    if (state.ui.miniMode) rustCall("set_compact_window", { mini: true });
    if (window.ZMHotkeys) ZMHotkeys.syncToRustAtBoot();
  }

  // FIX #176: skip this while state.js is reloading after restoring a backup
  setTimeout(() => { if (window.__ZM_RESTORING_BACKUP__) return; applyUi(); renderAll(); goPage(state.activePage || "home"); }, 0);
});