use crate::mp4_trim;
use crate::perf_clips::{
  fire_clip_chord_sync, snapshot_recorder_before_trigger, toggle_record_chord_sync,
  wait_for_new_external_clip_sync, with_perf, ClipTimelineEvent, GameClipRule,
};
use crate::security::{
  appdata_zmcore_dir, assert_trusted_window, assign_child_to_network_job, assign_child_to_worker_job,
  secure_curl_get,
};
use crate::win_utils::{clean_command, SYS32_CURL, SYS32_POWERSHELL};
use std::collections::HashSet;
use std::ffi::c_void;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::{Mutex, OnceLock, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Window};

// FIX #202/#203/#204/#207: local offline Windows.Media.Ocr engine for 2XKO, TFT, Souls, and EA FC / FIFA.
// FIX #218: authenticated CS2 GSI listener (128-bit random auth.token + Origin/Host CSRF block).
// FIX #233: Per-Monitor-DPI-aware Rust Win32 GDI client-window screen crop + 1.6x upscale (fixes 125%/150%
//           Windows laptop scaling shifting 2XKO combo crops off-screen), broader 2XKO exe/HUD/fuzzy-OCR
//           matching, combo-drop trigger, and Exclusive-Fullscreen black-frame detection.

const NO_WIN: u32 = 0x0800_0000;
const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const CLIP_WAIT_MS: u64 = 20_000;
const LOL_CHAIN_SETTLE_MS: u64 = 4200;
const GSI_MAX_HEADER_BYTES: usize = 64 * 1024;
const GSI_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
const SRCCOPY: u32 = 0x00CC_0020;
const HALFTONE_BLT: i32 = 4;

static SAVE_SERIALIZER: Mutex<()> = Mutex::new(());
static CS2_GSI_TOKEN: OnceLock<String> = OnceLock::new();

#[repr(C)]
struct ProcessEntry32W {
  dw_size: u32, cnt_usage: u32, th32_process_id: u32, th32_default_heap_id: usize,
  th32_module_id: u32, cnt_threads: u32, th32_parent_process_id: u32,
  pc_pri_class_base: i32, dw_flags: u32, sz_exe_file: [u16; 260],
}

#[repr(C)]
#[derive(Default)]
struct LocalSysTime {
  year: u16, month: u16, dow: u16, day: u16, hour: u16, min: u16, sec: u16, ms: u16,
}

#[repr(C)]
#[derive(Default)]
struct GdiRect { left: i32, top: i32, right: i32, bottom: i32 }

#[repr(C)]
#[derive(Default)]
struct GdiPoint { x: i32, y: i32 }

#[repr(C)]
struct BitmapInfoHeader {
  bi_size: u32,
  bi_width: i32,
  bi_height: i32,
  bi_planes: u16,
  bi_bit_count: u16,
  bi_compression: u32,
  bi_size_image: u32,
  bi_x_pels: i32,
  bi_y_pels: i32,
  bi_clr_used: u32,
  bi_clr_important: u32,
}

#[link(name = "kernel32")]
extern "system" {
  fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> *mut c_void;
  fn Process32FirstW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
  fn Process32NextW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
  fn CloseHandle(h_object: *mut c_void) -> i32;
  fn GetLocalTime(st: *mut LocalSysTime);
  fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
  fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
}
#[link(name = "user32")]
extern "system" {
  fn GetForegroundWindow() -> *mut c_void;
  fn GetWindowThreadProcessId(hwnd: *mut c_void, lpdw_process_id: u32_ptr) -> u32;
  fn GetClientRect(hwnd: *mut c_void, lp_rect: *mut GdiRect) -> i32;
  fn ClientToScreen(hwnd: *mut c_void, lp_point: *mut GdiPoint) -> i32;
  fn GetDC(hwnd: *mut c_void) -> *mut c_void;
  fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
  fn GetSystemMetrics(n_index: i32) -> i32;
}
#[allow(non_camel_case_types)]
type u32_ptr = *mut u32;

#[link(name = "gdi32")]
extern "system" {
  fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
  fn DeleteDC(hdc: *mut c_void) -> i32;
  fn SelectObject(hdc: *mut c_void, h: *mut c_void) -> *mut c_void;
  fn DeleteObject(ho: *mut c_void) -> i32;
  fn SetStretchBltMode(hdc: *mut c_void, mode: i32) -> i32;
  fn StretchBlt(
    hdc_dest: *mut c_void, x_dest: i32, y_dest: i32, w_dest: i32, h_dest: i32,
    hdc_src: *mut c_void, x_src: i32, y_src: i32, w_src: i32, h_src: i32, rop: u32,
  ) -> i32;
  fn GdiFlush() -> i32;
}
#[link(name = "advapi32")]
extern "system" {
  fn SystemFunction036(random_buffer: *mut u8, random_buffer_length: u32) -> u8;
}

const B64_TAB: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode_fast(data: &[u8]) -> String {
  let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
  for chunk in data.chunks(3) {
    let b0 = chunk[0] as u32;
    let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
    let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
    let n = (b0 << 16) | (b1 << 8) | b2;
    out.push(B64_TAB[((n >> 18) & 63) as usize] as char);
    out.push(B64_TAB[((n >> 12) & 63) as usize] as char);
    out.push(if chunk.len() > 1 { B64_TAB[((n >> 6) & 63) as usize] as char } else { '=' });
    out.push(if chunk.len() > 2 { B64_TAB[(n & 63) as usize] as char } else { '=' });
  }
  out
}

fn generate_hex_token_32() -> String {
  let mut raw = [0u8; 16];
  let ok = unsafe { SystemFunction036(raw.as_mut_ptr(), raw.len() as u32) };
  if ok == 0 || raw.iter().all(|&b| b == 0) {
    let nanos = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0x9e37_79b9_7f4a_7c15);
    let pid = std::process::id() as u128;
    let mix = nanos ^ (pid << 64) ^ 0x517c_c1b7_2722_0a95u128;
    raw.copy_from_slice(&mix.to_le_bytes());
  }
  let mut out = String::with_capacity(32);
  for b in raw {
    out.push_str(&format!("{:02x}", b));
  }
  out
}

fn cs2_gsi_token() -> &'static str {
  CS2_GSI_TOKEN
    .get_or_init(|| {
      let path = appdata_zmcore_dir().join("cs2_gsi.token");
      if let Ok(existing) = std::fs::read_to_string(&path) {
        let clean = existing.trim().to_ascii_lowercase();
        if clean.len() == 32 && clean.chars().all(|c| c.is_ascii_hexdigit()) {
          return clean;
        }
      }
      let fresh = generate_hex_token_32();
      let _ = std::fs::write(&path, &fresh);
      fresh
    })
    .as_str()
}

fn ct_eq(a: &str, b: &str) -> bool {
  if a.len() != b.len() || a.is_empty() {
    return false;
  }
  let mut diff = 0u8;
  for (x, y) in a.bytes().zip(b.bytes()) {
    diff |= x ^ y;
  }
  diff == 0
}

pub fn now_hhmmss() -> String {
  let mut st = LocalSysTime::default();
  unsafe { GetLocalTime(&mut st); }
  format!("{:02}:{:02}:{:02}", st.hour, st.min, st.sec)
}

fn push_timeline(app: &AppHandle, item: ClipTimelineEvent, note: String, saved: bool) {
  crate::perf_clips::clip_log(&format!("  {}", note));
  with_perf(app, move |g| {
    if saved { g.session_clips_count += 1; }
    g.last_clip_note = note;
    g.timeline.insert(0, item);
    if g.timeline.len() > 30 { g.timeline.truncate(30); }
  });
}

pub fn record_and_fire_highlight(app: &AppHandle, game_name: &str, event_key: &str, event_label: &str, post_delay_ms: u32) {
  record_and_fire_highlight_with_trim(app, game_name, event_key, event_label, post_delay_ms, None);
}

pub fn record_and_fire_highlight_with_trim(
  app: &AppHandle,
  game_name: &str,
  event_key: &str,
  event_label: &str,
  post_delay_ms: u32,
  override_trim_sec: Option<u32>,
) {
  crate::perf_clips::clip_log(&format!("{}: {}", game_name, event_label));
  let _guard = match SAVE_SERIALIZER.try_lock() {
    Ok(g) => g,
    Err(TryLockError::Poisoned(p)) => p.into_inner(),
    Err(TryLockError::WouldBlock) => {
      let note = format!("Skipped [{}] {}: another clip is still being saved.", game_name, event_label);
      crate::perf_clips::clip_log("  Skipped: another clip is still being saved.");
      with_perf(app, move |g| { g.last_clip_note = note; });
      return;
    }
  };

  if post_delay_ms > 0 {
    std::thread::sleep(Duration::from_millis((post_delay_ms as u64).min(10_000)));
  }

  let (raw_be, custom_folder) = with_perf(app, |g| (g.clip_backend.clone(), g.custom_clips_folder.clone()))
    .unwrap_or_else(|| ("nvidia".to_string(), String::new()));
  let backend = if raw_be == "zm_native" || raw_be.is_empty() { "nvidia".to_string() } else { raw_be };

  let prev_trim = mp4_trim::get_target_clip_seconds();
  if let Some(ov) = override_trim_sec {
    mp4_trim::sync_driver_recorder_prefs_sync(&backend, ov.clamp(15, 300), &custom_folder);
  }

  let snap = snapshot_recorder_before_trigger(&backend, &custom_folder);
  let chord_lbl = fire_clip_chord_sync(&backend);
  let saved_opt = wait_for_new_external_clip_sync(&custom_folder, &snap, CLIP_WAIT_MS);

  if override_trim_sec.is_some() {
    mp4_trim::sync_driver_recorder_prefs_sync(&backend, prev_trim, &custom_folder);
  }

  if let Some(saved_file) = saved_opt {
    let limit_note = crate::perf_clips::enforce_clip_storage_limit_for_app(app);
    let fname = saved_file.file_name().and_then(|n| n.to_str()).unwrap_or("clip.mp4").to_string();
    let dtag = match mp4_trim::read_mp4_duration_sec_fast(&saved_file) {
      Some(sec) => format!(" [{:.1}s]", sec),
      None => String::new(),
    };
    let mut note = format!("Saved [{}] {} -> {}{}", game_name, event_label, fname, dtag);
    if !limit_note.is_empty() {
      note.push_str(&format!(" ({})", limit_note));
    }
    let item = ClipTimelineEvent {
      time_label: now_hhmmss(),
      game_name: game_name.to_string(),
      event_key: event_key.to_string(),
      event_label: format!("{} -> {}{}", event_label, fname, dtag),
      backend: chord_lbl,
    };
    push_timeline(app, item, note, true);
  } else {
    let note = format!(
      "[{}] {}: {} saved no new clip. Check that Instant Replay / Background Recording is turned on.",
      game_name, event_label, chord_lbl
    );
    let item = ClipTimelineEvent {
      time_label: now_hhmmss(),
      game_name: game_name.to_string(),
      event_key: event_key.to_string(),
      event_label: format!("{} (no clip saved by {})", event_label, chord_lbl),
      backend: "Not Armed".to_string(),
    };
    push_timeline(app, item, note, false);
  }
}

