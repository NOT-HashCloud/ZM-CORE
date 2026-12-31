var cfg = {
  preset: "nvidia_stats", layout: "horizontal", backdrop: "nv_tiles",
  accent: "#76b900", scale: "md",
  metrics: "fps,gpu,temp,gpu_clock,gpu_power,vram_clock,cpu,cpu_temp,cpu_clock,cpu_power",
  show_graphs: false, show_bars: true, clip_toast: true, poll_ms: 1200, unlocked: false,
  columns: 2, label_mode: "full", exact_decimals: true, temp_alert: true,
  no_bg: false, bg_color: "#0b0e14", text_color: "#f8fafc", radius_px: 16
};

var DEG = "\u00B0";
var STATE_KEY = "zm_core_v30_state";
var PING_EVERY_MS = 10000;
var MAX_HIST = 24;
var lastPing = "--", lastJitter = "--", pingOk = true, lastData = null;
var histFps = [], histCpu = [], histGpu = [], histPing = [];
var prevClipsCount = -1, toastTimer = null, pollTimer = null, polling = false, currentPollMs = 1200;
var failCount = 0, lastItemCount = 0;
var lastFitW = 0, lastFitH = 0, builtKey = "";
var pingGames = [], pingGamesDirty = true, lastPingHost = "";

function getInv() {
  var t = window.__TAURI__;
  return t && (t.invoke || (t.tauri && t.tauri.invoke) || (t.core && t.core.invoke));
}
function pushHist(arr, val) { arr.push(Number(val) || 0); if (arr.length > MAX_HIST) arr.shift(); }

