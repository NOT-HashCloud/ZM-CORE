// ZM Core v3.1 -- offline.js (story games: shelves, comments, suggestions, release alerts)
// FIX #150: no inline onclick handlers. Buttons carry data-off actions, and cover images are checked.
// FIX #166: release dates corrected. FIX #168: alerts follow the PC's own date.
// FIX #169: comments save while typing, and deleting asks first.
// FIX #201: visual Name & Cover suggestion picker (from typed query OR installed game .exe / folder / AppID)
//           plus live cover preview and manual file or https:// URL cover input.
(function () {
"use strict";
const SHELVES = [["all", "All Games"], ["playing", "Playing Now"], ["want_to_play", "Want to Play"], ["played", "Played"]];
const SHELF = {
  playing: { txt: "Playing Now", color: "#38bdf8" },
  want_to_play: { txt: "Want to Play", color: "#f59e0b" },
  played: { txt: "Played", color: "#22c55e" }
};
const pick = (title, genre, tags, release, pitch, planned) => ({ title, genre, tags, release, pitch, planned: planned || "" });
// An empty release date means the studio has not announced a day yet. Dates checked 19 Dec 2026.
const SUGGESTIONS = [
  pick("Sekiro: Shadows Die Twice", "Souls-like Action", ["souls", "elden", "boss", "action"], "2019-03-21", "Parry-focused boss fights from the makers of Elden Ring."),
  pick("Black Myth: Wukong", "Souls-like Action RPG", ["souls", "elden", "boss", "rpg", "action"], "2024-08-20", "A cinematic boss rush with deep staff combat."),
  pick("Lies of P", "Souls-like Action RPG", ["souls", "elden", "rpg", "story"], "2023-09-18", "Build your own weapons and face precise, demanding bosses."),
  pick("Clair Obscur: Expedition 33", "Turn-Based RPG", ["story", "rpg", "tactical", "gacha"], "2025-04-24", "Turn-based combat where you dodge and parry, with a gripping story."),
  pick("Armored Core VI: Fires of Rubicon", "Mech Action", ["souls", "elden", "action", "boss"], "2023-08-25", "Build a mech and take on fast, memorable boss fights."),
  pick("Baldur's Gate 3", "Story RPG", ["story", "rpg", "tactical"], "2023-08-03", "A huge RPG where your choices and arguments change everything."),
  pick("Ghost of Tsushima Director's Cut", "Open-World Action", ["open world", "story", "action", "elden"], "2024-05-16", "Samurai sword combat across a beautiful open world."),
  pick("Cyberpunk 2077: Ultimate Edition", "Open-World RPG", ["story", "rpg", "open world", "action"], "2023-12-05", "The full game with Phantom Liberty and a wide range of builds."),
  pick("Metaphor: ReFantazio", "Story JRPG", ["story", "rpg", "jrpg", "gacha"], "2024-10-11", "A political fantasy from the creators of Persona."),
  pick("Hades II", "Action Roguelike", ["action", "story", "indie", "boss"], "2025-09-25", "Fast runs, endless build combinations and great dialogue."),
  pick("God of War Ragnarok", "Story Action", ["story", "action", "boss"], "2024-09-19", "Heavy combat and tough optional bosses in a Norse finale."),
  pick("Disco Elysium - The Final Cut", "Narrative RPG", ["story", "rpg"], "2021-03-30", "Solve a case by arguing with everyone, including yourself."),
  pick("Hollow Knight: Silksong", "Metroidvania", ["souls", "indie", "boss", "action"], "2025-09-04", "Quick needle combat and hard boss duels in a connected kingdom."),
  pick("Phantom Blade Zero", "Kung-Fu Action RPG", ["souls", "elden", "action", "boss"], "2026-10-29", "Very fast martial arts combat in a dark wuxia world."),
  pick("The Witcher 4", "Open-World RPG", ["story", "rpg", "open world", "elden"], "", "Ciri takes the lead in a new open-world story.", "Planned for 2028")
];
const CSS = `
.off-top-bar { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:10px; }
.off-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(min(100%,275px),1fr)); gap:var(--pad); }
.off-card { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:var(--radius); overflow:hidden; display:flex; flex-direction:column; transition:border-color 0.14s ease; }
.off-card:hover { border-color:rgba(var(--accent-rgb),0.55); }
.off-banner { height:88px; background-size:cover; background-position:center; position:relative; display:flex; align-items:flex-end; justify-content:space-between; padding:8px 10px; border-bottom:1px solid var(--line); }
.off-banner::before { content:""; position:absolute; inset:0; background:linear-gradient(180deg,rgba(0,0,0,0.14) 0%,rgba(9,11,16,0.88) 100%); }
.off-banner > * { position:relative; z-index:1; }
.off-body { padding:10px; display:flex; flex-direction:column; gap:8px; flex:1; }
.off-comment-box { background:rgba(0,0,0,0.28); border:1px solid var(--line); border-radius:7px; padding:7px 9px; display:flex; flex-direction:column; gap:5px; }
.off-comment-inp { width:100%; background:transparent; color:var(--ink); font-size:12px; line-height:1.4; resize:vertical; min-height:38px; }
.rel-pill { display:inline-flex; align-items:center; gap:5px; font-size:10.5px; font-family:var(--font-mono); padding:2px 7px; border-radius:6px; background:rgba(var(--accent-rgb),0.12); border:1px solid rgba(var(--accent-rgb),0.35); color:var(--accent); }
.rec-card { background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:calc(var(--radius)*0.85); padding:10px 12px; display:flex; flex-direction:column; gap:6px; }
.off-cover-prev { width:86px; height:42px; border-radius:7px; background:rgba(0,0,0,0.38); border:1px solid var(--line); background-size:cover; background-position:center; display:flex; align-items:center; justify-content:center; flex-shrink:0; font-size:10px; color:var(--ink-muted); }
.off-cand-panel { background:rgba(0,0,0,0.28); border:1px solid var(--line); border-radius:8px; padding:8px 9px; display:flex; flex-direction:column; gap:7px; }
.off-cand-grid { display:grid; grid-template-columns:repeat(auto-fill,minmax(220px,1fr)); gap:6px; max-height:178px; overflow-y:auto; }
.off-cand-card { display:flex; align-items:center; gap:8px; padding:5px 7px; border-radius:7px; background:rgba(255,255,255,0.03); border:1px solid var(--line); text-align:left; }
.off-cand-card:hover { border-color:rgba(var(--accent-rgb),0.65); background:rgba(var(--accent-rgb),0.07); }
.off-cand-thumb { width:72px; height:36px; border-radius:5px; background:rgba(0,0,0,0.45); border:1px solid rgba(255,255,255,0.08); object-fit:cover; flex-shrink:0; }
`;
const EDIT_SVG = '<svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z"/></svg>';

let activeShelf = "all", searchQuery = "", tempCover = "", busy = false, checkingDue = false, recList = [];
let offCandidates = [], offClues = [], offCandSeq = 0;
if (!Array.isArray(state.offlineGames)) state.offlineGames = [];

const $ = (id) => document.getElementById(id);
const findGame = (id) => state.offlineGames.find((g) => g.id === id);
const shelfOf = (g) => SHELF[g.status] || SHELF.playing;
const isDate = (s) => /^\d{4}-\d{2}-\d{2}$/.test(String(s || ""));
const simple = (s) => String(s || "").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");
const safeImg = (u) => /^(data:image\/|https:\/\/)/i.test(String(u || "").trim()) ? String(u).trim() : "";
const cssUrl = (u) => "url('" + safeImg(u).replace(/[\\'"()\s]/g, (ch) => "%" + ch.charCodeAt(0).toString(16).padStart(2, "0")) + "')";
const tryRust = async (cmd, args) => {
  const r = await window.rustTry(cmd, args);
  if (r && r.ok) return { ok: true, value: r.value, error: "" };
  const e = r && r.error;
  return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};
// Goes through window so the extra buttons from autoadd_sync.js are added every time.
const redraw = () => window.renderOfflinePage();

function toIsoDate(raw) {
  const t = String(raw || "").trim();
  if (isDate(t)) return t;
  const d = new Date(t);
  if (!t || isNaN(d.getTime()) || d.getFullYear() < 1980 || d.getFullYear() > 2045 || !/\d{1,2}/.test(t.replace(/\d{4}/, ""))) return "";
  return localIsoDate(d);
}
// Looks a game up on Steam and accepts the result only if the names really match.
async function lookup(query) {
  const r = await tryRust("lookup_game_metadata", { query: query });
  if (!r.ok) return { error: "Steam could not be reached: " + r.error };
  const info = r.value;
  if (!info || !info.found) return { error: "This game was not found on Steam. You can fill it in yourself." };
  const a = simple(info.title), b = simple(query);
  if (!a || !b || !(a.includes(b) || b.includes(a))) return { error: 'Steam only found "' + info.title + '", so nothing was changed.' };
  return { info: info };
}

// ======================= DIALOGS =======================
function injectDom() {
  if (!$("zm-offline-css")) {
    const st = document.createElement("style");
    st.id = "zm-offline-css"; st.textContent = CSS;
    document.head.appendChild(st);
  }
  const modals = $("modals-mount");
  if (!modals || $("offline-modal")) return;
  const label = (t) => `<div class="sec-sub" style="margin-bottom:4px;">${t}</div>`;
  const w = document.createElement("div");
  w.innerHTML = `<div class="modal-bg" id="offline-modal"><div class="modal-box" style="max-width:560px;">
<div class="sec-head"><div><span class="sec-title" id="off-modal-title">Add Game</span><div class="sec-sub" id="off-modal-msg" style="color:var(--accent);min-height:15px;"></div></div><button type="button" class="btn btn-sm" data-off="close" data-id="offline-modal">Close</button></div>
<input type="hidden" id="of-id" />
<div style="display:flex;flex-direction:column;gap:10px;">
<div>${label("Game Name (pick a suggestion or type manually)")}
<div style="display:flex;gap:5px;flex-wrap:wrap;">
<input type="text" class="inp" id="of-name" dir="auto" placeholder="Sekiro, Silksong, Black Myth: Wukong..." style="flex:1;min-width:170px;" />
<button type="button" class="btn btn-sm" data-off="autofill" title="Search covers, titles, genre and release date">Suggest Covers</button>
<button type="button" class="btn btn-sm" data-off="fromExe" title="Detect real game title and covers from an installed .exe or repack folder">From .exe</button>
</div></div>
<div id="of-candidates-box" style="display:none;"></div>
<div class="grid-3">
<div>${label("Shelf")}<select class="sel" id="of-status" style="width:100%;"><option value="playing">Playing Now</option><option value="want_to_play">Want to Play</option><option value="played">Played</option></select></div>
<div>${label("Your Rating")}<select class="sel" id="of-rating" style="width:100%;"><option value="0">Not rated</option>${[10, 9, 8, 7, 6, 5, 4, 3, 2, 1].map((n) => `<option value="${n}">${n} / 10</option>`).join("")}</select></div>
<div>${label("Genre")}<input type="text" class="inp" id="of-genre" dir="auto" placeholder="Souls-like RPG" style="width:100%;" /></div>
</div>
<div class="grid-2">
<div>${label("Release Date")}<input type="date" class="inp" id="of-release" style="width:100%;" /></div>
<div>${label("Cover")}
<div style="display:flex;gap:6px;align-items:center;">
<div class="off-cover-prev" id="of-cover-preview">No cover</div>
<button type="button" class="btn btn-sm" data-off="cover">File</button>
<button type="button" class="btn btn-sm" data-off="toggleCoverUrl" title="Paste an https:// cover image link">URL</button>
<button type="button" class="btn btn-sm" id="of-clear-cover" data-off="clearCover" title="Remove cover" style="display:none;">&times;</button>
</div>
<div id="of-cover-url-row" style="display:none;gap:5px;margin-top:5px;">
<input type="text" class="inp" id="of-cover-url-inp" placeholder="https://.../cover.jpg" style="flex:1;min-width:0;height:26px;font-size:11px;" />
<button type="button" class="btn btn-accent btn-sm" data-off="applyCoverUrl">Apply</button>
</div>
</div>
</div>
<div style="display:flex;align-items:center;justify-content:space-between;gap:8px;background:rgba(255,255,255,0.03);border:1px solid var(--line);border-radius:8px;padding:8px 10px;">
<label style="display:flex;align-items:center;gap:7px;font-size:12px;cursor:pointer;"><input type="checkbox" id="of-notify" /><span>Tell me on release day (while ZM Core is running)</span></label>
<button type="button" class="btn btn-sm" data-off="testAlert">Test Alert</button>
</div>
<div>${label("Your Comment")}<textarea class="txt" id="of-comment" dir="auto" style="width:100%;min-height:66px;" placeholder="Boss thoughts, where you left off, or your review"></textarea></div>
<div style="display:flex;justify-content:flex-end;gap:8px;"><button type="button" class="btn" data-off="close" data-id="offline-modal">Cancel</button><button type="button" class="btn btn-accent" data-off="save">Save Game</button></div>
</div></div></div>
<div class="modal-bg" id="recs-modal"><div class="modal-box" style="max-width:560px;">
<div class="sec-head"><div><span class="sec-title">Suggested Games</span><div class="sec-sub" id="recs-sub-line"></div></div><button type="button" class="btn btn-sm" data-off="close" data-id="recs-modal">Done</button></div>
<div id="recs-list-body" style="display:flex;flex-direction:column;gap:8px;max-height:410px;overflow-y:auto;"></div>
</div></div>`;
  while (w.firstElementChild) modals.appendChild(w.firstElementChild);
  ["offline-modal", "recs-modal"].forEach((id) => {
    $(id).addEventListener("click", (ev) => { if (ev.target === ev.currentTarget) closeModal(id); });
  });
  $("of-name").addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") { ev.preventDefault(); window.autoFillOfflineFromSteam(); }
  });
  $("of-cover-url-inp").addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") { ev.preventDefault(); applyManualOffCoverUrl(); }
  });
  document.addEventListener("error", (ev) => {
    const t = ev.target;
    if (t && t.tagName === "IMG" && t.classList && t.classList.contains("off-cand-thumb")) {
      t.style.visibility = "hidden";
    }
  }, true);
}
function modalMsg(txt) { setStatus(txt); const el = $("off-modal-msg"); if (el) el.textContent = txt; }

