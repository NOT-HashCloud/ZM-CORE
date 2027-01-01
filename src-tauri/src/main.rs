#![cfg_attr(all(not(debug_assertions), not(test)), windows_subsystem = "windows")]
mod adshield;
mod autoclip;
mod custom_ui;
mod etw_fps;
mod game_watcher;
mod games;
mod guide_ai;
mod hw_sensors;
mod mp4_trim;
mod notify;
mod oem_pizza;
mod perf_clips;
mod ping;
mod repack_watch;
mod screenshot;
mod security;
mod support_report;
mod vault_io;
mod web_engine;
mod webdock;
mod win_utils;

use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{
  AppHandle, CustomMenuItem, GlobalShortcutManager, LogicalSize, Manager, Size, State,
  SystemTray, SystemTrayEvent, SystemTrayMenu, SystemTrayMenuItem, Window, WindowEvent,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const WM_NCLBUTTONDOWN: u32 = 0x00A1;
const HTCAPTION: usize = 2;
const ERROR_ALREADY_EXISTS: u32 = 183;
const SW_RESTORE: i32 = 9;
const AUTOSTART_TASK_NAME: &str = "ZM Core";

static SINGLE_INSTANCE_MUTEX: OnceLock<usize> = OnceLock::new();
static QUITTING_NOW: AtomicBool = AtomicBool::new(false);

#[link(name = "kernel32")]
extern "system" {
  fn CreateMutexW(lp_mutex_attributes: *mut c_void, b_initial_owner: i32, lp_name: *const u16) -> *mut c_void;
  fn GetLastError() -> u32;
}

#[link(name = "user32")]
extern "system" {
  fn ReleaseCapture() -> i32;
  fn PostMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
  fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> *mut c_void;
  fn ShowWindow(hwnd: *mut c_void, n_cmd_show: i32) -> i32;
  fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
  fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

pub struct AppConfigState {
  pub close_to_tray: Mutex<bool>,
  pub web_auto_hibernate: Mutex<bool>,
  pub pinned_top: Mutex<bool>,
  pub mini_mode: Mutex<bool>,
  pub main_hotkey: Mutex<String>,
  pub side_panel_hotkey: Mutex<String>,
  pub recording_hotkeys: AtomicBool,
}

fn read_close_to_tray(app: &AppHandle) -> bool {
  let st = app.state::<AppConfigState>();
  let res = match st.close_to_tray.lock() {
    Ok(g) => *g,
    Err(_) => true,
  };
  res
}

fn read_web_auto_hibernate(app: &AppHandle) -> bool {
  let st = app.state::<AppConfigState>();
  let res = match st.web_auto_hibernate.lock() {
    Ok(g) => *g,
    Err(_) => true,
  };
  res
}

fn restore_main(app: &AppHandle) {
  if let Some(w) = app.get_window("main") {
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
    let _ = w.eval("if(window.__zmOnNativeFocus)window.__zmOnNativeFocus(true);");
  }
  webdock::on_main_focused(app);
}

// FIX #8/#210/#225/#229: respect "Close When Leaving" (web_auto_hibernate) on Alt+Shift+Z / Hide-to-Tray.
// When Close When Leaving is Off, hide the docked website HWND via SW_HIDE without destroying it so
// reopening ZM Core restores the exact scroll position, sub-page, and session with ZERO reload.
fn hide_to_tray(app: &AppHandle) {
  if read_web_auto_hibernate(app) {
    webdock::close_docked(app);
    if let Some(w) = app.get_window("main") {
      let _ = w.eval("if(window.onDockedWebClosedByTray)window.onDockedWebClosedByTray();");
    }
  } else {
    webdock::hide_docked_temporarily(app);
  }
  if let Some(w) = app.get_window("main") {
    let _ = w.eval("if(window.__zmOnNativeFocus)window.__zmOnNativeFocus(false);");
    let _ = w.hide();
  }
}

// FIX #7/#210: close webviews first and wait briefly for WebView2 to flush cookies/LocalStorage
fn quit_cleanly(app: &AppHandle) {
  if QUITTING_NOW.swap(true, Ordering::SeqCst) {
    return;
  }
  let had_web = webdock::has_any_web_window(app);
  webdock::close_all(app);
  notify::close_all_toasts(app);
  if let Some(ow) = app.get_window("zm_overlay") {
    let _ = ow.close();
  }
  if let Some(mw) = app.get_window("zm_mode_osd") {
    let _ = mw.close();
  }
  if let Some(main_w) = app.get_window("main") {
    let _ = main_w.hide();
  }

  let handle = app.clone();
  std::thread::spawn(move || {
    if had_web {
      let start = Instant::now();
      while webdock::has_any_web_window(&handle) && start.elapsed() < Duration::from_millis(600) {
        std::thread::sleep(Duration::from_millis(30));
      }
      std::thread::sleep(Duration::from_millis(250));
    } else {
      std::thread::sleep(Duration::from_millis(120));
    }
    handle.exit(0);
  });
}

#[tauri::command]
fn drag_window(window: Window, app: AppHandle) -> Result<bool, String> {
  security::assert_trusted_window(&window)?;
  if let Some(w) = app.get_window("main") {
    if let Ok(hwnd) = w.hwnd() {
      unsafe {
        ReleaseCapture();
        PostMessageW(hwnd.0 as *mut c_void, WM_NCLBUTTONDOWN, HTCAPTION, 0);
      }
      return Ok(true);
    }
    let _ = w.start_dragging();
    return Ok(true);
  }
  Ok(false)
}

#[tauri::command]
fn set_close_to_tray(window: Window, cfg: State<'_, AppConfigState>, enable: bool) -> Result<(), String> {
  security::assert_trusted_window(&window)?;
  if let Ok(mut g) = cfg.close_to_tray.lock() {
    *g = enable;
  }
  Ok(())
}

// FIX #229: keep Rust's tray handler synchronized with the Websites tab "Close When Leaving" toggle
#[tauri::command]
fn set_web_auto_hibernate(window: Window, cfg: State<'_, AppConfigState>, enable: bool) -> Result<(), String> {
  security::assert_trusted_window(&window)?;
  if let Ok(mut g) = cfg.web_auto_hibernate.lock() {
    *g = enable;
  }
  Ok(())
}

fn norm_hotkey_key(s: &str) -> String {
  s.chars()
    .filter(|c| !c.is_whitespace())
    .collect::<String>()
    .to_ascii_lowercase()
}

#[tauri::command]
fn rebind_main_hotkey(
  window: Window,
  app: AppHandle,
  cfg: State<'_, AppConfigState>,
  new_shortcut: String,
) -> Result<String, String> {
  security::assert_trusted_window(&window)?;
  let trimmed = new_shortcut.trim().to_string();
  if trimmed.is_empty() {
    return Err("Shortcut cannot be empty.".into());
  }
  let old = {
    let g = cfg.main_hotkey.lock().map_err(|e| e.to_string())?;
    g.clone()
  };

  let mut gsm = app.global_shortcut_manager();
  if norm_hotkey_key(&trimmed) == norm_hotkey_key(&old) {
    if gsm.is_registered(&old).unwrap_or(false) {
      return Ok(old);
    }
  }

  let handle = app.clone();
  gsm
    .register(&trimmed, move || {
      if let Some(w) = handle.get_window("main") {
        if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) {
          hide_to_tray(&handle);
        } else {
          restore_main(&handle);
        }
      }
    })
    .map_err(|e| format!("Could not register shortcut \"{}\": {}", trimmed, e))?;

  if norm_hotkey_key(&trimmed) != norm_hotkey_key(&old) && !old.trim().is_empty() {
    let _ = gsm.unregister(&old);
  }
  if let Ok(mut g) = cfg.main_hotkey.lock() {
    *g = trimmed.clone();
  }
  Ok(trimmed)
}

fn toggle_main_from_hotkey(app: &AppHandle) {
  if let Some(w) = app.get_window("main") {
    if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) {
      hide_to_tray(app);
    } else {
      restore_main(app);
    }
  }
}