// ---------------------------------------------------------------------------
// Rule matching
// ---------------------------------------------------------------------------

struct GameIds {
  names: &'static [&'static str],
  substrings: &'static [&'static str],
  exes: &'static [&'static str],
}

const LOL_IDS: GameIds = GameIds {
  names: &["league of legends", "lol", "leagueclient", "league client"],
  substrings: &["league of legends"],
  exes: &["league of legends.exe"],
};
const TFT_IDS: GameIds = GameIds {
  names: &["teamfight tactics", "tft", "tft teamfight tactics", "teamfight tactics tft"],
  substrings: &["teamfight tactics"],
  exes: &["league of legends.exe"],
};
const CS2_IDS: GameIds = GameIds {
  names: &[
    "counter strike 2", "counter strike", "cs2", "cs 2", "csgo", "cs go",
    "counter strike global offensive",
  ],
  substrings: &["counter strike 2"],
  exes: &["cs2.exe"],
};
// FIX #233: recognize all Riot 2XKO / Lion client & shipping executable variants and custom titles
const TWOXKO_IDS: GameIds = GameIds {
  names: &["2xko", "lion", "project l", "riot 2xko"],
  substrings: &["2xko", "project l"],
  exes: &["lion-win64-shipping.exe", "2xko-win64-shipping.exe", "2xko.exe", "lion.exe"],
};
const FIFA_IDS: GameIds = GameIds {
  names: &[
    "ea sports fc 26", "ea sports fc 25", "ea sports fc 24", "ea sports fc",
    "fc 26", "fc 25", "fc 24", "fc26", "fc25", "fc24",
    "fifa 23", "fifa 22", "fifa 21", "fifa",
  ],
  substrings: &["ea sports fc", "fifa 2"],
  exes: &["fc26.exe", "fc25.exe", "fc24.exe", "fifa23.exe", "fifa22.exe", "fifa21.exe"],
};

const SOULS_KNOWN_EXES: &[&str] = &[
  "eldenring.exe",
  "sekiro.exe",
  "darksoulsiii.exe",
  "darksoulsremastered.exe",
  "darksoulsii.exe",
  "lop-win64-shipping.exe",
  "b1-win64-shipping.exe",
  "armoredcore6.exe",
  "nioh2.exe",
  "nioh.exe",
  "lords2-win64-shipping.exe",
  "lotf2-win64-shipping.exe",
  "wuchang-win64-shipping.exe",
  "khazan-win64-shipping.exe",
];

struct RuleHit {
  game_name: String,
  cooldown_sec: u32,
  post_delay_ms: u32,
}

fn norm_name(s: &str) -> String {
  let mut out = String::new();
  let mut gap = false;
  for c in s.chars() {
    if c.is_alphanumeric() {
      if gap && !out.is_empty() { out.push(' '); }
      gap = false;
      out.extend(c.to_lowercase());
    } else {
      gap = true;
    }
  }
  out
}

fn exe_base_lower(s: &str) -> String {
  s.trim()
    .trim_matches('"')
    .rsplit(|c: char| c == '\\' || c == '/')
    .next()
    .unwrap_or("")
    .to_ascii_lowercase()
}

fn is_souls_rule(r: &GameClipRule) -> bool {
  if r.events.iter().any(|e| e == "boss_win" || e == "boss_fail") {
    return true;
  }
  let ex = exe_base_lower(&r.exe_hint);
  if !ex.is_empty() && SOULS_KNOWN_EXES.contains(&ex.as_str()) {
    return true;
  }
  let n = norm_name(&r.game_name);
  ["elden ring", "dark souls", "sekiro", "lies of p", "black myth wukong", "bloodborne", "nioh", "lords of the fallen", "armored core", "khazan", "wuchang"]
    .iter()
    .any(|k| !n.is_empty() && n.contains(k))
}

fn is_fifa_exe(fg_exe: &str, rules: &[GameClipRule]) -> bool {
  if fg_exe.is_empty() { return false; }
  if FIFA_IDS.exes.contains(&fg_exe) { return true; }
  rules_for_game(rules, &FIFA_IDS)
    .iter()
    .any(|r| r.mode == "auto" && !r.exe_hint.is_empty() && exe_base_lower(&r.exe_hint) == fg_exe)
}

fn is_twoxko_exe(fg_exe: &str, rules: &[GameClipRule]) -> bool {
  if fg_exe.is_empty() { return false; }
  if TWOXKO_IDS.exes.contains(&fg_exe) || fg_exe.starts_with("2xko") {
    return true;
  }
  rules_for_game(rules, &TWOXKO_IDS)
    .iter()
    .any(|r| r.mode == "auto" && !r.exe_hint.is_empty() && exe_base_lower(&r.exe_hint) == fg_exe)
}

fn rules_for_game<'a>(rules: &'a [GameClipRule], ids: &GameIds) -> Vec<&'a GameClipRule> {
  let by_name: Vec<&'a GameClipRule> = rules
    .iter()
    .filter(|r| {
      let n = norm_name(&r.game_name);
      !n.is_empty()
        && (ids.names.iter().any(|x| *x == n.as_str())
          || ids.substrings.iter().any(|sub| n.contains(sub)))
    })
    .collect();
  if !by_name.is_empty() || ids.exes.is_empty() {
    return by_name;
  }
  rules
    .iter()
    .filter(|r| {
      let ex = exe_base_lower(&r.exe_hint);
      !norm_name(&r.game_name).is_empty() && !ex.is_empty() && ids.exes.contains(&ex.as_str())
    })
    .collect()
}

fn rule_allows_event(rules: &[GameClipRule], ids: &GameIds, event_key: &str) -> Option<RuleHit> {
  rules_for_game(rules, ids)
    .into_iter()
    .find(|r| r.mode == "auto" && r.events.iter().any(|e| e == event_key))
    .map(|r| RuleHit {
      game_name: r.game_name.clone(),
      cooldown_sec: r.cooldown_sec.max(1),
      post_delay_ms: r.post_delay_ms,
    })
}

fn rule_allows_2xko(rules: &[GameClipRule]) -> Option<RuleHit> {
  rules_for_game(rules, &TWOXKO_IDS)
    .into_iter()
    .find(|r| {
      r.mode == "auto"
        && (r.events.is_empty() || r.events.iter().any(|e| e == "combo20" || e.contains("combo")))
    })
    .map(|r| RuleHit {
      game_name: r.game_name.clone(),
      cooldown_sec: r.cooldown_sec.max(1),
      post_delay_ms: r.post_delay_ms,
    })
}

