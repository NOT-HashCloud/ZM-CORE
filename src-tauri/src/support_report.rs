// ZM Core v3.5 -- support_report.rs
// FIX #263: One-click redacted troubleshooting & support report generator.
// Exports hardware, OEM power profile, sensor status, and log tails while stripping personal paths and API keys.

use crate::security::{appdata_zmcore_dir, assert_main_window};
use crate::vault_io::OpenFileNameW;
use crate::win_utils::wide_null;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, Window};

const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
const OFN_EXPLORER: u32 = 0x0008_0000;

#[link(name = "comdlg32")]
extern "system" {
  fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
}

fn replace_ci(haystack: &str, needle: &str, replacement: &str) -> String {
  if needle.len() < 3 {
    return haystack.to_string();
  }
  let mut out = String::with_capacity(haystack.len());
  let h_low = haystack.to_ascii_lowercase();
  let n_low = needle.to_ascii_lowercase();
  let mut pos = 0usize;
  while let Some(rel) = h_low[pos..].find(&n_low) {
    let hit = pos + rel;
    if haystack.is_char_boundary(hit) && haystack.is_char_boundary(hit + needle.len()) {
      out.push_str(&haystack[pos..hit]);
      out.push_str(replacement);
      pos = hit + needle.len();
    } else {
      break;
    }
  }
  out.push_str(&haystack[pos..]);
  out
}

fn scrub_token_prefix(text: &str, prefix: &str) -> String {
  let mut out = String::with_capacity(text.len());
  let mut rest = text;
  while let Some(idx) = rest.find(prefix) {
    out.push_str(&rest[..idx]);
    out.push_str("[REDACTED_KEY]");
    let after = &rest[idx + prefix.len()..];
    let skip: usize = after
      .chars()
      .take_while(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | '.'))
      .map(|c| c.len_utf8())
      .sum();
    rest = &after[skip..];
  }
  out.push_str(rest);
  out
}

pub(crate) fn redact_sensitive_text(raw: &str) -> String {
  let mut s = raw.to_string();
  for (env_k, tag) in [
    ("APPDATA", "%APPDATA%"),
    ("LOCALAPPDATA", "%LOCALAPPDATA%"),
    ("USERPROFILE", "%USERPROFILE%"),
  ] {
    if let Ok(val) = std::env::var(env_k) {
      let clean = val.trim().trim_end_matches('\\');
      if clean.len() >= 4 {
        s = replace_ci(&s, clean, tag);
        s = replace_ci(&s, &clean.replace('\\', "/"), tag);
      }
    }
  }
  if let Ok(uname) = std::env::var("USERNAME") {
    let u = uname.trim();
    if u.len() >= 2 {
      s = replace_ci(&s, &format!(r"C:\Users\{}", u), "%USERPROFILE%");
      s = replace_ci(&s, &format!("C:/Users/{}", u), "%USERPROFILE%");
    }
  }
  for pref in ["AIza", "gsk_", "sk-or-v1-", "sk-proj-", "sk-", "Bearer ", "x-goog-api-key: "] {
    s = scrub_token_prefix(&s, pref);
  }
  s
}

fn read_log_tail_redacted(path: &Path, max_lines: usize) -> String {
  let Ok(raw) = std::fs::read_to_string(path) else {
    return "  (no log file yet)".into();
  };
  let lines: Vec<&str> = raw.lines().collect();
  let start = lines.len().saturating_sub(max_lines);
  let joined = lines[start..].join("\n");
  if joined.trim().is_empty() {
    "  (empty)".into()
  } else {
    redact_sensitive_text(&joined)
  }
}

fn save_txt_dialog_blocking(owner: isize, def_name: &str) -> String {
  let (tx, rx) = std::sync::mpsc::channel::<String>();
  let title_w = wide_null("Save Redacted ZM Core Support Report");
  let ext_w = wide_null("txt");
  let mut filter: Vec<u16> = Vec::new();
  for part in ["Text Report (*.txt)", "*.txt"] {
    filter.extend(part.encode_utf16());
    filter.push(0);
  }
  filter.push(0);
  let init_name: Vec<u16> = def_name.encode_utf16().collect();
  std::thread::spawn(move || unsafe {
    let mut file_buf = [0u16; 1024];
    for (i, &ch) in init_name.iter().take(500).enumerate() {
      file_buf[i] = ch;
    }
    let mut ofn: OpenFileNameW = std::mem::zeroed();
    ofn.l_struct_size = std::mem::size_of::<OpenFileNameW>() as u32;
    ofn.hwnd_owner = owner as *mut c_void;
    ofn.lpstr_filter = filter.as_ptr();
    ofn.n_filter_index = 1;
    ofn.lpstr_file = file_buf.as_mut_ptr();
    ofn.n_max_file = file_buf.len() as u32;
    ofn.lpstr_title = title_w.as_ptr();
    ofn.lpstr_def_ext = ext_w.as_ptr();
    ofn.flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;
    let res = if GetSaveFileNameW(&mut ofn) != 0 {
      let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
      String::from_utf16_lossy(&file_buf[..end]).trim().to_string()
    } else {
      String::new()
    };
    let _ = tx.send(res);
  });
  rx.recv().unwrap_or_default()
}