// FIX #318: OS-wide Side Panel toggle works even when focus is inside a docked/floated Website or a game.
fn toggle_side_panel_from_hotkey(app: &AppHandle) {
  let st = app.state::<AppConfigState>();
  let was_hidden_or_min = app
    .get_window("main")
    .map(|w| !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false))
    .unwrap_or(false);
  let cur_mini = st.mini_mode.lock().map(|g| *g).unwrap_or(false);
  let next_mini = if was_hidden_or_min { true } else { !cur_mini };
  if let Ok(mut g) = st.mini_mode.lock() {
    *g = next_mini;
  }
  if let Some(w) = app.get_window("main") {
    if was_hidden_or_min {
      let _ = w.unminimize();
      let _ = w.show();
      let _ = w.set_focus();
      let _ = w.eval("if(window.__zmOnNativeFocus)window.__zmOnNativeFocus(true);");
    }
    let _ = w.unmaximize();
    let (width, height) = if next_mini { (440.0, 660.0) } else { (1080.0, 700.0) };
    let _ = w.set_size(Size::Logical(LogicalSize { width, height }));
    let _ = w.eval(&format!(
      "if(window.__zmSyncMiniFromRust)window.__zmSyncMiniFromRust({});",
      next_mini
    ));
  }
  if was_hidden_or_min {
    webdock::on_main_focused(app);
  } else {
    webdock::reposition_active(app);
  }
}

fn pause_all_global_hotkeys(app: &AppHandle) {
  let st = app.state::<AppConfigState>();
  let main_hk = st.main_hotkey.lock().map(|g| g.clone()).unwrap_or_default();
  let side_hk = st.side_panel_hotkey.lock().map(|g| g.clone()).unwrap_or_default();
  let mut gsm = app.global_shortcut_manager();
  if !main_hk.trim().is_empty() {
    let _ = gsm.unregister(&main_hk);
  }
  if !side_hk.trim().is_empty() {
    let _ = gsm.unregister(&side_hk);
  }
  drop(gsm);
  perf_clips::pause_perf_hotkeys(app);
}