fn has_auto_rule(rules: &[GameClipRule], ids: &GameIds) -> bool {
  rules_for_game(rules, ids).iter().any(|r| r.mode == "auto" && !r.events.is_empty())
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn sync_outplayed_rules(window: Window, app: AppHandle, rules: Vec<GameClipRule>) -> Result<usize, String> {
  assert_trusted_window(&window)?;
  let n = rules.len();
  with_perf(&app, move |g| { g.rules = rules; });
  Ok(n)
}

#[tauri::command]
pub async fn simulate_game_event(
  window: Window,
  app: AppHandle,
  game_name: String,
  event_key: String,
  event_label: String,
) -> Result<String, String> {
  assert_trusted_window(&window)?;
  let h = app.clone();
  let gn = game_name.clone();
  let el = event_label.clone();
  tauri::async_runtime::spawn_blocking(move || {
    record_and_fire_highlight(&h, &gn, &event_key, &el, 200);
  })
  .await
  .map_err(|e| e.to_string())?;
  let note = with_perf(&app, |g| g.last_clip_note.clone())
    .unwrap_or_else(|| format!("Tested [{}] {}", game_name, event_label));
  Ok(note)
}

fn install_cs2_gsi_config_sync() -> Result<String, String> {
  let x86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
  let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
  let tail = r"steamapps\common\Counter-Strike Global Offensive\game\csgo\cfg";
  let candidates = [
    PathBuf::from(&x86).join("Steam").join(tail),
    PathBuf::from(&pf).join("Steam").join(tail),
    PathBuf::from(r"D:\SteamLibrary").join(tail),
    PathBuf::from(r"E:\SteamLibrary").join(tail),
  ];
  let tok = cs2_gsi_token();
  let cfg_body = format!(
    "\"ZM Core Outplayed Auto-Clipper\"\n{{\n \"uri\" \"http://127.0.0.1:29982\"\n \"timeout\" \"5.0\"\n \"buffer\" \"0.1\"\n \"throttle\" \"0.2\"\n \"heartbeat\" \"30.0\"\n \"auth\"\n {{\n  \"token\" \"{}\"\n }}\n \"data\"\n {{\n  \"provider\" \"1\"\n  \"map\" \"1\"\n  \"round\" \"1\"\n  \"player_id\" \"1\"\n  \"player_state\" \"1\"\n  \"player_match_stats\" \"1\"\n }}\n}}\n",
    tok
  );
  for dir in candidates {
    if dir.is_dir() {
      let dest = dir.join("gamestate_integration_zmcore.cfg");
      let already_current = std::fs::read_to_string(&dest).map(|t| t == cfg_body).unwrap_or(false);
      if !already_current {
        std::fs::write(&dest, &cfg_body).map_err(|e| e.to_string())?;
      }
      return Ok(dest.to_string_lossy().to_string());
    }
  }
  Ok(String::new())
}

#[tauri::command]
pub async fn install_cs2_gsi_config(window: Window) -> Result<String, String> {
  assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(install_cs2_gsi_config_sync)
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// Process, Foreground & Per-Monitor-DPI Native Screen Crop (#233)
// ---------------------------------------------------------------------------

fn foreground_exe_lower() -> String {
  unsafe {
    let hwnd = GetForegroundWindow();
    if hwnd.is_null() { return String::new(); }
    let mut fg_pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut fg_pid);
    if fg_pid == 0 { return String::new(); }
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap.is_null() || (snap as isize) == -1 { return String::new(); }
    let mut pe: ProcessEntry32W = std::mem::zeroed();
    pe.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
    let mut out = String::new();
    if Process32FirstW(snap, &mut pe) != 0 {
      loop {
        if pe.th32_process_id == fg_pid {
          let end = pe.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(pe.sz_exe_file.len());
          out = String::from_utf16_lossy(&pe.sz_exe_file[..end]).to_ascii_lowercase();
          break;
        }
        if Process32NextW(snap, &mut pe) == 0 { break; }
      }
    }
    CloseHandle(snap);
    out
  }
}

fn is_exe_running(exe_lower: &str) -> bool {
  let mut found = false;
  unsafe {
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap.is_null() || (snap as isize) == -1 { return false; }
    let mut pe: ProcessEntry32W = std::mem::zeroed();
    pe.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
    if Process32FirstW(snap, &mut pe) != 0 {
      loop {
        let end = pe.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(pe.sz_exe_file.len());
        if String::from_utf16_lossy(&pe.sz_exe_file[..end]).to_ascii_lowercase() == exe_lower {
          found = true;
          break;
        }
        if Process32NextW(snap, &mut pe) == 0 { break; }
      }
    }
    CloseHandle(snap);
  }
  found
}

fn set_active_game(app: &AppHandle, game: &str, player: &str) {
  with_perf(app, |g| {
    g.active_game = game.to_string();
    g.active_player = player.to_string();
  });
}

fn clear_active_game(app: &AppHandle) {
  with_perf(app, |g| {
    g.active_game.clear();
    g.active_player.clear();
  });
}

fn active_game_name(app: &AppHandle) -> String {
  with_perf(app, |g| g.active_game.clone()).unwrap_or_default()
}

// FIX #233: captures the active game window's exact physical client region in Per-Monitor-DPI-aware Rust
// (with 1.6x upscale on small HUD regions and opaque 24-bit BMP encoding so Windows.Media.Ocr never sees
// DPI-shifted crops or transparent-alpha GDI bitmaps). Returns (base64_bmp, is_all_black).
fn capture_fg_region_bmp_b64(rx: f32, ry: f32, rw: f32, rh: f32) -> Option<(String, bool)> {
  unsafe {
    let fg = GetForegroundWindow();
    let (origin_x, origin_y, base_w, base_h) = if !fg.is_null() {
      let mut rc = GdiRect::default();
      let mut pt = GdiPoint::default();
      if GetClientRect(fg, &mut rc) != 0 && rc.right >= 320 && rc.bottom >= 200 && ClientToScreen(fg, &mut pt) != 0 {
        (pt.x, pt.y, rc.right, rc.bottom)
      } else {
        (0, 0, GetSystemMetrics(0).max(640), GetSystemMetrics(1).max(480))
      }
    } else {
      (0, 0, GetSystemMetrics(0).max(640), GetSystemMetrics(1).max(480))
    };

    let src_x = origin_x + ((rx.clamp(0.0, 0.98) * (base_w as f32)).round() as i32);
    let src_y = origin_y + ((ry.clamp(0.0, 0.98) * (base_h as f32)).round() as i32);
    let src_w = ((rw.clamp(0.02, 1.0) * (base_w as f32)).round() as i32).clamp(32, 2560);
    let src_h = ((rh.clamp(0.02, 1.0) * (base_h as f32)).round() as i32).clamp(24, 1440);

    // Upscale compact HUD crops ~1.5x so stylized arcade digits (2XKO / FIFA / TFT) read cleanly
    let scale = if src_h < 280 { 1.5f32 } else { 1.0f32 };
    let dst_w = ((((src_w as f32) * scale).round() as i32).clamp(48, 1920) + 3) & !3; // multiple of 4 => 0 row pad
    let dst_h = (((src_h as f32) * scale).round() as i32).clamp(32, 1200);

    let hdc_scr = GetDC(std::ptr::null_mut());
    if hdc_scr.is_null() {
      return None;
    }
    let hdc_mem = CreateCompatibleDC(hdc_scr);
    if hdc_mem.is_null() {
      ReleaseDC(std::ptr::null_mut(), hdc_scr);
      return None;
    }

    let bmi = BitmapInfoHeader {
      bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
      bi_width: dst_w,
      bi_height: dst_h, // bottom-up DIB
      bi_planes: 1,
      bi_bit_count: 32,
      bi_compression: 0,
      bi_size_image: (dst_w * dst_h * 4) as u32,
      bi_x_pels: 0,
      bi_y_pels: 0,
      bi_clr_used: 0,
      bi_clr_important: 0,
    };

    #[repr(C)]
    struct BitmapInfo32 { hdr: BitmapInfoHeader, colors: [u32; 1] }
    type CreateDibFn = unsafe extern "system" fn(*mut c_void, *const BitmapInfo32, u32, *mut *mut u8, *mut c_void, u32) -> *mut c_void;
    let gdi_w = crate::win_utils::wide_null("gdi32.dll");
    let h_gdi = GetModuleHandleW(gdi_w.as_ptr());
    let p_dib = if h_gdi.is_null() { std::ptr::null() } else { GetProcAddress(h_gdi, b"CreateDIBSection\0".as_ptr()) };
    if p_dib.is_null() {
      DeleteDC(hdc_mem);
      ReleaseDC(std::ptr::null_mut(), hdc_scr);
      return None;
    }
    let create_dib: CreateDibFn = std::mem::transmute(p_dib);
    let bmi32 = BitmapInfo32 { hdr: bmi, colors: [0] };
    let mut bits_ptr: *mut u8 = std::ptr::null_mut();
    let hbmp = create_dib(hdc_mem, &bmi32, 0, &mut bits_ptr, std::ptr::null_mut(), 0);
    if hbmp.is_null() || bits_ptr.is_null() {
      if !hbmp.is_null() { DeleteObject(hbmp); }
      DeleteDC(hdc_mem);
      ReleaseDC(std::ptr::null_mut(), hdc_scr);
      return None;
    }

    let old_obj = SelectObject(hdc_mem, hbmp);
    let _ = SetStretchBltMode(hdc_mem, HALFTONE_BLT);
    let blt_ok = StretchBlt(
      hdc_mem, 0, 0, dst_w, dst_h,
      hdc_scr, src_x, src_y, src_w, src_h,
      SRCCOPY,
    );
    let _ = GdiFlush();

    let mut result: Option<(String, bool)> = None;
    if blt_ok != 0 {
      let px_count = (dst_w as usize) * (dst_h as usize);
      let src_slice = std::slice::from_raw_parts(bits_ptr, px_count * 4);
      let rgb_bytes = px_count * 3;
      let file_size = 54 + rgb_bytes;
      let mut bmp = Vec::with_capacity(file_size);

      // 14-byte BITMAPFILEHEADER
      bmp.extend_from_slice(b"BM");
      bmp.extend_from_slice(&(file_size as u32).to_le_bytes());
      bmp.extend_from_slice(&0u32.to_le_bytes());
      bmp.extend_from_slice(&54u32.to_le_bytes());

      // 40-byte BITMAPINFOHEADER (24-bpp opaque RGB)
      bmp.extend_from_slice(&40u32.to_le_bytes());
      bmp.extend_from_slice(&dst_w.to_le_bytes());
      bmp.extend_from_slice(&dst_h.to_le_bytes());
      bmp.extend_from_slice(&1u16.to_le_bytes());
      bmp.extend_from_slice(&24u16.to_le_bytes());
      bmp.extend_from_slice(&0u32.to_le_bytes());
      bmp.extend_from_slice(&(rgb_bytes as u32).to_le_bytes());
      bmp.extend_from_slice(&[0u8; 16]);

      let mut non_black = 0usize;
      for px in src_slice.chunks_exact(4) {
        let b = px[0];
        let g = px[1];
        let r = px[2];
        if (r as u16) + (g as u16) + (b as u16) > 12 {
          non_black += 1;
        }
        bmp.push(b);
        bmp.push(g);
        bmp.push(r);
      }
      let is_black = non_black * 200 < px_count; // <0.5% non-black pixels => exclusive fullscreen black frame
      result = Some((b64_encode_fast(&bmp), is_black));
    }

    SelectObject(hdc_mem, old_obj);
    DeleteObject(hbmp);
    DeleteDC(hdc_mem);
    ReleaseDC(std::ptr::null_mut(), hdc_scr);
    result
  }
}

// Sandboxed in-memory WinRT Windows.Media.Ocr worker (zero csc.exe compilation, zero screen access needed)
const OCR_WORKER_PS: &str = r#"
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType = WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Foundation, ContentType = WindowsRuntime]
$null = [Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Foundation, ContentType = WindowsRuntime]
$null = [Windows.Storage.Streams.DataWriter, Windows.Foundation, ContentType = WindowsRuntime]
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
  $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
})[0]
function Await-Op($op, $t) { $asTask.MakeGenericMethod($t).Invoke($null, @($op)).GetAwaiter().GetResult() }
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage([Windows.Globalization.Language]::new('en-US'))
if (-not $engine) { $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages() }
if (-not $engine) { [Console]::Out.WriteLine('ERR:NO_OCR'); exit 1 }
[Console]::Out.WriteLine('READY')
[Console]::Out.Flush()
while ($true) {
  $line = [Console]::In.ReadLine()
  if ($null -eq $line -or $line -eq 'QUIT') { break }
  try {
    if (-not $line.StartsWith('B64:')) { [Console]::Out.WriteLine('OK:'); [Console]::Out.Flush(); continue }
    $bytes = [Convert]::FromBase64String($line.Substring(4))
    $ras = New-Object Windows.Storage.Streams.InMemoryRandomAccessStream
    $dw = New-Object Windows.Storage.Streams.DataWriter($ras.GetOutputStreamAt(0))
    $dw.WriteBytes($bytes)
    $null = $dw.StoreAsync().GetAwaiter().GetResult()
    $dw.DetachStream() | Out-Null
    $dw.Dispose()
    $ras.Seek(0)
    $dec = Await-Op ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($ras)) ([Windows.Graphics.Imaging.BitmapDecoder])
    $sbmp = Await-Op ($dec.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
    $res = Await-Op ($engine.RecognizeAsync($sbmp)) ([Windows.Media.Ocr.OcrResult])
    $sbmp.Dispose()
    $ras.Dispose()
    $txt = ($res.Text -replace '[\r\n]+', ' ').Trim()
    [Console]::Out.WriteLine('OK:' + $txt)
    [Console]::Out.Flush()
  } catch {
    [Console]::Out.WriteLine('OK:')
    [Console]::Out.Flush()
  }
}
"#;

