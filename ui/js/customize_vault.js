// ZM Core v3.2 -- customize_vault.js
// FIX #150: zero inline handlers (strict CSP); backup files are sanitized before restore.
// FIX #219-#223: Game Wallpaper Browser, unbranded material themes, typography presets.
// FIX #224:
//   1. 7 Workspace Layouts: Standard Sidebar, Grouped Rail + Auto-Closing Drawer (1B - hides full sidebar,
//      groups common tabs/sub-tabs, zero brand/avatar clone bars, zero duplicate Hide-to-Tray),
//      Compact Top Bar, Bottom Floating Dock (2A), Console Header Bar (2B), Auto-Hide Edge Sheet (2C),
//      and Hub Launchpad / Breadcrumb Mode (2D).
//   2. Custom Icon Studio: 10 unique shapes (zero duplicate recolors -- 6 crisp Static Matte geometric marks
//      + 4 Stylized Glow emblems), live Emblem/Tile/Glow color pickers, Static vs Soft Bloom vs Neon Rim toggle,
//      and Squircle/Sharp/Circle tile shapes rendered at 128x128 for multi-size .ico generation.
// FIX #225: Focus-Paused Live Wallpapers frontend (L1-B local .mp4/.webm + 1-click direct animated download,
//           L2 in-app changeable pause rule: "When Unfocused" vs "Minimize / Tray Only").
(function () {
"use strict";

const THEMES = [
  { id: "geforce", name: "Carbon Green", accent: "#76b900", bg: "#090d14", radius: 10, lift: 1, border: 10, tag: "Default" },
  { id: "discord_onyx", name: "Onyx Slate", accent: "#5865f2", bg: "#16181d", radius: 8, lift: 2, border: 9, tag: "Neutral ash" },
  { id: "discord_midnight", name: "Midnight Ash", accent: "#5865f2", bg: "#0b0c0e", radius: 8, lift: 1, border: 11, tag: "Deep slate" },
  { id: "oled", name: "Pitch Black", accent: "#22c55e", bg: "#000000", radius: 8, lift: 0, border: 12, tag: "True black" },
  { id: "tuf_ember", name: "Warm Amber", accent: "#d97706", bg: "#0d0b09", radius: 6, lift: 1, border: 12, tag: "Copper matte" },
  { id: "legion_steel", name: "Cold Steel", accent: "#38bdf8", bg: "#080e16", radius: 8, lift: 1, border: 12, tag: "Ice cyan" },
  { id: "steam_deck", name: "Deep Slate", accent: "#1a9fff", bg: "#0e141b", radius: 10, lift: 2, border: 11, tag: "Cool steel" },
  { id: "valorant", name: "Tactical Red", accent: "#e11d48", bg: "#0d1117", radius: 4, lift: 1, border: 13, tag: "Sharp corners" },
  { id: "elden", name: "Burnished Gold", accent: "#d4af37", bg: "#0c0b08", radius: 10, lift: 1, border: 12, tag: "Muted gold" },
  { id: "cyberpunk", name: "Signal Contrast", accent: "#eab308", bg: "#090b12", radius: 4, lift: 1, border: 15, tag: "High contrast" },
  { id: "graphite", name: "Graphite Mono", accent: "#e2e8f0", bg: "#0b0d10", radius: 8, lift: 1, border: 12, tag: "Monochrome" },
  { id: "emerald_ops", name: "Jade Matte", accent: "#10b981", bg: "#07100d", radius: 8, lift: 1, border: 11, tag: "Muted green" },
  { id: "arcane", name: "Cobalt Night", accent: "#38bdf8", bg: "#08101c", radius: 12, lift: 1, border: 12, tag: "Deep navy" },
  { id: "frost", name: "Arctic Mist", accent: "#60a5fa", bg: "#0e1525", radius: 12, lift: 2, border: 13, tag: "Soft blue" },
  { id: "void", name: "Muted Indigo", accent: "#818cf8", bg: "#0b0c14", radius: 10, lift: 1, border: 12, tag: "Quiet slate" }
];

const QUICK_ACCENTS = [
  "#76b900", "#5865f2", "#22c55e", "#10b981", "#38bdf8", "#1a9fff",
  "#d97706", "#d4af37", "#e11d48", "#ef4444", "#eab308", "#e2e8f0"
];

const FONT_STACKS = {
  custom: '"Segoe UI", system-ui, sans-serif',
  system: '"Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, sans-serif',
  discord: '"gg sans", "Inter", "Noto Sans", "Segoe UI", "Helvetica Neue", Arial, sans-serif',
  grotesque: '"Aptos", "Calibri", "Segoe UI", system-ui, sans-serif',
  geometric: '"Bahnschrift", "DIN Alternate", "Trebuchet MS", "Segoe UI", sans-serif',
  mono: '"Cascadia Code", "Cascadia Mono", "Consolas", ui-monospace, monospace'
};

const LAYOUT_MODES = ["classic", "discord", "topbar", "dock", "console", "edgesheet", "hub", "rightbar", "floatrail", "focus"];

// FIX #224: 10 distinct vector shapes (zero duplicate recolors) -- 6 Static Matte + 4 Stylized Glow
const ICON_SHAPES = [
  { id: "default", name: "Original Binary", sub: "Compiled default icon", series: "system", bg: "#11151c", fg: "#76b900", glow: "none", glowClr: "#76b900" },
  { id: "silicon_die", name: "Silicon Die", sub: "Static · Chip & 12 pins", series: "static", bg: "#101318", fg: "#e2e8f0", glow: "none", glowClr: "#94a3b8" },
  { id: "reticle", name: "Tactical Reticle", sub: "Static · 4-blade crosshair", series: "static", bg: "#0c1015", fg: "#f43f5e", glow: "none", glowClr: "#f43f5e" },
  { id: "dual_slash", name: "Dual Slash", sub: "Static · Angled twin blades", series: "static", bg: "#12151c", fg: "#76b900", glow: "none", glowClr: "#76b900" },
  { id: "telemetry_bars", name: "Signal Columns", sub: "Static · Stepped bars", series: "static", bg: "#0e131a", fg: "#38bdf8", glow: "none", glowClr: "#38bdf8" },
  { id: "dpad", name: "Directional Cross", sub: "Static · Flat D-pad mark", series: "static", bg: "#141210", fg: "#f59e0b", glow: "none", glowClr: "#f59e0b" },
  { id: "pixel_grid", name: "Matrix Block", sub: "Static · 8x8 pixel emblem", series: "static", bg: "#0a0c10", fg: "#cbd5e1", glow: "none", glowClr: "#cbd5e1" },
  { id: "cyber_zm", name: "Cyber Monogram", sub: "Glow · Angular ZM ligature", series: "glow", bg: "#090f14", fg: "#a3e635", glow: "soft", glowClr: "#76b900" },
  { id: "overclock_bolt", name: "Overclock Bolt", sub: "Glow · Split voltage blade", series: "glow", bg: "#120c08", fg: "#fde047", glow: "neon", glowClr: "#f59e0b" },
  { id: "reactor_core", name: "Reactor Core", sub: "Glow · Hex energy nucleus", series: "glow", bg: "#071019", fg: "#7dd3fc", glow: "neon", glowClr: "#0ea5e9" },
  { id: "apex_crest", name: "Apex Crest", sub: "Glow · Winged striker shield", series: "glow", bg: "#130910", fg: "#fda4af", glow: "soft", glowClr: "#e11d48" }
];

const NAV_ICONS = {
  home: '<path d="M3 9.5L12 3l9 6.5V20a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1V9.5z"/>',
  games: '<rect x="2" y="6" width="20" height="12" rx="3"/><line x1="6" y1="12" x2="10" y2="12"/><line x1="8" y1="10" x2="8" y2="14"/><circle cx="15.5" cy="12.5" r="1"/><circle cx="18" cy="10.5" r="1"/>',
  offline: '<path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>',
  web: '<circle cx="12" cy="12" r="9"/><line x1="3.6" y1="9" x2="20.4" y2="9"/><line x1="3.6" y1="15" x2="20.4" y2="15"/>',
  guide: '<circle cx="12" cy="12" r="9"/><path d="M9.5 9a2.5 2.5 0 0 1 5 0c0 1.5-2.5 2-2.5 3.5"/><circle cx="12" cy="16.8" r="0.8" fill="currentColor"/>',
  perf: '<path d="M13 2L3 14h9l-1 8 10-12h-9l1-8z"/>',
  ping: '<polyline points="22 12 18 12 15 21 9 3 6 12 2 12"/>',
  customize: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.08a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>',
  search: '<circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/>'
};

// FIX #224 (Choice 1B): Groups of tabs & sub-tabs that share a common purpose
const NAV_GROUPS = [
  {
    id: "grp_games",
    label: "Games & Repacks",
    icon: NAV_ICONS.games,
    pages: ["games", "offline"],
    items: [
      { label: "My Games", desc: "Installed PC games & power modes", page: "games", sub: "" },
      { label: "Offline Library", desc: "Story & single-player backlog", page: "offline", sub: "rw:library" },
      { label: "Repack Watch", desc: "Release status & direct links", page: "offline", sub: "rw:watch" }
    ]
  },
  {
    id: "grp_companion",
    label: "Web & Guide",
    icon: NAV_ICONS.web,
    pages: ["web", "guide"],
    includePinnedSites: true,
    items: [
      { label: "Websites", desc: "Docked & floating browser", page: "web", sub: "" },
      { label: "Guide AI", desc: "Spoiler-free walkthrough helper", page: "guide", sub: "" }
    ]
  },
  {
    id: "grp_perf",
    label: "System & Network",
    icon: NAV_ICONS.perf,
    pages: ["perf", "ping"],
    items: [
      { label: "Perf, HUD & Clips", desc: "Telemetry, overlay & auto-clipper", page: "perf", sub: "" },
      { label: "Ping Tester", desc: "Live game server latency check", page: "ping", sub: "" }
    ]
  },
  {
    id: "grp_config",
    label: "Personalize",
    icon: NAV_ICONS.customize,
    pages: ["customize"],
    bottom: true,
    items: [
      { label: "Themes & Surface", desc: "Palettes, geometry & local background", page: "customize", sub: "cz:themes" },
      { label: "Layouts & Fonts", desc: "10 workspace layouts & typography", page: "customize", sub: "cz:layout" },
      { label: "Wallpapers", desc: "Static HD & focus-paused live video", page: "customize", sub: "cz:wallpapers" },
      { label: "App Icon & System", desc: "Custom icon studio & startup options", page: "customize", sub: "cz:icon" }
    ]
  }
];

const PAGE_TITLES = {
  home: "Home",
  games: "My Games",
  offline: "Offline & Repacks",
  web: "Websites",
  guide: "Guide AI",
  perf: "Perf & Clips",
  ping: "Ping Tester",
  customize: "Customize"
};

const UI_DEFAULTS = {
  userName: "Player", badge: "ZM CORE", customGreeting: "",
  themeId: "geforce", accent: "#76b900", bg: "#090d14", radius: 10, density: "normal", fontScale: 100,
  borderStrength: 10, surfaceLift: 1, layoutMode: "classic", groupDrawerPinned: false,
  fontPreset: "system", tabStyle: "pill", cardFinish: "matte",
  customFont: "", ownFontFile: false, appIconId: "default", customIconPreview: "", iconColorMode: "preset",
  iconFg: "#76b900", iconBg: "#11151c", iconGlow: "none", iconGlowColor: "#76b900", iconTile: "squircle",
  autostart: false, closeToTray: true, pinnedTop: false, miniMode: false,
  useWallpaper: false, wallpaperKind: "image", wallpaperDataUrl: "", liveWallpaperName: "", livePauseMode: "focus",
  wallpaperDim: 72, wallpaperBlur: 4, extractedPalette: [], customThemes: []
};
const NUMERIC = ["radius", "fontScale", "borderStrength", "surfaceLift", "wallpaperDim", "wallpaperBlur"];

const CSS = [
  ".s5-sb { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:10px; }",
  ".s5-r { display:flex; flex-wrap:wrap; align-items:center; gap:6px; }",
  ".s5-c { display:flex; flex-direction:column; gap:10px; }",
  "html { background:var(--bg-base,#090d14); }",
  "body, button, input, select, textarea { font-family:var(--font-sans, 'Segoe UI', system-ui, sans-serif); }",
  "body { font-size:var(--font-size, 13px); }",
  "body.zm-font-discord { letter-spacing:-0.008em; }",

  "/* Static & Live Wallpaper Stage (#219/#225) */",
  "body.has-wallpaper { background:transparent !important; }",
  "#zm-wp-stage { position:fixed; inset:0; z-index:-1; pointer-events:none; overflow:hidden; display:none; }",
  "body.has-wallpaper #zm-wp-stage { display:block; }",
  "#zm-wp-img { position:absolute; inset:-36px; background-size:cover; background-position:center; filter:blur(var(--wp-blur,4px)); transform:scale(1.05); display:none; }",
  "body.has-static-wallpaper #zm-wp-img { display:block; }",
  "#zm-wp-video { position:absolute; inset:-18px; width:calc(100% + 36px); height:calc(100% + 36px); object-fit:cover; filter:var(--wp-video-filter,none); transform:translateZ(0); display:none; pointer-events:none; }",
  "body.has-live-wallpaper #zm-wp-video { display:block; }",
  "#zm-wp-dimmer { position:absolute; inset:0; background:var(--bg-base,#090d14); opacity:var(--wp-dim,0.72); }",
  "body.has-wallpaper #app, body.has-wallpaper .workspace, body.has-wallpaper .stage, body.has-wallpaper .page { background:transparent !important; }",
  "body.has-wallpaper .sidebar, body.has-wallpaper .topbar, body.has-wallpaper .footbar, body.has-wallpaper #zm-grp-rail, body.has-wallpaper #zm-grp-drawer, body.has-wallpaper #zm-console-bar, body.has-wallpaper #zm-edge-sheet { background:rgba(8,11,17,0.74) !important; backdrop-filter:none !important; }",
  "body.has-wallpaper .card { background:rgba(14,19,29,0.78) !important; backdrop-filter:none !important; }",

  "/* Surface Finishes */",
  "body.zm-finish-flat .card { box-shadow:none !important; background:var(--bg-card) !important; }",
  "body.zm-finish-elevated .card { box-shadow:0 6px 18px rgba(0,0,0,0.30); }",
  "body.zm-finish-tinted .card { background:linear-gradient(180deg, rgba(var(--accent-rgb),0.045), rgba(var(--bg-card-rgb),0.97)) !important; }",

  "/* Tab Indicator Styles */",
  "body.zm-tabs-discord #nav-tabs-box .nav-btn { border-radius:6px !important; border:1px solid transparent !important; background:transparent !important; color:var(--ink-soft); font-weight:500; box-shadow:none !important; }",
  "body.zm-tabs-discord #nav-tabs-box .nav-btn:hover { background:rgba(255,255,255,0.045) !important; color:var(--ink); }",
  "body.zm-tabs-discord #nav-tabs-box .nav-btn.active { background:rgba(255,255,255,0.085) !important; color:#f8fafc !important; font-weight:600; }",
  "body.zm-tabs-discord #nav-tabs-box .nav-btn.active svg { color:var(--accent) !important; }",
  "body.zm-tabs-underline #nav-tabs-box .nav-btn { border-radius:0 !important; border:none !important; border-left:2px solid transparent !important; background:transparent !important; box-shadow:none !important; }",
  "body.zm-tabs-underline #nav-tabs-box .nav-btn.active { border-left-color:var(--accent) !important; background:rgba(255,255,255,0.04) !important; color:var(--ink) !important; }",
  "body.zm-tabs-minimal #nav-tabs-box .nav-btn { border-color:transparent !important; background:transparent !important; box-shadow:none !important; opacity:0.72; }",
  "body.zm-tabs-minimal #nav-tabs-box .nav-btn:hover { opacity:0.95; background:rgba(255,255,255,0.03) !important; }",
  "body.zm-tabs-minimal #nav-tabs-box .nav-btn.active { opacity:1; color:var(--accent) !important; font-weight:700; }",

  "/* Hide custom layout mounts by default */",
  "#zm-grp-rail, #zm-grp-drawer, #zm-bottom-dock, #zm-console-bar, #zm-edge-trigger, #zm-edge-sheet, #zm-hub-crumb, #zm-hub-launchpad { display:none; }",
  "#sidebar .rail-brand-row [data-shell='win'][data-arg='tray'] { display:none !important; }",

  "/* 2. LAYOUT: Grouped Rail + Auto-Closing Drawer (1B -- hides #sidebar completely) */",
  "body.zm-layout-discord .workspace { display:flex !important; flex-direction:row !important; }",
  "body.zm-layout-discord #sidebar { display:none !important; }",
  "body.zm-layout-discord #zm-grp-rail { display:flex; flex-direction:column; align-items:center; gap:7px; width:56px; flex:0 0 56px; padding:10px 0; background:var(--dc-rail-bg,#0c0e13); border-right:1px solid var(--line); user-select:none; z-index:8; }",
  ".grp-rail-btn { position:relative; width:38px; height:38px; border-radius:11px; border:1px solid rgba(255,255,255,0.07); background:rgba(255,255,255,0.035); color:var(--ink-soft); display:flex; align-items:center; justify-content:center; cursor:pointer; padding:0; transition:background 0.12s ease, color 0.12s ease, border-color 0.12s ease; }",
  ".grp-rail-btn:hover { background:rgba(255,255,255,0.085); color:#f8fafc; border-color:rgba(255,255,255,0.16); }",
  ".grp-rail-btn.active { background:rgba(var(--accent-rgb),0.14); color:#f8fafc; border-color:rgba(var(--accent-rgb),0.45); }",
  ".grp-rail-btn.active svg { color:var(--accent); }",
  ".grp-rail-btn.open { background:rgba(255,255,255,0.11); color:#fff; }",
  ".grp-rail-btn::before { content:''; position:absolute; left:-9px; width:3px; height:0; border-radius:0 3px 3px 0; background:var(--accent); transition:height 0.12s ease; }",
  ".grp-rail-btn:hover::before { height:12px; }",
  ".grp-rail-btn.active::before { height:22px; }",
  ".grp-rail-sep { width:24px; height:1px; background:var(--line); margin:2px 0; flex-shrink:0; }",
  ".grp-rail-spacer { flex:1 1 auto; }",
  "body.zm-layout-discord #zm-grp-drawer.open { display:flex; flex-direction:column; width:196px; flex:0 0 196px; background:var(--dc-chan-bg,#12161e); border-right:1px solid var(--line); padding:10px 8px; gap:4px; overflow-y:auto; z-index:7; }",
  ".grp-drw-head { display:flex; align-items:center; justify-content:space-between; gap:6px; padding:2px 4px 8px 4px; border-bottom:1px solid var(--line); margin-bottom:4px; }",
  ".grp-drw-title { font-size:11px; font-weight:800; letter-spacing:0.05em; text-transform:uppercase; color:var(--ink-soft); }",
  ".grp-drw-item { width:100%; text-align:left; background:transparent; border:1px solid transparent; border-radius:7px; padding:7px 9px; color:var(--ink); cursor:pointer; display:flex; flex-direction:column; gap:2px; }",
  ".grp-drw-item:hover { background:rgba(255,255,255,0.05); }",
  ".grp-drw-item.active { background:rgba(var(--accent-rgb),0.12); border-color:rgba(var(--accent-rgb),0.38); }",
  ".grp-drw-item-lbl { font-size:12.5px; font-weight:600; }",
  ".grp-drw-item.active .grp-drw-item-lbl { color:var(--accent); }",
  ".grp-drw-item-sub { font-size:10.5px; color:var(--ink-muted); }",

  "/* 3. LAYOUT: Compact Top Bar */",
  "body.zm-layout-topbar .workspace { display:flex !important; flex-direction:column !important; }",
  "body.zm-layout-topbar #sidebar { width:100% !important; min-width:0 !important; max-width:100% !important; height:auto !important; display:flex !important; flex-direction:row !important; flex-wrap:wrap !important; align-items:center !important; justify-content:flex-start !important; gap:5px 7px !important; padding:5px 12px !important; border-right:none !important; border-bottom:1px solid var(--line) !important; overflow:hidden !important; flex-shrink:0 !important; }",
  "body.zm-layout-topbar .rail-head { display:flex !important; flex-direction:row !important; align-items:center !important; gap:6px !important; margin:0 !important; padding:0 6px 0 0 !important; border-right:1px solid var(--line) !important; width:auto !important; flex:0 0 auto !important; }",
  "body.zm-layout-topbar .rail-brand-row { display:none !important; }",
  "body.zm-layout-topbar .search-pill { width:30px !important; min-width:30px !important; max-width:30px !important; height:30px !important; padding:0 !important; margin:0 !important; border-radius:7px !important; display:inline-flex !important; align-items:center !important; justify-content:center !important; flex:0 0 30px !important; }",
  "body.zm-layout-topbar .search-pill .search-label-wrap, body.zm-layout-topbar .search-pill .kbd { display:none !important; }",
  "body.zm-layout-topbar #nav-tabs-box { display:flex !important; flex-direction:row !important; flex-wrap:wrap !important; align-items:center !important; width:auto !important; flex:1 1 auto !important; gap:3px !important; margin:0 !important; }",
  "body.zm-layout-topbar #nav-tabs-box .nav-btn { width:auto !important; height:30px !important; padding:0 9px !important; gap:6px !important; font-size:12px !important; white-space:nowrap !important; flex:0 0 auto !important; }",
  "body.zm-layout-topbar #nav-tabs-box .nav-btn svg { width:14px !important; height:14px !important; }",
  "body.zm-layout-topbar #nav-tabs-box .nav-btn .nav-text { display:inline !important; opacity:1 !important; }",
  "body.zm-layout-topbar .nav-sec-label, body.zm-layout-topbar #rail-pins, body.zm-layout-topbar .nav-spacer, body.zm-layout-topbar [data-shell='rail'] { display:none !important; }",
  "body.zm-layout-topbar main.stage { flex:1 !important; width:100% !important; min-height:0 !important; }",

  "/* Text scale: most sizes are fixed pixels, so the whole page is scaled. Websites are left alone. */",
  ".page:not(#page-web), .sidebar, .modal-box, #zm-grp-rail, #zm-grp-drawer, #zm-bottom-dock, #zm-console-bar, #zm-edge-sheet, #zm-hub-crumb { zoom:var(--ui-zoom, 1); }",
  "/* Cleaner Compact Top Bar: one row, underline for the open tab */",
  "body.zm-layout-topbar #sidebar { flex-wrap:nowrap !important; height:42px !important; min-height:42px !important; padding:0 12px !important; gap:8px !important; }",
  "body.zm-layout-topbar .rail-head { border-bottom:none !important; padding:0 10px 0 0 !important; }",
  "body.zm-layout-topbar #nav-tabs-box { flex-wrap:nowrap !important; align-self:stretch !important; align-items:stretch !important; min-width:0 !important; gap:2px !important; overflow-x:auto !important; scrollbar-width:none; }",
  "body.zm-layout-topbar #nav-tabs-box::-webkit-scrollbar { display:none; }",
  "body.zm-layout-topbar #nav-tabs-box .nav-btn { height:auto !important; padding:0 12px !important; border:none !important; border-bottom:2px solid transparent !important; border-radius:0 !important; background:transparent !important; box-shadow:none !important; }",
  "body.zm-layout-topbar #nav-tabs-box .nav-btn:hover { background:rgba(255,255,255,0.04) !important; }",
  "body.zm-layout-topbar #nav-tabs-box .nav-btn.active { border-bottom-color:var(--accent) !important; color:var(--ink) !important; font-weight:700; }",
  "@media (max-width: 960px) { body.zm-layout-topbar #nav-tabs-box .nav-btn:not(.active) .nav-text { display:none !important; } }",
  "/* 8. LAYOUT: Right Sidebar */",
  "body.zm-layout-rightbar .workspace { display:flex !important; flex-direction:row-reverse !important; }",
  "body.zm-layout-rightbar #sidebar { border-right:none !important; border-left:1px solid var(--line) !important; }",
  "/* 9. LAYOUT: Floating Icon Rail */",
  "body.zm-layout-floatrail .workspace { display:flex !important; flex-direction:row !important; }",
  "body.zm-layout-floatrail #sidebar { width:58px !important; min-width:58px !important; margin:10px 0 10px 10px; padding:8px 5px !important; align-items:center !important; border:1px solid var(--line) !important; border-radius:16px; }",
  "body.zm-layout-floatrail #sidebar .nav-text, body.zm-layout-floatrail #sidebar .nav-sec-label, body.zm-layout-floatrail #sidebar .rail-brand-row, body.zm-layout-floatrail #sidebar .search-label-wrap, body.zm-layout-floatrail #sidebar .kbd { display:none !important; }",
  "body.zm-layout-floatrail #sidebar .nav-btn, body.zm-layout-floatrail #sidebar .search-pill { width:40px !important; height:36px !important; padding:0 !important; justify-content:center !important; }",
  "/* 10. LAYOUT: Centered Focus */",
  "body.zm-layout-focus .page.active:not(#page-web) { width:100%; max-width:1080px; margin:0 auto; }",

  "/* 4. LAYOUT: Bottom Floating Dock (2A) */",
  "body.zm-layout-dock .workspace { display:flex !important; flex-direction:column !important; }",
  "body.zm-layout-dock #sidebar { display:none !important; }",
  "body.zm-layout-dock main.stage { flex:1 !important; width:100% !important; min-height:0 !important; }",
  "body.zm-layout-dock #zm-bottom-dock { display:flex; align-items:center; justify-content:center; padding:5px 10px; border-top:1px solid var(--line); background:var(--panel); flex-shrink:0; z-index:10; }",
  ".dock-capsule { display:inline-flex; align-items:center; gap:5px; padding:4px 8px; border-radius:12px; background:rgba(0,0,0,0.28); border:1px solid var(--line); flex-wrap:wrap; }",
  ".dock-btn { height:32px; padding:0 10px; border-radius:8px; border:1px solid transparent; background:transparent; color:var(--ink-soft); font-size:12px; font-weight:600; display:inline-flex; align-items:center; gap:6px; cursor:pointer; }",
  ".dock-btn:hover { background:rgba(255,255,255,0.06); color:#fff; }",
  ".dock-btn.active { background:rgba(var(--accent-rgb),0.15); border-color:rgba(var(--accent-rgb),0.45); color:#fff; }",
  ".dock-btn.active svg { color:var(--accent); }",

  "/* 5. LAYOUT: Console Header Bar (2B) */",
  "body.zm-layout-console .workspace { display:flex !important; flex-direction:column !important; }",
  "body.zm-layout-console #sidebar { display:none !important; }",
  "body.zm-layout-console #zm-console-bar { display:flex; align-items:center; justify-content:space-between; gap:8px; padding:5px 12px; background:var(--panel); border-bottom:1px solid var(--line); flex-shrink:0; flex-wrap:wrap; }",
  "body.zm-layout-console main.stage { flex:1 !important; width:100% !important; min-height:0 !important; }",
  ".con-pill { height:28px; padding:0 9px; border-radius:6px; border:1px solid transparent; background:transparent; color:var(--ink-soft); font-size:11.5px; font-weight:600; display:inline-flex; align-items:center; gap:5px; cursor:pointer; }",
  ".con-pill:hover { background:rgba(255,255,255,0.055); color:var(--ink); }",
  ".con-pill.active { background:rgba(255,255,255,0.09); border-color:var(--line); color:var(--accent); font-weight:700; }",

  "/* 6. LAYOUT: Auto-Hide Edge Sheet (2C) */",
  "body.zm-layout-edgesheet .workspace { display:flex !important; flex-direction:row !important; }",
  "body.zm-layout-edgesheet #sidebar { display:none !important; }",
  "body.zm-layout-edgesheet #zm-edge-trigger { display:flex; flex-direction:column; align-items:center; justify-content:center; width:12px; flex:0 0 12px; background:rgba(0,0,0,0.22); border-right:1px solid var(--line); cursor:pointer; user-select:none; }",
  "body.zm-layout-edgesheet #zm-edge-trigger:hover { background:rgba(var(--accent-rgb),0.16); }",
  ".edge-handle { width:3px; height:38px; border-radius:3px; background:rgba(255,255,255,0.28); }",
  "body.zm-layout-edgesheet #zm-edge-trigger:hover .edge-handle { background:var(--accent); }",
  "body.zm-layout-edgesheet #zm-edge-sheet.open { display:flex; flex-direction:column; width:196px; flex:0 0 196px; background:var(--panel); border-right:1px solid var(--line); padding:10px 8px; gap:4px; overflow-y:auto; }",
  "body.zm-layout-edgesheet main.stage { flex:1 !important; min-width:0 !important; }",

  "/* 7. LAYOUT: Hub Launchpad / Breadcrumb Mode (2D) */",
  "body.zm-layout-hub .workspace { display:flex !important; flex-direction:column !important; }",
  "body.zm-layout-hub #sidebar { display:none !important; }",
  "body.zm-layout-hub main.stage { flex:1 !important; width:100% !important; min-height:0 !important; }",
  "body.zm-layout-hub #zm-hub-crumb.show { display:flex; align-items:center; justify-content:space-between; gap:8px; padding:6px 12px; background:var(--panel); border-bottom:1px solid var(--line); flex-shrink:0; flex-wrap:wrap; }",
  "body.zm-layout-hub #zm-hub-launchpad { display:grid; grid-template-columns:repeat(auto-fill,minmax(145px,1fr)); gap:8px; margin-bottom:10px; }",
  ".hub-tile { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:var(--radius); padding:10px 11px; cursor:pointer; display:flex; align-items:center; gap:9px; text-align:left; color:var(--ink); }",
  ".hub-tile:hover { border-color:var(--accent); background:rgba(var(--accent-rgb),0.08); }",
  ".hub-tile svg { color:var(--accent); flex-shrink:0; }",

  "/* Customize Page Grids & Controls */",
  ".s5-grid-themes { display:grid; grid-template-columns:repeat(auto-fill,minmax(174px,1fr)); gap:8px; }",
  ".th-card { background:rgba(255,255,255,0.025); border:1px solid var(--line); border-radius:var(--radius); padding:9px 10px; cursor:pointer; display:flex; flex-direction:column; gap:6px; }",
  ".th-card:hover { border-color:rgba(255,255,255,0.24); background:rgba(255,255,255,0.04); }",
  ".th-card.active { border-color:var(--accent); background:rgba(255,255,255,0.045); }",
  ".th-preview { height:30px; border-radius:calc(var(--radius)*0.55); display:flex; align-items:center; justify-content:space-between; padding:0 9px; border:1px solid rgba(255,255,255,0.09); }",
  ".th-dot { width:11px; height:11px; border-radius:3px; }",
  ".acc-dot { width:22px; height:22px; border-radius:5px; border:1px solid rgba(255,255,255,0.18); cursor:pointer; padding:0; }",
  ".acc-dot.active { border:2px solid #fff; }",
  ".photo-drop { border:1px dashed rgba(255,255,255,0.22); border-radius:var(--radius); padding:12px; background:rgba(255,255,255,0.02); display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:10px; }",
  ".pal-swatch { height:28px; min-width:58px; padding:0 8px; border-radius:6px; border:1px solid rgba(255,255,255,0.2); cursor:pointer; font-family:var(--font-mono); font-size:10.5px; font-weight:700; color:#fff; }",
  ".clr-inp { width:30px; height:25px; border:none; background:none; cursor:pointer; padding:0; }",

  "/* Layout Cards */",
  ".lay-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(200px,1fr)); gap:9px; }",
  ".lay-card { background:rgba(255,255,255,0.025); border:1px solid var(--line); border-radius:var(--radius); padding:10px 11px; cursor:pointer; display:flex; flex-direction:column; gap:7px; text-align:left; color:var(--ink); }",
  ".lay-card:hover { border-color:rgba(255,255,255,0.24); }",
  ".lay-card.active { border-color:var(--accent); background:rgba(var(--accent-rgb),0.07); }",
  ".lay-mock { height:50px; border-radius:6px; background:rgba(0,0,0,0.36); border:1px solid var(--line); display:flex; overflow:hidden; }",

  "/* Wallpaper Cards */",
  ".wp-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(min(100%,246px),1fr)); gap:10px; }",
  ".wp-card { background:rgba(255,255,255,0.025); border:1px solid var(--line); border-radius:var(--radius); overflow:hidden; display:flex; flex-direction:column; }",
  ".wp-card:hover { border-color:rgba(255,255,255,0.24); }",
  ".wp-media { position:relative; width:100%; aspect-ratio:16/9; background:#070a0f; overflow:hidden; }",
  ".wp-thumb-img { width:100%; height:100%; object-fit:cover; display:block; }",
  ".wp-thumb-img.broken { opacity:0.15; }",
  ".wp-tag { position:absolute; top:7px; left:7px; padding:2px 7px; border-radius:4px; font-size:10px; font-weight:700; background:rgba(9,12,17,0.88); border:1px solid rgba(255,255,255,0.14); color:#e2e8f0; }",
  ".wp-tag.live { color:#fbbf24; border-color:rgba(251,191,36,0.5); }",
  ".wp-res { position:absolute; bottom:7px; right:7px; padding:2px 6px; border-radius:4px; font-size:9.5px; font-family:var(--font-mono); font-weight:700; background:rgba(9,12,17,0.88); color:#cbd5e1; }",
  ".wp-body { padding:9px 10px; display:flex; flex-direction:column; gap:7px; flex:1; }",

  "/* Custom Icon Studio */",
  ".ico-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(175px,1fr)); gap:8px; }",
  ".ico-card { background:rgba(255,255,255,0.025); border:1px solid var(--line); border-radius:var(--radius); padding:9px 10px; cursor:pointer; display:flex; align-items:center; gap:10px; text-align:left; color:var(--ink); }",
  ".ico-card:hover { border-color:rgba(255,255,255,0.24); background:rgba(255,255,255,0.04); }",
  ".ico-card.active { border-color:var(--accent); background:rgba(var(--accent-rgb),0.08); }",
  ".ico-img { width:40px; height:40px; border-radius:9px; flex-shrink:0; display:block; }"
].join("\n");

const $ = (id) => document.getElementById(id);
const escH = (s) => (typeof window.esc === "function"
  ? window.esc(s)
  : String(s == null ? "" : s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/\x27/g, "&#39;"));
const note = (m) => { if (typeof window.setStatus === "function") window.setStatus(m); };
const clamp = (v, lo, hi, dflt) => { const n = Number(v); return Math.max(lo, Math.min(hi, (v == null || v === "" || isNaN(n)) ? dflt : n)); };
const isHex = (v) => /^#[0-9a-fA-F]{6}$/.test(String(v || ""));
const safeHex = (v, dflt) => (isHex(v) ? String(v) : dflt);
const isDataImage = (v) => /^data:image\/[a-z0-9+.-]+;base64,[A-Za-z0-9+/=]+$/i.test(String(v || ""));
const rgbOf = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const hexOf = (r, g, b) => "#" + [r, g, b].map((v) => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, "0")).join("");

const tryRust = async (cmd, args) => {
  const r = await window.rustTry(cmd, args);
  if (r && r.ok) return { ok: true, value: r.value, error: "" };
  const e = r && r.error;
  return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};

let czSubTab = "themes"; // "themes" | "layout" | "wallpapers" | "icon"
let openGroupId = ""; // active drawer group in 1B Grouped Rail layout
let edgeSheetOpen = false; // hover/click drawer state in 2C Edge Sheet layout
let wpQuery = "";
let wpFilter = "all";
let wpRes = "1920x1080";
let wpPage = 1;
let wpMoreBusy = false;
let wpItems = [];
let wpBusy = false;
let wpWorkingIdx = -1;
let iconBusy = false;
let iconPreviewCache = {};

const LOOK_KEYS = ["themeId", "accent", "bg", "radius", "density", "fontScale", "borderStrength", "surfaceLift", "layoutMode", "fontPreset", "tabStyle", "cardFinish"];
let lastLook = "";
const undoStack = [];

// FIX #225: live video wallpaper session state
let activeLiveStreamUrl = "";
let appHasFocus = document.hasFocus ? document.hasFocus() : true;
let liveStatusLabel = "Idle";

function ensureUi() {
  if (!state.ui || typeof state.ui !== "object") state.ui = {};
  Object.keys(UI_DEFAULTS).forEach((k) => {
    if (state.ui[k] == null || typeof state.ui[k] !== typeof UI_DEFAULTS[k]) {
      state.ui[k] = JSON.parse(JSON.stringify(UI_DEFAULTS[k]));
    }
  });
  if (!LAYOUT_MODES.includes(state.ui.layoutMode)) state.ui.layoutMode = "classic";
  if (!(state.ui.fontPreset in FONT_STACKS)) state.ui.fontPreset = "system";
  if (!["pill", "discord", "underline", "minimal"].includes(state.ui.tabStyle)) state.ui.tabStyle = "pill";
  if (!["matte", "tinted", "elevated", "flat"].includes(state.ui.cardFinish)) state.ui.cardFinish = "matte";
  if (!["preset", "custom"].includes(state.ui.iconColorMode)) state.ui.iconColorMode = "preset";
  if (!["none", "soft", "neon"].includes(state.ui.iconGlow)) state.ui.iconGlow = "none";
  if (!["squircle", "sharp", "circle"].includes(state.ui.iconTile)) state.ui.iconTile = "squircle";
  if (!["image", "video"].includes(state.ui.wallpaperKind)) state.ui.wallpaperKind = "image";
  if (!["focus", "tray"].includes(state.ui.livePauseMode)) state.ui.livePauseMode = "focus";
  return state.ui;
}

const customThemes = () =>
  (Array.isArray(state.ui.customThemes) ? state.ui.customThemes : []).filter((t) => t && isHex(t.accent) && isHex(t.bg));

function ensureGuideTabOrder() {
  const navBox = $("nav-tabs-box");
  if (!navBox) return;
  const guideBtn = navBox.querySelector('.nav-btn[data-page="guide"]');
  const custBtn = navBox.querySelector('.nav-btn[data-page="customize"]');
  if (guideBtn && custBtn && guideBtn.nextElementSibling !== custBtn) {
    navBox.insertBefore(guideBtn, custBtn);
  }
}

function activeNavPages() {
  const list = ["home", "games", "offline", "web"];
  if ($("page-guide")) list.push("guide");
  list.push("perf", "ping", "customize");
  return list;
}

// ======================= LIVE WALLPAPER PLAYBACK CONTROLLER (#225) =======================

function isCoveredByDockedWebsite() {
  return state.activePage === "web" && Boolean(state.activeSiteId);
}

// FIX #279: the video was read from disk again at every loop, which caused the small freeze.
// It is now kept in memory. Files over 90 MB still play from disk.
let liveBlobUrl = "";
let liveBlobFor = "";
function dropLiveBlob() {
  if (liveBlobUrl) URL.revokeObjectURL(liveBlobUrl);
  liveBlobUrl = "";
  liveBlobFor = "";
}
const livePlayUrl = () => (liveBlobUrl && liveBlobFor === activeLiveStreamUrl ? liveBlobUrl : activeLiveStreamUrl);

async function keepLiveVideoInMemory() {
  const url = activeLiveStreamUrl;
  if (!url || liveBlobFor === url) return;
  dropLiveBlob();
  liveBlobFor = url;
  try {
    const res = await fetch(url);
    if (!res.ok || Number(res.headers.get("content-length")) > 90 * 1024 * 1024) {
      if (res.body) res.body.cancel();
      return;
    }
    const blob = await res.blob();
    if (liveBlobFor !== url || liveBlobUrl) return;
    liveBlobUrl = URL.createObjectURL(blob);
    syncLiveVideoPlayback();
  } catch (e) { console.warn("[ZM Wallpaper] playing from disk instead", e); }
}

function syncLiveVideoPlayback() {
  const ui = ensureUi();
  const vid = $("zm-wp-video");
  if (!vid) return;

  const wantLive = Boolean(ui.useWallpaper && ui.wallpaperKind === "video" && activeLiveStreamUrl);
  document.body.classList.toggle("has-live-wallpaper", wantLive);

  if (!wantLive) {
    dropLiveBlob();
    if (vid.getAttribute("src")) {
      vid.pause();
      vid.removeAttribute("src");
      vid.load();
    }
    liveStatusLabel = "Off";
    return;
  }

  const hidden = Boolean(document.hidden || document.visibilityState === "hidden");
  if (hidden) {
    // Release WebView2 hardware video decoder memory while minimized or in tray
    if (vid.getAttribute("src")) {
      vid.pause();
      vid.removeAttribute("src");
      vid.load();
    }
    liveStatusLabel = "Paused (Minimized / Tray)";
    return;
  }

  keepLiveVideoInMemory();
  if (vid.getAttribute("src") !== livePlayUrl()) {
    vid.setAttribute("src", livePlayUrl());
    vid.muted = true;
    vid.loop = true;
  }

  const covered = isCoveredByDockedWebsite();
  const pauseOnBlur = ui.livePauseMode === "focus" && !appHasFocus;

  if (covered) {
    if (!vid.paused) vid.pause();
    liveStatusLabel = "Paused (Website Open)";
  } else if (pauseOnBlur) {
    if (!vid.paused) vid.pause();
    liveStatusLabel = "Paused (Unfocused — 0% GPU)";
  } else {
    liveStatusLabel = "Playing";
    const p = vid.play();
    if (p && typeof p.catch === "function") p.catch(() => {});
  }

  const badge = $("zm-live-status-pill");
  if (badge) badge.textContent = liveStatusLabel;
}

// Hook called directly by Rust WindowEvent::Focused(true/false) as well as browser focus/blur
window.__zmOnNativeFocus = function (focused) {
  appHasFocus = Boolean(focused);
  syncLiveVideoPlayback();
};

async function reconnectLiveWallpaperOnBoot() {
  if (!window.isRustEngine()) return;
  const ui = ensureUi();
  if (ui.wallpaperKind !== "video") return;
  const r = await tryRust("get_live_wallpaper_stream");
  if (r.ok && r.value && typeof r.value.stream_url === "string" && r.value.stream_url) {
    activeLiveStreamUrl = r.value.stream_url;
    if (r.value.name && !ui.liveWallpaperName) ui.liveWallpaperName = r.value.name;
    applyTheme();
  }
}

// ======================= 7-LAYOUT WORKSPACE SHELL (#224) =======================

function ensureWorkspaceShellDom() {
  const ws = document.querySelector("#app .workspace");
  const sb = $("sidebar");
  const stage = document.querySelector("#app main.stage");
  const homePage = $("page-home");
  if (!ws || !sb || !stage) return;

  if (!$("zm-grp-rail")) {
    const rail = document.createElement("nav");
    rail.id = "zm-grp-rail";
    rail.setAttribute("aria-label", "Feature Groups");
    ws.insertBefore(rail, sb);
  }
  if (!$("zm-grp-drawer")) {
    const drw = document.createElement("aside");
    drw.id = "zm-grp-drawer";
    ws.insertBefore(drw, sb);
  }
  if (!$("zm-console-bar")) {
    const cb = document.createElement("header");
    cb.id = "zm-console-bar";
    ws.insertBefore(cb, stage);
  }
  if (!$("zm-edge-trigger")) {
    const trig = document.createElement("div");
    trig.id = "zm-edge-trigger";
    trig.title = "Hover or click to open navigation";
    trig.innerHTML = '<span class="edge-handle"></span>';
    trig.addEventListener("mouseenter", () => {
      if (state.ui && state.ui.layoutMode === "edgesheet" && !edgeSheetOpen) {
        edgeSheetOpen = true;
        renderWorkspaceLayouts();
        requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
      }
    });
    trig.addEventListener("click", () => {
      edgeSheetOpen = !edgeSheetOpen;
      renderWorkspaceLayouts();
      requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
    });
    ws.insertBefore(trig, stage);
  }
  if (!$("zm-edge-sheet")) {
    const sh = document.createElement("aside");
    sh.id = "zm-edge-sheet";
    sh.addEventListener("mouseleave", () => {
      if (state.ui && state.ui.layoutMode === "edgesheet" && edgeSheetOpen) {
        edgeSheetOpen = false;
        renderWorkspaceLayouts();
        requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
      }
    });
    ws.insertBefore(sh, stage);
  }
  if (!$("zm-hub-crumb")) {
    const hc = document.createElement("div");
    hc.id = "zm-hub-crumb";
    ws.insertBefore(hc, stage);
  }
  if (!$("zm-bottom-dock")) {
    const dk = document.createElement("nav");
    dk.id = "zm-bottom-dock";
    ws.appendChild(dk);
  }
  if (homePage && !$("zm-hub-launchpad")) {
    const lp = document.createElement("div");
    lp.id = "zm-hub-launchpad";
    const hero = $("hero-banner");
    if (hero && hero.nextSibling) homePage.insertBefore(lp, hero.nextSibling);
    else homePage.insertBefore(lp, homePage.firstChild);
  }
}

function groupForPage(pid) {
  const g = NAV_GROUPS.find((x) => x.pages.includes(pid));
  return g ? g.id : "";
}

function renderWorkspaceLayouts() {
  ensureGuideTabOrder();
  ensureWorkspaceShellDom();
  const ui = ensureUi();
  const active = state.activePage || "home";
  const hasGuide = Boolean($("page-guide"));

  if (ui.layoutMode === "discord" && ui.groupDrawerPinned && !openGroupId) {
    openGroupId = groupForPage(active) || "grp_games";
  }

  // 1B: Grouped Rail + Auto-Closing Drawer
  const rail = $("zm-grp-rail");
  const drw = $("zm-grp-drawer");
  if (rail) {
    const topGroups = NAV_GROUPS.filter((g) => !g.bottom);
    const botGroups = NAV_GROUPS.filter((g) => g.bottom);
    const btnSvg = (body) => `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`;

    let html =
      `<button type="button" class="grp-rail-btn ${active === "home" ? "active" : ""}" data-cz="grpHome" title="Home">` +
      btnSvg(NAV_ICONS.home) + `</button><div class="grp-rail-sep"></div>`;

    topGroups.forEach((g) => {
      const isAct = g.pages.includes(active);
      const isOpen = openGroupId === g.id;
      html += `<button type="button" class="grp-rail-btn ${isAct ? "active" : ""} ${isOpen ? "open" : ""}" data-cz="toggleGrp" data-id="${g.id}" title="${escH(g.label)}">${btnSvg(g.icon)}</button>`;
    });

    html += `<div class="grp-rail-spacer"></div>` +
      `<button type="button" class="grp-rail-btn" data-cz="quickJump" title="Quick Jump (Ctrl+K)">${btnSvg(NAV_ICONS.search)}</button>`;

    botGroups.forEach((g) => {
      const isAct = g.pages.includes(active);
      const isOpen = openGroupId === g.id;
      html += `<button type="button" class="grp-rail-btn ${isAct ? "active" : ""} ${isOpen ? "open" : ""}" data-cz="toggleGrp" data-id="${g.id}" title="${escH(g.label)}">${btnSvg(g.icon)}</button>`;
    });
    rail.innerHTML = html;
  }

  if (drw) {
    const grp = ui.layoutMode === "discord" && openGroupId ? NAV_GROUPS.find((g) => g.id === openGroupId) : null;
    drw.classList.toggle("open", Boolean(grp));
    if (grp) {
      const visibleItems = grp.items.filter((it) => it.page !== "guide" || hasGuide);
      let itemsHtml = visibleItems.map((it) => {
        let isItemAct = active === it.page;
        if (isItemAct && it.sub.startsWith("cz:")) {
          isItemAct = czSubTab === it.sub.slice(3);
        }
        return `<button type="button" class="grp-drw-item ${isItemAct ? "active" : ""}" data-cz="grpGo" data-page="${it.page}" data-sub="${it.sub}">` +
          `<span class="grp-drw-item-lbl">${escH(it.label)}</span>` +
          `<span class="grp-drw-item-sub">${escH(it.desc)}</span></button>`;
      }).join("");

      if (grp.includePinnedSites) {
        const pins = (Array.isArray(state.sites) ? state.sites : []).filter((s) => s && s.id && s.name && s.pinned !== false);
        if (pins.length) {
          itemsHtml += `<div style="margin:6px 4px 2px;font-size:10px;font-weight:700;color:var(--ink-muted);text-transform:uppercase;">Pinned Sites</div>` +
            pins.map((s) =>
              `<button type="button" class="grp-drw-item ${active === "web" && state.activeSiteId === s.id ? "active" : ""}" data-cz="openPinSite" data-id="${escH(s.id)}">` +
              `<span class="grp-drw-item-lbl" dir="auto">${escH(s.name)}</span></button>`
            ).join("");
        }
      }

      drw.innerHTML =
        `<div class="grp-drw-head">` +
        `<span class="grp-drw-title">${escH(grp.label)}</span>` +
        `<div class="s5-r" style="gap:3px;">` +
        `<button type="button" class="btn btn-sm ${ui.groupDrawerPinned ? "active" : ""}" style="height:21px;padding:0 6px;font-size:10px;" data-cz="pinGrpDrawer" title="Keep group drawer open">${ui.groupDrawerPinned ? "Pinned" : "Pin"}</button>` +
        `<button type="button" class="icon-btn" style="width:21px;height:21px;" data-cz="closeGrpDrawer" title="Collapse">&times;</button></div></div>` +
        itemsHtml;
    } else {
      drw.innerHTML = "";
    }
  }

  // 2A: Bottom Floating Dock
  const dock = $("zm-bottom-dock");
  if (dock) {
    const pages = activeNavPages();
    dock.innerHTML = `<div class="dock-capsule">` +
      pages.map((pid) =>
        `<button type="button" class="dock-btn ${active === pid ? "active" : ""}" data-cz="goTab" data-val="${pid}">` +
        `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9">${NAV_ICONS[pid] || NAV_ICONS.home}</svg>` +
        `<span>${escH(PAGE_TITLES[pid] || pid)}</span></button>`
      ).join("") +
      `<button type="button" class="dock-btn" data-cz="quickJump" title="Quick Jump (Ctrl+K)">` +
      `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2">${NAV_ICONS.search}</svg></button>` +
      `</div>`;
  }

  // 2B: Console Header Bar
  const cbar = $("zm-console-bar");
  if (cbar) {
    const pages = activeNavPages();
    const clkTxt = ($("live-clock-txt") && $("live-clock-txt").textContent) || "";
    cbar.innerHTML =
      `<div class="s5-r" style="gap:3px;">` +
      pages.map((pid) =>
        `<button type="button" class="con-pill ${active === pid ? "active" : ""}" data-cz="goTab" data-val="${pid}">` +
        `<svg viewBox="0 0 24 24" width="13.5" height="13.5" fill="none" stroke="currentColor" stroke-width="1.9">${NAV_ICONS[pid] || NAV_ICONS.home}</svg>` +
        `<span>${escH(PAGE_TITLES[pid] || pid)}</span></button>`
      ).join("") + `</div>` +
      `<div class="s5-r" style="gap:6px;">` +
      `<button type="button" class="btn btn-sm" style="height:25px;font-size:11px;" data-cz="quickJump">Ctrl+K</button>` +
      `<button type="button" class="btn btn-sm" style="height:25px;font-size:11px;" data-cz="hudToggle">HUD</button>` +
      `<span class="sec-sub" id="zm-console-clock" style="font-family:var(--font-mono);font-size:11px;">${escH(clkTxt && clkTxt !== "--:--" ? clkTxt : "")}</span>` +
      `</div>`;
  }

  // 2C: Auto-Hide Edge Sheet
  const esheet = $("zm-edge-sheet");
  if (esheet) {
    esheet.classList.toggle("open", ui.layoutMode === "edgesheet" && edgeSheetOpen);
    if (ui.layoutMode === "edgesheet" && edgeSheetOpen) {
      const pages = activeNavPages();
      const qjKey = escH((window.ZMHotkeys && window.ZMHotkeys.get().quickJump) || "Ctrl+K");
      esheet.innerHTML =
        `<div class="grp-drw-head"><span class="grp-drw-title">Navigation</span>` +
        `<button type="button" class="btn btn-sm" style="height:21px;padding:0 6px;font-size:10px;" data-cz="quickJump">${qjKey}</button></div>` +
        pages.map((pid) =>
          `<button type="button" class="grp-drw-item ${active === pid ? "active" : ""}" data-cz="edgeGo" data-val="${pid}">` +
          `<span class="grp-drw-item-lbl">${escH(PAGE_TITLES[pid] || pid)}</span></button>`
        ).join("");
    } else {
      esheet.innerHTML = "";
    }
  }

  // 2D: Hub Launchpad & Breadcrumb
  const crumb = $("zm-hub-crumb");
  if (crumb) {
    const showCrumb = ui.layoutMode === "hub" && active !== "home";
    crumb.classList.toggle("show", showCrumb);
    if (showCrumb) {
      crumb.innerHTML =
        `<div class="s5-r" style="gap:8px;">` +
        `<button type="button" class="btn btn-accent btn-sm" style="height:25px;" data-cz="goTab" data-val="home">&larr; Hub</button>` +
        `<span style="font-weight:700;font-size:13px;">${escH(PAGE_TITLES[active] || active)}</span></div>` +
        `<div class="s5-r" style="gap:5px;">` +
        `<button type="button" class="btn btn-sm" style="height:24px;font-size:11px;" data-cz="quickJump">Jump (${escH((window.ZMHotkeys && window.ZMHotkeys.get().quickJump) || "Ctrl+K")})</button>` +
        `<button type="button" class="btn btn-sm" style="height:24px;font-size:11px;" data-cz="goTab" data-val="customize">Customize</button></div>`;
    } else {
      crumb.innerHTML = "";
    }
  }

  const lp = $("zm-hub-launchpad");
  if (lp && ui.layoutMode === "hub") {
    const targets = activeNavPages().filter((p) => p !== "home");
    lp.innerHTML = targets.map((pid) =>
      `<button type="button" class="hub-tile" data-cz="goTab" data-val="${pid}">` +
      `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.9">${NAV_ICONS[pid] || NAV_ICONS.home}</svg>` +
      `<span style="font-weight:700;font-size:12.5px;">${escH(PAGE_TITLES[pid] || pid)}</span></button>`
    ).join("");
  }
}

// ======================= THEME & WALLPAPER STAGE =======================

function applyTheme() {
  const ui = ensureUi();
  if (!lastLook) lastLook = JSON.stringify(lookOf(ui));
  if (!$("zm-s5-css")) {
    const st = document.createElement("style");
    st.id = "zm-s5-css";
    st.textContent = CSS;
    document.head.appendChild(st);
  }
  if (!$("zm-wp-stage")) {
    const stage = document.createElement("div");
    stage.id = "zm-wp-stage";
    stage.innerHTML = '<video id="zm-wp-video" muted loop playsinline preload="metadata"></video><div id="zm-wp-img"></div><div id="zm-wp-dimmer"></div>';
    document.body.appendChild(stage);
  }

  const accent = safeHex(ui.accent, UI_DEFAULTS.accent);
  const bg = safeHex(ui.bg, UI_DEFAULTS.bg);
  const [r, g, b] = rgbOf(bg);
  const lift = clamp(ui.surfaceLift, 0, 4, 1) * 6;
  const panel = hexOf(r + lift, g + lift + 1, b + lift + 3);
  const card = hexOf(r + lift * 2 + 3, g + lift * 2 + 4, b + lift * 2 + 7);
  const elev = hexOf(r + lift * 2 + 14, g + lift * 2 + 16, b + lift * 2 + 21);
  const dcRailBg = hexOf(Math.max(0, r - 4), Math.max(0, g - 4), Math.max(0, b - 4));
  const dcChanBg = hexOf(r + 4, g + 5, b + 7);

  const density = {
    compact: { pad: 8, font: 12.5 },
    normal: { pad: 11, font: 13 },
    spacious: { pad: 15, font: 13.5 },
    relaxed: { pad: 15, font: 13.5 }
  }[ui.density] || { pad: 11, font: 13 };

  const ownFont = ui.ownFontFile ? OWN_FONT_FAMILY : cleanFontName(ui.customFont);
  const fontStack = ui.fontPreset === "custom" && ownFont
    ? '"' + ownFont + '", ' + FONT_STACKS.system
    : (FONT_STACKS[ui.fontPreset] || FONT_STACKS.system);
  const root = document.documentElement.style;
  const vars = {
    "--accent": accent,
    "--accent-rgb": rgbOf(accent).join(", "),
    "--bg-base": bg,
    "--bg-card": card,
    "--bg-card-rgb": rgbOf(card).join(", "),
    "--bg-elev": elev,
    "--bg": bg,
    "--bg-deep": bg,
    "--panel": panel,
    "--surface": card,
    "--card": card,
    "--dc-rail-bg": dcRailBg,
    "--dc-chan-bg": dcChanBg,
    "--font-sans": fontStack,
    "--font-ui": fontStack,
    "--line": "rgba(255, 255, 255, " + (clamp(ui.borderStrength, 4, 28, 10) / 100).toFixed(2) + ")",
    "--radius": clamp(ui.radius, 2, 24, 10) + "px",
    "--pad": density.pad + "px",
    "--font-size": density.font + "px",
    "--ui-zoom": (clamp(ui.fontScale, 80, 130, 100) / 100).toFixed(2),
    "--wp-dim": (clamp(ui.wallpaperDim, 0, 96, 72) / 100).toFixed(2),
    "--wp-blur": clamp(ui.wallpaperBlur, 0, 28, 4) + "px",
    // FIX #279: blurring every video frame is slow, so no blur means no filter at all
    "--wp-video-filter": clamp(ui.wallpaperBlur, 0, 28, 4) > 0 ? "blur(" + clamp(ui.wallpaperBlur, 0, 28, 4) + "px)" : "none"
  };
  Object.keys(vars).forEach((k) => root.setProperty(k, vars[k]));

  LAYOUT_MODES.forEach((m) => document.body.classList.toggle("zm-layout-" + m, ui.layoutMode === m));
  Object.keys(FONT_STACKS).forEach((f) => document.body.classList.toggle("zm-font-" + f, ui.fontPreset === f));
  ["pill", "discord", "underline", "minimal"].forEach((t) => document.body.classList.toggle("zm-tabs-" + t, ui.tabStyle === t));
  ["matte", "tinted", "elevated", "flat"].forEach((c) => document.body.classList.toggle("zm-finish-" + c, ui.cardFinish === c));

  const badgeEl = $("ui-badge");
  if (badgeEl && ui.badge) badgeEl.textContent = String(ui.badge).trim() || "ZM CORE";

  const hasStatic = Boolean(ui.useWallpaper && ui.wallpaperKind === "image" && isDataImage(ui.wallpaperDataUrl));
  const hasLive = Boolean(ui.useWallpaper && ui.wallpaperKind === "video" && activeLiveStreamUrl);
  const anyWp = hasStatic || hasLive;

  document.documentElement.style.background = bg;
  document.body.style.background = anyWp ? "transparent" : bg;
  document.body.classList.toggle("has-wallpaper", anyWp);
  document.body.classList.toggle("has-static-wallpaper", hasStatic);

  const img = $("zm-wp-img");
  const wantImg = hasStatic ? 'url("' + ui.wallpaperDataUrl + '")' : "none";
  if (img && img.dataset.len !== String(wantImg.length) + wantImg.slice(-24)) {
    img.style.backgroundImage = wantImg;
    img.dataset.len = String(wantImg.length) + wantImg.slice(-24);
  }

  syncLiveVideoPlayback();
  renderWorkspaceLayouts();
  requestAnimationFrame(() => { window.dispatchEvent(new Event("resize")); });
}
window.syncExtendedThemeVars = applyTheme;

function commit(msg) {
  trackLook();
  saveState();
  if (typeof window.applyUi === "function") window.applyUi();
  else applyTheme();
  ensureGuideTabOrder();
  if (state.activePage === "customize") renderPage();
  if (msg) note(msg);
}
window.commitUiChange = commit;

function setField(key, value, msg) {
  if (!(key in UI_DEFAULTS)) return;
  if (NUMERIC.includes(key)) value = Number(value);
  if (["accent", "bg", "iconFg", "iconBg", "iconGlowColor"].includes(key) && !isHex(value)) return;
  state.ui[key] = value;
  if (["accent", "bg", "radius", "borderStrength"].includes(key)) state.ui.themeId = "custom";
  if (["iconFg", "iconBg", "iconGlow", "iconGlowColor", "iconTile"].includes(key)) {
    iconPreviewCache = {};
  }
  commit(msg);
}
window.setUiField = setField;

window.applyCuratedTheme = function (id) {
  const t = THEMES.concat(customThemes()).find((x) => x.id === id);
  if (!t) return;
  Object.assign(state.ui, {
    themeId: t.id,
    accent: t.accent,
    bg: t.bg,
    radius: clamp(t.radius, 2, 24, 10),
    surfaceLift: clamp(t.lift, 0, 4, 1),
    borderStrength: clamp(t.border, 4, 28, 10)
  });
  if (t.custom && t.look && typeof t.look === "object") {
    applyLookObject(Object.assign({}, t.look, {
      accent: t.accent, bg: t.bg, radius: t.radius, surfaceLift: t.lift, borderStrength: t.border
    }));
    state.ui.themeId = t.id;
  }
  commit("Theme: " + t.name);
};

function saveTheme() {
  const name = (prompt("Name for this look:", "My Preset") || "").trim().slice(0, 22);
  if (!name) return;
  const ui = state.ui;
  const id = "ct_" + Date.now();
  ui.customThemes = customThemes().concat({
    id: id, name: name, accent: ui.accent, bg: ui.bg, radius: ui.radius,
    lift: ui.surfaceLift, border: ui.borderStrength, tag: "Saved look", custom: true, look: lookOf(ui)
  });
  ui.themeId = id;
  commit("Saved theme: " + name);
}

function deleteTheme(id) {
  state.ui.customThemes = customThemes().filter((t) => t.id !== id);
  if (state.ui.themeId === id) state.ui.themeId = "custom";
  commit("Theme removed.");
}

// ======================= LOOK TOOLS (#240) =======================

function lookOf(ui) {
  const o = {};
  LOOK_KEYS.forEach((k) => { o[k] = ui[k]; });
  return o;
}

function trackLook() {
  const cur = JSON.stringify(lookOf(state.ui));
  if (lastLook && cur !== lastLook) {
    undoStack.push(lastLook);
    if (undoStack.length > 20) undoStack.shift();
  }
  lastLook = cur;
}

function undoLook() {
  const prev = undoStack.pop();
  if (!prev) { note("There is nothing to undo yet."); return; }
  Object.assign(state.ui, JSON.parse(prev));
  lastLook = prev;
  commit("Undid the last look change.");
}

function applyLookObject(o) {
  if (!o || !isHex(o.accent) || !isHex(o.bg)) return false;
  const next = {
    themeId: "custom",
    accent: o.accent,
    bg: o.bg,
    radius: clamp(o.radius, 2, 24, 10),
    fontScale: clamp(o.fontScale, 80, 130, 100),
    borderStrength: clamp(o.borderStrength, 4, 28, 10),
    surfaceLift: clamp(o.surfaceLift, 0, 4, 1)
  };
  if (["compact", "normal", "spacious"].includes(o.density)) next.density = o.density;
  if (LAYOUT_MODES.includes(o.layoutMode)) next.layoutMode = o.layoutMode;
  if (Object.keys(FONT_STACKS).includes(o.fontPreset)) next.fontPreset = o.fontPreset;
  if (["pill", "discord", "underline", "minimal"].includes(o.tabStyle)) next.tabStyle = o.tabStyle;
  if (["matte", "tinted", "elevated", "flat"].includes(o.cardFinish)) next.cardFinish = o.cardFinish;
  Object.assign(state.ui, next);
  return true;
}

function relLum(hex) {
  const c = rgbOf(hex).map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}
function contrastOf(a, b) {
  const x = relLum(a), y = relLum(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

function readability(ui) {
  const bg = safeHex(ui.bg, UI_DEFAULTS.bg), accent = safeHex(ui.accent, UI_DEFAULTS.accent);
  if (contrastOf("#f1f5f9", bg) < 7) return { ok: false, text: "Base is too light for the text" };
  if (contrastOf(accent, bg) < 3) return { ok: false, text: "Accent is hard to read" };
  return { ok: true, text: "Easy to read" };
}

function fixReadability() {
  const ui = ensureUi();
  let bg = rgbOf(safeHex(ui.bg, UI_DEFAULTS.bg));
  let ac = rgbOf(safeHex(ui.accent, UI_DEFAULTS.accent));
  const hx = (c) => hexOf(c[0], c[1], c[2]);
  for (let i = 0; i < 40 && contrastOf("#f1f5f9", hx(bg)) < 7; i++) bg = bg.map((v) => v * 0.88);
  for (let i = 0; i < 40 && contrastOf(hx(ac), hx(bg)) < 4.5; i++) ac = ac.map((v) => v + (255 - v) * 0.08);
  Object.assign(ui, { bg: hx(bg), accent: hx(ac), themeId: "custom" });
  commit("Colors adjusted so text is easier to read.");
}

function copyThemeCode() {
  prompt("Copy this code to share your look:", "ZM1." + btoa(JSON.stringify(lookOf(ensureUi()))));
}

function pasteThemeCode() {
  const raw = (prompt("Paste a ZM Core theme code:", "") || "").trim();
  if (!raw) return;
  let ok = false;
  try {
    if (raw.startsWith("ZM1.") && raw.length < 4000) ok = applyLookObject(JSON.parse(atob(raw.slice(4))));
  } catch (e) { ok = false; }
  if (ok) commit("Theme code applied. Use Undo to go back.");
  else note("That is not a valid ZM Core theme code. Nothing was changed.");
}

function lookToolsHtml(ui) {
  const r = readability(ui);
  return `<div class="card s5-sb">
<div><div class="sec-title">Look Tools</div><div class="sec-sub">Undo changes, share your look as a code, and check that text is readable.</div></div>
<div class="s5-r">
<span class="mini-tag" style="color:${r.ok ? "var(--ok)" : "var(--warn)"};">${escH(r.text)}</span>
${r.ok ? "" : `<button type="button" class="btn btn-accent btn-sm" data-czx="fix">Fix Colors</button>`}
<button type="button" class="btn btn-sm" data-czx="undo" ${undoStack.length ? "" : "disabled"}>Undo${undoStack.length ? " (" + undoStack.length + ")" : ""}</button>
<button type="button" class="btn btn-sm" data-czx="copyCode">Copy Theme Code</button>
<button type="button" class="btn btn-sm" data-czx="pasteCode">Paste Theme Code</button>
</div></div>
`;
}

// FIX #284: saves what the laptop reports in each Armoury Crate mode. It goes into the Support Report.
const FAN_CHECK_MODES = ["Silent", "Performance", "Turbo", "Silent again"];
let fanChecked = [];
let fanChecking = "";

async function checkFanMode(d) {
  if (fanChecking || !window.isRustEngine()) return;
  fanChecking = d.label;
  renderPage();
  const r = await tryRust("capture_fan_mode", { label: d.label });
  fanChecking = "";
  if (r.ok && !fanChecked.includes(d.label)) fanChecked.push(d.label);
  renderPage();
  if (!r.ok) note("Fan Mode Check: " + r.error);
  else note(r.value);
}

function fanCheckHtml() {
  const buttons = FAN_CHECK_MODES.map((m) => {
    const text = fanChecking === m ? "Reading..." : (fanChecked.includes(m) ? "&#10003; " : "") + m;
    return `<button type="button" class="btn btn-sm" data-czx="fanCheck" data-label="${m}" ${fanChecking ? "disabled" : ""}>${text}</button>`;
  }).join("");
  return `<div class="card s5-sb">
<div><div class="sec-title">Fan Mode Check (ASUS)</div><div class="sec-sub">Teaches ZM Core to follow Armoury Crate. Set each mode there, then click the same name here, from left to right.</div></div>
<div class="s5-r">${buttons}</div>
</div>`;
}

// FIX #263: the report was written but had no button, so nobody could open it.
async function saveSupportReport() {
  note("Preparing the support report...");
  const r = await tryRust("export_support_report");
  if (!r.ok) note("The report could not be saved: " + r.error);
  else note(r.value ? "Report saved: " + r.value : "No report was saved.");
}

function fineTuneHtml(ui) {
  const slider = (key, label, lo, hi, val, unit) =>
    `<span class="sec-sub">${label} (<span id="czx-lbl-${key}">${val}${unit}</span>)</span>` +
    `<input type="range" min="${lo}" max="${hi}" value="${val}" style="width:80px;" data-czx-range="${key}" />`;
  return `<div class="s5-r" style="gap:8px;">` +
    slider("radius", "Corners", 2, 24, clamp(ui.radius, 2, 24, 10), "px") +
    slider("borderStrength", "Borders", 4, 28, clamp(ui.borderStrength, 4, 28, 10), "%") +
    `</div>`;
}

// FIX #278: swaps the still picture for the real video once it is downloaded.
async function playLivePreview(box, it) {
  const label = $("czx-prev-size");
  if (label) label.textContent = "Loading the animation...";
  const r = await tryRust("preview_live_wallpaper", { pageUrl: it.page_url || it.full_url });
  if (!box.isConnected) return;
  const img = $("czx-prev-img");
  if (!r.ok || !r.value || !r.value.stream_url || !img) {
    if (label) label.textContent = "Still picture only. " + r.error;
    return;
  }
  const vid = document.createElement("video");
  Object.assign(vid, { muted: true, loop: true, autoplay: true, playsInline: true });
  vid.style.cssText = img.style.cssText;
  vid.src = r.value.stream_url;
  img.replaceWith(vid);
  if (label) label.textContent = "Animated preview";
}

// FIX #280: disk space used by wallpapers
async function wallpaperCache(action) {
  if (!window.isRustEngine()) return;
  const r = await tryRust("wallpaper_cache", { action: action, keepLive: state.ui.wallpaperKind === "video" });
  const el = $("czx-cache-size");
  if (el && r.ok && r.value) el.textContent = r.value.size_mb + " MB in " + r.value.files + " file(s)";
  if (!r.ok) note("Wallpaper folder problem: " + r.error);
  else if (action === "clean") note("Unused wallpaper files were removed.");
}

async function loadMoreWallpapers() {
  if (wpMoreBusy || wpBusy || !window.isRustEngine()) return;
  wpMoreBusy = true;
  renderPage();
  try {
    const r = await tryRust("search_game_wallpapers", { query: wpQuery, filter: wpFilter, resolution: wpRes, page: wpPage + 1 });
    const seen = new Set(wpItems.map((x) => x.full_url));
    const more = r.ok && r.value && Array.isArray(r.value.items) ? r.value.items.filter((x) => !seen.has(x.full_url)) : [];
    if (more.length) { wpPage++; wpItems = wpItems.concat(more); }
    note(more.length ? "Added " + more.length + " more." : "There are no more wallpapers for this search.");
  } finally {
    wpMoreBusy = false;
    renderPage();
  }
}
function closeWpPreview() {
  const box = $("czx-preview");
  if (box) box.remove();
}
function openWpPreview(d) {
  const i = Number(d.idx), it = wpItems[i];
  if (!it) return;
  closeWpPreview();
  const box = document.createElement("div");
  box.id = "czx-preview";
  box.className = "modal-bg open";
  const use = it.is_live
    ? `<button type="button" class="btn btn-accent btn-sm" data-cz="wpLiveApp" data-idx="${i}" data-czx="wpClose">Use Live in App</button>`
    : `<button type="button" class="btn btn-accent btn-sm" data-cz="wpAppBg" data-idx="${i}" data-czx="wpClose">Use in App</button>` +
      `<button type="button" class="btn btn-sm" data-cz="wpDesktop" data-idx="${i}" data-czx="wpClose">Set Desktop</button>`;
  box.innerHTML = `<div class="modal-box s5-c" style="max-width:1100px;padding:10px;">` +
    `<img id="czx-prev-img" src="${escH(it.thumb_url)}" alt="" style="width:100%;max-height:66vh;object-fit:contain;border-radius:var(--radius);background:#070a0f;" />` +
    `<div class="s5-sb"><div style="min-width:0;"><div class="sec-title" dir="auto">${escH(it.title)}</div><div class="sec-sub"><span id="czx-prev-size">${escH(it.resolution)}</span> &middot; ${escH(it.source)}</div></div>` +
    `<div class="s5-r"><button type="button" class="btn btn-sm" data-czx="wpPreview" data-idx="${i - 1}" ${i > 0 ? "" : "disabled"}>Previous</button>` +
    `<button type="button" class="btn btn-sm" data-czx="wpPreview" data-idx="${i + 1}" ${i + 1 < wpItems.length ? "" : "disabled"}>Next</button>${use}` +
    `<button type="button" class="btn btn-sm" data-czx="wpClose">Close</button></div></div></div>`;
  document.body.appendChild(box);
  if (it.is_live) { playLivePreview(box, it); return; }
  const big = new Image();
  big.onload = () => {
    const img = $("czx-prev-img"), size = $("czx-prev-size");
    if (!img || !box.isConnected) return;
    img.src = big.src;
    if (size && !it.is_live) size.textContent = big.naturalWidth + "x" + big.naturalHeight;
  };
  big.src = it.full_url;
}
document.addEventListener("keydown", (ev) => { if (ev.key === "Escape") closeWpPreview(); });
document.addEventListener("change", (ev) => {
  if (!ev.target || !ev.target.dataset || !ev.target.dataset.czxRes) return;
  wpRes = ev.target.value;
  if (wpItems.length || wpQuery) runWallpaperSearch(wpQuery);
});

function cleanFontName(v) {
  return String(v || "").replace(/[^\p{L}\p{N} _-]/gu, "").trim().slice(0, 60);
}
// FIX #277: choose an installed font from a list, or load a font file without installing it.
const OWN_FONT_FAMILY = "ZM Own Font";
let installedFonts = [];
const fontOptionsHtml = () => installedFonts.map((n) => `<option value="${escH(n)}"></option>`).join("");

async function loadInstalledFonts() {
  if (!window.isRustEngine()) return;
  const r = await tryRust("list_installed_fonts");
  if (r.ok && Array.isArray(r.value)) installedFonts = r.value;
  const list = $("czx-font-list");
  if (list) list.innerHTML = fontOptionsHtml();
}

function useOwnFont() {
  const name = cleanFontName($("czx-font") && $("czx-font").value);
  if (!name) { note("Choose a font from the list, or load a font file."); return; }
  const known = installedFonts.some((n) => cleanFontName(n).toLowerCase() === name.toLowerCase());
  if (installedFonts.length && !known) { note(name + " is not installed in Windows. Use Load Font File instead."); return; }
  Object.assign(state.ui, { customFont: name, ownFontFile: false, fontPreset: "custom" });
  commit("Font set to " + name + ".");
}

// Gives the font to the page. Returns false if the file cannot be used.
async function showOwnFont(dataUrl) {
  try {
    const face = new FontFace(OWN_FONT_FAMILY, "url(" + dataUrl + ")");
    await face.load();
    Array.from(document.fonts).forEach((f) => {
      if (f.family.replace(/"/g, "") === OWN_FONT_FAMILY) document.fonts.delete(f);
    });
    document.fonts.add(face);
    return true;
  } catch (e) { return false; }
}

async function loadFontFile() {
  if (!window.isRustEngine()) return;
  const r = await tryRust("pick_own_font_file");
  if (!r.ok) { note("The font could not be loaded: " + r.error); return; }
  if (!r.value || !r.value.data_url) return;
  if (!(await showOwnFont(r.value.data_url))) { note("That font file is damaged or not supported."); return; }
  Object.assign(state.ui, { customFont: r.value.name, ownFontFile: true, fontPreset: "custom" });
  commit("Font set to " + r.value.name + ".");
}

// Runs once at start, so a loaded font file is still there after a restart.
async function restoreOwnFont() {
  if (!state.ui.ownFontFile || !window.isRustEngine()) return;
  const r = await tryRust("get_own_font");
  if (r.ok && r.value) await showOwnFont(r.value.data_url);
}
async function getFonts() {
  const r = await tryRust("open_external_link", { url: "https://fonts.google.com/" });
  note(r.ok ? "Download a font, unzip it, then click Load Font File." : "The link could not be opened: " + r.error);
}

const LOOK_ACTIONS = {
  cacheOpen: () => wallpaperCache("open"), cacheClean: () => wallpaperCache("clean"),
  useFont: useOwnFont, getFonts: getFonts, loadFont: loadFontFile,
  webPref: (d) => toggleWebPref(d),
  supportReport: () => saveSupportReport(),
  fanCheck: (d) => checkFanMode(d),
  wpMore: loadMoreWallpapers, wpPreview: openWpPreview, wpClose: closeWpPreview, undo: undoLook, fix: fixReadability, copyCode: copyThemeCode, pasteCode: pasteThemeCode };
document.addEventListener("click", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-czx]") : null;
  const fn = el && LOOK_ACTIONS[el.dataset.czx];
  if (fn) fn(el.dataset);
});
document.addEventListener("input", (ev) => {
  const key = ev.target && ev.target.dataset ? ev.target.dataset.czxRange : "";
  if (!key) return;
  const v = Number(ev.target.value);
  const lbl = $("czx-lbl-" + key);
  if (lbl) lbl.textContent = v + (key === "radius" ? "px" : "%");
  if (key === "radius") document.documentElement.style.setProperty("--radius", v + "px");
  if (key === "borderStrength") document.documentElement.style.setProperty("--line", "rgba(255, 255, 255, " + (v / 100).toFixed(2) + ")");
});
document.addEventListener("change", (ev) => {
  const key = ev.target && ev.target.dataset ? ev.target.dataset.czxRange : "";
  if (key) setField(key, ev.target.value);
});

// ======================= STATIC & LIVE WALLPAPER ACTIONS (#219/#225) =======================

function hsl(r, g, b) {
  r /= 255; g /= 255; b /= 255;
  const mx = Math.max(r, g, b), mn = Math.min(r, g, b), l = (mx + mn) / 2, d = mx - mn;
  if (!d) return [0, 0, l];
  const s = l > 0.5 ? d / (2 - mx - mn) : d / (mx + mn);
  const h = mx === r ? (g - b) / d + (g < b ? 6 : 0) : (mx === g ? (b - r) / d + 2 : (r - g) / d + 4);
  return [h / 6, s, l];
}

function usePhoto(raw, customNote) {
  if (!raw) return;
  const img = new Image();
  img.onerror = () => note("That image could not be read.");
  img.onload = () => {
    const s = Math.min(1, 1366 / img.width, 768 / img.height);
    const big = document.createElement("canvas");
    big.width = Math.max(1, Math.round(img.width * s));
    big.height = Math.max(1, Math.round(img.height * s));
    big.getContext("2d").drawImage(img, 0, 0, big.width, big.height);

    const small = document.createElement("canvas");
    small.width = 56; small.height = 56;
    const ctx = small.getContext("2d");
    ctx.drawImage(img, 0, 0, 56, 56);
    const px = ctx.getImageData(0, 0, 56, 56).data;
    const buckets = Array.from({ length: 12 }, () => ({ n: 0, r: 0, g: 0, b: 0, score: 0 }));
    const dark = { n: 0, r: 0, g: 0, b: 0 };
    for (let i = 0; i < px.length; i += 4) {
      const [r, g, b, a] = [px[i], px[i + 1], px[i + 2], px[i + 3]];
      if (a < 128) continue;
      const [h, sat, l] = hsl(r, g, b);
      if (l >= 0.06 && l <= 0.35) { dark.n++; dark.r += r; dark.g += g; dark.b += b; }
      if (sat >= 0.18 && l >= 0.22 && l <= 0.82) {
        const k = buckets[Math.min(11, Math.floor(h * 12))];
        k.n++; k.r += r; k.g += g; k.b += b; k.score += sat * 1.6 + (1 - Math.abs(l - 0.54));
      }
    }
    const colors = [];
    buckets.filter((k) => k.n >= 4).sort((x, y) => y.score - x.score).forEach((k) => {
      let [r, g, b] = [k.r / k.n, k.g / k.n, k.b / k.n];
      const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
      if (lum < 95) { const up = 95 / Math.max(20, lum); r *= up; g *= up; b *= up; }
      const hex = hexOf(r, g, b);
      if (colors.length < 4 && !colors.includes(hex)) colors.push(hex);
    });
    if (!colors.length) colors.push("#38bdf8", "#76b900");
    const bg = dark.n > 10 ? hexOf((dark.r / dark.n) * 0.28, (dark.g / dark.n) * 0.28, (dark.b / dark.n) * 0.32) : "#0a0e16";
    Object.assign(state.ui, {
      wallpaperKind: "image",
      wallpaperDataUrl: big.toDataURL("image/jpeg", 0.85),
      extractedPalette: colors.concat(bg),
      themeId: "photo",
      accent: colors[0],
      bg: bg,
      useWallpaper: true
    });
    commit(customNote || "Static wallpaper applied, with colors matched from the image.");
  };
  img.src = raw;
}

window.pickPhotoForTheme = async function () {
  if (!window.isRustEngine()) return;
  const r = await tryRust("pick_theme_photo_data_url");
  if (!r.ok) { note("The photo could not be opened: " + r.error); return; }
  if (r.value) usePhoto(r.value);
};

async function pickLocalLiveVideo() {
  if (!window.isRustEngine()) return;
  const r = await tryRust("pick_live_wallpaper_file");
  if (!r.ok) {
    note("Live video picker unavailable: " + r.error);
    return;
  }
  if (!r.value || !r.value.stream_url) return;
  activeLiveStreamUrl = r.value.stream_url;
  Object.assign(state.ui, {
    wallpaperKind: "video",
    liveWallpaperName: r.value.name || "Local Live Video",
    useWallpaper: true,
    wallpaperBlur: Math.min(state.ui.wallpaperBlur, 2)
  });
  commit("Live video wallpaper active: " + state.ui.liveWallpaperName);
}

function readDroppedFile(file) {
  if (!file) return;
  if (/^video\/(mp4|webm)/i.test(file.type) || /\.(mp4|webm)$/i.test(file.name || "")) {
    note("Use 'Choose Live .mp4 / .webm' to stream video files with zero memory bloat.");
    pickLocalLiveVideo();
    return;
  }
  if (!/^image\//.test(file.type)) { note("Drop an image file (or click Choose Live .mp4 / .webm)."); return; }
  const rd = new FileReader();
  rd.onload = () => usePhoto(String(rd.result || ""));
  rd.readAsDataURL(file);
}

function convertDataUrlToPng(dataUrl) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onerror = () => reject(new Error("Could not decode WEBP wallpaper."));
    img.onload = () => {
      const c = document.createElement("canvas");
      c.width = Math.max(1, img.naturalWidth || img.width);
      c.height = Math.max(1, img.naturalHeight || img.height);
      c.getContext("2d").drawImage(img, 0, 0);
      resolve(c.toDataURL("image/png"));
    };
    img.src = dataUrl;
  });
}

async function runWallpaperSearch(customQ) {
  if (wpBusy || !window.isRustEngine()) return;
  if (typeof customQ === "string") wpQuery = customQ.trim();
  else {
    const inp = $("cz-wp-inp");
    if (inp) wpQuery = inp.value.trim();
  }
  wpBusy = true;
  renderPage();
  try {
    wpPage = 1;
    const res = await tryRust("search_game_wallpapers", { query: wpQuery, filter: wpFilter, resolution: wpRes, page: 1 });
    if (!res.ok || !res.value) {
      note("Wallpaper search failed: " + (res.error || "no response"));
      return;
    }
    wpItems = Array.isArray(res.value.items) ? res.value.items : [];
    note(wpItems.length ? ("Found " + wpItems.length + ". " + (res.value.sources_note || "")) : "No wallpapers matched that search.");
  } finally {
    wpBusy = false;
    renderPage();
  }
}

async function applyRemoteWallpaperToApp(idx) {
  const it = wpItems[idx];
  if (!it || wpWorkingIdx >= 0 || !window.isRustEngine()) return;
  wpWorkingIdx = idx;
  renderPage();
  note("Downloading static wallpaper into ZM Core...");
  try {
    const r = await tryRust("fetch_wallpaper_data_url", { imageUrl: it.full_url || it.thumb_url });
    if (!r.ok || !r.value) { note("Could not download wallpaper: " + r.error); return; }
    usePhoto(r.value, "Applied " + it.title + " to ZM Core background.");
  } finally {
    wpWorkingIdx = -1;
    renderPage();
  }
}

// FIX #225 (Choice L1-B): 1-click direct animated .mp4 download & live apply inside ZM Core
async function installRemoteLiveWallpaperToApp(idx) {
  const it = wpItems[idx];
  if (!it || wpWorkingIdx >= 0 || !window.isRustEngine()) return;
  wpWorkingIdx = idx;
  renderPage();
  note("Downloading animated .mp4 loop into ZM Core (this takes a few seconds)...");
  try {
    const r = await tryRust("install_live_wallpaper_from_page", {
      pageUrl: it.page_url || it.full_url,
      title: it.title || "Animated Wallpaper"
    });
    if (!r.ok || !r.value || !r.value.stream_url) {
      note("Could not fetch direct animated video: " + (r.error || "open source page to download manually."));
      return;
    }
    activeLiveStreamUrl = r.value.stream_url;
    Object.assign(state.ui, {
      wallpaperKind: "video",
      liveWallpaperName: r.value.name || it.title || "Animated Wallpaper",
      useWallpaper: true,
      wallpaperBlur: 0
    });
    commit("Live animated wallpaper active: " + state.ui.liveWallpaperName);
  } finally {
    wpWorkingIdx = -1;
    renderPage();
  }
}

async function applyRemoteWallpaperToDesktop(idx) {
  const it = wpItems[idx];
  if (!it || wpWorkingIdx >= 0 || !window.isRustEngine()) return;
  wpWorkingIdx = idx;
  renderPage();
  note("Setting Windows Desktop wallpaper...");
  try {
    let r = await tryRust("set_desktop_wallpaper_from_url", { imageUrl: it.full_url || it.thumb_url });
    if (r.ok && typeof r.value === "string" && r.value.startsWith("WEBP_CONVERT:")) {
      const pngData = await convertDataUrlToPng(r.value.slice("WEBP_CONVERT:".length));
      r = await tryRust("set_desktop_wallpaper_data_url", { dataUrl: pngData });
    }
    note(r.ok ? ("Windows Desktop wallpaper set: " + it.title) : ("Could not set Desktop wallpaper: " + r.error));
  } catch (err) {
    note("Desktop wallpaper error: " + (err && err.message ? err.message : String(err)));
  } finally {
    wpWorkingIdx = -1;
    renderPage();
  }
}

async function setSavedAppPhotoAsDesktop() {
  const ui = ensureUi();
  if (!isDataImage(ui.wallpaperDataUrl) || !window.isRustEngine()) return;
  const r = await tryRust("set_desktop_wallpaper_data_url", { dataUrl: ui.wallpaperDataUrl });
  note(r.ok ? "Current ZM Core image applied to Windows Desktop." : ("Could not set Desktop wallpaper: " + r.error));
}

async function openWallpaperExternalPage(idx) {
  const it = wpItems[idx];
  if (!it || !window.isRustEngine()) return;
  const target = it.page_url || it.full_url;
  if (!target) return;
  const r = await tryRust("open_external_link", { url: target });
  note(r.ok ? "Opened wallpaper source page in your browser." : ("Blocked link: " + r.error));
}

// ======================= CUSTOM ICON STUDIO (#224) =======================

function bytesToBase64(bytes) {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin);
}