function renderOffCoverPrev() {
  const box = $("of-cover-preview");
  if (!box) return;
  const src = safeImg(tempCover);
  if (src) {
    box.style.backgroundImage = cssUrl(src);
    box.textContent = "";
  } else {
    box.style.backgroundImage = "none";
    box.textContent = "No cover";
  }
  if ($("of-clear-cover")) $("of-clear-cover").style.display = src ? "" : "none";
}
function applyManualOffCoverUrl() {
  const inp = $("of-cover-url-inp");
  if (!inp) return;
  const valid = safeImg(inp.value);
  if (!valid) {
    modalMsg("Enter an https:// image link (or click File to pick from your PC).");
    return;
  }
  tempCover = valid;
  inp.value = "";
  $("of-cover-url-row").style.display = "none";
  renderOffCoverPrev();
  modalMsg("Cover link applied.");
}

// FIX #201: render visual candidate cards + detected .exe/folder clues in Offline Games modal
function renderOffCandidates(loadingTxt) {
  const box = $("of-candidates-box");
  if (!box) return;
  if (loadingTxt) {
    box.style.display = "";
    box.innerHTML = `<div class="off-cand-panel"><div class="sec-sub">${esc(loadingTxt)}</div></div>`;
    return;
  }
  if (!offCandidates.length && !offClues.length) {
    box.style.display = "none";
    box.innerHTML = "";
    return;
  }
  box.style.display = "";
  const cluesHtml = offClues.length
    ? `<div style="display:flex;align-items:center;gap:5px;flex-wrap:wrap;"><span class="sec-sub" style="font-size:10.5px;">Names from files:</span>` +
      offClues.map((c) => `<button type="button" class="chip" style="height:20px;font-size:10.5px;" data-off="useClueName" data-name="${esc(c)}">${esc(c)}</button>`).join("") +
      `</div>`
    : "";
  const cardsHtml = offCandidates.length
    ? `<div class="off-cand-grid">` + offCandidates.map((c, idx) => {
        const img = safeImg(c.cover_url);
        const thumb = img
          ? `<img src="${esc(img)}" class="off-cand-thumb" alt="" />`
          : `<div class="off-cand-thumb" style="display:flex;align-items:center;justify-content:center;font-size:10px;color:var(--ink-muted);">No art</div>`;
        const sub = [c.source || "Match", (Array.isArray(c.genres) && c.genres[0]) || ""].filter(Boolean).join(" \u00b7 ");
        return `<div class="off-cand-card">` +
          thumb +
          `<div style="min-width:0;flex:1;display:flex;flex-direction:column;gap:3px;">` +
          `<div dir="auto" style="font-weight:700;font-size:11.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" title="${esc(c.title)}">${esc(c.title)}</div>` +
          `<div class="sec-sub" style="font-size:10px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">${esc(sub)}</div>` +
          `<div style="display:flex;gap:4px;margin-top:1px;">` +
          `<button type="button" class="btn btn-accent btn-sm" style="height:20px;padding:0 6px;font-size:10px;" data-off="applyCand" data-idx="${idx}">Pick Both</button>` +
          (img ? `<button type="button" class="btn btn-sm" style="height:20px;padding:0 6px;font-size:10px;" data-off="applyCandCover" data-idx="${idx}">Cover Only</button>` : "") +
          `</div></div></div>`;
      }).join("") + `</div>`
    : `<div class="sec-sub" style="font-size:11px;">No online covers matched. Type any name above or pick a cover file/URL manually.</div>`;

  box.innerHTML = `<div class="off-cand-panel">` +
    `<div style="display:flex;align-items:center;justify-content:space-between;gap:6px;">` +
    `<span class="sec-sub" style="font-weight:600;color:var(--ink);">Suggested Names &amp; Covers</span>` +
    `<button type="button" class="btn btn-sm" style="height:20px;padding:0 6px;font-size:10px;" data-off="hideCands">Hide</button>` +
    `</div>` + cluesHtml + cardsHtml + `</div>`;
}

