// ZM Core v3.6.0 -- screenshot.rs
// FIX #253: one picture of the screen for Guide AI, taken only when the button is pressed.

use crate::security::assert_main_window;
use std::ffi::c_void;
use std::time::Duration;

const MAX_WIDTH: i32 = 1600;
const SRCCOPY: u32 = 0x00CC_0020;
const HALFTONE: i32 = 4;

#[repr(C)]
struct BitmapInfoHeader {
  size: u32,
  width: i32,
  height: i32,
  planes: u16,
  bit_count: u16,
  compression: u32,
  size_image: u32,
  x_per_meter: i32,
  y_per_meter: i32,
  colors_used: u32,
  colors_important: u32,
}

#[link(name = "user32")]
extern "system" {
  fn GetDC(hwnd: *mut c_void) -> *mut c_void;
  fn ReleaseDC(hwnd: *mut c_void, dc: *mut c_void) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
  fn CreateCompatibleDC(dc: *mut c_void) -> *mut c_void;
  fn CreateCompatibleBitmap(dc: *mut c_void, w: i32, h: i32) -> *mut c_void;
  fn SelectObject(dc: *mut c_void, obj: *mut c_void) -> *mut c_void;
  fn SetStretchBltMode(dc: *mut c_void, mode: i32) -> i32;
  fn StretchBlt(
    to: *mut c_void, x: i32, y: i32, w: i32, h: i32,
    from: *mut c_void, sx: i32, sy: i32, sw: i32, sh: i32, rop: u32,
  ) -> i32;
  fn GetDIBits(
    dc: *mut c_void, bitmap: *mut c_void, start: u32, lines: u32,
    bits: *mut u8, info: *mut BitmapInfoHeader, usage: u32,
  ) -> i32;
  fn DeleteObject(obj: *mut c_void) -> i32;
  fn DeleteDC(dc: *mut c_void) -> i32;
}

// Copies one part of the screen into a BMP file in memory. Large screens are made smaller.
fn grab_screen(x: i32, y: i32, w: i32, h: i32) -> Result<Vec<u8>, String> {
  if w < 1 || h < 1 {
    return Err("The screen size is unknown.".into());
  }
  let out_w = w.min(MAX_WIDTH);
  let out_h = ((h as i64 * out_w as i64) / w as i64).max(1) as i32;
  let row = ((out_w * 3 + 3) & !3) as usize;
  let mut pixels = vec![0u8; row * out_h as usize];
  let mut info = BitmapInfoHeader {
    size: 40,
    width: out_w,
    height: out_h,
    planes: 1,
    bit_count: 24,
    compression: 0,
    size_image: pixels.len() as u32,
    x_per_meter: 0,
    y_per_meter: 0,
    colors_used: 0,
    colors_important: 0,
  };
  let ok = unsafe {
    let nobody = std::ptr::null_mut();
    let screen = GetDC(nobody);
    let memory = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, out_w, out_h);
    let before = SelectObject(memory, bitmap);
    SetStretchBltMode(memory, HALFTONE);
    let copied = StretchBlt(memory, 0, 0, out_w, out_h, screen, x, y, w, h, SRCCOPY) != 0;
    SelectObject(memory, before);
    let read = GetDIBits(memory, bitmap, 0, out_h as u32, pixels.as_mut_ptr(), &mut info, 0) == out_h;
    DeleteObject(bitmap);
    DeleteDC(memory);
    ReleaseDC(nobody, screen);
    copied && read
  };
  if !ok {
    return Err("Windows did not allow a picture of the screen.".into());
  }

  let mut file = Vec::with_capacity(54 + pixels.len());
  file.extend_from_slice(b"BM");
  file.extend_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
  file.extend_from_slice(&[0; 4]);
  file.extend_from_slice(&54u32.to_le_bytes());
  file.extend_from_slice(&40u32.to_le_bytes());
  file.extend_from_slice(&out_w.to_le_bytes());
  file.extend_from_slice(&out_h.to_le_bytes());
  file.extend_from_slice(&1u16.to_le_bytes());
  file.extend_from_slice(&24u16.to_le_bytes());
  file.extend_from_slice(&[0; 24]);
  file.extend_from_slice(&pixels);
  Ok(file)
}

// Hides ZM Core for a moment so the game behind it is in the picture.
#[tauri::command]
pub async fn capture_game_screenshot(window: tauri::Window) -> Result<String, String> {
  assert_main_window(&window)?;
  let monitor = window
    .current_monitor()
    .map_err(|e| e.to_string())?
    .ok_or("The screen was not found.")?;
  let (pos, size) = (*monitor.position(), *monitor.size());
  window.hide().map_err(|e| e.to_string())?;
  let picture = tauri::async_runtime::spawn_blocking(move || {
    std::thread::sleep(Duration::from_millis(900));
    grab_screen(pos.x, pos.y, size.width as i32, size.height as i32)
  })
  .await;
  let _ = window.show();
  let _ = window.set_focus();
  let bytes = picture.map_err(|e| e.to_string())??;
  Ok(format!("data:image/bmp;base64,{}", crate::vault_io::encode_base64(&bytes)))
}