function tilePath(ctx, shapeMode) {
  ctx.beginPath();
  if (shapeMode === "circle") {
    ctx.arc(64, 64, 58, 0, Math.PI * 2);
  } else {
    const r = shapeMode === "sharp" ? 10 : 26;
    const x = 6, y = 6, w = 116, h = 116;
    ctx.moveTo(x + r, y);
    ctx.arcTo(x + w, y, x + w, y + h, r);
    ctx.arcTo(x + w, y + h, x, y + h, r);
    ctx.arcTo(x, y + h, x, y, r);
    ctx.arcTo(x, y, x + w, y, r);
  }
  ctx.closePath();
}

function fillPoly(ctx, pts) {
  ctx.beginPath();
  ctx.moveTo(pts[0][0], pts[0][1]);
  for (let i = 1; i < pts.length; i++) ctx.lineTo(pts[i][0], pts[i][1]);
  ctx.closePath();
  ctx.fill();
}

function drawShapeGlyph(ctx, shapeId, fg, bg) {
  ctx.fillStyle = fg;
  ctx.strokeStyle = fg;

  if (shapeId === "silicon_die") {
    // Microchip package + 12 pins + inner core
    for (let i = 0; i < 3; i++) {
      const p = 44 + i * 16;
      ctx.fillRect(p, 20, 8, 10);
      ctx.fillRect(p, 98, 8, 10);
      ctx.fillRect(20, p, 10, 8);
      ctx.fillRect(98, p, 10, 8);
    }
    ctx.fillRect(34, 34, 60, 60);
    ctx.fillStyle = bg;
    ctx.fillRect(44, 44, 40, 40);
    ctx.fillStyle = fg;
    ctx.fillRect(52, 52, 24, 24);
  } else if (shapeId === "reticle") {
    // 4-blade precision tactical reticle + center dot
    ctx.lineWidth = 8;
    ctx.beginPath();
    ctx.arc(64, 64, 30, 0, Math.PI * 2);
    ctx.stroke();
    ctx.fillStyle = bg;
    ctx.fillRect(58, 26, 12, 76);
    ctx.fillRect(26, 58, 76, 12);
    ctx.fillStyle = fg;
    ctx.fillRect(60, 20, 8, 22);
    ctx.fillRect(60, 86, 8, 22);
    ctx.fillRect(20, 60, 22, 8);
    ctx.fillRect(86, 60, 22, 8);
    ctx.fillRect(59, 59, 10, 10);
  } else if (shapeId === "dual_slash") {
    // Twin angled kinetic slashes //
    fillPoly(ctx, [[52, 28], [68, 28], [44, 100], [28, 100]]);
    fillPoly(ctx, [[84, 28], [100, 28], [76, 100], [60, 100]]);
  } else if (shapeId === "telemetry_bars") {
    // 3 crisp stepped vertical telemetry columns
    ctx.fillRect(28, 66, 18, 32);
    ctx.fillRect(55, 30, 18, 68);
    ctx.fillRect(82, 48, 18, 50);
  } else if (shapeId === "dpad") {
    // Sharp-cornered directional cross with negative center diamond
    ctx.fillRect(50, 24, 28, 80);
    ctx.fillRect(24, 50, 80, 28);
    ctx.fillStyle = bg;
    fillPoly(ctx, [[64, 54], [74, 64], [64, 74], [54, 64]]);
  } else if (shapeId === "pixel_grid") {
    // 8x8 integer-grid symmetric cyber visor block (8px cell starting at 24,24)
    const rows = [
      "00111100",
      "01111110",
      "11011011",
      "11111111",
      "01100110",
      "00111100",
      "01000010",
      "10000001"
    ];
    for (let r = 0; r < 8; r++) {
      for (let c = 0; c < 8; c++) {
        if (rows[r].charAt(c) === "1") ctx.fillRect(24 + c * 10, 24 + r * 10, 9, 9);
      }
    }
  } else if (shapeId === "overclock_bolt") {
    // High-voltage split lightning blade
    fillPoly(ctx, [[74, 20], [34, 68], [60, 68], [50, 108], [94, 56], [67, 56]]);
  } else if (shapeId === "reactor_core") {
    // Hexagonal energy ring + floating diamond core
    fillPoly(ctx, [[64, 22], [100, 43], [100, 85], [64, 106], [28, 85], [28, 43]]);
    ctx.fillStyle = bg;
    fillPoly(ctx, [[64, 36], [88, 50], [88, 78], [64, 92], [40, 78], [40, 50]]);
    ctx.fillStyle = fg;
    fillPoly(ctx, [[64, 46], [80, 64], [64, 82], [48, 64]]);
  } else if (shapeId === "apex_crest") {
    // Winged striker shield crest
    fillPoly(ctx, [[64, 24], [102, 38], [92, 80], [64, 104], [36, 80], [26, 38]]);
    ctx.fillStyle = bg;
    fillPoly(ctx, [[64, 38], [88, 47], [81, 74], [64, 89], [47, 74], [40, 47]]);
    ctx.fillStyle = fg;
    fillPoly(ctx, [[64, 48], [76, 62], [64, 78], [52, 62]]);
  } else {
    // Cyber Monogram ("ZM")
    ctx.fillRect(22, 40, 36, 9);
    ctx.fillRect(22, 79, 36, 9);
    fillPoly(ctx, [[47, 49], [58, 49], [33, 79], [22, 79]]);
    fillPoly(ctx, [
      [66, 88], [66, 40], [76, 40], [86, 60], [96, 40], [106, 40],
      [106, 88], [97, 88], [97, 57], [89, 73], [83, 73], [75, 57], [75, 88]
    ]);
  }
}