struct OcrWorker {
  child: Child,
  stdin: ChildStdin,
  stdout: BufReader<ChildStdout>,
  black_streak: u32,
}

impl OcrWorker {
  fn spawn() -> Option<Self> {
    let mut child = clean_command(SYS32_POWERSHELL)
      .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", OCR_WORKER_PS])
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::null())
      .creation_flags(NO_WIN)
      .spawn()
      .ok()?;
    assign_child_to_worker_job(&child);
    let stdin = child.stdin.take()?;
    let mut stdout = BufReader::new(child.stdout.take()?);
    let mut ready = String::new();
    stdout.read_line(&mut ready).ok()?;
    if !ready.trim().eq_ignore_ascii_case("READY") {
      let _ = child.kill();
      return None;
    }
    Some(Self { child, stdin, stdout, black_streak: 0 })
  }

  fn ocr_region(&mut self, rx: f32, ry: f32, rw: f32, rh: f32) -> Option<String> {
    let (b64, is_black) = capture_fg_region_bmp_b64(rx, ry, rw, rh)?;
    if is_black {
      self.black_streak = self.black_streak.saturating_add(1);
      return Some(String::new());
    }
    self.black_streak = 0;
    self.stdin.write_all(b"B64:").ok()?;
    self.stdin.write_all(b64.as_bytes()).ok()?;
    self.stdin.write_all(b"\n").ok()?;
    self.stdin.flush().ok()?;
    let mut line = String::new();
    let n = self.stdout.read_line(&mut line).ok()?;
    if n == 0 { return None; }
    line.trim().strip_prefix("OK:").map(|s| s.to_string())
  }
}

impl Drop for OcrWorker {
  fn drop(&mut self) {
    let _ = self.stdin.write_all(b"QUIT\n");
    let _ = self.stdin.flush();
    let _ = self.child.kill();
  }
}

// ---------------------------------------------------------------------------
// FIX #202 / #233: 2XKO 20+ Hit Combo Auto-Clip
// ---------------------------------------------------------------------------

struct TwoXkoTracker {
  peak_combo: u32,
  reached_20_at: Option<Instant>,
  last_combo_seen: Instant,
  last_fire: Option<Instant>,
  warned_fullscreen: bool,
}

impl TwoXkoTracker {
  fn new() -> Self {
    Self {
      peak_combo: 0,
      reached_20_at: None,
      last_combo_seen: Instant::now(),
      last_fire: None,
      warned_fullscreen: false,
    }
  }

  fn is_hit_token(w: &str) -> bool {
    matches!(
      w,
      "hit" | "hits" | "h1t" | "h1ts" | "hlt" | "hlts" | "hiis" | "h1is" | "htis" | "hts" | "hit5" | "combo" | "cmbo"
    )
  }

  fn is_damage_token(w: &str) -> bool {
    matches!(w, "dmg" | "damage" | "total" | "max" | "fps" | "ms" | "ping")
  }

  fn parse_combo_num(s: &str) -> Option<u32> {
    let fixed: String = s
      .chars()
      .map(|c| match c {
        'o' | 'O' => '0',
        _ => c,
      })
      .collect();
    let n = fixed.parse::<u32>().ok()?;
    if (2..=199).contains(&n) { Some(n) } else { None }
  }

  pub(crate) fn parse_max_hits(text: &str) -> u32 {
    let low = text.to_ascii_lowercase();
    let mut best = 0u32;
    let tokens: Vec<&str> = low
      .split(|c: char| !c.is_ascii_alphanumeric())
      .filter(|s| !s.is_empty())
      .collect();

    for i in 0..tokens.len() {
      let tok = tokens[i];
      if Self::is_hit_token(tok) {
        // Pattern 1: "<24> HITS"
        if i > 0 {
          if let Some(n) = Self::parse_combo_num(tokens[i - 1]) {
            best = best.max(n);
          } else if i >= 2 && tokens[i - 1].len() == 1 {
            if let Some(n) = Self::parse_combo_num(tokens[i - 2]) {
              best = best.max(n);
            }
          }
        }
        // Pattern 2: "HITS <24>" (common when stylized label sits above or left of digits)
        if i + 1 < tokens.len() {
          let next_is_dmg = i + 2 < tokens.len() && Self::is_damage_token(tokens[i + 2]);
          if !next_is_dmg {
            if let Some(n) = Self::parse_combo_num(tokens[i + 1]) {
              best = best.max(n);
            }
          }
        }
      } else {
        // Pattern 3: joined "24hits" or "hits24"
        let letters: String = tok.chars().filter(|c| c.is_ascii_alphabetic()).collect();
        let digits: String = tok.chars().filter(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && Self::is_hit_token(&letters) {
          if let Some(n) = Self::parse_combo_num(&digits) {
            best = best.max(n);
          }
        }
      }
    }
    best
  }

  fn fire_combo(&mut self, app: &AppHandle, rule: &RuleHit, peak: u32) {
    let cooled = self
      .last_fire
      .map(|t| t.elapsed() >= Duration::from_secs(rule.cooldown_sec as u64))
      .unwrap_or(true);
    self.peak_combo = 0;
    self.reached_20_at = None;
    if !cooled {
      return;
    }
    self.last_fire = Some(Instant::now());
    let h = app.clone();
    let gname = rule.game_name.clone();
    let delay = rule.post_delay_ms;
    std::thread::spawn(move || {
      record_and_fire_highlight(&h, &gname, "combo20", &format!("2XKO {} Hit Combo!", peak), delay);
    });
  }

  fn tick(&mut self, app: &AppHandle, ocr: &mut OcrWorker, rules: &[GameClipRule]) {
    let Some(rule) = rule_allows_2xko(rules) else { return; };
    set_active_game(app, "2XKO", "20+ Combo Watch");

    let left = ocr.ocr_region(0.01, 0.16, 0.35, 0.44).unwrap_or_default();
    let right = ocr.ocr_region(0.64, 0.16, 0.35, 0.44).unwrap_or_default();

    if ocr.black_streak >= 10 && !self.warned_fullscreen {
      self.warned_fullscreen = true;
      let msg = "2XKO returned black frames (Exclusive Fullscreen). Switch 2XKO Video to Borderless Windowed for Auto-Clip.";
      crate::perf_clips::clip_log(msg);
      with_perf(app, |g| { g.last_clip_note = msg.to_string(); });
      return;
    } else if ocr.black_streak == 0 {
      self.warned_fullscreen = false;
    }

    let hits = Self::parse_max_hits(&left).max(Self::parse_max_hits(&right));

    if hits >= 2 {
      // If we already peaked at 20+ hits and the combo reset down to a fresh smaller combo (e.g. 24 -> 3), fire now!
      if self.peak_combo >= 20 && hits + 4 < self.peak_combo {
        let finished_peak = self.peak_combo;
        self.fire_combo(app, &rule, finished_peak);
        self.peak_combo = hits;
        self.last_combo_seen = Instant::now();
        return;
      }

      if hits > self.peak_combo {
        if hits >= 20 && self.peak_combo < 20 {
          self.reached_20_at = Some(Instant::now());
          crate::perf_clips::clip_log(&format!("2XKO 20+ combo threshold reached ({} hits) — waiting for combo ender", hits));
        }
        self.peak_combo = hits;
      }
      self.last_combo_seen = Instant::now();

      // Safety cap: if a super/cinematic keeps extending past 12s after reaching 20 hits, save before replay buffer rolls off
      if self.peak_combo >= 20 {
        if let Some(t20) = self.reached_20_at {
          if t20.elapsed() >= Duration::from_secs(12) {
            let peak = self.peak_combo;
            self.fire_combo(app, &rule, peak);
          }
        }
      }
      return;
    }

    if self.peak_combo >= 20 && self.last_combo_seen.elapsed() >= Duration::from_millis(1250) {
      let peak = self.peak_combo;
      self.fire_combo(app, &rule, peak);
    } else if self.last_combo_seen.elapsed() >= Duration::from_millis(2600) {
      self.peak_combo = 0;
      self.reached_20_at = None;
    }
  }
}

// ---------------------------------------------------------------------------
// FIX #203: TFT 3-Star 4-Cost & 5-Cost Only + Next Combat Round
// ---------------------------------------------------------------------------

struct TftStarTracker {
  high_cost_names: Vec<String>,
  names_loaded: bool,
  local_player_norm: String,
  player_checked_at: Option<Instant>,
  star_up_at: Option<Instant>,
  star_up_stage: String,
  star_up_champ: String,
  saw_combat_after_star: bool,
  last_fire: Option<Instant>,
}

impl TftStarTracker {
  fn new() -> Self {
    Self {
      high_cost_names: Vec::new(),
      names_loaded: false,
      local_player_norm: String::new(),
      player_checked_at: None,
      star_up_at: None,
      star_up_stage: String::new(),
      star_up_champ: String::new(),
      saw_combat_after_star: false,
      last_fire: None,
    }
  }

