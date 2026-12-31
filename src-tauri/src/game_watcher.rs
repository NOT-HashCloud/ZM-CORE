// ZM Core v3.3 -- game_watcher.rs
// FIX #230 (Choice 2-B): Automatic Game Watcher, Playtime Ledger & Time-to-Finish Tracker.
//   - Tracks all saved library games (My Games + Offline Games) AND auto-discovers any new PC game
//     launched on the machine using game-directory / engine-DLL signatures.
//   - Pauses playtime accumulation after 15 minutes of zero keyboard/mouse AND XInput gamepad input
//     so pause menus never inflate hours while controller-only sessions count 100% accurately.
//   - Records cumulative time, session count, first/last played dates, and exact Time-to-Finish when
//     completed (with automatic end-of-session completion prompt for story/single-player titles).

use crate::security::{appdata_zmcore_dir, assert_trusted_window};
use crate::win_utils::wide_null;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Window};

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const POLL_SECS: u64 = 3;
const HISTORY_DAYS: usize = 6; // FIX #258: six finished days plus today make the 7-day chart
const AFK_TIMEOUT_MS: u64 = 15 * 60 * 1000; // 15 minutes without keyboard, mouse, or controller input
const MIN_PROMPT_SESSION_SECS: u64 = 12 * 60; // Offer "Did you finish?" prompt after >=12m story session

#[repr(C)]
struct ProcessEntry32W {
  dw_size: u32, cnt_usage: u32, th32_process_id: u32, th32_default_heap_id: usize,
  th32_module_id: u32, cnt_threads: u32, th32_parent_process_id: u32,
  pc_pri_class_base: i32, dw_flags: u32, sz_exe_file: [u16; 260],
}

#[repr(C)]
struct LastInputInfo {
  cb_size: u32,
  dw_time: u32,
}

#[repr(C)]
#[derive(Default)]
struct XInputState {
  dw_packet_number: u32,
  gamepad_buttons: u16,
  left_trigger: u8,
  right_trigger: u8,
  thumb_lx: i16,
  thumb_ly: i16,
  thumb_rx: i16,
  thumb_ry: i16,
}

#[repr(C)]
#[derive(Default)]
struct LocalDateSysTime {
  year: u16, month: u16, dow: u16, day: u16, hour: u16, min: u16, sec: u16, ms: u16,
}

#[link(name = "kernel32")]
extern "system" {
  fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> *mut c_void;
  fn Process32FirstW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
  fn Process32NextW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
  fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> *mut c_void;
  fn QueryFullProcessImageNameW(h_process: *mut c_void, dw_flags: u32, lp_exe_name: *mut u16, lpdw_size: *mut u32) -> i32;
  fn CloseHandle(h_object: *mut c_void) -> i32;
  fn GetTickCount() -> u32;
  fn GetLocalTime(st: *mut LocalDateSysTime);
  fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
  fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
}

#[link(name = "user32")]
extern "system" {
  fn GetForegroundWindow() -> *mut c_void;
  fn GetWindowThreadProcessId(hwnd: *mut c_void, lpdw_process_id: *mut u32) -> u32;
  fn GetLastInputInfo(plii: *mut LastInputInfo) -> i32;
}

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

