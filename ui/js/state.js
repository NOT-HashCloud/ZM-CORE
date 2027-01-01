// ZM Core v3.2 -- Unified Persistent State Schema & Catalogs
// Fixes #143-#148, #176-#177, #187: debounced localStorage + AppData mirror, corrupt backup keeper, real clip backends.
// FIX #220-#225: 7 workspace layouts (incl. 1B Group Drawer + 2A-2D), Custom Icon Studio (custom colors,
//                tile shape, static/glow finish), and Focus-Paused Live Wallpapers (changeable L2 pause mode).
window.STORE_KEY = "zm_core_v30_state";

window.VALID_PAGES = ["home", "games", "web", "ping", "perf", "offline", "guide", "customize"];
window.VALID_LAYOUT_MODES = ["classic", "discord", "topbar", "dock", "console", "edgesheet", "hub", "rightbar", "floatrail", "focus"];

window.NAV_TABS_META = [
  { id: "home",      label: "Home",          hotkey: "Alt+1" },
  { id: "games",     label: "My Games",      hotkey: "Alt+2" },
  { id: "web",       label: "Websites",      hotkey: "Alt+3" },
  { id: "ping",      label: "Ping Tester",   hotkey: "Alt+4" },
  { id: "perf",      label: "Perf & Clips",  hotkey: "Alt+5" },
  { id: "offline",   label: "Offline Games", hotkey: "Alt+6" },
  { id: "guide",     label: "Guide AI",      hotkey: "Alt+7" },
  { id: "customize", label: "Customize",     hotkey: "Alt+8" }
];

window.BUILTIN_THEMES = [
  { id: "geforce", name: "Carbon Green",   accent: "#76b900", bgBase: "#0b0d11", bgCard: "#13171f" },
  { id: "oled",    name: "Pitch Black",    accent: "#e5e7eb", bgBase: "#000000", bgCard: "#080a0e" },
  { id: "hextech", name: "Burnished Gold", accent: "#d4a446", bgBase: "#080c14", bgCard: "#101726" },
  { id: "crimson", name: "Crimson Matte",  accent: "#f43f5e", bgBase: "#0d090b", bgCard: "#181115" },
  { id: "ice",     name: "Cold Cyan",      accent: "#38bdf8", bgBase: "#070d14", bgCard: "#0f1824" },
  { id: "violet",  name: "Muted Indigo",   accent: "#818cf8", bgBase: "#0b0c14", bgCard: "#141624" }
];

window.SUGGESTED_SITES_CATALOG = [
  { keys: ["tft", "teamfight"], name: "Runeterra AR", url: "https://runeterra.ar/tft/meta" },
  { keys: ["tft", "teamfight"], name: "MetaTFT", url: "https://www.metatft.com/" },
  { keys: ["tft", "teamfight"], name: "Tactics.tools", url: "https://tactics.tools/" },
  { keys: ["league", "lol"], name: "Lolalytics", url: "https://lolalytics.com/" },
  { keys: ["league", "lol"], name: "U.GG", url: "https://u.gg/" },
  { keys: ["league", "lol"], name: "OP.GG", url: "https://www.op.gg/" },
  { keys: ["elden", "souls"], name: "MapGenie Elden Ring", url: "https://mapgenie.io/elden-ring/maps/the-lands-between" },
  { keys: ["elden", "souls"], name: "Elden Ring Wiki", url: "https://eldenring.wiki.fextralife.com/" },
  { keys: ["fifa", "fc", "ea"], name: "FUT.GG", url: "https://www.fut.gg/" },
  { keys: ["fifa", "fc", "ea"], name: "FUTBIN", url: "https://www.futbin.com/" },
  { keys: ["gacha", "wuwa", "wuthering", "honkai", "hsr", "zzz", "genshin"], name: "Prydwen", url: "https://www.prydwen.gg/" },
  { keys: ["2xko", "fight"], name: "SuperCombo Wiki", url: "https://wiki.supercombo.gg/" }
];

window.VALID_CLIP_BACKENDS = ["nvidia", "gamebar", "obs", "medal"];

window.DEFAULT_HOTKEYS = {
  main: "Alt+Shift+Z",
  sidePanel: "Alt+Shift+P",
  overlay: "Alt+Shift+O",
  clip: "Alt+Shift+C",
  quickJump: "Ctrl+K"
};

