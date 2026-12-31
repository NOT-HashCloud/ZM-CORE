use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{
  AppHandle, Manager, PhysicalPosition, PhysicalSize, Position, Size, Window, WindowBuilder,
  WindowUrl,
};

const GWL_EXSTYLE: i32 = -20;
const WS_EX_TOPMOST: isize = 0x0000_0008;
const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
const WS_EX_NOACTIVATE: isize = 0x0800_0000;

const SW_SHOWNOACTIVATE: i32 = 4;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const MONITOR_DEFAULTTOPRIMARY: u32 = 1;

// FIX #23: QUERY_USER_NOTIFICATION_STATE values that indicate a fullscreen game or presentation
const QUNS_BUSY: i32 = 2;
const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
const QUNS_PRESENTATION_MODE: i32 = 4;
const QUNS_APP: i32 = 7;

// FIX #21/#22: monotonically increasing counter so each toast gets a unique label and dedicated timer
static TOAST_SEQ: AtomicU64 = AtomicU64::new(0);

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct Rect {
  left: i32,
  top: i32,
  right: i32,
  bottom: i32,
}

#[repr(C)]
struct MonitorInfo {
  cb_size: u32,
  rc_monitor: Rect,
  rc_work: Rect,
  dw_flags: u32,
}

#[link(name = "shell32")]
extern "system" {
  fn SHQueryUserNotificationState(pquns: *mut i32) -> i32;
}

#[link(name = "user32")]
extern "system" {
  fn GetWindowLongPtrW(hwnd: *mut c_void, n_index: i32) -> isize;
  fn SetWindowLongPtrW(hwnd: *mut c_void, n_index: i32, dw_new_long: isize) -> isize;
  fn ShowWindow(hwnd: *mut c_void, n_cmd_show: i32) -> i32;
  fn SetWindowPos(
    hwnd: *mut c_void,
    hwnd_insert_after: *mut c_void,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    u_flags: u32,
  ) -> i32;
  fn MonitorFromWindow(hwnd: *mut c_void, dw_flags: u32) -> *mut c_void;
  fn GetMonitorInfoW(h_monitor: *mut c_void, lpmi: *mut MonitorInfo) -> i32;
}

fn encode_q(s: &str) -> String {
  let mut out = String::new();
  for b in s.bytes() {
    if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
      out.push(b as char);
    } else {
      out.push_str(&format!("%{:02X}", b));
    }
  }
  out
}

// FIX #23: check Windows user notification state so release toasts never minimize or interrupt fullscreen games
fn is_fullscreen_or_busy() -> bool {
  unsafe {
    let mut state: i32 = 0;
    if SHQueryUserNotificationState(&mut state) >= 0 {
      return matches!(
        state,
        QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_APP
      );
    }
    false
  }
}

// FIX #24: read the primary monitor's rcWork (excluding the Windows taskbar wherever it is docked)
fn primary_work_area() -> Option<Rect> {
  unsafe {
    let hmon = MonitorFromWindow(std::ptr::null_mut(), MONITOR_DEFAULTTOPRIMARY);
    if hmon.is_null() {
      return None;
    }
    let mut mi = MonitorInfo {
      cb_size: std::mem::size_of::<MonitorInfo>() as u32,
      rc_monitor: Rect::default(),
      rc_work: Rect::default(),
      dw_flags: 0,
    };
    if GetMonitorInfoW(hmon, &mut mi) != 0 && mi.rc_work.right > mi.rc_work.left && mi.rc_work.bottom > mi.rc_work.top {
      Some(mi.rc_work)
    } else {
      None
    }
  }
}

pub fn close_all_toasts(app: &AppHandle) {
  for (lbl, win) in app.windows() {
    if lbl == "zm_toast" || lbl.starts_with("zm_toast_") {
      let _ = win.close();
    }
  }
}