// FIX #135: saved styles can come from an imported backup, so nothing unexpected gets through
function safeColor(v, fallback) { return /^#[0-9a-fA-F]{6}$/.test(String(v || "")) ? String(v) : fallback; }
function safeWord(v, fallback) { return /^[a-z0-9_-]{1,24}$/.test(String(v || "")) ? String(v) : fallback; }
function mergeStyle(s) {
  var next = Object.assign({}, cfg, s || {});
  next.accent = safeColor(next.accent, "#76b900");
  next.bg_color = safeColor(next.bg_color, "#0b0e14");
  next.text_color = safeColor(next.text_color, "#f8fafc");
  next.backdrop = safeWord(next.backdrop, "nv_tiles");
  next.layout = safeWord(next.layout, "horizontal");
  next.scale = safeWord(next.scale, "md");
  next.preset = safeWord(next.preset, "nvidia_stats");
  next.label_mode = safeWord(next.label_mode, "full");
  cfg = next;
}

function hexToRgba(hex, alpha) {
  var h = safeColor(hex, "#0b0e14").slice(1);
  return "rgba(" + parseInt(h.slice(0, 2), 16) + "," + parseInt(h.slice(2, 4), 16) + "," + parseInt(h.slice(4, 6), 16) + "," + alpha.toFixed(3) + ")";
}

function calcGridCols(itemCount, reqCols, layout) {
  if (itemCount <= 1 || layout === "vertical") return 1;
  var c = Number(reqCols) || 0;
  if (c > 0) return Math.min(c, itemCount);
  if (itemCount <= 3) return itemCount;
  if (itemCount === 4) return 2;
  if (itemCount <= 6) return 3;
  if (itemCount <= 8) return 4;
  return 2;
}

function requestWindowFit() {
  var root = document.getElementById("hud-root"), inv = getInv();
  if (!root || !inv) return;
  var rect = root.getBoundingClientRect();
  var w = Math.ceil(Math.max(rect.width, root.offsetWidth)) + 2;
  var h = Math.ceil(Math.max(rect.height, root.offsetHeight)) + 2;
  if (Math.abs(w - lastFitW) >= 2 || Math.abs(h - lastFitH) >= 2) {
    lastFitW = w; lastFitH = h;
    inv("fit_overlay_bounds", { width: w, height: h }).catch(function () {});
  }
}
if (window.ResizeObserver) {
  new ResizeObserver(function () { requestWindowFit(); }).observe(document.getElementById("hud-root"));
}

// Drag anywhere on the HUD while it is unlocked
document.addEventListener("mousedown", function (ev) {
  if (!cfg.unlocked || ev.button !== 0) return;
  var t = ev.target;
  if (t && t.closest && t.closest("#lock-btn")) return;
  ev.preventDefault();
  var inv = getInv();
  if (inv) inv("control_overlay_drag", { action: "start_drag" }).catch(function () {});
}, true);

window.lockHudNow = function () {
  var inv = getInv();
  if (inv) inv("control_overlay_drag", { action: "lock" }).catch(function () {});
};

function isTransparent() {
  var op = cfg.opacity != null ? Number(cfg.opacity) : 92;
  return Boolean(cfg.no_bg || cfg.backdrop === "text_only" || op <= 0);
}

function syncBodyStyle(itemCount) {
  lastItemCount = itemCount;
  var rad = Math.max(0, Math.min(28, Number(cfg.radius_px != null ? cfg.radius_px : 16) || 0));
  var trad = Math.max(0, Math.round(rad * 0.62));
  var opNum = cfg.opacity != null ? (Number(cfg.opacity) || 0) : 92;
  var noBg = isTransparent();
  var bgAlpha = noBg ? 0 : Math.max(0, Math.min(1, opNum / 100));
  var baseHex = cfg.backdrop === "oled" ? "#000000" : cfg.bg_color;

  var rs = document.documentElement.style;
  rs.setProperty("--acc", cfg.accent);
  rs.setProperty("--bg-rgba", noBg ? "rgba(0,0,0,0)" : hexToRgba(baseHex, bgAlpha));
  rs.setProperty("--tile-rgba", noBg ? "rgba(0,0,0,0)" : ("rgba(255,255,255," + (0.06 * bgAlpha).toFixed(3) + ")"));
  rs.setProperty("--tile-bdr", noBg ? "transparent" : ("rgba(255,255,255," + (0.085 * bgAlpha).toFixed(3) + ")"));
  rs.setProperty("--card-bdr", noBg ? "transparent" : ("rgba(255,255,255," + (0.12 * bgAlpha).toFixed(3) + ")"));
  rs.setProperty("--txtc", cfg.text_color);
  rs.setProperty("--rad", rad + "px");
  rs.setProperty("--trad", trad + "px");

  var cls = "bg-" + cfg.backdrop + " lay-" + cfg.layout + " sc-" + cfg.scale;
  if (noBg) cls += " no-bg";
  if (cfg.label_mode === "numbers") cls += " lbl-numbers";
  if (itemCount === 1) cls += " solo-item";
  if (cfg.unlocked) cls += " unlocked";
  if (failCount >= 2) cls += " stale";
  if (document.body.className !== cls) document.body.className = cls;
}

function applyPollSpeed() {
  var next = Math.max(500, Math.min(4000, Number(cfg.poll_ms) || 1200));
  var changed = next !== currentPollMs;
  currentPollMs = next;
  return changed;
}

window.applyHudStyle = function (s) {
  if (!s) return;
  mergeStyle(s);
  lastFitW = 0; lastFitH = 0;
  syncBodyStyle(activeMetricList().length);
  if (applyPollSpeed() && !polling) schedulePoll(currentPollMs);
  if (lastData) renderHud(lastData);
  setTimeout(requestWindowFit, 15);
};

// FIX #42: GPU voltage was never a trustworthy reading, so it is gone from every preset
function activeMetricList() {
  if (cfg.preset === "fps_only") return ["fps"];
  if (cfg.preset === "nvidia_stats") return ["fps","gpu","temp","gpu_clock","gpu_power","vram_clock","cpu","cpu_temp","cpu_clock","cpu_power"];
  if (cfg.preset === "minimal") return ["fps","gpu","temp","ping"];
  if (cfg.preset === "esports") return ["fps","cpu","gpu","temp","ping","jitter"];
  if (cfg.preset === "basic") return ["fps","cpu","gpu","temp","ram","ping"];
  if (cfg.preset === "advanced") return ["fps","gpu","gpu_clock","vram_clock","gpu_power","temp","vram","cpu","cpu_clock","cpu_power","cpu_temp"];
  if (cfg.preset === "laptop") return ["fps","cpu","cpu_temp","cpu_power","gpu","temp","gpu_power","ram","battery","clock_time"];
  return String(cfg.metrics || "fps,cpu,gpu,temp,ram,ping").split(",").map(function (x) {
    var t = x.trim();
    if (t === "clock") return "gpu_clock";
    if (t === "power") return "gpu_power";
    return t;
  }).filter(function (x) { return x && x !== "gpu_volt"; });
}

function buildEntry(id, d) {
  var g = d.gpu || {}, c = d.cpu || {};
  var ex = cfg.exact_decimals !== false;
  var full = cfg.label_mode === "full";
  var numsOnly = cfg.label_mode === "numbers";
  var isStrip = cfg.backdrop === "nv_strip";
  var hotAlert = Boolean(cfg.temp_alert);
  var wattUnit = (full && !numsOnly && !isStrip) ? "Watts" : "W";
  var wantFpsUnit = !isStrip && (full || numsOnly || cfg.backdrop === "nv_tiles");
  // FIX #136/#38: a missing GPU reading shows "--", never a made-up 0
  var gOk = function (flag) { return Boolean(g.available) && g[flag] !== false; };

  switch (id) {
    // FIX #32: this counts desktop screen updates, so it says so
    case "fps": {
      var fv = Number(d.fps) || 0, fl = Number(d.fps_1pct_low) || 0;
      var fDisp = fv > 0 ? (isStrip && fl > 0 ? (fv + "  " + fl + " (1%L)") : String(fv)) : "--";
      var fCls = (isStrip || fv === 0) ? "" : (fv < 30 ? "bad" : (fv < 55 ? "warn" : "acc-txt"));
      var isGm = Boolean(d.fps_is_game);
      return { id: id, grp: "fps", lbl: full ? (isGm ? "Game FPS" : "Desktop FPS") : (isGm ? "G.FPS" : "D.FPS"), num: fDisp, unit: (wantFpsUnit && fv > 0) ? "FPS" : "", cls: fCls, hot: false };
    }
    case "fps_low": {
      var lf = Number(d.fps_1pct_low) || 0;
      return { id: id, grp: "fps", lbl: full ? (d.fps_is_game ? "Game 1% Low" : "Desktop 1% Low") : "1%L", num: lf > 0 ? String(lf) : "--", unit: (wantFpsUnit && lf > 0) ? "FPS" : "", cls: (!isStrip && lf > 0 && lf < 30) ? "warn" : "", hot: false };
    }
    case "gpu_clock":
      return { id: id, grp: "gpu", lbl: full ? "GPU Clock" : "G.CLK", num: gOk("has_clock") ? String(g.clock_mhz || 0) : "--", unit: "MHz", cls: "", hot: false };
    case "gpu_power": {
      var pw = gOk("has_power") ? Number(g.power_exact_w || g.power_w || 0).toFixed(ex && !isStrip ? 2 : 1) : "--";
      return { id: id, grp: "gpu", lbl: full ? "GPU Power" : "G.PWR", num: pw, unit: wattUnit, cls: "", hot: false };
    }
    case "temp": {
      var tOk = gOk("has_temp"), gt = tOk ? g.temp_c : 0;
      var gCls = (!tOk || isStrip) ? "" : (gt >= 84 ? "bad" : (gt >= 75 ? "warn" : ""));
      return { id: id, grp: "gpu", lbl: full ? "GPU Temp" : "G.TMP", num: tOk ? String(gt) : "--", unit: DEG + "C", cls: gCls, hot: hotAlert && gt >= 84 };
    }
    case "vram_clock":
      return { id: id, grp: "gpu", lbl: full ? "VRAM Clock" : "V.CLK", num: gOk("has_mem_clock") ? String(g.mem_clock_mhz || 0) : "--", unit: "MHz", cls: "", hot: false };
    case "gpu": {
      var lOk = gOk("has_load");
      return { id: id, grp: "gpu", lbl: full ? "GPU Load" : "GPU", num: lOk ? String(g.load_pct) : "--", unit: "%", cls: (!isStrip && lOk && g.load_pct >= 95) ? "warn" : "", bar: lOk ? g.load_pct : undefined, hot: false };
    }
    case "vram": {
      var vOk = gOk("has_vram") && g.vram_total_mb > 0;
      var vp = vOk ? ((g.vram_used_mb * 100) / g.vram_total_mb) : 0;
      return { id: id, grp: "gpu", lbl: full ? "VRAM Usage" : "VRAM", num: vOk ? (g.vram_used_mb / 1024).toFixed(1) : "--", unit: "GB", cls: vp >= 90 ? "warn" : "", bar: vOk ? vp : undefined, hot: false };
    }
    case "gpu_fan":
      return { id: id, grp: "gpu", lbl: full ? "GPU Fan" : "FAN", num: gOk("has_fan") ? String(g.fan_pct || 0) : "--", unit: "%", cls: "", hot: false };
    case "cpu_clock":
      return { id: id, grp: "cpu", lbl: full ? "CPU Clock" : "C.CLK", num: c.clock_mhz > 0 ? String(c.clock_mhz) : "--", unit: "MHz", cls: "", hot: false };
    case "cpu_power": {
      var cpw = c.has_power ? ((ex || isStrip) ? Number(c.power_w).toFixed(1) : String(Math.round(c.power_w))) : "--";
      return { id: id, grp: "cpu", lbl: full ? "CPU Power" : "C.PWR", num: cpw, unit: wattUnit, cls: "", hot: false };
    }
    case "cpu_temp": {
      var ct = c.has_temp ? c.temp_c : 0, zone = Boolean(c.has_temp && c.temp_is_zone);
      var cCls = (!c.has_temp || isStrip) ? "" : (ct >= 88 ? "bad" : (ct >= 78 ? "warn" : ""));
      return { id: id, grp: "cpu", lbl: full ? (zone ? "CPU Zone Temp" : "CPU Temp") : (zone ? "C.ZONE" : "C.TMP"), num: c.has_temp ? String(ct) : "--", unit: DEG + "C", cls: cCls, hot: hotAlert && ct >= 88 };
    }
    case "cpu": {
      var cu = typeof c.util_pct === "number" ? c.util_pct : d.cpu_pct;
      return { id: id, grp: "cpu", lbl: full ? "CPU Load" : "CPU", num: String(cu), unit: "%", cls: (!isStrip && cu >= 88) ? "warn" : "", bar: cu, hot: false };
    }
    case "ram":
      return { id: id, grp: "sys", lbl: full ? "System RAM" : "RAM", num: String(d.ram_pct), unit: "%", cls: d.ram_pct >= 88 ? "warn" : "", bar: d.ram_pct, hot: false };
    case "hz":
      return { id: id, grp: "sys", lbl: full ? "Display Hz" : "DISP", num: d.display_hz ? String(d.display_hz) : "--", unit: "Hz", cls: "", hot: false };
    case "battery": {
      var hasBat = d.battery_pct <= 100;
      var bt = hasBat ? ((d.ac_plugged ? "AC " : "BAT ") + d.battery_pct) : "AC";
      return { id: id, grp: "sys", lbl: full ? "Power" : "BAT", num: bt, unit: hasBat ? "%" : "", cls: (!d.ac_plugged && hasBat) ? "warn" : "ok", hot: false };
    }
    case "clock_time":
      return { id: id, grp: "sys", lbl: full ? "Local Time" : "TIME", num: String(d.clock_text || "--"), unit: "", cls: "", hot: false };
    case "ping":
      return { id: id, grp: "sys", lbl: full ? "Ping" : "PING", num: lastPing, unit: lastPing === "--" ? "" : "ms", cls: (isStrip || lastPing === "--") ? "" : (pingOk ? "ok" : "warn"), hot: false };
    case "jitter":
      return { id: id, grp: "sys", lbl: full ? "Jitter" : "JIT", num: lastJitter, unit: lastJitter === "--" ? "" : "ms", cls: "", hot: false };
    case "clips":
      return { id: id, grp: "sys", lbl: full ? "Session Clips" : "CLIPS", num: String(d.session_clips_count || 0), unit: "", cls: d.active_game ? "ok" : "", hot: false };
  }
  return null;
}

function fmtStdVal(e) {
  return e.num + (e.unit ? (e.unit === "%" || e.unit === (DEG + "C") ? e.unit : (" " + e.unit)) : "");
}

function fmtStripVal(e) {
  return e.num + (e.unit ? (" " + e.unit) : "");
}

function hasBar(e) { return Boolean(cfg.show_bars && !isTransparent() && typeof e.bar === "number"); }

function cellStdHtml(e) {
  var showBar = hasBar(e);
  var pct = showBar ? Math.max(2, Math.min(100, Math.round(e.bar))) : 0;
  var barClr = pct >= 90 ? "#ef4444" : (pct >= 78 ? "#eab308" : "var(--acc)");
  return '<div class="m-cell' + (e.hot ? " hot-alert" : "") + '" data-box="' + e.id + '">' +
    '<div class="m-top"><span class="lbl">' + e.lbl + '</span><span class="val ' + (e.cls || "") + '" data-val="' + e.id + '">' + fmtStdVal(e) + '</span></div>' +
    (showBar ? '<div class="mbar"><div class="mbar-fill" data-bar="' + e.id + '" style="width:' + pct + '%;background:' + barClr + ';"></div></div>' : '') +
  '</div>';
}

function tileNvHtml(e) {
  return '<div class="nv-tile' + (e.hot ? " hot-alert" : "") + '" data-box="' + e.id + '">' +
    '<span class="nv-tlbl">' + e.lbl + '</span>' +
    '<span class="nv-tval ' + (e.cls || "") + '"><span data-num="' + e.id + '">' + e.num + '</span><span class="nv-unit" data-unit="' + e.id + '">' + e.unit + '</span></span>' +
  '</div>';
}

function buildNvStripHtml(entries) {
  var pick = function (grp) { return entries.filter(function (e) { return e.grp === grp; }); };
  var fpsTag = (lastData && lastData.fps_is_game) ? "FPS" : "D.FPS";
  var groups = [[fpsTag, pick("fps")], ["GPU", pick("gpu")], ["CPU", pick("cpu")], ["SYS", pick("sys")]]
    .filter(function (g) { return g[1].length > 0; });

  return '<div class="nvs-line">' + groups.map(function (g, idx) {
    var tag = g[0];
    var vals = g[1].map(function (e) {
      var prefix = (tag === "SYS" && cfg.label_mode !== "numbers") ? ('<span class="nvs-tag" style="margin-right:3px;">' + e.lbl + '</span>') : '';
      return prefix + '<span class="nvs-val ' + (e.cls || "") + '" data-sval="' + e.id + '">' + fmtStripVal(e) + '</span>';
    }).join(" ");
    var hdr = (tag === "SYS") ? "" : ('<span class="nvs-tag">' + tag + '</span>');
    var sep = idx > 0 ? '<span class="nvs-sep">|</span>' : '';
    return sep + '<span class="nvs-grp">' + hdr + vals + '</span>';
  }).join("") + '</div>';
}

function sparkSvg(arr, maxCeil, strokeHex) {
  var pts = arr.length >= 2 ? arr : [0, 0];
  var mx = Math.max(maxCeil, Math.max.apply(null, pts));
  var w = 90, h = 19;
  var linePts = pts.map(function (v, idx) {
    var x = ((idx / (pts.length - 1)) * w).toFixed(1);
    var y = (h - 2 - ((Math.min(mx, Math.max(0, v)) / mx) * (h - 4))).toFixed(1);
    return x + "," + y;
  }).join(" ");
  return '<svg class="g-svg" viewBox="0 0 ' + w + ' ' + h + '" preserveAspectRatio="none">' +
    '<polygon points="0,' + h + ' ' + linePts + ' ' + w + ',' + h + '" fill="' + strokeHex + '" fill-opacity="0.18" />' +
    '<polyline points="' + linePts + '" fill="none" stroke="' + strokeHex + '" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />' +
  '</svg>';
}

function triggerClipFlash(d) {
  if (!cfg.clip_toast) return;
  var el = document.getElementById("clip-toast"), tx = document.getElementById("clip-toast-txt");
  if (!el || !tx) return;
  var latest = (d.timeline && d.timeline[0]) ? (d.timeline[0].game_name + ": " + d.timeline[0].event_label) : "";
  if (latest.length > 46) latest = latest.slice(0, 46) + "...";
  tx.textContent = latest ? ("Clip saved - " + latest) : "Clip saved";
  el.classList.add("show");
  lastFitW = 0; requestWindowFit();
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(function () { el.classList.remove("show"); lastFitW = 0; requestWindowFit(); }, 4500);
}

function graphsWanted(ids) {
  if (isTransparent()) return false;
  var soloFps = ids.length === 1 && ids[0] === "fps";
  return soloFps ? Boolean(cfg.show_graphs) : Boolean(cfg.show_graphs || cfg.backdrop === "card_graph");
}

function renderHud(d) {
  var g = d.gpu || {};
  var entries = activeMetricList().map(function (id) { return buildEntry(id, d); }).filter(Boolean);
  var ids = entries.map(function (e) { return e.id; });
  syncBodyStyle(entries.length);

  var liveTitle = d.active_game || d.watched_game || "";
  var brand = document.getElementById("h-brand");
  if (brand) brand.textContent = liveTitle ? ("ZM // " + liveTitle.slice(0, 8).toUpperCase()) : "ZM";

  var noBg = isTransparent();
  var showNvHdr = cfg.backdrop === "nv_tiles" && cfg.label_mode !== "numbers" && !noBg && entries.length > 2;
  var nvHdrRow = document.getElementById("nv-hdr-row");
  if (nvHdrRow) nvHdrRow.style.display = showNvHdr ? "flex" : "none";
  if (showNvHdr) {
    document.getElementById("nv-hdr-title").textContent = liveTitle ? liveTitle : "Performance";
    document.getElementById("nv-hdr-gpu").textContent = (g.available && g.name) ? g.name.replace("GeForce ", "") : "ZM HUD";
  }

  var effCols = calcGridCols(entries.length, cfg.columns, cfg.layout);
  var structKey = [cfg.backdrop, cfg.layout, cfg.label_mode, noBg, effCols, showNvHdr, entries.map(function (e) { return e.id + ":" + e.lbl + ":" + (hasBar(e) ? 1 : 0); }).join(",")].join("|");
  var box = document.getElementById("h-items");

  if (structKey !== builtKey) {
    builtKey = structKey;
    lastFitW = 0; lastFitH = 0;
    box.className = "metrics-box";
    document.documentElement.style.setProperty("--cols", String(effCols));
    var cells = function (grps) {
      return entries.filter(function (e) { return grps.indexOf(e.grp) >= 0; }).map(cellStdHtml);
    };

    if (cfg.backdrop === "nv_strip") {
      box.innerHTML = buildNvStripHtml(entries);
    } else if (cfg.backdrop === "nv_tiles") {
      box.innerHTML = '<div class="nv-grid">' + entries.map(tileNvHtml).join("") + '</div>';
    } else if (cfg.backdrop === "grouped") {
      var gC = cells(["gpu", "fps"]), cC = cells(["cpu"]), sC = cells(["sys"]), blks = [];
      if (gC.length) blks.push('<div class="grp-box"><span class="grp-tag gpu">GPU</span><div class="grp-items">' + gC.join("") + '</div></div>');
      if (cC.length) blks.push('<div class="grp-box"><span class="grp-tag cpu">CPU</span><div class="grp-items">' + cC.join("") + '</div></div>');
      if (sC.length) blks.push('<div class="grp-box"><span class="grp-tag sys">SYS</span><div class="grp-items">' + sC.join("") + '</div></div>');
      box.innerHTML = '<div class="grp-wrap">' + blks.join("") + '</div>';
    } else if (cfg.backdrop === "split" && cfg.layout !== "vertical") {
      var hwC = cells(["gpu", "cpu", "fps"]), ntC = cells(["sys"]);
      if (hwC.length && ntC.length) {
        box.innerHTML = '<div class="deck-col"><div class="deck-row">' + hwC.join("") + '</div><div class="deck-div"></div><div class="deck-row">' + ntC.join("") + '</div></div>';
      } else {
        box.innerHTML = entries.map(cellStdHtml).join("");
      }
    } else {
      if ((Number(cfg.columns) || 0) > 0 && entries.length > 1 && cfg.layout !== "vertical") {
        box.classList.add("forced-cols");
      }
      box.innerHTML = entries.map(cellStdHtml).join("");
    }
  } else {
    entries.forEach(function (e) {
      var bEl = box.querySelector('[data-box="' + e.id + '"]');
      if (bEl) bEl.classList.toggle("hot-alert", Boolean(e.hot));
      if (cfg.backdrop === "nv_strip") {
        var svEl = box.querySelector('[data-sval="' + e.id + '"]');
        if (svEl) {
          var stxt = fmtStripVal(e);
          if (svEl.textContent !== stxt) svEl.textContent = stxt;
          svEl.className = "nvs-val " + (e.cls || "");
        }
      } else if (cfg.backdrop === "nv_tiles") {
        var nEl = box.querySelector('[data-num="' + e.id + '"]');
        if (nEl) {
          if (nEl.textContent !== e.num) nEl.textContent = e.num;
          nEl.parentElement.className = "nv-tval " + (e.cls || "");
        }
        var uEl = box.querySelector('[data-unit="' + e.id + '"]');
        if (uEl && uEl.textContent !== e.unit) uEl.textContent = e.unit;
      } else {
        var vEl = box.querySelector('[data-val="' + e.id + '"]');
        if (vEl) {
          var txt = fmtStdVal(e);
          if (vEl.textContent !== txt) vEl.textContent = txt;
          vEl.className = "val " + (e.cls || "");
        }
        var barEl = box.querySelector('[data-bar="' + e.id + '"]');
        if (barEl && typeof e.bar === "number") {
          var pct = Math.max(2, Math.min(100, Math.round(e.bar)));
          barEl.style.width = pct + "%";
          barEl.style.background = pct >= 90 ? "#ef4444" : (pct >= 78 ? "#eab308" : "var(--acc)");
        }
      }
    });
  }

  var gStrip = document.getElementById("h-graphs");
  if (gStrip) {
    if (graphsWanted(ids)) {
      gStrip.style.display = "grid";
      if (ids.length === 1) {
        document.documentElement.style.setProperty("--gcols", "1");
        gStrip.innerHTML = '<div class="g-box"><div class="g-hdr"><span>' + (d.fps_is_game ? "GAME FPS" : "DESKTOP FPS") + '</span><span>' + (Number(d.fps) > 0 ? Number(d.fps) : "--") + '</span></div>' + sparkSvg(histFps, 165, cfg.accent) + '</div>';
      } else {
        var loadOk = g.available && g.has_load !== false;
        document.documentElement.style.setProperty("--gcols", "3");
        gStrip.innerHTML =
          '<div class="g-box"><div class="g-hdr"><span>CPU</span><span>' + Number(d.cpu_pct) + '%</span></div>' + sparkSvg(histCpu, 100, cfg.accent) + '</div>' +
          '<div class="g-box"><div class="g-hdr"><span>GPU</span><span>' + (loadOk ? Number(g.load_pct) + '%' : '--') + '</span></div>' + sparkSvg(histGpu, 100, "#38bdf8") + '</div>' +
          '<div class="g-box"><div class="g-hdr"><span>PING</span><span>' + (lastPing === "--" ? "--" : lastPing + "ms") + '</span></div>' + sparkSvg(histPing, 140, "#22c55e") + '</div>';
      }
    } else if (gStrip.style.display !== "none") {
      gStrip.style.display = "none"; gStrip.innerHTML = "";
    }
  }

  if (typeof d.session_clips_count === "number") {
    if (prevClipsCount >= 0 && d.session_clips_count > prevClipsCount) triggerClipFlash(d);
    prevClipsCount = d.session_clips_count;
  }
  requestWindowFit();
}

// FIX #133: the next reading is scheduled only after the previous one has finished
function schedulePoll(ms) {
  if (pollTimer) clearTimeout(pollTimer);
  pollTimer = setTimeout(poll, ms);
}
async function poll() {
  if (polling) return;
  polling = true;
  try {
    var inv = getInv();
    if (!inv) throw new Error("ZM Core is not connected");
    var d = await inv("get_perf_telemetry", { includeProcs: false });
    if (!d) throw new Error("No reading");
    failCount = 0;
    lastData = d;
    pushHist(histFps, d.fps);
    pushHist(histCpu, d.cpu_pct);
    pushHist(histGpu, (d.gpu && d.gpu.available) ? d.gpu.load_pct : 0);
    if (d.hud_style) { mergeStyle(d.hud_style); applyPollSpeed(); }
    renderHud(d);
  } catch (e) {
    // FIX #137: after two failed readings, fade the HUD instead of showing old numbers as live
    failCount++;
    syncBodyStyle(lastItemCount);
  } finally {
    polling = false;
    schedulePoll(currentPollMs);
  }
}

// FIX #132: ping the server chosen in the Ping tab, not a fixed one in Paris
window.addEventListener("storage", function (ev) { if (!ev.key || ev.key === STATE_KEY) pingGamesDirty = true; });
function loadPingGames() {
  if (!pingGamesDirty) return;
  pingGamesDirty = false;
  pingGames = [];
  try {
    var st = JSON.parse(localStorage.getItem(STATE_KEY) || "{}");
    (Array.isArray(st.games) ? st.games : []).forEach(function (g) {
      if (g && g.online && typeof g.pingHost === "string" && g.pingHost.trim()) {
        pingGames.push({ name: String(g.name || "").trim().toLowerCase(), host: g.pingHost.trim() });
      }
    });
  } catch (e) {}
}
// FIX #306: fall back to Frankfurt baseline when no online game is configured, use watched_game when Auto-Clip is Off,
// and fall back to Amsterdam/Frankfurt when Riot EUW/EUNE IPs drop ICMP.
var FALLBACK_PING_HOST = "dynamodb.eu-central-1.amazonaws.com:443";
var RIOT_ALT_HOSTS = {
  "104.160.141.3:443": "objectstorage.eu-amsterdam-1.oraclecloud.com:443",
  "104.160.142.3:443": "dynamodb.eu-central-1.amazonaws.com:443"
};
function choosePingHost() {
  loadPingGames();
  if (!pingGames.length) return FALLBACK_PING_HOST;
  var active = String((lastData && (lastData.active_game || lastData.watched_game)) || "").trim().toLowerCase();
  var match = active ? pingGames.find(function (g) { return g.name === active; }) : null;
  return (match || pingGames[0]).host || FALLBACK_PING_HOST;
}
async function pingLoop() {
  try {
    var ids = activeMetricList(), inv = getInv();
    var needed = ids.indexOf("ping") >= 0 || ids.indexOf("jitter") >= 0 || (graphsWanted(ids) && ids.length > 1);
    if (inv && needed) {
      var host = choosePingHost();
      if (host !== lastPingHost) { lastPingHost = host; histPing = []; lastPing = "--"; lastJitter = "--"; }
      var p = host ? await inv("measure_ping_target", { hostPort: host, sampleCount: 2 }) : null;
      if ((!p || !p.reachable) && RIOT_ALT_HOSTS[host]) {
        p = await inv("measure_ping_target", { hostPort: RIOT_ALT_HOSTS[host], sampleCount: 2 });
      }
      if (p && p.reachable) {
        lastPing = String(Math.round(Number(p.avg_ms) || 0));
        lastJitter = "+/-" + Math.round(Number(p.jitter_ms) || 0);
        pingOk = p.avg_ms <= 85 && (p.loss_pct || 0) === 0;
        pushHist(histPing, p.avg_ms);
      } else {
        lastPing = "--"; lastJitter = "--";
      }
      if (lastData) renderHud(lastData);
    }
  } catch (e) {
    lastPing = "--"; lastJitter = "--";
  }
  setTimeout(pingLoop, PING_EVERY_MS);
}

poll();
setTimeout(pingLoop, 1500); document.getElementById("lock-btn").addEventListener("click", function () { window.lockHudNow(); });