fn resume_all_global_hotkeys(app: &AppHandle) {
  let st = app.state::<AppConfigState>();
  st.recording_hotkeys.store(false, Ordering::SeqCst);
  let main_hk = st.main_hotkey.lock().map(|g| g.clone()).unwrap_or_default();
  let side_hk = st.side_panel_hotkey.lock().map(|g| g.clone()).unwrap_or_default();
  let mut gsm = app.global_shortcut_manager();
  if !main_hk.trim().is_empty() && !gsm.is_registered(&main_hk).unwrap_or(false) {
    let h = app.clone();
    let _ = gsm.register(&main_hk, move || toggle_main_from_hotkey(&h));
  }
  if !side_hk.trim().is_empty() && !gsm.is_registered(&side_hk).unwrap_or(false) {
    let h = app.clone();
    let _ = gsm.register(&side_hk, move || toggle_side_panel_from_hotkey(&h));
  }
  drop(gsm);
  perf_clips::resume_perf_hotkeys(app);
}

#[tauri::command]
fn rebind_side_panel_hotkey(
  window: Window,
  app: AppHandle,
  cfg: State<'_, AppConfigState>,
  new_shortcut: String,
) -> Result<String, String> {
  security::assert_trusted_window(&window)?;
  let trimmed = new_shortcut.trim().to_string();
  if trimmed.is_empty() {
    return Err("Shortcut cannot be empty.".into());
  }
  let old = {
    let g = cfg.side_panel_hotkey.lock().map_err(|e| e.to_string())?;
    g.clone()
  };
  let mut gsm = app.global_shortcut_manager();
  if norm_hotkey_key(&trimmed) == norm_hotkey_key(&old) {
    if gsm.is_registered(&old).unwrap_or(false) {
      return Ok(old);
    }
  }
  let handle = app.clone();
  gsm
    .register(&trimmed, move || toggle_side_panel_from_hotkey(&handle))
    .map_err(|e| format!("Could not register Side Panel shortcut \"{}\": {}", trimmed, e))?;
  if norm_hotkey_key(&trimmed) != norm_hotkey_key(&old) && !old.trim().is_empty() {
    let _ = gsm.unregister(&old);
  }
  if let Ok(mut g) = cfg.side_panel_hotkey.lock() {
    *g = trimmed.clone();
  }
  Ok(trimmed)
}

#[tauri::command]
fn set_hotkey_recording(
  window: Window,
  app: AppHandle,
  cfg: State<'_, AppConfigState>,
  active: bool,
) -> Result<(), String> {
  security::assert_main_window(&window)?;
  if active {
    if !cfg.recording_hotkeys.swap(true, Ordering::SeqCst) {
      pause_all_global_hotkeys(&app);
    }
  } else {
    resume_all_global_hotkeys(&app);
  }
  Ok(())
}

#[tauri::command]
fn win_control(
  window: Window,
  app: AppHandle,
  cfg: State<'_, AppConfigState>,
  action: String,
) -> Result<bool, String> {
  security::assert_trusted_window(&window)?;
  if let Some(w) = app.get_window("main") {
    match action.as_str() {
      "min" => {
        webdock::hide_docked_temporarily(&app);
        let _ = w.eval("if(window.__zmOnNativeFocus)window.__zmOnNativeFocus(false);");
        let _ = w.minimize();
      }
      "max" => {
        if w.is_maximized().unwrap_or(false) {
          let _ = w.unmaximize();
        } else {
          let _ = w.maximize();
        }
        webdock::reposition_active(&app);
      }
      "tray" => hide_to_tray(&app),
      "close" => {
        let to_tray = cfg.close_to_tray.lock().map(|g| *g).unwrap_or(true);
        if to_tray {
          hide_to_tray(&app);
        } else {
          quit_cleanly(&app);
        }
      }
      "quit" => quit_cleanly(&app),
      _ => {}
    }
    return Ok(true);
  }
  Ok(false)
}

#[tauri::command]
fn set_compact_window(
  window: Window,
  app: AppHandle,
  cfg: State<'_, AppConfigState>,
  mini: bool,
) -> Result<(), String> {
  security::assert_trusted_window(&window)?;
  if let Ok(mut g) = cfg.mini_mode.lock() {
    *g = mini;
  }
  if let Some(w) = app.get_window("main") {
    let _ = w.unmaximize();
    let (width, height) = if mini { (440.0, 660.0) } else { (1080.0, 700.0) };
    let _ = w.set_size(Size::Logical(LogicalSize { width, height }));
  }
  webdock::reposition_active(&app);
  Ok(())
}