function buildStudioIconCanvas(shapeId) {
  const ui = ensureUi();
  const def = ICON_SHAPES.find((p) => p.id === shapeId) || ICON_SHAPES[1];
  const useCustom = ui.iconColorMode === "custom";

  const bg = useCustom ? safeHex(ui.iconBg, def.bg) : def.bg;
  const fg = useCustom ? safeHex(ui.iconFg, def.fg) : def.fg;
  const glowMode = useCustom ? ui.iconGlow : def.glow;
  const glowClr = useCustom ? safeHex(ui.iconGlowColor, fg) : def.glowClr;
  const tileMode = ui.iconTile || "squircle";

  const c = document.createElement("canvas");
  c.width = 128; c.height = 128;
  const ctx = c.getContext("2d");
  ctx.clearRect(0, 0, 128, 128);

  // Base tile
  tilePath(ctx, tileMode);
  ctx.fillStyle = bg;
  ctx.fill();

  // Optional radial aura inside tile for glow modes (clipped cleanly to tile)
  if (glowMode === "soft" || glowMode === "neon") {
    ctx.save();
    tilePath(ctx, tileMode);
    ctx.clip();
    const [gr, gg, gb] = rgbOf(glowClr);
    const grad = ctx.createRadialGradient(64, 64, 8, 64, 64, 62);
    grad.addColorStop(0, `rgba(${gr},${gg},${gb},${glowMode === "neon" ? "0.34" : "0.22"})`);
    grad.addColorStop(1, `rgba(${gr},${gg},${gb},0)`);
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, 128, 128);
    ctx.restore();
  }

  // Border treatment: flat hairline on Static Matte, luminous rim on Neon Rim
  tilePath(ctx, tileMode);
  if (glowMode === "neon") {
    ctx.save();
    ctx.lineWidth = 3.5;
    ctx.strokeStyle = glowClr;
    ctx.shadowColor = glowClr;
    ctx.shadowBlur = 10;
    ctx.stroke();
    ctx.restore();
  } else {
    ctx.lineWidth = 1.5;
    ctx.strokeStyle = "rgba(255,255,255,0.09)";
    ctx.stroke();
  }

  // Draw unique vector glyph (with optional emblem bloom)
  ctx.save();
  if (glowMode === "soft" || glowMode === "neon") {
    ctx.shadowColor = glowClr;
    ctx.shadowBlur = glowMode === "neon" ? 13 : 8;
  }
  drawShapeGlyph(ctx, shapeId === "default" ? "cyber_zm" : shapeId, fg, bg);
  ctx.restore();

  // Second crisp unblurred pass over glow so edges stay razor-sharp at 16x16 & 32x32
  if (glowMode !== "none") {
    drawShapeGlyph(ctx, shapeId === "default" ? "cyber_zm" : shapeId, fg, bg);
  }

  return c;
}