#[derive(Deserialize, Clone)]
pub struct LibraryWatchSeed {
  pub id: String,
  pub name: String,
  pub path: String,
  #[serde(default)]
  pub kind: String, // "online" | "offline"
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct GameWatchEntry {
  pub key: String,
  pub linked_id: String,
  pub name: String,
  pub exe_name: String,
  pub exe_path: String,
  pub kind: String, // "online" | "offline" | "discovered"
  pub auto_discovered: bool,
  pub total_seconds: u64,
  pub sessions_count: u32,
  pub first_played_date: String,
  pub last_played_date: String,
  pub last_played_epoch: u64,
  pub last_session_seconds: u64,
  pub finished: bool,
  pub finished_date: String,
  pub seconds_to_finish: u64,
  pub finish_note: String,
  #[serde(default)]
  pub watch_exes: Vec<String>,
  #[serde(default)]
  pub can_finish: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct DiskLedger {
  entries: Vec<GameWatchEntry>,
  ignored_exes: Vec<String>,
  today_date: String,
  today_screen_seconds: u64,
  today_games: HashMap<String, u64>,
  history: Vec<DayTotal>,
  break_minutes: u32, // 0 means the break reminder is off
}

// FIX #258: the totals of one day, used by the 7-day chart.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct DayTotal {
  pub date: String,
  pub screen_seconds: u64,
  pub game_seconds: u64,
}

#[derive(Serialize, Clone, Default)]
pub struct TodayGame { pub name: String, pub seconds: u64 }

#[derive(Serialize, Clone, Default)]
pub struct ActiveSessionInfo {
  pub active: bool,
  pub key: String,
  pub name: String,
  pub session_seconds: u64,
  pub total_seconds: u64,
  pub is_afk: bool,
}

#[derive(Serialize, Clone, Default)]
pub struct ClosedGamePrompt {
  pub key: String,
  pub name: String,
  pub session_seconds: u64,
  pub total_seconds: u64,
}

#[derive(Serialize, Clone, Default)]
pub struct GameWatcherReport {
  pub active: ActiveSessionInfo,
  pub prompt: Option<ClosedGamePrompt>,
  pub entries: Vec<GameWatchEntry>,
  pub total_tracked_seconds: u64,
  pub finished_count: usize,
  pub today_screen_seconds: u64,
  pub today_games: Vec<TodayGame>,
  pub week: Vec<DayTotal>,
  pub break_minutes: u32,
}

struct LiveSession {
  key: String,
  exe_lower: String,
  session_seconds: u64,
  is_afk: bool,
  counted_session_bump: bool,
}

struct WatcherMem {
  ledger: DiskLedger,
  seeds: Vec<LibraryWatchSeed>,
  current: Option<LiveSession>,
  prompt: Option<ClosedGamePrompt>,
  dirty: bool,
}

static WATCHER_MEM: OnceLock<Mutex<WatcherMem>> = OnceLock::new();
static XINPUT_FN: OnceLock<Option<XInputGetStateFn>> = OnceLock::new();

fn today_ymd() -> String {
  let mut st = LocalDateSysTime::default();
  unsafe { GetLocalTime(&mut st); }
  format!("{:04}-{:02}-{:02}", st.year, st.month, st.day)
}

fn now_epoch() -> u64 {
  SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn ledger_path() -> PathBuf {
  appdata_zmcore_dir().join("game_playtime.json")
}

fn sanitize_loaded_ledger(mut dl: DiskLedger) -> DiskLedger {
  // FIX #281 & #282: purge accidental RiotClientServices entries, fix Lion->2XKO, and clear finished flag on online games
  dl.entries.retain(|e| {
    let ex = e.exe_name.trim().to_ascii_lowercase();
    let nm = e.name.trim().to_ascii_lowercase();
    let is_client = is_riot_client(&ex, &e.exe_path) || nm.starts_with("riot client") || nm.starts_with("riotclient");
    !(e.auto_discovered && is_client)
  });
  for e in &mut dl.entries {
    if e.name.trim().eq_ignore_ascii_case("lion") || e.exe_name.eq_ignore_ascii_case("lion-win64-shipping.exe") && e.auto_discovered {
      e.name = "2XKO".into();
    }
    if e.watch_exes.is_empty() {
      let resolved = resolve_seed_watch_exes(&e.exe_path, &e.name);
      if !resolved.is_empty() {
        e.exe_name = resolved[0].clone();
        e.watch_exes = resolved;
      } else if !e.exe_name.is_empty() {
        e.watch_exes = vec![e.exe_name.clone()];
      }
    }
    // FIX #286: only hide the button for online games. Never erase a saved Finished mark.
    e.can_finish = !is_endless_competitive_game(&e.name, &e.exe_name, &e.kind);
  }
  dl
}

fn load_disk_ledger() -> DiskLedger {
  let p = ledger_path();
  let read = |path: &Path| {
    std::fs::read_to_string(path)
      .ok()
      .and_then(|raw| serde_json::from_str::<DiskLedger>(&raw).ok())
  };
  let raw_dl = read(p.as_path())
    .or_else(|| read(p.with_extension("json.bak").as_path()))
    .unwrap_or_default();
  sanitize_loaded_ledger(raw_dl)
}

fn save_disk_ledger(ledger: &DiskLedger) {
  let p = ledger_path();
  let Ok(bytes) = serde_json::to_vec_pretty(ledger) else { return; };
  // Keep the last readable copy so one damaged file cannot wipe the history.
  if let Ok(raw) = std::fs::read_to_string(&p) {
    if serde_json::from_str::<DiskLedger>(&raw).is_ok() {
      let _ = std::fs::write(p.with_extension("json.bak"), raw);
    }
  }
  let tmp = p.with_extension("json.tmp");
  if let Ok(mut f) = File::create(&tmp) {
    if f.write_all(&bytes).is_ok() && f.flush().is_ok() {
      drop(f);
      let _ = std::fs::rename(&tmp, &p);
      return;
    }
  }
  let _ = std::fs::remove_file(&tmp);
}

fn watcher_mutex() -> &'static Mutex<WatcherMem> {
  WATCHER_MEM.get_or_init(|| {
    Mutex::new(WatcherMem {
      ledger: load_disk_ledger(),
      seeds: Vec::new(),
      current: None,
      prompt: None,
      dirty: false,
    })
  })
}

fn exe_file_lower(raw: &str) -> String {
  let clean = raw.trim().trim_matches('"');
  // Strip command-line flags after `.exe` if present
  let up_to_exe = if let Some(pos) = clean.to_ascii_lowercase().find(".exe") {
    &clean[..pos + 4]
  } else {
    clean
  };
  up_to_exe
    .rsplit(|c: char| c == '\\' || c == '/')
    .next()
    .unwrap_or("")
    .trim()
    .to_ascii_lowercase()
}

fn query_pid_full_path(pid: u32) -> String {
  if pid <= 4 {
    return String::new();
  }
  unsafe {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h.is_null() {
      return String::new();
    }
    let mut buf = [0u16; 1024];
    let mut sz = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut sz);
    CloseHandle(h);
    if ok != 0 && sz > 0 {
      String::from_utf16_lossy(&buf[..(sz as usize).min(buf.len())])
    } else {
      String::new()
    }
  }
}

