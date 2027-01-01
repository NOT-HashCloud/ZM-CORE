use crate::security::{
  assert_trusted_window, is_blocked_hostname, is_public_global_ip, is_valid_btih_magnet,
  open_external_link_safe, validate_public_web_url,
};
use crate::{adshield, web_engine};
use serde::Serialize;
use std::ffi::c_void;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, Window, WindowBuilder, WindowEvent, WindowUrl};

const GWLP_HWNDPARENT: i32 = -8;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;

const HANDOFF_HOST: &str = "zmcore-download-handoff.invalid";

// FIX #218 (Choice 2-A): freeze Tauri globals inside external websites and intercept <a download>
// or binary/archive links so downloads hand off unelevated to the user's normal default browser.
const WEB_SANDBOX_INIT_JS: &str = r##"
(function(){
  try {
    ["__TAURI__", "__TAURI_IPC__", "__TAURI_METADATA__", "__TAURI_POST_MESSAGE__"].forEach(function(k){
      try {
        if (k in window) { delete window[k]; }
        Object.defineProperty(window, k, { value: undefined, writable: false, configurable: false });
      } catch (_e) {}
    });
  } catch (_e) {}

  var DL_RE = /\.(exe|msi|msix|appx|bat|cmd|ps1|vbs|scr|reg|dll|zip|rar|7z|iso|torrent|apk|jar|tar|gz|xz)(\?|#|$)/i;
  document.addEventListener("click", function(ev){
    var a = ev.target && ev.target.closest ? ev.target.closest("a[href]") : null;
    if (!a) return;
    var raw = String(a.getAttribute("href") || "").trim();
    if (!raw || raw.charCodeAt(0) === 35) return;
    var abs = a.href ? String(a.href) : raw;
    var isMag = /^magnet:\?xt=urn:btih:/i.test(abs);
    var isDlAttr = a.hasAttribute("download");
    var isDlExt = false;
    try {
      var u = new URL(abs, window.location.href);
      isDlExt = DL_RE.test(u.pathname || "");
    } catch (_e) {}
    if (isMag || isDlAttr || isDlExt) {
      ev.preventDefault();
      ev.stopPropagation();
      if (/^(https?:\/\/|magnet:\?xt=urn:btih:)/i.test(abs)) {
        window.location.href = "https://zmcore-download-handoff.invalid/?target=" + encodeURIComponent(abs);
      }
    }
  }, true);
})();
"##;

#[link(name = "user32")]
extern "system" {
  fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, new_long: isize) -> isize;
  fn SetWindowPos(hwnd: *mut c_void, after: *mut c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
  fn ShowWindow(hwnd: *mut c_void, n_cmd_show: i32) -> i32;
  fn GetForegroundWindow() -> *mut c_void;
}

// FIX #200: track each floated window's title, address, and optional Keep-on-Top state (default false)
#[derive(Serialize, Clone, Default)]
pub struct FloatingSiteInfo {
  pub label: String,
  pub title: String,
  pub url: String,
  pub always_on_top: bool,
  pub shield_on: bool,
  pub shield_site_off: bool,
  pub shield_blocked: u32,
}

#[derive(Default, Clone)]
pub struct WebDock {
  label: String,
  url: String,
  x: f64,
  y: f64,
  w: f64,
  h: f64,
  vp_w: f64,
  vp_h: f64,
  visible: bool,
  pinned_top: bool,
  creating: bool,
  generation: u64,
  floating: Vec<FloatingSiteInfo>,
}

#[derive(Default)]
pub struct WebState(pub Mutex<WebDock>);

#[derive(Serialize, serde::Deserialize, Clone, Copy)]
#[serde(default)]
pub struct WebPrefs {
  pub ad_block: bool,
  pub lite: bool,
  pub sleep: bool,
}

impl Default for WebPrefs {
  fn default() -> Self {
    Self { ad_block: false, lite: false, sleep: true }
  }
}

static SLEEP_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

// Read once, because every website window must start with the same browser options (Lite Mode).
static PREFS_AT_START: std::sync::OnceLock<WebPrefs> = std::sync::OnceLock::new();


fn web_prefs_path() -> PathBuf {
  crate::security::appdata_zmcore_dir().join("web_prefs.json")
}

fn read_web_prefs() -> WebPrefs {
  std::fs::read_to_string(web_prefs_path())
    .ok()
    .and_then(|raw| serde_json::from_str(&raw).ok())
    .unwrap_or_default()
}

fn prefs_at_start() -> WebPrefs {
  *PREFS_AT_START.get_or_init(read_web_prefs)
}

pub fn extra_browser_args() -> String {
  let p = prefs_at_start();
  let mut out = String::new();

  // FIX #275: cap at 4 (not 2) so HUD/OSD windows never evict or reload a Close-When-Leaving-Off website
  if p.lite {
    out.push_str(" --renderer-process-limit=4");
  }
  out
}

// Runs once when ZM Core starts.
pub fn start_web_features() {
  let p = prefs_at_start();
  SLEEP_ON.store(p.sleep, std::sync::atomic::Ordering::SeqCst);
  adshield::start(p.ad_block);
}

fn let_it_sleep(w: &tauri::Window) {
  if SLEEP_ON.load(std::sync::atomic::Ordering::SeqCst) {
    web_engine::sleep_when_hidden(w);
  }
}

fn reload_all_web_windows(app: &AppHandle) {
  for (lbl, w) in app.windows() {
    if lbl.starts_with("wv_site_") {
      let was_hidden = !w.is_visible().unwrap_or(true);
      web_engine::wake(&w);
      let _ = w.eval("window.location.reload()");
      if was_hidden {
        let_it_sleep(&w);
      }
    }
  }
}

// FIX #257/#307: what the Shield button shows for either the docked tab or a specific floated window.
#[tauri::command]
pub async fn web_shield(
  window: Window,
  app: AppHandle,
  toggle_site: bool,
  target_label: Option<String>,
) -> Result<adshield::ShieldStatus, String> {
  assert_trusted_window(&window)?;
  let req_lbl = target_label.unwrap_or_default().trim().to_string();
  let label = if req_lbl.starts_with("wv_site_") {
    req_lbl
  } else {
    with_dock(&app, |d| d.label.clone())
  };
  if toggle_site {
    adshield::toggle_site(&label)?;
    if let Some(w) = app.get_window(&label) {
      web_engine::wake(&w);
      let _ = w.eval("window.location.reload()");
    }
  }
  Ok(adshield::status(&label))
}

// FIX #299: export and restore web_prefs.json + live Shield state inside Full Backups
pub(crate) fn export_web_prefs_for_backup() -> WebPrefs {
  read_web_prefs()
}

pub(crate) fn restore_web_prefs_from_backup(next: WebPrefs) -> Result<(), String> {
  let before = read_web_prefs();
  let json = serde_json::to_string(&next).map_err(|e| e.to_string())?;
  std::fs::write(web_prefs_path(), json).map_err(|e| e.to_string())?;
  SLEEP_ON.store(next.sleep, std::sync::atomic::Ordering::SeqCst);
  if before.ad_block != next.ad_block {
    adshield::set_on(next.ad_block);
  }
  Ok(())
}

#[tauri::command]
pub async fn get_web_prefs(window: Window) -> Result<WebPrefs, String> {
  assert_trusted_window(&window)?;
  Ok(read_web_prefs())
}

// Returns true when ZM Core must restart before the change works.
#[tauri::command]
pub async fn set_web_prefs(window: Window, app: AppHandle, ad_block: bool, lite: bool, sleep: bool) -> Result<bool, String> {
  assert_trusted_window(&window)?;
  let before = read_web_prefs();
  let next = WebPrefs { ad_block, lite, sleep };
  let json = serde_json::to_string(&next).map_err(|e| e.to_string())?;
  std::fs::write(web_prefs_path(), json).map_err(|e| e.to_string())?;
  SLEEP_ON.store(sleep, std::sync::atomic::Ordering::SeqCst);
  if before.ad_block != ad_block {
    let app_cl = app.clone();
    adshield::set_on_and_then(ad_block, move || reload_all_web_windows(&app_cl));
  }
  Ok(prefs_at_start().lite != lite)
}

fn with_dock<R>(app: &AppHandle, f: impl FnOnce(&mut WebDock) -> R) -> R {
  let st = app.state::<WebState>();
  let mut guard = match st.0.lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  let out = f(&mut guard);
  drop(guard);
  out
}

fn docked_window(app: &AppHandle) -> Option<tauri::Window> {
  let label = with_dock(app, |d| d.label.clone());
  if label.is_empty() { None } else { app.get_window(&label) }
}

pub fn has_docked_site(app: &AppHandle) -> bool { docked_window(app).is_some() }

// FIX #210: used by quit_cleanly to wait until WebView2 windows close and flush cookies to disk
pub fn has_any_web_window(app: &AppHandle) -> bool {
  app.windows().keys().any(|k| k.starts_with("wv_site_"))
}

// FIX #210/#218: isolate external website cookies/storage in a dedicated subfolder separate from
// ZM Core's own main-window profile, while keeping logins persistent across restarts.
fn isolated_websites_data_dir(app: &AppHandle) -> Option<PathBuf> {
  let dir = app.path_resolver().app_local_data_dir()?.join("web_sites_profile");
  let _ = std::fs::create_dir_all(&dir);
  Some(dir)
}

// FIX #121/#218: accept only public http/https URLs (blocks file:, javascript:, localhost, and LAN IPs)
fn web_url(raw: &str) -> Result<url::Url, String> {
  validate_public_web_url(raw, true)
}

fn url_path_is_download(path: &str) -> bool {
  let low = path.trim().to_ascii_lowercase();
  const EXTS: &[&str] = &[
    ".exe", ".msi", ".msix", ".appx", ".bat", ".cmd", ".ps1", ".vbs", ".scr", ".reg", ".dll",
    ".zip", ".rar", ".7z", ".iso", ".torrent", ".apk", ".jar", ".tar", ".gz", ".xz",
  ];
  EXTS.iter().any(|ext| low.ends_with(ext))
}

fn handoff_to_default_browser_async(target: String) {
  std::thread::spawn(move || {
    let _ = open_external_link_safe(&target);
  });
}

// FIX #218: navigation & download firewall for every wv_site_* window
fn allow_webview_navigation(u: &url::Url) -> bool {
  if u.scheme() == "about" {
    return u.as_str() == "about:blank";
  }
  if u.scheme() == "magnet" {
    if is_valid_btih_magnet(u.as_str()) {
      handoff_to_default_browser_async(u.as_str().to_string());
    }
    return false;
  }
  if !matches!(u.scheme(), "https" | "http") {
    return false;
  }
  let Some(host) = u.host_str() else {
    return false;
  };
  if host.eq_ignore_ascii_case(HANDOFF_HOST) {
    for (k, v) in u.query_pairs() {
      if k == "target" {
        handoff_to_default_browser_async(v.into_owned());
        break;
      }
    }
    return false;
  }
  if is_blocked_hostname(host) {
    return false;
  }
  let stripped = host.trim_start_matches('[').trim_end_matches(']');
  if let Ok(ip) = stripped.parse::<IpAddr>() {
    if !is_public_global_ip(ip) {
      return false;
    }
  }
  if url_path_is_download(u.path()) {
    handoff_to_default_browser_async(u.as_str().to_string());
    return false;
  }
  true
}

// FIX #8/#301: kept as a harmless no-op for older callers, restricted to trusted windows
#[tauri::command]
pub async fn trim_webview_memory(window: Window) -> Result<u32, String> {
  assert_trusted_window(&window)?;
  Ok(0)
}

fn bind_owner(app: &AppHandle, wv: &tauri::Window, attach: bool) {
  let Ok(wh) = wv.hwnd() else { return; };
  let owner = if attach {
    match app.get_window("main").and_then(|m| m.hwnd().ok()) {
      Some(h) => h.0 as isize,
      None => return,
    }
  } else {
    0
  };
  unsafe { SetWindowLongPtrW(wh.0 as *mut c_void, GWLP_HWNDPARENT, owner); }
}

// FIX #209: checks if ZM Core (main or its docked webview) is currently the active foreground window
fn is_zm_or_dock_foreground(main_w: &tauri::Window, wv: &tauri::Window) -> bool {
  let fg = unsafe { GetForegroundWindow() } as isize;
  if fg == 0 { return false; }
  let main_h = main_w.hwnd().map(|h| h.0 as isize).unwrap_or(-1);
  let wv_h = wv.hwnd().map(|h| h.0 as isize).unwrap_or(-2);
  fg == main_h || fg == wv_h
}

// FIX #124/#125/#209/#302: position & show docked website via SW_SHOWNOACTIVATE without stealing focus,
// and force-wake/show on explicit tray restore, main focus, or Websites tab re-entry.
fn reposition_docked(app: &AppHandle, force_show: bool) {
  let dock = with_dock(app, |d| d.clone());
  if !dock.visible || dock.label.is_empty() { return; }
  let (Some(main_w), Some(wv)) = (app.get_window("main"), app.get_window(&dock.label)) else { return; };
  let Ok(hwnd) = wv.hwnd() else { return; };
  if main_w.is_minimized().unwrap_or(false) || !main_w.is_visible().unwrap_or(true) {
    let_it_sleep(&wv);
    unsafe { ShowWindow(hwnd.0 as *mut c_void, SW_HIDE); }
    return;
  }
  // FIX #275: map CSS viewport coordinates directly against physical Win32 client inner_size for pixel-exact zoom/DPI alignment
  if let (Ok(pos), Ok(inner_sz), Ok(scale)) = (main_w.inner_position(), main_w.inner_size(), main_w.scale_factor()) {
    let sx = if dock.vp_w > 40.0 && inner_sz.width > 40 { (inner_sz.width as f64) / dock.vp_w } else { scale };
    let sy = if dock.vp_h > 40.0 && inner_sz.height > 40 { (inner_sz.height as f64) / dock.vp_h } else { scale };
    let x = pos.x + (dock.x * sx).round() as i32;
    let y = pos.y + (dock.y * sy).round() as i32;
    let w = ((dock.w * sx).round() as i32).max(40);
    let h = ((dock.h * sy).round() as i32).max(40);
    unsafe {
      SetWindowPos(hwnd.0 as *mut c_void, std::ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let can_show = force_show || dock.pinned_top || is_zm_or_dock_foreground(&main_w, &wv);
    let win_hidden = !wv.is_visible().unwrap_or(false);
    if can_show && (win_hidden || force_show) {
      web_engine::wake(&wv);
      if win_hidden {
        unsafe { ShowWindow(hwnd.0 as *mut c_void, SW_SHOWNOACTIVATE); }
      }
    }
  }
}

pub fn reposition_active(app: &AppHandle) {
  reposition_docked(app, false);
}

pub fn on_main_focused(app: &AppHandle) {
  reposition_docked(app, true);
}

pub fn hide_docked_temporarily(app: &AppHandle) {
  if let Some(w) = docked_window(app) {
    let_it_sleep(&w);
    // Lite Mode: a hidden website does not keep playing video.
    if prefs_at_start().lite {
      let _ = w.eval("document.querySelectorAll('video').forEach(function(v){v.pause();});");
    }
    if let Ok(hwnd) = w.hwnd() {
      unsafe { ShowWindow(hwnd.0 as *mut c_void, SW_HIDE); }
    } else {
      let _ = w.hide();
    }
  }
}

// Closes the docked site. Floating sites stay open.
pub fn sleep_tabs_internal(app: &AppHandle, keep_active: bool) -> u32 {
  if keep_active { return 0; }
  let window = docked_window(app);
  with_dock(app, |d| {
    d.visible = false;
    d.url.clear();
    d.label.clear();
  });
  match window {
    Some(w) => {
      let _ = w.close();
      1
    }
    None => 0,
  }
}

pub fn close_docked(app: &AppHandle) {
  let _ = sleep_tabs_internal(app, false);
}

pub fn close_all(app: &AppHandle) {
  close_docked(app);
  for item in with_dock(app, |d| std::mem::take(&mut d.floating)) {
    if let Some(w) = app.get_window(&item.label) { let _ = w.close(); }
  }
}

pub fn set_pinned(app: &AppHandle, pinned: bool) {
  with_dock(app, |d| d.pinned_top = pinned);
  if let Some(wv) = docked_window(app) {
    let _ = wv.set_always_on_top(pinned);
  }
}

// FIX #122: the interface is told which floating window was closed
fn on_destroyed(app: &AppHandle, label: &str) {
  adshield::page_closed(label);
  web_engine::clear_ticket(label);
  let was_floating = with_dock(app, |d| {
    let before = d.floating.len();
    d.floating.retain(|f| f.label != label);
    if d.label == label {
      d.label.clear();
      d.url.clear();
      d.visible = false;
    }
    d.floating.len() != before
  });
  if was_floating {
    if let (Some(main_w), Ok(js)) = (app.get_window("main"), serde_json::to_string(label)) {
      let _ = main_w.eval(&format!("if(window.onWebWindowClosed)window.onWebWindowClosed({});", js));
    }
  }
}

fn go_to(wv: &tauri::Window, url: &str, keep_history: bool) {
  if let Ok(js) = serde_json::to_string(url) {
    let _ = if keep_history {
      wv.eval(&format!("window.location.href = {};", js))
    } else {
      wv.eval(&format!("window.location.replace({});", js))
    };
  }
}

#[tauri::command]
pub async fn open_or_sync_web(
  window: Window,
  app: AppHandle,
  site_id: String,
  url: String,
  x: f64,
  y: f64,
  w: f64,
  h: f64,
  vp_w: Option<f64>,
  vp_h: Option<f64>,
  visible: bool,
) -> Result<(), String> {
  assert_trusted_window(&window)?;
  let _ = site_id;
  if !visible {
    with_dock(&app, |d| d.visible = false);
    hide_docked_temporarily(&app);
    return Ok(());
  }
  let target = web_url(&url)?;
  if url_path_is_download(target.path()) {
    handoff_to_default_browser_async(target.to_string());
    return Err("Downloads open in your normal Windows browser for safety.".into());
  }
  let target_text = target.to_string();

  let existing = docked_window(&app);
  let exists = existing.is_some();
  let (create, navigate, generation, pinned) = with_dock(&app, |d| {
    let url_changed = d.url != target_text;
    d.url = target_text.clone();
    d.x = x;
    d.y = y;
    d.w = w;
    d.h = h;
    d.vp_w = vp_w.unwrap_or(0.0);
    d.vp_h = vp_h.unwrap_or(0.0);
    d.visible = true;
    let create = !exists && !d.creating;
    if create {
      d.creating = true;
      d.generation += 1;
    }
    (create, exists && url_changed, d.generation, d.pinned_top)
  });

  if create {
    let label = format!("wv_site_{}", generation);
    let page_label = label.clone();
    let blank = url::Url::parse("about:blank").map_err(|e| e.to_string())?;
    let mut builder = WindowBuilder::new(&app, &label, WindowUrl::External(blank))
      .title("ZM Core Website")
      .decorations(false)
      .resizable(false)
      .skip_taskbar(true)
      .focused(false)
      .visible(false)
      .disable_file_drop_handler()
      .initialization_script(WEB_SANDBOX_INIT_JS)
      .on_navigation(move |u| {
        let ok = allow_webview_navigation(&u);
        if ok {
          adshield::page_opened(&page_label, &u);
        }
        ok
      });

    // FIX #210/#218: isolated persistent profile for Websites tab
    if let Some(data_dir) = isolated_websites_data_dir(&app) {
      builder = builder.data_directory(data_dir);
    }

    let wv = match builder.build() {
      Ok(w) => w,
      Err(e) => {
        with_dock(&app, |d| d.creating = false);
        return Err(e.to_string());
      }
    };
    let handle = app.clone();
    let own_label = label.clone();
    wv.on_window_event(move |event| {
      if let WindowEvent::Destroyed = event { on_destroyed(&handle, &own_label); }
    });
    let latest = with_dock(&app, |d| {
      d.creating = false;
      if !d.url.is_empty() { d.label = label.clone(); }
      d.url.clone()
    });
    if latest.is_empty() {
      let _ = wv.close();
      return Ok(());
    }
    bind_owner(&app, &wv, true);
    if pinned { let _ = wv.set_always_on_top(true); }
    web_engine::attach_shield_and_open(&wv, latest);
  } else if let (Some(wv), true) = (existing, navigate) {
    web_engine::wake(&wv);
    go_to(&wv, &target_text, false);
  }

  reposition_docked(&app, true);
  Ok(())
}

#[tauri::command]
pub async fn hide_web(window: Window, app: AppHandle) -> Result<(), String> {
  assert_trusted_window(&window)?;
  with_dock(&app, |d| d.visible = false);
  hide_docked_temporarily(&app);
  Ok(())
}

#[tauri::command]
pub async fn sleep_web(window: Window, app: AppHandle, keep_active: bool) -> Result<u32, String> {
  assert_trusted_window(&window)?;
  Ok(sleep_tabs_internal(&app, keep_active))
}

fn undock_current(app: &AppHandle, start_on_top: bool) -> Result<String, String> {
  let wv = docked_window(app).ok_or("No website is open.")?;
  let (label, url) = with_dock(app, |d| {
    let label = std::mem::take(&mut d.label);
    d.visible = false;
    (label, std::mem::take(&mut d.url))
  });
  let base_title = url::Url::parse(&url)
    .ok()
    .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| "ZM Core Website".into());
  let win_title = if start_on_top {
    format!("{} (Pinned on Top)", base_title)
  } else {
    base_title.clone()
  };
  let _ = wv.set_title(&win_title);
  bind_owner(app, &wv, false);
  let _ = wv.set_resizable(true);
  let _ = wv.set_decorations(true);
  let _ = wv.set_skip_taskbar(false);
  let _ = wv.set_always_on_top(start_on_top);
  web_engine::wake(&wv);
  let _ = wv.show();
  let _ = wv.set_focus();

  with_dock(app, |d| {
    d.floating.retain(|f| f.label != label);
    d.floating.push(FloatingSiteInfo {
      label: label.clone(),
      title: base_title,
      url,
      always_on_top: start_on_top,
      ..Default::default()
    });
  });
  Ok(label)
}

impl WebDock {
  // FIX #313: promote a live floating window back into the docked slot without destroying it.
  fn promote_floating_to_docked(
    &mut self,
    target_label: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    vp_w: f64,
    vp_h: f64,
  ) -> Option<(FloatingSiteInfo, Option<String>, bool)> {
    let idx = self.floating.iter().position(|f| f.label == target_label)?;
    let info = self.floating.remove(idx);
    let displaced = if !self.label.is_empty() && self.label != target_label {
      Some(std::mem::take(&mut self.label))
    } else {
      None
    };
    self.label = info.label.clone();
    self.url = info.url.clone();
    if w >= 20.0 && h >= 20.0 {
      self.x = x;
      self.y = y;
      self.w = w;
      self.h = h;
      self.vp_w = vp_w;
      self.vp_h = vp_h;
    }
    self.visible = true;
    Some((info, displaced, self.pinned_top))
  }
}

// FIX #313: re-attach a floating website HWND into ZM Core without closing or reloading its page.
#[tauri::command]
pub async fn redock_web(
  window: Window,
  app: AppHandle,
  label: String,
  x: f64,
  y: f64,
  w: f64,
  h: f64,
  vp_w: Option<f64>,
  vp_h: Option<f64>,
) -> Result<String, String> {
  assert_trusted_window(&window)?;
  let target_label = if label.trim().is_empty() {
    with_dock(&app, |d| d.floating.last().map(|f| f.label.clone()).unwrap_or_default())
  } else {
    label.trim().to_string()
  };
  if target_label.is_empty() {
    return Err("No floating website window is open.".into());
  }
  let Some(wv) = app.get_window(&target_label) else {
    with_dock(&app, |d| d.floating.retain(|f| f.label != target_label));
    return Err("That floating window is no longer open.".into());
  };
  let Some((info, displaced_label, pinned_top)) = with_dock(&app, |d| {
    d.promote_floating_to_docked(&target_label, x, y, w, h, vp_w.unwrap_or(0.0), vp_h.unwrap_or(0.0))
  }) else {
    return Err("That window is no longer floating.".into());
  };
  if let Some(old_lbl) = displaced_label {
    if let Some(old_w) = app.get_window(&old_lbl) {
      let _ = old_w.close();
    }
  }

  let _ = wv.unminimize();
  let _ = wv.unmaximize();
  if let Ok(hwnd) = wv.hwnd() {
    unsafe { ShowWindow(hwnd.0 as *mut c_void, SW_HIDE); }
  }
  let _ = wv.set_decorations(false);
  let _ = wv.set_resizable(false);
  let _ = wv.set_skip_taskbar(true);
  let _ = wv.set_title("ZM Core Website");
  let _ = wv.set_always_on_top(pinned_top);
  bind_owner(&app, &wv, true);

  if let (Some(main_w), Ok(hwnd)) = (app.get_window("main"), wv.hwnd()) {
    let dock = with_dock(&app, |d| d.clone());
    if let (Ok(pos), Ok(inner_sz), Ok(scale)) = (main_w.inner_position(), main_w.inner_size(), main_w.scale_factor()) {
      let sx = if dock.vp_w > 40.0 && inner_sz.width > 40 { (inner_sz.width as f64) / dock.vp_w } else { scale };
      let sy = if dock.vp_h > 40.0 && inner_sz.height > 40 { (inner_sz.height as f64) / dock.vp_h } else { scale };
      let px = pos.x + (dock.x * sx).round() as i32;
      let py = pos.y + (dock.y * sy).round() as i32;
      let pw = ((dock.w * sx).round() as i32).max(40);
      let ph = ((dock.h * sy).round() as i32).max(40);
      unsafe {
        SetWindowPos(
          hwnd.0 as *mut c_void,
          std::ptr::null_mut(),
          px,
          py,
          pw,
          ph,
          SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
      }
    }
    web_engine::wake(&wv);
    if !main_w.is_minimized().unwrap_or(false) && main_w.is_visible().unwrap_or(true) {
      unsafe { ShowWindow(hwnd.0 as *mut c_void, SW_SHOWNOACTIVATE); }
    }
  }
  Ok(info.url)
}

fn apply_float_top_state(app: &AppHandle, label: &str, force: Option<bool>) -> Result<String, String> {
  let target_label = if label.trim().is_empty() {
    with_dock(app, |d| d.floating.last().map(|f| f.label.clone()).unwrap_or_default())
  } else {
    label.trim().to_string()
  };
  if target_label.is_empty() {
    return Err("No floating website window is open.".into());
  }
  let wv = app.get_window(&target_label).ok_or("That floating window is no longer open.")?;
  let (next_top, base_title) = with_dock(app, |d| {
    if let Some(info) = d.floating.iter_mut().find(|f| f.label == target_label) {
      let next = force.unwrap_or(!info.always_on_top);
      info.always_on_top = next;
      (next, info.title.clone())
    } else {
      let next = force.unwrap_or(false);
      (next, "ZM Core Website".to_string())
    }
  });
  wv.set_always_on_top(next_top).map_err(|e| e.to_string())?;
  let win_title = if next_top {
    format!("{} (Pinned on Top)", base_title)
  } else {
    base_title
  };
  let _ = wv.set_title(&win_title);
  Ok(if next_top { "1".into() } else { "0".into() })
}

#[tauri::command]
pub async fn web_nav(
  window: Window,
  app: AppHandle,
  nav_action: String,
  target_url: String,
) -> Result<String, String> {
  assert_trusted_window(&window)?;
  if nav_action == "undock" {
    let want_top = target_url.trim().eq_ignore_ascii_case("pin");
    return undock_current(&app, want_top);
  }
  if nav_action == "list_floats" {
    let mut alive = with_dock(&app, |d| {
      d.floating.retain(|f| app.get_window(&f.label).is_some());
      d.floating.clone()
    });
    for f in &mut alive {
      let st = adshield::status(&f.label);
      f.shield_on = st.on && !st.site.is_empty();
      f.shield_site_off = st.site_off;
      f.shield_blocked = st.blocked;
    }
    return serde_json::to_string(&alive).map_err(|e| e.to_string());
  }
  if nav_action == "toggle_float_top" {
    return apply_float_top_state(&app, &target_url, None);
  }
  if nav_action == "set_float_top" {
    let (lbl, flag) = target_url.split_once('|').unwrap_or((&target_url, "0"));
    let want = flag == "1" || flag.eq_ignore_ascii_case("true");
    return apply_float_top_state(&app, lbl, Some(want));
  }
  if nav_action == "focus_float" {
    if let Some(w) = app.get_window(target_url.trim()) {
      let _ = w.unminimize();
      let _ = w.show();
      let _ = w.set_focus();
      return Ok("1".into());
    }
    return Err("That floating window is no longer open.".into());
  }
  if nav_action == "close_float" {
    let saved_url = with_dock(&app, |d| {
      d.floating.iter().find(|f| f.label == target_url).map(|f| f.url.clone()).unwrap_or_default()
    });
    if !saved_url.is_empty() || with_dock(&app, |d| d.floating.iter().any(|f| f.label == target_url)) {
      if let Some(w) = app.get_window(&target_url) { let _ = w.close(); }
    }
    return Ok(saved_url);
  }
  let wv = docked_window(&app).ok_or("No website is open in this tab.")?;
  match nav_action.as_str() {
    "back" => { let _ = wv.eval("window.history.back()"); }
    "forward" => { let _ = wv.eval("window.history.forward()"); }
    "reload" => { let _ = wv.eval("window.location.reload()"); }
    "navigate" => {
      let target = web_url(&target_url)?;
      if url_path_is_download(target.path()) {
        handoff_to_default_browser_async(target.to_string());
        return Ok(String::new());
      }
      let target_str = target.to_string();
      with_dock(&app, |d| d.url = target_str.clone());
      go_to(&wv, &target_str, true);
    }
    _ => return Err("Unknown website action.".into()),
  }
  Ok(String::new())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn websites_cannot_reach_this_pc() {
    let allowed = |address: &str| allow_webview_navigation(&url::Url::parse(address).unwrap());
    assert!(allowed("https://example.com/"));
    assert!(allowed("about:blank"));
    for bad in ["http://localhost/", "https://192.168.1.1/", "file:///C:/Windows/win.ini"] {
      assert!(!allowed(bad), "allowed: {}", bad);
    }
    assert!(url_path_is_download("/files/Setup.EXE"));
    assert!(!url_path_is_download("/news/setup"));
  }

  #[test]
  fn old_website_settings_get_the_new_sleep_switch() {
    let old: WebPrefs = serde_json::from_str(r#"{"ad_block":true}"#).unwrap();
    assert!(old.ad_block && old.sleep && !old.lite);
  }

  #[test]
  fn redocking_a_floating_window_keeps_its_label_and_url() {
    let mut dock = WebDock {
      label: "wv_site_2".into(),
      url: "https://old.example/".into(),
      visible: true,
      pinned_top: true,
      floating: vec![FloatingSiteInfo {
        label: "wv_site_1".into(),
        title: "u.gg".into(),
        url: "https://u.gg/lol/tier-list".into(),
        always_on_top: false,
        ..Default::default()
      }],
      ..Default::default()
    };
    assert!(dock.promote_floating_to_docked("wv_site_missing", 0.0, 0.0, 500.0, 400.0, 1080.0, 700.0).is_none());
    let (info, displaced, pinned) = dock
      .promote_floating_to_docked("wv_site_1", 10.0, 80.0, 900.0, 600.0, 1080.0, 700.0)
      .expect("floating window should promote cleanly");
    assert_eq!(info.label, "wv_site_1");
    assert_eq!(info.url, "https://u.gg/lol/tier-list");
    assert_eq!(displaced.as_deref(), Some("wv_site_2"));
    assert!(pinned);
    assert!(dock.floating.is_empty());
    assert_eq!(dock.label, "wv_site_1");
    assert_eq!(dock.url, "https://u.gg/lol/tier-list");
    assert!(dock.visible);
    assert_eq!(dock.w, 900.0);
  }
}
