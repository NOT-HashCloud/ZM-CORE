// ZM Core v3.5.2 -- home_customizer.js
// FIX #283: Home builder. Move, resize and hide the blocks on Home.
// Other files keep drawing their own block. This file only decides the order, the width and what is visible.
(function () {
"use strict";

const BLOCKS = {
  power: { name: "Power Mode", el: "zm-oem-switcher-page-home" },
  welcome: { name: "Greeting and Buttons", el: "home-welcome", always: true },
  launchers: { name: "Launchers", el: "home-launchers-mount" },
  games: { name: "My Games", el: "home-games-mount" },
  sites: { name: "Websites", el: "home-sites-mount" },
  today: { name: "Today's Screen Time", el: "gw-home-today" },
  week: { name: "Last 7 Days", el: "gw-home-week" },
  notes: { name: "Notes", el: "widget-notes", half: true },
  gacha: { name: "Gacha Pity Counter", el: "widget-gacha", half: true }
};
const ALL = Object.keys(BLOCKS);

// Blocks that are not listed are hidden. "/2" means half width.
const PRESETS = {
  standard: { name: "Standard", list: ["power", "welcome", "launchers", "games", "sites", "today", "week", "notes/2", "gacha/2"] },
  gaming: { name: "Games First", list: ["welcome", "games", "launchers", "power", "today/2", "week/2"] },
  simple: { name: "Simple", list: ["welcome", "games", "launchers"] }
};

const CSS = `
#page-home.active { flex-flow:row wrap; align-content:flex-start; }
#page-home > * { flex:0 0 100%; min-width:0; max-width:100%; }
#page-home > .hb-half { flex-basis:calc((100% - var(--pad)) / 2 - 0.5px); max-width:calc((100% - var(--pad)) / 2 - 0.5px); }
#page-home > .hb-block { margin-bottom:0; }
#home-launchers-mount, #home-games-mount, #home-sites-mount, #gw-home-today, #gw-home-week { display:flex; flex-direction:column; }
#page-home > .hb-block > .card { flex:1 0 auto; margin-bottom:0 !important; }
#page-home > .hb-off { display:none !important; }
#page-home > .hb-block:empty, #page-home > #gw-home-banner-host:empty { display:none; }
#home-widgets-row { display:none !important; }
#home-editor { order:1; border-color:rgba(var(--accent-rgb),0.55); }
#home-release-alerts { order:2; }
#gw-home-banner-host { order:3; }
.hb-list { display:flex; flex-direction:column; gap:5px; }
.hb-row { display:flex; align-items:center; gap:8px; padding:5px 8px; background:rgba(255,255,255,0.03); border:1px solid var(--line); border-radius:calc(var(--radius) * 0.72); }
.hb-row.off .hb-name { opacity:0.5; }
.hb-row.dragging { border-color:var(--accent); background:rgba(var(--accent-rgb),0.12); }
.hb-grip { cursor:grab; padding:2px 6px; color:var(--ink-muted); letter-spacing:-2px; user-select:none; touch-action:none; }
.hb-name { flex:1; min-width:0; font-size:12.5px; font-weight:600; }
@media (max-width: 780px) { #page-home > .hb-half { flex-basis:100%; max-width:100%; } }
`;

const $ = (id) => document.getElementById(id);
let editing = false;
let beforeEdit = "";
let dragId = "";

// ======================= SAVED LAYOUT =======================

function firstTimeBlock(id) {
  // Older versions had their own switches for these two.
  const wasOff = (id === "notes" && state.ui.showNotes === false) || (id === "gacha" && state.ui.showGacha === false);
  return { id: id, on: !wasOff, half: Boolean(BLOCKS[id].half) };
}

// Always returns every block once, even if the saved list is old or damaged.
function blocks() {
  const saved = Array.isArray(state.ui.homeBlocks) ? state.ui.homeBlocks : [];
  const list = [];
  saved.forEach((b) => {
    if (b && ALL.includes(b.id) && !list.some((x) => x.id === b.id)) {
      list.push({ id: b.id, on: b.on !== false || Boolean(BLOCKS[b.id].always), half: Boolean(b.half) });
    }
  });
  ALL.forEach((id) => { if (!list.some((x) => x.id === id)) list.push(firstTimeBlock(id)); });
  state.ui.homeBlocks = list;
  state.ui.showNotes = true;
  state.ui.showGacha = true;
  return list;
}

function presetBlocks(key) {
  const wanted = PRESETS[key].list.map((x) => ({ id: x.replace("/2", ""), on: true, half: x.endsWith("/2") }));
  const rest = ALL.filter((id) => !wanted.some((b) => b.id === id));
  return wanted.concat(rest.map((id) => ({ id: id, on: false, half: Boolean(BLOCKS[id].half) })));
}

// ======================= HOME PAGE =======================

function applyHome() {
  blocks().forEach((b, i) => {
    const el = $(BLOCKS[b.id].el);
    if (!el) return;
    el.classList.add("hb-block");
    el.classList.toggle("hb-off", !b.on);
    el.classList.toggle("hb-half", b.half);
    el.style.order = String(10 + i);
    if (b.id === "notes" || b.id === "gacha") el.style.display = "";
  });
}

function change(list) {
  state.ui.homeBlocks = list;
  saveState();
  applyHome();
  renderEditor();
}

function moveBlock(id, toIndex) {
  const list = blocks();
  const from = list.findIndex((b) => b.id === id);
  if (from < 0 || toIndex < 0 || toIndex >= list.length || from === toIndex) return;
  list.splice(toIndex, 0, list.splice(from, 1)[0]);
  change(list);
}

function editBlock(id, edit) {
  const list = blocks();
  const b = list.find((x) => x.id === id);
  if (b) { edit(b); change(list); }
}

// ======================= EDITOR =======================

function rowHtml(b, i, count) {
  const name = esc(BLOCKS[b.id].name);
  const btn = (act, text, title, off) =>
    `<button type="button" class="btn btn-sm" data-hb="${act}" data-id="${b.id}" title="${title}" ${off ? "disabled" : ""}>${text}</button>`;
  return `<div class="hb-row${b.on ? "" : " off"}${dragId === b.id ? " dragging" : ""}" data-id="${b.id}">` +
    `<span class="hb-grip" title="Drag to move">&#8942;&#8942;</span>` +
    `<span class="hb-name">${name}</span>` +
    btn("up", "&uarr;", "Move " + name + " up", i === 0) +
    btn("down", "&darr;", "Move " + name + " down", i === count - 1) +
    btn("size", b.half ? "Half" : "Full", "Change the width of " + name, false) +
    btn("toggle", b.on ? "Shown" : "Hidden", "Show or hide " + name, Boolean(BLOCKS[b.id].always)) +
    `</div>`;
}

function renderEditor() {
  let box = $("home-editor");
  if (!editing) { if (box) box.remove(); return; }
  if (!box) {
    box = document.createElement("div");
    box.id = "home-editor";
    box.className = "card";
    $("page-home").appendChild(box);
  }
  const list = blocks();
  const presets = Object.keys(PRESETS).map((k) =>
    `<button type="button" class="btn btn-sm" data-hb="preset" data-id="${k}">${PRESETS[k].name}</button>`
  ).join("");
  box.innerHTML =
    `<div class="sec-head"><div><span class="sec-title">Edit Home</span>` +
    `<div class="sec-sub">Drag a block or use the arrows. Two half blocks next to each other share a row.</div></div>` +
    `<div style="display:flex;gap:6px;flex-wrap:wrap;">${presets}` +
    `<button type="button" class="btn btn-sm" data-hb="undo">Undo Changes</button>` +
    `<button type="button" class="btn btn-accent btn-sm" data-hb="done">Done</button></div></div>` +
    `<div class="hb-list">${list.map((b, i) => rowHtml(b, i, list.length)).join("")}</div>`;
}

function openEditor() {
  if (state.activePage !== "home") goPage("home");
  if (!editing) beforeEdit = JSON.stringify(blocks());
  editing = true;
  renderEditor();
  $("page-home").scrollTop = 0;
}

function closeEditor() {
  editing = false;
  dragId = "";
  renderEditor();
}

const CLICK = {
  open: () => (editing ? closeEditor() : openEditor()),
  done: () => { closeEditor(); setStatus("Home saved."); },
  undo: () => { if (beforeEdit) change(JSON.parse(beforeEdit)); },
  preset: (id) => { if (PRESETS[id]) change(presetBlocks(id)); },
  up: (id) => moveBlock(id, blocks().findIndex((b) => b.id === id) - 1),
  down: (id) => moveBlock(id, blocks().findIndex((b) => b.id === id) + 1),
  size: (id) => editBlock(id, (b) => { b.half = !b.half; }),
  toggle: (id) => editBlock(id, (b) => { b.on = !b.on; })
};
document.addEventListener("click", (ev) => {
  const el = ev.target && ev.target.closest ? ev.target.closest("[data-hb]") : null;
  if (!el || !CLICK[el.dataset.hb]) return;
  const act = el.dataset.hb, id = el.dataset.id || "";
  CLICK[act](id);
  // The list was drawn again, so give the keyboard back to the same button.
  const again = document.querySelector(`#home-editor [data-hb="${act}"][data-id="${id}"]`);
  if (again) again.focus();
});

// Dragging uses plain pointer events, because file drops are handled elsewhere in the app.
document.addEventListener("pointerdown", (ev) => {
  const grip = ev.target && ev.target.closest ? ev.target.closest(".hb-grip") : null;
  if (!grip) return;
  ev.preventDefault();
  dragId = grip.closest(".hb-row").dataset.id;
  renderEditor();
});
document.addEventListener("pointermove", (ev) => {
  if (!dragId) return;
  const under = document.elementFromPoint(ev.clientX, ev.clientY);
  const row = under && under.closest ? under.closest(".hb-row") : null;
  if (row && row.dataset.id !== dragId) moveBlock(dragId, blocks().findIndex((b) => b.id === row.dataset.id));
});
["pointerup", "pointercancel"].forEach((type) => document.addEventListener(type, () => {
  if (!dragId) return;
  dragId = "";
  renderEditor();
}));

// ======================= START =======================

function boot() {
  const page = $("page-home");
  if (!page) return;
  const st = document.createElement("style");
  st.id = "zm-home-builder-css";
  st.textContent = CSS;
  document.head.appendChild(st);
  // Notes and the pity counter shared one row. Each is its own block now.
  ["widget-notes", "widget-gacha"].forEach((id) => { const el = $(id); if (el) page.appendChild(el); });
  applyHome();
  // Some blocks, such as Power Mode, are added a moment after the start.
  new MutationObserver(applyHome).observe(page, { childList: true });
}
ZM.on("applyUi", applyHome);
ZM.on("pageChange", (pid) => { if (pid !== "home" && editing) closeEditor(); });
ZM.on("cmdItems", () => [{ title: "Edit Home", tag: "Home", run: () => openEditor() }]);

if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot);
else boot();
})();