  fn load_high_cost_champions_once(&mut self) {
    if self.names_loaded { return; }
    self.names_loaded = true;
    if let Some(vers) = curl_get_json_ext("https://ddragon.leagueoflegends.com/api/versions.json") {
      if let Some(latest) = vers.as_array().and_then(|a| a.first()).and_then(|x| x.as_str()) {
        let safe_ver: String = latest.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '-').take(24).collect();
        if !safe_ver.is_empty() {
          let url = format!("https://ddragon.leagueoflegends.com/cdn/{}/data/en_US/tft-champion.json", safe_ver);
          if let Some(root) = curl_get_json_ext(&url) {
            if let Some(map) = root.get("data").and_then(|d| d.as_object()) {
              for (_, v) in map {
                let tier = v.get("tier").and_then(|t| t.as_u64()).unwrap_or(0);
                if tier == 4 || tier == 5 {
                  if let Some(nm) = v.get("name").and_then(|n| n.as_str()) {
                    let cl = norm_name(nm);
                    if cl.len() >= 3 && !self.high_cost_names.contains(&cl) {
                      self.high_cost_names.push(cl);
                    }
                  }
                }
              }
            }
          }
        }
      }
    }
  }

  fn parse_stage(txt: &str) -> Option<String> {
    for tok in txt.split_whitespace() {
      let clean = tok.trim_matches(|c: char| !c.is_ascii_digit() && c != '-');
      if let Some((a, b)) = clean.split_once('-') {
        if let (Ok(s), Ok(r)) = (a.parse::<u32>(), b.parse::<u32>()) {
          if (1..=8).contains(&s) && (1..=7).contains(&r) {
            return Some(format!("{}-{}", s, r));
          }
        }
      }
    }
    None
  }

  fn tick(&mut self, app: &AppHandle, ocr: &mut OcrWorker, rules: &[GameClipRule]) {
    let Some(rule) = rule_allows_event(rules, &TFT_IDS, "tft_3star_45") else { return; };
    self.load_high_cost_champions_once();
    set_active_game(app, "Teamfight Tactics", "3★ 4/5-Cost Watch");

    let stage_txt = ocr.ocr_region(0.38, 0.0, 0.24, 0.07).unwrap_or_default();
    let cur_stage = Self::parse_stage(&stage_txt).unwrap_or_default();

    if let Some(started) = self.star_up_at {
      let elapsed_sec = started.elapsed().as_secs() as u32;
      if !cur_stage.is_empty() && !self.star_up_stage.is_empty() && cur_stage != self.star_up_stage {
        if !self.saw_combat_after_star {
          self.saw_combat_after_star = true;
          return;
        }
        let clip_len = (elapsed_sec + 10).clamp(45, 180);
        let champ = self.star_up_champ.clone();
        self.star_up_at = None;
        self.saw_combat_after_star = false;
        self.last_fire = Some(Instant::now());
        let h = app.clone();
        std::thread::spawn(move || {
          record_and_fire_highlight_with_trim(
            &h,
            &rule.game_name,
            "tft_3star_45",
            &format!("TFT 3★ {} + Round", champ),
            800,
            Some(clip_len),
          );
        });
        return;
      }
      if elapsed_sec >= 95 {
        let champ = self.star_up_champ.clone();
        self.star_up_at = None;
        self.saw_combat_after_star = false;
        self.last_fire = Some(Instant::now());
        let h = app.clone();
        std::thread::spawn(move || {
          record_and_fire_highlight_with_trim(
            &h,
            &rule.game_name,
            "tft_3star_45",
            &format!("TFT 3★ {} + Round", champ),
            500,
            Some(105),
          );
        });
      }
      return;
    }

    // FIX #203 (Fail 7b): scan TFT left chat/combine log + right round-event banner strip and filter by local Riot player name when available
    if self.player_checked_at.map(|t| t.elapsed() >= Duration::from_secs(30)).unwrap_or(true) {
      self.player_checked_at = Some(Instant::now());
      if let Some(val) = curl_lol_local("activeplayername") {
        if let Some(raw_nm) = val.as_str() {
          let base = raw_nm.split('#').next().unwrap_or(raw_nm).trim();
          let cl = norm_name(base);
          if cl.len() >= 3 { self.local_player_norm = cl; }
        }
      }
    }
    let chat_feed = ocr.ocr_region(0.00, 0.48, 0.38, 0.40).unwrap_or_default();
    let right_feed = ocr.ocr_region(0.72, 0.16, 0.28, 0.48).unwrap_or_default();
    let has_3star_glyph = |raw: &str, normed: &str| -> bool {
      raw.contains("\u{2605}\u{2605}\u{2605}")
        || raw.contains("\u{2606}\u{2606}\u{2606}")
        || raw.contains("***")
        || raw.contains("3*")
        || normed.contains("3 star")
        || normed.contains("three star")
    };
    let chat_norm = norm_name(&chat_feed);
    let right_norm = norm_name(&right_feed);
    let chat_hit = has_3star_glyph(&chat_feed, &chat_norm)
      && (self.local_player_norm.is_empty() || chat_norm.contains(&self.local_player_norm));
    let right_hit = has_3star_glyph(&right_feed, &right_norm);
    if !chat_hit && !right_hit { return; }
    let feed_norm = if right_hit && !chat_hit {
      right_norm
    } else if chat_hit && !right_hit {
      chat_norm
    } else {
      format!("{} {}", chat_norm, right_norm)
    };

    let matched = self.high_cost_names.iter().find(|nm| feed_norm.contains(nm.as_str())).cloned();
    if let Some(champ_nm) = matched {
      let cooled = self.last_fire.map(|t| t.elapsed() >= Duration::from_secs(rule.cooldown_sec.max(20) as u64)).unwrap_or(true);
      if cooled {
        crate::perf_clips::clip_log(&format!("TFT 3-star 4/5-cost detected: {} at stage {}", champ_nm, cur_stage));
        self.star_up_at = Some(Instant::now());
        self.star_up_stage = cur_stage;
        self.star_up_champ = champ_nm;
        self.saw_combat_after_star = false;
      }
    }
  }
}

// ---------------------------------------------------------------------------
// FIX #207: EA FC / FIFA Goal Auto-Clip (Both Sides)
// ---------------------------------------------------------------------------

struct FifaGoalTracker {
  banner_fired: bool,
  last_score: Option<(u32, u32)>,
  pending_score: Option<(u32, u32)>,
  last_fire: Option<Instant>,
}

impl FifaGoalTracker {
  fn new() -> Self {
    Self { banner_fired: false, last_score: None, pending_score: None, last_fire: None }
  }

  fn reset(&mut self) {
    self.banner_fired = false;
    self.last_score = None;
    self.pending_score = None;
  }

  fn parse_scoreboard(txt: &str) -> Option<(u32, u32)> {
    let low = txt.to_ascii_lowercase();
    if low.contains("settings") || low.contains("objectives") || low.contains("ultimate team") || low.contains("kick off") {
      return None;
    }
    let has_clock = txt.contains(':') || txt.contains('\'') || low.contains("45+") || low.contains("90+");
    let tokens: Vec<&str> = txt.split_whitespace().collect();

    for t in &tokens {
      let clean = t.trim_matches(|c: char| !c.is_ascii_digit() && c != '-');
      if let Some((a_s, b_s)) = clean.split_once('-') {
        if let (Ok(a), Ok(b)) = (a_s.parse::<u32>(), b_s.parse::<u32>()) {
          if a <= 15 && b <= 15 {
            return Some((a, b));
          }
        }
      }
    }

    for w in tokens.windows(3) {
      if w[1] == "-" || w[1] == "–" {
        if let (Ok(a), Ok(b)) = (w[0].parse::<u32>(), w[2].parse::<u32>()) {
          if a <= 15 && b <= 15 {
            return Some((a, b));
          }
        }
      }
    }

    if has_clock {
      for w in tokens.windows(2) {
        if !w[0].contains(':') && !w[1].contains(':') {
          if let (Ok(a), Ok(b)) = (w[0].parse::<u32>(), w[1].parse::<u32>()) {
            if a <= 15 && b <= 15 {
              return Some((a, b));
            }
          }
        }
      }
    }
    None
  }

  fn is_goal_banner(txt: &str) -> bool {
    let low = norm_name(txt);
    if low.is_empty() { return false; }
    for bad in ["goalkeeper", "goal keeper", "goal kick", "goal line", "goals scored", "expected goals", "own goals", "match facts"] {
      if low.contains(bad) { return false; }
    }
    low == "goal"
      || low.starts_with("goal ")
      || low.ends_with(" goal")
      || low.contains("own goal")
      || low.contains("penalty goal")
  }

