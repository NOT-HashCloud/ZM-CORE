// ZM Core v3.1 -- autoadd_sync.js (Auto-add PC games, offline info filler, non-game review)
// Earlier fixes kept: #160 #163 #164 #165 #171 #162 #151 #87 #166
// FIX #201: block numeric-only folders (e.g. "000000000000") & RiotClientServices.exe from Steam offline lookups,
//           and auto-heal legacy misnamed Riot Client entries (e.g. "Twin Peaks: The Game" -> "Legends of Runeterra").
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);

  // ---------- whole-word matching (FIX #165) ----------
  function normWords(s) { return " " + String(s || "").toLowerCase().replace(/[^a-z0-9]+/g, " ").trim() + " "; }
  function hasPhrase(text, phrase) { const p = normWords(phrase); return p.trim() !== "" && normWords(text).includes(p); }
  function titlesMatch(a, b) {
    const na = normWords(a), nb = normWords(b);
    if (!na.trim() || !nb.trim()) return false;
    return na === nb || na.includes(nb) || nb.includes(na);
  }

  const LOCAL_GAME_INFO = [
    { keys: ["elden ring"], title: "ELDEN RING", genre: "Souls-like Action RPG", release: "2022-02-25", appId: 1245620 },
    { keys: ["sekiro"], title: "Sekiro: Shadows Die Twice", genre: "Souls-like Action", release: "2019-03-21", appId: 814380 },
    { keys: ["dark souls iii", "dark souls 3"], title: "DARK SOULS III", genre: "Souls-like Action RPG", release: "2016-04-11", appId: 374320 },
    { keys: ["dark souls"], title: "DARK SOULS: REMASTERED", genre: "Souls-like Action RPG", release: "2018-05-24", appId: 570940 },
    { keys: ["black myth", "wukong"], title: "Black Myth: Wukong", genre: "Souls-like Action RPG", release: "2024-08-20", appId: 2358720 },
    { keys: ["lies of p"], title: "Lies of P", genre: "Souls-like Action RPG", release: "2023-09-18", appId: 1627720 },
    { keys: ["cyberpunk"], title: "Cyberpunk 2077", genre: "Open-World Story RPG", release: "2020-12-10", appId: 1091500 },
    { keys: ["witcher 3", "witcher iii"], title: "The Witcher 3: Wild Hunt", genre: "Open-World Story RPG", release: "2015-05-18", appId: 292030 },
    { keys: ["baldur"], title: "Baldur's Gate 3", genre: "Tactical Story RPG", release: "2023-08-03", appId: 1086940 },
    { keys: ["red dead"], title: "Red Dead Redemption 2", genre: "Open-World Story Action", release: "2019-12-05", appId: 1174180 },
    { keys: ["tsushima"], title: "Ghost of Tsushima DIRECTOR'S CUT", genre: "Open-World Action", release: "2024-05-16", appId: 2215430 },
    { keys: ["ragnarok"], title: "God of War Ragnarok", genre: "Story Action", release: "2024-09-19", appId: 2322010 },
    { keys: ["god of war"], title: "God of War", genre: "Story Action", release: "2022-01-14", appId: 1593500 },
    { keys: ["silksong"], title: "Hollow Knight: Silksong", genre: "Metroidvania Souls-like", release: "2025-09-04", appId: 1030300 },
    { keys: ["hollow knight"], title: "Hollow Knight", genre: "Metroidvania Souls-like", release: "2017-02-24", appId: 367520 },
    { keys: ["hades ii", "hades 2"], title: "Hades II", genre: "Action Roguelike", release: "2025-09-25", appId: 1145350 },
    { keys: ["hades"], title: "Hades", genre: "Action Roguelike", release: "2020-09-17", appId: 1145360 },
    { keys: ["metaphor"], title: "Metaphor: ReFantazio", genre: "Story JRPG", release: "2024-10-11", appId: 2679460 },
    { keys: ["persona 5"], title: "Persona 5 Royal", genre: "Story JRPG", release: "2022-10-21", appId: 1687950 },
    { keys: ["armored core"], title: "ARMORED CORE VI FIRES OF RUBICON", genre: "Mech Action", release: "2023-08-25", appId: 1888160 },
    { keys: ["expedition 33", "clair obscur"], title: "Clair Obscur: Expedition 33", genre: "Turn-Based Action RPG", release: "2025-04-24", appId: 1903340 },
    { keys: ["disco elysium"], title: "Disco Elysium - The Final Cut", genre: "Narrative RPG", release: "2019-10-15", appId: 632470 }
  ];

  // Online multiplayer & live-service games: never auto-imported into Offline Games
  const ONLINE_HINTS = [
    "league of legends", "leagueclient", "teamfight tactics", "tft", "valorant", "2xko", "lion",
    "legends of runeterra", "lor", "bacon", "riot client", "riotclientservices",
    "genshin impact", "honkai star rail", "zenless zone zero", "wuthering waves",
    "ea sports fc", "fifa", "apex legends", "counter strike", "cs2", "dota 2", "fortnite",
    "rocket league", "overwatch", "marvel rivals", "call of duty", "warzone", "rainbow six", "pubg"
  ];
  const isOnlineHint = (name) => ONLINE_HINTS.some((k) => hasPhrase(name, k));

  // FIX #201: detect Riot Client paths and map --launch-product=<id> without hitting Steam
  const RIOT_PRODUCTS = {
    bacon: { title: "Legends of Runeterra", color: "#eab308" },
    lor: { title: "Legends of Runeterra", color: "#eab308" },
    lion: { title: "2XKO", color: "#a3e635" },
    "2xko": { title: "2XKO", color: "#a3e635" },
    league_of_legends: { title: "League of Legends", color: "#d4a446" },
    teamfighttactics: { title: "Teamfight Tactics", color: "#f59e0b" },
    valorant: { title: "VALORANT", color: "#f43f5e" }
  };
  function isRiotClientPath(p) {
    return /riotclientservices\.exe/i.test(String(p || ""));
  }
  function resolveRiotProductFromPath(p) {
    const s = String(p || "");
    const m = /--launch-product=([a-z0-9_-]+)/i.exec(s);
    if (!m) return null;
    const key = m[1].toLowerCase();
    return RIOT_PRODUCTS[key] || null;
  }
  // Reject folder/file names with zero letters (like "000000000000") or launcher binary stems
  function isInvalidGameTitle(s) {
    const t = String(s || "").trim();
    if (t.length < 2 || !/[a-z\u0600-\u06FF]/i.test(t)) return true;
    const low = t.toLowerCase().replace(/[^a-z0-9]+/g, "");
    return ["riotclientservices", "riotclient", "epicgameslauncher", "steam", "launcher", "binaries", "win64"].includes(low);
  }

  // Apps that are usually not games (used only to SUGGEST items in the review list)
  const NON_GAME_PHRASES = [
    "uninstall", "setup", "installer", "zm core", "microsoft edge", "google chrome", "opera gx", "firefox",
    "brave browser", "vivaldi", "tor browser", "kaspersky", "avast", "bitdefender", "malwarebytes",
    "visual studio", "vs code", "sublime text", "notepad", "cursor", "windsurf", "obsidian", "notion",
    "figma", "anki", "git", "github desktop", "docker", "postman", "python", "nodejs", "rustup", "inno setup",
    "xampp", "android studio", "intellij", "pycharm", "eclipse", "matlab", "autocad", "whatsapp", "telegram",
    "discord", "spotify", "zoom", "microsoft teams", "skype", "slack", "anydesk", "teamviewer", "obs studio",
    "streamlabs", "vlc", "potplayer", "winrar", "7 zip", "qbittorrent", "utorrent", "bittorrent",
    "internet download manager", "jdownloader", "steam", "epic games launcher", "ea app", "riot client",
    "riotclientservices", "battle net", "ubisoft connect", "gog galaxy", "xbox app", "geforce experience",
    "nvidia app", "armoury crate", "myasus", "g helper", "lenovo vantage", "msi afterburner", "rivatuner",
    "hwinfo", "cpu z", "gpu z", "crystaldiskinfo", "wallpaper engine", "lossless scaling", "rainmeter",
    "sharex", "capcut", "davinci resolve", "photoshop", "premiere pro", "after effects", "blender",
    "unity hub", "unreal engine", "godot", "microsoft word", "excel", "powerpoint", "outlook", "libreoffice",
    "cloudflare warp", "hamachi", "radmin vpn", "nordvpn", "protonvpn", "exitlag", "g hub",
    "razer synapse", "icue", "voicemeeter", "virtualbox", "vmware", "bluestacks", "ldplayer", "overwolf",
    "porofessor", "blitz", "mobalytics", "cheat engine", "wemod", "vortex", "control panel", "this pc", "recycle bin"
  ];
  const looksLikeNonGame = (name) => isInvalidGameTitle(name) || NON_GAME_PHRASES.some((k) => hasPhrase(name, k));

  // ---------- offline-game dismissals (FIX #162) ----------
  function dismissedList() {
    if (!Array.isArray(state.offlineDismissed)) state.offlineDismissed = [];
    return state.offlineDismissed;
  }
  const isDismissed = (name) => dismissedList().includes(String(name || "").trim().toLowerCase());
  function dismissName(name) {
    const n = String(name || "").trim().toLowerCase();
    if (n && !dismissedList().includes(n)) dismissedList().push(n);
  }
  function undismissName(name) {
    const n = String(name || "").trim().toLowerCase();
    state.offlineDismissed = dismissedList().filter((x) => x !== n);
  }

  function cleanGameTitle(raw) {
    return String(raw || "")
      .replace(/\.(exe|lnk|url)$/i, "")
      .replace(/\s*-\s*Shortcut$/i, "")
      .replace(/\[.*?\]|\(.*?\)/g, " ")
      .replace(/[._]+/g, " ")
      .replace(/\s+/g, " ")
      .trim();
  }

  function parseToIso(raw) {
    if (!raw) return "";
    const s = String(raw).trim();
    if (/^\d{4}-\d{2}-\d{2}$/.test(s)) return s;
    const d = new Date(s);
    if (!isNaN(d.getTime())) {
      const y = d.getFullYear();
      if (y >= 1995 && y <= 2035) {
        return `${y}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
      }
    }
    return "";
  }

  function matchLocalCatalog(name) {
    const hit = LOCAL_GAME_INFO.find((x) => x.keys.some((k) => hasPhrase(name, k)));
    if (!hit) return null;
    return {
      found: true,
      title: hit.title,
      is_online: false,
      cover_url: `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/${hit.appId}/header.jpg`,
      release_date: hit.release,
      coming_soon: false,
      genres: [hit.genre]
    };
  }

  async function resolveGameMetadataByName(rawName, preloaded, rawPath) {
    if (isRiotClientPath(rawPath)) return null;
    const clean = cleanGameTitle(rawName);
    if (!clean || isInvalidGameTitle(clean) || isOnlineHint(clean)) return null;
    if (preloaded && preloaded.found) return preloaded;
    if (window.isRustEngine()) {
      const remote = await rustCall("lookup_game_metadata", { query: clean });
      // FIX #87/#201: ignore a Steam result whose title doesn't match what we searched for
      if (remote && remote.found && titlesMatch(clean, remote.title)) return remote;
    }
    return matchLocalCatalog(clean);
  }

  // FIX #201: repair any existing saved RiotClientServices.exe entry that was misnamed "Twin Peaks: The Game"
  // or "000000000000" by the older scanner before Fix #201.
  async function healLegacyMisnamedRiotGames() {
    if (!Array.isArray(state.games)) return;
    let changed = false;
    let healedTwinPeaks = false;

    for (let i = state.games.length - 1; i >= 0; i--) {
      const g = state.games[i];
      if (!g || !isRiotClientPath(g.path)) continue;
      const prod = resolveRiotProductFromPath(g.path);
      const curLow = String(g.name || "").trim().toLowerCase();
      const isBogus = curLow === "twin peaks: the game" || curLow === "twin peaks the game" || isInvalidGameTitle(g.name);
      if (!isBogus) continue;

      if (curLow.includes("twin peaks")) healedTwinPeaks = true;

      if (!prod) {
        // Bare RiotClientServices.exe without --launch-product is the launcher itself (already in Launchers strip)
        state.games.splice(i, 1);
        changed = true;
        continue;
      }

      g.name = prod.title;
      g.color = prod.color;
      g.online = true;
      g.cover = "";
      if (window.inferOnlineAndPing) {
        const meta = window.inferOnlineAndPing(prod.title);
        g.pingHost = meta.host;
        g.pingRegion = meta.region;
      }
      if (window.isRustEngine()) {
        const r = await window.rustTry("suggest_game_candidates", { targetPath: g.path, query: prod.title });
        if (r && r.ok && r.value && Array.isArray(r.value.candidates) && r.value.candidates[0] && r.value.candidates[0].cover_url) {
          g.cover = r.value.candidates[0].cover_url;
        }
      }
      changed = true;
    }

    if (healedTwinPeaks && Array.isArray(state.offlineGames)) {
      const before = state.offlineGames.length;
      state.offlineGames = state.offlineGames.filter((og) => String(og && og.name || "").trim().toLowerCase() !== "twin peaks: the game");
      if (state.offlineGames.length !== before) changed = true;
    }

    if (changed) {
      saveState();
      if (window.renderAll) renderAll();
      if (window.renderOfflinePage) renderOfflinePage();
      if (window.renderPingPage) renderPingPage();
      if (window.ZM) ZM.emit("gamesUpdated");
    }
  }

  // opts: { status, comment, forcePlaying, preloadedInfo, auto (skip dismissed), explicit (user action), path }
  window.autoImportOfflineGameByName = async function (rawName, opts = {}) {
    if (isRiotClientPath(opts.path)) return null;
    const clean = cleanGameTitle(rawName);
    if (!clean || isInvalidGameTitle(clean)) return null;
    if (isOnlineHint(clean)) return null;
    if (opts.auto && isDismissed(clean)) return null;   // FIX #162
    if (opts.explicit) undismissName(clean);

    if (!Array.isArray(state.offlineGames)) state.offlineGames = [];
    let entry = state.offlineGames.find((g) => g.name.toLowerCase() === clean.toLowerCase());
    const needsInfo = !entry || !entry.cover || !entry.releaseDate || !entry.genre || entry.genre === "Story / Single-Player";
    const info = needsInfo ? await resolveGameMetadataByName(clean, opts.preloadedInfo, opts.path) : null;
    const finalTitle = (info && info.title) ? info.title : clean;
    if (!entry) entry = state.offlineGames.find((g) => g.name.toLowerCase() === finalTitle.toLowerCase());
    if (opts.auto && isDismissed(finalTitle)) return null;
    if (opts.explicit) undismissName(finalTitle);

    const genre = (info && info.genres && info.genres.length) ? info.genres.slice(0, 2).join(" / ") : "";
    const cover = (info && info.cover_url) ? info.cover_url : "";
    const isoDate = info ? parseToIso(info.release_date) : "";

    if (!entry) {
      entry = {
        id: "of_" + Date.now() + Math.floor(Math.random() * 999),
        name: finalTitle,
        status: opts.status || "playing",
        rating: 0,
        genre: genre || "Story / Single-Player",
        releaseDate: isoDate,
        notifyRelease: Boolean(info && info.coming_soon),
        notified: false,
        cover,
        comment: opts.comment || "",
        infoChecked: Date.now()
      };
      state.offlineGames.unshift(entry);
    } else {
      if (opts.forcePlaying) entry.status = "playing";
      if (!entry.cover && cover) entry.cover = cover;
      if ((!entry.genre || entry.genre === "Story / Single-Player") && genre) entry.genre = genre;
      if (!entry.releaseDate && isoDate) entry.releaseDate = isoDate;
      if (needsInfo) entry.infoChecked = Date.now();
    }

    saveState();
    if (window.renderOfflinePage) renderOfflinePage();
    return entry;
  };

  // Explicit button only -- never runs on its own.
  let scanRunning = false;
  window.autoScanAndImportPcGames = async function () {
    if (scanRunning) return;
    if (!window.isRustEngine()) { setStatus("The PC game scanner runs inside ZM-Core.exe."); return; }
    scanRunning = true;
    setStatus("Scanning your PC for games...");
    try {
      const list = await rustCall("scan_pc_apps");
      const games = Array.isArray(list) ? list.filter((x) => x.category === "game") : [];
      if (!games.length) {
        setStatus("No game shortcuts found automatically -- use + Add Offline Game to type any title.");
        return;
      }
      let offAdded = 0, onAdded = 0;
      for (const item of games) {
        const riotProd = isRiotClientPath(item.path) ? resolveRiotProductFromPath(item.path) : null;
        if (isRiotClientPath(item.path) && !riotProd) continue;
        const clean = riotProd ? riotProd.title : cleanGameTitle(item.name);
        if (!clean || looksLikeNonGame(clean)) continue;
        const obviousOnline = Boolean(riotProd) || isOnlineHint(clean);
        const info = obviousOnline ? null : await resolveGameMetadataByName(clean, null, item.path);
        const isOnline = obviousOnline || Boolean(info && info.found && info.is_online);

        const ic = item.path ? ((await rustCall("extract_file_icon", { targetPath: item.path })) || "") : "";
        let gm = state.games.find((g) =>
          (item.path && g.path && g.path.toLowerCase() === item.path.toLowerCase()) ||
          g.name.toLowerCase() === clean.toLowerCase() ||
          (info && info.title && g.name.toLowerCase() === info.title.toLowerCase())
        );
        if (!gm) {
          const regs = window.getRegionsForGame ? getRegionsForGame(clean) : [{ label: "Frankfurt, EU Central (AWS)", host: "dynamodb.eu-central-1.amazonaws.com:443" }];
          gm = {
            id: "g_" + Date.now() + Math.floor(Math.random() * 999),
            name: (info && info.title) ? info.title : clean,
            color: riotProd ? riotProd.color : (isOnline ? "#38bdf8" : "#c29237"),
            cover: (info && info.cover_url) ? info.cover_url : "",
            icon: ic,
            path: item.path || "",
            online: isOnline,
            onlineVerified: Boolean(info || riotProd),
            pingHost: isOnline ? regs[0].host : "",
            pingRegion: isOnline ? regs[0].label : "",
            companionApps: [],
            power: "keep",   // FIX #151
            siteIds: [],
            notes: ""
          };
          state.games.push(gm);
        } else {
          if (item.path && !gm.path) gm.path = item.path;
          if (ic && !gm.icon) gm.icon = ic;
          if (info && info.cover_url && !gm.cover) gm.cover = info.cover_url;
        }

        if (!isOnline) {
          await window.autoImportOfflineGameByName(clean, { preloadedInfo: info, status: "playing", forcePlaying: true, explicit: true, path: item.path });
          offAdded++;
        } else {
          onAdded++;
        }
      }
      saveState();
      if (window.renderAll) renderAll();
      if (window.renderOfflinePage) renderOfflinePage();
      if (window.renderPingPage) renderPingPage();
      setStatus(`Auto-Add complete: ${offAdded} offline game(s) added to Playing, ${onAdded} online game(s) synced.`);
    } finally {
      scanRunning = false;
    }
  };

  // ---------- Non-game review (FIX #160): manual, nothing pre-selected ----------
  function ensureReviewModal() {
    if ($("nongame-review-modal")) return;
    const mount = $("modals-mount");
    if (!mount) return;
    const w = document.createElement("div");
    w.innerHTML =
      '<div class="modal-bg" id="nongame-review-modal">' +
        '<div class="modal-box" style="max-width:520px;">' +
          '<div class="sec-head"><div><span class="sec-title">Review possible non-game apps</span>' +
          '<div class="sec-sub">Tick only the items you want removed. Nothing is removed automatically.</div></div>' +
          '<button type="button" class="btn btn-sm" data-ng-act="close">Close</button></div>' +
          '<div id="nongame-review-body" style="display:flex;flex-direction:column;gap:6px;max-height:340px;overflow-y:auto;"></div>' +
          '<div style="display:flex;justify-content:space-between;gap:8px;margin-top:10px;">' +
            '<button type="button" class="btn btn-sm" data-ng-act="all">Select all</button>' +
            '<div style="display:flex;gap:8px;"><button type="button" class="btn" data-ng-act="close">Cancel</button>' +
            '<button type="button" class="btn btn-danger" data-ng-act="remove">Remove selected</button></div>' +
          '</div>' +
        '</div>' +
      '</div>';
    const modal = w.firstElementChild;
    mount.appendChild(modal);
    modal.addEventListener("click", (ev) => {
      if (ev.target === modal) { closeModal("nongame-review-modal"); return; }
      const b = ev.target.closest("[data-ng-act]");
      if (!b) return;
      const act = b.getAttribute("data-ng-act");
      if (act === "close") closeModal("nongame-review-modal");
      else if (act === "all") modal.querySelectorAll('input[type="checkbox"]').forEach((c) => { c.checked = true; });
      else if (act === "remove") removeSelectedNonGames();
    });
  }

  window.openNonGameReview = function () {
    ensureReviewModal();
    const body = $("nongame-review-body");
    if (!body) return;
    const cands = [];
    (state.games || []).forEach((g) => { if (looksLikeNonGame(g.name)) cands.push({ kind: "game", id: g.id, name: g.name, where: "My Games" }); });
    (state.offlineGames || []).forEach((g) => { if (looksLikeNonGame(g.name)) cands.push({ kind: "offline", id: g.id, name: g.name, where: "Offline Games" }); });
    body.innerHTML = cands.length
      ? cands.map((c) =>
          '<label class="site-card" style="cursor:pointer;justify-content:flex-start;gap:10px;">' +
            '<input type="checkbox" data-kind="' + esc(c.kind) + '" data-id="' + esc(c.id) + '" />' +
            '<div style="min-width:0;"><div style="font-weight:600;">' + esc(c.name) + '</div><div class="sec-sub" style="font-size:10.5px;">' + esc(c.where) + '</div></div>' +
          '</label>').join("")
      : '<div class="sec-sub">No likely non-game apps found in your libraries.</div>';
    openModalEl("nongame-review-modal");
  };
  window.purgeNonGamesFromLibrary = window.openNonGameReview; // old name kept for compatibility

  function removeSelectedNonGames() {
    const modal = $("nongame-review-modal");
    if (!modal) return;
    const picked = Array.from(modal.querySelectorAll('input[type="checkbox"]:checked'));
    if (!picked.length) { closeModal("nongame-review-modal"); return; }
    const gameIds = new Set(picked.filter((c) => c.dataset.kind === "game").map((c) => c.dataset.id));
    const offIds = new Set(picked.filter((c) => c.dataset.kind === "offline").map((c) => c.dataset.id));
    state.games = (state.games || []).filter((g) => !gameIds.has(g.id));
    state.offlineGames = (state.offlineGames || []).filter((g) => {
      if (offIds.has(g.id)) { dismissName(g.name); return false; }
      return true;
    });
    saveState();
    closeModal("nongame-review-modal");
    if (window.renderAll) renderAll();
    if (window.renderOfflinePage) renderOfflinePage();
    if (window.renderPingPage) renderPingPage();
    setStatus("Removed " + picked.length + " item(s).");
  }

  // ---------- Hooks into other modules ----------
  function bindAutoAddUiAndHooks() {
    const origRenderOff = window.renderOfflinePage;
    if (typeof origRenderOff === "function" && !origRenderOff._wrappedAutoAdd) {
      const wrapped = function () {
        origRenderOff.apply(this, arguments);
        const topBar = document.querySelector("#page-offline .off-top-bar > div:last-child");
        if (topBar && !$("btn-off-autoadd-pc")) {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "btn";
          btn.id = "btn-off-autoadd-pc";
          btn.textContent = "Auto-Add PC Games";
          btn.title = "Scan your PC and add offline games to Playing";
          btn.onclick = () => window.autoScanAndImportPcGames();
          topBar.insertBefore(btn, topBar.firstChild);
        }
        if (topBar && !$("btn-purge-nongames")) {
          const b2 = document.createElement("button");
          b2.type = "button";
          b2.className = "btn";
          b2.id = "btn-purge-nongames";
          b2.textContent = "Review Non-Games";
          b2.title = "Review apps that may not be games and remove the ones you choose";
          b2.onclick = () => window.openNonGameReview();
          topBar.insertBefore(b2, topBar.firstChild);
        }
      };
      wrapped._wrappedAutoAdd = true;
      window.renderOfflinePage = wrapped;
      window.renderOfflinePage();
    }

    const scanHead = document.querySelector("#scan-games-modal .sec-head");
    if (scanHead && !$("btn-scan-autoadd-all")) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "btn btn-accent btn-sm";
      btn.id = "btn-scan-autoadd-all";
      btn.textContent = "Auto-Add All";
      btn.onclick = async () => { await window.autoScanAndImportPcGames(); closeModal("scan-games-modal"); };
      scanHead.insertBefore(btn, scanHead.lastElementChild);
    }

    const origImport = window.importScannedGame;
    if (typeof origImport === "function" && !origImport._wrappedOff) {
      const wImp = async function () {
        const beforeIds = new Set(state.games.map((g) => g.id));
        await origImport.apply(this, arguments);
        const added = state.games.find((g) => !beforeIds.has(g.id));
        if (!added) return;
        if (added.power === "asus_turbo") added.power = "keep"; // FIX #151
        if (isRiotClientPath(added.path) || isOnlineHint(added.name)) {
          added.online = true;
          saveState();
          if (window.renderAll) renderAll();
          if (window.renderPingPage) renderPingPage();
          return;
        }
        const info = await resolveGameMetadataByName(added.name, null, added.path);
        const isOff = (info && info.found && !info.is_online) || (!isOnlineHint(added.name) && added.online === false);
        if (isOff) {
          added.online = false; added.pingHost = ""; added.pingRegion = "";
          if (info && info.cover_url && !added.cover) added.cover = info.cover_url;
          if (info && info.title && titlesMatch(added.name, info.title)) added.name = info.title;
          await window.autoImportOfflineGameByName(added.name, { preloadedInfo: info, status: "playing", forcePlaying: true, explicit: true, path: added.path });
          setStatus(`Added "${added.name}" to Offline Games (Playing).`);
        }
        saveState();
        if (window.renderAll) renderAll();
        if (window.renderPingPage) renderPingPage();
      };
      wImp._wrappedOff = true;
      window.importScannedGame = wImp;
    }

    const origSaveGm = window.saveGameProfile;
    if (typeof origSaveGm === "function" && !origSaveGm._wrappedOff) {
      const wSave = async function () {
        const nm = $("gm-name") ? $("gm-name").value.trim() : "";
        const pth = $("gm-path") ? $("gm-path").value.trim() : "";
        const isOnlineChk = $("gm-online") ? $("gm-online").checked : true;
        await origSaveGm.apply(this, arguments);
        if (nm && isOnlineChk === false && !isRiotClientPath(pth)) {
          await window.autoImportOfflineGameByName(nm, { status: "playing", forcePlaying: true, explicit: true, path: pth });
        }
      };
      wSave._wrappedOff = true;
      window.saveGameProfile = wSave;
    }

    // FIX #164: on save, fill only EMPTY genre / release fields; never the name or the cover
    const origSaveOff = window.saveOfflineGameModal;
    if (typeof origSaveOff === "function" && !origSaveOff._wrappedAutoFill) {
      const wSaveOff = async function () {
        const nameEl = $("of-name"), genreEl = $("of-genre"), relEl = $("of-release");
        const nm = nameEl ? nameEl.value.trim() : "";
        if (nm) undismissName(nm);
        const needGenre = genreEl && !genreEl.value.trim();
        const needRel = relEl && !relEl.value.trim();
        if (nm && !isInvalidGameTitle(nm) && (needGenre || needRel) && window.isRustEngine()) {
          const info = await rustCall("lookup_game_metadata", { query: nm });
          if (info && info.found && titlesMatch(nm, info.title)) {
            if (needGenre && info.genres && info.genres.length) genreEl.value = info.genres.slice(0, 2).join(" / ");
            if (needRel) { const iso = parseToIso(info.release_date); if (iso) relEl.value = iso; }
          }
        }
        return origSaveOff.apply(this, arguments);
      };
      wSaveOff._wrappedAutoFill = true;
      window.saveOfflineGameModal = wSaveOff;
    }

    // FIX #162: remember deletions so automatic syncs never re-add them
    const origDel = window.deleteOfflineGame;
    if (typeof origDel === "function" && !origDel._wrappedDismiss) {
      const wDel = function (id) {
        const g = (state.offlineGames || []).find((x) => x.id === id);
        if (g) dismissName(g.name);
        return origDel.apply(this, arguments);
      };
      wDel._wrappedDismiss = true;
      window.deleteOfflineGame = wDel;
    }
  }

  // FIX #163: each offline game is looked up once; at most 4 per launch
  async function enrichExistingOfflineLibrary() {
    if (!window.isRustEngine() || !Array.isArray(state.offlineGames)) return;
    const todo = state.offlineGames.filter((g) =>
      !g.infoChecked && !isInvalidGameTitle(g.name) && (!g.cover || !g.releaseDate || !g.genre || g.genre === "Story / Single-Player")
    ).slice(0, 4);
    if (!todo.length) return;
    for (const g of todo) {
      const info = await resolveGameMetadataByName(g.name, null, "");
      g.infoChecked = Date.now();
      if (info && info.found) {
        if (!g.cover && info.cover_url) g.cover = info.cover_url;
        if ((!g.genre || g.genre === "Story / Single-Player") && info.genres && info.genres.length) g.genre = info.genres.slice(0, 2).join(" / ");
        if (!g.releaseDate) { const iso = parseToIso(info.release_date); if (iso) g.releaseDate = iso; }
      }
    }
    saveState();
    if (window.renderOfflinePage) renderOfflinePage();
  }

  ZM.on("cmdItems", () => [
    { title: "Auto-Add PC Games to Offline Games", tag: "Offline", run: () => { goPage("offline"); window.autoScanAndImportPcGames(); } },
    { title: "Review Possible Non-Game Apps", tag: "Library", run: () => window.openNonGameReview() }
  ]);

  document.addEventListener("DOMContentLoaded", () => {
    setTimeout(bindAutoAddUiAndHooks, 280);
    setTimeout(() => { healLegacyMisnamedRiotGames().catch((e) => console.warn("[ZM Heal]", e)); }, 550);
    setTimeout(enrichExistingOfflineLibrary, 8000);
  });
})();