window.DEFAULT_STATE = {
  activePage: "home",
  powerMode: "balanced",
  homeNotes: "",
  activeSiteId: "",
  webGameFilter: "all",
  laptopInfo: { vendor: "", model: "", brand_tag: "" },
  launchers: [],
  companionCatalog: [
    { id: "cp_discord", name: "Discord",    path: "", icon: "" },
    { id: "cp_spotify", name: "Spotify",    path: "", icon: "" },
    { id: "cp_obs",     name: "OBS Studio", path: "", icon: "" }
  ],
  sites: [],
  games: [],
  customPingTargets: [],
  offlineGames: [],
  repackWatch: {
    sources: [],
    items: [],
    customSources: [],
    lastCheckTime: ""
  },
  guideAi: {
    game: "",
    allowSpoilers: false
  },
  clipsConfig: {
    backend: "nvidia",
    durationSec: 30,
    customFolder: "",
    maxStorageGb: 0,
    storageMode: "warn"
  },
  overlayConfig: {
    visible: false,
    corner: "top-right",
    opacity: 86
  },
  hotkeys: {
    main: "Alt+Shift+Z",
    sidePanel: "Alt+Shift+P",
    overlay: "Alt+Shift+O",
    clip: "Alt+Shift+C",
    quickJump: "Ctrl+K"
  },
  gacha: [
    { name: "Limited Banner", pulls: 0, cap: 80, guaranteed: false }
  ],
  photos: [],
  savedThemes: [],
  ui: {
    userName: "Player",
    badge: "ZM CORE",
    themeId: "geforce",
    accent: "#76b900",
    bg: "#090d14",
    bgBase: "#0b0d11",
    bgCard: "#13171f",
    fontFamily: "sans",
    fontPreset: "system",
    layoutMode: "classic",
    groupDrawerPinned: false,
    tabStyle: "pill",
    cardFinish: "matte",
    appIconId: "default",
    customIconPreview: "",
    iconColorMode: "preset",
    iconFg: "#76b900",
    iconBg: "#11151c",
    iconGlow: "none",
    iconGlowColor: "#76b900",
    iconTile: "squircle",
    cardStyle: "glass",
    radius: 10,
    density: "normal",
    fontScale: 100,
    borderStrength: 10,
    surfaceLift: 1,
    uiScale: 100,
    navMode: "left",
    tabOrder: ["home", "games", "web", "ping", "perf", "offline", "guide", "customize"],
    hiddenTabs: [],
    activePhotoId: "",
    photoMode: "full",
    photoDim: 78,
    blur: 10,
    useWallpaper: false,
    wallpaperKind: "image",
    wallpaperDataUrl: "",
    liveWallpaperName: "",
    livePauseMode: "focus",
    wallpaperDim: 72,
    wallpaperBlur: 4,
    extractedPalette: [],
    customThemes: [],
    showNotes: true,
    showGacha: true,
    autostart: false,
    closeToTray: true,
    pinnedTop: false,
    miniMode: false,
    customGreeting: ""
  }
};

