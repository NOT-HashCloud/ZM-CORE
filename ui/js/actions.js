// ZM Core v3.0 -- actions.js
// FIX #150: the HUD and Clips tabs describe each button as data-onclick="name(arguments)".
// Only the functions listed here can run, and only with plain values.
(function () {
"use strict";
const ALLOWED = new Set([
  "setHudOpt", "switchHudStudioTab", "applyNvidiaFloatingNumbers", "applyNvidiaReferenceStrip", "toggleHudBool",
  "setHudBgColor", "setHudTextColor", "setHudAccentColor", "onOverlayRadiusSlide", "onOverlayOpacitySlide",
  "commitOverlayConfig", "applyCustomHotkeys", "loadHudProfile", "saveCurrentToHudProfile", "toggleHudMetric",
  "setHudGroupAll", "setOutplayedGameMode", "toggleOutplayedEvent", "setupCs2GsiNow", "removeOutplayedRule",
  "testFireOutplayedEvent", "toggleHudUnlockDrag", "togglePerfOverlayUi", "runFreeUpResources", "pollPerfOnce",
  "scanPcForOutplayedGames", "manualCaptureClipNow", "updateClipsSettings", "quickAddGameToOutplayed",
  "resetDefaultClipsFolder", "chooseCustomClipsFolder", "openClipsFolderExplorer", "refreshSavedClipsGallery",
  "closeClipPlayer", "playSavedClipInApp", "revealSavedClip"
]);
function readArgs(src, el, ev) {
  const args = [];
  let rest = src.trim();
  while (rest) {
    const m = /^(?:'([^']*)'|(-?\d+(?:\.\d+)?)|(true|false)|(this\.value)|(event))\s*(?:,\s*|$)/.exec(rest);
    if (!m) return null;
    if (m[1] !== undefined) args.push(m[1]);
    else if (m[2] !== undefined) args.push(Number(m[2]));
    else if (m[3] !== undefined) args.push(m[3] === "true");
    else if (m[4]) args.push(el.value);
    else args.push(ev);
    rest = rest.slice(m[0].length);
  }
  return args;
}
function run(type, ev) {
  const attr = "data-on" + type;
  const el = ev.target && ev.target.closest ? ev.target.closest("[" + attr + "]") : null;
  if (!el) return;
  const m = /^([A-Za-z]\w*)\((.*)\)$/.exec(String(el.getAttribute(attr)).trim());
  const args = m && ALLOWED.has(m[1]) && typeof window[m[1]] === "function" ? readArgs(m[2], el, ev) : null;
  if (!args) { console.warn("[ZM Action] ignored:", el.getAttribute(attr)); return; }
  window[m[1]](...args);
}
["click", "change", "input", "submit"].forEach((type) => document.addEventListener(type, (ev) => run(type, ev)));
document.addEventListener("click", (ev) => {
  if (ev.target && ev.target.dataset && ev.target.dataset.backdrop === "closeClipPlayer") window.closeClipPlayer();
});
// Closing the player with Esc also stops the sound
ZM.on("modalClose", (id) => {
  const v = id === "clip-player-modal" ? document.getElementById("clip-video-el") : null;
  if (v && !v.paused) v.pause();
});
})();