#[tauri::command]
pub async fn export_support_report(window: Window, app: AppHandle) -> Result<String, String> {
  assert_main_window(&window)?;
  let owner = app.get_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
  let oem = crate::oem_pizza::detect_oem_device_profile(window.clone(), None).await.ok();

  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    let clk = crate::win_utils::local_clock_now();
    let def_name = format!("ZMCore_Support_Report_{}.txt", clk.iso_date);
    let dest = save_txt_dialog_blocking(owner, &def_name);
    if dest.is_empty() {
      return Ok(String::new());
    }

    let (cpu, gpu_opt) = crate::hw_sensors::sample_hardware_sync(0, true);
    let gpu = gpu_opt.unwrap_or_default();
    let (used_b, tot_b, ram_pct) = crate::perf_clips::read_sys_mem();
    let (hz, ac_plug, bat_pct, clk_txt) = crate::perf_clips::read_power_hz_clock();
    let dir = appdata_zmcore_dir();
    let vault_present = dir.join("guide_keys.dpapi").is_file();
    let bridge_tel_present = dir.join("hw_bridge_telemetry.json").is_file();

    let mut rep = String::with_capacity(8192);
    rep.push_str("============================================================\r\n");
    rep.push_str(&format!("ZM CORE v{} — REDACTED SUPPORT REPORT\r\n", env!("CARGO_PKG_VERSION")));
    rep.push_str(&format!("Generated: {} {}\r\n", clk.iso_date, clk_txt));
    rep.push_str("Privacy: Personal Windows folder paths and API keys are stripped.\r\n");
    rep.push_str("============================================================\r\n\r\n");

    rep.push_str("[SYSTEM & POWER PROFILE]\r\n");
    if let Some(p) = oem {
      rep.push_str(&format!("Hardware Model   : {}\r\n", p.hardware_model));
      rep.push_str(&format!("OEM Backend      : {} (vendor_id={}, detected={})\r\n", p.software_name, p.vendor_id, p.software_detected));
      rep.push_str(&format!("Active Fan Mode  : {}\r\n", if p.active_mode.is_empty() { "unknown" } else { &p.active_mode }));
    }
    rep.push_str(&format!("Display & Power  : {} Hz | AC={} | Battery={}%\r\n", hz, ac_plug, if bat_pct <= 100 { bat_pct } else { 100 }));
    rep.push_str(&format!("System Memory    : {:.1} / {:.1} GB ({}%)\r\n", (used_b as f64) / 1073741824.0, (tot_b as f64) / 1073741824.0, ram_pct));
    rep.push_str(&format!("DPAPI Key Vault  : present={} (contents never exported)\r\n", vault_present));
    rep.push_str(&format!("HW Bridge Cache  : present={}\r\n\r\n", bridge_tel_present));

    rep.push_str("[LIVE SENSOR HEALTH]\r\n");
    rep.push_str(&format!("CPU Telemetry    : util={}% | clock={} MHz (base {} MHz) | has_temp={} ({} C) | has_power={} ({:.1} W)\r\n",
      cpu.util_pct, cpu.clock_mhz, cpu.base_mhz, cpu.has_temp, cpu.temp_c, cpu.has_power, cpu.power_w));
    rep.push_str(&format!("FPS Telemetry    : fps={} | drawn={} | 1pct_low={} | source={}\r\n",
      cpu.fps, cpu.fps_drawn, cpu.fps_1pct_low, if cpu.fps_is_game { "ETW Game Swapchain" } else { "DXGI Desktop Duplication" }));
    rep.push_str(&format!("GPU Telemetry    : avail={} | name=\"{}\" | load={}% | temp={} C (has={}) | clock={} MHz | power={:.1} W | vram={}/{} MB\r\n\r\n",
      gpu.available, gpu.name, gpu.load_pct, gpu.temp_c, gpu.has_temp, gpu.clock_mhz, gpu.power_exact_w, gpu.vram_used_mb, gpu.vram_total_mb));

    rep.push_str("[POWER LOG TAIL (last 200 lines)]\r\n");
    rep.push_str(&read_log_tail_redacted(&dir.join("power_log.txt"), 200).replace('\n', "\r\n"));
    // FIX #284: the readings from the Fan Mode Check
    rep.push_str("\r\n\r\n[FAN MODE CHECK]\r\n");
    rep.push_str(&read_log_tail_redacted(&dir.join("fan_mode_check.txt"), 400).replace('\n', "\r\n"));
    rep.push_str("\r\n\r\n[CLIP LOG TAIL (last 60 lines)]\r\n");
    rep.push_str(&read_log_tail_redacted(&dir.join("clip_log.txt"), 60).replace('\n', "\r\n"));
    rep.push_str("\r\n");

    let out_path = PathBuf::from(&dest);
    std::fs::write(&out_path, rep.as_bytes()).map_err(|e| format!("Could not write report: {}", e))?;
    Ok(redact_sensitive_text(&dest))
  })
  .await
  .map_err(|e| e.to_string())?
}