function zmMigrateState(st) {
  if (!st.ui || typeof st.ui !== "object") st.ui = JSON.parse(JSON.stringify(window.DEFAULT_STATE.ui));
  if (!st.clipsConfig || typeof st.clipsConfig !== "object") st.clipsConfig = { ...window.DEFAULT_STATE.clipsConfig };
  const dhk = window.DEFAULT_HOTKEYS || { main: "Alt+Shift+Z", sidePanel: "Alt+Shift+P", overlay: "Alt+Shift+O", clip: "Alt+Shift+C", quickJump: "Ctrl+K" };
  if (!st.hotkeys || typeof st.hotkeys !== "object") st.hotkeys = { ...dhk };
  Object.keys(dhk).forEach((k) => {
    if (typeof st.hotkeys[k] !== "string" || !st.hotkeys[k].trim()) st.hotkeys[k] = dhk[k];
    else st.hotkeys[k] = st.hotkeys[k].trim();
  });

  delete st.vault;
  delete st.vaultUnlocked;
  delete st.ui.showVault;
  if (!window.VALID_PAGES.includes(st.activePage)) st.activePage = "home";
  const order = Array.isArray(st.ui.tabOrder) ? st.ui.tabOrder.filter((t) => window.VALID_PAGES.includes(t)) : [];
  window.VALID_PAGES.forEach((p) => {
    if (!order.includes(p)) {
      const cIdx = p === "guide" ? order.indexOf("customize") : -1;
      if (cIdx >= 0) order.splice(cIdx, 0, p);
      else order.push(p);
    }
  });
  st.ui.tabOrder = order;
  st.ui.hiddenTabs = Array.isArray(st.ui.hiddenTabs) ? st.ui.hiddenTabs.filter((t) => window.VALID_PAGES.includes(t)) : [];

  if (st.pinnedTop === true) st.ui.pinnedTop = true;
  if (st.miniWin === true) st.ui.miniMode = true;
  delete st.pinnedTop;
  delete st.miniWin;

  const li = st.laptopInfo;
  if (!li || typeof li !== "object" || (li.vendor === "ASUS" && li.model === "TUF Gaming" && li.brand_tag === "asus")) {
    st.laptopInfo = { vendor: "", model: "", brand_tag: "" };
  }

  if (!window.VALID_CLIP_BACKENDS.includes(st.clipsConfig.backend)) st.clipsConfig.backend = "nvidia";

  // FIX #303: repair invalid Offline Games shelf names ("Done" / "Playing") from older + Story Lib clicks,
  // and clear accidental online=true on My Games entries that match Offline Games or used the retired 1.1.1.1 fallback.
  const offNameSet = new Set();
  if (Array.isArray(st.offlineGames)) {
    st.offlineGames.forEach((og) => {
      if (!og || typeof og !== "object") return;
      const rawSt = String(og.status || "").trim().toLowerCase();
      if (rawSt === "done" || rawSt === "finished" || rawSt === "completed" || rawSt === "played") og.status = "played";
      else if (rawSt === "want" || rawSt === "want_to_play" || rawSt === "want to play") og.status = "want_to_play";
      else og.status = "playing";
      const nm = String(og.name || "").trim().toLowerCase();
      if (nm) offNameSet.add(nm);
    });
  }
  if (Array.isArray(st.games)) {
    st.games.forEach((gm) => {
      if (!gm || typeof gm !== "object" || gm.online === false || gm.manualOnlineOverride || gm.onlineVerified) return;
      const nm = String(gm.name || "").trim().toLowerCase();
      if (gm.pingHost === "1.1.1.1:443" || (nm && offNameSet.has(nm))) {
        gm.online = false;
        gm.pingHost = "";
        gm.pingRegion = "";
      }
    });
  }

  // FIX #224/#225: normalize 7 layouts, Custom Icon Studio settings, and Live Wallpaper pause rule
  if (!window.VALID_LAYOUT_MODES.includes(st.ui.layoutMode)) st.ui.layoutMode = "classic";
  if (typeof st.ui.groupDrawerPinned !== "boolean") st.ui.groupDrawerPinned = false;
  if (!["system", "discord", "mono", "geometric", "grotesque", "custom"].includes(st.ui.fontPreset)) st.ui.fontPreset = "system";
  if (!["pill", "discord", "underline", "minimal"].includes(st.ui.tabStyle)) st.ui.tabStyle = "pill";
  if (!["matte", "tinted", "elevated", "flat"].includes(st.ui.cardFinish)) st.ui.cardFinish = "matte";
  if (typeof st.ui.appIconId !== "string" || !st.ui.appIconId) st.ui.appIconId = "default";
  if (!["preset", "custom"].includes(st.ui.iconColorMode)) st.ui.iconColorMode = "preset";
  if (!["none", "soft", "neon"].includes(st.ui.iconGlow)) st.ui.iconGlow = "none";
  if (!["squircle", "sharp", "circle"].includes(st.ui.iconTile)) st.ui.iconTile = "squircle";
  if (!["image", "video"].includes(st.ui.wallpaperKind)) st.ui.wallpaperKind = "image";
  if (!["focus", "tray"].includes(st.ui.livePauseMode)) st.ui.livePauseMode = "focus";
  return st;
}
window.zmMigrateState = zmMigrateState;

const RESTORE_SESSION_FLAG = "zm_appdata_restore_done_v1";
const SAVE_DEBOUNCE_MS = 300;
const MIRROR_DEBOUNCE_MS = 2000;

let bootLocalStorageEmpty = false;
let restoreCheckInFlight = false;
let deferredSaveAfterRestoreCheck = false;
let localSaveTimer = null;
let localDirty = false;
let mirrorTimer = null;
let mirrorDirty = false;
let mirrorForceNext = false;

