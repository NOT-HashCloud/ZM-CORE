var hideTimer = null;
window.showOsdPayload = function (p) {
  if (!p || !p.label) return;
  var card = document.getElementById("osd-card");
  var color = /^#[0-9a-fA-F]{6}$/.test(String(p.color || "")) ? p.color : "#3b82f6";
  document.documentElement.style.setProperty("--lamp", color);
  document.getElementById("o-sw").textContent = p.software || "Power mode";
  document.getElementById("o-mode").textContent = p.label;
  document.getElementById("o-sub").textContent = p.note || "";
  card.classList.add("show");
  if (hideTimer) clearTimeout(hideTimer);
  hideTimer = setTimeout(function () { card.classList.remove("show"); }, 1850);
};
// Rust sets __OSD_PAYLOAD__ before this page loads.
requestAnimationFrame(function () { window.showOsdPayload(window.__OSD_PAYLOAD__); });