#[tauri::command]
fn set_pin_top(window: Window, app: AppHandle, cfg: State<'_, AppConfigState>, pinned: bool) -> Result<(), String> {
  security::assert_trusted_window(&window)?;
  if let Ok(mut g) = cfg.pinned_top.lock() {
    *g = pinned;
  }
  if let Some(w) = app.get_window("main") {
    let _ = w.set_always_on_top(pinned);
  }
  webdock::set_pinned(&app, pinned);
  Ok(())
}

// FIX #231/#232: because ZM-Core.exe now runs de-elevated (asInvoker), HKCU\...\Run works natively
// without Administrator privileges or UAC prompts, and starts ZM Core at Medium Integrity so
// fursonek/smooth Alt+Tab works immediately from Windows sign-in.
#[tauri::command]
async fn set_autostart(window: Window, enable: bool) -> Result<(), String> {
  security::assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
    // Best-effort cleanup of any legacy elevated "ZM Core" scheduled task from v3.0-v3.2
    let _ = win_utils::clean_command(win_utils::SYS32_SCHTASKS)
      .args(["/Delete", "/F", "/TN", AUTOSTART_TASK_NAME])
      .creation_flags(CREATE_NO_WINDOW)
      .output();

    if enable {
      let exe = std::env::current_exe().map_err(|e| format!("Could not resolve ZM Core executable path: {}", e))?;
      let quoted = format!("\"{}\"", exe.display());
      let out = win_utils::clean_command(win_utils::SYS32_REG)
        .args([
          "add",
          r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
          "/v",
          "ZMCore",
          "/t",
          "REG_SZ",
          "/d",
          &quoted,
          "/f",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not run reg.exe: {}", e))?;

      if !out.status.success() {
        let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("Could not enable Windows startup entry: {}", detail));
      }
      Ok(())
    } else {
      let _ = win_utils::clean_command(win_utils::SYS32_REG)
        .args([
          "delete",
          r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
          "/v",
          "ZMCore",
          "/f",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
      Ok(())
    }
  })
  .await
  .map_err(|e| e.to_string())?
}

fn build_tray() -> SystemTray {
  let menu = SystemTrayMenu::new()
    .add_item(CustomMenuItem::new("open".to_string(), "Open ZM Core"))
    .add_item(CustomMenuItem::new("overlay".to_string(), "Show or Hide HUD"))
    .add_item(CustomMenuItem::new("sleep_tabs".to_string(), "Close Companion Web Tab"))
    .add_item(CustomMenuItem::new("hide".to_string(), "Hide ZM Core to Tray"))
    .add_native_item(SystemTrayMenuItem::Separator)
    .add_item(CustomMenuItem::new("quit".to_string(), "Quit ZM Core"));
  SystemTray::new().with_menu(menu)
}

#[repr(C)]
struct FolderId { d1: u32, d2: u16, d3: u16, d4: [u8; 8] }

#[link(name = "shell32")]
extern "system" {
  fn SHGetKnownFolderPath(id: *const FolderId, flags: u32, token: *mut c_void, out: *mut *mut u16) -> i32;
}
#[link(name = "ole32")]
extern "system" {
  fn CoTaskMemFree(p: *mut c_void);
}
#[link(name = "kernel32")]
extern "system" {
  fn GetCurrentPackageFullName(len: *mut u32, name: *mut u16) -> i32;
}

fn known_folder(id: &FolderId) -> Option<String> {
  let mut raw: *mut u16 = std::ptr::null_mut();
  unsafe {
    let ok = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut raw) >= 0 && !raw.is_null();
    let mut out = None;
    if ok {
      let mut n = 0usize;
      while *raw.add(n) != 0 { n += 1; }
      out = String::from_utf16(std::slice::from_raw_parts(raw, n)).ok();
    }
    if !raw.is_null() { CoTaskMemFree(raw as *mut c_void); }
    out.filter(|s| !s.is_empty())
  }
}

// The program that opens ZM Core can pass on wrong or missing folder settings, so ask Windows directly.
fn fix_data_folder_env() {
  let roaming = FolderId { d1: 0x3EB6_85DB, d2: 0x65F9, d3: 0x4CF6, d4: [0xA0, 0x3A, 0xE3, 0xEF, 0x65, 0x72, 0x9F, 0x3D] };
  let local = FolderId { d1: 0xF1B3_2785, d2: 0x6FBA, d3: 0x4FCF, d4: [0x9D, 0x55, 0x7B, 0x8E, 0x7F, 0x15, 0x70, 0x91] };
  for (name, id) in [("APPDATA", &roaming), ("LOCALAPPDATA", &local)] {
    if let Some(path) = known_folder(id) {
      if std::env::var(name).ok().as_deref() != Some(path.as_str()) {
        std::env::set_var(name, path);
      }
    }
  }
}

// False when files would be lost: opened from inside a Store app, or the folder cannot be written.
fn data_folder_is_healthy() -> bool {
  let mut len = 0u32;
  let packaged = unsafe { GetCurrentPackageFullName(&mut len, std::ptr::null_mut()) } != 15700;
  if packaged { return false; }
  let test = security::appdata_zmcore_dir().join("write_test.tmp");
  let ok = std::fs::write(&test, b"ok").is_ok();
  let _ = std::fs::remove_file(&test);
  ok
}