function getIconPreviewUrl(shapeId) {
  const ui = ensureUi();
  const key = [shapeId, ui.iconColorMode, ui.iconFg, ui.iconBg, ui.iconGlow, ui.iconGlowColor, ui.iconTile].join("|");
  if (!iconPreviewCache[key]) {
    iconPreviewCache[key] = buildStudioIconCanvas(shapeId).toDataURL("image/png");
  }
  return iconPreviewCache[key];
}

async function applyIconShape(shapeId, silent) {
  if (iconBusy) return;
  const ui = ensureUi();
  if (shapeId === "default") {
    iconBusy = true;
    try {
      if (window.isRustEngine()) {
        const r = await tryRust("reset_default_app_icon");
        if (!r.ok) { if (!silent) note("Could not reset icon: " + r.error); return; }
      }
      ui.appIconId = "default";
      commit(silent ? "" : "Restored original ZM Core icon.");
    } finally { iconBusy = false; }
    return;
  }

  iconBusy = true;
  try {
    const canvas = buildStudioIconCanvas(shapeId);
    const rgba = canvas.getContext("2d").getImageData(0, 0, 128, 128).data;
    if (window.isRustEngine()) {
      const r = await tryRust("apply_custom_app_icon", {
        rgbaBase64: bytesToBase64(rgba),
        width: 128,
        height: 128
      });
      if (!r.ok) { if (!silent) note("Could not apply app icon: " + r.error); return; }
      ui.appIconId = shapeId;
      commit(silent ? "" : r.value);
    } else {
      ui.appIconId = shapeId;
      commit(silent ? "" : "Selected icon.");
    }
  } finally { iconBusy = false; }
}