async function fetchOffCandidates(pathOpt, queryOpt, autoFillEmpty) {
  if (!window.isRustEngine()) return;
  const p = String(pathOpt || "").trim();
  const q = String(queryOpt || "").trim();
  if (!p && !q) { modalMsg("Type part of a game name or click From .exe first."); return; }
  const seq = ++offCandSeq;
  renderOffCandidates("Searching game files and Steam covers...");
  const r = await tryRust("suggest_game_candidates", {
    targetPath: p || null,
    query: q || null
  });
  if (seq !== offCandSeq) return;
  if (!r.ok || !r.value) {
    offCandidates = []; offClues = [];
    renderOffCandidates("");
    modalMsg("Could not load suggestions: " + (r.error || "Unknown error"));
    return;
  }
  offCandidates = Array.isArray(r.value.candidates) ? r.value.candidates : [];
  offClues = Array.isArray(r.value.detected_clues) ? r.value.detected_clues : [];

  if (autoFillEmpty) {
    if (!$("of-name").value.trim() && r.value.best_guess_name) {
      $("of-name").value = r.value.best_guess_name;
    }
    if (offCandidates.length) {
      const top = offCandidates[0];
      if (!tempCover && safeImg(top.cover_url)) { tempCover = safeImg(top.cover_url); renderOffCoverPrev(); }
      if (!$("of-genre").value.trim() && Array.isArray(top.genres) && top.genres.length) {
        $("of-genre").value = top.genres.slice(0, 2).join(" / ");
      }
      const iso = toIsoDate(top.release_date);
      if (!$("of-release").value && iso) $("of-release").value = iso;
      if (top.coming_soon && !$("of-id").value) $("of-status").value = "want_to_play";
    }
  }
  renderOffCandidates("");
  if (offCandidates.length) {
    modalMsg(`Found ${offCandidates.length} suggestion${offCandidates.length > 1 ? "s" : ""}. Pick any card below or type manually.`);
  } else {
    modalMsg("No Steam match found — you can type any name and pick a cover manually.");
  }
}