// Opens ZM Core again through Windows Explorer, like a double-click. Never more than once a minute.
fn reopen_through_explorer() -> bool {
  let marker = std::env::temp_dir().join("zm_core_reopen.txt");
  let recent = std::fs::metadata(&marker)
    .and_then(|m| m.modified())
    .ok()
    .and_then(|t| t.elapsed().ok())
    .map(|age| age < Duration::from_secs(60))
    .unwrap_or(false);
  if recent || std::fs::write(&marker, b"1").is_err() { return false; }
  let Ok(exe) = std::env::current_exe() else { return false; };
  win_utils::clean_command(win_utils::WIN_EXPLORER).arg(&exe).spawn().is_ok()
}

// Must be the same as "identifier" in tauri.conf.json.
const APP_DATA_FOLDER: &str = "com.zmcore.companion";

// FIX #291: older versions kept settings and website logins in a folder called com.<name>.zmcore. Move it once.
// Returns false when the old folder is still in use. Starting anyway would look like an empty app.
fn move_old_data_folder(local: &std::path::Path) -> bool {
  let target = local.join(APP_DATA_FOLDER);
  if target.exists() {
    return true;
  }
  let Ok(folders) = std::fs::read_dir(local) else { return true; };
  let old = folders.flatten().map(|f| f.path()).find(|p| {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.starts_with("com.") && name.ends_with(".zmcore") && p.join("EBWebView").is_dir()
  });
  let Some(old) = old else { return true; };
  for _ in 0..20 {
    if std::fs::rename(&old, &target).is_ok() {
      return true;
    }
    std::thread::sleep(Duration::from_millis(250));
  }
  false
}