#[tauri::command]
pub async fn show_release_toast(window: Window, app: AppHandle, title: String, subtitle: String) -> Result<bool, String> {
  crate::security::assert_trusted_window(&window)?;
  show_toast(app, title, subtitle, "release".to_string()).await
}

// FIX #258: one small pop-up for release alerts and break reminders. Returns false if a game held it back.
pub async fn show_toast(app: AppHandle, title: String, subtitle: String, kind: String) -> Result<bool, String> {
  // FIX #23: skip desktop toast while a D3D fullscreen game or busy fullscreen app is running
  if is_fullscreen_or_busy() {
    return Ok(false);
  }

  // FIX #21: close any older toast windows, then build with a unique label so async close never races
  close_all_toasts(&app);
  let seq = TOAST_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
  let label = format!("zm_toast_{}", seq);

  let url_path = format!(
    "toast.html?t={}&s={}&k={}",
    encode_q(&title),
    encode_q(&subtitle),
    encode_q(&kind)
  );

  let w = WindowBuilder::new(&app, &label, WindowUrl::App(url_path.into()))
    .title("ZM Release Alert")
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .focused(false)
    .visible(false)
    .inner_size(350.0, 96.0)
    .build()
    .map_err(|e| e.to_string())?;

  let scale = w
    .primary_monitor()
    .ok()
    .flatten()
    .map(|m| m.scale_factor())
    .or_else(|| w.scale_factor().ok())
    .unwrap_or(1.0);
  let pw = ((350.0 * scale).round() as i32).max(200);
  let ph = ((96.0 * scale).round() as i32).max(60);
  let margin = (14.0 * scale).round() as i32;

  // FIX #24: position relative to GetMonitorInfoW rcWork instead of guessing taskbar height
  let (x, y) = if let Some(work) = primary_work_area() {
    (work.right - pw - margin, work.bottom - ph - margin)
  } else if let Ok(Some(mon)) = w.primary_monitor() {
    let m_pos = mon.position();
    let m_sz = mon.size();
    let pad_y = (54.0 * scale).round() as i32;
    (
      m_pos.x + (m_sz.width as i32) - pw - margin,
      m_pos.y + (m_sz.height as i32) - ph - pad_y,
    )
  } else {
    (100, 100)
  };

  let _ = w.set_size(Size::Physical(PhysicalSize {
    width: pw as u32,
    height: ph as u32,
  }));
  let _ = w.set_position(Position::Physical(PhysicalPosition { x, y }));

  // FIX #23: apply WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW and show with SW_SHOWNOACTIVATE so focus stays in the active app
  if let Ok(hwnd_wrap) = w.hwnd() {
    let hwnd = hwnd_wrap.0 as *mut c_void;
    unsafe {
      let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
      SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST);
      ShowWindow(hwnd, SW_SHOWNOACTIVATE);
      SetWindowPos(
        hwnd,
        (-1isize) as *mut c_void,
        x,
        y,
        pw,
        ph,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
      );
    }
  }

  // FIX #22: each timer closes ONLY its own unique toast label
  let app_clone = app.clone();
  let own_label = label;
  std::thread::spawn(move || {
    std::thread::sleep(Duration::from_secs(7));
    if let Some(tw) = app_clone.get_window(&own_label) {
      let _ = tw.close();
    }
  });

  Ok(true)
}

#[tauri::command]
pub async fn dismiss_release_toast(window: Window, app: AppHandle, open_main: bool) -> Result<(), String> {
  crate::security::assert_trusted_window(&window)?;
  if window.label() == "zm_toast" || window.label().starts_with("zm_toast_") {
    let _ = window.close();
  }
  close_all_toasts(&app);
  if open_main {
    if let Some(mw) = app.get_window("main") {
      let _ = mw.unminimize();
      let _ = mw.show();
      let _ = mw.set_focus();
      let _ = mw.eval("if(window.goPage)window.goPage('offline');");
    }
  }
  Ok(())
}