async function applyOffCandidate(idx, coverOnly) {
  const c = offCandidates[idx];
  if (!c) return;
  if (!coverOnly && c.title) {
    $("of-name").value = c.title;
  }
  if (safeImg(c.cover_url)) {
    tempCover = safeImg(c.cover_url);
    renderOffCoverPrev();
  }
  if (!coverOnly) {
    if (Array.isArray(c.genres) && c.genres.length) {
      $("of-genre").value = c.genres.slice(0, 2).join(" / ");
    } else if (c.app_id > 0 && window.isRustEngine()) {
      const det = await lookup(c.title);
      if (det.info) {
        if (!$("of-genre").value.trim() && Array.isArray(det.info.genres)) $("of-genre").value = det.info.genres.slice(0, 2).join(" / ");
        const dIso = toIsoDate(det.info.release_date);
        if (!$("of-release").value && dIso) $("of-release").value = dIso;
      }
    }
    const iso = toIsoDate(c.release_date);
    if (iso) $("of-release").value = iso;
    if (c.coming_soon && !$("of-id").value) $("of-status").value = "want_to_play";
  }
  modalMsg(coverOnly ? ("Applied cover from " + c.title + ".") : ("Selected " + c.title + "."));
}

async function detectOfflineFromExe() {
  if (busy || !window.isRustEngine()) return;
  busy = true;
  try {
    modalMsg("Choose the installed game's .exe...");
    const r = await tryRust("pick_exe_file");
    if (!r.ok) { modalMsg("Could not open file picker: " + r.error); return; }
    if (!r.value) { modalMsg(""); return; }
    await fetchOffCandidates(r.value, $("of-name").value.trim(), true);
  } finally { busy = false; }
}