fn main() {
  // FIX #231: lock DLL search path and process mitigations before loading any dynamic libraries
  security::apply_process_sandbox_mitigations();
  fix_data_folder_env();

  // FIX #227/#231: intercept headless zero-network `--hw-bridge` / `--setup-hw-bridge` helper modes
  if oem_pizza::maybe_run_cli_hardware_helper() {
    return;
  }

  if !data_folder_is_healthy() && reopen_through_explorer() {
    return;
  }

  let mutex_name = win_utils::wide_null("Local\\ZMCore.SingleInstance");
  let (mutex_handle, last_err) = unsafe {
    let h = CreateMutexW(std::ptr::null_mut(), 0, mutex_name.as_ptr());
    let err = GetLastError();
    (h, err)
  };
  if !mutex_handle.is_null() && last_err == ERROR_ALREADY_EXISTS {
    let win_title = win_utils::wide_null("ZM Core");
    unsafe {
      let hwnd = FindWindowW(std::ptr::null(), win_title.as_ptr());
      if !hwnd.is_null() {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
      }
    }
    return;
  }
  if !mutex_handle.is_null() {
    let _ = SINGLE_INSTANCE_MUTEX.set(mutex_handle as usize);
  }

  let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
  if !local.is_empty() && !move_old_data_folder(std::path::Path::new(&local)) {
    let text = win_utils::wide_null(
      "ZM Core is still closing. Wait a few seconds and open it again.\n\nIf you see this again, restart the PC. Your data is safe.",
    );
    let title = win_utils::wide_null("ZM Core");
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x40); }
    return;
  }

  std::env::set_var(
    win_utils::WEBVIEW2_ENV_KEY,
    format!("{}{}", security::hardened_webview2_browser_args(), webdock::extra_browser_args()),
  );
  tauri::Builder::default()
    .manage(AppConfigState {
      close_to_tray: Mutex::new(true),
      web_auto_hibernate: Mutex::new(true),
      pinned_top: Mutex::new(false),
      mini_mode: Mutex::new(false),
      main_hotkey: Mutex::new("Alt+Shift+Z".to_string()),
      side_panel_hotkey: Mutex::new("Alt+Shift+P".to_string()),
      recording_hotkeys: AtomicBool::new(false),
    })
    .manage(webdock::WebState::default())
    .manage(perf_clips::PerfClipsState::default())
    .system_tray(build_tray())
    .on_system_tray_event(|app, event| match event {
      SystemTrayEvent::LeftClick { .. } | SystemTrayEvent::DoubleClick { .. } => restore_main(app),
      SystemTrayEvent::MenuItemClick { id, .. } => match id.as_str() {
        "open" => restore_main(app),
        "overlay" => perf_clips::toggle_overlay_from_hotkey(app),
        "sleep_tabs" => { let _ = webdock::sleep_tabs_internal(app, false); }
        "hide" => hide_to_tray(app),
        "quit" => quit_cleanly(app),
        _ => {}
      },
      _ => {}
    })
    .invoke_handler(tauri::generate_handler![
      win_utils::get_local_clock,
      win_utils::pick_exe_file,
      win_utils::pick_image_file,
      vault_io::pick_theme_photo_data_url,
      vault_io::save_appdata_backup,
      vault_io::load_appdata_backup,
      vault_io::export_backup_dialog,
      vault_io::import_backup_dialog,
      vault_io::restore_appdata_backup_bundle,
      win_utils::extract_file_icon,
      drag_window,
      set_close_to_tray,
      set_web_auto_hibernate,
      rebind_main_hotkey,
      rebind_side_panel_hotkey,
      set_hotkey_recording,
      win_control,
      set_compact_window,
      set_pin_top,
      set_autostart,
      oem_pizza::detect_oem_device_profile,
      oem_pizza::apply_oem_power_mode,
      oem_pizza::capture_fan_mode,
      games::launch_single,
      games::launch_bundle,
      games::scan_pc_apps,
      game_watcher::get_game_watcher_report,
      game_watcher::sync_watched_library,
      game_watcher::mark_game_finished,
      game_watcher::adjust_game_playtime,
      game_watcher::dismiss_closed_game_prompt,
      game_watcher::remove_watched_game,
      game_watcher::set_break_reminder,
      webdock::open_or_sync_web,
      webdock::hide_web,
      webdock::sleep_web,
      webdock::web_nav,
      webdock::redock_web,
      webdock::trim_webview_memory,
      webdock::get_web_prefs,
      webdock::set_web_prefs,
      webdock::web_shield,
      ping::measure_ping_target,
      ping::lookup_game_metadata,
      ping::suggest_game_candidates,
      repack_watch::check_repack_watch,
      guide_ai::ask_guide_ai,
      guide_ai::get_guide_ai_key_status,
      guide_ai::save_guide_ai_keys,
      guide_ai::load_guide_ai_workspace,
      guide_ai::save_guide_player_memory,
      guide_ai::delete_guide_ai_thread,
      guide_ai::clear_guide_ai_thread,
      guide_ai::mark_guide_answer_wrong,
      guide_ai::export_wrong_answers,
      guide_ai::import_guide_notes,
      screenshot::capture_game_screenshot,
      security::open_external_link,
      support_report::export_support_report,
      custom_ui::search_game_wallpapers,
      custom_ui::fetch_wallpaper_data_url,
      custom_ui::set_desktop_wallpaper_from_url,
      custom_ui::set_desktop_wallpaper_data_url,
      custom_ui::get_live_wallpaper_stream,
      custom_ui::pick_live_wallpaper_file,
      custom_ui::install_live_wallpaper_from_page,
      custom_ui::preview_live_wallpaper,
      custom_ui::wallpaper_cache,
      custom_ui::apply_custom_app_icon,
      custom_ui::reset_default_app_icon,
      custom_ui::pick_custom_icon_data_url,
      custom_ui::list_installed_fonts,
      custom_ui::get_own_font,
      custom_ui::pick_own_font_file,
      notify::show_release_toast,
      notify::dismiss_release_toast,
      perf_clips::get_perf_telemetry,
      perf_clips::free_up_resources,
      perf_clips::sync_perf_overlay,
      perf_clips::fit_overlay_bounds,
      perf_clips::control_overlay_drag,
      perf_clips::trigger_clip_capture,
      perf_clips::sync_clips_config,
      perf_clips::rebind_perf_hotkeys,
      perf_clips::list_saved_clips,
      perf_clips::pick_clips_folder,
      perf_clips::open_clip_in_explorer,
      autoclip::sync_outplayed_rules,
      autoclip::simulate_game_event,
      autoclip::install_cs2_gsi_config
    ])
    .setup(|app| {
      custom_ui::restore_saved_app_icon_on_boot(&app.handle());
      std::thread::spawn(|| {
        webdock::start_web_features();
        custom_ui::clear_preview_files();
        oem_pizza::start_hw_bridge_if_needed();
        guide_ai::init_dpapi_key_vault_once();
      });
      let h1 = app.handle();
      if let Err(e) = app.global_shortcut_manager().register("Alt+Shift+Z", move || {
        toggle_main_from_hotkey(&h1);
      }) {
        eprintln!("[ZM Hotkey] Alt+Shift+Z unavailable at boot: {}", e);
      }
      let hp = app.handle();
      if let Err(e) = app.global_shortcut_manager().register("Alt+Shift+P", move || {
        toggle_side_panel_from_hotkey(&hp);
      }) {
        eprintln!("[ZM Hotkey] Alt+Shift+P unavailable at boot: {}", e);
      }
      let h2 = app.handle();
      if let Err(e) = app.global_shortcut_manager().register("Alt+Shift+O", move || {
        perf_clips::toggle_overlay_from_hotkey(&h2);
      }) {
        eprintln!("[ZM Hotkey] Alt+Shift+O unavailable at boot: {}", e);
      }
      let h3 = app.handle();
      if let Err(e) = app.global_shortcut_manager().register("Alt+Shift+C", move || {
        let h_cl = h3.clone();
        std::thread::spawn(move || {
          autoclip::record_and_fire_highlight(&h_cl, "Hotkey Clip", "manual", "Instant Hotkey Save", 0);
        });
      }) {
        eprintln!("[ZM Hotkey] Alt+Shift+C unavailable at boot: {}", e);
      }
      autoclip::spawn_multi_game_autoclip_watcher(app.handle());
      game_watcher::spawn_game_watcher_daemon(app.handle());
      Ok(())
    })
    .on_window_event(|event| {
      if event.window().label() != "main" {
        return;
      }
      let app = event.window().app_handle();
      match event.event() {
        WindowEvent::CloseRequested { api, .. } => {
          api.prevent_close();
          if read_close_to_tray(&app) {
            hide_to_tray(&app);
          } else {
            quit_cleanly(&app);
          }
        }
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
          if event.window().is_visible().unwrap_or(false) && !event.window().is_minimized().unwrap_or(false) {
            webdock::reposition_active(&app);
          }
        }
        WindowEvent::Focused(true) => {
          webdock::on_main_focused(&app);
          let _ = event.window().eval("if(window.__zmOnNativeFocus)window.__zmOnNativeFocus(true);");
        }
        WindowEvent::Focused(false) => {
          if app.state::<AppConfigState>().recording_hotkeys.load(Ordering::SeqCst) {
            resume_all_global_hotkeys(&app);
            let _ = event.window().eval("if(window.ZMHotkeys)window.ZMHotkeys.cancelRecording();");
          }
          let _ = event.window().eval("if(window.__zmOnNativeFocus)window.__zmOnNativeFocus(false);");
        }
        _ => {}
      }
    })
    .run(tauri::generate_context!())
    .expect("error running ZM Core");
}