  fn tick(&mut self, app: &AppHandle, ocr: &mut OcrWorker, rules: &[GameClipRule]) {
    let Some(rule) = rule_allows_event(rules, &FIFA_IDS, "goal_both") else { return; };
    set_active_game(app, &rule.game_name, "Goal Watch (Both Sides)");

    let sb_txt = ocr.ocr_region(0.01, 0.01, 0.34, 0.14).unwrap_or_default();
    let banner_txt = ocr.ocr_region(0.18, 0.28, 0.64, 0.34).unwrap_or_default();
    let banner_hit = Self::is_goal_banner(&banner_txt);

    let cooldown_sec = rule.cooldown_sec.max(18) as u64;
    let cooled = self.last_fire.map(|t| t.elapsed() >= Duration::from_secs(cooldown_sec)).unwrap_or(true);

    if let Some((a, b)) = Self::parse_scoreboard(&sb_txt) {
      match self.last_score {
        None => {
          self.last_score = Some((a, b));
          self.pending_score = None;
        }
        Some((pa, pb)) => {
          let prev_sum = pa + pb;
          let cur_sum = a + b;
          if cur_sum == prev_sum + 1 && (a == pa + 1 || b == pb + 1) {
            if banner_hit || self.pending_score == Some((a, b)) {
              self.last_score = Some((a, b));
              self.pending_score = None;
              // The goal banner may already have saved this goal before the scoreboard came back.
              let already_saved = self.banner_fired
                && self.last_fire.map(|t| t.elapsed() < Duration::from_secs(90)).unwrap_or(false);
              self.banner_fired = false;
              if cooled && !already_saved {
                self.last_fire = Some(Instant::now());
                let lbl = format!("Goal Scored ({} - {})", a, b);
                let h = app.clone();
                std::thread::spawn(move || {
                  record_and_fire_highlight(&h, &rule.game_name, "goal_both", &lbl, rule.post_delay_ms);
                });
              }
            } else {
              self.pending_score = Some((a, b));
            }
            return;
          } else if a == 0 && b == 0 && prev_sum > 0 {
            self.last_score = Some((0, 0));
            self.pending_score = None;
          } else if (a, b) == (pa, pb) {
            self.pending_score = None;
          } else if self.pending_score == Some((a, b)) {
            // Same new score twice in a row: a goal was missed, so catch up instead of getting stuck.
            self.last_score = Some((a, b));
            self.pending_score = None;
          } else {
            self.pending_score = Some((a, b));
          }
        }
      }
    }

    if banner_hit && cooled {
      self.last_fire = Some(Instant::now());
      self.banner_fired = true;
      let h = app.clone();
      std::thread::spawn(move || {
        record_and_fire_highlight(&h, &rule.game_name, "goal_both", "Goal Scored (Banner)", rule.post_delay_ms);
      });
    }
  }
}

// ---------------------------------------------------------------------------
// FIX #204: Souls Full Boss Fight Recorder
// ---------------------------------------------------------------------------

struct SoulsBossTracker {
  cand: String,
  cand_since: Option<Instant>,
  missing: u32,
  recording: bool,
  active_rule_name: String,
  active_exe: String,
  started_at: Option<Instant>,
}

impl SoulsBossTracker {
  fn new() -> Self {
    Self { cand: String::new(), cand_since: None, missing: 0, recording: false, active_rule_name: String::new(), active_exe: String::new(), started_at: None }
  }

  // Sekiro draws the boss name top left, Armored Core VI top centre, the others bottom centre.
  fn boss_region(exe: &str) -> (f32, f32, f32, f32) {
    match exe {
      "sekiro.exe" => (0.02, 0.03, 0.40, 0.15),
      "armoredcore6.exe" => (0.20, 0.02, 0.60, 0.15),
      _ => (0.24, 0.72, 0.52, 0.16),
    }
  }

  fn shares_word(a: &str, b: &str) -> bool {
    let na = norm_name(a);
    let nb = norm_name(b);
    let words_b: Vec<&str> = nb.split(' ').collect();
    let hit = na.split(' ').any(|w| w.len() >= 4 && words_b.contains(&w));
    hit
  }

  // A boss name is short and stays on screen. Subtitles and item pop-ups do not.
  fn boss_name_confirmed(&mut self, raw: &str) -> bool {
    let txt = raw
      .split_whitespace()
      .filter(|w| !w.chars().any(|c| c.is_ascii_digit()))
      .collect::<Vec<_>>()
      .join(" ");
    let letters = txt.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let looks_like_name = letters >= 5
      && txt.split_whitespace().count() <= 7
      && !raw.chars().any(|c| matches!(c, '?' | '!' | '[' | ']' | ':'))
      && !txt.ends_with('.')
      && !txt.contains(". ")
      && !txt.to_ascii_lowercase().contains("press ");
    if !looks_like_name {
      self.cand.clear();
      self.cand_since = None;
      return false;
    }
    if self.cand_since.is_none() || !Self::shares_word(&self.cand, &txt) {
      self.cand = txt;
      self.cand_since = Some(Instant::now());
      return false;
    }
    self.cand_since.map(|t| t.elapsed() >= Duration::from_millis(2500)).unwrap_or(false)
  }

  fn is_victory_text(low: &str) -> bool {
    [
      "great enemy felled",
      "demigod felled",
      "legend felled",
      "god slain",
      "enemy felled",
      "shinobi execution",
      "immortality severed",
      "heir of fire destroyed",
      "lord of cinder fallen",
      "victory achieved",
      "nightmare slain",
      "prey slaughtered",
      "ergo released",
      "target destroyed",
    ]
    .iter()
    .any(|p| low.contains(p))
  }

  fn is_death_text(low: &str) -> bool {
    low.contains("you died") || (low.contains("death") && low.len() <= 16)
  }

  fn stop_active(&mut self, app: &AppHandle, event_key: &str, outcome_label: &str) {
    if !self.recording { return; }
    let backend = with_perf(app, |g| g.clip_backend.clone()).unwrap_or_else(|| "nvidia".into());
    let chord = toggle_record_chord_sync(&backend);
    let dur_s = self.started_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
    let gname = self.active_rule_name.clone();
    self.recording = false;
    self.started_at = None;
    self.active_exe.clear();
    self.cand.clear();
    self.cand_since = None;
    self.missing = 0;
    let label = format!("{} ({}s)", outcome_label, dur_s);
    let item = ClipTimelineEvent {
      time_label: now_hhmmss(),
      game_name: gname.clone(),
      event_key: event_key.to_string(),
      event_label: label.clone(),
      backend: format!("Stopped {}", chord),
    };
    push_timeline(app, item, format!("Saved [{}] {} via {}", gname, label, chord), true);
  }

  fn tick(&mut self, app: &AppHandle, ocr: &mut OcrWorker, rules: &[GameClipRule], fg_exe: &str) {
    if self.recording && fg_exe != self.active_exe && !is_exe_running(&self.active_exe) {
      self.stop_active(app, "boss_fail", "Boss Recording Stopped (Game Closed)");
      return;
    }

    let matched_rule = rules.iter().find(|r| {
      r.mode == "auto"
        && is_souls_rule(r)
        && ((!r.exe_hint.is_empty() && exe_base_lower(&r.exe_hint) == fg_exe)
          || (r.exe_hint.is_empty() && SOULS_KNOWN_EXES.contains(&fg_exe)))
    });
    let Some(rule) = matched_rule else { return; };

    set_active_game(app, &rule.game_name, if self.recording { "Recording Boss" } else { "Boss Arena Watch" });

    if !self.recording {
      let (bx, by, bw, bh) = Self::boss_region(fg_exe);
      let boss_txt = ocr.ocr_region(bx, by, bw, bh).unwrap_or_default();
      if self.boss_name_confirmed(&boss_txt) {
        let backend = with_perf(app, |g| g.clip_backend.clone()).unwrap_or_else(|| "nvidia".into());
        let chord = toggle_record_chord_sync(&backend);
        self.recording = true;
        self.missing = 0;
        self.active_rule_name = rule.game_name.clone();
        self.active_exe = fg_exe.to_string();
        self.started_at = Some(Instant::now());
        crate::perf_clips::clip_log(&format!("Souls Boss Fight START ({}): {}", rule.game_name, chord));
        with_perf(app, |g| {
          g.last_clip_note = format!("Recording [{}] boss fight ({})", rule.game_name, chord);
        });
      }
      return;
    }

    // Stops the recording when the boss bar is gone, even if this game's end text is not recognised.
    let (bx, by, bw, bh) = Self::boss_region(fg_exe);
    let bar_txt = ocr.ocr_region(bx, by, bw, bh).unwrap_or_default();
    if Self::shares_word(&self.cand, &bar_txt) {
      self.missing = 0;
    } else {
      self.missing = self.missing.saturating_add(1);
    }
    if self.missing >= 45 {
      self.stop_active(app, "boss_end", "Boss Fight Ended");
      return;
    }

    let center = ocr.ocr_region(0.22, 0.36, 0.56, 0.24).unwrap_or_default().to_ascii_lowercase();
    if Self::is_victory_text(&center) {
      if rule.events.iter().any(|e| e == "boss_win") {
        std::thread::sleep(Duration::from_millis(2200));
        self.stop_active(app, "boss_win", "Boss Defeated");
      } else {
        self.stop_active(app, "boss_win", "Boss Ended");
      }
      return;
    }
    if Self::is_death_text(&center) {
      if rule.events.iter().any(|e| e == "boss_fail") {
        std::thread::sleep(Duration::from_millis(1800));
        self.stop_active(app, "boss_fail", "Boss Attempt (YOU DIED)");
      } else {
        self.stop_active(app, "boss_fail", "Boss Attempt Ended");
      }
      return;
    }

    if self.started_at.map(|t| t.elapsed() >= Duration::from_secs(720)).unwrap_or(false) {
      self.stop_active(app, "boss_fail", "Boss Recording Max Length (12m)");
    }
  }
}

fn curl_get_json_ext(url: &str) -> Option<serde_json::Value> {
  let body = secure_curl_get(url, 6, 4 * 1024 * 1024, 2, "ZMCore/3.3").ok()?;
  serde_json::from_str(&body).ok()
}

// ---------------------------------------------------------------------------
// LoL Live Client API + Authenticated CS2 GSI Listener
// ---------------------------------------------------------------------------

fn curl_lol_local(endpoint: &str) -> Option<serde_json::Value> {
  if endpoint.chars().any(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '-') {
    return None;
  }
  let url = format!("https://127.0.0.1:2999/liveclientdata/{}", endpoint);
  let child = clean_command(SYS32_CURL)
    .args([
      "-s",
      "-k",
      "--noproxy",
      "*",
      "--max-redirs",
      "0",
      "--max-time",
      "2",
      "--max-filesize",
      "4194304",
      "--",
      url.as_str(),
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .creation_flags(NO_WIN)
    .spawn()
    .ok()?;
  assign_child_to_network_job(&child);
  let out = child.wait_with_output().ok()?;
  if !out.status.success() || out.stdout.is_empty() { return None; }
  serde_json::from_slice(&out.stdout).ok()
}

fn insert_alias(set: &mut HashSet<String>, raw: &str) {
  let t = raw.trim().to_lowercase();
  if t.is_empty() { return; }
  let base = t.split('#').next().unwrap_or("").trim().to_string();
  if !base.is_empty() { set.insert(base); }
  set.insert(t);
}

fn matches_alias(aliases: &HashSet<String>, raw: &str) -> bool {
  let t = raw.trim().to_lowercase();
  if t.is_empty() { return false; }
  if aliases.contains(&t) { return true; }
  let base = t.split('#').next().unwrap_or("").trim();
  !base.is_empty() && aliases.contains(base)
}

fn json_str<'a>(v: &'a serde_json::Value, pointer: &str) -> &'a str {
  v.pointer(pointer).and_then(|x| x.as_str()).unwrap_or("")
}