window.openOfflineModal = function (editId, presetShelf) {
  const g = editId ? findGame(editId) : null;
  offCandSeq++;
  offCandidates = [];
  offClues = [];
  $("off-modal-title").textContent = g ? "Edit Game" : "Add Game";
  $("of-id").value = g ? g.id : "";
  $("of-name").value = g ? g.name : "";
  $("of-status").value = g ? (SHELF[g.status] ? g.status : "playing") : (SHELF[presetShelf] ? presetShelf : (SHELF[activeShelf] ? activeShelf : "playing"));
  $("of-rating").value = String(g ? (Number(g.rating) || 0) : 0);
  $("of-genre").value = g ? (g.genre || "") : "";
  $("of-release").value = g && isDate(g.releaseDate) ? g.releaseDate : "";
  $("of-notify").checked = Boolean(g && g.notifyRelease);
  $("of-comment").value = g ? (g.comment || "") : "";
  $("of-cover-url-inp").value = "";
  $("of-cover-url-row").style.display = "none";
  $("off-modal-msg").textContent = "";
  tempCover = g ? safeImg(g.cover) : "";
  renderOffCoverPrev();
  renderOffCandidates("");
  openModalEl("offline-modal");
  if (g && g.name && !tempCover) {
    fetchOffCandidates("", g.name, false);
  }
};

// FIX #201: shows multiple Steam & local candidates while filling empty fields safely
window.autoFillOfflineFromSteam = async function () {
  const q = $("of-name").value.trim();
  if (!q) { modalMsg("Type a game name first (or click From .exe)."); return; }
  if (busy) return;
  busy = true;
  try {
    await fetchOffCandidates("", q, true);
  } finally { busy = false; }
};

// FIX #167: covers are stored at 640 px or smaller
function shrinkCover(raw) {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      const s = Math.min(1, 640 / Math.max(img.naturalWidth, img.naturalHeight, 1));
      const c = document.createElement("canvas");
      c.width = Math.max(1, Math.round(img.naturalWidth * s));
      c.height = Math.max(1, Math.round(img.naturalHeight * s));
      const ctx = c.getContext("2d");
      if (!ctx) { resolve(""); return; }
      ctx.fillStyle = "#0b0d11";
      ctx.fillRect(0, 0, c.width, c.height);
      ctx.drawImage(img, 0, 0, c.width, c.height);
      resolve(c.toDataURL("image/jpeg", 0.82));
    };
    img.onerror = () => resolve("");
    img.src = raw;
  });
}
async function pickCover() {
  if (busy || !window.isRustEngine()) return;
  busy = true;
  try {
    const r = await tryRust("pick_image_file");
    if (!r.ok) { modalMsg("Could not open the image: " + r.error); return; }
    if (!r.value) return;
    const out = await shrinkCover(r.value);
    if (!out) { modalMsg("That image could not be read."); return; }
    tempCover = out; renderOffCoverPrev(); modalMsg("Cover changed.");
  } finally { busy = false; }
}
async function testAlert() {
  const r = await tryRust("show_release_toast", { title: ($("of-name").value.trim() || "Your game") + " is out", subtitle: "This is a test alert." });
  if (!r.ok) modalMsg("The alert could not be shown: " + r.error);
  else modalMsg(r.value === false ? "Alerts are held back while a fullscreen game is running." : "Test alert sent.");
}
window.saveOfflineGameModal = function () {
  const name = $("of-name").value.trim();
  if (!name) { modalMsg("Enter a game name first."); return; }
  const id = $("of-id").value || ("of_" + Date.now());
  const prev = findGame(id) || {};
  const date = isDate($("of-release").value) ? $("of-release").value : "";
  const wantsAlert = $("of-notify").checked && Boolean(date);
  const isOut = Boolean(date) && date <= localIsoDate();
  const same = prev.releaseDate === date && Boolean(prev.notifyRelease) === wantsAlert;
  const obj = {
    ...prev, id, name, status: $("of-status").value, rating: Number($("of-rating").value) || 0,
    genre: $("of-genre").value.trim(), releaseDate: date, notifyRelease: wantsAlert,
    // A game that is already out does not set off an alert.
    notified: same ? Boolean(prev.notified) : isOut,
    bannerDismissed: same ? Boolean(prev.bannerDismissed) : isOut,
    cover: tempCover, comment: $("of-comment").value.trim()
  };
  const idx = state.offlineGames.findIndex((x) => x.id === id);
  if (idx >= 0) state.offlineGames[idx] = obj; else state.offlineGames.unshift(obj);
  saveState(); closeModal("offline-modal"); redraw(); renderHomeReleaseBanner();
  setStatus("Saved " + name + "." + ($("of-notify").checked && !date ? " Add a release date to get an alert." : ""));
};