#[cfg(test)]
mod tests {
  use super::*;

  // Works in the temporary folder. Your real data folder is never opened.
  #[test]
  fn the_old_data_folder_moves_once() {
    let local = std::env::temp_dir().join(format!("zm_core_move_test_{}", std::process::id()));
    std::fs::create_dir_all(local.join("com.example.zmcore").join("EBWebView")).unwrap();
    let moved = move_old_data_folder(&local) && move_old_data_folder(&local);
    let (new_there, old_there) = (
      local.join(APP_DATA_FOLDER).join("EBWebView").is_dir(),
      local.join("com.example.zmcore").exists(),
    );
    let _ = std::fs::remove_dir_all(&local);
    assert!(moved && new_there && !old_there);
  }

  #[test]
  fn the_folder_name_matches_the_app_id() {
    assert!(include_str!("../tauri.conf.json").contains(&format!("\"identifier\": \"{}\"", APP_DATA_FOLDER)));
  }

  #[test]
  fn every_command_checks_which_window_called_it() {
    let files = [
      ("main.rs", include_str!("main.rs")),
      ("autoclip.rs", include_str!("autoclip.rs")),
      ("custom_ui.rs", include_str!("custom_ui.rs")),
      ("game_watcher.rs", include_str!("game_watcher.rs")),
      ("games.rs", include_str!("games.rs")),
      ("guide_ai.rs", include_str!("guide_ai.rs")),
      ("notify.rs", include_str!("notify.rs")),
      ("oem_pizza.rs", include_str!("oem_pizza.rs")),
      ("perf_clips.rs", include_str!("perf_clips.rs")),
      ("ping.rs", include_str!("ping.rs")),
      ("repack_watch.rs", include_str!("repack_watch.rs")),
      ("screenshot.rs", include_str!("screenshot.rs")),
      ("security.rs", include_str!("security.rs")),
      ("support_report.rs", include_str!("support_report.rs")),
      ("vault_io.rs", include_str!("vault_io.rs")),
      ("webdock.rs", include_str!("webdock.rs")),
      ("win_utils.rs", include_str!("win_utils.rs")),
    ];
    let mut checked = 0usize;
    for (name, src) in files {
      let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
      for chunk in prod.split("#[tauri::command]").skip(1) {
        let fn_name = chunk.split("fn ").nth(1).and_then(|s| s.split('(').next()).unwrap_or("unknown");
        let head: String = chunk.chars().take(1500).collect();
        assert!(
          head.contains("assert_trusted_window") || head.contains("assert_main_window"),
          "{}::{} is missing a window trust check",
          name,
          fn_name
        );
        checked += 1;
      }
    }
    assert!(checked >= 72);
  }

  #[test]
  fn every_tab_exists_in_html_and_state_at_startup() {
    let html = include_str!("../../ui/index.html");
    let state_js = include_str!("../../ui/js/state.js");
    for tab in ["home", "games", "web", "ping", "perf", "offline", "guide", "customize"] {
      assert!(
        html.contains(&format!("id=\"page-{}\"", tab)),
        "ui/index.html is missing #page-{} at startup",
        tab
      );
      assert!(
        html.contains(&format!("data-page=\"{}\"", tab)),
        "ui/index.html is missing nav button for {} at startup",
        tab
      );
      assert!(
        state_js.contains(&format!("\"{}\"", tab)) && state_js.contains(&format!("id: \"{}\"", tab)),
        "ui/js/state.js is missing {} in VALID_PAGES or NAV_TABS_META",
        tab
      );
    }
  }