fn json_i64(v: &serde_json::Value, pointer: &str) -> i64 {
  v.pointer(pointer).and_then(|x| x.as_i64()).unwrap_or(0)
}

fn find_header_end(data: &[u8]) -> Option<usize> {
  data.windows(4).position(|w| w == b"\r\n\r\n")
}

fn validate_gsi_headers_and_len(header: &[u8]) -> Option<usize> {
  let txt = String::from_utf8_lossy(header);
  let mut lines = txt.split("\r\n");
  let req_line = lines.next().unwrap_or("");
  if !req_line.starts_with("POST ") {
    return None;
  }
  let mut content_len: Option<usize> = None;
  for line in lines {
    if let Some((name, value)) = line.split_once(':') {
      let n = name.trim();
      let v = value.trim();
      if n.eq_ignore_ascii_case("origin") || n.eq_ignore_ascii_case("sec-fetch-site") {
        return None;
      }
      if n.eq_ignore_ascii_case("host") {
        let h = v.to_ascii_lowercase();
        if h != "127.0.0.1:29982" && h != "127.0.0.1" && h != "localhost:29982" && h != "localhost" {
          return None;
        }
      }
      if n.eq_ignore_ascii_case("content-length") {
        content_len = v.parse::<usize>().ok();
      }
    }
  }
  content_len
}

fn read_http_body(stream: &mut TcpStream) -> Option<Vec<u8>> {
  if !stream.peer_addr().map(|a| a.ip().is_loopback()).unwrap_or(false) {
    return None;
  }
  stream.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
  let deadline = Instant::now() + Duration::from_secs(4);
  let mut data: Vec<u8> = Vec::with_capacity(16 * 1024);
  let mut chunk = [0u8; 8192];

  let header_end = loop {
    if let Some(pos) = find_header_end(&data) { break pos; }
    if data.len() > GSI_MAX_HEADER_BYTES || Instant::now() >= deadline { return None; }
    let n = stream.read(&mut chunk).ok()?;
    if n == 0 { return None; }
    data.extend_from_slice(&chunk[..n]);
  };

  let content_len = validate_gsi_headers_and_len(&data[..header_end])?;
  if content_len == 0 || content_len > GSI_MAX_BODY_BYTES { return None; }
  let body_start = header_end + 4;
  let body_end = body_start + content_len;
  while data.len() < body_end {
    if Instant::now() >= deadline { return None; }
    let n = stream.read(&mut chunk).ok()?;
    if n == 0 { return None; }
    data.extend_from_slice(&chunk[..n]);
  }
  Some(data[body_start..body_end].to_vec())
}

struct Cs2Tracker {
  prev_kills: i64,
  prev_hs: i64,
  prev_deaths: i64,
  prev_bomb: String,
  last_fire: Option<Instant>,
}

impl Cs2Tracker {
  fn new() -> Self {
    Self { prev_kills: -1, prev_hs: -1, prev_deaths: -1, prev_bomb: String::new(), last_fire: None }
  }

  fn on_payload(&mut self, app: &AppHandle, v: &serde_json::Value) {
    if !ct_eq(json_str(v, "/auth/token"), cs2_gsi_token()) {
      return;
    }
    let rules = with_perf(app, |g| g.rules.clone()).unwrap_or_default();
    if !has_auto_rule(&rules, &CS2_IDS) { return; }

    let bomb = json_str(v, "/round/bomb").to_string();
    let bomb_changed = bomb != self.prev_bomb;
    self.prev_bomb = bomb.clone();

    let provider_id = json_str(v, "/provider/steamid");
    let player_id = json_str(v, "/player/steamid");
    if provider_id.is_empty() || provider_id != player_id { return; }

    let p_name = json_str(v, "/player/name");
    set_active_game(app, "Counter-Strike 2", if p_name.is_empty() { "CS2 Player" } else { p_name });

    let kills = json_i64(v, "/player/state/round_kills");
    let hs = json_i64(v, "/player/state/round_killhs");
    let deaths = json_i64(v, "/player/match_stats/deaths");

    let mut cands: Vec<(&'static str, String)> = Vec::new();
    let has_baseline = self.prev_kills >= 0;
    if has_baseline && kills > self.prev_kills {
      if kills >= 3 { cands.push(("multikill", format!("CS2 Multi-Kill ({}K)", kills))); }
      if hs > self.prev_hs { cands.push(("headshot", "CS2 Headshot Kill".to_string())); }
      cands.push(("kill", "CS2 Enemy Eliminated".to_string()));
    }
    if has_baseline && bomb_changed {
      if bomb == "planted" { cands.push(("bomb_plant", "CS2 Bomb Planted".to_string())); }
      if bomb == "defused" { cands.push(("bomb_defuse", "CS2 Bomb Defused".to_string())); }
    }
    if self.prev_deaths >= 0 && deaths > self.prev_deaths {
      cands.push(("death", "CS2 Player Death".to_string()));
    }
    self.prev_kills = kills;
    self.prev_hs = hs;
    self.prev_deaths = deaths;

    for (ekey, label) in cands {
      let Some(rule) = rule_allows_event(&rules, &CS2_IDS, ekey) else { continue; };
      let cooled = self
        .last_fire
        .map(|t| t.elapsed() >= Duration::from_secs(rule.cooldown_sec as u64))
        .unwrap_or(true);
      if cooled {
        self.last_fire = Some(Instant::now());
        let h = app.clone();
        std::thread::spawn(move || {
          record_and_fire_highlight(&h, &rule.game_name, ekey, &label, rule.post_delay_ms);
        });
      }
      break;
    }
  }
}

fn ensure_cs2_gsi_listener(app: &AppHandle) -> bool {
  if with_perf(app, |g| g.gsi_started).unwrap_or(true) { return true; }
  let Ok(listener) = TcpListener::bind("127.0.0.1:29982") else { return false; };
  with_perf(app, |g| { g.gsi_started = true; });

  let app = app.clone();
  std::thread::spawn(move || {
    if let Err(e) = install_cs2_gsi_config_sync() {
      eprintln!("CS2 GSI config could not be written: {}", e);
    }
    let mut tracker = Cs2Tracker::new();
    for mut stream in listener.incoming().flatten() {
      let body = read_http_body(&mut stream);
      let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n");
      drop(stream);
      let Some(bytes) = body else { continue; };
      if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
        tracker.on_payload(&app, &v);
      }
    }
  });
  true
}

struct PendingChain {
  rule: RuleHit,
  ekey: &'static str,
  label: String,
  prio: u8,
  first_ts: Instant,
  last_ts: Instant,
}

struct LolHit {
  rule: RuleHit,
  ekey: &'static str,
  label: String,
  prio: u8,
}

struct LolTracker {
  last_event_id: i64,
  prev_kills: i64,
  prev_deaths: i64,
  pending: Option<PendingChain>,
  last_fire: Option<Instant>,
}

fn multikill_prio(streak: u64) -> u8 { 3 + streak.min(6) as u8 }

fn lol_rule(rules: &[GameClipRule], ids: &GameIds, ekey: &str) -> Option<RuleHit> {
  rule_allows_event(rules, ids, ekey).or_else(|| {
    if ekey == "first_blood" { rule_allows_event(rules, ids, "kill") } else { None }
  })
}

fn consider(hit: &mut Option<LolHit>, rules: &[GameClipRule], ids: &GameIds, ekey: &'static str, label: String, prio: u8) {
  if hit.as_ref().map(|h| prio < h.prio).unwrap_or(false) { return; }
  if let Some(rule) = lol_rule(rules, ids, ekey) {
    *hit = Some(LolHit { rule, ekey, label, prio });
  }
}