function applyImageDataUrlAsAppIcon(dataUrl, silent) {
  return new Promise((resolve) => {
    const img = new Image();
    img.onerror = () => { if (!silent) note("That icon image could not be decoded."); resolve(false); };
    img.onload = async () => {
      const c = document.createElement("canvas");
      c.width = 128; c.height = 128;
      const ctx = c.getContext("2d");
      const scale = Math.min(128 / Math.max(1, img.width), 128 / Math.max(1, img.height));
      const dw = Math.round(img.width * scale), dh = Math.round(img.height * scale);
      ctx.clearRect(0, 0, 128, 128);
      ctx.drawImage(img, Math.round((128 - dw) / 2), Math.round((128 - dh) / 2), dw, dh);
      const preview = c.toDataURL("image/png");
      const rgba = ctx.getImageData(0, 0, 128, 128).data;
      if (window.isRustEngine()) {
        const r = await tryRust("apply_custom_app_icon", { rgbaBase64: bytesToBase64(rgba), width: 128, height: 128 });
        if (!r.ok) { if (!silent) note("Could not apply custom icon: " + r.error); resolve(false); return; }
        state.ui.appIconId = "custom";
        state.ui.customIconPreview = preview;
        commit(silent ? "" : r.value);
      } else {
        state.ui.appIconId = "custom";
        state.ui.customIconPreview = preview;
        commit(silent ? "" : "Saved custom icon.");
      }
      resolve(true);
    };
    img.src = dataUrl;
  });
}

