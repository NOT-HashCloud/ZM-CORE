(function () {
"use strict";
const q = new URLSearchParams(location.search);
// FIX #258: a break reminder has its own heading, and clicking it only closes it.
const isBreak = q.get("k") === "break";
if (isBreak) document.getElementById("tag").textContent = "ZM Core break reminder";
if (q.get("t")) document.getElementById("t").textContent = q.get("t");
if (q.get("s")) document.getElementById("s").textContent = q.get("s");
function act(openMain) {
  const t = window.__TAURI__, inv = t && (t.invoke || (t.tauri && t.tauri.invoke));
  if (inv) inv("dismiss_release_toast", { openMain: openMain }).catch(() => {});
}
document.getElementById("box").addEventListener("click", () => act(!isBreak));
document.getElementById("cls").addEventListener("click", (ev) => { ev.stopPropagation(); act(false); });
try {
  const ctx = new AudioContext(), o = ctx.createOscillator(), g = ctx.createGain();
  o.type = "sine";
  o.frequency.setValueAtTime(587.33, ctx.currentTime);
  o.frequency.setValueAtTime(880, ctx.currentTime + 0.09);
  g.gain.setValueAtTime(0.06, ctx.currentTime);
  g.gain.exponentialRampToValueAtTime(0.001, ctx.currentTime + 0.35);
  o.connect(g); g.connect(ctx.destination);
  o.start(); o.stop(ctx.currentTime + 0.36);
} catch (e) {}
})();