impl LolTracker {
  fn new() -> Self {
    Self { last_event_id: -1, prev_kills: -1, prev_deaths: -1, pending: None, last_fire: None }
  }
  fn reset_match(&mut self) {
    self.last_event_id = -1;
    self.prev_kills = -1;
    self.prev_deaths = -1;
  }
  fn cooldown_over(&self, cooldown_sec: u32) -> bool {
    self.last_fire.map(|t| t.elapsed() >= Duration::from_secs(cooldown_sec as u64)).unwrap_or(true)
  }
  fn fire(&mut self, app: &AppHandle, fin: PendingChain, delay_ms: u32) {
    self.last_fire = Some(Instant::now());
    let h = app.clone();
    std::thread::spawn(move || {
      record_and_fire_highlight(&h, &fin.rule.game_name, fin.ekey, &fin.label, delay_ms);
    });
  }
  fn on_game_closed(&mut self, app: &AppHandle) {
    if let Some(fin) = self.pending.take() {
      if self.cooldown_over(fin.rule.cooldown_sec) { self.fire(app, fin, 0); }
    }
    self.reset_match();
  }
  fn flush_if_ready(&mut self, app: &AppHandle) {
    let max_span = Duration::from_secs((mp4_trim::get_target_clip_seconds().max(20) / 2).clamp(10, 20) as u64);
    let (ready, cooled, too_old, remaining_delay) = match self.pending.as_ref() {
      Some(p) => {
        let since_last = p.last_ts.elapsed();
        let ready = p.ekey == "victory" || since_last >= Duration::from_millis(LOL_CHAIN_SETTLE_MS) || p.first_ts.elapsed() >= max_span;
        let waited_ms = since_last.as_millis().min(u32::MAX as u128) as u32;
        (ready, self.cooldown_over(p.rule.cooldown_sec), since_last >= max_span, p.rule.post_delay_ms.saturating_sub(waited_ms))
      }
      None => return,
    };
    if !ready { return; }
    if cooled {
      if let Some(fin) = self.pending.take() { self.fire(app, fin, remaining_delay); }
    } else if too_old {
      self.pending = None;
    }
  }
  fn on_live_data(&mut self, app: &AppHandle, rules: &[GameClipRule], root: &serde_json::Value) {
    let mut aliases: HashSet<String> = HashSet::new();
    let mut display_name = String::new();
    if let Some(ap) = root.get("activePlayer") {
      for field in ["riotId", "summonerName", "riotIdGameName"] {
        if let Some(s) = ap.get(field).and_then(|v| v.as_str()) {
          if display_name.is_empty() && !s.trim().is_empty() { display_name = s.trim().to_string(); }
          insert_alias(&mut aliases, s);
        }
      }
    }
    let mut cur_kills: i64 = -1;
    let mut cur_deaths: i64 = -1;
    if let Some(plist) = root.get("allPlayers").and_then(|v| v.as_array()) {
      for p in plist {
        let sn = json_str(p, "/summonerName");
        let rid = json_str(p, "/riotId");
        let rgn = json_str(p, "/riotIdGameName");
        let is_local = plist.len() == 1 || matches_alias(&aliases, sn) || matches_alias(&aliases, rid) || matches_alias(&aliases, rgn);
        if !is_local { continue; }
        insert_alias(&mut aliases, sn); insert_alias(&mut aliases, rid); insert_alias(&mut aliases, rgn);
        if display_name.is_empty() { display_name = if !rid.is_empty() { rid.to_string() } else { sn.to_string() }; }
        cur_kills = p.pointer("/scores/kills").and_then(|v| v.as_i64()).unwrap_or(-1);
        cur_deaths = p.pointer("/scores/deaths").and_then(|v| v.as_i64()).unwrap_or(-1);
        break;
      }
    }
    if aliases.is_empty() { return; }

    let is_tft = json_str(root, "/gameData/gameMode").to_ascii_uppercase().contains("TFT");
    let ids = if is_tft { &TFT_IDS } else { &LOL_IDS };
    let game_label = if is_tft { "Teamfight Tactics" } else { "League of Legends" };
    set_active_game(app, game_label, &display_name);

    let mut hit: Option<LolHit> = None;
    if let Some(events) = root.pointer("/events/Events").and_then(|x| x.as_array()) {
      let event_id = |e: &serde_json::Value| e.get("EventID").and_then(|v| v.as_i64());
      let max_id = events.iter().filter_map(|e| event_id(e)).max().unwrap_or(0);
      let game_time = root.pointer("/gameData/gameTime").and_then(|v| v.as_f64()).unwrap_or(999.0);
      if self.last_event_id == -1 { if game_time >= 75.0 { self.last_event_id = max_id; } }
      else if max_id < self.last_event_id { self.last_event_id = -1; }
      for ev in events {
        if event_id(ev).unwrap_or(-1) <= self.last_event_id { continue; }
        let ename = json_str(ev, "/EventName");
        let victim = json_str(ev, "/VictimName");
        let k_me = matches_alias(&aliases, json_str(ev, "/KillerName"));
        let v_me = matches_alias(&aliases, victim);
        match ename {
          "Multikill" if k_me => {
            let st = ev.get("KillStreak").and_then(|v| v.as_u64()).unwrap_or(2);
            consider(&mut hit, rules, ids, "multikill", format!("LoL Multikill ({}x)", st), multikill_prio(st));
          }
          "FirstBlood" if k_me => consider(&mut hit, rules, ids, "first_blood", "LoL First Blood".to_string(), 3),
          "DragonKill" | "BaronKill" | "HeraldKill" | "HordeKill" if k_me => {
            consider(&mut hit, rules, ids, "objective", format!("LoL Objective ({})", ename.replace("Kill", "")), 3);
          }
          "TurretKilled" | "InhibKilled" if k_me => consider(&mut hit, rules, ids, "structure", "LoL Structure Takedown".to_string(), 1),
          "ChampionKill" if k_me => {
            let v_clean = victim.split('#').next().unwrap_or("").trim();
            consider(&mut hit, rules, ids, "kill", format!("LoL Kill vs {}", if v_clean.is_empty() { "Enemy" } else { v_clean }), 2);
          }
          "ChampionKill" if v_me => consider(&mut hit, rules, ids, "death", "LoL Death Replay".to_string(), 1),
          "GameEnd" if json_str(ev, "/Result").eq_ignore_ascii_case("Win") => consider(&mut hit, rules, ids, "victory", format!("{} Victory", game_label), 10),
          _ => {}
        }
      }
      self.last_event_id = max_id;
    }
    if cur_kills >= 0 {
      if self.prev_kills >= 0 && cur_kills > self.prev_kills && hit.is_none() {
        let diff = (cur_kills - self.prev_kills) as u64;
        consider(&mut hit, rules, ids, "kill", format!("LoL Kill #{}", cur_kills), 2);
        if diff >= 2 { consider(&mut hit, rules, ids, "multikill", format!("LoL Multi-Kill ({}x)", diff), multikill_prio(diff)); }
      }
      self.prev_kills = cur_kills;
    }
    if cur_deaths >= 0 {
      if self.prev_deaths >= 0 && cur_deaths > self.prev_deaths && hit.is_none() {
        consider(&mut hit, rules, ids, "death", format!("LoL Death #{}", cur_deaths), 1);
      }
      self.prev_deaths = cur_deaths;
    }
    if let Some(h) = hit {
      let now = Instant::now();
      if let Some(p) = self.pending.as_mut() {
        if h.prio >= p.prio { p.rule = h.rule; p.ekey = h.ekey; p.label = h.label; p.prio = h.prio; }
        p.last_ts = now;
      } else {
        self.pending = Some(PendingChain { rule: h.rule, ekey: h.ekey, label: h.label, prio: h.prio, first_ts: now, last_ts: now });
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Watcher
// ---------------------------------------------------------------------------

pub fn spawn_multi_game_autoclip_watcher(app: AppHandle) {
  std::thread::spawn(move || {
    let lol_addr = SocketAddr::from(([127, 0, 0, 1], 2999));
    let mut lol = LolTracker::new();
    let mut twoxko = TwoXkoTracker::new();
    let mut tft_star = TftStarTracker::new();
    let mut fifa = FifaGoalTracker::new();
    let mut souls = SoulsBossTracker::new();
    let mut ocr_worker: Option<OcrWorker> = None;
    let mut next_gsi_try = Instant::now();
    let mut idle = false;

    loop {
      let rules = with_perf(&app, |g| g.rules.clone()).unwrap_or_default();
      let wants_lol = has_auto_rule(&rules, &LOL_IDS);
      let wants_tft_api = has_auto_rule(&rules, &TFT_IDS);
      let wants_tft_star = rule_allows_event(&rules, &TFT_IDS, "tft_3star_45").is_some();
      let wants_cs2 = has_auto_rule(&rules, &CS2_IDS);
      let wants_2xko = rule_allows_2xko(&rules).is_some();
      let wants_fifa = rule_allows_event(&rules, &FIFA_IDS, "goal_both").is_some();
      let wants_souls = rules.iter().any(|r| r.mode == "auto" && is_souls_rule(r));

      if !wants_lol && !wants_tft_api && !wants_tft_star && !wants_cs2 && !wants_2xko && !wants_fifa && !wants_souls {
        if !idle {
          lol = LolTracker::new();
          fifa.reset();
          ocr_worker = None;
          clear_active_game(&app);
          idle = true;
        }
        std::thread::sleep(Duration::from_millis(2000));
        continue;
      }
      idle = false;

      if wants_cs2 && Instant::now() >= next_gsi_try && !ensure_cs2_gsi_listener(&app) {
        next_gsi_try = Instant::now() + Duration::from_secs(30);
      }

      let fg_exe = if wants_2xko || wants_tft_star || wants_fifa || wants_souls { foreground_exe_lower() } else { String::new() };
      let fifa_fg = wants_fifa && is_fifa_exe(&fg_exe, &rules);
      let twoxko_fg = wants_2xko && is_twoxko_exe(&fg_exe, &rules);
      let tft_fg = wants_tft_star && fg_exe == "league of legends.exe";
      let souls_fg = wants_souls && (SOULS_KNOWN_EXES.contains(&fg_exe.as_str())
        || rules.iter().any(|r| r.mode == "auto" && is_souls_rule(r) && !r.exe_hint.is_empty() && exe_base_lower(&r.exe_hint) == fg_exe));

      if !fifa_fg {
        fifa.reset();
      }

      let needs_ocr_now = twoxko_fg || tft_fg || fifa_fg || souls_fg;
      if needs_ocr_now {
        if ocr_worker.is_none() { ocr_worker = OcrWorker::spawn(); }
        if let Some(ref mut w) = ocr_worker {
          if twoxko_fg {
            twoxko.tick(&app, w, &rules);
          } else if tft_fg {
            tft_star.tick(&app, w, &rules);
          } else if fifa_fg {
            fifa.tick(&app, w, &rules);
          } else if souls_fg {
            souls.tick(&app, w, &rules, &fg_exe);
          }
        }
      }

      let lol_live = (wants_lol || wants_tft_api) && TcpStream::connect_timeout(&lol_addr, Duration::from_millis(45)).is_ok();
      if lol_live {
        if let Some(root) = curl_lol_local("allgamedata") {
          lol.on_live_data(&app, &rules, &root);
        }
        lol.flush_if_ready(&app);
      } else {
        lol.on_game_closed(&app);
        let active = active_game_name(&app);
        let lol_ended = active == "League of Legends" || active == "Teamfight Tactics";
        let cs2_ended = active == "Counter-Strike 2" && !is_exe_running("cs2.exe");
        let twoxko_ended = active == "2XKO" && !twoxko_fg;
        if lol_ended || cs2_ended || twoxko_ended { clear_active_game(&app); }
      }

      std::thread::sleep(Duration::from_millis(if twoxko_fg { 340 } else if needs_ocr_now { 450 } else { 1400 }));
    }
  });
}