// ======================= GAME ACTIONS =======================
window.moveOfflineShelf = function (id, next) {
  const g = findGame(id);
  if (!g || !SHELF[next]) return;
  g.status = next;
  saveState(); redraw();
  setStatus(g.name + " moved to " + SHELF[next].txt + ".");
};
function toggleAlert(id) {
  const g = findGame(id);
  if (!g) return;
  if (!g.notifyRelease && !isDate(g.releaseDate)) { window.openOfflineModal(id); modalMsg("Add a release date, then switch on the alert."); return; }
  if (!g.notifyRelease && g.releaseDate <= localIsoDate()) { setStatus(g.name + " is already out."); return; }
  g.notifyRelease = !g.notifyRelease;
  g.notified = false;
  g.bannerDismissed = false;
  saveState(); redraw(); renderHomeReleaseBanner();
  setStatus(g.notifyRelease ? ("You will get an alert for " + g.name + " on " + g.releaseDate + ".") : ("Alert switched off for " + g.name + "."));
}
window.deleteOfflineGame = function (id) {
  const g = findGame(id);
  state.offlineGames = state.offlineGames.filter((x) => x.id !== id);
  saveState(); redraw(); renderHomeReleaseBanner();
  if (g) setStatus("Removed " + g.name + ".");
};

// ======================= SUGGESTIONS =======================
window.openRecommendationsModal = function () {
  const owned = state.offlineGames.concat(state.games).map((g) => simple(g.name)).filter((n) => n.length > 2);
  const liked = state.offlineGames.filter((g) => g.status !== "want_to_play");
  const taste = liked.map((g) => `${g.name} ${g.genre} ${g.comment}`).concat(state.games.map((g) => g.name)).join(" ").toLowerCase();
  const signals = new Set();
  if (/elden|souls|sekiro|bloodborne/.test(taste)) ["souls", "elden", "boss"].forEach((t) => signals.add(t));
  if (/story|rpg|witcher/.test(taste)) ["story", "rpg"].forEach((t) => signals.add(t));
  if (/gacha|jrpg|persona/.test(taste)) ["gacha", "jrpg"].forEach((t) => signals.add(t));
  recList = SUGGESTIONS
    .filter((s) => !owned.some((n) => simple(s.title).includes(n) || n.includes(simple(s.title))))
    .map((s) => ({ item: s, score: s.tags.reduce((sum, t) => sum + (signals.has(t) ? 3 : 0) + (taste.includes(t) ? 2 : 0), 0) }))
    .sort((a, b) => b.score - a.score)
    .map((x) => x.item);
  $("recs-sub-line").textContent = liked.length ? ("Based on " + liked.slice(0, 3).map((g) => g.name).join(", ")) : "Story games worth a look";
  const today = localIsoDate();
  $("recs-list-body").innerHTML = recList.map((c, i) => {
    const upcoming = Boolean(c.release) && c.release > today;
    const tag = c.planned || (upcoming ? ("Out " + c.release) : "");
    return `<div class="rec-card"><div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
<div><span style="font-weight:700;font-size:13px;">${esc(c.title)}</span> <span class="mini-tag">${esc(c.genre)}</span>${tag ? ` <span class="rel-pill">${esc(tag)}</span>` : ""}</div>
<div style="display:flex;gap:5px;"><button type="button" class="btn btn-sm" data-off="addRec" data-idx="${i}">+ Want to Play</button>${upcoming ? `<button type="button" class="btn btn-accent btn-sm" data-off="addRec" data-idx="${i}" data-alert="1">+ With Alert</button>` : ""}</div>
</div><div class="sec-sub">${esc(c.pitch)}</div></div>`;
  }).join("") || `<div class="sec-sub">You already have every game on this list.</div>`;
  openModalEl("recs-modal");
};
async function addSuggestion(idx, withAlert) {
  const c = recList[idx];
  if (!c) return;
  const game = {
    id: "of_" + Date.now() + "_" + idx, name: c.title, status: "want_to_play", rating: 0, genre: c.genre,
    releaseDate: c.release, notifyRelease: withAlert, notified: false, bannerDismissed: false, cover: "", comment: ""
  };
  state.offlineGames.unshift(game);
  activeShelf = "want_to_play";
  saveState(); redraw(); window.openRecommendationsModal();
  setStatus("Added " + c.title + " to Want to Play.");
  if (!window.isRustEngine()) return;
  const res = await lookup(c.title);
  const saved = findGame(game.id);
  if (res.info && saved && !saved.cover && safeImg(res.info.cover_url)) { saved.cover = safeImg(res.info.cover_url); saveState(); redraw(); }
}