function safeSessionGet(key) {
  try { return sessionStorage.getItem(key); } catch (e) { return null; }
}
function safeSessionSet(key, val) {
  try { sessionStorage.setItem(key, val); } catch (e) {}
}

// FIX #299: recognize theme, font, Home Builder, HUD, hotkey, and clip customizations on AppData restore
function stateObjectHasUserData(p) {
  if (!p || typeof p !== "object" || Array.isArray(p)) return false;
  if (Array.isArray(p.games) && p.games.length > 0) return true;
  if (Array.isArray(p.sites) && p.sites.length > 0) return true;
  if (Array.isArray(p.offlineGames) && p.offlineGames.length > 0) return true;
  if (p.repackWatch && ((Array.isArray(p.repackWatch.items) && p.repackWatch.items.length > 0) || (Array.isArray(p.repackWatch.customSources) && p.repackWatch.customSources.length > 0))) return true;
  if (Array.isArray(p.customPingTargets) && p.customPingTargets.length > 0) return true;
  if (Array.isArray(p.photos) && p.photos.length > 0) return true;
  if (Array.isArray(p.savedThemes) && p.savedThemes.length > 0) return true;
  if (typeof p.homeNotes === "string" && p.homeNotes.trim().length > 0) return true;
  if (p.ui && typeof p.ui === "object") {
    const u = p.ui;
    if (Array.isArray(u.customThemes) && u.customThemes.length > 0) return true;
    if (Array.isArray(u.homeBlocks) && u.homeBlocks.length > 0) return true;
    if (Array.isArray(u.hiddenTabs) && u.hiddenTabs.length > 0) return true;
    if (typeof u.wallpaperDataUrl === "string" && u.wallpaperDataUrl.trim().length > 0) return true;
    if (typeof u.customFont === "string" && u.customFont.trim().length > 0) return true;
    if (typeof u.customGreeting === "string" && u.customGreeting.trim().length > 0) return true;
    if (u.ownFontFile === true || u.wallpaperKind === "video") return true;
    if (u.themeId && u.themeId !== "geforce") return true;
    if (u.accent && String(u.accent).toLowerCase() !== "#76b900") return true;
    if (u.layoutMode && u.layoutMode !== "classic") return true;
    if (u.fontPreset && u.fontPreset !== "system") return true;
    if (u.tabStyle && u.tabStyle !== "pill") return true;
    if (u.cardFinish && u.cardFinish !== "matte") return true;
    if (u.density && u.density !== "normal") return true;
    if (u.appIconId && u.appIconId !== "default") return true;
    if (u.userName && u.userName !== "Player") return true;
    if (u.badge && u.badge !== "ZM CORE") return true;
    if (u.fontScale && Number(u.fontScale) !== 100) return true;
    if (u.autostart === true || u.pinnedTop === true || u.miniMode === true) return true;
  }
  if (p.hotkeys && typeof p.hotkeys === "object") {
    if ((p.hotkeys.main && p.hotkeys.main !== "Alt+Shift+Z") || (p.hotkeys.sidePanel && p.hotkeys.sidePanel !== "Alt+Shift+P") || (p.hotkeys.overlay && p.hotkeys.overlay !== "Alt+Shift+O") || (p.hotkeys.clip && p.hotkeys.clip !== "Alt+Shift+C") || (p.hotkeys.quickJump && p.hotkeys.quickJump !== "Ctrl+K")) return true;
  }
  if (p.clipsConfig && typeof p.clipsConfig === "object") {
    if ((p.clipsConfig.customFolder && String(p.clipsConfig.customFolder).trim()) || (p.clipsConfig.backend && p.clipsConfig.backend !== "nvidia") || (p.clipsConfig.durationSec != null && Number(p.clipsConfig.durationSec) !== 30) || Number(p.clipsConfig.maxStorageGb) > 0) return true;
  }
  if (p.overlayConfig && typeof p.overlayConfig === "object") {
    if (p.overlayConfig.visible === true || p.overlayConfig.noBg === true || (p.overlayConfig.preset && p.overlayConfig.preset !== "nvidia_stats") || (p.overlayConfig.backdrop && p.overlayConfig.backdrop !== "nv_tiles")) return true;
  }
  if (Array.isArray(p.outplayedRules) && p.outplayedRules.some((r) => r && r.mode === "auto")) return true;
  if (Array.isArray(p.gacha) && (p.gacha.length > 1 || p.gacha.some((b) => b && (Number(b.pulls) > 0 || (b.name && b.name !== "Limited Banner"))))) {
    return true;
  }
  return false;
}