  #[test]
  fn story_shelves_and_sensor_cleanup_stay_valid() {
    let gw_js = include_str!("../../ui/js/game_watcher.js");
    assert!(!gw_js.contains("\"Done\" : \"Playing\""));
    assert!(gw_js.contains("ent.finished ? \"played\" : \"playing\""));
    let games_js = include_str!("../../ui/js/games.js");
    assert!(!games_js.contains("1.1.1.1:443"));
    assert!(games_js.contains("if (!hit) return { isOnline: false"));
    let sensor_ps = include_str!("cpu_sensor.ps1");
    assert!(sensor_ps.contains("finally") && sensor_ps.contains("$pc.Close()"));
    let iss = include_str!("../../setup_zm_core_update.iss");
    assert!(iss.contains("MODULES eq LibreHardwareMonitorLib.dll"));
  }

  #[test]
  fn compression_reset_look_and_home_dom_guards_exist() {
    let sec_rs = include_str!("security.rs");
    assert!(sec_rs.contains("\"--compressed\""));
    let cv_js = include_str!("../../ui/js/customize_vault.js");
    assert!(cv_js.contains("fontScale: 100, density: \"normal\""));
    let gw_js = include_str!("../../ui/js/game_watcher.js");
    assert!(gw_js.contains("el.dataset.gwSig !== html"));
    let web_js = include_str!("../../ui/js/websites.js");
    assert!(web_js.contains("toggleFloatShield"));
  }

  #[test]
  fn toolbar_forms_never_underdeclare_child_min_width() {
    let web_js = include_str!("../../ui/js/websites.js");
    assert!(!web_js.contains("min-width:160px"));
    assert!(!web_js.contains("min-width:150px"));
    assert!(web_js.contains(".web-url-form") && web_js.contains("min-width:min(100%, 190px)"));
    assert!(web_js.contains(".url-inp") && web_js.contains("min-width:0"));
    let app_css = include_str!("../../ui/css/app.css");
    assert!(app_css.contains("flex-shrink: 0;"));
    let gai_js = include_str!("../../ui/js/guide_ai.js");
    assert!(gai_js.contains("flex:1 1 180px;min-width:0;"));
    let games_js = include_str!("../../ui/js/games.js");
    assert!(games_js.contains("flex:2 1 150px;min-width:0;"));
    let perf_js = include_str!("../../ui/js/perf_clips.js");
    assert!(perf_js.contains("min-width:min(100%,260px)"));
  }

  #[test]
  fn narrow_grids_and_scrollbars_do_not_overflow_horizontally() {
    let app_css = include_str!("../../ui/css/app.css");
    assert!(app_css.contains("::-webkit-scrollbar-corner { background: transparent; }"));
    assert!(app_css.contains("overflow-x: hidden;"));
    assert!(!app_css.contains("grid-template-columns: 1fr;"));
    let gai_js = include_str!("../../ui/js/guide_ai.js");
    assert!(!gai_js.contains("grid-template-columns:1fr;"));
    assert!(gai_js.contains("grid-template-columns:minmax(0,1fr);"));
    assert!(gai_js.contains("id=\"gai-game-sel\" style=\"flex:1 1 185px;min-width:0;max-width:100%;\""));
  }

  #[test]
  fn side_panel_hotkey_and_test_script_are_wired() {
    let shell_js = include_str!("../../ui/js/shell.js");
    assert!(shell_js.contains("Alt+Shift+P") && shell_js.contains("toggleMiniWindow()"));
    let test_ps1 = include_str!("../../tools/test_zm_core.ps1");
    assert!(!test_ps1.contains("nav-happypizza"));
  }

  #[test]
  fn global_side_panel_hotkey_and_recorder_are_wired() {
    let main_rs = include_str!("main.rs");
    assert!(main_rs.contains("rebind_side_panel_hotkey") && main_rs.contains("set_hotkey_recording"));
    assert!(main_rs.contains("toggle_side_panel_from_hotkey"));
    let we_rs = include_str!("web_engine.rs");
    assert!(we_rs.contains("add_NewWindowRequested") && we_rs.contains("should_block_new_window_uri"));
    let shell_js = include_str!("../../ui/js/shell.js");
    assert!(shell_js.contains("window.ZMHotkeys") && shell_js.contains("data-zmhk=\"record\""));
    let cv_js = include_str!("../../ui/js/customize_vault.js");
    assert!(cv_js.contains("renderCardHtml") && cv_js.contains("rebind_side_panel_hotkey"));
    let web_js = include_str!("../../ui/js/websites.js");
    assert!(web_js.contains("redock_web"));
  }
}