// ======================= RELEASE ALERTS =======================
function renderHomeReleaseBanner() {
  const box = $("home-release-alerts");
  if (!box) return;
  const today = localIsoDate();
  const out = state.offlineGames.filter((g) => g.notifyRelease && isDate(g.releaseDate) && g.releaseDate <= today && !g.bannerDismissed);
  box.style.display = out.length ? "" : "none";
  box.innerHTML = out.map((g) => `<div class="card" style="border-color:var(--accent);background:rgba(var(--accent-rgb),0.10);padding:9px 12px;display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
<div><span dir="auto" style="font-weight:700;">${esc(g.name)}</span> <span class="sec-sub">is out (${esc(g.releaseDate)})</span></div>
<div style="display:flex;gap:6px;"><button type="button" class="btn btn-accent btn-sm" data-off="startPlaying" data-id="${esc(g.id)}">Move to Playing Now</button><button type="button" class="btn btn-sm" data-off="dismiss" data-id="${esc(g.id)}">Dismiss</button></div></div>`).join("");
}
function dismissBanner(id) {
  const g = findGame(id);
  if (g) { g.bannerDismissed = true; saveState(); }
  renderHomeReleaseBanner();
}
async function checkDueReleases() {
  if (checkingDue || window.__ZM_RESTORING_BACKUP__) return;
  const today = localIsoDate();
  const due = state.offlineGames.filter((g) => g.notifyRelease && !g.notified && isDate(g.releaseDate) && g.releaseDate <= today);
  if (!due.length) return;
  checkingDue = true;
  try {
    for (const g of due) {
      const r = window.isRustEngine() ? await tryRust("show_release_toast", { title: g.name + " is out", subtitle: "Click to open Offline Games." }) : { ok: true };
      // Held back by a fullscreen game: keep it waiting and try again on the next check.
      if (r.ok && r.value === false) continue;
      g.notified = true;
      g.bannerDismissed = false;
    }
    saveState(); renderHomeReleaseBanner();
  } finally { checkingDue = false; }
}

// ======================= PAGE =======================
function cardHtml(g) {
  const sb = shelfOf(g), id = esc(g.id), cover = safeImg(g.cover), date = isDate(g.releaseDate) ? g.releaseDate : "";
  const bg = cover ? `background-image:${cssUrl(cover)}` : `background:linear-gradient(135deg, ${sb.color}30, rgba(14,17,24,0.96))`;
  const shelfBtn = (s, t) => `<button type="button" class="seg-btn ${g.status === s ? "active" : ""}" data-off="move" data-id="${id}" data-arg="${s}">${t}</button>`;
  const isOut = date && date <= localIsoDate();
  return `<div class="off-card" style="border-top:2px solid ${sb.color};">
<div class="off-banner" style="${esc(bg)}">
<div style="min-width:0;"><div style="display:flex;align-items:center;gap:6px;margin-bottom:2px;"><span class="mini-tag" style="border-color:${sb.color}66;color:${sb.color};">${sb.txt}</span>${g.genre ? `<span class="mini-tag" dir="auto">${esc(g.genre)}</span>` : ""}</div>
<div dir="auto" style="font-weight:700;font-size:14px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">${esc(g.name)}</div></div>
<div style="display:flex;align-items:center;gap:4px;flex-shrink:0;">${Number(g.rating) > 0 ? `<span class="mini-tag" style="color:var(--accent);font-family:var(--font-mono);">${Number(g.rating)}/10</span>` : ""}
<button type="button" class="icon-btn" style="width:24px;height:24px;background:rgba(0,0,0,0.5);" data-off="edit" data-id="${id}" title="Edit game">${EDIT_SVG}</button></div>
</div>
<div class="off-body">
<div style="display:flex;align-items:center;justify-content:space-between;gap:6px;flex-wrap:wrap;">
<div class="seg-group">${shelfBtn("playing", "Playing")}${shelfBtn("want_to_play", "Want")}${shelfBtn("played", "Played")}</div>
${isOut && !g.notifyRelease ? "" : `<button type="button" class="chip ${g.notifyRelease ? "active" : ""}" data-off="alert" data-id="${id}">${g.notifyRelease ? ("\u2713 Alert " + esc(date)) : (date ? ("+ Alert " + esc(date)) : "+ Release Alert")}</button>`}
</div>
<div class="off-comment-box">
<textarea class="off-comment-inp" dir="auto" data-off-comment="${id}" placeholder="Your comment or review">${esc(g.comment || "")}</textarea>
<div style="display:flex;justify-content:space-between;align-items:center;"><span class="sec-sub" style="font-size:10px;">Saved as you type</span>
<button type="button" class="btn btn-danger btn-sm" style="height:21px;font-size:10.5px;" data-off="delete" data-id="${id}" title="Remove game">&times;</button></div>
</div></div></div>`;
}
function renderGrid() {
  const grid = $("offline-cards-grid");
  if (!grid) return;
  const q = searchQuery.trim().toLowerCase();
  const list = state.offlineGames.filter((g) => (activeShelf === "all" || g.status === activeShelf) && (!q || `${g.name} ${g.genre} ${g.comment}`.toLowerCase().includes(q)));
  grid.innerHTML = list.map(cardHtml).join("") || `<div class="card"><div class="sec-sub">${q ? "Nothing matches your search." : "No games on this shelf yet."}</div></div>`;
}
window.renderOfflinePage = function () {
  const page = $("page-offline");
  if (!page) return;
  const count = (s) => s === "all" ? state.offlineGames.length : state.offlineGames.filter((g) => g.status === s).length;
  page.innerHTML = `<div class="card off-top-bar">
<div><div style="font-weight:700;font-size:14px;">Offline Games</div><div class="sec-sub">Keep track of the story games you are playing, want to play and have finished.</div></div>
<div style="display:flex;gap:6px;flex-wrap:wrap;"><button type="button" class="btn" data-off="recs">Suggest Games</button><button type="button" class="btn btn-accent" data-off="add">+ Add Game</button></div>
</div>
<div class="card" style="padding:9px 12px;display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;">
<div class="seg-group">${SHELVES.map(([id, t]) => `<button type="button" class="seg-btn ${activeShelf === id ? "active" : ""}" data-off="shelf" data-arg="${id}">${t} (${count(id)})</button>`).join("")}</div>
<input type="text" class="inp" id="off-search" dir="auto" value="${esc(searchQuery)}" placeholder="Search games and comments" style="width:220px;padding:4px 9px;font-size:11.5px;" />
</div>
<div class="off-grid" id="offline-cards-grid"></div>`;
  renderGrid();
};