// FIX #282: everything in the Riot Client folder is the launcher, never a game.
// The new client runs as "Riot Client.exe" inside a folder called RiotClientElectron.
fn is_riot_client(exe_low: &str, path: &str) -> bool {
  exe_low == "riot client.exe"
    || exe_low.starts_with("riotclient")
    || path.to_ascii_lowercase().contains(r"\riot client\")
}

// Excludes launchers, browsers, system binaries, overlays, media tools, and uninstaller helpers
fn is_excluded_non_game_exe(exe_low: &str, full_path_low: &str) -> bool {
  if exe_low.is_empty() || !exe_low.ends_with(".exe") {
    return true;
  }
  const EXACT_BLOCK: &[&str] = &[
    "zm-core.exe", "explorer.exe", "dwm.exe", "searchhost.exe", "shellexperiencehost.exe",
    "startmenuexperiencehost.exe", "applicationframehost.exe", "taskmgr.exe", "cmd.exe",
    "powershell.exe", "pwsh.exe", "conhost.exe", "windowsterminal.exe", "notepad.exe",
    "chrome.exe", "msedge.exe", "msedgewebview2.exe", "firefox.exe", "brave.exe", "opera.exe",
    "discord.exe", "spotify.exe", "obs64.exe", "obs32.exe", "medal.exe", "medalencoder.exe",
    "steam.exe", "steamwebhelper.exe", "steamservice.exe", "epicgameslauncher.exe",
    "epicwebhelper.exe", "directlook.exe",
    "leagueclient.exe", "leagueclientux.exe", "leagueclientuxrender.exe", "vgc.exe", "vgtray.exe",
    "eadesktop.exe", "eabackgroundservice.exe", "upc.exe", "ubisoftconnect.exe", "battle.net.exe",
    "galaxyclient.exe", "playnite.desktopapp.exe", "wallpaper32.exe", "wallpaper64.exe",
    "lively.exe", "livelywpf.exe", "smooth.exe", "rustyfiles.exe", "code.exe", "devenv.exe",
    "nvcontainer.exe", "nvidia share.exe", "nvidia overlay.exe", "nvidia app.exe",
    "armourycrate.exe", "ghelper.exe", "hwinfo64.exe", "cpuz.exe", "gpuz.exe", "msiafterburner.exe",
    "rtss.exe", "vlc.exe", "mpv.exe", "7zfm.exe", "winrar.exe",
  ];
  if EXACT_BLOCK.contains(&exe_low) || is_riot_client(exe_low, full_path_low) {
    return true;
  }
  for bad_sub in [
    "unins", "setup", "install", "updater", "update", "crashpad", "crashhandler", "crashreport",
    "bugreport", "easyanticheat", "beservice", "battleye", "redist", "vcredist", "dxsetup",
    "unitycrashhandler", "cefsharp", "helper", "launcher", "benchmark",
  ] {
    if exe_low.contains(bad_sub) {
      return true;
    }
  }
  for sys_dir in [
    r"\windows\",
    r"\program files\windowsapps\microsoft.",
    r"\appdata\local\temp\",
    r"\appdata\local\programs\microsoft vs code",
    r"\appdata\local\discord",
    r"\program files\nvidia corporation",
    r"\program files\google\",
    r"\program files (x86)\microsoft\edge",
  ] {
    if full_path_low.contains(sys_dir) {
      return true;
    }
  }
  false
}

// Choice 2-B: checks whether an unknown foreground executable is a real PC game
fn looks_like_pc_game_binary(exe_low: &str, full_path: &str) -> bool {
  if full_path.is_empty() {
    return false;
  }
  let p_low = full_path.to_ascii_lowercase();
  if is_excluded_non_game_exe(exe_low, &p_low) {
    return false;
  }
  if exe_low.ends_with("-win64-shipping.exe") || exe_low.ends_with("-wingdk-shipping.exe") {
    return true;
  }
  for game_root in [
    r"\steamapps\common\",
    r"\epic games\",
    r"\gog games\",
    r"\xboxgames\",
    r"\ea games\",
    r"\ubisoft game launcher\games\",
    r"\riot games\",
    r"\games\",
    r"\pc games\",
    r"\repacks\",
    r"\fitgirl",
    r"\dodi",
  ] {
    if p_low.contains(game_root) {
      return true;
    }
  }

  let path_obj = Path::new(full_path);
  let Some(dir) = path_obj.parent() else { return false; };
  const ENGINE_MARKERS: &[&str] = &[
    "UnityPlayer.dll",
    "steam_api64.dll",
    "steam_api.dll",
    "EOSSDK-Win64-Shipping.dll",
    "nvngx_dlss.dll",
    "amd_ags_x64.dll",
    "bink2w64.dll",
    "fmodstudio.dll",
    "oo2core_9_win64.dll",
    "oo2core_8_win64.dll",
    "libxess.dll",
    "Galaxy64.dll",
  ];
  for m in ENGINE_MARKERS {
    if dir.join(m).is_file() {
      return true;
    }
  }
  if let Some(parent2) = dir.parent() {
    for m in ["UnityPlayer.dll", "steam_api64.dll", "Engine"] {
      if parent2.join(m).exists() {
        return true;
      }
    }
  }
  false
}

// FIX #282: map Riot (--launch-product=, launcher exes, .lnk shortcuts, and Lion/Bacon folders) to real gameplay exes & titles
fn riot_gameplay_exes_for_token(tok: &str) -> Option<&'static [&'static str]> {
  let c: String = tok.chars().filter(|ch| ch.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
  match c.as_str() {
    "leagueoflegends" | "leagueclient" | "leagueclientux" | "lol" | "teamfighttactics" | "tft" => {
      Some(&["league of legends.exe"])
    }
    "lion" | "2xko" | "projectl" | "riot2xko" => {
      Some(&["lion-win64-shipping.exe", "2xko-win64-shipping.exe", "2xko.exe"])
    }
    "valorant" => Some(&["valorant-win64-shipping.exe"]),
    "bacon" | "lor" | "legendsofruneterra" => Some(&["lor.exe"]),
    _ => None,
  }
}

fn resolve_seed_watch_exes(raw_path: &str, seed_name: &str) -> Vec<String> {
  let trimmed = raw_path.trim();
  if let Some(prod) = crate::games::extract_riot_launch_product(trimmed) {
    if let Some(exes) = riot_gameplay_exes_for_token(&prod) {
      return exes.iter().map(|s| (*s).to_string()).collect();
    }
  }
  let mut eff_path = trimmed.to_string();
  let unq = trimmed.trim_matches('"').trim();
  if unq.to_ascii_lowercase().ends_with(".lnk") && Path::new(unq).is_file() {
    let (t_opt, lnk_args) = crate::games::resolve_lnk_with_com(Path::new(unq));
    if let Some(prod) = crate::games::extract_riot_launch_product(&lnk_args) {
      if let Some(exes) = riot_gameplay_exes_for_token(&prod) {
        return exes.iter().map(|s| (*s).to_string()).collect();
      }
    }
    if let Some(tp) = t_opt {
      eff_path = tp.to_string_lossy().to_string();
    }
  }
  let ex = exe_file_lower(&eff_path);
  let ex_stem = ex.trim_end_matches(".exe");
  if let Some(exes) = riot_gameplay_exes_for_token(ex_stem) {
    return exes.iter().map(|s| (*s).to_string()).collect();
  }
  if (ex.is_empty() || is_riot_client(&ex, &eff_path)) && !seed_name.trim().is_empty() {
    if let Some(exes) = riot_gameplay_exes_for_token(seed_name) {
      return exes.iter().map(|s| (*s).to_string()).collect();
    }
  }
  if ex.is_empty() || is_excluded_non_game_exe(&ex, &eff_path.to_ascii_lowercase()) {
    return Vec::new();
  }
  vec![ex]
}

fn find_running_watch_exe(exes: &[String], fallback_exe: &str, running: &HashMap<String, u32>, ignored: &HashSet<String>) -> Option<(String, u32)> {
  for ex in exes {
    if !ex.is_empty() && !ignored.contains(ex) {
      if let Some(&pid) = running.get(ex) {
        return Some((ex.clone(), pid));
      }
    }
  }
  if !fallback_exe.is_empty() && !ignored.contains(fallback_exe) {
    if let Some(&pid) = running.get(fallback_exe) {
      return Some((fallback_exe.to_string(), pid));
    }
  }
  None
}

fn clean_folder_game_title(full_path: &str, exe_low: &str) -> String {
  let stem_clean = exe_low
    .trim_end_matches(".exe")
    .trim_end_matches("-win64-shipping")
    .trim_end_matches("_win64_shipping")
    .trim_end_matches("-wingdk-shipping");
  if let Some((known, _)) = crate::games::map_known_codename(stem_clean) {
    return known.to_string();
  }
  let p = Path::new(full_path);
  let skip_folders = [
    "binaries", "win64", "win32", "x64", "x86", "game", "bin", "retail", "shipping",
    "WINGDK", "wingdk", "build", "release", "client", "apps", "live", "shootergame",
  ];
  let mut cur = p.parent();
  while let Some(dir) = cur {
    if let Some(name) = dir.file_name().and_then(|s| s.to_str()) {
      let trimmed = name.trim();
      let low = trimmed.to_ascii_lowercase();
      if !trimmed.is_empty()
        && trimmed.len() >= 2
        && !skip_folders.iter().any(|s| s.eq_ignore_ascii_case(&low))
        && !matches!(low.as_str(), "common" | "steamapps" | "games" | "pc games" | "riot games" | "program files" | "program files (x86)")
      {
        if let Some((known, _)) = crate::games::map_known_codename(trimmed) {
          return known.to_string();
        }
        return trimmed.replace('_', " ");
      }
    }
    cur = dir.parent();
  }
  stem_clean.replace(['_', '-'], " ")
}

// Live-service / competitive endless titles don't trigger a "Did you finish this game?" popup on close
fn is_endless_competitive_game(name: &str, exe_low: &str, kind: &str) -> bool {
  if kind == "online" {
    return true;
  }
  let n = name.to_ascii_lowercase();
  for kw in [
    "league of legends", "teamfight tactics", "tft", "2xko", "counter-strike", "cs2",
    "valorant", "ea sports fc", "fifa", "apex legends", "overwatch", "fortnite",
    "dota", "rocket league", "marvel rivals", "pubg", "deadlock", "legends of runeterra",
  ] {
    if n.contains(kw) {
      return true;
    }
  }
  matches!(
    exe_low,
    "league of legends.exe" | "lion-win64-shipping.exe" | "2xko-win64-shipping.exe" | "2xko.exe" | "valorant-win64-shipping.exe" | "lor.exe" | "cs2.exe" | "fc25.exe" | "fc26.exe"
  )
}

fn load_xinput_fn() -> Option<XInputGetStateFn> {
  *XINPUT_FN.get_or_init(|| unsafe {
    for dll in ["xinput1_4.dll", "xinput9_1_0.dll", "xinput1_3.dll"] {
      let w = wide_null(dll);
      let h = LoadLibraryW(w.as_ptr());
      if !h.is_null() {
        let p = GetProcAddress(h, b"XInputGetState\0".as_ptr());
        if !p.is_null() {
          return Some(std::mem::transmute_copy(&p));
        }
      }
    }
    None
  })
}

fn poll_gamepad_packets(prev_packets: &mut [u32; 4]) -> bool {
  let Some(get_state) = load_xinput_fn() else { return false; };
  let mut changed = false;
  for idx in 0..4u32 {
    let mut st = XInputState::default();
    if unsafe { get_state(idx, &mut st) } == 0 {
      if st.dw_packet_number != prev_packets[idx as usize] {
        if prev_packets[idx as usize] != 0 {
          changed = true;
        }
        prev_packets[idx as usize] = st.dw_packet_number;
      }
    }
  }
  changed
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct JoyInfoEx {
  size: u32, flags: u32,
  x: u32, y: u32, z: u32, r: u32, u: u32, v: u32,
  buttons: u32, button_number: u32, pov: u32, reserved1: u32, reserved2: u32,
}
#[link(name = "winmm")]
extern "system" {
  fn joyGetPosEx(id: u32, info: *mut JoyInfoEx) -> u32;
}

// A DualSense used natively is not an XInput pad, so also read it as a standard Windows controller.
fn poll_joysticks(prev: &mut [Option<JoyInfoEx>; 4]) -> bool {
  let moved = |a: u32, b: u32| a.abs_diff(b) > 5000;
  let mut changed = false;
  for id in 0..4usize {
    let mut cur = JoyInfoEx {
      size: std::mem::size_of::<JoyInfoEx>() as u32,
      flags: 0xFF,
      ..Default::default()
    };
    if unsafe { joyGetPosEx(id as u32, &mut cur) } != 0 {
      prev[id] = None;
      continue;
    }
    if let Some(old) = prev[id] {
      if old.buttons != cur.buttons
        || old.pov != cur.pov
        || moved(old.x, cur.x)
        || moved(old.y, cur.y)
        || moved(old.z, cur.z)
        || moved(old.r, cur.r)
        || moved(old.u, cur.u)
        || moved(old.v, cur.v)
      {
        changed = true;
      }
    }
    prev[id] = Some(cur);
  }
  changed
}

fn kb_mouse_idle_ms() -> u64 {
  unsafe {
    let mut lii = LastInputInfo {
      cb_size: std::mem::size_of::<LastInputInfo>() as u32,
      dw_time: 0,
    };
    if GetLastInputInfo(&mut lii) != 0 {
      let now_tick = GetTickCount();
      now_tick.wrapping_sub(lii.dw_time) as u64
    } else {
      0
    }
  }
}

fn snapshot_running_processes() -> (HashMap<String, u32>, u32, String) {
  let mut map: HashMap<String, u32> = HashMap::new();
  let mut fg_pid: u32 = 0;
  let mut fg_exe = String::new();
  unsafe {
    let fg = GetForegroundWindow();
    if !fg.is_null() {
      GetWindowThreadProcessId(fg, &mut fg_pid);
    }
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if !snap.is_null() && (snap as isize) != -1 {
      let mut pe: ProcessEntry32W = std::mem::zeroed();
      pe.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
      if Process32FirstW(snap, &mut pe) != 0 {
        loop {
          let end = pe.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(pe.sz_exe_file.len());
          let exe = String::from_utf16_lossy(&pe.sz_exe_file[..end]).to_ascii_lowercase();
          if !exe.is_empty() {
            if pe.th32_process_id == fg_pid {
              fg_exe = exe.clone();
            }
            map.entry(exe).or_insert(pe.th32_process_id);
          }
          if Process32NextW(snap, &mut pe) == 0 {
            break;
          }
        }
      }
      CloseHandle(snap);
    }
  }
  (map, fg_pid, fg_exe)
}

fn build_report_unlocked(mem: &WatcherMem) -> GameWatcherReport {
  let mut entries = mem.ledger.entries.clone();
  for e in &mut entries {
    e.can_finish = !is_endless_competitive_game(&e.name, &e.exe_name, &e.kind);
    if !e.can_finish {
      e.finished = false;
      e.finished_date.clear();
      e.seconds_to_finish = 0;
    }
  }
  entries.sort_by(|a, b| b.last_played_epoch.cmp(&a.last_played_epoch).then_with(|| b.total_seconds.cmp(&a.total_seconds)));

  let total_tracked_seconds: u64 = entries.iter().map(|e| e.total_seconds).sum();
  let finished_count = entries.iter().filter(|e| e.finished && e.can_finish).count();
  let is_today = mem.ledger.today_date == today_ymd();
  let today_screen_seconds = if is_today { mem.ledger.today_screen_seconds } else { 0 };
  let mut today_games: Vec<TodayGame> = Vec::new();
  if is_today {
    for (key, secs) in &mem.ledger.today_games {
      if let Some(e) = entries.iter().find(|e| &e.key == key) {
        today_games.push(TodayGame { name: e.name.clone(), seconds: *secs });
      }
    }
    today_games.sort_by(|a, b| b.seconds.cmp(&a.seconds));
  }

  let active = if let Some(ref cur) = mem.current {
    let entry_opt = mem.ledger.entries.iter().find(|e| e.key == cur.key);
    ActiveSessionInfo {
      active: true,
      key: cur.key.clone(),
      name: entry_opt.map(|e| e.name.clone()).unwrap_or_else(|| cur.exe_lower.clone()),
      session_seconds: cur.session_seconds,
      total_seconds: entry_opt.map(|e| e.total_seconds).unwrap_or(cur.session_seconds),
      is_afk: cur.is_afk,
    }
  } else {
    ActiveSessionInfo::default()
  };

  // FIX #258: earlier days, then today.
  let mut week = mem.ledger.history.clone();
  week.push(DayTotal {
    date: today_ymd(),
    screen_seconds: today_screen_seconds,
    game_seconds: today_games.iter().map(|g| g.seconds).sum(),
  });

  GameWatcherReport {
    active,
    week,
    break_minutes: mem.ledger.break_minutes,
    prompt: mem.prompt.clone(),
    entries,
    total_tracked_seconds,
    finished_count,
    today_screen_seconds,
    today_games,
  }
}

pub fn current_game_name() -> Option<String> {
  let guard = watcher_mutex().lock().ok()?;
  let key = guard.current.as_ref().map(|c| c.key.clone())?;
  let name = guard.ledger.entries.iter().find(|e| e.key == key).map(|e| e.name.clone());
  name
}

// FIX #299: export and restore playtime, Finished marks, 7-day history, and break reminder atomically
// across both WATCHER_MEM and game_playtime.json so the 3s background daemon never overwrites a restore.
pub(crate) fn sanitize_backup_playtime_value(val: &serde_json::Value) -> Result<serde_json::Value, String> {
  let mut dl: DiskLedger = serde_json::from_value(val.clone())
    .map_err(|_| "Playtime data in backup could not be read.".to_string())?;
  dl.entries.truncate(2000);
  for e in &mut dl.entries {
    e.key = e.key.chars().filter(|c| !c.is_control()).take(120).collect();
    e.linked_id = e.linked_id.chars().filter(|c| !c.is_control()).take(80).collect();
    e.name = e.name.chars().filter(|c| !c.is_control()).take(140).collect();
    e.exe_name = e.exe_name.chars().filter(|c| !c.is_control()).take(120).collect();
    e.kind = e.kind.chars().filter(|c| !c.is_control()).take(24).collect();
    e.first_played_date = e.first_played_date.chars().filter(|c| !c.is_control()).take(16).collect();
    e.last_played_date = e.last_played_date.chars().filter(|c| !c.is_control()).take(16).collect();
    e.finished_date = e.finished_date.chars().filter(|c| !c.is_control()).take(16).collect();
    e.finish_note = e.finish_note.chars().filter(|c| !c.is_control()).take(140).collect();
    let p_trim = e.exe_path.trim().to_string();
    if crate::security::is_unc_or_network_path(&p_trim) || p_trim.contains("://") || p_trim.chars().any(|c| c.is_control()) {
      e.exe_path.clear();
    } else {
      e.exe_path = p_trim.chars().take(520).collect();
    }
    e.watch_exes.truncate(16);
    for wx in &mut e.watch_exes {
      *wx = wx.chars().filter(|c| !c.is_control()).take(120).collect();
    }
  }
  dl.entries.retain(|e| !e.key.trim().is_empty() && !e.name.trim().is_empty());
  dl.ignored_exes.truncate(500);
  for ig in &mut dl.ignored_exes {
    *ig = ig.chars().filter(|c| !c.is_control()).take(120).collect();
  }
  dl.today_date = dl.today_date.chars().filter(|c| !c.is_control()).take(16).collect();
  if dl.today_games.len() > 500 {
    dl.today_games.clear();
  }
  dl.history.truncate(HISTORY_DAYS);
  for h in &mut dl.history {
    h.date = h.date.chars().filter(|c| !c.is_control()).take(16).collect();
  }
  dl.break_minutes = dl.break_minutes.min(480);
  let clean = sanitize_loaded_ledger(dl);
  serde_json::to_value(&clean).map_err(|e| e.to_string())
}

pub(crate) fn export_playtime_for_backup() -> Option<serde_json::Value> {
  let mut guard = match watcher_mutex().lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  if guard.dirty {
    save_disk_ledger(&guard.ledger);
    guard.dirty = false;
  }
  serde_json::to_value(&guard.ledger).ok()
}

pub(crate) fn restore_playtime_from_backup(val: &serde_json::Value) -> Result<(), String> {
  let clean_val = sanitize_backup_playtime_value(val)?;
  let clean_dl: DiskLedger = serde_json::from_value(clean_val).map_err(|e| e.to_string())?;
  let mut guard = match watcher_mutex().lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  guard.ledger = clean_dl;
  guard.current = None;
  guard.prompt = None;
  guard.dirty = false;
  save_disk_ledger(&guard.ledger);
  Ok(())
}

pub fn spawn_game_watcher_daemon(app: AppHandle) {
  std::thread::spawn(move || {
    let mut pad_packets = [0u32; 4];
    let mut last_pad_input = Instant::now();
    let mut joy_prev: [Option<JoyInfoEx>; 4] = [None; 4];
    let mut last_game_front = Instant::now();
    let mut last_disk_save = Instant::now();
    let mut active_streak: u64 = 0; // seconds of use since the last break
    let mut break_minutes: u64 = 0;
    let mut next_break_try = Instant::now();

    loop {
      std::thread::sleep(Duration::from_secs(POLL_SECS));

      let joy_moved = poll_joysticks(&mut joy_prev);
      if poll_gamepad_packets(&mut pad_packets) || joy_moved {
        last_pad_input = Instant::now();
      }
      let idle_ms = kb_mouse_idle_ms().min(last_pad_input.elapsed().as_millis() as u64);
      let user_is_afk = idle_ms >= AFK_TIMEOUT_MS;

      let (running, fg_pid, fg_exe) = snapshot_running_processes();

      // FIX #258: break reminder. Five minutes away from the PC counts as a break.
      // While a fullscreen game is running the message waits and tries again every minute.
      active_streak = if idle_ms < 5 * 60 * 1000 { active_streak + POLL_SECS } else { 0 };
      if break_minutes > 0 && active_streak >= break_minutes * 60 && Instant::now() >= next_break_try {
        let shown = tauri::async_runtime::block_on(crate::notify::show_toast(
          app.clone(),
          "Time for a short break".to_string(),
          format!("You have been active for {} minutes.", active_streak / 60),
          "break".to_string(),
        ));
        if matches!(shown, Ok(true)) {
          active_streak = 0;
        } else {
          next_break_try = Instant::now() + Duration::from_secs(60);
        }
      }

      let mut guard = match watcher_mutex().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
      };
      let mem: &mut WatcherMem = &mut guard;
      let day = today_ymd();
      break_minutes = mem.ledger.break_minutes as u64;
      if mem.ledger.today_date != day {
        // FIX #258: a new day started, so keep yesterday's totals for the chart.
        if !mem.ledger.today_date.is_empty() {
          let finished_day = DayTotal {
            date: mem.ledger.today_date.clone(),
            screen_seconds: mem.ledger.today_screen_seconds,
            game_seconds: mem.ledger.today_games.values().sum(),
          };
          mem.ledger.history.push(finished_day);
          let extra = mem.ledger.history.len().saturating_sub(HISTORY_DAYS);
          mem.ledger.history.drain(0..extra);
          mem.dirty = true;
        }
        mem.ledger.today_date = day;
        mem.ledger.today_screen_seconds = 0;
        mem.ledger.today_games.clear();
      }
      // Five minutes without keyboard, mouse or controller input does not count as screen time.
      if idle_ms < 5 * 60 * 1000 {
        mem.ledger.today_screen_seconds += POLL_SECS;
        mem.dirty = true;
      }
      let ignored: HashSet<String> = mem.ledger.ignored_exes.iter().cloned().collect();

      // 1. Check if the currently tracked game is still running
      if let Some(mut cur) = mem.current.take() {
        if running.contains_key(&cur.exe_lower) {
          if fg_exe == cur.exe_lower {
            last_game_front = Instant::now();
          }
          // Minimized or behind other windows for 5 minutes does not count as playing.
          let paused = user_is_afk || last_game_front.elapsed() >= Duration::from_secs(5 * 60);
          cur.is_afk = paused;
          if !paused {
            cur.session_seconds = cur.session_seconds.saturating_add(POLL_SECS);
            let today = today_ymd();
            let ep = now_epoch();
            if let Some(ent) = mem.ledger.entries.iter_mut().find(|e| e.key == cur.key) {
              if !cur.counted_session_bump && cur.session_seconds >= 15 {
                ent.sessions_count = ent.sessions_count.saturating_add(1);
                cur.counted_session_bump = true;
              }
              ent.total_seconds = ent.total_seconds.saturating_add(POLL_SECS);
              *mem.ledger.today_games.entry(cur.key.clone()).or_insert(0) += POLL_SECS;
              ent.last_session_seconds = cur.session_seconds;
              ent.last_played_date = today.clone();
              ent.last_played_epoch = ep;
              if ent.first_played_date.is_empty() {
                ent.first_played_date = today;
              }
              mem.dirty = true;
            }
          }
          mem.current = Some(cur);
        } else {
          // Game just closed! Save immediately and queue completion prompt if eligible
          if let Some(ent) = mem.ledger.entries.iter().find(|e| e.key == cur.key) {
            if !ent.finished
              && cur.session_seconds >= MIN_PROMPT_SESSION_SECS
              && !is_endless_competitive_game(&ent.name, &ent.exe_name, &ent.kind)
            {
              mem.prompt = Some(ClosedGamePrompt {
                key: ent.key.clone(),
                name: ent.name.clone(),
                session_seconds: cur.session_seconds,
                total_seconds: ent.total_seconds,
              });
            }
          }
          if mem.dirty {
            save_disk_ledger(&mem.ledger);
            mem.dirty = false;
            last_disk_save = Instant::now();
          }
        }
      }

      // 2. If no game is currently active, check library games + previously tracked games + foreground auto-discovery
      if mem.current.is_none() {
        let mut matched_key = String::new();
        let mut matched_exe = String::new();

        // 2a. Check user's saved library seeds (My Games + Offline Games, including Riot --launch-product= & .lnk)
        let seeds_snapshot = mem.seeds.clone();
        for seed in seeds_snapshot {
          let watch_exes = resolve_seed_watch_exes(&seed.path, &seed.name);
          if watch_exes.is_empty() {
            continue;
          }
          if let Some((active_ex, pid)) = find_running_watch_exe(&watch_exes, "", &running, &ignored) {
            let full = query_pid_full_path(pid);
            let today = today_ymd();
            let ep = now_epoch();
            if let Some(existing) = mem.ledger.entries.iter_mut().find(|e| e.linked_id == seed.id || (e.linked_id.is_empty() && (e.exe_name == active_ex || e.watch_exes.contains(&active_ex)))) {
              existing.linked_id = seed.id.clone();
              existing.name = seed.name.clone();
              existing.exe_name = active_ex.clone();
              existing.watch_exes = watch_exes;
              if !full.is_empty() { existing.exe_path = full; }
              if !seed.kind.is_empty() { existing.kind = seed.kind.clone(); }
              existing.auto_discovered = false;
              matched_key = existing.key.clone();
            } else {
              let k = format!("lib_{}", seed.id);
              mem.ledger.entries.push(GameWatchEntry {
                key: k.clone(),
                linked_id: seed.id,
                name: seed.name,
                exe_name: active_ex.clone(),
                watch_exes,
                exe_path: if full.is_empty() { seed.path } else { full },
                kind: if seed.kind.is_empty() { "offline".into() } else { seed.kind },
                auto_discovered: false,
                first_played_date: today.clone(),
                last_played_date: today,
                last_played_epoch: ep,
                ..Default::default()
              });
              matched_key = k;
              mem.dirty = true;
            }
            matched_exe = active_ex;
            break;
          }
        }

        // 2b. Check previously auto-discovered entries already in ledger
        if matched_key.is_empty() {
          for ent in &mem.ledger.entries {
            if let Some((active_ex, _)) = find_running_watch_exe(&ent.watch_exes, &ent.exe_name, &running, &ignored) {
              matched_key = ent.key.clone();
              matched_exe = active_ex;
              break;
            }
          }
        }

        // 2c. Choice 2-B: Auto-discover any new PC game currently running in the foreground
        if matched_key.is_empty() && fg_pid > 4 && !fg_exe.is_empty() && !ignored.contains(&fg_exe) {
          let full_fg = query_pid_full_path(fg_pid);
          if looks_like_pc_game_binary(&fg_exe, &full_fg) {
            let title = clean_folder_game_title(&full_fg, &fg_exe);
            let k = format!("auto_{}", fg_exe.trim_end_matches(".exe").replace(|c: char| !c.is_ascii_alphanumeric(), "_"));
            let today = today_ymd();
            let ep = now_epoch();
            mem.ledger.entries.push(GameWatchEntry {
              key: k.clone(),
              linked_id: String::new(),
              name: title,
              exe_name: fg_exe.clone(),
              exe_path: full_fg,
              kind: "discovered".into(),
              auto_discovered: true,
              first_played_date: today.clone(),
              last_played_date: today,
              last_played_epoch: ep,
              ..Default::default()
            });
            matched_key = k;
            matched_exe = fg_exe;
            mem.dirty = true;
          }
        }

        if !matched_key.is_empty() {
          last_game_front = Instant::now();
          mem.current = Some(LiveSession {
            key: matched_key,
            exe_lower: matched_exe,
            session_seconds: 0,
            is_afk: user_is_afk,
            counted_session_bump: false,
          });
        }
      }

      if mem.dirty && last_disk_save.elapsed() >= Duration::from_secs(30) {
        save_disk_ledger(&mem.ledger);
        mem.dirty = false;
        last_disk_save = Instant::now();
      }
    }
  });
}

// ======================= TAURI COMMANDS =======================

#[tauri::command]
pub async fn get_game_watcher_report(window: Window) -> Result<GameWatcherReport, String> {
  assert_trusted_window(&window)?;
  let guard = watcher_mutex().lock().map_err(|e| e.to_string())?;
  Ok(build_report_unlocked(&guard))
}

#[tauri::command]
pub async fn sync_watched_library(window: Window, seeds: Vec<LibraryWatchSeed>) -> Result<usize, String> {
  assert_trusted_window(&window)?;
  let mut guard = watcher_mutex().lock().map_err(|e| e.to_string())?;
  let count = seeds.len();
  // Ensure library games with a valid .exe path appear in the watcher table immediately (even at 0m before first launch)
  for s in &seeds {
    let watch_exes = resolve_seed_watch_exes(&s.path, &s.name);
    if watch_exes.is_empty() {
      continue;
    }
    let primary_ex = watch_exes[0].clone();
    if let Some(existing) = guard.ledger.entries.iter_mut().find(|e| e.linked_id == s.id || (e.linked_id.is_empty() && (e.exe_name == primary_ex || e.watch_exes.contains(&primary_ex)))) {
      existing.linked_id = s.id.clone();
      existing.name = s.name.clone();
      existing.exe_name = primary_ex;
      existing.watch_exes = watch_exes;
      if !s.kind.is_empty() {
        existing.kind = s.kind.clone();
      }
      existing.auto_discovered = false;
      // FIX #286: a saved Finished mark is kept, even if the game is listed as online.
    } else {
      guard.ledger.entries.push(GameWatchEntry {
        key: format!("lib_{}", s.id),
        linked_id: s.id.clone(),
        name: s.name.clone(),
        exe_name: primary_ex,
        watch_exes,
        exe_path: s.path.clone(),
        kind: if s.kind.is_empty() { "offline".into() } else { s.kind.clone() },
        auto_discovered: false,
        ..Default::default()
      });
      guard.dirty = true;
    }
  }
  guard.seeds = seeds;
  if guard.dirty {
    save_disk_ledger(&guard.ledger);
    guard.dirty = false;
  }
  Ok(count)
}

#[tauri::command]
pub async fn mark_game_finished(
  window: Window,
  key: String,
  finished: bool,
  note: String,
  override_finish_minutes: Option<u64>,
) -> Result<GameWatcherReport, String> {
  assert_trusted_window(&window)?;
  let mut guard = watcher_mutex().lock().map_err(|e| e.to_string())?;
  let clean_note: String = note.trim().chars().take(140).collect();
  if let Some(ent) = guard.ledger.entries.iter_mut().find(|e| e.key == key) {
    if finished && is_endless_competitive_game(&ent.name, &ent.exe_name, &ent.kind) {
      return Err("Online and competitive multiplayer games cannot be marked as finished.".into());
    }
    ent.finished = finished;
    if finished {
      ent.finished_date = today_ymd();
      let custom_secs = override_finish_minutes.unwrap_or(0).saturating_mul(60);
      if custom_secs > 0 {
        ent.seconds_to_finish = custom_secs;
        if ent.total_seconds < custom_secs {
          ent.total_seconds = custom_secs;
        }
      } else {
        ent.seconds_to_finish = ent.total_seconds;
      }
      ent.finish_note = clean_note;
    } else {
      ent.finished_date.clear();
      ent.seconds_to_finish = 0;
    }
  }
  if guard.prompt.as_ref().map(|p| p.key == key).unwrap_or(false) {
    guard.prompt = None;
  }
  save_disk_ledger(&guard.ledger);
  guard.dirty = false;
  Ok(build_report_unlocked(&guard))
}

#[tauri::command]
pub async fn adjust_game_playtime(
  window: Window,
  key: String,
  total_minutes: u64,
) -> Result<GameWatcherReport, String> {
  assert_trusted_window(&window)?;
  let mut guard = watcher_mutex().lock().map_err(|e| e.to_string())?;
  let secs = total_minutes.min(600_000).saturating_mul(60);
  if let Some(ent) = guard.ledger.entries.iter_mut().find(|e| e.key == key) {
    ent.total_seconds = secs;
    if ent.finished && ent.seconds_to_finish == 0 {
      ent.seconds_to_finish = secs;
    }
  }
  save_disk_ledger(&guard.ledger);
  guard.dirty = false;
  Ok(build_report_unlocked(&guard))
}

// FIX #258: saves how often to remind about a break. 0 switches it off.
#[tauri::command]
pub async fn set_break_reminder(window: Window, minutes: u32) -> Result<GameWatcherReport, String> {
  assert_trusted_window(&window)?;
  let mut guard = watcher_mutex().lock().map_err(|e| e.to_string())?;
  guard.ledger.break_minutes = minutes.min(480);
  save_disk_ledger(&guard.ledger);
  Ok(build_report_unlocked(&guard))
}

#[tauri::command]
pub async fn dismiss_closed_game_prompt(window: Window, key: String) -> Result<(), String> {
  assert_trusted_window(&window)?;
  let mut guard = watcher_mutex().lock().map_err(|e| e.to_string())?;
  if key.is_empty() || guard.prompt.as_ref().map(|p| p.key == key).unwrap_or(false) {
    guard.prompt = None;
  }
  Ok(())
}

#[tauri::command]
pub async fn remove_watched_game(
  window: Window,
  key: String,
  ignore_future: bool,
) -> Result<GameWatcherReport, String> {
  assert_trusted_window(&window)?;
  let mut guard = watcher_mutex().lock().map_err(|e| e.to_string())?;
  let mut removed_exe = String::new();
  guard.ledger.entries.retain(|e| {
    if e.key == key {
      removed_exe = e.exe_name.clone();
      false
    } else {
      true
    }
  });
  if ignore_future && !removed_exe.is_empty() && !guard.ledger.ignored_exes.contains(&removed_exe) {
    guard.ledger.ignored_exes.push(removed_exe);
  }
  if guard.prompt.as_ref().map(|p| p.key == key).unwrap_or(false) {
    guard.prompt = None;
  }
  save_disk_ledger(&guard.ledger);
  guard.dirty = false;
  Ok(build_report_unlocked(&guard))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_riot_client_is_never_a_game() {
    let client = r"C:\Riot Games\Riot Client\RiotClientElectron\Riot Client.exe";
    assert!(!looks_like_pc_game_binary("riot client.exe", client));
    assert!(looks_like_pc_game_binary("lor.exe", r"C:\Riot Games\LoR\live\Game\LoR.exe"));
  }

  #[test]
  fn shortcuts_lead_to_the_real_game() {
    let riot = r#""C:\Riot Games\Riot Client\RiotClientServices.exe" --launch-product=bacon --launch-patchline=live"#;
    assert_eq!(resolve_seed_watch_exes(riot, "Any Name"), vec!["lor.exe"]);
    assert_eq!(
      resolve_seed_watch_exes(r"C:\Riot Games\League of Legends\LeagueClient.exe", "League"),
      vec!["league of legends.exe"]
    );
    assert_eq!(resolve_seed_watch_exes(r"D:\Games\Elden Ring\eldenring.exe", "Elden Ring"), vec!["eldenring.exe"]);
  }

  #[test]
  fn loading_keeps_finished_marks_and_drops_the_riot_client() {
    let story = GameWatchEntry {
      key: "a".into(),
      name: "Story Game".into(),
      exe_name: "story.exe".into(),
      watch_exes: vec!["story.exe".into()],
      kind: "online".into(),
      finished: true,
      ..Default::default()
    };
    let client = GameWatchEntry {
      key: "b".into(),
      name: "Riot Client".into(),
      exe_name: "riot client.exe".into(),
      auto_discovered: true,
      ..Default::default()
    };
    let ledger = sanitize_loaded_ledger(DiskLedger { entries: vec![story, client], ..Default::default() });
    assert_eq!(ledger.entries.len(), 1);
    // FIX #286: a wrong "online" label hides the button, but never erases the mark.
    assert!(ledger.entries[0].finished);
    assert!(!ledger.entries[0].can_finish);
  }

  #[test]
  fn game_names_come_from_the_folder() {
    assert_eq!(clean_folder_game_title(r"D:\Games\My_Story Game\bin\game1.exe", "game1.exe"), "My Story Game");
    assert_eq!(clean_folder_game_title(r"D:\Games\Hades II\Ship\Hades2.exe", "hades2.exe"), "Hades II");
  }

  #[test]
  fn an_old_playtime_file_can_still_be_read() {
    let old: DiskLedger = serde_json::from_str(r#"{"entries":[{"key":"a","total_seconds":3600}]}"#).unwrap();
    assert_eq!(old.entries[0].total_seconds, 3600);
    assert_eq!(old.break_minutes, 0);
  }
}
