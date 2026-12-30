// ZM Core v3.0 -- Native Rust/Tauri IPC Bridge
// FIX #148: adds rustTry() which returns { ok, value, error } so callers can show real Rust errors.
(function () {
  function getInvoke() {
    const t = window.__TAURI__;
    if (!t) return null;
    if (typeof t.invoke === "function") return t.invoke.bind(t);
    if (t.tauri && typeof t.tauri.invoke === "function") return t.tauri.invoke.bind(t.tauri);
    if (t.core && typeof t.core.invoke === "function") return t.core.invoke.bind(t.core);
    return null;
  }
  function rawIpc(commandName, args) {
    if (typeof window.__TAURI_IPC__ !== "function") return null;
    return new Promise((res, rej) => {
      const cb = "_" + Math.random().toString(36).slice(2) + Date.now();
      const eb = cb + "e";
      window[cb] = (v) => { delete window[cb]; delete window[eb]; res(v); };
      window[eb] = (e) => { delete window[cb]; delete window[eb]; rej(e); };
      window.__TAURI_IPC__({ ...(args || {}), cmd: commandName, callback: cb, error: eb });
    });
  }
  function cleanArgs(args) {
    const safeArgs = { ...(args || {}) };
    delete safeArgs.cmd;
    delete safeArgs.callback;
    delete safeArgs.error;
    return safeArgs;
  }
  async function invokeRaw(commandName, args) {
    const fn = getInvoke();
    if (fn) return await fn(commandName, cleanArgs(args));
    const p = rawIpc(commandName, cleanArgs(args));
    if (!p) throw new Error("Rust engine not available");
    return await p;
  }

  window.isRustEngine = () => Boolean(getInvoke() || typeof window.__TAURI_IPC__ === "function");

  // Legacy helper: returns null on any error (kept so existing modules behave the same).
  window.rustCall = async (commandName, args = {}) => {
    try {
      return await invokeRaw(commandName, args);
    } catch (e) {
      console.warn("[ZM Bridge]", commandName, e);
      return null;
    }
  };

  // FIX #148: error-aware helper for new code.
  window.rustTry = async (commandName, args = {}) => {
    try {
      return { ok: true, value: await invokeRaw(commandName, args), error: "" };
    } catch (e) {
      const msg = (e && e.message) ? e.message : String(e || "Unknown error");
      console.warn("[ZM Bridge]", commandName, msg);
      return { ok: false, value: null, error: msg };
    }
  };

  window.rustWin = async (action) => {
    if (!window.isRustEngine()) return;
    const ok = await window.rustCall("win_control", { action });
    if (ok === true) return;
    const aw = window.__TAURI__ && window.__TAURI__.window && window.__TAURI__.window.appWindow;
    if (!aw) return;
    try {
      if (action === "min") await aw.minimize();
      else if (action === "max") await aw.toggleMaximize();
      else if (action === "close" || action === "tray") await aw.hide();
    } catch (e) {}
  };

  let lastDownTs = 0, lastX = 0, lastY = 0;
  window.rustDrag = (ev) => {
    if (ev) {
      if (ev.button !== 0) return;
      ev.preventDefault();
      const now = Date.now();
      if (now - lastDownTs < 280 && Math.abs(ev.screenX - lastX) < 8 && Math.abs(ev.screenY - lastY) < 8) {
        lastDownTs = 0;
        window.rustWin("max");
        return;
      }
      lastDownTs = now;
      lastX = ev.screenX;
      lastY = ev.screenY;
    }
    if (!window.isRustEngine()) return;
    window.rustCall("drag_window");
  };
})();