// ======================= CLICKS AND EVENTS =======================
const CLICK = {
  close: (d) => closeModal(d.id),
  add: () => window.openOfflineModal(),
  edit: (d) => window.openOfflineModal(d.id),
  save: () => window.saveOfflineGameModal(),
  autofill: () => window.autoFillOfflineFromSteam(),
  fromExe: () => detectOfflineFromExe(),
  applyCand: (d) => applyOffCandidate(Number(d.idx), false),
  applyCandCover: (d) => applyOffCandidate(Number(d.idx), true),
  useClueName: (d) => { if (d.name) { $("of-name").value = d.name; modalMsg("Using name: " + d.name); } },
  hideCands: () => { const b = $("of-candidates-box"); if (b) b.style.display = "none"; },
  cover: () => pickCover(),
  toggleCoverUrl: () => {
    const row = $("of-cover-url-row");
    if (!row) return;
    const show = row.style.display === "none";
    row.style.display = show ? "flex" : "none";
    if (show) setTimeout(() => $("of-cover-url-inp").focus(), 30);
  },
  applyCoverUrl: () => applyManualOffCoverUrl(),
  clearCover: () => { tempCover = ""; renderOffCoverPrev(); },
  testAlert: () => testAlert(),
  recs: () => window.openRecommendationsModal(),
  addRec: (d) => addSuggestion(Number(d.idx), d.alert === "1"),
  shelf: (d) => { activeShelf = d.arg; redraw(); },
  move: (d) => window.moveOfflineShelf(d.id, d.arg),
  alert: (d) => toggleAlert(d.id),
  delete: (d, el) => { if (zmConfirmClick(el, "Remove?")) window.deleteOfflineGame(d.id); },
  dismiss: (d) => dismissBanner(d.id),
  startPlaying: (d) => { dismissBanner(d.id); window.moveOfflineShelf(d.id, "playing"); goPage("offline"); }
};
document.addEventListener("click", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-off]") : null;
  const fn = el && CLICK[el.dataset.off];
  if (fn) fn(el.dataset, el);
});
document.addEventListener("input", (ev) => {
  const t = ev.target;
  if (!t || !t.dataset) return;
  if (t.id === "off-search") { searchQuery = t.value; renderGrid(); return; }
  if (t.dataset.offComment) {
    const g = findGame(t.dataset.offComment);
    if (g) { g.comment = t.value; saveState(); }
  }
});
ZM.on("clockTick", checkDueReleases);
ZM.on("renderAll", renderHomeReleaseBanner);
ZM.on("pageChange", (pid) => { if (pid === "offline") redraw(); });
ZM.on("cmdItems", () => [
  { title: "Add an Offline Game", tag: "Offline", run: () => { goPage("offline"); window.openOfflineModal(); } },
  { title: "Suggest Offline Games", tag: "Offline", run: () => { goPage("offline"); window.openRecommendationsModal(); } }
]);
function bootOffline() {
  injectDom(); redraw(); renderHomeReleaseBanner();
  setTimeout(checkDueReleases, 900);
}
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bootOffline);
else bootOffline();
})();