async function pickCustomAppIcon() {
  if (iconBusy || !window.isRustEngine()) return;
  iconBusy = true;
  try {
    const r = await tryRust("pick_custom_icon_data_url");
    if (!r.ok) { note("Could not open icon picker: " + r.error); return; }
    if (!r.value) return;
    await applyImageDataUrlAsAppIcon(r.value, false);
  } finally { iconBusy = false; }
}

// ======================= WINDOWS SETTINGS & BACKUP =======================

const SYSTEM = {
  autostart: { cmd: "set_autostart", arg: "enable", on: "ZM Core will open when you sign in to Windows.", off: "ZM Core will not open by itself." },
  closeToTray: { cmd: "set_close_to_tray", arg: "enable", on: "The close button now hides ZM Core to the tray.", off: "The close button now quits ZM Core." },
  pinnedTop: { cmd: "set_pin_top", arg: "pinned", on: "ZM Core stays above other windows.", off: "ZM Core no longer stays on top." },
  miniMode: { cmd: "set_compact_window", arg: "mini", on: "Side panel size.", off: "Full size." }
};

window.toggleSystemBehavior = async function (key) {
  const def = SYSTEM[key];
  if (!def) return;
  const next = !state.ui[key];
  if (window.isRustEngine()) {
    const r = await tryRust(def.cmd, { [def.arg]: next });
    if (!r.ok) { note("This setting could not be changed: " + r.error); return; }
  }
  state.ui[key] = next;
  if (key === "miniMode") state.ui.navMode = next ? "mini" : "left";
  commit(next ? def.on : def.off);
};

const COLOR_KEYS = new Set(["color", "accent", "bg", "bgBase", "bgCard", "bgColor", "textColor", "iconFg", "iconBg", "iconGlowColor"]);
const IMAGE_KEYS = new Set(["icon", "cover", "data", "wallpaperDataUrl", "customIconPreview"]);
const ID_KEYS = new Set(["id", "game_id", "tpl_id", "activeSiteId", "activePhotoId", "webGameFilter", "themeId", "layoutMode", "fontPreset", "tabStyle", "cardFinish", "appIconId", "iconColorMode", "iconGlow", "iconTile", "wallpaperKind", "livePauseMode"]);
const ID_LISTS = new Set(["siteIds", "outplayedRemoved", "launchersRemoved", "tabOrder", "hiddenTabs"]);
const EXTRA_KEYS = [
  "sites", "games", "offlineGames", "repackWatch", "guideAi", "launchers", "companionCatalog",
  "homeNotes", "ui", "gacha", "photos", "savedThemes", "customPingTargets", "offlineDismissed",
  "clipsConfig", "overlayConfig", "hotkeys", "outplayedRules", "outplayedRemoved",
  "launchersRemoved", "hudProfiles", "webHistory", "webAutoHibernate", "webGameFilter",
  "activeSiteId", "activePage"
];

const cleanId = (v) => String(v == null ? "" : v).replace(/[^\w-]/g, "_").slice(0, 80);
const cleanText = (v) => String(v).replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F]/g, "").slice(0, 20000);

