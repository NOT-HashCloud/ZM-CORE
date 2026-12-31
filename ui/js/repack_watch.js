// ZM Core v3.1 -- repack_watch.js (Crack & Repack Watch sub-tab inside Offline Games)
// FIX #205: Hydra Launcher JSON source ecosystem with FitGirl Repacks primary.
// FIX #214: full Hydra JSON catalogs + live FitGirl/DODI search + r/CrackWatch Atom RSS.
// FIX #215: display direct link & post page URL with 1-click Open and Copy buttons (CSP-safe).
// FIX #218 (Choice 1-B): route link opens exclusively via Rust open_external_link (never launch_single)
//           and keep custom HTTPS sources guarded against local/private hostnames.
(function () {
"use strict";

const DEFAULT_SOURCES = [
  { id: "fitgirl", label: "FitGirl Repacks (Primary)", kind: "hydra_json", url: "https://hydralinks.cloud/sources/fitgirl.json", enabled: true, primary: true },
  { id: "dodi", label: "DODI Repacks", kind: "hydra_json", url: "https://hydralinks.cloud/sources/dodi.json", enabled: false, primary: false },
  { id: "crackwatch", label: "r/CrackWatch (Status)", kind: "rss", url: "https://www.reddit.com/r/CrackWatch/new/.rss", enabled: true, primary: false },
  { id: "steamrip", label: "SteamRip (Hydra JSON)", kind: "hydra_json", url: "https://hydralinks.cloud/sources/steamrip.json", enabled: false, primary: false },
  { id: "onlinefix", label: "Online-Fix (Hydra JSON)", kind: "hydra_json", url: "https://hydralinks.cloud/sources/onlinefix.json", enabled: false, primary: false },
  { id: "gog", label: "ElAmigos / GOG (Hydra JSON)", kind: "hydra_json", url: "https://hydralinks.cloud/sources/gog.json", enabled: false, primary: false }
];

const CSS = `
.rw-subnav { display:flex; align-items:center; gap:6px; margin-bottom:10px; }
.rw-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(min(100%,285px),1fr)); gap:10px; }
.rw-card { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:var(--radius); padding:10px 12px; display:flex; flex-direction:column; gap:7px; }
.rw-card.hit { border-color:rgba(34,197,94,0.65); background:rgba(34,197,94,0.07); }
.rw-badge { display:inline-flex; align-items:center; gap:5px; padding:2px 7px; border-radius:6px; font-size:10.5px; font-weight:700; border:1px solid var(--line); }
.rw-badge.ok { color:var(--ok); border-color:rgba(34,197,94,0.5); background:rgba(34,197,94,0.12); }
.rw-badge.fg { color:#fbbf24; border-color:rgba(251,191,36,0.55); background:rgba(251,191,36,0.12); }
.rw-badge.wait { color:var(--ink-soft); }
.rw-url-line { font-family:var(--font-mono); font-size:10px; color:var(--accent); white-space:nowrap; overflow:hidden; text-overflow:ellipsis; opacity:0.9; }
`;

let subTab = "library"; // "library" | "watch"
let checking = false;
let lastStatuses = [];

const $ = (id) => document.getElementById(id);
const escH = (s) => (typeof window.esc === "function"
  ? window.esc(s)
  : String(s == null ? "" : s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/\x27/g, "&#39;"));

const tryRust = async (cmd, args) => {
  const r = await window.rustTry(cmd, args);
  if (r && r.ok) return { ok: true, value: r.value, error: "" };
  const e = r && r.error;
  return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};

// FIX #218: strict public web URL or BTIH magnet check
function isAllowedLink(u) {
  const s = String(u || "").trim();
  if (!s || s.length > 2048 || /[\x00-\x1f\x7f"']/.test(s)) return false;
  if (/^magnet:\?xt=urn:btih:[a-z0-9]{32,64}/i.test(s)) return true;
  return /^https?:\/\/[a-z0-9.-]+\.[a-z]{2,}(\/|$)/i.test(s);
}

function isValidCustomHttpsSource(raw) {
  try {
    const u = new URL(String(raw || "").trim());
    if (u.protocol !== "https:" || u.username || u.password) return false;
    const h = (u.hostname || "").toLowerCase();
    if (!h || !h.includes(".") || h === "localhost" || h.endsWith(".local") || h.endsWith(".internal") || h.endsWith(".lan")) {
      return false;
    }
    if (/^(127\.|10\.|192\.168\.|169\.254\.|0\.|172\.(1[6-9]|2\d|3[01])\.)/.test(h)) {
      return false;
    }
    return true;
  } catch (_e) {
    return false;
  }
}

// FIX #218: open external links strictly via dedicated unelevated Rust open_external_link command
async function openDirectLink(rawUrl) {
  const u = String(rawUrl || "").trim();
  if (!isAllowedLink(u)) {
    setStatus("Blocked: invalid or unsafe link format.");
    return;
  }
  if (window.isRustEngine()) {
    const r = await tryRust("open_external_link", { url: u });
    setStatus(r.ok ? "Opened link safely in your default app." : ("Blocked link: " + r.error));
    return;
  }
  if (/^https?:\/\//i.test(u) && window.__TAURI__ && window.__TAURI__.shell && typeof window.__TAURI__.shell.open === "function") {
    try {
      await window.__TAURI__.shell.open(u);
      setStatus("Opened link in your browser.");
    } catch (_e) {
      setStatus("Could not open link.");
    }
  }
}

async function copyDirectLink(rawUrl) {
  const u = String(rawUrl || "").trim();
  if (!isAllowedLink(u)) return;
  try {
    await navigator.clipboard.writeText(u);
    setStatus("Copied direct link to clipboard.");
  } catch (_e) {
    const ta = document.createElement("textarea");
    ta.value = u;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    try { document.execCommand("copy"); setStatus("Copied direct link to clipboard."); } catch (_e2) {}
    document.body.removeChild(ta);
  }
}

function ensureWatchState() {
  if (!state.repackWatch || typeof state.repackWatch !== "object") {
    state.repackWatch = {
      sources: DEFAULT_SOURCES.map((s) => ({ ...s })),
      items: [],
      customSources: [],
      lastCheckTime: ""
    };
  }
  const rw = state.repackWatch;
  if (!Array.isArray(rw.sources) || !rw.sources.length) rw.sources = DEFAULT_SOURCES.map((s) => ({ ...s }));
  if (!Array.isArray(rw.items)) rw.items = [];
  if (!Array.isArray(rw.customSources)) rw.customSources = [];

  let migrated = false;
  rw.sources.forEach((s) => {
    if (s.id === "fitgirl" && s.url === "https://fitgirl-repacks.site/feed/") {
      s.url = "https://hydralinks.cloud/sources/fitgirl.json";
      s.kind = "hydra_json";
      migrated = true;
    } else if (s.id === "dodi" && s.url === "https://dodi-repacks.site/feed/") {
      s.url = "https://hydralinks.cloud/sources/dodi.json";
      s.kind = "hydra_json";
      migrated = true;
    } else if (s.id === "crackwatch" && (s.kind === "reddit_json" || String(s.url || "").includes("new.json"))) {
      s.url = "https://www.reddit.com/r/CrackWatch/new/.rss";
      s.kind = "rss";
      migrated = true;
    }
  });
  if (migrated) saveState();
  return rw;
}

function injectCss() {
  if ($("zm-rw-css")) return;
  const st = document.createElement("style");
  st.id = "zm-rw-css";
  st.textContent = CSS;
  document.head.appendChild(st);
}

function activeSources() {
  const rw = ensureWatchState();
  return rw.sources.concat(rw.customSources).filter((s) => s.enabled && s.url);
}

async function runWatchCheck(silent) {
  if (checking || !window.isRustEngine()) return;
  const rw = ensureWatchState();
  const queries = rw.items.map((x) => x.name).filter(Boolean);
  const sources = activeSources();
  if (!queries.length) {
    if (!silent) setStatus("Add a game to Crack & Repack Watch first.");
    return;
  }
  if (!sources.length) {
    if (!silent) setStatus("Enable at least one source (such as FitGirl Repacks) first.");
    return;
  }

  checking = true;
  renderWatchPanel();
  try {
    const r = await tryRust("check_repack_watch", { queries: queries, sources: sources });
    if (!r.ok || !r.value) {
      if (!silent) setStatus("Watch check failed: " + (r.error || "No response"));
      return;
    }
    const rep = r.value;
    lastStatuses = Array.isArray(rep.sources) ? rep.sources : [];
    const matches = Array.isArray(rep.matches) ? rep.matches : [];
    const nowStr = new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    rw.lastCheckTime = nowStr;

    let newlyFound = 0;
    rw.items.forEach((item) => {
      const prevCount = Array.isArray(item.hits) ? item.hits.length : 0;
      item.hits = matches.filter((m) => String(m.query || "").toLowerCase() === item.name.toLowerCase());
      item.lastChecked = nowStr;
      if (item.hits.length > 0 && prevCount === 0 && !item.notified) {
        item.notified = true;
        newlyFound++;
        const first = item.hits[0];
        tryRust("show_release_toast", {
          title: item.name + " found on " + first.source_label,
          subtitle: first.title
        });
      }
    });
    saveState();
    if (!silent) {
      setStatus(
        newlyFound > 0
          ? ("Found " + newlyFound + " newly available game(s)!")
          : ("Checked " + sources.length + " source(s) at " + nowStr + ".")
      );
    }
  } finally {
    checking = false;
    renderWatchPanel();
  }
}

function addWatchItem(name) {
  const rw = ensureWatchState();
  const clean = String(name || "").trim();
  if (!clean) return;
  if (rw.items.some((x) => x.name.toLowerCase() === clean.toLowerCase())) {
    setStatus(clean + " is already on your Watch list.");
    return;
  }
  rw.items.unshift({ name: clean, hits: [], lastChecked: "", notified: false });
  saveState();
  renderWatchPanel();
  setStatus("Watching " + clean + " (FitGirl & enabled sources).");
}

function renderHitRow(h) {
  const direct = isAllowedLink(h.url) ? String(h.url).trim() : "";
  const page = isAllowedLink(h.page_url) && /^https?:\/\//i.test(String(h.page_url || "").trim())
    ? String(h.page_url).trim()
    : "";
  const isMagnet = /^magnet:\?xt=urn:btih:/i.test(direct);
  const primaryOpen = page || direct;

  const btns = [];
  if (direct && isMagnet) {
    btns.push(`<button type="button" class="btn btn-accent btn-sm" style="height:21px;padding:0 7px;font-size:10.5px;" data-rw="openUrl" data-url="${escH(direct)}">Open Direct</button>`);
    if (page) {
      btns.push(`<button type="button" class="btn btn-sm" style="height:21px;padding:0 7px;font-size:10.5px;" data-rw="openUrl" data-url="${escH(page)}">Open Page</button>`);
    }
    btns.push(`<button type="button" class="btn btn-sm" style="height:21px;padding:0 7px;font-size:10.5px;" data-rw="copyUrl" data-url="${escH(direct)}">Copy Link</button>`);
  } else if (primaryOpen) {
    btns.push(`<button type="button" class="btn btn-accent btn-sm" style="height:21px;padding:0 7px;font-size:10.5px;" data-rw="openUrl" data-url="${escH(primaryOpen)}">Open Link</button>`);
    btns.push(`<button type="button" class="btn btn-sm" style="height:21px;padding:0 7px;font-size:10.5px;" data-rw="copyUrl" data-url="${escH(primaryOpen)}">Copy</button>`);
  }

  const displayUrl = page || direct;
  return `<div style="font-size:11px;background:rgba(0,0,0,0.28);padding:6px 8px;border-radius:6px;border:1px solid var(--line);display:flex;flex-direction:column;gap:4px;">` +
    `<div style="font-weight:600;color:var(--ink);" dir="auto">${escH(h.title)}</div>` +
    `<div class="sec-sub" style="font-size:10px;">${escH(h.source_label)}${h.date ? (" \u00b7 " + escH(h.date)) : ""}</div>` +
    (displayUrl ? `<div class="rw-url-line" title="${escH(displayUrl)}">${escH(displayUrl)}</div>` : "") +
    (btns.length ? `<div style="display:flex;gap:5px;flex-wrap:wrap;margin-top:1px;">${btns.join("")}</div>` : "") +
    `</div>`;
}

function renderWatchPanel() {
  const host = $("rw-panel-host");
  if (!host) return;
  const rw = ensureWatchState();
  const allSrc = rw.sources.concat(rw.customSources);

  const srcChips = allSrc.map((s) =>
    `<button type="button" class="chip ${s.enabled ? "active" : ""}" data-rw="toggleSrc" data-id="${escH(s.id)}">` +
    `${s.enabled ? "&#10003; " : "+ "}${escH(s.label)}</button>`
  ).join("");

  const statusLine = lastStatuses.length
    ? `<div style="display:flex;flex-wrap:wrap;gap:6px;margin-top:4px;">` +
      lastStatuses.map((st) =>
        `<span class="mini-tag" style="color:${st.ok ? "var(--ok)" : "var(--warn)"};">` +
        `${escH(st.label)}: ${st.ok ? (st.items_scanned + " checked") : escH(st.error)}</span>`
      ).join("") + `</div>`
    : "";

  const quickOfflineBtns = (state.offlineGames || [])
    .filter((g) => g && g.name && !rw.items.some((w) => w.name.toLowerCase() === g.name.toLowerCase()))
    .slice(0, 6)
    .map((g) => `<button type="button" class="chip" data-rw="quickAdd" data-name="${escH(g.name)}">+ ${escH(g.name)}</button>`)
    .join("");

  const cardsHtml = rw.items.map((item, idx) => {
    const hits = Array.isArray(item.hits) ? item.hits : [];
    const hasFg = hits.some((h) => h.is_primary);
    const badge = hits.length
      ? `<span class="rw-badge ${hasFg ? "fg" : "ok"}">${hasFg ? "On FitGirl" : "Found (" + hits.length + ")"}</span>`
      : `<span class="rw-badge wait">Watching</span>`;
    const hitsList = hits.length
      ? hits.slice(0, 4).map(renderHitRow).join("")
      : `<div class="sec-sub" style="font-size:11px;">${item.lastChecked ? ("Not listed yet (checked " + escH(item.lastChecked) + ").") : "Not checked yet — click Check Now."}</div>`;
    return `<div class="rw-card ${hits.length ? "hit" : ""}">` +
      `<div style="display:flex;align-items:center;justify-content:space-between;gap:6px;">` +
      `<span dir="auto" style="font-weight:700;font-size:13px;">${escH(item.name)}</span>` +
      `<div style="display:flex;align-items:center;gap:5px;">${badge}` +
      `<button type="button" class="btn btn-danger btn-sm" style="height:21px;padding:0 6px;" data-rw="remove" data-idx="${idx}">&times;</button></div></div>` +
      hitsList + `</div>`;
  }).join("") || `<div class="sec-sub">No games watched yet. Type a game name above or click one from your Offline Library.</div>`;

  host.innerHTML = `<div class="card" style="display:flex;flex-direction:column;gap:10px;">
<div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;">
<div><div style="font-weight:700;font-size:14px;">Crack &amp; Repack Watch</div>
<div class="sec-sub">Hydra-compatible JSON catalogs + live FitGirl/DODI search with DNS-pinned HTTPS protection.</div></div>
<button type="button" class="btn btn-accent btn-sm" data-rw="checkNow">${checking ? "Checking..." : "Check Now"}</button>
</div>
<div style="display:flex;gap:6px;flex-wrap:wrap;">
<input type="text" class="inp" id="rw-add-inp" dir="auto" placeholder="Game name to watch (e.g. GTA VI, Black Myth: Wukong)" style="flex:1;min-width:220px;" />
<button type="button" class="btn btn-accent btn-sm" data-rw="add">+ Watch Game</button>
</div>
${quickOfflineBtns ? `<div style="display:flex;align-items:center;gap:5px;flex-wrap:wrap;"><span class="sec-sub" style="font-size:10.5px;">From Offline Games:</span>${quickOfflineBtns}</div>` : ""}
<div style="border-top:1px solid var(--line);padding-top:8px;">
<div class="sec-sub" style="margin-bottom:5px;">Active Sources (click to toggle):</div>
<div style="display:flex;flex-wrap:wrap;gap:5px;">${srcChips}</div>
${statusLine}
<div style="display:flex;gap:6px;margin-top:8px;flex-wrap:wrap;">
<input type="text" class="inp" id="rw-custom-lbl" placeholder="Custom source name" style="width:160px;height:26px;font-size:11px;" />
<input type="text" class="inp" id="rw-custom-url" placeholder="https://... (Public HTTPS Hydra JSON or RSS URL)" style="flex:1;min-width:200px;height:26px;font-size:11px;" />
<button type="button" class="btn btn-sm" data-rw="addSrc">+ Add Source</button>
</div></div>
</div>
<div class="rw-grid">${cardsHtml}</div>`;
}

function mountSubNavIntoOffline() {
  injectCss();
  const page = $("page-offline");
  if (!page) return;
  if ($("rw-subnav-bar")) {
    syncSubTabVisibility();
    return;
  }
  const bar = document.createElement("div");
  bar.id = "rw-subnav-bar";
  bar.className = "rw-subnav";
  bar.innerHTML =
    `<div class="seg-group">` +
    `<button type="button" class="seg-btn ${subTab === "library" ? "active" : ""}" data-rw="tab" data-arg="library">Offline Library</button>` +
    `<button type="button" class="seg-btn ${subTab === "watch" ? "active" : ""}" data-rw="tab" data-arg="watch">Crack &amp; FitGirl Watch</button>` +
    `</div>`;
  const host = document.createElement("div");
  host.id = "rw-panel-host";
  host.style.display = "none";

  page.insertBefore(host, page.firstChild);
  page.insertBefore(bar, page.firstChild);
  syncSubTabVisibility();
}

function syncSubTabVisibility() {
  const page = $("page-offline");
  if (!page) return;
  const host = $("rw-panel-host");
  const isWatch = subTab === "watch";
  Array.from(page.children).forEach((el) => {
    if (el.id === "rw-subnav-bar") return;
    if (el.id === "rw-panel-host") {
      el.style.display = isWatch ? "" : "none";
    } else {
      el.style.display = isWatch ? "none" : "";
    }
  });
  document.querySelectorAll('#rw-subnav-bar [data-rw="tab"]').forEach((b) => {
    b.classList.toggle("active", b.dataset.arg === subTab);
  });
  if (isWatch && host) renderWatchPanel();
}

document.addEventListener("click", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-rw]") : null;
  if (!el) return;
  const act = el.dataset.rw;
  const rw = ensureWatchState();
  if (act === "tab") {
    subTab = el.dataset.arg === "watch" ? "watch" : "library";
    syncSubTabVisibility();
  } else if (act === "add") {
    const inp = $("rw-add-inp");
    if (inp && inp.value.trim()) { addWatchItem(inp.value); inp.value = ""; }
  } else if (act === "quickAdd") {
    addWatchItem(el.dataset.name);
  } else if (act === "openUrl") {
    openDirectLink(el.dataset.url);
  } else if (act === "copyUrl") {
    copyDirectLink(el.dataset.url);
  } else if (act === "remove") {
    rw.items.splice(Number(el.dataset.idx), 1);
    saveState(); renderWatchPanel();
  } else if (act === "toggleSrc") {
    const all = rw.sources.concat(rw.customSources);
    const s = all.find((x) => x.id === el.dataset.id);
    if (s) { s.enabled = !s.enabled; saveState(); renderWatchPanel(); }
  } else if (act === "addSrc") {
    const lbl = ($("rw-custom-lbl") && $("rw-custom-lbl").value || "").trim();
    const url = ($("rw-custom-url") && $("rw-custom-url").value || "").trim();
    if (!lbl || !isValidCustomHttpsSource(url)) {
      setStatus("Enter a source name and a valid public https:// URL (local/private addresses are blocked).");
      return;
    }
    const kind = url.toLowerCase().includes("feed") || url.toLowerCase().endsWith(".xml") || url.toLowerCase().endsWith(".rss") ? "rss" : "hydra_json";
    rw.customSources.push({ id: "cs_" + Date.now(), label: lbl.slice(0, 60), url: url, kind: kind, enabled: true, primary: false });
    saveState(); renderWatchPanel();
    setStatus("Added DNS-pinned HTTPS source: " + lbl);
  } else if (act === "checkNow") {
    runWatchCheck(false);
  }
});

document.addEventListener("keydown", (ev) => {
  if (ev.target && ev.target.id === "rw-add-inp" && ev.key === "Enter") {
    ev.preventDefault();
    addWatchItem(ev.target.value);
    ev.target.value = "";
  }
});

function wrapOfflineRender() {
  const orig = window.renderOfflinePage;
  if (typeof orig === "function" && !orig._wrappedRw) {
    const wrapped = function () {
      orig.apply(this, arguments);
      mountSubNavIntoOffline();
    };
    wrapped._wrappedRw = true;
    window.renderOfflinePage = wrapped;
  }
  mountSubNavIntoOffline();
}

ZM.on("pageChange", (pid) => { if (pid === "offline") setTimeout(mountSubNavIntoOffline, 20); });
document.addEventListener("DOMContentLoaded", () => {
  setTimeout(wrapOfflineRender, 420);
  setTimeout(() => runWatchCheck(true), 12000);
});
})();