window.loadState = function () {
  const fresh = () => JSON.parse(JSON.stringify(window.DEFAULT_STATE));
  let raw = null;
  try {
    raw = localStorage.getItem(window.STORE_KEY);
  } catch (e) {
    window.__ZM_STATE_LOAD_FAILED__ = true;
    return fresh();
  }
  if (!raw) {
    bootLocalStorageEmpty = true;
    return fresh();
  }
  try {
    const p = JSON.parse(raw);
    if (!p || typeof p !== "object" || Array.isArray(p)) throw new Error("Saved state is not an object");
    const d = fresh();
    return zmMigrateState({
      ...d,
      ...p,
      ui: { ...d.ui, ...(p.ui || {}) },
      clipsConfig: { ...d.clipsConfig, ...(p.clipsConfig || {}) },
      overlayConfig: { ...d.overlayConfig, ...(p.overlayConfig || {}) }
    });
  } catch (err) {
    try { localStorage.setItem(window.STORE_KEY + "_corrupt_" + Date.now(), raw); } catch (e) {}
    window.__ZM_STATE_LOAD_FAILED__ = true;
    console.warn("[ZM State] Saved state was unreadable; a backup copy was kept.", err);
    return fresh();
  }
};

window.state = window.loadState();
// FIX #299: once a session starts from valid saved data (or acquires user data), intentional deletions
// of the last game/site/note pass force: true so deleted items do not linger in zm_core_profile.json,
// while blank/corrupt boots keep force: false so an empty boot can never wipe AppData.
let liveSessionAuthenticated = !bootLocalStorageEmpty && !window.__ZM_STATE_LOAD_FAILED__ && stateObjectHasUserData(window.state);

function sendMirrorToRust(forceFlag) {
  if (window.__ZM_RESTORING_BACKUP__ || restoreCheckInFlight) return;
  if (typeof window.isRustEngine !== "function" || !window.isRustEngine()) return;
  if (stateObjectHasUserData(window.state)) liveSessionAuthenticated = true;
  let payload = "";
  try {
    payload = JSON.stringify(window.state);
  } catch (e) {
    return;
  }
  mirrorDirty = false;
  const useForce = Boolean(forceFlag || liveSessionAuthenticated);
  mirrorForceNext = false;
  const args = useForce ? { jsonPayload: payload, force: true } : { jsonPayload: payload };
  if (typeof window.rustTry === "function") {
    window.rustTry("save_appdata_backup", args);
  } else if (typeof window.rustCall === "function") {
    window.rustCall("save_appdata_backup", args);
  }
}

function scheduleRustMirror(forceFlag) {
  if (window.__ZM_RESTORING_BACKUP__ || restoreCheckInFlight) return;
  if (typeof window.isRustEngine !== "function" || !window.isRustEngine()) return;
  mirrorDirty = true;
  if (forceFlag) mirrorForceNext = true;
  if (mirrorTimer) clearTimeout(mirrorTimer);
  mirrorTimer = setTimeout(() => {
    mirrorTimer = null;
    sendMirrorToRust(mirrorForceNext);
  }, MIRROR_DEBOUNCE_MS);
}

function writeStateToLocalStorage(forceMirror) {
  if (window.__ZM_RESTORING_BACKUP__ || restoreCheckInFlight) return false;
  if (localSaveTimer) {
    clearTimeout(localSaveTimer);
    localSaveTimer = null;
  }
  try {
    if (stateObjectHasUserData(window.state)) liveSessionAuthenticated = true;
    localStorage.setItem(window.STORE_KEY, JSON.stringify(window.state));
    localDirty = false;
    window.__ZM_SAVE_FAILED__ = false;
    scheduleRustMirror(Boolean(forceMirror || liveSessionAuthenticated));
    return true;
  } catch (e) {
    window.__ZM_SAVE_FAILED__ = true;
    if (typeof window.setStatus === "function") {
      window.setStatus("Could not save -- storage is full. Remove an old wallpaper or cover image.");
    }
    return false;
  }
}