function cleanImage(v) {
  const s = String(v || "");
  if (isDataImage(s)) return s;
  return /^https:\/\/[^\s"'()<>\\]+$/i.test(s) ? s : "";
}
function cleanWeb(v) {
  try { const u = new URL(String(v)); return (u.protocol === "https:" || u.protocol === "http:") && u.hostname ? u.href : ""; } catch (e) { return ""; }
}
function cleanPath(v) {
  const s = cleanText(v).trim();
  if (/^["']?\\\\/.test(s) || /^["']?\/\//.test(s)) return "";
  if (/^(javascript|file|data|vbscript|https?|ms-[a-z-]+|search-ms|shell):/i.test(s)) return "";
  return s;
}
function cleanValue(key, v, depth) {
  if (depth > 8) return undefined;
  if (typeof v === "boolean") return v;
  if (typeof v === "number") return isFinite(v) ? v : undefined;
  if (v === null) return null;
  if (typeof v === "string") {
    if (COLOR_KEYS.has(key)) return isHex(v) ? v : undefined;
    if (key === "accentMode") return v === "theme" || isHex(v) ? v : undefined;
    if (IMAGE_KEYS.has(key)) return cleanImage(v);
    if (ID_KEYS.has(key)) return cleanId(v);
    if (key === "url" || key === "page_url") return cleanWeb(v);
    if (key === "path") return cleanPath(v);
    return cleanText(v);
  }
  if (Array.isArray(v)) {
    const list = v.slice(0, 5000);
    if (key === "extractedPalette") return list.filter(isHex);
    if (ID_LISTS.has(key)) return list.map(cleanId);
    return list.map((x) => cleanValue("", x, depth + 1)).filter((x) => x !== undefined);
  }
  if (typeof v === "object") {
    const out = {};
    Object.keys(v).forEach((k) => {
      if (["__proto__", "constructor", "prototype", "geminiKey", "groqKey", "openrouterKey"].includes(k)) return;
      if (!/^[\w .:-]{1,120}$/.test(k)) return;
      const c = cleanValue(k, v[k], depth + 1);
      if (c !== undefined) out[k] = c;
    });
    return out;
  }
  return undefined;
}

function cleanBackup(raw) {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) throw new Error("this is not a ZM Core backup.");
  const base = typeof DEFAULT_STATE !== "undefined" ? JSON.parse(JSON.stringify(DEFAULT_STATE)) : {};
  if (!["games", "sites", "offlineGames", "ui"].some((k) => raw[k] && typeof raw[k] === "object")) {
    throw new Error("this is not a ZM Core backup.");
  }
  const allowed = new Set(Object.keys(base).concat(EXTRA_KEYS));
  const out = JSON.parse(JSON.stringify(base));
  Object.keys(raw).forEach((k) => {
    if (!allowed.has(k)) return;
    const v = cleanValue(k, raw[k], 0);
    if (v === undefined || v === null) return;
    const want = base[k];
    if (want != null && (Array.isArray(want) !== Array.isArray(v) || typeof want !== typeof v)) return;
    out[k] = (want && typeof want === "object" && !Array.isArray(want)) ? Object.assign({}, want, v) : v;
  });
  const objects = (k) => { if (out[k] !== undefined) out[k] = Array.isArray(out[k]) ? out[k].filter((x) => x && typeof x === "object" && !Array.isArray(x)) : []; };
  ["games", "sites", "offlineGames", "launchers", "companionCatalog", "gacha", "photos", "hudProfiles", "outplayedRules", "webHistory", "savedThemes"].forEach(objects);
  const named = (k) => { if (out[k]) out[k] = out[k].filter((x) => x.id && typeof x.name === "string" && x.name.trim()); };
  ["games", "sites", "offlineGames", "launchers", "companionCatalog"].forEach(named);
  if (out.sites) out.sites = out.sites.filter((s) => s.url);
  if (out.webHistory) out.webHistory = out.webHistory.filter((h) => h.url);
  (out.games || []).forEach((g) => {
    g.siteIds = Array.isArray(g.siteIds) ? g.siteIds : [];
    g.companionApps = (Array.isArray(g.companionApps) ? g.companionApps : []).filter((c) => c && typeof c.name === "string" && typeof c.path === "string");
  });
  return out;
}

window.exportFullProfileJson = async function () {
  if (!window.isRustEngine()) return;
  if (typeof window.flushSaveState === "function") window.flushSaveState();
  const r = await tryRust("export_backup_dialog", { jsonPayload: JSON.stringify(state, null, 2) });
  if (!r.ok) note("The backup could not be saved: " + r.error);
  else if (r.value) note("Backup saved: " + r.value);
};

window.importFullProfileJson = async function () {
  if (!window.isRustEngine()) return;
  const r = await tryRust("import_backup_dialog");
  if (!r.ok) { note("The backup could not be opened: " + r.error); return; }
  if (!r.value) return;
  let clean, appdataBundle = null;
  try {
    const parsedRaw = JSON.parse(r.value);
    if (parsedRaw && typeof parsedRaw === "object" && !Array.isArray(parsedRaw) && parsedRaw.zmAppdata && typeof parsedRaw.zmAppdata === "object") {
      appdataBundle = parsedRaw.zmAppdata;
    }
    clean = cleanBackup(parsedRaw);
    if (typeof window.zmMigrateState === "function") clean = window.zmMigrateState(clean) || clean;
  } catch (e) {
    note("Nothing was changed: " + (e instanceof SyntaxError ? "the file is damaged or is not a backup." : e.message));
    return;
  }
  Object.keys(state).forEach((k) => { if (!(k in clean)) delete state[k]; });
  Object.assign(state, clean);
  ensureUi();
  const ui = state.ui, hk = state.hotkeys || {}, problems = [];
  const send = async (cmd, args, what) => { const x = await tryRust(cmd, args); if (!x.ok) problems.push(what); return x.ok; };
  if (appdataBundle) {
    await send("restore_appdata_backup_bundle", { bundle: appdataBundle }, "playtime and Guide AI data");
  }
  await send("set_web_auto_hibernate", { enable: state.webAutoHibernate !== false }, "website close setting");
  await send("set_pin_top", { pinned: Boolean(ui.pinnedTop) }, "keep on top");
  await send("set_compact_window", { mini: Boolean(ui.miniMode) }, "window size");
  if (!(await send("set_autostart", { enable: Boolean(ui.autostart) }, "open with Windows"))) ui.autostart = false;
  if (hk.main) await send("rebind_main_hotkey", { newShortcut: hk.main }, "window shortcut");
  if (hk.sidePanel) await send("rebind_side_panel_hotkey", { newShortcut: hk.sidePanel }, "side panel shortcut");
  await send("rebind_perf_hotkeys", { overlayShortcut: hk.overlay || "", clipShortcut: hk.clip || "" }, "HUD and clip shortcuts");
  if (ui.appIconId === "custom" && isDataImage(ui.customIconPreview)) {
    await applyImageDataUrlAsAppIcon(ui.customIconPreview, true);
  } else if (ui.appIconId && ui.appIconId !== "default") {
    await applyIconShape(ui.appIconId, true);
  } else {
    await tryRust("reset_default_app_icon");
  }
  if (typeof window.flushSaveState === "function") window.flushSaveState({ forceMirror: true, flushMirror: true });
  else saveState();
  try { sessionStorage.setItem("zm_restore_note", "Backup restored." + (problems.length ? " Not applied: " + problems.join(", ") + "." : "")); } catch (e) {}
  note("Backup restored. Reloading...");
  setTimeout(() => location.reload(), 900);
};

// ======================= CUSTOMIZE SUB-PAGE RENDERERS =======================

function renderThemesSection(ui, seg, row) {
  const hasPhoto = isDataImage(ui.wallpaperDataUrl);
  const hasLive = ui.wallpaperKind === "video" && Boolean(activeLiveStreamUrl || ui.liveWallpaperName);
  const hasAnyBg = hasPhoto || hasLive;
  const pal = (Array.isArray(ui.extractedPalette) ? ui.extractedPalette : []).filter(isHex);
  const swatches = QUICK_ACCENTS.map((hx) =>
    `<button type="button" class="acc-dot ${ui.accent.toLowerCase() === hx.toLowerCase() ? "active" : ""}" style="background:${hx};" data-cz="set" data-key="accent" data-val="${hx}" title="Accent ${hx}"></button>`
  ).join("");

  return `${lookToolsHtml(ui)}<div class="card s5-c">
<div class="s5-sb"><span class="sec-title">Color Themes</span>
<div class="s5-r"><span class="sec-sub">Accent:</span>${swatches}</div></div>
<div class="s5-grid-themes">${THEMES.concat(customThemes()).map((t) =>
    `<div class="th-card ${ui.themeId === t.id ? "active" : ""}" data-cz="theme" data-id="${escH(t.id)}">` +
    `<div class="th-preview" style="background:${t.bg};">` +
    `<span style="font-size:10.5px;font-weight:700;color:${t.accent};font-family:var(--font-mono);">${escH(ui.badge || "ZM CORE")}</span>` +
    `<span class="th-dot" style="background:${t.accent};"></span></div>` +
    `<div style="display:flex;align-items:center;justify-content:space-between;gap:4px;">` +
    `<div><div dir="auto" style="font-weight:700;font-size:12.5px;">${escH(t.name)}</div><div class="sec-sub" style="font-size:10.5px;">${escH(t.tag || "")}</div></div>` +
    `${t.custom ? `<button type="button" class="icon-btn" style="min-width:22px;height:22px;" data-cz="deleteTheme" data-id="${escH(t.id)}" title="Delete theme">&times;</button>` : ""}</div></div>`
  ).join("")}</div>
</div>

<div class="grid-2">
<div class="card s5-c"><div class="sec-title">Surface &amp; Geometry</div>
${row("Custom colors", `<div class="s5-r"><span class="sec-sub">Accent</span><input type="color" class="clr-inp" value="${safeHex(ui.accent, "#76b900")}" data-cz-color="accent" /><span class="sec-sub">Base</span><input type="color" class="clr-inp" value="${safeHex(ui.bg, "#090d14")}" data-cz-color="bg" /></div>`)}
${row("Card finish", seg("cardFinish", [["matte", "Matte"], ["tinted", "Subtle Tint"], ["elevated", "Elevated"], ["flat", "Flat"]]))}
${row("Corner radius", seg("radius", [[3, "Sharp"], [8, "Crisp"], [12, "Balanced"], [18, "Round"]]))}
${row("Spacing density", seg("density", [["compact", "Compact"], ["normal", "Standard"], ["spacious", "Spacious"]]))}
${row("Border contrast", seg("borderStrength", [[6, "Subtle"], [11, "Clear"], [18, "Strong"]]))}
${row("Card depth", seg("surfaceLift", [[0, "None"], [1, "Low"], [2, "Medium"], [3, "High"]]))}
${row("Fine tune", fineTuneHtml(ui))}
</div>

<div class="card s5-c"><div class="sec-title">Identity &amp; Local Background</div>
${row("Display name", `<input type="text" class="inp" dir="auto" value="${escH(ui.userName || "Player")}" maxlength="28" style="width:170px;height:27px;font-size:12px;" data-cz-text="userName" />`)}
${row("Header label", `<input type="text" class="inp" dir="auto" value="${escH(ui.badge || "ZM CORE")}" maxlength="18" style="width:170px;height:27px;font-size:12px;" data-cz-text="badge" />`)}
<div class="photo-drop" id="s5-drop">
<div><div style="font-weight:700;font-size:12.5px;">Local Image or Live Video</div><div class="sec-sub">${hasLive ? ("Active video: " + escH(ui.liveWallpaperName || "Live Loop")) : "Pick a photo or .mp4 / .webm loop."}</div></div>
<div class="s5-r">
<button type="button" class="btn btn-accent btn-sm" data-cz="pickPhoto">Choose Image</button>
<button type="button" class="btn btn-sm" data-cz="pickLiveVideo">Choose .mp4 / .webm</button>
${hasAnyBg ? `<button type="button" class="btn btn-sm ${ui.useWallpaper ? "active" : ""}" data-cz="wallpaper">${ui.useWallpaper ? "On" : "Off"}</button><button type="button" class="btn btn-sm" data-cz="clearPhoto">&times;</button>` : ""}
</div></div>
${hasAnyBg ? `<div class="s5-r" style="gap:10px;"><span class="sec-sub">Dim (<span id="wp-dim-lbl">${clamp(ui.wallpaperDim, 0, 96, 72)}%</span>)</span><input type="range" min="0" max="96" value="${clamp(ui.wallpaperDim, 0, 96, 72)}" style="width:95px;" data-cz-range="wallpaperDim" /><span class="sec-sub">Blur (<span id="wp-blur-lbl">${clamp(ui.wallpaperBlur, 0, 28, 4)}px</span>)</span><input type="range" min="0" max="28" value="${clamp(ui.wallpaperBlur, 0, 28, 4)}" style="width:85px;" data-cz-range="wallpaperBlur" /></div>` : ""}
${pal.length && ui.wallpaperKind === "image" ? `<div class="s5-r"><span class="sec-sub">Extracted:</span>${pal.map((hx, i) => `<button type="button" class="pal-swatch" style="background:${hx};" data-cz="set" data-key="${i === pal.length - 1 ? "bg" : "accent"}" data-val="${hx}">${hx}</button>`).join("")}</div>` : ""}
</div></div>`;
}

function renderLayoutSection(ui, seg, row) {
  const layouts = [
    {
      id: "classic",
      title: "Standard Sidebar",
      desc: "Single left navigation rail with pinned sites and full-height stage.",
      mock: `<div style="width:25%;background:rgba(255,255,255,0.07);border-right:1px solid var(--line);padding:5px;display:flex;flex-direction:column;gap:4px;"><div style="height:5px;width:70%;background:var(--accent);border-radius:2px;"></div><div style="height:4px;background:rgba(255,255,255,0.16);border-radius:2px;"></div><div style="height:4px;background:rgba(255,255,255,0.16);border-radius:2px;"></div></div><div style="flex:1;padding:6px;"><div style="height:100%;border-radius:4px;background:rgba(255,255,255,0.035);"></div></div>`
    },
    {
      id: "discord",
      title: "Grouped Rail + Drawer",
      desc: "56px group icon rail — clicking a group opens its tabs & auto-closes on selection.",
      mock: `<div style="width:14%;background:rgba(0,0,0,0.45);border-right:1px solid var(--line);padding:5px 0;display:flex;flex-direction:column;align-items:center;gap:4px;"><div style="width:10px;height:10px;border-radius:3px;background:var(--accent);"></div><div style="width:10px;height:10px;border-radius:3px;background:rgba(255,255,255,0.18);"></div><div style="width:10px;height:10px;border-radius:3px;background:rgba(255,255,255,0.18);"></div></div><div style="width:22%;background:rgba(255,255,255,0.05);border-right:1px dashed var(--line);padding:5px;display:flex;flex-direction:column;gap:4px;"><div style="height:4px;background:var(--accent);border-radius:2px;"></div><div style="height:4px;background:rgba(255,255,255,0.18);border-radius:2px;"></div></div><div style="flex:1;padding:6px;"><div style="height:100%;border-radius:4px;background:rgba(255,255,255,0.035);"></div></div>`
    },
    {
      id: "topbar",
      title: "Compact Top Bar",
      desc: "Single fitted horizontal tab row across the top for full widescreen width.",
      mock: `<div style="width:100%;display:flex;flex-direction:column;"><div style="height:13px;background:rgba(255,255,255,0.07);border-bottom:1px solid var(--line);display:flex;align-items:center;gap:4px;padding:0 6px;"><div style="width:14px;height:4px;background:var(--accent);border-radius:2px;"></div><div style="width:12px;height:4px;background:rgba(255,255,255,0.18);border-radius:2px;"></div><div style="width:12px;height:4px;background:rgba(255,255,255,0.18);border-radius:2px;"></div></div><div style="flex:1;padding:5px;"><div style="height:100%;border-radius:4px;background:rgba(255,255,255,0.035);"></div></div></div>`
    },
    {
      id: "dock",
      title: "Bottom Floating Dock",
      desc: "Edge-to-edge workspace with a centered floating capsule dock at the bottom.",
      mock: `<div style="width:100%;display:flex;flex-direction:column;justify-content:space-between;padding:5px;"><div style="flex:1;border-radius:4px;background:rgba(255,255,255,0.035);margin-bottom:4px;"></div><div style="height:10px;width:62%;margin:0 auto;border-radius:5px;background:rgba(255,255,255,0.12);border:1px solid var(--line);display:flex;align-items:center;justify-content:center;gap:4px;"><span style="width:8px;height:4px;background:var(--accent);border-radius:2px;"></span><span style="width:8px;height:4px;background:rgba(255,255,255,0.25);border-radius:2px;"></span></div></div>`
    },
    {
      id: "console",
      title: "Console Header Bar",
      desc: "Integrated tactical top strip with section pills, Ctrl+K trigger, HUD & clock.",
      mock: `<div style="width:100%;display:flex;flex-direction:column;"><div style="height:14px;background:rgba(0,0,0,0.45);border-bottom:1px solid var(--line);display:flex;align-items:center;justify-content:space-between;padding:0 6px;"><span style="width:22px;height:4px;background:var(--accent);border-radius:2px;"></span><span style="width:14px;height:4px;background:rgba(255,255,255,0.22);border-radius:2px;"></span></div><div style="flex:1;padding:5px;"><div style="height:100%;border-radius:4px;background:rgba(255,255,255,0.035);"></div></div></div>`
    },
    {
      id: "edgesheet",
      title: "Auto-Hide Edge Sheet",
      desc: "Zero permanent bars — touch the left window edge to slide out navigation.",
      mock: `<div style="width:7%;background:rgba(255,255,255,0.08);border-right:1px solid var(--line);display:flex;align-items:center;justify-content:center;"><span style="width:2px;height:16px;background:var(--accent);border-radius:2px;"></span></div><div style="flex:1;padding:6px;"><div style="height:100%;border-radius:4px;background:rgba(255,255,255,0.035);"></div></div>`
    },
    {
      id: "hub",
      title: "Hub Launchpad",
      desc: "Home acts as a tile launchpad; tool pages show a minimal Back-to-Hub bar.",
      mock: `<div style="width:100%;padding:6px;display:grid;grid-template-columns:repeat(3,1fr);gap:4px;"><div style="border-radius:3px;background:rgba(var(--accent-rgb),0.28);border:1px solid var(--accent);"></div><div style="border-radius:3px;background:rgba(255,255,255,0.08);"></div><div style="border-radius:3px;background:rgba(255,255,255,0.08);"></div><div style="border-radius:3px;background:rgba(255,255,255,0.08);"></div><div style="border-radius:3px;background:rgba(255,255,255,0.08);"></div><div style="border-radius:3px;background:rgba(255,255,255,0.08);"></div></div>`
    }
  ];
  const bar = (w, extra) => `<div style="width:${w};background:rgba(255,255,255,0.08);${extra}"></div>`;
  const pane = '<div style="flex:1;padding:6px;"><div style="height:100%;border-radius:4px;background:rgba(255,255,255,0.035);"></div></div>';
  layouts.push(
    { id: "rightbar", title: "Right Sidebar", desc: "The standard sidebar on the right side of the window.", mock: pane + bar("25%", "border-left:2px solid var(--accent);") },
    { id: "floatrail", title: "Floating Icon Rail", desc: "Slim rounded icon rail that floats beside the page.", mock: bar("11%", "margin:5px 0 5px 5px;border-radius:6px;border:1px solid var(--accent);") + pane },
    { id: "focus", title: "Centered Focus", desc: "Sidebar stays, and pages sit in a centered column on wide screens.", mock: bar("18%", "") + '<div style="flex:1;padding:6px 18%;"><div style="height:100%;border-radius:4px;border:1px solid var(--accent);"></div></div>' }
  );

  return `<div class="card s5-c">
<div class="s5-sb">
<div><div class="sec-title">Workspace Layout (10 Modes)</div>
<div class="sec-sub">Switch instantly — Grouped Rail clusters related tabs into an expandable drawer without a permanent full sidebar.</div></div>
<button type="button" class="btn btn-sm" data-cz="classicPreset">Reset Default Look</button>
</div>
<div class="lay-grid">${layouts.map((l) =>
    `<button type="button" class="lay-card ${ui.layoutMode === l.id ? "active" : ""}" data-cz="set" data-key="layoutMode" data-val="${l.id}">` +
    `<div class="lay-mock">${l.mock}</div>` +
    `<div style="font-weight:700;font-size:12.5px;">${escH(l.title)}</div>` +
    `<div class="sec-sub" style="font-size:10.5px;line-height:1.36;">${escH(l.desc)}</div></button>`
  ).join("")}</div>
</div>

<div class="card s5-sb">
<div><div class="sec-title">Home Page</div><div class="sec-sub">Move, resize or hide the blocks on Home.</div></div>
<button type="button" class="btn btn-accent btn-sm" data-hb="open">Edit Home</button>
</div>

<div class="card s5-c">
<div class="sec-title">Typography &amp; Tab Style</div>
${row("Font family", seg("fontPreset", [
    ["system", "System Sans"],
    ["discord", "Clean Sans"],
    ["grotesque", "Modern Sans"],
    ["geometric", "Technical Sans"],
    ["mono", "Monospace"],
    ["custom", "My Font"]
  ]))}
${row("My font", `<div class="s5-r"><input type="text" class="inp" id="czx-font" dir="auto" maxlength="60" value="${escH(ui.customFont || "")}" list="czx-font-list" placeholder="Choose an installed font" style="width:190px;height:27px;font-size:12px;" /><button type="button" class="btn btn-accent btn-sm" data-czx="useFont">Use</button><datalist id="czx-font-list">${fontOptionsHtml()}</datalist><button type="button" class="btn btn-sm" data-czx="loadFont" title="Use a .ttf, .otf or .woff2 file">Load Font File</button><button type="button" class="btn btn-sm" data-czx="getFonts" title="Open Google Fonts">Get Fonts</button></div>`)}
${row("Tab indicator", seg("tabStyle", [
    ["pill", "Filled Pill"],
    ["discord", "Soft Block"],
    ["underline", "Edge Line"],
    ["minimal", "Minimal"]
  ]))}
${row("Text scale", seg("fontScale", [[90, "90%"], [95, "95%"], [100, "100%"], [107, "107%"], [114, "114%"]]))}
</div>`;
}

function renderWallpapersSection(ui, seg) {
  const gameNames = [];
  (state.games || []).concat(state.offlineGames || []).forEach((g) => {
    if (g && g.name && !gameNames.includes(g.name) && gameNames.length < 7) gameNames.push(g.name);
  });
  if (!gameNames.length) {
    ["Elden Ring", "Wuthering Waves", "Cyberpunk 2077", "League of Legends", "Sekiro", "Black Myth: Wukong"].forEach((n) => gameNames.push(n));
  }

  const quickChips = gameNames.map((nm) =>
    `<button type="button" class="chip" data-cz="wpQuick" data-val="${escH(nm)}">${escH(nm)}</button>`
  ).join("");

  const fltBtns = [["all", "All"], ["live", "Animated"], ["static", "Static HD"]].map(([v, t]) =>
    `<button type="button" class="seg-btn ${wpFilter === v ? "active" : ""}" data-cz="wpFilter" data-val="${v}">${t}</button>`
  ).join("");

  const isLiveActive = Boolean(ui.useWallpaper && ui.wallpaperKind === "video" && (activeLiveStreamUrl || ui.liveWallpaperName));

  const cards = wpItems.length
    ? `<div class="wp-grid">${wpItems.map((it, idx) => {
        const working = wpWorkingIdx === idx;
        const actions = it.is_live
          ? `<button type="button" class="btn btn-accent btn-sm" style="flex:1;" data-cz="wpLiveApp" data-idx="${idx}" ${working ? "disabled" : ""}>${working ? "Downloading..." : "Use Live in App"}</button>` +
            `<button type="button" class="btn btn-sm" data-cz="wpAppBg" data-idx="${idx}" ${working ? "disabled" : ""} title="Use still preview image">Still</button>` +
            `<button type="button" class="btn btn-sm" data-cz="wpOpenPage" data-idx="${idx}" title="Open source page in browser">Source</button>`
          : `<button type="button" class="btn btn-accent btn-sm" style="flex:1;" data-cz="wpAppBg" data-idx="${idx}" ${working ? "disabled" : ""}>${working ? "Working..." : "Use in App"}</button>` +
            `<button type="button" class="btn btn-sm" style="flex:1;" data-cz="wpDesktop" data-idx="${idx}" ${working ? "disabled" : ""}>Set Desktop</button>` +
            `<button type="button" class="btn btn-sm" data-cz="wpOpenPage" data-idx="${idx}">Source</button>`;
        return `<div class="wp-card">` +
          `<div class="wp-media" style="cursor:zoom-in;" data-czx="wpPreview" data-idx="${idx}" title="Click to preview">` +
          `<img class="wp-thumb-img" src="${escH(it.thumb_url)}" alt="${escH(it.title)}" loading="lazy" />` +
          `<span class="wp-tag ${it.is_live ? "live" : ""}">${it.is_live ? "Animated Loop" : escH(it.source || "Static HD")}</span>` +
          `<span class="wp-res">${escH(it.resolution)}</span></div>` +
          `<div class="wp-body">` +
          `<div style="font-weight:700;font-size:12px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" title="${escH(it.title)}" dir="auto">${escH(it.title)}</div>` +
          `<div class="s5-r" style="margin-top:auto;">${actions}</div></div></div>`;
      }).join("")}</div>`
    : `<div class="card"><div class="sec-sub">${wpBusy ? "Searching animated loops and static HD game wallpapers..." : "Search any game title above or pick one of your games to browse static HD and animated live wallpapers."}</div></div>`;

  return `<div class="card s5-c">
<div class="s5-sb">
<div><div class="sec-title">Live Video &amp; Resource Saver</div>
<div class="sec-sub">Stream local or downloaded .mp4 / .webm loops behind ZM Core with automatic pause while gaming.</div></div>
<div class="s5-r">
<span class="mini-tag" id="zm-live-status-pill">${escH(isLiveActive ? liveStatusLabel : "No Live Video")}</span>
<button type="button" class="btn btn-accent btn-sm" data-cz="pickLiveVideo">Choose Local .mp4 / .webm</button>
${(ui.useWallpaper || isLiveActive || isDataImage(ui.wallpaperDataUrl)) ? `<button type="button" class="btn btn-sm ${ui.useWallpaper ? "active" : ""}" data-cz="wallpaper">Background: ${ui.useWallpaper ? "On" : "Off"}</button><button type="button" class="btn btn-sm" data-cz="clearPhoto">Clear</button>` : ""}
</div></div>
<div class="opt-row">
<div><div style="font-size:12.5px;font-weight:600;">Pause live wallpaper automatically</div>
<div class="sec-sub">Choose whether video freezes immediately when ZM Core loses focus or only when minimized / in tray.</div></div>
${seg("livePauseMode", [["focus", "When Unfocused (0% in Game)"], ["tray", "Minimize / Tray Only"]])}
</div>
<div class="opt-row">
<div><div style="font-size:12.5px;font-weight:600;">Wallpaper files on this PC</div>
<div class="sec-sub" id="czx-cache-size">Checking...</div></div>
<div class="s5-r"><button type="button" class="btn btn-sm" data-czx="cacheOpen">Open Folder</button><button type="button" class="btn btn-sm" data-czx="cacheClean">Remove Unused</button></div>
</div>
</div>

<div class="card s5-c">
<div class="s5-sb">
<div><div class="sec-title">Online Game Wallpaper Search</div>
<div class="sec-sub">Click 'Use Live in App' on Animated cards to download &amp; loop directly inside ZM Core, or apply Static HD frames to Windows Desktop.</div></div>
<div class="s5-r"><div class="seg-group">${fltBtns}</div><select class="sel" data-czx-res="1" title="Smallest size to show" style="font-size:11.5px;padding:4px 8px;">${[["1920x1080", "1080p or larger"], ["2560x1440", "1440p or larger"], ["3440x1440", "Ultrawide 21:9"], ["3840x2160", "4K or larger"], ["7680x4320", "8K"]].map(([v, t]) => `<option value="${v}" ${wpRes === v ? "selected" : ""}>${t}</option>`).join("")}</select></div></div>
<form id="cz-wp-form" class="s5-r">
<input type="text" class="inp" id="cz-wp-inp" dir="auto" value="${escH(wpQuery)}" placeholder="Search game title (e.g. Elden Ring, Wuthering Waves, Cyberpunk 2077)..." style="flex:1;min-width:220px;" />
<button type="submit" class="btn btn-accent" ${wpBusy ? "disabled" : ""}>${wpBusy ? "Searching..." : "Search"}</button>
</form>
<div class="s5-r"><span class="sec-sub" style="font-size:11px;">Quick search:</span>${quickChips}</div>
</div>
${cards}
${wpItems.length ? `<button type="button" class="btn" style="align-self:center;" data-czx="wpMore" ${wpMoreBusy ? "disabled" : ""}>${wpMoreBusy ? "Loading..." : "Load More"}</button>` : ""}`;
}

let webPrefs = null;
let webRestart = false;
async function toggleWebPref(d) {
  if (!webPrefs || !window.isRustEngine()) return;
  const next = Object.assign({}, webPrefs, { [d.key]: !webPrefs[d.key] });
  const r = await tryRust("set_web_prefs", { adBlock: Boolean(next.ad_block), lite: Boolean(next.lite), sleep: Boolean(next.sleep) });
  if (!r.ok) { note("This setting could not be saved: " + r.error); return; }
  webPrefs = next;
  webRestart = Boolean(r.value);
  renderPage();
  note(webRestart ? "Saved. Quit ZM Core from the tray and open it again to use it." : "Saved.");
}
function websitePrefsHtml() {
  if (!webPrefs) {
    webPrefs = { ad_block: false, lite: false, sleep: true };
    tryRust("get_web_prefs").then((r) => { if (r.ok && r.value) { webPrefs = r.value; renderPage(); } });
  }
  const line = (key, title, desc) =>
    `<div class="opt-row"><div><div style="font-size:12.5px;font-weight:600;">${title}</div><div class="sec-sub">${desc}</div></div>` +
    `<button type="button" class="btn btn-sm ${webPrefs[key] ? "active" : ""}" data-czx="webPref" data-key="${key}">${webPrefs[key] ? "On" : "Off"}</button></div>`;
  return `<div class="card s5-c"><div class="s5-sb"><span class="sec-title">Websites</span>${webRestart ? '<span class="mini-tag" style="color:var(--warn);">Restart ZM Core to apply</span>' : ""}</div>` +
    line("ad_block", "Ad shield", "Blocks ads and trackers with EasyList and EasyPrivacy. Works at once. YouTube ads are not blocked. If a site breaks, click Shield in the Websites tab.") +
    line("sleep", "Sleep when hidden", "A website that stays hidden for a minute stops using the processor. It wakes without a reload. For use with Close When Leaving off.") +
    line("lite", "Lite Mode", "Uses fewer browser processes and pauses video when a website is hidden.") + `</div>`;
}

window.__zmOpenCustomizeHotkeys = function () {
  czSubTab = "icon";
  if (typeof window.goPage === "function") window.goPage("customize");
  renderPage();
  setTimeout(() => {
    const el = $("zm-hotkeys-card");
    if (el && el.scrollIntoView) el.scrollIntoView({ behavior: "smooth", block: "start" });
  }, 40);
};
if (window.ZM && typeof ZM.on === "function") {
  ZM.on("hotkeysChanged", () => {
    if (state.activePage === "customize" && czSubTab === "icon") renderPage();
    if (window.ZMHotkeys) window.ZMHotkeys.syncLabelsDom();
  });
}
function renderIconAndWindowsSection(ui, seg, row) {
  const hkHtml = (window.ZMHotkeys && typeof window.ZMHotkeys.renderCardHtml === "function") ? window.ZMHotkeys.renderCardHtml() : "";
  return websitePrefsHtml() + hkHtml + renderIconAndWindowsBody(ui, seg, row);
}
function renderIconAndWindowsBody(ui, seg, row) {
  const sys = (key, title, desc, on, off) =>
    `<div class="opt-row"><div><div style="font-size:12.5px;font-weight:600;">${title}</div><div class="sec-sub">${desc}</div></div>` +
    `<button type="button" class="btn btn-sm ${ui[key] ? "active" : ""}" data-cz="system" data-key="${key}">${ui[key] ? on : off}</button></div>`;

  const fgSwatches = QUICK_ACCENTS.slice(0, 8).map((hx) =>
    `<button type="button" class="acc-dot ${ui.iconColorMode === "custom" && ui.iconFg.toLowerCase() === hx.toLowerCase() ? "active" : ""}" style="background:${hx};" data-cz="iconQuickFg" data-val="${hx}" title="Emblem ${hx}"></button>`
  ).join("");

  const shapeCards = ICON_SHAPES.map((p) => {
    const src = getIconPreviewUrl(p.id);
    return `<button type="button" class="ico-card ${ui.appIconId === p.id ? "active" : ""}" data-cz="iconPreset" data-id="${p.id}">` +
      `<img class="ico-img" src="${src}" alt="${escH(p.name)}" />` +
      `<div style="min-width:0;"><div style="font-weight:700;font-size:12.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">${escH(p.name)}</div>` +
      `<div class="sec-sub" style="font-size:10.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">${escH(p.sub)}</div></div></button>`;
  }).join("");

  const customCard = isDataImage(ui.customIconPreview)
    ? `<button type="button" class="ico-card ${ui.appIconId === "custom" ? "active" : ""}" data-cz="reapplyCustomIcon">` +
      `<img class="ico-img" src="${ui.customIconPreview}" alt="Uploaded Icon" />` +
      `<div style="min-width:0;"><div style="font-weight:700;font-size:12.5px;">Uploaded File</div><div class="sec-sub" style="font-size:10.5px;">Custom image</div></div></button>`
    : "";

  return `<div class="card s5-c">
<div class="s5-sb">
<div><div class="sec-title">Custom Icon Studio (16 / 32 / 48 / 128 Multi-Size .ico)</div>
<div class="sec-sub">6 static matte marks + 4 stylized glow emblems — zero duplicate recolors, with customizable colors &amp; finish.</div></div>
<div class="s5-r">
<button type="button" class="btn btn-sm" data-cz="pickIcon">Upload .ico / .png</button>
<button type="button" class="btn btn-accent btn-sm" data-cz="reapplyActiveIcon">Apply Current Style</button>
</div></div>

<div class="grid-2">
<div style="display:flex;flex-direction:column;gap:8px;">
${row("Color source", seg("iconColorMode", [["preset", "Shape Defaults"], ["custom", "Custom Colors"]]))}
${row("Custom colors", `<div class="s5-r"><span class="sec-sub">Emblem</span><input type="color" class="clr-inp" value="${safeHex(ui.iconFg, "#76b900")}" data-cz-icolor="iconFg" /><span class="sec-sub">Tile</span><input type="color" class="clr-inp" value="${safeHex(ui.iconBg, "#11151c")}" data-cz-icolor="iconBg" /><span class="sec-sub">Glow</span><input type="color" class="clr-inp" value="${safeHex(ui.iconGlowColor, "#76b900")}" data-cz-icolor="iconGlowColor" /></div>`)}
<div class="s5-r"><span class="sec-sub">Quick emblem color:</span>${fgSwatches}<button type="button" class="btn btn-sm" style="height:22px;font-size:10.5px;" data-cz="iconMatchTheme">Match Theme</button></div>
</div>
<div style="display:flex;flex-direction:column;gap:8px;">
${row("Glow / finish", seg("iconGlow", [["none", "Static Matte"], ["soft", "Soft Bloom"], ["neon", "Neon Rim"]]))}
${row("Tile shape", seg("iconTile", [["squircle", "Squircle"], ["sharp", "Sharp"], ["circle", "Circle"]]))}
</div>
</div>

<div class="ico-grid">${shapeCards}${customCard}</div>
</div>

<div class="card s5-c">
<div class="sec-title">Windows Behavior</div>
${sys("autostart", "Open with Windows", "Opens ZM Core when you sign in", "On", "Off")}
${sys("closeToTray", "Close button hides to the tray", "ZM Core keeps running for shortcuts and the HUD", "On", "Off")}
${sys("pinnedTop", "Keep on top", "Stays above other windows", "On", "Off")}
${sys("miniMode", "Side panel size", "A narrow window for a second screen", "On", "Off")}
</div>

${fanCheckHtml()}

<div class="card s5-sb">
<div><div class="sec-title">Support Report</div><div class="sec-sub">Saves a text file with your laptop model, sensors and logs. Your Windows folder name and API keys are removed.</div></div>
<button type="button" class="btn btn-accent btn-sm" data-czx="supportReport">Save Report</button>
</div>`;
}

function renderPage() {
  const page = $("page-customize");
  if (!page) return;
  const ui = ensureUi();
  const seg = (key, pairs) =>
    `<div class="seg-group">${pairs.map(([v, t]) => `<button type="button" class="seg-btn ${String(ui[key]) === String(v) ? "active" : ""}" data-cz="set" data-key="${key}" data-val="${v}">${t}</button>`).join("")}</div>`;
  const row = (label, control) => `<div class="opt-row"><span class="sec-sub">${label}</span>${control}</div>`;

  const navBtns = [
    ["themes", "Themes & Surface"],
    ["layout", "Layouts & Fonts"],
    ["wallpapers", "Wallpapers (Static & Live)"],
    ["icon", "App Icon & System"]
  ].map(([id, lbl]) =>
    `<button type="button" class="seg-btn ${czSubTab === id ? "active" : ""}" data-cz="subtab" data-val="${id}">${lbl}</button>`
  ).join("");

  let bodyHtml = "";
  if (czSubTab === "layout") bodyHtml = renderLayoutSection(ui, seg, row);
  else if (czSubTab === "wallpapers") bodyHtml = renderWallpapersSection(ui, seg);
  else if (czSubTab === "icon") bodyHtml = renderIconAndWindowsSection(ui, seg, row);
  else bodyHtml = renderThemesSection(ui, seg, row);

  page.innerHTML = `<div class="card s5-sb">
<div class="seg-group">${navBtns}</div>
<div class="s5-r">
<button type="button" class="btn btn-sm" data-cz="saveTheme">+ Save Preset</button>
<button type="button" class="btn btn-sm" data-cz="import">Restore Backup</button>
<button type="button" class="btn btn-accent btn-sm" data-cz="export">Save Backup</button>
</div>
</div>
${bodyHtml}`;

  if (czSubTab === "wallpapers") wallpaperCache("info");
  const wpForm = $("cz-wp-form");
  if (wpForm) {
    wpForm.onsubmit = (ev) => { ev.preventDefault(); runWallpaperSearch(); };
  }
}

// ======================= CLICK & INPUT HANDLERS =======================

function navigateWithSubTarget(pageId, subSpec) {
  if (subSpec && subSpec.startsWith("cz:")) {
    czSubTab = subSpec.slice(3) || "themes";
  }
  if (typeof window.goPage === "function") window.goPage(pageId);
  if (pageId === "customize") renderPage();
  if (subSpec && subSpec.startsWith("rw:")) {
    const targetTab = subSpec.slice(3);
    setTimeout(() => {
      const btn = document.querySelector(`#rw-subnav-bar [data-rw="tab"][data-arg="${targetTab}"]`);
      if (btn) btn.click();
    }, 45);
  }
}

