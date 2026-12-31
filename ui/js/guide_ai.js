// ZM Core v3.3 -- guide_ai.js
// FIX #206/#218: Spoiler-Free Guide AI with Omni-Route Free Waterfall & Windows DPAPI Key Vault.
// FIX #226 (Choice 3-A): Persistent Multi-Chat Threads, Preloaded 28-Game Database selector + Auto-Detect,
//           Live PCGamingWiki / Guide RAG grounding badges, and personalized Rig + Per-Game Progress Memory.
(function () {
"use strict";

const CSS = `
.gai-shell { display:grid; grid-template-columns:220px minmax(0,1fr); gap:10px; align-items:start; min-width:0; }
@media (max-width: 760px) { .gai-shell { grid-template-columns:minmax(0,1fr); } }
.gai-side { display:flex; flex-direction:column; gap:8px; max-height:590px; min-width:0; }
.gai-threads { display:flex; flex-direction:column; gap:4px; max-height:390px; overflow-y:auto; padding-right:2px; }
.gai-th-btn { width:100%; text-align:left; background:rgba(255,255,255,0.025); border:1px solid var(--line); border-radius:7px; padding:7px 8px; color:var(--ink); cursor:pointer; display:flex; align-items:center; justify-content:space-between; gap:6px; }
.gai-th-btn:hover { border-color:rgba(255,255,255,0.24); background:rgba(255,255,255,0.045); }
.gai-th-btn.active { border-color:var(--accent); background:rgba(var(--accent-rgb),0.10); }
.gai-th-title { font-size:12px; font-weight:600; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.gai-th-sub { font-size:10px; color:var(--ink-muted); white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.gai-main { display:flex; flex-direction:column; gap:9px; min-width:0; }
.gai-log { display:flex; flex-direction:column; gap:8px; max-height:430px; min-height:240px; overflow-y:auto; padding:10px; background:rgba(0,0,0,0.26); border:1px solid var(--line); border-radius:var(--radius); }
.gai-msg { padding:9px 12px; border-radius:8px; font-size:12.5px; line-height:1.52; white-space:pre-wrap; word-break:break-word; border:1px solid var(--line); }
.gai-msg.user { background:rgba(var(--accent-rgb),0.12); border-color:rgba(var(--accent-rgb),0.42); align-self:flex-end; max-width:86%; }
.gai-msg.bot { background:rgba(255,255,255,0.032); align-self:flex-start; max-width:94%; }
.gai-meta { font-size:10px; color:var(--ink-muted); margin-top:5px; font-family:var(--font-mono); }
.gai-code { font-family:var(--font-mono); font-size:11.5px; padding:1px 5px; border-radius:4px; background:rgba(0,0,0,0.42); border:1px solid var(--line); color:var(--accent); overflow-wrap:anywhere; }
.gai-drawer { display:none; flex-direction:column; gap:7px; border-top:1px solid var(--line); padding-top:8px; }
.gai-drawer.open { display:flex; }
`;

let busy = false;
let showKeys = false;
let showProfile = false;
let showGameNote = false;
let shot = "";        // the screenshot for the next question
let wrongCount = 0;
let workspaceLoaded = false;

let threads = [];
let activeThreadId = "";
let preloadedGames = [];
let playerProfile = { player_name: "", rig_summary: "", playstyle_note: "", game_notes: {} };
let detectedRig = "";
let keyStatus = { gemini_set: false, groq_set: false, openrouter_set: false, bundled_ready: false };

const $ = (id) => document.getElementById(id);
const escH = (s) => (typeof window.esc === "function"
  ? window.esc(s)
  : String(s == null ? "" : s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/\x27/g, "&#39;"));

// XSS-safe formatter: HTML-escapes everything first, then styles **bold** and `inline code/paths`
function formatSafeReplyHtml(raw) {
  const safe = escH(raw);
  return safe
    .replace(/^#{1,6}\s+(.+)$/gm, "<strong>$1</strong>")
    .replace(/^(\s*)[*-]\s+/gm, "$1&bull; ")
    .replace(/`([^`\n]{1,140})`/g, '<code class="gai-code">$1</code>')
    .replace(/\*\*([^*\n]{1,120})\*\*/g, "<strong>$1</strong>")
    .replace(/(^|[^*\w])\*([^*\s][^*\n]{0,80}?)\*(?![*\w])/g, "$1<em>$2</em>");
}

const tryRust = async (cmd, args) => {
  const r = await window.rustTry(cmd, args);
  if (r && r.ok) return { ok: true, value: r.value, error: "" };
  const e = r && r.error;
  return { ok: false, value: null, error: String((e && e.message) || e || "Unknown error") };
};

function ensureGuideState() {
  if (!state.guideAi || typeof state.guideAi !== "object") {
    state.guideAi = { game: "", allowSpoilers: false, activeThreadId: "" };
  }
  return state.guideAi;
}

function collectLibraryGameTitles() {
  const out = [];
  (state.games || []).concat(state.offlineGames || []).forEach((g) => {
    if (g && typeof g.name === "string") {
      const clean = g.name.trim();
      if (clean && !out.includes(clean)) out.push(clean);
    }
  });
  return out;
}

function activeThreadObj() {
  if (!activeThreadId) return null;
  return threads.find((t) => t.id === activeThreadId) || null;
}

function canonicalGameKey(rawName) {
  const clean = String(rawName || "").trim();
  if (!clean) return "";
  const low = clean.toLowerCase();
  const hit = preloadedGames.find((p) => p.title.toLowerCase() === low);
  return hit ? hit.title : clean;
}

async function loadWorkspaceAndMigrateKeys() {
  if (!window.isRustEngine()) return;
  const g = ensureGuideState();

  const legGem = typeof g.geminiKey === "string" ? g.geminiKey.trim() : "";
  const legGroq = typeof g.groqKey === "string" ? g.groqKey.trim() : "";
  const legOr = typeof g.openrouterKey === "string" ? g.openrouterKey.trim() : "";
  if (legGem || legGroq || legOr) {
    const mig = await tryRust("save_guide_ai_keys", {
      keys: { gemini_key: legGem, groq_key: legGroq, openrouter_key: legOr },
      clearAll: false
    });
    if (mig.ok) {
      delete g.geminiKey;
      delete g.groqKey;
      delete g.openrouterKey;
      saveState();
    }
  } else if ("geminiKey" in g || "groqKey" in g || "openrouterKey" in g) {
    delete g.geminiKey;
    delete g.groqKey;
    delete g.openrouterKey;
    saveState();
  }

  const ws = await tryRust("load_guide_ai_workspace");
  if (ws.ok && ws.value) {
    workspaceLoaded = true;
    const v = ws.value;
    if (v.key_status) keyStatus = v.key_status;
    if (v.profile) {
      playerProfile = {
        player_name: v.profile.player_name || (state.ui && state.ui.userName) || "",
        rig_summary: v.profile.rig_summary || v.detected_rig || "",
        playstyle_note: v.profile.playstyle_note || "",
        game_notes: v.profile.game_notes || {},
        game_progress: v.profile.game_progress || {},
        notes_name: v.profile.notes_name || "",
        notes_chars: Number(v.profile.notes_chars) || 0
      };
    }
    detectedRig = v.detected_rig || "";
    wrongCount = Number(v.wrong_count) || 0;
    preloadedGames = Array.isArray(v.preloaded_games) ? v.preloaded_games : [];
    threads = Array.isArray(v.threads) ? v.threads : [];

    if (g.activeThreadId && threads.some((t) => t.id === g.activeThreadId)) {
      activeThreadId = g.activeThreadId;
    } else if (!activeThreadId && threads.length) {
      activeThreadId = threads[0].id;
      g.activeThreadId = activeThreadId;
    }
    const curT = activeThreadObj();
    if (curT && curT.game && !g.game) {
      g.game = curT.game;
    }
    if (state.activePage === "guide") renderGuidePage();
  }
}

function injectTabAndPage() {
  if (!$("zm-gai-css")) {
    const st = document.createElement("style");
    st.id = "zm-gai-css";
    st.textContent = CSS;
    document.head.appendChild(st);
  }
  const navBox = $("nav-tabs-box");
  if (navBox && !navBox.querySelector('.nav-btn[data-page="guide"]')) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "nav-btn";
    b.dataset.page = "guide";
    b.title = "Spoiler-Free Guide AI & Game Database";
    b.innerHTML = `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"/><path d="M9.5 9a2.5 2.5 0 0 1 5 0c0 1.5-2.5 2-2.5 3.5"/><circle cx="12" cy="16.5" r="0.6" fill="currentColor"/></svg><span class="nav-text">Guide AI</span>`;
    b.addEventListener("click", () => goPage("guide"));
    const customBtn = navBox.querySelector('.nav-btn[data-page="customize"]');
    if (customBtn) navBox.insertBefore(b, customBtn);
    else navBox.appendChild(b);
  }
  const pagesHost = $("page-home") && $("page-home").parentElement;
  if (pagesHost && !$("page-guide")) {
    const sec = document.createElement("section");
    sec.className = "page";
    sec.id = "page-guide";
    pagesHost.appendChild(sec);
  }
}

function gameOptionsHtml(selected) {
  const libNames = collectLibraryGameTitles();
  const dbTitles = preloadedGames.map((p) => p.title).filter((t) => !libNames.includes(t));

  let html = `<option value=""${!selected ? " selected" : ""}>Auto-Detect Game from Question</option>`;
  if (libNames.length) {
    html += `<optgroup label="Your Library">` +
      libNames.map((n) => `<option value="${escH(n)}"${n === selected ? " selected" : ""}>${escH(n)}</option>`).join("") +
      `</optgroup>`;
  }
  if (dbTitles.length) {
    html += `<optgroup label="Preloaded Game Database (${dbTitles.length})">` +
      dbTitles.map((n) => `<option value="${escH(n)}"${n === selected ? " selected" : ""}>${escH(n)}</option>`).join("") +
      `</optgroup>`;
  }
  return html;
}

function keyPlaceholder(name, isSet) {
  if (isSet) return name + ": Encrypted in DPAPI (paste to replace)";
  if (keyStatus.bundled_ready) return name + ": Bundled key active (paste to override)";
  return name + " free key (optional)";
}

// Pictures are made smaller and saved as JPEG, so they fit into one request.
async function shrinkPicture(src) {
  const img = new Image();
  img.src = src;
  await img.decode();
  const scale = Math.min(1, 1600 / img.naturalWidth);
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(img.naturalWidth * scale);
  canvas.height = Math.round(img.naturalHeight * scale);
  canvas.getContext("2d").drawImage(img, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL("image/jpeg", 0.82);
}

async function useScreenshot(src) {
  try {
    shot = await shrinkPicture(src);
  } catch (e) {
    setStatus("The picture could not be read.");
    return;
  }
  renderGuidePage();
  if ($("gai-inp")) $("gai-inp").focus();
}

function wrongButtonHtml(m) {
  if (m.role !== "bot" || !m.ts_sec) return "";
  return `<div><button type="button" class="btn btn-sm${m.wrong ? " active" : ""}" style="height:22px;padding:0 8px;font-size:10.5px;margin-top:6px;" ` +
    `data-gai="wrong" data-ts="${Number(m.ts_sec)}" data-on="${m.wrong ? 1 : 0}">${m.wrong ? "Marked as Wrong" : "Wrong Answer"}</button></div>`;
}

function notesHtml() {
  const name = playerProfile.notes_name;
  const info = name
    ? `${escH(name)} (${Number(playerProfile.notes_chars || 0).toLocaleString("en-US")} characters)`
    : "Import a text file with everything about how you play. Guide AI reads the parts that fit your question.";
  return `<div class="sec-sub" dir="auto" style="font-size:10.5px;word-break:break-word;">${info}</div>` +
    `<div style="display:flex;gap:6px;"><button type="button" class="btn btn-sm" data-gai="importNotes">${name ? "Replace .txt" : "Import .txt"}</button>` +
    `${name ? `<button type="button" class="btn btn-sm" data-gai="removeNotes">Remove</button>` : ""}</div>`;
}

function shotHtml() {
  if (!shot) return "";
  return `<div class="card" style="display:flex;align-items:center;gap:10px;padding:8px 11px;">` +
    `<img src="${shot}" alt="Screenshot" style="height:72px;border-radius:6px;" />` +
    `<div class="sec-sub" style="flex:1;">This picture is sent once, with your next question.</div>` +
    `<button type="button" class="btn btn-sm" data-gai="dropShot">Remove</button></div>`;
}

function renderGuidePage() {
  const page = $("page-guide");
  if (!page) return;
  const g = ensureGuideState();
  const curThread = activeThreadObj();
  const typedQuestion = $("gai-inp") ? $("gai-inp").value : "";
  const msgs = curThread && Array.isArray(curThread.messages) ? curThread.messages : [];

  const curGame = canonicalGameKey(g.game || (curThread && curThread.game) || "");
  const inPreloaded = curGame && preloadedGames.some((p) => p.title.toLowerCase() === curGame.toLowerCase());
  const savedGameNote = curGame && playerProfile.game_notes ? (playerProfile.game_notes[curGame] || "") : "";
  const savedProgress = curGame && playerProfile.game_progress ? (playerProfile.game_progress[curGame] || "") : "";

  const hasCustomKey = Boolean(keyStatus.gemini_set || keyStatus.groq_set || keyStatus.openrouter_set);
  const vaultReady = Boolean(hasCustomKey || keyStatus.bundled_ready);

  const dbBadge = curGame
    ? `<span class="mini-tag" style="color:var(--accent);">${inPreloaded ? "DB Linked: " : "Game: "}${escH(curGame)}</span>`
    : `<span class="mini-tag" style="color:var(--ink-soft);">Auto-Detect + PCGamingWiki</span>`;

  const threadsHtml = threads.length
    ? threads.map((t) => {
        const count = Array.isArray(t.messages) ? Math.ceil(t.messages.length / 2) : 0;
        const sub = (t.game ? t.game + " · " : "") + count + (count === 1 ? " turn" : " turns");
        return `<div class="gai-th-btn ${t.id === activeThreadId ? "active" : ""}" data-gai="selectThread" data-id="${escH(t.id)}">` +
          `<div style="min-width:0;flex:1;">` +
          `<div class="gai-th-title" dir="auto">${escH(t.title || "Saved Chat")}</div>` +
          `<div class="gai-th-sub" dir="auto">${escH(sub)}</div></div>` +
          `<button type="button" class="icon-btn" style="min-width:20px;width:20px;height:20px;" data-gai="deleteThread" data-id="${escH(t.id)}" title="Delete chat">&times;</button></div>`;
      }).join("")
    : `<div class="sec-sub" style="font-size:11px;padding:4px 2px;">Your chats save automatically per game and persist across restarts.</div>`;

  const quickPrompts = curGame
    ? [
        `Fix FPS drops, stutter, or crashes in ${curGame} on my PC`,
        `Where are ${curGame} save files and config located on Windows?`,
        `Give me a spoiler-free next step or beginner build tip for ${curGame}`,
        `Best controller & graphics settings for ${curGame}`
      ]
    : [
        "How do I fix DX12 shader stutter on my NVIDIA laptop?",
        "Elden Ring: spoiler-free progression order after Limgrave",
        "2XKO: best Fuse and defensive mechanics breakdown",
        "Wuthering Waves: how Echo cost 4-3-3-1-1 and Concerto loops work"
      ];

  const logHtml = msgs.length
    ? msgs.map((m) =>
        `<div class="gai-msg ${m.role === "user" ? "user" : "bot"}" dir="auto">` +
        `${m.role === "user" ? escH(m.text) : formatSafeReplyHtml(m.text)}` +
        `${m.meta ? `<div class="gai-meta">${escH(m.meta)}</div>` : ""}${wrongButtonHtml(m)}</div>`
      ).join("")
    : `<div style="display:flex;flex-direction:column;gap:9px;padding:4px;">` +
      `<div class="sec-sub">Connected to ZM Core's <strong>Preloaded Game Database</strong>, live <strong>PCGamingWiki</strong> troubleshooting API, and <strong>saved chat memory</strong>. Pick a prompt or ask anything:</div>` +
      `<div style="display:flex;flex-wrap:wrap;gap:6px;">` +
      quickPrompts.map((qp) => `<button type="button" class="chip" data-gai="quickAsk" data-q="${escH(qp)}">${escH(qp)}</button>`).join("") +
      `</div></div>`;

  page.innerHTML = `<div class="gai-shell">
<aside class="card gai-side">
<div style="display:flex;align-items:center;justify-content:space-between;gap:6px;">
<span class="sec-title" style="font-size:12.5px;">Saved Chats (${threads.length})</span>
<button type="button" class="btn btn-accent btn-sm" data-gai="newChat">+ New Chat</button>
</div>
<div class="gai-threads">${threadsHtml}</div>
${wrongCount ? `<button type="button" class="btn btn-sm" data-gai="exportWrong" title="Save the list as a text file">Save Wrong Answers (${wrongCount})</button>` : ""}
<div style="border-top:1px solid var(--line);padding-top:8px;margin-top:auto;display:flex;flex-direction:column;gap:6px;">
<div style="display:flex;align-items:center;justify-content:space-between;gap:4px;">
<span class="sec-sub" style="font-weight:700;font-size:11px;">Player &amp; PC Memory</span>
<button type="button" class="btn btn-sm" style="height:22px;padding:0 7px;font-size:10.5px;" data-gai="toggleProfile">${showProfile ? "Hide" : "Edit"}</button>
</div>
<div class="sec-sub" style="font-size:10.5px;line-height:1.36;word-break:break-word;">${escH(playerProfile.rig_summary || detectedRig || "Detecting PC specs...")}</div>
<div class="gai-drawer ${showProfile ? "open" : ""}">
<input type="text" class="inp" id="gai-prof-name" dir="auto" value="${escH(playerProfile.player_name)}" placeholder="Your name" style="height:26px;font-size:11.5px;" />
<input type="text" class="inp" id="gai-prof-rig" dir="auto" value="${escH(playerProfile.rig_summary || detectedRig)}" placeholder="CPU / GPU / RAM / Laptop model" style="height:26px;font-size:11.5px;" />
<input type="text" class="inp" id="gai-prof-style" dir="auto" value="${escH(playerProfile.playstyle_note || "")}" placeholder="Playstyle (e.g. Controller for Souls/2XKO, 1080p 144Hz)" style="height:26px;font-size:11.5px;" />
${notesHtml()}
<button type="button" class="btn btn-accent btn-sm" data-gai="saveProfile">Save Player Memory</button>
</div>
</div>
</aside>

<div class="gai-main">
<div class="card" style="display:flex;flex-direction:column;gap:9px;">
<div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;">
<div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
<span style="font-weight:700;font-size:14px;">Guide AI</span>
<span class="mini-tag" style="color:${g.allowSpoilers ? "var(--warn)" : "var(--ok)"};">${g.allowSpoilers ? "Spoilers Allowed" : "Spoiler-Free"}</span>
${dbBadge}
<span class="mini-tag" style="color:${vaultReady ? "var(--ok)" : "var(--ink-soft)"};">${vaultReady ? "DPAPI Ready" : "No Key"}</span>
</div>
<div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
<label style="display:inline-flex;align-items:center;gap:5px;font-size:12px;cursor:pointer;">
<input type="checkbox" id="gai-spoilers" ${g.allowSpoilers ? "checked" : ""} />Allow Spoilers
</label>
<button type="button" class="btn btn-sm ${(showGameNote || savedGameNote || savedProgress) ? "active" : ""}" data-gai="toggleGameNote">${(savedGameNote || savedProgress) ? "Progress Saved" : "+ Game Progress"}</button>
<button type="button" class="btn btn-sm" data-gai="toggleKeys">API Keys</button>
${msgs.length ? `<button type="button" class="btn btn-sm" data-gai="undoTurn" title="Remove only the last question and answer" ${busy ? "disabled" : ""}>Undo Turn</button><button type="button" class="btn btn-sm" data-gai="clearThread" title="Clear all messages in this chat" ${busy ? "disabled" : ""}>Clear Chat</button>` : ""}
</div></div>

<div style="display:flex;gap:6px;flex-wrap:wrap;min-width:0;">
<select class="sel" id="gai-game-sel" style="flex:1 1 185px;min-width:0;max-width:100%;">${gameOptionsHtml(curGame)}</select>
<input type="text" class="inp" id="gai-game-custom" dir="auto" value="${escH(curGame)}" placeholder="Or type any game title (leave blank for Auto-Detect)..." style="flex:1 1 165px;min-width:0;max-width:100%;" />
</div>

<div class="gai-drawer ${(showGameNote || Boolean(savedGameNote && showGameNote)) ? "open" : ""}" id="gai-gamenote-box">
<div class="sec-sub">Saved progress / build memory for <strong>${escH(curGame || "the selected game")}</strong> (automatically included in future chats for this game):</div>
<div style="display:flex;gap:6px;flex-wrap:wrap;min-width:0;">
<input type="text" class="inp" id="gai-progress-inp" dir="auto" value="${escH(savedProgress)}" placeholder="How far you are: chapter, area or last boss" style="flex:1 1 165px;min-width:0;max-width:100%;" />
<input type="text" class="inp" id="gai-gamenote-inp" dir="auto" value="${escH(savedGameNote)}" placeholder="Build and notes, e.g. Level 64 Dex/Bleed Nagakiba +14" style="flex:1 1 165px;min-width:0;max-width:100%;" />
<button type="button" class="btn btn-accent btn-sm" data-gai="saveGameNote">Save Note</button>
</div>
</div>

<div class="gai-drawer ${showKeys ? "open" : ""}" id="gai-keys-box">
<div class="sec-sub">Keys are encrypted with Windows DPAPI tied to this Windows login. Leave blank to keep existing saved keys:</div>
<div class="grid-3">
<input type="password" class="inp" id="gai-key-gemini" autocomplete="off" value="" placeholder="${escH(keyPlaceholder("Gemini", keyStatus.gemini_set))}" />
<input type="password" class="inp" id="gai-key-groq" autocomplete="off" value="" placeholder="${escH(keyPlaceholder("Groq", keyStatus.groq_set))}" />
<input type="password" class="inp" id="gai-key-or" autocomplete="off" value="" placeholder="${escH(keyPlaceholder("OpenRouter", keyStatus.openrouter_set))}" />
</div>
<div style="display:flex;justify-content:flex-end;gap:6px;">
${hasCustomKey ? `<button type="button" class="btn btn-sm" data-gai="clearKeys">Clear Custom Keys</button>` : ""}
<button type="button" class="btn btn-accent btn-sm" data-gai="saveKeys">Save to DPAPI Vault</button>
</div>
</div>
</div>

<div class="gai-log" id="gai-log">${logHtml}</div>

${shotHtml()}
<form id="gai-form" class="card" style="display:flex;flex-wrap:wrap;gap:6px;padding:9px 11px;">
<input type="text" class="inp" id="gai-inp" dir="auto" value="${escH(typedQuestion)}" placeholder="Ask a walkthrough step, build question, save path, crash fix, or follow-up..." style="flex:1 1 180px;min-width:0;" ${busy ? "disabled" : ""} />
<button type="button" class="btn" data-gai="shot" title="Hides ZM Core for a second and takes one picture of the game. You can also paste a picture with Ctrl+V." ${busy ? "disabled" : ""}>Screenshot</button>
<button type="submit" class="btn btn-accent" ${busy ? "disabled" : ""}>${busy ? "Searching DB..." : "Ask"}</button>
</form>
</div></div>`;

  const log = $("gai-log");
  if (log) log.scrollTop = log.scrollHeight;
}

async function askGuide(prefilledQuestion) {
  if (busy || !window.isRustEngine()) return;
  const inp = $("gai-inp");
  let q = typeof prefilledQuestion === "string" ? prefilledQuestion.trim() : (inp ? inp.value.trim() : "");
  const image = shot;
  if (!q && image) q = "What is shown here, and what should I do next?";
  if (!q) return;
  if (inp) inp.value = "";
  shot = "";

  const g = ensureGuideState();
  const typedGame = ($("gai-game-custom") && $("gai-game-custom").value.trim()) || g.game || "";
  g.game = typedGame;
  saveState();

  // Optimistic display while Rust queries Preloaded DB + PCGamingWiki + AI
  let tempThread = activeThreadObj();
  if (!tempThread) {
    tempThread = {
      id: "new",
      title: (typedGame ? typedGame + ": " : "") + q.slice(0, 36),
      game: typedGame,
      updated_sec: Math.floor(Date.now() / 1000),
      messages: []
    };
    threads.unshift(tempThread);
    activeThreadId = "new";
  }
  tempThread.messages.push({
    role: "user",
    text: q,
    meta: (typedGame ? typedGame + " · " : "") + (g.allowSpoilers ? "Spoilers Allowed" : "Spoiler-Free")
  });

  busy = true;
  renderGuidePage();

  try {
    const r = await tryRust("ask_guide_ai", {
      threadId: activeThreadId === "new" ? "" : activeThreadId,
      gameName: typedGame,
      question: q,
      allowSpoilers: Boolean(g.allowSpoilers),
      libraryGames: collectLibraryGameTitles(),
      keys: null,
      image: image || null
    });
    if (!r.ok || !r.value || !r.value.ok) shot = image; // keep the picture for another try

    if (!r.ok || !r.value) {
      tempThread.messages.push({
        role: "bot",
        text: "Could not reach Guide AI: " + (r.error || "No response"),
        meta: "Error"
      });
    } else if (!r.value.ok) {
      tempThread.messages.push({
        role: "bot",
        text: r.value.error || "No free route responded.",
        meta: "Tried: " + (r.value.tried || []).join(" -> ")
      });
    } else {
      if (r.value.detected_game && !g.game) {
        g.game = r.value.detected_game;
      }
      if (r.value.thread && r.value.thread.id) {
        const saved = r.value.thread;
        threads = threads.filter((t) => t.id !== "new" && t.id !== saved.id);
        threads.unshift(saved);
        activeThreadId = saved.id;
        g.activeThreadId = saved.id;
        saveState();
      } else {
        tempThread.messages.push({
          role: "bot",
          text: r.value.answer,
          meta: r.value.provider
        });
      }
    }
  } finally {
    busy = false;
    renderGuidePage();
    const nextInp = $("gai-inp");
    if (nextInp) nextInp.focus();
  }
}

document.addEventListener("submit", (ev) => {
  if (ev.target && ev.target.id === "gai-form") {
    ev.preventDefault();
    askGuide();
  }
});

document.addEventListener("click", async (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-gai]") : null;
  if (!el) return;
  const act = el.dataset.gai;
  const g = ensureGuideState();

  if (act === "deleteThread") {
    ev.stopPropagation();
    if (typeof window.zmConfirmClick === "function" && !window.zmConfirmClick(el, "?")) return;
    const delId = el.dataset.id;
    const r = await tryRust("delete_guide_ai_thread", { threadId: delId });
    if (r.ok && Array.isArray(r.value)) {
      threads = r.value;
    } else {
      threads = threads.filter((t) => t.id !== delId);
    }
    if (activeThreadId === delId) {
      activeThreadId = threads.length ? threads[0].id : "";
      g.activeThreadId = activeThreadId;
      saveState();
    }
    renderGuidePage();
  } else if (act === "selectThread") {
    activeThreadId = el.dataset.id || "";
    g.activeThreadId = activeThreadId;
    const t = activeThreadObj();
    if (t && t.game) g.game = t.game;
    saveState();
    renderGuidePage();
  } else if (act === "newChat") {
    activeThreadId = "";
    g.activeThreadId = "";
    saveState();
    renderGuidePage();
    if ($("gai-inp")) $("gai-inp").focus();
  } else if (act === "quickAsk") {
    askGuide(el.dataset.q || "");
  } else if (act === "toggleKeys") {
    showKeys = !showKeys;
    renderGuidePage();
  } else if (act === "toggleProfile") {
    showProfile = !showProfile;
    renderGuidePage();
  } else if (act === "toggleGameNote") {
    showGameNote = !showGameNote;
    renderGuidePage();
  } else if (act === "saveProfile") {
    if (!window.isRustEngine()) return;
    const nm = ($("gai-prof-name") && $("gai-prof-name").value || "").trim();
    const rg = ($("gai-prof-rig") && $("gai-prof-rig").value || "").trim();
    const st = ($("gai-prof-style") && $("gai-prof-style").value || "").trim();
    const r = await tryRust("save_guide_player_memory", {
      playerName: nm,
      rigSummary: rg,
      playstyleNote: st,
      gameName: "",
      gameNote: ""
    });
    if (r.ok && r.value) {
      playerProfile = r.value;
      showProfile = false;
      renderGuidePage();
      setStatus("Saved your PC & playstyle memory for Guide AI.");
    }
  } else if (act === "saveGameNote") {
    if (!window.isRustEngine()) return;
    const curGame = canonicalGameKey(($("gai-game-custom") && $("gai-game-custom").value) || g.game || "");
    if (!curGame) {
      setStatus("Select or type a game title first so Guide AI knows which game this progress note belongs to.");
      return;
    }
    const gnote = ($("gai-gamenote-inp") && $("gai-gamenote-inp").value || "").trim();
    const progress = ($("gai-progress-inp") && $("gai-progress-inp").value || "").trim();
    const r = await tryRust("save_guide_player_memory", {
      playerName: playerProfile.player_name || "",
      rigSummary: playerProfile.rig_summary || detectedRig,
      playstyleNote: playerProfile.playstyle_note || "",
      gameName: curGame,
      gameNote: gnote,
      gameProgress: progress
    });
    if (r.ok && r.value) {
      playerProfile = r.value;
      g.game = curGame;
      saveState();
      showGameNote = false;
      renderGuidePage();
      setStatus((gnote || progress) ? ("Saved progress memory for " + curGame + ".") : ("Cleared progress note for " + curGame + "."));
    }
  } else if (act === "shot") {
    if (busy || !window.isRustEngine()) return;
    const r = await tryRust("capture_game_screenshot");
    if (r.ok && r.value) await useScreenshot(r.value);
    else setStatus("The screenshot failed: " + r.error);
  } else if (act === "dropShot") {
    shot = "";
    renderGuidePage();
  } else if (act === "wrong") {
    const r = await tryRust("mark_guide_answer_wrong", {
      threadId: activeThreadId, tsSec: Number(el.dataset.ts), wrong: el.dataset.on !== "1"
    });
    if (!r.ok || !r.value) { setStatus("The answer could not be marked: " + r.error); return; }
    threads = threads.map((t) => (t.id === r.value.thread.id ? r.value.thread : t));
    wrongCount = r.value.count;
    renderGuidePage();
  } else if (act === "exportWrong") {
    const r = await tryRust("export_wrong_answers");
    if (!r.ok) setStatus("The list could not be saved: " + r.error);
    else if (r.value) setStatus("Saved: " + r.value);
  } else if (act === "importNotes" || act === "removeNotes") {
    const r = await tryRust("import_guide_notes", { remove: act === "removeNotes" });
    if (!r.ok || !r.value) { setStatus("The file could not be imported: " + r.error); return; }
    playerProfile = r.value;
    renderGuidePage();
  } else if (act === "undoTurn") {
    if (busy || !activeThreadId || activeThreadId === "new") return;
    const r = await tryRust("clear_guide_ai_thread", { threadId: activeThreadId, lastTurnOnly: true });
    if (r.ok && r.value) {
      const idx = threads.findIndex((t) => t.id === activeThreadId);
      if (idx >= 0) threads[idx] = r.value;
    }
    renderGuidePage();
    setStatus("Removed the last question and answer.");
  } else if (act === "clearThread") {
    if (busy || !activeThreadId || activeThreadId === "new") return;
    if (typeof window.zmConfirmClick === "function" && !window.zmConfirmClick(el, "Clear all?")) return;
    const r = await tryRust("clear_guide_ai_thread", { threadId: activeThreadId, lastTurnOnly: false });
    if (r.ok && r.value) {
      const idx = threads.findIndex((t) => t.id === activeThreadId);
      if (idx >= 0) threads[idx] = r.value;
    }
    renderGuidePage();
    setStatus("Cleared all messages in this chat.");
  } else if (act === "saveKeys") {
    if (!window.isRustEngine()) return;
    const gem = ($("gai-key-gemini") && $("gai-key-gemini").value || "").trim();
    const groq = ($("gai-key-groq") && $("gai-key-groq").value || "").trim();
    const orKey = ($("gai-key-or") && $("gai-key-or").value || "").trim();
    if (!gem && !groq && !orKey) {
      setStatus("Paste at least one key to update the DPAPI vault.");
      return;
    }
    const res = await tryRust("save_guide_ai_keys", {
      keys: { gemini_key: gem, groq_key: groq, openrouter_key: orKey },
      clearAll: false
    });
    if (res.ok && res.value) {
      keyStatus = res.value;
      showKeys = false;
      renderGuidePage();
      setStatus("Encrypted API key(s) in Windows DPAPI vault.");
    } else {
      setStatus("Could not save keys: " + res.error);
    }
  } else if (act === "clearKeys") {
    if (!window.isRustEngine()) return;
    const res = await tryRust("save_guide_ai_keys", {
      keys: { gemini_key: "", groq_key: "", openrouter_key: "" },
      clearAll: true
    });
    if (res.ok && res.value) {
      keyStatus = res.value;
      renderGuidePage();
      setStatus("Cleared custom keys from Windows DPAPI vault.");
    } else {
      setStatus("Could not clear keys: " + res.error);
    }
  }
});

// A picture can also be pasted into the question field, for example after Win+Shift+S.
document.addEventListener("paste", (ev) => {
  if (!ev.target || ev.target.id !== "gai-inp" || !ev.clipboardData) return;
  const item = Array.from(ev.clipboardData.items).find((x) => x.type.startsWith("image/"));
  const file = item && item.getAsFile();
  if (!file) return;
  ev.preventDefault();
  const reader = new FileReader();
  reader.onload = () => useScreenshot(String(reader.result));
  reader.readAsDataURL(file);
});

document.addEventListener("change", (ev) => {
  const t = ev.target;
  if (!t) return;
  const g = ensureGuideState();
  if (t.id === "gai-spoilers") {
    g.allowSpoilers = Boolean(t.checked);
    saveState();
    renderGuidePage();
  } else if (t.id === "gai-game-sel") {
    g.game = t.value;
    if ($("gai-game-custom")) $("gai-game-custom").value = t.value;
    saveState();
    renderGuidePage();
  } else if (t.id === "gai-game-custom") {
    g.game = t.value.trim();
    saveState();
    renderGuidePage();
  }
});

ZM.on("pageChange", (pid) => {
  if (pid === "guide") {
    injectTabAndPage();
    if (!workspaceLoaded) loadWorkspaceAndMigrateKeys();
    renderGuidePage();
  }
});
ZM.on("cmdItems", () => [
  { title: "Ask Guide AI (Game DB + Memory)", tag: "AI", run: () => goPage("guide") },
  { title: "New Guide AI Chat", tag: "AI", run: () => { activeThreadId = ""; goPage("guide"); } }
]);
// FIX #311: initialize Guide AI synchronously at startup so Hub Launchpad, Dock, Console, Edge Sheet,
// Grouped Rail, and saved activePage === "guide" always find #page-guide on the first frame.
function bootGuideAi() {
  injectTabAndPage();
  renderGuidePage();
  loadWorkspaceAndMigrateKeys();
}
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bootGuideAi);
else bootGuideAi();
})();