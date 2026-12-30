// ZM Core v3.0 -- fresh_boot.js
// FIX #142: never wipes anything. The old version cleared ALL data whenever its versioned
// flag name changed, so any update could erase every game, site and setting.
// "Fresh" now simply means: this profile has no saved state yet.
(function () {
  var MARKER = "zm_install_marker";               // unversioned on purpose -- never rename
  var LEGACY_MARKERS = ["zm_fresh_install_v3_7"];
  var STATE_KEY = "zm_core_v30_state";
  var fresh = false;
  try {
    var hasMarker = localStorage.getItem(MARKER) === "1" ||
      LEGACY_MARKERS.some(function (k) { return localStorage.getItem(k) === "1"; });
    var hasState = localStorage.getItem(STATE_KEY) !== null;
    fresh = !hasMarker && !hasState;
    localStorage.setItem(MARKER, "1");
  } catch (e) {
    fresh = false;
  }
  window.__ZM_IS_FRESH_FIRST_OPEN__ = fresh;
})();