const CLICK = {
  subtab: (d) => {
    czSubTab = d.val || "themes";
    renderPage();
    if (czSubTab === "wallpapers" && !wpItems.length && !wpBusy && window.isRustEngine()) {
      const firstGame = ((state.games || [])[0] || (state.offlineGames || [])[0] || {}).name || "Elden Ring";
      runWallpaperSearch(firstGame);
    }
  },
  set: (d) => {
    if (["iconGlow", "iconTile"].includes(d.key)) state.ui.iconColorMode = "custom";
    setField(d.key, d.val);
    if (["iconColorMode", "iconGlow", "iconTile"].includes(d.key) && state.ui.appIconId !== "default" && state.ui.appIconId !== "custom") {
      applyIconShape(state.ui.appIconId, false);
    }
  },
  theme: (d) => window.applyCuratedTheme(d.id),
  deleteTheme: (d, el) => { if (zmConfirmClick(el, "Delete?")) deleteTheme(d.id); },
  saveTheme: () => saveTheme(),
  classicPreset: () => {
    openGroupId = "";
    Object.assign(state.ui, {
      layoutMode: "classic", fontPreset: "system", fontScale: 100, density: "normal", tabStyle: "pill", cardFinish: "matte",
      themeId: "geforce", accent: "#76b900", bg: "#090d14", radius: 10, surfaceLift: 1, borderStrength: 10
    });
    commit("Restored Standard Sidebar layout, default scale, and default palette.");
  },
  pickPhoto: () => window.pickPhotoForTheme(),
  pickLiveVideo: () => pickLocalLiveVideo(),
  photoToDesktop: () => setSavedAppPhotoAsDesktop(),
  wallpaper: () => { state.ui.useWallpaper = !state.ui.useWallpaper; commit(); },
  clearPhoto: () => {
    activeLiveStreamUrl = "";
    Object.assign(state.ui, { wallpaperDataUrl: "", liveWallpaperName: "", wallpaperKind: "image", useWallpaper: false, extractedPalette: [] });
    commit("Background removed.");
  },
  wpFilter: (d) => { wpFilter = d.val || "all"; runWallpaperSearch(); },
  wpQuick: (d) => { wpQuery = d.val || ""; runWallpaperSearch(wpQuery); },
  wpAppBg: (d) => applyRemoteWallpaperToApp(Number(d.idx)),
  wpLiveApp: (d) => installRemoteLiveWallpaperToApp(Number(d.idx)),
  wpDesktop: (d) => applyRemoteWallpaperToDesktop(Number(d.idx)),
  wpOpenPage: (d) => openWallpaperExternalPage(Number(d.idx)),
  iconPreset: (d) => applyIconShape(d.id, false),
  iconQuickFg: (d) => {
    Object.assign(state.ui, { iconColorMode: "custom", iconFg: d.val, iconGlowColor: d.val });
    iconPreviewCache = {};
    if (state.ui.appIconId === "default" || state.ui.appIconId === "custom") state.ui.appIconId = "dual_slash";
    commit();
    applyIconShape(state.ui.appIconId, false);
  },
  iconMatchTheme: () => {
    Object.assign(state.ui, {
      iconColorMode: "custom",
      iconFg: safeHex(state.ui.accent, "#76b900"),
      iconBg: safeHex(state.ui.bg, "#090d14"),
      iconGlowColor: safeHex(state.ui.accent, "#76b900")
    });
    iconPreviewCache = {};
    if (state.ui.appIconId === "default" || state.ui.appIconId === "custom") state.ui.appIconId = "dual_slash";
    commit();
    applyIconShape(state.ui.appIconId, false);
  },
  reapplyActiveIcon: () => {
    const id = (state.ui.appIconId && state.ui.appIconId !== "default" && state.ui.appIconId !== "custom")
      ? state.ui.appIconId
      : "dual_slash";
    applyIconShape(id, false);
  },
  pickIcon: () => pickCustomAppIcon(),
  reapplyCustomIcon: () => { if (isDataImage(state.ui.customIconPreview)) applyImageDataUrlAsAppIcon(state.ui.customIconPreview, false); },
  grpHome: () => {
    if (!state.ui.groupDrawerPinned) openGroupId = "";
    if (typeof window.goPage === "function") window.goPage("home");
    renderWorkspaceLayouts();
    requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
  },
  toggleGrp: (d) => {
    openGroupId = openGroupId === d.id ? "" : (d.id || "");
    renderWorkspaceLayouts();
    requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
  },
  closeGrpDrawer: () => {
    state.ui.groupDrawerPinned = false;
    openGroupId = "";
    saveState();
    renderWorkspaceLayouts();
    requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
  },
  pinGrpDrawer: () => {
    state.ui.groupDrawerPinned = !state.ui.groupDrawerPinned;
    saveState();
    renderWorkspaceLayouts();
  },
  grpGo: (d) => {
    if (!state.ui.groupDrawerPinned) openGroupId = "";
    navigateWithSubTarget(d.page || "home", d.sub || "");
    renderWorkspaceLayouts();
    requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
  },
  edgeGo: (d) => {
    edgeSheetOpen = false;
    if (d.val && typeof window.goPage === "function") window.goPage(d.val);
    renderWorkspaceLayouts();
    requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
  },
  goTab: (d) => { if (d.val && typeof window.goPage === "function") window.goPage(d.val); },
  openPinSite: (d) => {
    if (!d.id) return;
    if (!state.ui.groupDrawerPinned) openGroupId = "";
    state.activeSiteId = d.id;
    saveState();
    if (typeof window.goPage === "function") window.goPage("web");
    if (typeof window.openSiteInDock === "function") window.openSiteInDock(d.id);
    renderWorkspaceLayouts();
  },
  hudToggle: () => { if (typeof window.togglePerfOverlayUi === "function") window.togglePerfOverlayUi(); },
  quickJump: () => {
    const qBtn = document.querySelector("[data-shell='quickJump']");
    if (qBtn) qBtn.click();
  },
  system: (d) => window.toggleSystemBehavior(d.key),
  export: () => window.exportFullProfileJson(),
  import: (d, el) => { if (zmConfirmClick(el, "Replace everything?")) window.importFullProfileJson(); }
};

document.addEventListener("click", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-cz]") : null;
  if (el) {
    if (el.dataset.cz === "deleteTheme") ev.stopPropagation();
    const fn = CLICK[el.dataset.cz];
    if (fn) fn(el.dataset, el);
    return;
  }
  // Auto-close unpinned 1B group drawer when clicking anywhere in the main stage
  if (state.ui && state.ui.layoutMode === "discord" && !state.ui.groupDrawerPinned && openGroupId) {
    if (ev.target && ev.target.closest && ev.target.closest("main.stage")) {
      openGroupId = "";
      renderWorkspaceLayouts();
      requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
    }
  }
});

document.addEventListener("input", (ev) => {
  const key = ev.target && ev.target.dataset ? ev.target.dataset.czRange : "";
  if (!key) return;
  state.ui[key] = Number(ev.target.value);
  const dim = key === "wallpaperDim", lbl = $(dim ? "wp-dim-lbl" : "wp-blur-lbl");
  if (lbl) lbl.textContent = ev.target.value + (dim ? "%" : "px");
  applyTheme();
});

document.addEventListener("change", (ev) => {
  const d = ev.target && ev.target.dataset;
  if (!d) return;
  if (d.czRange) saveState();
  else if (d.czColor) setField(d.czColor, ev.target.value);
  else if (d.czIcolor) {
    state.ui.iconColorMode = "custom";
    state.ui[d.czIcolor] = ev.target.value;
    iconPreviewCache = {};
    if (state.ui.appIconId === "default" || state.ui.appIconId === "custom") state.ui.appIconId = "dual_slash";
    commit();
    applyIconShape(state.ui.appIconId, false);
  } else if (d.czText) {
    const clean = String(ev.target.value || "").trim();
    if (clean) setField(d.czText, clean, "Updated " + (d.czText === "badge" ? "header label." : "display name."));
  }
});

document.addEventListener("error", (ev) => {
  const t = ev.target;
  if (t && t.tagName === "IMG" && t.classList && t.classList.contains("wp-thumb-img")) {
    t.classList.add("broken");
  }
}, true);

document.addEventListener("dragover", (ev) => ev.preventDefault());
document.addEventListener("drop", (ev) => {
  ev.preventDefault();
  if (ev.target && ev.target.closest && ev.target.closest("#s5-drop")) {
    readDroppedFile(ev.dataTransfer && ev.dataTransfer.files[0]);
  }
});

window.addEventListener("focus", () => { appHasFocus = true; syncLiveVideoPlayback(); });
window.addEventListener("blur", () => { appHasFocus = false; syncLiveVideoPlayback(); });
document.addEventListener("visibilitychange", () => { syncLiveVideoPlayback(); });

ZM.on("applyUi", () => { ensureGuideTabOrder(); applyTheme(); });
ZM.on("renderAll", () => { ensureGuideTabOrder(); renderWorkspaceLayouts(); renderPage(); });
ZM.on("clockTick", () => {
  const el = $("zm-console-clock"), src = $("live-clock-txt");
  if (el && src && src.textContent !== "--:--" && el.textContent !== src.textContent) el.textContent = src.textContent;
});
ZM.on("pageChange", (pid) => {
  ensureGuideTabOrder();
  syncLiveVideoPlayback();
  renderWorkspaceLayouts();
  if (pid === "customize") renderPage();
});
ZM.on("cmdItems", () => [
  { title: "Browse Static & Live Game Wallpapers", tag: "Wallpapers", run: () => { czSubTab = "wallpapers"; goPage("customize"); } },
  { title: "Choose Local Live Video Wallpaper (.mp4 / .webm)", tag: "Wallpapers", run: () => { czSubTab = "wallpapers"; goPage("customize"); pickLocalLiveVideo(); } },
  { title: "Switch to Grouped Rail + Drawer Layout", tag: "Layout", run: () => setField("layoutMode", "discord", "Layout: Grouped Rail + Drawer") },
  { title: "Switch to Bottom Floating Dock Layout", tag: "Layout", run: () => setField("layoutMode", "dock", "Layout: Bottom Floating Dock") },
  { title: "Switch to Auto-Hide Edge Sheet Layout", tag: "Layout", run: () => setField("layoutMode", "edgesheet", "Layout: Auto-Hide Edge Sheet") },
  { title: "Open Custom Icon Studio", tag: "Customize", run: () => { czSubTab = "icon"; goPage("customize"); } },
  { title: "Save a Backup", tag: "Backup", run: () => window.exportFullProfileJson() }
]);

function boot() {
  ensureUi();
  applyTheme();
  renderPage();
  setTimeout(ensureGuideTabOrder, 480);
  setTimeout(reconnectLiveWallpaperOnBoot, 650);
  restoreOwnFont();
  setTimeout(loadInstalledFonts, 900);
  let msg = "";
  try { msg = sessionStorage.getItem("zm_restore_note") || ""; sessionStorage.removeItem("zm_restore_note"); } catch (e) {}
  if (msg) setTimeout(() => note(msg), 1500);
}
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot);
else boot();
})();