window.saveState = function (opts) {
  if (window.__ZM_RESTORING_BACKUP__) return;
  if (restoreCheckInFlight) {
    deferredSaveAfterRestoreCheck = true;
    return;
  }
  const immediate = Boolean(opts && opts.immediate);
  const forceMirror = Boolean(opts && opts.forceMirror);
  if (forceMirror) mirrorForceNext = true;
  if (immediate) {
    writeStateToLocalStorage(forceMirror);
    if (opts && opts.flushMirror) {
      if (mirrorTimer) { clearTimeout(mirrorTimer); mirrorTimer = null; }
      sendMirrorToRust(mirrorForceNext || forceMirror);
    }
    return;
  }
  localDirty = true;
  if (localSaveTimer) clearTimeout(localSaveTimer);
  localSaveTimer = setTimeout(() => {
    localSaveTimer = null;
    writeStateToLocalStorage(false);
  }, SAVE_DEBOUNCE_MS);
};

window.flushSaveState = function (opts) {
  if (window.__ZM_RESTORING_BACKUP__ || restoreCheckInFlight) return;
  const forceMirror = Boolean(opts && opts.forceMirror);
  const flushMirror = Boolean(opts && opts.flushMirror);
  if (localDirty || localSaveTimer !== null || forceMirror) {
    writeStateToLocalStorage(forceMirror);
  }
  if ((flushMirror || forceMirror) && (mirrorDirty || mirrorTimer !== null || forceMirror)) {
    if (mirrorTimer) { clearTimeout(mirrorTimer); mirrorTimer = null; }
    sendMirrorToRust(mirrorForceNext || forceMirror);
  }
};

async function attemptBootRestoreFromAppdata() {
  if (typeof window.isRustEngine !== "function" || !window.isRustEngine()) {
    restoreCheckInFlight = false;
    return;
  }
  restoreCheckInFlight = true;
  try {
    const r = typeof window.rustTry === "function"
      ? await window.rustTry("load_appdata_backup")
      : { ok: true, value: await window.rustCall("load_appdata_backup"), error: "" };
    if (r && r.ok && typeof r.value === "string" && r.value.trim().length > 2) {
      const parsed = JSON.parse(r.value);
      if (stateObjectHasUserData(parsed)) {
        const d = JSON.parse(JSON.stringify(window.DEFAULT_STATE));
        const migrated = zmMigrateState({
          ...d,
          ...parsed,
          ui: { ...d.ui, ...(parsed.ui || {}) },
          clipsConfig: { ...d.clipsConfig, ...(parsed.clipsConfig || {}) },
          overlayConfig: { ...d.overlayConfig, ...(parsed.overlayConfig || {}) }
        });
        const serialized = JSON.stringify(migrated);
        safeSessionSet(RESTORE_SESSION_FLAG, "1");
        localStorage.setItem(window.STORE_KEY, serialized);
        window.__ZM_RESTORING_BACKUP__ = true;
        if (localSaveTimer) { clearTimeout(localSaveTimer); localSaveTimer = null; }
        if (mirrorTimer) { clearTimeout(mirrorTimer); mirrorTimer = null; }
        localDirty = false;
        mirrorDirty = false;
        location.reload();
        return;
      }
    }
  } catch (err) {
    console.warn("[ZM State] AppData backup restore check failed:", err);
  } finally {
    if (!window.__ZM_RESTORING_BACKUP__) {
      restoreCheckInFlight = false;
      if (deferredSaveAfterRestoreCheck) {
        deferredSaveAfterRestoreCheck = false;
        window.saveState();
      }
    }
  }
}

if ((bootLocalStorageEmpty || Boolean(window.__ZM_STATE_LOAD_FAILED__)) && !safeSessionGet(RESTORE_SESSION_FLAG)) {
  if (typeof window.isRustEngine === "function" && window.isRustEngine()) {
    restoreCheckInFlight = true;
    attemptBootRestoreFromAppdata();
  } else {
    document.addEventListener("DOMContentLoaded", () => {
      if (!safeSessionGet(RESTORE_SESSION_FLAG)) attemptBootRestoreFromAppdata();
    }, { once: true });
  }
}

window.addEventListener("beforeunload", () => {
  window.flushSaveState({ flushMirror: true });
});
window.addEventListener("pagehide", () => {
  window.flushSaveState({ flushMirror: true });
});
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden" || document.hidden) {
    window.flushSaveState({ flushMirror: true });
  }
});
window.addEventListener("blur", () => {
  window.flushSaveState({ flushMirror: true });
});