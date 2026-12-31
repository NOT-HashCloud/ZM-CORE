// ZM Core v3.0 -- ping.js (connection test for online games)
// Earlier fixes kept: #161 #162 #165 #170 #154 #172 #163 #151
// FIX #150: no inline onclick handlers. Buttons carry data-ping actions.
// FIX #87: a Steam result is used only when its name really matches what was typed.
(function () {
"use strict";
const $ = (id) => document.getElementById(id);
const normWords = (s) => " " + String(s || "").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim() + " ";
const hasPhrase = (text, phrase) => { const p = normWords(phrase); return p.trim() !== "" && normWords(text).includes(p); };
const titlesMatch = (a, b) => hasPhrase(a, b) || hasPhrase(b, a);
const safeColor = (c) => /^#[0-9a-fA-F]{6}$/.test(String(c || "")) ? String(c) : "#76b900";
const safeImg = (u) => /^(data:image\/|https:\/\/)/i.test(String(u || "")) ? String(u) : "";
const tryRust = async (cmd, args) => {
  const r = await window.rustTry(cmd, args);
  if (r && r.ok) return { ok: true, value: r.value, error: "" };
  const e = r && r.error;
  return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};

// Nearby datacenters used as stand-ins, because game servers usually do not answer tests
const R = {
  paris:     { label: "Paris, EU West (AWS)",         host: "dynamodb.eu-west-3.amazonaws.com:443" },
  frankfurt: { label: "Frankfurt, EU Central (AWS)",  host: "dynamodb.eu-central-1.amazonaws.com:443" },
  milan:     { label: "Milan, EU South (AWS)",        host: "dynamodb.eu-south-1.amazonaws.com:443" },
  stockholm: { label: "Stockholm, EU North (AWS)",    host: "dynamodb.eu-north-1.amazonaws.com:443" },
  london:    { label: "London, EU West (AWS)",        host: "dynamodb.eu-west-2.amazonaws.com:443" },
  jeddah:    { label: "Jeddah, Middle East (Oracle)", host: "objectstorage.me-jeddah-1.oraclecloud.com:443" },
  dubai:     { label: "Dubai, Middle East (Oracle)",  host: "objectstorage.me-dubai-1.oraclecloud.com:443" }
};
R.riyadh = { label: "MENA - Riyadh (nearest test point)", host: "objectstorage.me-riyadh-1.oraclecloud.com:443" };
R.lolEuw = { label: "EUW - Riot server", host: "104.160.141.3:443", alt: "objectstorage.eu-amsterdam-1.oraclecloud.com:443", altName: "Amsterdam" };
R.lolEune = { label: "EUNE - Riot server", host: "104.160.142.3:443", alt: R.frankfurt.host, altName: "Frankfurt" };
const SERVER_CATALOG = [
  { keys: ["league of legends", "lol", "teamfight tactics", "tft"], regions: [R.lolEuw, R.lolEune, R.riyadh] },
  { keys: ["valorant"], regions: [R.frankfurt, R.paris, R.london, R.stockholm, R.riyadh] },
  { keys: ["2xko", "riot"], regions: [R.frankfurt, R.paris, R.riyadh] },
  { keys: ["ea sports fc", "fc", "fifa", "apex legends", "apex", "battlefield"], regions: [R.frankfurt, R.milan, R.dubai] },
  { keys: ["cs2", "counter strike", "dota 2", "dota", "deadlock", "team fortress"], regions: [R.frankfurt, R.stockholm, R.dubai] },
  { keys: ["fortnite", "rocket league", "fall guys"], regions: [R.frankfurt, R.london, R.jeddah] },
  { keys: ["overwatch", "warzone", "call of duty", "diablo"], regions: [R.paris, R.frankfurt, R.jeddah] },
  { keys: ["genshin", "honkai", "star rail", "wuthering waves", "wuwa", "zenless", "zzz", "gacha"], regions: [R.frankfurt, R.milan] },
  { keys: ["marvel rivals", "naraka", "pubg", "rainbow six", "siege", "tarkov", "rust", "path of exile"], regions: [R.frankfurt, R.milan, R.jeddah] }
];
const DEFAULT_REGIONS = [R.frankfurt, R.paris, R.milan, R.jeddah, R.dubai];
const BASELINES = [
  { id: "isp_cf",   name: "Cloudflare (nearest)", host: "1.1.1.1:443" },
  { id: "isp_gdns", name: "Google DNS",           host: "8.8.8.8:443" },
  { id: "isp_euw",  name: "Paris (AWS)",          host: R.paris.host },
  { id: "isp_mena", name: "Jeddah (Oracle)",      host: R.jeddah.host }
];
// Addresses from old versions that no longer answer, or that said nothing about a game region
const RETIRED_HOSTS = new Set([
  "104.160.141.3:80", "104.160.142.3:80", "159.153.64.173:80", "15.185.32.1:443",
  "dynamodb.me-south-1.amazonaws.com:443", "dynamodb.me-central-1.amazonaws.com:443",
  "18.196.102.5:443", "146.66.152.2:27015", "146.66.155.1:27015", "185.25.183.1:27015",
  "52.47.193.251:443", "185.60.112.157:80", "185.60.114.159:80", "52.56.34.1:443",
  "52.28.63.252:443", "1.1.1.1:443"
]);
const OFFLINE_ONLY = [
  "elden ring", "sekiro", "dark souls", "bloodborne", "cyberpunk", "witcher", "god of war", "ragnarok", "tsushima",
  "red dead", "baldur", "hollow knight", "silksong", "hades", "black myth", "wukong", "spider man", "resident evil",
  "alan wake", "starfield", "persona", "metaphor", "lies of p", "armored core", "expedition 33", "kingdom come",
  "hogwarts", "stray", "celeste", "undertale", "disco elysium", "stalker", "silent hill", "detroit"
];
const CSS = `
.ping-top-card { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:10px; }
.isp-strip { display:grid; grid-template-columns:repeat(auto-fit,minmax(175px,1fr)); gap:8px; }
.isp-pill { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:calc(var(--radius)*0.8); padding:8px 10px; display:flex; align-items:center; justify-content:space-between; gap:8px; }
.isp-pill:hover { border-color:rgba(var(--accent-rgb),0.55); }
.ping-card { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:var(--radius); padding:12px; display:flex; flex-direction:column; gap:10px; transition:border-color 0.14s ease; }
.ping-card:hover { border-color:rgba(var(--accent-rgb),0.55); }
.ping-ms-big { font-family:var(--font-mono); font-size:22px; font-weight:800; line-height:1; white-space:nowrap; }
.ping-good { color:var(--ok); }
.ping-warn { color:var(--warn); }
.ping-bad { color:var(--bad); }
.ping-muted { color:var(--ink-muted); }
.ping-metrics { display:grid; grid-template-columns:repeat(4,minmax(0,1fr)); gap:6px; background:rgba(0,0,0,0.28); border:1px solid var(--line); border-radius:7px; padding:6px 8px; text-align:center; }
.pm-lbl { font-size:10.5px; color:var(--ink-muted); }
.pm-val { font-family:var(--font-mono); font-size:11.5px; font-weight:700; color:var(--ink); margin-top:1px; }
.spark-bars { height:28px; display:flex; align-items:flex-end; gap:3px; padding:3px 5px; background:rgba(0,0,0,0.24); border-radius:6px; border:1px solid rgba(255,255,255,0.05); }
.spark-bar { flex:1; min-height:3px; border-radius:2px; opacity:0.85; }
`;

const results = {};   // latest result for each game or baseline
let liveTimer = null, allBusy = false, verifyBusy = false;

// ======================= GAME KNOWLEDGE =======================
function getRegionsForGame(name) {
  const hit = SERVER_CATALOG.find((c) => c.keys.some((k) => hasPhrase(name, k)));
  return hit ? hit.regions : DEFAULT_REGIONS;
}
window.getRegionsForGame = getRegionsForGame;
const isKnownOnline = (name) => SERVER_CATALOG.some((c) => c.keys.some((k) => hasPhrase(name, k)));
const isKnownOffline = (name) => normWords(name).trim() === "control" || OFFLINE_ONLY.some((k) => hasPhrase(name, k));
const isCustom = (g) => String(g.pingRegion || "").startsWith("Custom");

// Gives every online game a working address and the correct region name.
function fixSavedHosts() {
  let changed = false;
  for (const g of state.games) {
    if (g.online === false || (g.pingHost && isCustom(g))) continue;
    const regs = getRegionsForGame(g.name);
    if (!g.pingHost || RETIRED_HOSTS.has(g.pingHost) || !regs.some((r) => r.host === g.pingHost)) {
      g.pingHost = regs[0].host; g.pingRegion = regs[0].label; changed = true;
      continue;
    }
    const known = Object.values(R).find((r) => r.host === g.pingHost);
    if (known && g.pingRegion !== known.label) { g.pingRegion = known.label; changed = true; }
  }
  if (changed) saveState();
}
// Returns the Steam entry only if its name fits. "ran" says whether Steam answered at all.
async function lookup(name) {
  if (!window.isRustEngine()) return { ran: false, info: null };
  const r = await tryRust("lookup_game_metadata", { query: name });
  if (!r.ok || !r.value) return { ran: false, info: null };
  return { ran: true, info: r.value.found && titlesMatch(name, r.value.title) ? r.value : null };
}
// Moves single-player games out of the ping list. At most 4 Steam lookups each time.
async function sortOutGames() {
  if (verifyBusy || window.__ZM_RESTORING_BACKUP__) return;
  verifyBusy = true;
  try {
    fixSavedHosts();
    let changed = false, lookups = 0;
    for (const g of state.games.slice()) {
      if (g.online === false || g.manualOnlineOverride) continue;
      let info = null, offline = isKnownOffline(g.name);
      if (!offline && !isKnownOnline(g.name) && !g.onlineVerified && lookups < 4) {
        lookups++;
        const found = await lookup(g.name);
        if (!found.ran) continue;
        g.onlineVerified = true;
        changed = true;
        info = found.info;
        offline = Boolean(info && !info.is_online);
      }
      if (!offline) continue;
      g.online = false; g.pingHost = ""; g.pingRegion = "";
      changed = true;
      if (window.autoImportOfflineGameByName) await window.autoImportOfflineGameByName(g.name, { preloadedInfo: info, auto: true });
      setStatus(g.name + " looks like a single-player game, so it was moved to Offline Games.");
    }
    if (changed) { saveState(); renderPingPage(); if (window.renderAll) renderAll(); }
  } finally { verifyBusy = false; }
}

// ======================= TESTING =======================
async function probe(key, hostPort, samples) {
  if (!hostPort || (results[key] && results[key].busy)) return;
  const history = (results[key] && results[key].history) || [];
  results[key] = { ...(results[key] || {}), history: history, busy: true };
  paint(key);
  const r = window.isRustEngine() ? await tryRust("measure_ping_target", { hostPort: hostPort, sampleCount: samples }) : { ok: false, error: "ZM Core is not connected." };
  let v = r.ok && r.value ? r.value : { reachable: false };
  let near = "";
  const reg = Object.values(R).find((x) => x.host === hostPort);
  if (!v.reachable && reg && reg.alt) {
    const r2 = await tryRust("measure_ping_target", { hostPort: reg.alt, sampleCount: samples });
    if (r2.ok && r2.value && r2.value.reachable) { v = r2.value; near = reg.altName; }
  }
  const fresh = v.reachable ? (Array.isArray(v.samples) && v.samples.length ? v.samples : [v.avg_ms]) : [];
  results[key] = { ...v, near: near, history: history.concat(fresh).slice(-14), busy: false, tested: true };
  paint(key);
}
window.pingOneGame = (id) => {
  const g = state.games.find((x) => x.id === id);
  if (g) probe(g.id, g.pingHost, 4);
};
window.pingAllTargets = async (samples) => {
  if (allBusy) return;
  allBusy = true;
  try {
    fixSavedHosts();
    const jobs = BASELINES.map((b) => probe(b.id, b.host, 2));
    state.games.filter((g) => g.online !== false && g.pingHost).forEach((g) => jobs.push(probe(g.id, g.pingHost, samples || 3)));
    await Promise.all(jobs);
    if (!liveTimer) setStatus("Connection tests finished.");
  } finally { allBusy = false; }
};
function paintLiveButton() {
  const btn = $("btn-live-ping"); if (!btn) return;
  btn.classList.toggle("active", Boolean(liveTimer));
  btn.textContent = "Keep Testing: " + (liveTimer ? "On" : "Off");
}
function stopLive() {
  if (liveTimer) clearInterval(liveTimer);
  liveTimer = null;
  paintLiveButton();
}
window.toggleLivePingMonitor = function () {
  if (liveTimer) { stopLive(); return; }
  liveTimer = setInterval(() => {
    if (state.activePage !== "ping" || document.hidden) { stopLive(); return; }
    window.pingAllTargets(2);
  }, 4500);
  paintLiveButton();
  window.pingAllTargets(2);
};

// ======================= CHANGES =======================
function changeRegion(id, host) {
  const g = state.games.find((x) => x.id === id);
  if (!g) return;
  const row = $("custom-host-row-" + id);
  if (host === "__custom__") { if (row) row.style.display = "flex"; return; }
  if (row) row.style.display = "none";
  if (host === g.pingHost) return;
  const known = Object.values(R).find((r) => r.host === host);
  g.pingHost = host;
  g.pingRegion = known ? known.label : "Custom (" + host + ")";
  results[id] = { history: [] };
  saveState();
  probe(id, host, 4);
}
async function findBestRegion(id) {
  const g = state.games.find((x) => x.id === id);
  if (!g || !window.isRustEngine()) return;
  setStatus("Testing every region for " + g.name + "...");
  const test = async (host) => {
    const a = await tryRust("measure_ping_target", { hostPort: host, sampleCount: 3 });
    return a.ok && a.value && a.value.reachable ? a.value.avg_ms : 0;
  };
  const list = await Promise.all(getRegionsForGame(g.name).map(async (r) => ({ r: r, ms: (await test(r.host)) || (r.alt ? await test(r.alt) : 0) })));
  const good = list.filter((x) => x.ms > 0).sort((a, b) => a.ms - b.ms);
  if (!good.length) { setStatus("No region answered. Check your connection."); return; }
  changeRegion(id, good[0].r.host);
  renderPingPage();
  setStatus("Best for " + g.name + ": " + good.map((x) => x.r.label.split(" - ")[0] + " " + x.ms + " ms").join(", "));
}
function saveCustomHost(id) {
  const g = state.games.find((x) => x.id === id), inp = $("custom-host-inp-" + id);
  if (!g || !inp) return;
  let host = inp.value.trim().replace(/^[a-z]+:\/\//i, "").replace(/\/.*$/, "");
  if (host && !/:\d+$/.test(host)) host += ":443";
  const m = /^([a-z0-9](?:[a-z0-9.-]*[a-z0-9])?):(\d{1,5})$/i.exec(host);
  if (!m || Number(m[2]) < 1 || Number(m[2]) > 65535) { setStatus("Enter a server name, such as example.com or example.com:443."); return; }
  g.pingHost = host;
  g.pingRegion = "Custom (" + host + ")";
  results[id] = { history: [] };
  saveState(); renderPingPage();
  probe(id, host, 4);
}
function say(text, color, withButton) {
  const msg = $("ping-verify-msg"); if (!msg) return;
  msg.style.color = color;
  msg.textContent = text;
  if (!withButton) return;
  const b = document.createElement("button");
  b.type = "button"; b.className = "btn btn-sm"; b.style.marginLeft = "8px";
  b.dataset.ping = "viewOffline"; b.textContent = "Open Offline Games";
  msg.appendChild(b);
}
window.autoSearchAndAddPingGame = async function () {
  const inp = $("ping-search-game-inp"), typed = inp ? inp.value.trim() : "";
  if (!typed) return;
  say("Checking " + typed + "...", "var(--ink-soft)");
  const known = isKnownOnline(typed);
  const info = known ? null : (await lookup(typed)).info;
  const title = info ? info.title : typed;
  if (!known && (isKnownOffline(title) || (info && !info.is_online))) {
    if (window.autoImportOfflineGameByName) await window.autoImportOfflineGameByName(title, { preloadedInfo: info, forcePlaying: true, explicit: true });
    inp.value = "";
    say(title + " is a single-player game, so it was added to Offline Games.", "var(--accent)", true);
    return;
  }
  const region = getRegionsForGame(title)[0];
  let g = state.games.find((x) => normWords(x.name) === normWords(title));
  const isNew = !g;
  if (isNew) {
    g = { id: "g_" + Date.now(), name: title, color: "#38bdf8", cover: safeImg(info && info.cover_url), icon: "", path: "", companionApps: [], power: "keep", siteIds: [], notes: "" };
    state.games.push(g);
  }
  if (isNew || !g.pingHost) { g.pingHost = region.host; g.pingRegion = region.label; }
  g.online = true; g.manualOnlineOverride = true; g.onlineVerified = true;
  inp.value = "";
  saveState();
  if (window.renderAll) renderAll();
  renderPingPage();
  say((isNew ? "Added " : "You already have ") + title + ".", "var(--ok)");
  probe(g.id, g.pingHost, 4);
};

// ======================= PAGE =======================
function msClass(r) {
  if (!r.reachable) return "ping-muted";
  return r.avg_ms <= 82 ? "ping-good" : (r.avg_ms <= 125 ? "ping-warn" : "ping-bad");
}
const msText = (r) => r.busy ? "..." : (r.reachable ? r.avg_ms + " ms" : (r.tested ? "No reply" : "--"));
const gradeText = (r) => r.busy ? "Testing..." : (r.reachable ? (r.grade || "Tested") + (r.near ? " (estimated from " + r.near + ")" : "") : (r.tested ? "This server did not answer" : "Not tested yet"));
function metrics(r) {
  const ms = (v) => r.reachable && typeof v === "number" ? v + " ms" : "--";
  return [["min", "Lowest", ms(r.min_ms)], ["max", "Highest", ms(r.max_ms)], ["jit", "Jitter", ms(r.jitter_ms)], ["loss", "Loss", typeof r.loss_pct === "number" ? r.loss_pct + "%" : "--"]];
}
function sparkHtml(history) {
  const list = (history || []).map(Number).filter((v) => v > 0);
  if (!list.length) return '<span class="spark-bar" style="height:14%;background:rgba(255,255,255,0.12);"></span>'.repeat(6);
  const top = Math.max(110, ...list);
  return list.map((v) => `<span class="spark-bar" style="height:${Math.max(14, Math.round(v / top * 100))}%;background:var(--${v <= 82 ? "ok" : (v <= 125 ? "warn" : "bad")});" title="${v} ms"></span>`).join("");
}
function paint(key) {
  const r = results[key] || {};
  const small = $("isp-val-" + key);
  if (small) { small.className = "pm-val " + msClass(r); small.textContent = msText(r); return; }
  const big = $("p-ms-" + key); if (!big) return;
  big.className = "ping-ms-big " + msClass(r);
  big.textContent = msText(r);
  $("p-grade-" + key).textContent = gradeText(r);
  metrics(r).forEach(([id, , v]) => { const el = $("p-" + id + "-" + key); if (el) el.textContent = v; });
  $("p-spark-" + key).innerHTML = sparkHtml(r.history);
}
function cardHtml(g) {
  const id = esc(g.id), r = results[g.id] || {}, color = safeColor(g.color), icon = safeImg(g.icon);
  const regs = getRegionsForGame(g.name), listed = regs.some((x) => x.host === g.pingHost);
  const ico = icon
    ? `<img src="${esc(icon)}" style="width:26px;height:26px;border-radius:6px;object-fit:contain;background:rgba(0,0,0,0.4);padding:2px;" alt="" />`
    : `<span class="site-badge" style="width:26px;height:26px;color:${color};">${esc(badgeFromName(g.name))}</span>`;
  return `<div class="ping-card" style="border-top:2px solid ${color};">
<div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
<div style="display:flex;align-items:center;gap:8px;min-width:0;">${ico}<div style="min-width:0;"><div dir="auto" style="font-weight:700;font-size:13px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">${esc(g.name)}</div><div class="sec-sub" style="font-size:10.5px;" id="p-grade-${id}">${esc(gradeText(r))}</div></div></div>
<div id="p-ms-${id}" class="ping-ms-big ${msClass(r)}">${esc(msText(r))}</div></div>
<select class="sel" style="width:100%;padding:4px 8px;font-size:11.5px;" data-ping-region="${id}" title="Region to test">${regs.map((x) => `<option value="${esc(x.host)}" ${x.host === g.pingHost ? "selected" : ""}>${esc(x.label)}</option>`).join("")}${listed ? "" : `<option value="${esc(g.pingHost)}" selected>${esc(g.pingRegion || g.pingHost)}</option>`}<option value="__custom__">Another server...</option></select>
<div id="custom-host-row-${id}" style="display:none;gap:5px;"><input type="text" class="inp" id="custom-host-inp-${id}" placeholder="example.com:443" style="flex:1;min-width:0;padding:4px 8px;font-size:11px;" /><button type="button" class="btn btn-accent btn-sm" data-ping="customHost" data-id="${id}">Use</button></div>
<div class="ping-metrics">${metrics(r).map(([k, label, v]) => `<div><div class="pm-lbl">${label}</div><div class="pm-val" id="p-${k}-${id}">${esc(v)}</div></div>`).join("")}</div>
<div class="spark-bars" id="p-spark-${id}">${sparkHtml(r.history)}</div>
<div style="display:flex;gap:6px;"><button type="button" class="btn btn-accent btn-sm" style="flex:1;" data-ping="one" data-id="${id}">Test</button><button type="button" class="btn btn-sm" data-ping="best" data-id="${id}" title="Test every region and pick the fastest">Find Best</button><button type="button" class="btn btn-sm" data-ping="play" data-id="${id}">Play</button></div></div>`;
}
function renderPingPage() {
  const page = $("page-ping"); if (!page) return;
  if (!$("zm-ping-css")) {
    const st = document.createElement("style");
    st.id = "zm-ping-css"; st.textContent = CSS;
    document.head.appendChild(st);
  }
  fixSavedHosts();
  const games = state.games.filter((g) => g.online !== false);
  page.innerHTML = `<div class="card ping-top-card">
<div style="flex:1;min-width:240px;"><div style="font-weight:700;font-size:14px;">Ping Tester</div><div class="sec-sub">Tests your connection to a datacenter in the region you pick. Game servers usually do not answer tests, so your ping in a game can be a little different.</div></div>
<div style="display:flex;gap:6px;flex-wrap:wrap;"><button type="button" class="btn" id="btn-live-ping" data-ping="live"></button><button type="button" class="btn btn-accent" data-ping="all">Test All</button></div>
</div>
<div class="card" style="padding:10px 12px;"><form id="ping-add-form" style="display:flex;flex-wrap:wrap;gap:6px;align-items:center;"><input type="text" class="inp" id="ping-search-game-inp" dir="auto" placeholder="Add an online game" style="flex:1;min-width:220px;" /><button type="submit" class="btn btn-accent">Add</button></form><div id="ping-verify-msg" class="sec-sub" style="margin-top:5px;min-height:15px;"></div></div>
<div class="isp-strip">${BASELINES.map((b) => `<button type="button" class="isp-pill" data-ping="baseline" data-id="${b.id}" title="Test ${esc(b.host)}"><span style="font-size:11.5px;font-weight:600;color:var(--ink-soft);">${esc(b.name)}</span><span id="isp-val-${b.id}" class="pm-val ${msClass(results[b.id] || {})}">${esc(msText(results[b.id] || {}))}</span></button>`).join("")}</div>
<div class="grid-auto">${games.map(cardHtml).join("") || `<div class="card"><div class="sec-sub">No online games yet.</div></div>`}</div>`;
  paintLiveButton();
}
window.renderPingPage = renderPingPage;

// ======================= CLICKS AND EVENTS =======================
const CLICK = {
  live: () => window.toggleLivePingMonitor(),
  all: () => window.pingAllTargets(4),
  one: (d) => window.pingOneGame(d.id),
  best: (d) => findBestRegion(d.id),
  play: (d) => { if (window.activateGameProfile) window.activateGameProfile(d.id, true); },
  baseline: (d) => { const b = BASELINES.find((x) => x.id === d.id); if (b) probe(b.id, b.host, 3); },
  customHost: (d) => saveCustomHost(d.id),
  viewOffline: () => goPage("offline")
};
document.addEventListener("click", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-ping]") : null;
  const fn = el && CLICK[el.dataset.ping];
  if (fn) fn(el.dataset);
});
document.addEventListener("change", (ev) => {
  const id = ev.target && ev.target.dataset ? ev.target.dataset.pingRegion : "";
  if (id) changeRegion(id, ev.target.value);
});
document.addEventListener("submit", (ev) => {
  if (ev.target && ev.target.id === "ping-add-form") { ev.preventDefault(); window.autoSearchAndAddPingGame(); }
});
ZM.on("gamesUpdated", () => { sortOutGames(); renderPingPage(); });
ZM.on("pageChange", (pid) => { if (pid === "ping") renderPingPage(); else stopLive(); });
ZM.on("cmdItems", () => [{ title: "Test All Connections", tag: "Ping", run: () => { goPage("ping"); window.pingAllTargets(4); } }]);
function bootPing() { renderPingPage(); setTimeout(sortOutGames, 1500); }
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bootPing);
else bootPing();
})();