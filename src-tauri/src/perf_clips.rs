#![allow(dead_code)]
use crate::autoclip;
use crate::hw_sensors::{self, CpuSnap, GpuRawSnap};
use crate::mp4_trim;
use crate::webdock;
use crate::win_utils::{clean_command, wide_null, WIN_EXPLORER};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime as StdSysTime, UNIX_EPOCH};
use tauri::{
  AppHandle, GlobalShortcutManager, Manager, State, WindowBuilder, WindowUrl,
};

const GWL_EXSTYLE: i32 = -20;
const WS_EX_TRANSPARENT: isize = 0x00000020;
const LWA_ALPHA: u32 = 0x00000002;
const SWP_NOACTIVATE: u32 = 0x0010;

const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWCP_DONOTROUND: u32 = 1;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
const VREFRESH: i32 = 116;

const TH32CS_SNAPPROCESS: u32 = 0x00000002;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

const INPUT_KEYBOARD: u32 = 1;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const VK_LWIN: u16 = 0x5B;
const VK_F8: u16 = 0x77;
const VK_F10: u16 = 0x79;

// FIX #84: the HUD may not ask for readings more often than this
const MIN_POLL_MS: u32 = 500;
const MAX_POLL_MS: u32 = 10_000;
// FIX #83: two windows asking close together share one reading
const SHARED_SAMPLE_GAP: Duration = Duration::from_millis(400);

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct FileTime { low: u32, high: u32 }
#[repr(C)]
pub(crate) struct MemoryStatusEx { dw_length: u32, dw_memory_load: u32, ull_total_phys: u64, ull_avail_phys: u64, ull_total_page_file: u64, ull_avail_page_file: u64, ull_total_virtual: u64, ull_avail_virtual: u64, ull_avail_extended_virtual: u64 }
#[repr(C)]
pub(crate) struct ProcessEntry32W { dw_size: u32, cnt_usage: u32, th32_process_id: u32, th32_default_heap_id: usize, th32_module_id: u32, cnt_threads: u32, th32_parent_process_id: u32, pc_pri_class_base: i32, dw_flags: u32, sz_exe_file: [u16; 260] }
#[repr(C)]
pub(crate) struct ProcessMemoryCounters { cb: u32, page_fault_count: u32, peak_working_set_size: usize, working_set_size: usize, quota_peak_paged_pool: usize, quota_paged_pool: usize, quota_peak_non_paged_pool: usize, quota_non_paged_pool: usize, pagefile_usage: usize, peak_pagefile_usage: usize }
#[repr(C)]
#[derive(Copy, Clone)]
pub(crate) struct Input64 { input_type: u32, _pad0: u32, w_vk: u16, w_scan: u16, dw_flags: u32, time: u32, _pad1: u32, dw_extra_info: usize, _union_pad: u64 }
#[repr(C)]
struct BrowseInfoW { hwnd_owner: *mut c_void, pidl_root: *mut c_void, psz_display_name: *mut u16, lpsz_title: *const u16, ul_flags: u32, lpfn: *const c_void, l_param: isize, i_image: i32 }
#[repr(C)]
#[derive(Default)]
struct SystemPowerStatus { ac_line_status: u8, battery_flag: u8, battery_life_percent: u8, system_status_flag: u8, battery_life_time: u32, battery_full_life_time: u32 }
#[repr(C)]
#[derive(Default)]
struct WinSysTime { year: u16, month: u16, dow: u16, day: u16, hour: u16, min: u16, sec: u16, ms: u16 }

#[link(name = "kernel32")]
extern "system" {
  fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
  fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
  fn GetCurrentProcessId() -> u32;
  fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> *mut c_void;
  fn Process32FirstW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
  fn Process32NextW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
  fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> *mut c_void;
  fn CloseHandle(h_object: *mut c_void) -> i32;
  fn K32GetProcessMemoryInfo(h_process: *mut c_void, ppsmem: *mut ProcessMemoryCounters, cb: u32) -> i32;
  fn GetSystemPowerStatus(sps: *mut SystemPowerStatus) -> i32;
  fn GetLocalTime(st: *mut WinSysTime);
}
#[link(name = "user32")]
extern "system" {
  fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
  fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, new_long: isize) -> isize;
  fn SetLayeredWindowAttributes(hwnd: *mut c_void, cr_key: u32, b_alpha: u8, dw_flags: u32) -> i32;
  fn SetWindowPos(hwnd: *mut c_void, hwnd_after: *mut c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
  fn SendInput(c_inputs: u32, p_inputs: *const Input64, cb_size: i32) -> u32;
  fn GetDC(hwnd: *mut c_void) -> *mut c_void;
  fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
}
#[link(name = "gdi32")]
extern "system" { fn GetDeviceCaps(hdc: *mut c_void, index: i32) -> i32; }
#[link(name = "dwmapi")]
extern "system" { fn DwmSetWindowAttribute(hwnd: *mut c_void, attr: u32, pv_attr: *const c_void, cb_attr: u32) -> i32; }
#[link(name = "bcrypt")]
extern "system" { fn BCryptGenRandom(h_algorithm: *mut c_void, pb_buffer: *mut u8, cb_buffer: u32, dw_flags: u32) -> i32; }
#[link(name = "shell32")]
extern "system" {
  fn SHBrowseForFolderW(lpbi: *mut BrowseInfoW) -> *mut c_void;
  fn SHGetPathFromIDListW(pidl: *const c_void, psz_path: *mut u16) -> i32;
}
#[link(name = "ole32")]
extern "system" {
  fn CoInitializeEx(pv: *mut c_void, co: u32) -> i32;
  fn CoUninitialize();
  fn CoTaskMemFree(pv: *mut c_void);
}

#[derive(Serialize, Clone)]
pub struct TopProcItem { pub name: String, pub ram_mb: u32 }

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct OverlayHudStyle {
  pub visible: bool,
  pub preset: String,
  pub corner: String,
  pub layout: String,
  pub backdrop: String,
  pub accent: String,
  pub scale: String,
  pub opacity: u8,
  pub metrics: String,
  pub show_graphs: bool,
  pub show_bars: bool,
  pub clip_toast: bool,
  pub safe_top_offset: bool,
  pub poll_ms: u32,
  pub unlocked: bool,
  pub custom_x: i32,
  pub custom_y: i32,
  pub fit_w: f64,
  pub fit_h: f64,
  pub columns: u8,
  pub label_mode: String,
  pub exact_decimals: bool,
  pub temp_alert: bool,
  pub no_bg: bool,
  pub bg_color: String,
  pub text_color: String,
  pub radius_px: u8,
}

impl Default for OverlayHudStyle {
  fn default() -> Self {
    Self {
      visible: false,
      preset: "nvidia_stats".into(),
      corner: "top-right".into(),
      layout: "horizontal".into(),
      backdrop: "nv_tiles".into(),
      accent: "#76b900".into(),
      scale: "md".into(),
      opacity: 92,
      metrics: "fps,gpu,temp,gpu_clock,gpu_power,vram_clock,cpu,cpu_temp,cpu_clock,cpu_power".into(),
      show_graphs: false,
      show_bars: true,
      clip_toast: true,
      safe_top_offset: true,
      poll_ms: 1200,
      unlocked: false,
      custom_x: -1,
      custom_y: -1,
      fit_w: 280.0,
      fit_h: 160.0,
      columns: 2,
      label_mode: "full".into(),
      exact_decimals: true,
      temp_alert: true,
      no_bg: false,
      bg_color: "#0b0e14".into(),
      text_color: "#f8fafc".into(),
      radius_px: 16,
    }
  }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct GameClipRule { pub game_id: String, pub game_name: String, pub exe_hint: String, pub mode: String, pub events: Vec<String>, pub cooldown_sec: u32, pub post_delay_ms: u32 }
#[derive(Serialize, Clone)]
pub struct ClipTimelineEvent { pub time_label: String, pub game_name: String, pub event_key: String, pub event_label: String, pub backend: String }

#[derive(Serialize, Clone)]
pub struct PerfTelemetry {
  pub fps: u32,
  pub fps_1pct_low: u32,
  pub fps_is_game: bool,
  pub cpu_pct: u32,
  pub cpu: CpuSnap,
  pub ram_used_gb: String,
  pub ram_total_gb: String,
  pub ram_pct: u32,
  pub zm_ram_mb: u32,
  // FIX #38: passes every has_* flag through, so a missing reading is never shown as 0
  pub gpu: GpuRawSnap,
  pub top_procs: Vec<TopProcItem>,
  pub overlay_visible: bool,
  pub active_game: String,
  pub watched_game: String,
  pub active_player: String,
  pub session_clips_count: u32,
  pub last_clip_note: String,
  pub timeline: Vec<ClipTimelineEvent>,
  pub hud_style: OverlayHudStyle,
  pub display_hz: u32,
  pub ac_plugged: bool,
  pub battery_pct: u32,
  pub clock_text: String,
  pub clip_storage_used_mb: u64,
  pub clip_storage_limit_gb: u32,
  pub clip_storage_warning: String,
}

#[derive(Serialize)]
pub struct FreeRamReport { pub closed_tab: bool, pub trimmed_processes: u32, pub freed_mb: u32, pub ram_after_gb: String }
#[derive(Serialize, Clone)]
pub struct ClipEntry { pub index: usize, pub file_name: String, pub full_path: String, pub size_mb: String, pub modified_label: String, pub stream_url: String }

pub struct PerfInner {
  pub prev_cpu: (u64, u64),
  pub prev_cpu_at: Option<Instant>,
  pub prev_cpu_pct: u32,
  pub gpu_cache: Option<(Instant, GpuRawSnap)>,
  pub hud: OverlayHudStyle,
  pub overlay_hotkey: String,
  pub clip_hotkey: String,
  pub clip_backend: String,
  pub custom_clips_folder: String,
  pub rules: Vec<GameClipRule>,
  pub active_game: String,
  pub active_player: String,
  pub session_clips_count: u32,
  pub last_clip_note: String,
  pub timeline: Vec<ClipTimelineEvent>,
  pub clips_server_port: Option<u16>,
  pub indexed_clips: Vec<PathBuf>,
  pub gsi_started: bool,
  pub clip_storage_limit_gb: u32,
  pub clip_storage_mode: String,
  pub clip_storage_used_mb: u64,
  pub clip_storage_warning: String,
}

pub struct PerfClipsState(pub Mutex<PerfInner>);
impl Default for PerfClipsState {
  fn default() -> Self {
    Self(Mutex::new(PerfInner {
      prev_cpu: (0, 0),
      prev_cpu_at: None,
      prev_cpu_pct: 0,
      gpu_cache: None,
      hud: OverlayHudStyle::default(),
      overlay_hotkey: "Alt+Shift+O".into(),
      clip_hotkey: "Alt+Shift+C".into(),
      clip_backend: "nvidia".into(),
      custom_clips_folder: String::new(),
      rules: Vec::new(),
      active_game: String::new(),
      active_player: String::new(),
      session_clips_count: 0,
      last_clip_note: "Clip engine ready (Auto-Clip is opt-in per game)".into(),
      timeline: Vec::new(),
      clips_server_port: None,
      indexed_clips: Vec::new(),
      gsi_started: false,
      clip_storage_limit_gb: 0,
      clip_storage_mode: "warn".into(),
      clip_storage_used_mb: 0,
      clip_storage_warning: String::new(),
    }))
  }
}

pub fn with_perf<R>(app: &AppHandle, f: impl FnOnce(&mut PerfInner) -> R) -> Option<R> {
  let st = app.state::<PerfClipsState>();
  let res = match st.0.lock() {
    Ok(mut guard) => Some(f(&mut guard)),
    Err(_) => None,
  };
  res
}

fn ft_u64(ft: FileTime) -> u64 { ((ft.high as u64) << 32) | (ft.low as u64) }

pub(crate) fn read_sys_mem() -> (u64, u64, u32) {
  unsafe {
    let mut mem: MemoryStatusEx = std::mem::zeroed();
    mem.dw_length = std::mem::size_of::<MemoryStatusEx>() as u32;
    GlobalMemoryStatusEx(&mut mem);
    (mem.ull_total_phys.saturating_sub(mem.ull_avail_phys), mem.ull_total_phys, mem.dw_memory_load)
  }
}

pub(crate) fn read_power_hz_clock() -> (u32, bool, u32, String) {
  unsafe {
    // 0 means Windows did not report a refresh rate
    // FIX #213: prefer active foreground monitor refresh rate, falling back to primary DC
    let mut hz = hw_sensors::active_monitor_refresh_hz();
    if hz == 0 {
      let hdc = GetDC(std::ptr::null_mut());
      if !hdc.is_null() {
        let r = GetDeviceCaps(hdc, VREFRESH);
        ReleaseDC(std::ptr::null_mut(), hdc);
        if r > 1 { hz = r as u32; }
      }
    }
    let mut sps = SystemPowerStatus::default();
    let (ac, bat) = if GetSystemPowerStatus(&mut sps) != 0 {
      (sps.ac_line_status != 0, sps.battery_life_percent as u32)
    } else {
      (true, 255)
    };
    let mut st = WinSysTime::default();
    GetLocalTime(&mut st);
    let ampm = if st.hour >= 12 { "PM" } else { "AM" };
    let h12 = match st.hour % 12 { 0 => 12, x => x };
    let clk = format!("{:02}:{:02} {}", h12, st.min, ampm);
    (hz, ac, bat, clk)
  }
}

// Returns (ZM Core private memory in MB, the biggest other processes by RAM in use).
pub(crate) fn scan_proc_ram_sync() -> (u32, Vec<TopProcItem>) {
  unsafe {
    let root_pid = GetCurrentProcessId();
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap.is_null() || (snap as isize) == -1 { return (0, Vec::new()); }
    let mut raw_list: Vec<(u32, u32, String)> = Vec::new();
    let mut pe: ProcessEntry32W = std::mem::zeroed();
    pe.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
    if Process32FirstW(snap, &mut pe) != 0 {
      loop {
        let end = pe.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(pe.sz_exe_file.len());
        raw_list.push((pe.th32_process_id, pe.th32_parent_process_id, String::from_utf16_lossy(&pe.sz_exe_file[..end])));
        if Process32NextW(snap, &mut pe) == 0 { break; }
      }
    }
    CloseHandle(snap);
    let mut zm_tree = HashSet::new();
    zm_tree.insert(root_pid);
    for _ in 0..4 {
      let mut added = false;
      for (pid, ppid, _) in &raw_list { if zm_tree.contains(ppid) && zm_tree.insert(*pid) { added = true; } }
      if !added { break; }
    }
    let mut zm_bytes: usize = 0;
    let mut agg: HashMap<String, usize> = HashMap::new();
    for (pid, _, nm) in &raw_list {
      if *pid <= 4 { continue; }
      let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, *pid);
      if h.is_null() { continue; }
      let mut pmc: ProcessMemoryCounters = std::mem::zeroed();
      pmc.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
      if K32GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
        // FIX #65: private bytes are what ZM Core really uses. The working set can be made to look tiny.
        if zm_tree.contains(pid) { zm_bytes += pmc.pagefile_usage; }
        else { *agg.entry(nm.clone()).or_insert(0) += pmc.working_set_size; }
      }
      CloseHandle(h);
    }
    let mut top: Vec<TopProcItem> = agg
      .into_iter()
      .map(|(name, b)| TopProcItem { name, ram_mb: (b / (1024 * 1024)) as u32 })
      .filter(|x| x.ram_mb >= 25)
      .collect();
    top.sort_by(|a, b| b.ram_mb.cmp(&a.ram_mb));
    top.truncate(5);
    ((zm_bytes / (1024 * 1024)) as u32, top)
  }
}

// FIX #301: enforce window-trust checks across all HUD, telemetry, and clip commands
#[tauri::command]
pub async fn get_perf_telemetry(window: tauri::Window, state: State<'_, PerfClipsState>, include_procs: bool) -> Result<PerfTelemetry, String> {
  crate::security::assert_trusted_window(&window)?;
  let (prev_cpu, prev_at, prev_pct, cached_gpu, hud, act_game, act_player, cnt, note, tl) = {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    let cg = g.gpu_cache.as_ref().and_then(|(ts, s)| if ts.elapsed() < SHARED_SAMPLE_GAP { Some(s.clone()) } else { None });
    (g.prev_cpu, g.prev_cpu_at, g.prev_cpu_pct, cg, g.hud.clone(), g.active_game.clone(), g.active_player.clone(), g.session_clips_count, g.last_clip_note.clone(), g.timeline.clone())
  };
  let gpu_was_cached = cached_gpu.is_some();

  let (cpu_snap, cpu_fresh, used_b, tot_b, ram_pct, gpu, zm_mb, top_procs, hz, ac, bat, clk) =
    tauri::async_runtime::spawn_blocking(move || {
      // FIX #83: do not restart the CPU measurement if the other window just took one
      let reuse = prev_at.map(|t| t.elapsed() < SHARED_SAMPLE_GAP).unwrap_or(false);
      let mut cpu_fresh: Option<((u64, u64), u32)> = None;
      let basic_cpu_pct = if reuse {
        prev_pct
      } else {
        let (mut idle, mut kern, mut usr) = (FileTime::default(), FileTime::default(), FileTime::default());
        unsafe { GetSystemTimes(&mut idle, &mut kern, &mut usr); }
        let (i_now, t_now) = (ft_u64(idle), ft_u64(kern) + ft_u64(usr));
        let (d_i, d_t) = (i_now.saturating_sub(prev_cpu.0), t_now.saturating_sub(prev_cpu.1));
        let pct = if d_t > 0 { (100u64.saturating_sub((d_i * 100) / d_t) as u32).min(100) } else { 0 };
        cpu_fresh = Some(((i_now, t_now), pct));
        pct
      };

      let (cpu_s, gpu_opt) = hw_sensors::sample_hardware_sync(basic_cpu_pct, cached_gpu.is_none());
      let gpu_snap = match cached_gpu {
        Some(cg) => cg,
        None => gpu_opt.unwrap_or_default(),
      };

      let (used, tot, rpct) = read_sys_mem();
      let (zm_ram, procs) = if include_procs { scan_proc_ram_sync() } else { (0, Vec::new()) };
      let (hz, ac, bat, clk) = read_power_hz_clock();
      (cpu_s, cpu_fresh, used, tot, rpct, gpu_snap, zm_ram, procs, hz, ac, bat, clk)
    }).await.map_err(|e| e.to_string())?;

  let (clip_used_mb, clip_lim_gb, clip_warn) = {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    if let Some((times, pct)) = cpu_fresh {
      g.prev_cpu = times;
      g.prev_cpu_pct = pct;
      g.prev_cpu_at = Some(Instant::now());
    }
    if !gpu_was_cached {
      g.gpu_cache = Some((Instant::now(), gpu.clone()));
    }
    (g.clip_storage_used_mb, g.clip_storage_limit_gb, g.clip_storage_warning.clone())
  };

  Ok(PerfTelemetry {
    fps: cpu_snap.fps,
    fps_1pct_low: cpu_snap.fps_1pct_low,
    fps_is_game: cpu_snap.fps_is_game,
    cpu_pct: cpu_snap.util_pct,
    cpu: cpu_snap,
    ram_used_gb: format!("{:.1}", (used_b as f64) / 1073741824.0),
    ram_total_gb: format!("{:.0}", (tot_b as f64) / 1073741824.0),
    ram_pct,
    zm_ram_mb: zm_mb,
    gpu,
    top_procs,
    overlay_visible: hud.visible,
    active_game: act_game,
    watched_game: crate::game_watcher::current_game_name().unwrap_or_default(),
    active_player: act_player,
    session_clips_count: cnt,
    last_clip_note: note,
    timeline: tl,
    hud_style: hud,
    display_hz: hz,
    ac_plugged: ac,
    battery_pct: bat,
    clock_text: clk,
    clip_storage_used_mb: clip_used_mb,
    clip_storage_limit_gb: clip_lim_gb,
    clip_storage_warning: clip_warn,
  })
}

// FIX #64/#8: only closes ZM Core's own web tab. Other programs' memory is never touched.
#[tauri::command]
pub async fn free_up_resources(window: tauri::Window, app: AppHandle) -> Result<FreeRamReport, String> {
  crate::security::assert_main_window(&window)?;
  let closed_tab = webdock::has_docked_site(&app);
  let (before_mb, _) = tauri::async_runtime::spawn_blocking(scan_proc_ram_sync)
    .await
    .map_err(|e| e.to_string())?;
  let _ = webdock::sleep_tabs_internal(&app, false);
  tauri::async_runtime::spawn_blocking(move || {
    if closed_tab { std::thread::sleep(Duration::from_millis(800)); }
    let (after_mb, _) = scan_proc_ram_sync();
    let (used_now, _, _) = read_sys_mem();
    FreeRamReport {
      closed_tab,
      trimmed_processes: 0,
      freed_mb: if closed_tab { before_mb.saturating_sub(after_mb) } else { 0 },
      ram_after_gb: format!("{:.1}", (used_now as f64) / 1073741824.0),
    }
  }).await.map_err(|e| e.to_string())
}

static DRAGGING_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HIDDEN_OWNER_HWND: OnceLock<isize> = OnceLock::new();
static ORIG_OVERLAY_WNDPROCS: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();
static UNLOCKED_OVERLAY_HWNDS: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();

type WndProcFn = unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize;

#[repr(C)]
#[derive(Copy, Clone)]
struct TaskbarGuid { d1: u32, d2: u16, d3: u16, d4: [u8; 8] }

const CLSID_TASKBAR_LIST: TaskbarGuid = TaskbarGuid {
  d1: 0x56fd_f344, d2: 0xfd6d, d3: 0x11d0,
  d4: [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xa0, 0x90],
};
const IID_ITASKBAR_LIST: TaskbarGuid = TaskbarGuid {
  d1: 0x56fd_f342, d2: 0xfd6d, d3: 0x11d0,
  d4: [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xa0, 0x90],
};

#[repr(C)]
struct StyleStruct { style_old: u32, style_new: u32 }

#[repr(C)]
pub(crate) struct DwmMargins { left: i32, right: i32, top: i32, bottom: i32 }

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct WinPoint { x: i32, y: i32 }

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct WinRect { left: i32, top: i32, right: i32, bottom: i32 }

#[repr(C)]
pub(crate) struct AccentPolicy {
  accent_state: u32,
  accent_flags: u32,
  gradient_color: u32,
  animation_id: u32,
}

#[repr(C)]
pub(crate) struct WinCompAttrData {
  attrib: u32,
  pv_data: *mut c_void,
  cb_data: usize,
}

#[link(name = "dwmapi")]
extern "system" {
  fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, margins: *const DwmMargins) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
  fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
  fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
  fn GetCurrentThreadId() -> u32;
}

#[link(name = "user32")]
extern "system" {
  fn GetCursorPos(lp_point: *mut WinPoint) -> i32;
  fn GetWindowRect(hwnd: *mut c_void, lp_rect: *mut WinRect) -> i32;
  fn GetAsyncKeyState(v_key: i32) -> i16;
  fn GetSystemMetrics(n_index: i32) -> i32;
  fn GetWindowThreadProcessId(hwnd: *mut c_void, lpdw_process_id: *mut u32) -> u32;
  fn CreateWindowExW(
    dw_ex_style: u32, lp_class_name: *const u16, lp_window_name: *const u16, dw_style: u32,
    x: i32, y: i32, n_width: i32, n_height: i32,
    h_wnd_parent: *mut c_void, h_menu: *mut c_void, h_instance: *mut c_void, lp_param: *mut c_void,
  ) -> *mut c_void;
  fn ShowWindow(hwnd: *mut c_void, n_cmd_show: i32) -> i32;
  fn CallWindowProcW(lp_prev_wnd_func: WndProcFn, hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
  fn DefWindowProcW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
}

#[link(name = "ole32")]
extern "system" {
  fn CoCreateInstance(
    rclsid: *const TaskbarGuid, p_unk_outer: *mut c_void, dw_cls_context: u32,
    riid: *const TaskbarGuid, ppv: *mut *mut c_void,
  ) -> i32;
}

const GWLP_WNDPROC_IDX: i32 = -4;
const GWLP_HWNDPARENT_IDX: i32 = -8;
const GWL_STYLE_IDX: i32 = -16;
const WS_POPUP_U32: u32 = 0x8000_0000;
const BAD_FRAME_STYLES_U32: u32 = 0x00C0_0000 | 0x0080_0000 | 0x0040_0000 | 0x0008_0000 | 0x0004_0000 | 0x0002_0000 | 0x0001_0000;
const BAD_EX_STYLES_U32: u32 = 0x0004_0000 | 0x0002_0000 | 0x0000_0200 | 0x0000_0100 | 0x0000_0001;
const ENFORCE_EX_STYLES_U32: u32 = 0x0800_0000 | 0x0008_0000 | 0x0000_0080;

const SWP_NOSIZE_FLAG: u32 = 0x0001;
const SWP_NOMOVE_FLAG: u32 = 0x0002;
const SWP_FRAMECHANGED_FLAG: u32 = 0x0020;
const SW_SHOWNOACTIVATE_CMD: i32 = 4;

const WM_SETTEXT_MSG: u32 = 0x000C;
const WM_ERASEBKGND_MSG: u32 = 0x0014;
const WM_MOUSEACTIVATE_MSG: u32 = 0x0021;
const WM_STYLECHANGING_MSG: u32 = 0x007C;
const WM_SETICON_MSG: u32 = 0x0080;
const WM_NCDESTROY_MSG: u32 = 0x0082;
const WM_NCCALCSIZE_MSG: u32 = 0x0083;
const WM_NCPAINT_MSG: u32 = 0x0085;
const WM_NCACTIVATE_MSG: u32 = 0x0086;
const MA_NOACTIVATE_RET: isize = 3;

const DWMWA_NCRENDERING_POLICY: u32 = 2;
const DWMNCRP_USEWINDOWSTYLE: u32 = 0;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
const DWMSBT_NONE: u32 = 1;

fn wndproc_map() -> &'static Mutex<HashMap<isize, isize>> {
  ORIG_OVERLAY_WNDPROCS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn unlocked_set() -> &'static Mutex<HashSet<isize>> {
  UNLOCKED_OVERLAY_HWNDS.get_or_init(|| Mutex::new(HashSet::new()))
}

unsafe extern "system" fn overlay_shield_wndproc(
  hwnd: *mut c_void,
  msg: u32,
  wparam: usize,
  lparam: isize,
) -> isize {
  match msg {
    WM_STYLECHANGING_MSG => {
      if lparam != 0 {
        let ss = &mut *(lparam as *mut StyleStruct);
        let idx = wparam as i32;
        if idx == GWL_STYLE_IDX {
          ss.style_new = (ss.style_new & !BAD_FRAME_STYLES_U32) | WS_POPUP_U32;
        } else if idx == GWL_EXSTYLE {
          let is_unl = unlocked_set().lock().ok().map(|s| s.contains(&(hwnd as isize))).unwrap_or(false);
          let mut next_ex = (ss.style_new & !BAD_EX_STYLES_U32) | ENFORCE_EX_STYLES_U32;
          if is_unl {
            next_ex &= !(WS_EX_TRANSPARENT as u32);
          } else {
            next_ex |= WS_EX_TRANSPARENT as u32;
          }
          ss.style_new = next_ex;
        }
      }
      return 0;
    }
    WM_NCCALCSIZE_MSG | WM_NCPAINT_MSG | WM_SETTEXT_MSG | WM_SETICON_MSG => {
      return 0;
    }
    WM_NCACTIVATE_MSG | WM_ERASEBKGND_MSG => {
      return 1;
    }
    WM_MOUSEACTIVATE_MSG => {
      return MA_NOACTIVATE_RET;
    }
    _ => {}
  }

  let orig_ptr = if msg == WM_NCDESTROY_MSG {
    let _ = unlocked_set().lock().map(|mut s| s.remove(&(hwnd as isize)));
    wndproc_map().lock().ok().and_then(|mut m| m.remove(&(hwnd as isize))).unwrap_or(0)
  } else {
    wndproc_map().lock().ok().and_then(|m| m.get(&(hwnd as isize)).copied()).unwrap_or(0)
  };

  if orig_ptr != 0 {
    let orig_fn: WndProcFn = std::mem::transmute(orig_ptr);
    CallWindowProcW(orig_fn, hwnd, msg, wparam, lparam)
  } else {
    DefWindowProcW(hwnd, msg, wparam, lparam)
  }
}

unsafe fn ensure_ui_hidden_owner_hwnd() -> isize {
  *HIDDEN_OWNER_HWND.get_or_init(|| {
    let cls = wide_null("STATIC");
    let ttl = wide_null("");
    let h = CreateWindowExW(
      ENFORCE_EX_STYLES_U32,
      cls.as_ptr(),
      ttl.as_ptr(),
      WS_POPUP_U32,
      -32000, -32000, 1, 1,
      std::ptr::null_mut(),
      std::ptr::null_mut(),
      std::ptr::null_mut(),
      std::ptr::null_mut(),
    );
    h as isize
  })
}

pub unsafe fn delete_hwnd_from_taskbar(hwnd: *mut c_void) {
  if hwnd.is_null() { return; }
  let co = CoInitializeEx(std::ptr::null_mut(), 0x2);
  let mut tbl: *mut c_void = std::ptr::null_mut();
  let hr = CoCreateInstance(
    &CLSID_TASKBAR_LIST,
    std::ptr::null_mut(),
    0x17,
    &IID_ITASKBAR_LIST,
    &mut tbl,
  );
  if hr >= 0 && !tbl.is_null() {
    let vtbl = *(tbl as *const *const *const c_void);
    let hr_init: unsafe extern "system" fn(*mut c_void) -> i32 = std::mem::transmute(*vtbl.add(3));
    let del_tab: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 = std::mem::transmute(*vtbl.add(5));
    let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
    if hr_init(tbl) >= 0 {
      let _ = del_tab(tbl, hwnd);
    }
    let _ = release(tbl);
  }
  if co == 0 || co == 1 {
    CoUninitialize();
  }
}

pub unsafe fn force_pure_alpha_composition(hwnd: *mut c_void, unlocked: bool) {
  if hwnd.is_null() { return; }

  if let Ok(mut set) = unlocked_set().lock() {
    if unlocked { set.insert(hwnd as isize); } else { set.remove(&(hwnd as isize)); }
  }

  let owner = ensure_ui_hidden_owner_hwnd();
  if owner != 0 && owner != (hwnd as isize) {
    let cur_owner = GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT_IDX);
    if cur_owner != owner {
      SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT_IDX, owner);
    }
  }

  let shield_addr = overlay_shield_wndproc as *const () as usize as isize;
  let cur_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC_IDX);
  if cur_proc != 0 && cur_proc != shield_addr {
    if let Ok(mut map) = wndproc_map().lock() {
      map.entry(hwnd as isize).or_insert(cur_proc);
    }
    SetWindowLongPtrW(hwnd, GWLP_WNDPROC_IDX, shield_addr);
  }

  let cur_style = GetWindowLongPtrW(hwnd, GWL_STYLE_IDX) as u32;
  let clean_style = ((cur_style & !BAD_FRAME_STYLES_U32) | WS_POPUP_U32) as isize;
  SetWindowLongPtrW(hwnd, GWL_STYLE_IDX, clean_style);

  let mut ex_u32 = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & !BAD_EX_STYLES_U32) | ENFORCE_EX_STYLES_U32;
  if unlocked {
    ex_u32 &= !(WS_EX_TRANSPARENT as u32);
  } else {
    ex_u32 |= WS_EX_TRANSPARENT as u32;
  }
  SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_u32 as isize);
  SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);

  let zero_margins = DwmMargins { left: 0, right: 0, top: 0, bottom: 0 };
  let _ = DwmExtendFrameIntoClientArea(hwnd, &zero_margins);

  let ncrp: u32 = DWMNCRP_USEWINDOWSTYLE;
  let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, &ncrp as *const u32 as *const c_void, 4);
  let sbt: u32 = DWMSBT_NONE;
  let _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &sbt as *const u32 as *const c_void, 4);
  let corner_pref: u32 = DWMWCP_DONOTROUND;
  let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner_pref as *const u32 as *const c_void, 4);
  let border_clr: u32 = DWMWA_COLOR_NONE;
  let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border_clr as *const u32 as *const c_void, 4);

  let u32_w = wide_null("user32.dll");
  let h_u32 = GetModuleHandleW(u32_w.as_ptr());
  if !h_u32.is_null() {
    let proc_addr = GetProcAddress(h_u32, b"SetWindowCompositionAttribute\0".as_ptr());
    if !proc_addr.is_null() {
      let set_wca: unsafe extern "system" fn(*mut c_void, *mut WinCompAttrData) -> i32 = std::mem::transmute(proc_addr);
      let mut policy = AccentPolicy {
        accent_state: 2,
        accent_flags: 2,
        gradient_color: 0x0000_0000,
        animation_id: 0,
      };
      let mut data = WinCompAttrData {
        attrib: 19,
        pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
        cb_data: std::mem::size_of::<AccentPolicy>(),
      };
      let _ = set_wca(hwnd, &mut data);
    }
  }

  let _ = SetWindowPos(
    hwnd,
    (-1isize) as *mut c_void,
    0, 0, 0, 0,
    SWP_NOMOVE_FLAG | SWP_NOSIZE_FLAG | SWP_NOACTIVATE | SWP_FRAMECHANGED_FLAG,
  );
  delete_hwnd_from_taskbar(hwnd);
}

pub fn run_overlay_shield_on_ui_thread(w: &tauri::Window, unlocked: bool, show_no_activate: bool) {
  let Ok(hwnd) = w.hwnd() else { return; };
  let h_val = hwnd.0 as isize;
  let on_ui = unsafe { GetWindowThreadProcessId(h_val as *mut c_void, std::ptr::null_mut()) == GetCurrentThreadId() };
  if on_ui {
    unsafe {
      let hp = h_val as *mut c_void;
      force_pure_alpha_composition(hp, unlocked);
      if show_no_activate {
        let _ = ShowWindow(hp, SW_SHOWNOACTIVATE_CMD);
        force_pure_alpha_composition(hp, unlocked);
      }
    }
  } else {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let _ = w.run_on_main_thread(move || {
      unsafe {
        let hp = h_val as *mut c_void;
        force_pure_alpha_composition(hp, unlocked);
        if show_no_activate {
          let _ = ShowWindow(hp, SW_SHOWNOACTIVATE_CMD);
          force_pure_alpha_composition(hp, unlocked);
        }
      }
      let _ = tx.send(());
    });
    let _ = rx.recv_timeout(Duration::from_millis(250));
  }
}

fn position_and_size_overlay(w: &tauri::Window, hud: &OverlayHudStyle) {
  let lw = hud.fit_w.clamp(32.0, 1280.0);
  let lh = hud.fit_h.clamp(18.0, 760.0);
  let Ok(hwnd) = w.hwnd() else { return; };
  let h = hwnd.0 as *mut c_void;

  let mon_opt = w.current_monitor().ok().flatten().or_else(|| w.primary_monitor().ok().flatten());
  if let Some(mon) = mon_opt {
    let (mp, ms, sc) = (mon.position(), mon.size(), mon.scale_factor());
    let pw = (lw * sc).round() as i32;
    let ph = (lh * sc).round() as i32;

    if DRAGGING_NOW.load(std::sync::atomic::Ordering::Relaxed) {
      unsafe {
        let _ = SetWindowPos(h, (-1isize) as *mut c_void, 0, 0, pw, ph, SWP_NOMOVE_FLAG | SWP_NOACTIVATE);
      }
      return;
    }

    let pad_x = (16.0 * sc).round() as i32;
    let top_extra = if hud.safe_top_offset { (42.0 * sc).round() as i32 } else { 0 };
    let pad_top = (14.0 * sc).round() as i32 + top_extra;
    let pad_bot = (52.0 * sc).round() as i32;

    let min_x = mp.x + 4;
    let min_y = mp.y + 4;
    let max_x = (mp.x + (ms.width as i32) - pw - 4).max(min_x);
    let max_y = (mp.y + (ms.height as i32) - ph - 8).max(min_y);

    let (x, y) = if hud.corner == "free" && hud.custom_x >= 0 && hud.custom_y >= 0 {
      (hud.custom_x.clamp(min_x, max_x), hud.custom_y.clamp(min_y, max_y))
    } else {
      let cx = if hud.corner.contains("left") {
        mp.x + pad_x
      } else if hud.corner.contains("center") {
        mp.x + ((ms.width as i32) - pw) / 2
      } else {
        mp.x + (ms.width as i32) - pw - pad_x
      };
      let cy = if hud.corner.starts_with("mid-") {
        mp.y + ((ms.height as i32) - ph) / 2
      } else if hud.corner.contains("bottom") {
        mp.y + (ms.height as i32) - ph - pad_bot
      } else {
        mp.y + pad_top
      };
      (cx.clamp(min_x, max_x), cy.clamp(min_y, max_y))
    };

    unsafe {
      let _ = SetWindowPos(h, (-1isize) as *mut c_void, x, y, pw, ph, SWP_NOACTIVATE);
    }
  }
}

fn apply_overlay_win32_style(w: &tauri::Window, hud: &OverlayHudStyle, show_now: bool) {
  run_overlay_shield_on_ui_thread(w, hud.unlocked, show_now);
  position_and_size_overlay(w, hud);
  if let Ok(js) = serde_json::to_string(hud) {
    let _ = w.eval(&format!("if(window.applyHudStyle)window.applyHudStyle({});", js));
  }
}

pub async fn set_overlay_hud_internal(app: &AppHandle, requested: OverlayHudStyle) -> Result<bool, String> {
  let mut hud = requested;
  hud.poll_ms = hud.poll_ms.clamp(MIN_POLL_MS, MAX_POLL_MS); // FIX #84
  with_perf(app, |g| { g.hud = hud.clone(); });
  if !hud.visible {
    DRAGGING_NOW.store(false, std::sync::atomic::Ordering::SeqCst);
    if let Some(ow) = app.get_window("zm_overlay") { let _ = ow.close(); }
    return Ok(false);
  }
  let is_new = app.get_window("zm_overlay").is_none();
  let ow = if let Some(existing) = app.get_window("zm_overlay") { existing } else {
    WindowBuilder::new(app, "zm_overlay", WindowUrl::App("overlay.html".into()))
      .title("")
      .decorations(false)
      .transparent(true)
      .always_on_top(true)
      .skip_taskbar(true)
      .resizable(false)
      .focused(false)
      .visible(false)
      .inner_size(hud.fit_w.clamp(44.0, 960.0), hud.fit_h.clamp(24.0, 600.0))
      .build()
      .map_err(|e| e.to_string())?
  };
  position_and_size_overlay(&ow, &hud);
  apply_overlay_win32_style(&ow, &hud, is_new);
  Ok(true)
}

pub fn toggle_overlay_from_hotkey(app: &AppHandle) {
  let handle = app.clone();
  tauri::async_runtime::spawn(async move {
    let Some(mut hud) = with_perf(&handle, |g| g.hud.clone()) else { return; };
    hud.visible = !hud.visible;
    if !hud.visible { hud.unlocked = false; }
    let vis = hud.visible;
    let _ = set_overlay_hud_internal(&handle, hud).await;
    if let Some(mw) = handle.get_window("main") {
      let _ = mw.eval(&format!("if(window.onOverlayHotkeySynced)window.onOverlayHotkeySynced({});", vis));
    }
  });
}

#[tauri::command]
pub async fn sync_perf_overlay(
  window: tauri::Window,
  app: AppHandle,
  hud: Option<OverlayHudStyle>,
  style: Option<OverlayHudStyle>,
  config: Option<OverlayHudStyle>,
  visible: Option<bool>,
  unlocked: Option<bool>,
  preset: Option<String>,
  layout: Option<String>,
  backdrop: Option<String>,
  accent: Option<String>,
  scale: Option<String>,
  metrics: Option<String>,
  show_graphs: Option<bool>,
  show_bars: Option<bool>,
  clip_toast: Option<bool>,
  poll_ms: Option<u32>,
  columns: Option<u32>,
  label_mode: Option<String>,
  exact_decimals: Option<bool>,
  temp_alert: Option<bool>,
  no_bg: Option<bool>,
  bg_color: Option<String>,
  text_color: Option<String>,
  radius_px: Option<u32>,
  opacity: Option<u32>,
  corner: Option<String>,
  custom_x: Option<i32>,
  custom_y: Option<i32>,
  safe_top_offset: Option<bool>,
  fit_w: Option<f64>,
  fit_h: Option<f64>,
) -> Result<bool, String> {
  crate::security::assert_trusted_window(&window)?;
  let resolved = if let Some(h) = hud.or(style).or(config) {
    h
  } else {
    let mut cur = OverlayHudStyle::default();
    with_perf(&app, |g| { cur = g.hud.clone(); });
    if let Some(v) = visible { cur.visible = v; }
    if let Some(v) = unlocked { cur.unlocked = v; }
    if let Some(v) = preset { cur.preset = v; }
    if let Some(v) = layout { cur.layout = v; }
    if let Some(v) = backdrop { cur.backdrop = v; }
    if let Some(v) = accent { cur.accent = v; }
    if let Some(v) = scale { cur.scale = v; }
    if let Some(v) = metrics { cur.metrics = v; }
    if let Some(v) = show_graphs { cur.show_graphs = v; }
    if let Some(v) = show_bars { cur.show_bars = v; }
    if let Some(v) = clip_toast { cur.clip_toast = v; }
    if let Some(v) = poll_ms { cur.poll_ms = v; }
    if let Some(v) = columns { cur.columns = v.min(12) as u8; }
    if let Some(v) = label_mode { cur.label_mode = v; }
    if let Some(v) = exact_decimals { cur.exact_decimals = v; }
    if let Some(v) = temp_alert { cur.temp_alert = v; }
    if let Some(v) = no_bg { cur.no_bg = v; }
    if let Some(v) = bg_color { cur.bg_color = v; }
    if let Some(v) = text_color { cur.text_color = v; }
    if let Some(v) = radius_px { cur.radius_px = v.min(64) as u8; }
    if let Some(v) = opacity { cur.opacity = v.min(100) as u8; }
    if let Some(v) = corner { cur.corner = v; }
    if let Some(v) = custom_x { cur.custom_x = v; }
    if let Some(v) = custom_y { cur.custom_y = v; }
    if let Some(v) = safe_top_offset { cur.safe_top_offset = v; }
    if let Some(v) = fit_w { cur.fit_w = v; }
    if let Some(v) = fit_h { cur.fit_h = v; }
    cur
  };
  set_overlay_hud_internal(&app, resolved).await
}

#[tauri::command]
pub async fn fit_overlay_bounds(window: tauri::Window, app: AppHandle, width: f64, height: f64) -> Result<(), String> {
  crate::security::assert_trusted_window(&window)?;
  let w_clamped = width.clamp(32.0, 1280.0);
  let h_clamped = height.clamp(18.0, 760.0);
  let Some(hud) = with_perf(&app, |g| {
    g.hud.fit_w = w_clamped;
    g.hud.fit_h = h_clamped;
    g.hud.clone()
  }) else { return Ok(()); };
  if let Some(ow) = app.get_window("zm_overlay") {
    position_and_size_overlay(&ow, &hud);
  }
  Ok(())
}

#[tauri::command]
pub async fn control_overlay_drag(window: tauri::Window, app: AppHandle, action: String) -> Result<(i32, i32), String> {
  crate::security::assert_trusted_window(&window)?;
  if action == "start_drag" {
    let Some(ow) = app.get_window("zm_overlay") else { return Ok((0, 0)); };
    let Ok(hwnd) = ow.hwnd() else { return Ok((0, 0)); };
    if DRAGGING_NOW.swap(true, std::sync::atomic::Ordering::SeqCst) {
      return Ok((0, 0));
    }
    let h_val = hwnd.0 as isize;
    let mon_opt = ow.current_monitor().ok().flatten().or_else(|| ow.primary_monitor().ok().flatten());
    let (min_x, min_y, max_r, max_b) = if let Some(m) = mon_opt {
      let (mp, ms) = (m.position(), m.size());
      (mp.x + 2, mp.y + 2, mp.x + (ms.width as i32) - 2, mp.y + (ms.height as i32) - 2)
    } else {
      (0, 0, 3840, 2160)
    };

    let app_cl = app.clone();
    std::thread::spawn(move || {
      unsafe {
        let h_ptr = h_val as *mut c_void;
        let mut pt0 = WinPoint::default();
        let mut rc0 = WinRect::default();
        GetCursorPos(&mut pt0);
        GetWindowRect(h_ptr, &mut rc0);
        let w = (rc0.right - rc0.left).max(32);
        let h = (rc0.bottom - rc0.top).max(18);
        let lim_x = (max_r - w).max(min_x);
        let lim_y = (max_b - h).max(min_y);
        let vk_btn = if GetSystemMetrics(23) != 0 { 0x02 } else { 0x01 };

        let mut final_x = rc0.left;
        let mut final_y = rc0.top;
        let t0 = Instant::now();

        loop {
          let down = ((GetAsyncKeyState(vk_btn) as u16) & 0x8000) != 0;
          let mut pt = pt0;
          GetCursorPos(&mut pt);
          let nx = (rc0.left + (pt.x - pt0.x)).clamp(min_x, lim_x);
          let ny = (rc0.top + (pt.y - pt0.y)).clamp(min_y, lim_y);
          if nx != final_x || ny != final_y {
            final_x = nx;
            final_y = ny;
            let _ = SetWindowPos(h_ptr, (-1isize) as *mut c_void, nx, ny, 0, 0, SWP_NOSIZE_FLAG | SWP_NOACTIVATE);
          }
          if !down && t0.elapsed() >= Duration::from_millis(30) {
            break;
          }
          std::thread::sleep(Duration::from_millis(4));
        }

        DRAGGING_NOW.store(false, std::sync::atomic::Ordering::SeqCst);
        with_perf(&app_cl, |g| {
          g.hud.corner = "free".into();
          g.hud.custom_x = final_x;
          g.hud.custom_y = final_y;
        });
        if let Some(mw) = app_cl.get_window("main") {
          let _ = mw.eval(&format!("if(window.onOverlayFreePosSaved)window.onOverlayFreePosSaved({},{});", final_x, final_y));
        }
      }
    });
    return Ok((0, 0));
  }

  let mut saved_pos = (-1, -1);
  if let Some(ow) = app.get_window("zm_overlay") {
    if let Ok(pos) = ow.outer_position() { saved_pos = (pos.x, pos.y); }
  }

  if action == "save_pos" {
    if saved_pos.0 >= 0 {
      with_perf(&app, |g| {
        g.hud.corner = "free".into();
        g.hud.custom_x = saved_pos.0;
        g.hud.custom_y = saved_pos.1;
      });
      if let Some(mw) = app.get_window("main") {
        let _ = mw.eval(&format!("if(window.onOverlayFreePosSaved)window.onOverlayFreePosSaved({},{});", saved_pos.0, saved_pos.1));
      }
    }
    return Ok(saved_pos);
  }

  if action == "lock" || action == "unlock" {
    let want_unlock = action == "unlock";
    if !want_unlock {
      DRAGGING_NOW.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    let Some(hud) = with_perf(&app, |g| {
      g.hud.visible = true;
      g.hud.unlocked = want_unlock;
      if saved_pos.0 >= 0 {
        g.hud.corner = "free".into();
        g.hud.custom_x = saved_pos.0;
        g.hud.custom_y = saved_pos.1;
      }
      g.hud.clone()
    }) else { return Ok(saved_pos); };
    let _ = set_overlay_hud_internal(&app, hud.clone()).await;
    if want_unlock && saved_pos.0 < 0 {
      if let Some(ow) = app.get_window("zm_overlay") {
        if let Ok(pos) = ow.outer_position() {
          with_perf(&app, |g| {
            g.hud.corner = "free".into();
            g.hud.custom_x = pos.x;
            g.hud.custom_y = pos.y;
          });
          saved_pos = (pos.x, pos.y);
        }
      }
    }
    let out_x = if saved_pos.0 >= 0 { saved_pos.0 } else { hud.custom_x };
    let out_y = if saved_pos.0 >= 0 { saved_pos.1 } else { hud.custom_y };
    if let Some(mw) = app.get_window("main") {
      let _ = mw.eval(&format!("if(window.onOverlayLockSynced)window.onOverlayLockSynced({},{},{});", want_unlock, out_x, out_y));
    }
    return Ok((out_x, out_y));
  }
  Ok(saved_pos)
}

// === CLIPS (PHASE 5 CLIP SAFETY) ===
#[link(name = "user32")]
extern "system" {
  fn MapVirtualKeyW(u_code: u32, u_map_type: u32) -> u32;
}
#[link(name = "shell32")]
extern "system" {
  fn ILCreateFromPathW(psz_path: *const u16) -> *mut c_void;
  fn ILFree(pidl: *mut c_void);
  fn SHOpenFolderAndSelectItems(pidl_folder: *const c_void, cidl: u32, apidl: *const *const c_void, dw_flags: u32) -> i32;
  fn ShellExecuteW(hwnd: *mut c_void, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show_cmd: i32) -> isize;
}

const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
const VK_LSHIFT_KEY: u16 = 0xA0;
const VK_LCONTROL_KEY: u16 = 0xA2;
const VK_LMENU_KEY: u16 = 0xA4;

fn normalize_mod_vk(vk: u16) -> u16 {
  match vk {
    0x10 => VK_LSHIFT_KEY,
    0x11 => VK_LCONTROL_KEY,
    0x12 => VK_LMENU_KEY,
    other => other,
  }
}

fn vk_display_name(vk: u16) -> String {
  match normalize_mod_vk(vk) {
    VK_LCONTROL_KEY | 0xA3 => "Ctrl".into(),
    VK_LSHIFT_KEY | 0xA1 => "Shift".into(),
    VK_LMENU_KEY | 0xA5 => "Alt".into(),
    VK_LWIN | 0x5C => "Win".into(),
    n if (0x70..=0x87).contains(&n) => format!("F{}", n - 0x6F),
    n if (0x30..=0x39).contains(&n) || (0x41..=0x5A).contains(&n) => ((n as u8) as char).to_string(),
    other => format!("0x{:02X}", other),
  }
}

fn format_chord_keys(keys: &[u16]) -> String {
  keys.iter().map(|&k| vk_display_name(k)).collect::<Vec<_>>().join("+")
}

fn make_key_input(raw_vk: u16, up: bool) -> Input64 {
  let vk = normalize_mod_vk(raw_vk);
  let scan = unsafe { MapVirtualKeyW(vk as u32, 0) as u16 };
  let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
  if matches!(vk, VK_LWIN | 0x5C | 0xA3 | 0xA5) { flags |= KEYEVENTF_EXTENDEDKEY; }
  Input64 {
    input_type: INPUT_KEYBOARD, _pad0: 0, w_vk: vk, w_scan: scan,
    dw_flags: flags, time: 0, _pad1: 0, dw_extra_info: 0, _union_pad: 0,
  }
}

fn send_single_key(vk: u16, up: bool) {
  let inp = make_key_input(vk, up);
  let sent = unsafe { SendInput(1, &inp, std::mem::size_of::<Input64>() as i32) };
  if sent == 0 { clip_log("  Windows refused a key press"); }
}

#[link(name = "user32")]
extern "system" {
  fn GetForegroundWindow() -> *mut c_void;
  fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
  fn GetShellWindow() -> *mut c_void;
}

fn key_is_down(vk: u16) -> bool {
  unsafe { (GetAsyncKeyState(vk as i32) as u16) & 0x8000 != 0 }
}

// FIX #194: Alt+Shift+C plus our own Alt+F10 reached NVIDIA as Alt+Shift+F10, which switches Instant Replay off.
// Wait for the user to let go first. A key that is still held after 1.5 seconds is released for them.
fn release_held_modifiers(chord: &[u16]) {
  const MODS: [u16; 8] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];
  let start = Instant::now();
  while start.elapsed() < Duration::from_millis(1500) && MODS.iter().any(|&m| key_is_down(m)) {
    std::thread::sleep(Duration::from_millis(15));
  }
  for &m in MODS.iter() {
    if key_is_down(m) && !chord.contains(&m) { send_single_key(m, true); }
  }
  std::thread::sleep(Duration::from_millis(40));
}

// FIX #195: Windows can hide key presses from NVIDIA while an administrator window is in front.
// If ZM Core is in front, hand the focus to the desktop for a moment.
fn step_aside() -> Option<isize> {
  unsafe {
    let front = GetForegroundWindow();
    if front.is_null() { return None; }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(front, &mut pid);
    let shell = GetShellWindow();
    if pid != GetCurrentProcessId() || shell.is_null() { return None; }
    SetForegroundWindow(shell);
    std::thread::sleep(Duration::from_millis(150));
    Some(front as isize)
  }
}

fn step_back(front: Option<isize>) {
  if let Some(h) = front {
    std::thread::sleep(Duration::from_millis(120));
    unsafe { SetForegroundWindow(h as *mut c_void); }
  }
}
#[link(name = "user32")]
extern "system" {
  fn GetWindowTextW(hwnd: *mut c_void, text: *mut u16, max: i32) -> i32;
}

// A short log of each clip attempt: %APPDATA%\ZMCore\clip_log.txt
pub fn clip_log(msg: &str) {
  let Ok(ad) = std::env::var("APPDATA") else { return; };
  let path = PathBuf::from(ad).join(r"ZMCore\clip_log.txt");
  if std::fs::metadata(&path).map(|m| m.len() > 200_000).unwrap_or(false) { let _ = std::fs::remove_file(&path); }
  if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
    let _ = writeln!(f, "{} {}", autoclip::now_hhmmss(), msg);
  }
}

fn held_names() -> String {
  let held: Vec<String> = [0xA0u16, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C]
    .iter()
    .filter(|&&k| key_is_down(k))
    .map(|&k| vk_display_name(k))
    .collect();
  if held.is_empty() { "none".into() } else { held.join("+") }
}

fn front_title() -> String {
  let mut buf = [0u16; 128];
  let n = unsafe { GetWindowTextW(GetForegroundWindow(), buf.as_mut_ptr(), buf.len() as i32) };
  String::from_utf16_lossy(&buf[..(n.max(0) as usize).min(buf.len())])
}

fn send_scan_key(vk: u16, up: bool) {
  let mut inp = make_key_input(vk, up);
  inp.dw_flags |= 0x0008; // send the key by its position on the keyboard, like real hardware
  inp.w_vk = 0;
  let sent = unsafe { SendInput(1, &inp, std::mem::size_of::<Input64>() as i32) };
  if sent == 0 { clip_log("  Windows refused a key press"); }
}

// FIX #197: second attempt, held longer and sent the way a real keyboard does it
fn press_save_again(backend: &str) {
  if backend != "nvidia" { return; }
  let keys = read_nvidia_dvr_save_chord();
  release_held_modifiers(&keys);
  let front = step_aside();
  for &k in keys.iter() {
    send_scan_key(k, false);
    std::thread::sleep(Duration::from_millis(80));
  }
  std::thread::sleep(Duration::from_millis(200));
  for &k in keys.iter().rev() {
    send_scan_key(k, true);
    std::thread::sleep(Duration::from_millis(40));
  }
  step_back(front);
}
fn send_chord(keys: &[u16]) {
  if keys.is_empty() { return; }
  clip_log(&format!("  In front: {}. Held: {}", front_title(), held_names()));
  release_held_modifiers(keys);
  clip_log(&format!("  Pressing {}. Still held: {}", format_chord_keys(keys), held_names()));
  let front = step_aside();
  let (mods, last) = keys.split_at(keys.len() - 1);
  for &m in mods { send_single_key(m, false); }
  if !mods.is_empty() { std::thread::sleep(Duration::from_millis(55)); }
  send_single_key(last[0], false);
  std::thread::sleep(Duration::from_millis(95));
  send_single_key(last[0], true);
  if !mods.is_empty() { std::thread::sleep(Duration::from_millis(40)); }
  for &m in mods.iter().rev() { send_single_key(m, true); }
  step_back(front);
}

fn read_nvidia_dvr_save_chord() -> Vec<u16> {
  if let Ok(la) = std::env::var("LOCALAPPDATA") {
    let p = PathBuf::from(la).join(r"NVIDIA Corporation\NVIDIA Overlay\ShareSettings.json");
    if let Ok(txt) = std::fs::read_to_string(&p) {
      if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
        if let Some(arr) = mp4_trim::find_json_u16_array_recursive(&v, "DVRSave") {
          let mapped: Vec<u16> = arr.into_iter().map(normalize_mod_vk).collect();
          if !mapped.is_empty() { return mapped; }
        }
      }
    }
  }
  vec![VK_LMENU_KEY, VK_F10]
}

// FIX #66/#78: send the recorder's save shortcut and report the actual key chord sent
pub fn fire_clip_chord_sync(backend: &str) -> String {
  match backend {
    "nvidia" => {
      let chord = read_nvidia_dvr_save_chord();
      let chord_txt = format_chord_keys(&chord);
      send_chord(&chord);
      format!("NVIDIA Instant Replay ({})", chord_txt)
    }
    "obs" => {
      send_chord(&[VK_LCONTROL_KEY, VK_LSHIFT_KEY, b'S' as u16]);
      "OBS Replay Buffer (Ctrl+Shift+S)".into()
    }
    "medal" => {
      send_chord(&[VK_F8]);
      "Medal Clip Save (F8)".into()
    }
    _ => {
      send_chord(&[VK_LWIN, VK_LMENU_KEY, b'G' as u16]);
      "Xbox Game Bar (Win+Alt+G)".into()
    }
  }
}

// FIX #204: start/stop full-length boss-fight recording via recorder toggle shortcut
pub fn toggle_record_chord_sync(backend: &str) -> String {
  match backend {
    "obs" => {
      send_chord(&[VK_LCONTROL_KEY, VK_LSHIFT_KEY, b'R' as u16]);
      "OBS Recording (Ctrl+Shift+R)".into()
    }
    "medal" => {
      send_chord(&[0x78]);
      "Medal Recording (F9)".into()
    }
    "gamebar" => {
      send_chord(&[VK_LWIN, VK_LMENU_KEY, b'R' as u16]);
      "Xbox Game Bar Recording (Win+Alt+R)".into()
    }
    _ => {
      send_chord(&[VK_LMENU_KEY, 0x78]);
      "NVIDIA Recording (Alt+F9)".into()
    }
  }
}

fn normalize_path_key(p: &Path) -> String {
  p.to_string_lossy()
    .replace('/', "\\")
    .trim_end_matches('\\')
    .to_ascii_lowercase()
}

fn is_root_videos_dir(p: &Path) -> bool {
  let key = normalize_path_key(p);
  if key.is_empty() {
    return false;
  }
  if let Ok(up) = std::env::var("USERPROFILE") {
    let up_vid = normalize_path_key(&PathBuf::from(&up).join("Videos"));
    if key == up_vid {
      return true;
    }
    let od_vid = normalize_path_key(&PathBuf::from(&up).join(r"OneDrive\Videos"));
    if key == od_vid {
      return true;
    }
  }
  if let Ok(od) = std::env::var("OneDrive") {
    let od_vid = normalize_path_key(&PathBuf::from(od).join("Videos"));
    if key == od_vid {
      return true;
    }
  }
  false
}

fn read_nvidia_configured_dir() -> Option<PathBuf> {
  let la = std::env::var("LOCALAPPDATA").ok()?;
  let p = PathBuf::from(&la).join(r"NVIDIA Corporation\NVIDIA Overlay\GallerySettings.json");
  let txt = std::fs::read_to_string(&p).ok()?;
  let v = serde_json::from_str::<serde_json::Value>(&txt).ok()?;
  let mut vals = Vec::new();
  for key in ["currentDirectoryV2", "currentDirectory", "videoPath", "trackerUpdatePath"] {
    mp4_trim::find_json_str_recursive(&v, key, &mut vals);
  }
  for s in vals {
    let clean = s.trim().trim_matches('"').replace('/', "\\");
    if !clean.is_empty() {
      let pb = PathBuf::from(&clean);
      if pb.is_dir() {
        return Some(pb);
      }
    }
  }
  None
}

// FIX #67/#68: resolve the single recorder output folder for the active backend (not the whole Videos tree)
fn primary_recorder_watch_dir(backend: &str, custom_folder: &str) -> PathBuf {
  let up = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
  let cf = custom_folder.trim().trim_matches('"').replace('/', "\\");
  match backend {
    "nvidia" => {
      if let Some(nv_cfg) = read_nvidia_configured_dir() {
        return nv_cfg;
      }
      let nv_def = PathBuf::from(&up).join(r"Videos\NVIDIA");
      if nv_def.is_dir() || cf.is_empty() {
        nv_def
      } else {
        PathBuf::from(&cf)
      }
    }
    "gamebar" => {
      let cap = PathBuf::from(&up).join(r"Videos\Captures");
      if cap.is_dir() {
        cap
      } else {
        let od_cap = PathBuf::from(&up).join(r"OneDrive\Videos\Captures");
        if od_cap.is_dir() { od_cap } else { cap }
      }
    }
    "medal" => {
      if !cf.is_empty() && Path::new(&cf).is_dir() {
        return PathBuf::from(&cf);
      }
      let med = PathBuf::from(&up).join(r"Videos\Medal");
      if med.is_dir() { med } else { PathBuf::from(&up).join(r"Videos\Captures") }
    }
    "obs" => {
      if !cf.is_empty() && Path::new(&cf).is_dir() {
        return PathBuf::from(&cf);
      }
      let obs = PathBuf::from(&up).join(r"Videos\OBS");
      if obs.is_dir() { obs } else { PathBuf::from(&up).join("Videos") }
    }
    _ => {
      if !cf.is_empty() {
        PathBuf::from(&cf)
      } else {
        PathBuf::from(&up).join(r"Videos\NVIDIA")
      }
    }
  }
}

fn is_digits(bytes: &[u8]) -> bool {
  !bytes.is_empty() && bytes.iter().all(|b| b.is_ascii_digit())
}

fn has_nvidia_timestamp(low: &str) -> bool {
  let b = low.as_bytes();
  if b.len() < 21 {
    return false;
  }
  for i in 0..=(b.len() - 21) {
    if b[i] == b'2'
      && b[i + 1] == b'0'
      && is_digits(&b[i + 2..i + 4])
      && b[i + 4] == b'.'
      && is_digits(&b[i + 5..i + 7])
      && b[i + 7] == b'.'
      && is_digits(&b[i + 8..i + 10])
      && b[i + 10] == b' '
      && b[i + 11] == b'-'
      && b[i + 12] == b' '
      && is_digits(&b[i + 13..i + 15])
      && b[i + 15] == b'.'
      && is_digits(&b[i + 16..i + 18])
      && b[i + 18] == b'.'
      && is_digits(&b[i + 19..i + 21])
    {
      return true;
    }
  }
  false
}

fn has_dash_timestamp(low: &str) -> bool {
  let b = low.as_bytes();
  if b.len() < 19 {
    return false;
  }
  for i in 0..=(b.len() - 19) {
    if b[i] == b'2'
      && b[i + 1] == b'0'
      && is_digits(&b[i + 2..i + 4])
      && b[i + 4] == b'-'
      && is_digits(&b[i + 5..i + 7])
      && b[i + 7] == b'-'
      && is_digits(&b[i + 8..i + 10])
      && matches!(b[i + 10], b' ' | b'_' | b'-')
      && is_digits(&b[i + 11..i + 13])
      && b[i + 13] == b'-'
      && is_digits(&b[i + 14..i + 16])
      && b[i + 16] == b'-'
      && is_digits(&b[i + 17..i + 19])
    {
      return true;
    }
  }
  false
}

fn has_14_digit_timestamp(low: &str) -> bool {
  let b = low.as_bytes();
  if b.len() < 14 {
    return false;
  }
  for i in 0..=(b.len() - 14) {
    if b[i] == b'2' && b[i + 1] == b'0' && is_digits(&b[i + 2..i + 14]) {
      return true;
    }
  }
  false
}

// FIX #67: only accept filenames matching the active recorder's output naming pattern so arbitrary
// videos dropped into a folder during capture are not trimmed or deleted.
pub fn matches_recorder_filename(backend: &str, file_name: &str) -> bool {
  let low = file_name.trim().to_ascii_lowercase();
  if low.is_empty() || low.starts_with(".zm_trim_") || low.starts_with(".zm_orig_") {
    return false;
  }
  let has_vid_ext = low.ends_with(".mp4") || low.ends_with(".mkv") || low.ends_with(".webm");
  if !has_vid_ext {
    return false;
  }
  match backend {
    "nvidia" => low.ends_with(".dvr.mp4") || has_nvidia_timestamp(&low),
    "gamebar" => has_dash_timestamp(&low),
    "obs" => has_dash_timestamp(&low) || low.starts_with("replay ") || low.starts_with("replay_"),
    "medal" => {
      low.starts_with("medaltv")
        || (low.contains("medal") && low.bytes().any(|b| b.is_ascii_digit()))
        || has_14_digit_timestamp(&low)
    }
    _ => low.ends_with(".dvr.mp4") || has_nvidia_timestamp(&low) || has_dash_timestamp(&low),
  }
}

#[derive(Clone)]
struct RawCandidate {
  path: PathBuf,
  created: Option<StdSysTime>,
  modified: Option<StdSysTime>,
  len: u64,
}

fn push_candidate(path: PathBuf, backend: &str, out: &mut Vec<RawCandidate>) {
  let name_ok = path
    .file_name()
    .and_then(|n| n.to_str())
    .map(|n| matches_recorder_filename(backend, n))
    .unwrap_or(false);
  if !name_ok { return; }
  if let Ok(m) = std::fs::metadata(&path) {
    if !m.is_file() { return; }
    out.push(RawCandidate {
      created: m.created().ok(),
      modified: m.modified().ok(),
      len: m.len(),
      path,
    });
  }
}

fn poll_single_recorder_dir(root: &Path, backend: &str, out: &mut Vec<RawCandidate>) {
  if !root.is_dir() {
    return;
  }
  let root_is_videos = is_root_videos_dir(root);
  let allow_depth0 = !root_is_videos || backend == "obs";
  let allow_depth1 = matches!(backend, "nvidia" | "medal");

  let Ok(rd) = std::fs::read_dir(root) else { return; };
  for ent in rd.flatten() {
    let p = ent.path();
    if p.is_dir() {
      if !allow_depth1 {
        continue;
      }
      let sub_name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
      if sub_name.starts_with('.') {
        continue;
      }
      if root_is_videos && backend == "nvidia" && sub_name.eq_ignore_ascii_case("Captures") {
        continue;
      }
      if let Ok(sub_rd) = std::fs::read_dir(&p) {
        for sub_ent in sub_rd.flatten() {
          push_candidate(sub_ent.path(), backend, out);
        }
      }
    } else if allow_depth0 {
      push_candidate(p, backend, out);
    }
  }
}

#[link(name = "advapi32")]
extern "system" {
  fn RegGetValueW(hkey: isize, sub_key: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, cb: *mut u32) -> i32;
}

fn user_reg_text(key: &str, value: &str) -> Option<String> {
  const HKCU: isize = 0x8000_0001u32 as i32 as isize;
  let (k, v) = (wide_null(key), wide_null(value));
  let mut buf = [0u16; 1024];
  let mut cb = (buf.len() * 2) as u32;
  let status = unsafe {
    RegGetValueW(HKCU, k.as_ptr(), v.as_ptr(), 0x0000_FFFF, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut cb)
  };
  if status != 0 { return None; }
  let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
  let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
  if s.is_empty() { None } else { Some(s) }
}

// FIX #196: the folder in one NVIDIA settings file can be out of date, so check every folder NVIDIA may use
fn nvidia_save_dirs() -> Vec<PathBuf> {
  let mut raw: Vec<String> = Vec::new();
  if let Ok(la) = std::env::var("LOCALAPPDATA") {
    let base = PathBuf::from(la).join(r"NVIDIA Corporation\NVIDIA Overlay");
    for file in ["GallerySettings.json", "ShareSettings.json"] {
      let Ok(txt) = std::fs::read_to_string(base.join(file)) else { continue; };
      let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { continue; };
      for key in ["currentDirectoryV2", "currentDirectory", "videoPath", "trackerUpdatePath"] {
        mp4_trim::find_json_str_recursive(&v, key, &mut raw);
      }
    }
  }
  raw.extend(user_reg_text(r"Software\NVIDIA Corporation\Global\ShadowPlay\NVSPCAPS", "DefaultPathW"));
  raw.extend(user_reg_text(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders", "My Video"));
  if let Ok(up) = std::env::var("USERPROFILE") {
    for sub in [r"\Videos", r"\Videos\NVIDIA", r"\Videos\Captures", r"\OneDrive\Videos"] {
      raw.push(format!("{}{}", up, sub));
    }
  }
  let mut seen = HashSet::new();
  raw
    .into_iter()
    .map(|s| PathBuf::from(s.trim().trim_matches('"').replace('/', "\\")))
    .filter(|p| p.is_absolute() && p.is_dir() && seen.insert(normalize_path_key(p)))
    .collect()
}
// ZM Core keeps its clips in its own folder, apart from the recorder's folder.
pub fn zm_clips_root(custom_folder: &str) -> String {
  let cf = custom_folder.trim().trim_matches('"').replace('/', "\\");
  if !cf.is_empty() { return cf; }
  user_reg_text(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders", "My Video")
    .or_else(|| std::env::var("USERPROFILE").ok().map(|u| format!(r"{}\Videos", u)))
    .map(|v| format!(r"{}\ZM Core Clips", v.trim_end_matches('\\')))
    .unwrap_or_default()
}

pub struct ClipTriggerSnapshot {
  pub backend: String,
  pub primary_dir: PathBuf,
  pub extra_dirs: Vec<PathBuf>,
  pub trigger_time: StdSysTime,
  pub pre_existing: HashSet<String>,
}

// FIX #67/#68: snapshot existing recorder files and wall-clock trigger timestamp right before pressing the save chord
pub fn snapshot_recorder_before_trigger(backend: &str, custom_folder: &str) -> ClipTriggerSnapshot {
  let clean_be = if backend.trim().is_empty() || backend == "zm_native" {
    "nvidia".to_string()
  } else {
    backend.trim().to_ascii_lowercase()
  };
  let primary_dir = primary_recorder_watch_dir(&clean_be, custom_folder);
  let cf = custom_folder.trim().trim_matches('"').replace('/', "\\");
  let mut extra_dirs: Vec<PathBuf> = Vec::new();
  let mut wanted = if clean_be == "nvidia" { nvidia_save_dirs() } else { Vec::new() };
  if !cf.is_empty() { wanted.push(PathBuf::from(&cf)); }
  let mut seen_dirs: HashSet<String> = HashSet::new();
  seen_dirs.insert(normalize_path_key(&primary_dir));
  for d in wanted {
    if seen_dirs.insert(normalize_path_key(&d)) { extra_dirs.push(d); }
  }

  let mut cands = Vec::new();
  poll_single_recorder_dir(&primary_dir, &clean_be, &mut cands);
  for cdir in &extra_dirs {
    poll_single_recorder_dir(cdir, &clean_be, &mut cands);
  }
  let pre_existing: HashSet<String> = cands.into_iter().map(|c| normalize_path_key(&c.path)).collect();

  ClipTriggerSnapshot {
    backend: clean_be,
    primary_dir,
    extra_dirs,
    trigger_time: StdSysTime::now(),
    pre_existing,
  }
}

// FIX #67/#68/#103: poll ONLY the recorder folder, accept only newly created files whose creation &
// modification timestamps are after trigger_time and whose filename matches the recorder pattern,
// then settle exclusively + verify moov + trim safely.
pub fn wait_for_new_external_clip_sync(
  custom_folder: &str,
  snap: &ClipTriggerSnapshot,
  timeout_ms: u64,
) -> Option<PathBuf> {
  let start = Instant::now();
  let trigger_floor = snap
    .trigger_time
    .checked_sub(Duration::from_millis(1500))
    .unwrap_or(UNIX_EPOCH);
  let mut rejected_unsettled: HashSet<String> = HashSet::new();
  let mut pressed_again = false;

  while start.elapsed() < Duration::from_millis(timeout_ms) {
    std::thread::sleep(Duration::from_millis(400));
    let mut cands = Vec::new();
    poll_single_recorder_dir(&snap.primary_dir, &snap.backend, &mut cands);
    for cdir in &snap.extra_dirs {
      poll_single_recorder_dir(cdir, &snap.backend, &mut cands);
    }

    if !pressed_again
      && start.elapsed() >= Duration::from_secs(7)
      && cands.iter().all(|c| snap.pre_existing.contains(&normalize_path_key(&c.path)))
    {
      pressed_again = true;
      clip_log("  No new file after 7 seconds. Pressing the shortcut once more.");
      press_save_again(&snap.backend);
    }

    cands.retain(|c| {
      if c.len < 4096 {
        return false;
      }
      let key = normalize_path_key(&c.path);
      if snap.pre_existing.contains(&key) || rejected_unsettled.contains(&key) {
        return false;
      }
      let created_ok = c.created.map(|t| t >= trigger_floor).unwrap_or(true);
      let modified_ok = c.modified.map(|t| t >= trigger_floor).unwrap_or(false);
      created_ok && modified_ok
    });

    cands.sort_by(|a, b| {
      let ta = a.modified.or(a.created).unwrap_or(UNIX_EPOCH);
      let tb = b.modified.or(b.created).unwrap_or(UNIX_EPOCH);
      tb.cmp(&ta)
    });

    if let Some(best) = cands.first() {
      clip_log(&format!("  New file: {}", best.path.display()));
      if let Some(final_clip) = mp4_trim::process_captured_clip_sync(&best.path, &zm_clips_root(custom_folder)) {
        return Some(final_clip);
      }
      rejected_unsettled.insert(normalize_path_key(&best.path));
    }
  }
  None
}

// FIX #72: scope gallery strictly to custom_folder (when set) or dedicated clip directories -- not all of Videos
fn collect_gallery_clips(custom_folder: &str, backend: &str) -> Vec<(PathBuf, StdSysTime, u64)> {
  let cf = custom_folder.trim().trim_matches('"').replace('/', "\\");
  let mut dirs: Vec<PathBuf> = Vec::new();
  if !cf.is_empty() {
    dirs.push(PathBuf::from(&cf));
  } else {
    dirs.push(PathBuf::from(zm_clips_root("")));
    if let Some(nv_cfg) = read_nvidia_configured_dir() {
      dirs.push(nv_cfg);
    }
    if let Ok(up) = std::env::var("USERPROFILE") {
      for sub in [r"Videos\NVIDIA", r"Videos\Captures", r"Videos\Medal", r"Videos\OBS"] {
        dirs.push(PathBuf::from(&up).join(sub));
      }
    }
    dirs.push(primary_recorder_watch_dir(backend, ""));
    dirs.extend(nvidia_save_dirs());
  }

  let mut found: Vec<(PathBuf, StdSysTime, u64)> = Vec::new();
  let mut seen_files: HashSet<String> = HashSet::new();
  let mut seen_dirs: HashSet<String> = HashSet::new();

  for dir in dirs {
    if !dir.is_dir() || !seen_dirs.insert(normalize_path_key(&dir)) {
      continue;
    }
    // In the main Videos folder, list only files that are named like recorder clips.
    let need_recorder_name = is_root_videos_dir(&dir);
    let mut files: Vec<PathBuf> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
      for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_dir() {
          files.push(p);
          continue;
        }
        let hidden = p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with('.')).unwrap_or(true);
        if hidden {
          continue;
        }
        if let Ok(srd) = std::fs::read_dir(&p) {
          files.extend(srd.flatten().map(|e| e.path()));
        }
      }
    }

    for p in files {
      let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
      if fname.is_empty() || fname.starts_with(".zm_trim_") || fname.starts_with(".zm_orig_") {
        continue;
      }
      let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
      if !matches!(ext.as_str(), "mp4" | "webm" | "mkv") {
        continue;
      }
      if need_recorder_name && !matches_recorder_filename("", &fname) && !matches_recorder_filename("medal", &fname) {
        continue;
      }
      let Ok(m) = std::fs::metadata(&p) else { continue; };
      if !m.is_file() || m.len() <= 20_000 {
        continue;
      }
      if seen_files.insert(normalize_path_key(&p)) {
        found.push((p, m.modified().unwrap_or(UNIX_EPOCH), m.len()));
      }
    }
  }

  found.sort_by(|a, b| b.1.cmp(&a.1));
  found
}

// FIX #79: return an existing folder without calling create_dir_all on arbitrary paths
pub fn resolve_true_captures_dir_sync(custom_folder: &str, backend: &str, indexed: &[PathBuf]) -> PathBuf {
  let cf = custom_folder.trim().trim_matches('"').replace('/', "\\");
  if !cf.is_empty() {
    let p = PathBuf::from(&cf);
    if p.is_dir() {
      return p;
    }
  }
  let own = PathBuf::from(zm_clips_root(""));
  if own.is_dir() {
    return own;
  }
  let prim = primary_recorder_watch_dir(backend, "");
  if prim.is_dir() {
    return prim;
  }
  if let Some(first) = indexed.first() {
    if let Some(parent) = first.parent() {
      if parent.is_dir() {
        return parent.to_path_buf();
      }
    }
  }
  let up = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
  let nv = PathBuf::from(&up).join(r"Videos\NVIDIA");
  if nv.is_dir() {
    return nv;
  }
  let cap = PathBuf::from(&up).join(r"Videos\Captures");
  if cap.is_dir() {
    return cap;
  }
  PathBuf::from(&up).join("Videos")
}

pub fn resolve_true_captures_dir_for_app(app: &AppHandle) -> PathBuf {
  let (cf, be, indexed) = with_perf(app, |g| {
    (g.custom_clips_folder.clone(), g.clip_backend.clone(), g.indexed_clips.clone())
  })
  .unwrap_or_else(|| (String::new(), "nvidia".into(), Vec::new()));
  resolve_true_captures_dir_sync(&cf, &be, &indexed)
}

// FIX #212: enforce configurable max GB storage cap (warn-only or oldest-clip rotation, keeping newest clip)
#[repr(C)]
struct ShFileOpW {
  hwnd: *mut c_void,
  w_func: u32,
  p_from: *const u16,
  p_to: *const u16,
  f_flags: u16,
  any_aborted: i32,
  name_mappings: *mut c_void,
  progress_title: *const u16,
}
#[link(name = "shell32")]
extern "system" {
  fn SHFileOperationW(op: *mut ShFileOpW) -> i32;
}

fn recycle_file(path: &Path) -> bool {
  let from: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0u16, 0u16]).collect();
  let mut op = ShFileOpW {
    hwnd: std::ptr::null_mut(),
    w_func: 3, // FO_DELETE
    p_from: from.as_ptr(),
    p_to: std::ptr::null(),
    f_flags: 0x0040 | 0x0010 | 0x0004 | 0x0400, // undo, no confirm, silent, no error UI
    any_aborted: 0,
    name_mappings: std::ptr::null_mut(),
    progress_title: std::ptr::null(),
  };
  unsafe { SHFileOperationW(&mut op) == 0 && op.any_aborted == 0 }
}

// Only names the active recorder gives its own saved clips may be rotated.
fn is_rotatable_clip(backend: &str, path: &Path) -> bool {
  let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
  if !matches_recorder_filename(backend, &name) { return false; }
  match backend {
    "gamebar" => true,
    "obs" => name.starts_with("replay ") || name.starts_with("replay_"),
    "medal" => name.starts_with("medaltv"),
    _ => name.contains(".dvr"),
  }
}

pub fn enforce_clip_storage_limit_for_app(app: &AppHandle) -> String {
  let (cf, be, limit_gb, mode) = with_perf(app, |g| {
    (
      g.custom_clips_folder.clone(),
      g.clip_backend.clone(),
      g.clip_storage_limit_gb,
      g.clip_storage_mode.clone(),
    )
  })
  .unwrap_or_else(|| (String::new(), "nvidia".into(), 0, "warn".into()));

  // The storage cap only ever touches ZM Core's own clip folder.
  let mut clips = collect_gallery_clips(&zm_clips_root(&cf), &be);
  clips.retain(|c| is_rotatable_clip(&be, &c.0));
  let mut total_bytes: u64 = clips.iter().map(|c| c.2).sum();
  let mut note = String::new();
  let mut warning = String::new();
  let limit_bytes = (limit_gb as u64).saturating_mul(1024 * 1024 * 1024);

  if limit_gb > 0 && total_bytes > limit_bytes {
    if mode == "rotate" {
      let mut removed = 0u32;
      while total_bytes > limit_bytes && clips.len() > 1 {
        let Some((old_path, _, old_sz)) = clips.pop() else { break; };
        if recycle_file(&old_path) {
          total_bytes = total_bytes.saturating_sub(old_sz);
          removed += 1;
          clip_log(&format!("  Storage limit ({} GB): recycled {}", limit_gb, old_path.display()));
        } else {
          clip_log(&format!("  Could not recycle {}", old_path.display()));
        }
      }
      if removed > 0 {
        note = format!("Moved {} oldest clip(s) to the Recycle Bin for the {} GB cap", removed, limit_gb);
      }
    }
    if total_bytes > limit_bytes {
      warning = format!("Clips use {:.1} / {} GB", (total_bytes as f64) / 1073741824.0, limit_gb);
      if note.is_empty() { note = warning.clone(); }
    }
  }

  with_perf(app, |g| {
    g.clip_storage_used_mb = total_bytes / (1024 * 1024);
    g.clip_storage_warning = warning;
  });
  note
}

#[tauri::command]
pub async fn trigger_clip_capture(window: tauri::Window, app: AppHandle, state: State<'_, PerfClipsState>, backend: String) -> Result<String, String> {
  crate::security::assert_trusted_window(&window)?;
  let (use_be, custom_fld): (String, String) = {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    let b = if backend.trim().is_empty() || backend == "zm_native" { g.clip_backend.clone() } else { backend };
    let b = if b == "zm_native" { "nvidia".to_string() } else { b };
    (b, g.custom_clips_folder.clone())
  };
  let h = app.clone();

  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    clip_log("Save Clip Now was clicked");
    let snap = snapshot_recorder_before_trigger(&use_be, &custom_fld);
    let lbl = fire_clip_chord_sync(&use_be);
    if let Some(saved) = wait_for_new_external_clip_sync(&custom_fld, &snap, 20_000) {
      let lim_note = enforce_clip_storage_limit_for_app(&h);
      let fname = saved.file_name().and_then(|n| n.to_str()).unwrap_or("clip.mp4").to_string();
      let len_tag = match mp4_trim::read_mp4_duration_sec_fast(&saved) {
        Some(sec) => format!(" [{:.1}s]", sec),
        None => String::new(),
      };
      let mut note = format!(
        "Saved {}{} -> {}",
        fname,
        len_tag,
        saved.parent().unwrap_or_else(|| Path::new("")).display()
      );
      if !lim_note.is_empty() { note.push_str(&format!(" ({})", lim_note)); }
      let item = ClipTimelineEvent {
        time_label: autoclip::now_hhmmss(),
        game_name: "Manual Save".into(),
        event_key: "manual".into(),
        event_label: format!("{}{}", fname, len_tag),
        backend: lbl,
      };
      with_perf(&h, |g| {
        g.session_clips_count += 1;
        g.last_clip_note = note.clone();
        g.timeline.insert(0, item);
        if g.timeline.len() > 30 { g.timeline.truncate(30); }
      });
      Ok(note)
    } else {
      let warn = format!(
        "{} was pressed, but no new clip appeared in {} or your other video folders. Check in your recorder that replay is on and that its save shortcut is the same.",
        lbl,
        snap.primary_dir.display()
      );
      clip_log(&format!("  {}", warn));
      with_perf(&h, |g| { g.last_clip_note = warn.clone(); });
      Ok(warn)
    }
  })
  .await
  .map_err(|e| e.to_string())?
}

// FIX #77/#106: update ZM Core's clip settings without touching NVIDIA/Game Bar registry or JSON configs
#[tauri::command]
pub async fn sync_clips_config(
  window: tauri::Window,
  app: AppHandle,
  state: State<'_, PerfClipsState>,
  backend: String,
  auto_lol_kills: Option<bool>,
  auto_lol_multikills: Option<bool>,
  custom_folder: String,
  duration_sec: Option<u32>,
  max_storage_gb: Option<u32>,
  storage_mode: Option<String>,
) -> Result<String, String> {
  crate::security::assert_main_window(&window)?;
  if !custom_folder.trim().is_empty() && crate::security::is_unc_or_network_path(&custom_folder) {
    return Err("Network share (UNC) clip folders are blocked.".into());
  }
  let clean_be = if backend.trim().is_empty() || backend == "zm_native" {
    "nvidia".to_string()
  } else {
    backend.trim().to_ascii_lowercase()
  };
  let clean_cf = custom_folder.trim().trim_matches('"').replace('/', "\\");
  {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.clip_backend = clean_be.clone();
    g.custom_clips_folder = clean_cf.clone();
    if let Some(lim) = max_storage_gb { g.clip_storage_limit_gb = lim.min(2000); }
    if let Some(ref m) = storage_mode {
      g.clip_storage_mode = if m.eq_ignore_ascii_case("rotate") { "rotate".into() } else { "warn".into() };
    }
  }
  let h_lim = app.clone();
  std::thread::spawn(move || { let _ = enforce_clip_storage_limit_for_app(&h_lim); });
  let dur = duration_sec.unwrap_or_else(mp4_trim::get_target_clip_seconds);
  mp4_trim::sync_driver_recorder_prefs_sync(&clean_be, dur, &clean_cf);
  let _ = (auto_lol_kills, auto_lol_multikills);
  let true_dir = resolve_true_captures_dir_for_app(&app);
  Ok(true_dir.to_string_lossy().to_string())
}

fn norm_hk_cmp(s: &str) -> String {
  s.chars()
    .filter(|c| !c.is_whitespace())
    .collect::<String>()
    .to_ascii_lowercase()
}

// FIX #76/#319: register the new shortcut FIRST, only unregister when changed, and support recorder pause/resume
#[tauri::command]
pub fn rebind_perf_hotkeys(
  window: tauri::Window,
  app: AppHandle,
  state: State<'_, PerfClipsState>,
  overlay_shortcut: String,
  clip_shortcut: String,
) -> Result<(), String> {
  crate::security::assert_main_window(&window)?;
  let (old_ov, old_cl) = {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    (g.overlay_hotkey.clone(), g.clip_hotkey.clone())
  };
  let mut gsm = app.global_shortcut_manager();

  let next_ov = overlay_shortcut.trim().to_string();
  let ov_changed = norm_hk_cmp(&next_ov) != norm_hk_cmp(&old_ov);
  if !next_ov.is_empty() && (ov_changed || !gsm.is_registered(&old_ov).unwrap_or(false)) {
    let h = app.clone();
    gsm
      .register(&next_ov, move || toggle_overlay_from_hotkey(&h))
      .map_err(|e| format!("Could not register HUD shortcut \"{}\": {}", next_ov, e))?;
    if ov_changed && !old_ov.trim().is_empty() {
      let _ = gsm.unregister(&old_ov);
    }
    if let Ok(mut g) = state.0.lock() {
      g.overlay_hotkey = next_ov;
    }
  }

  let next_cl = clip_shortcut.trim().to_string();
  let cl_changed = norm_hk_cmp(&next_cl) != norm_hk_cmp(&old_cl);
  if !next_cl.is_empty() && (cl_changed || !gsm.is_registered(&old_cl).unwrap_or(false)) {
    let h = app.clone();
    gsm
      .register(&next_cl, move || {
        let hc = h.clone();
        std::thread::spawn(move || {
          autoclip::record_and_fire_highlight(&hc, "Hotkey Clip", "manual", "Instant Hotkey Save", 0);
        });
      })
      .map_err(|e| format!("Could not register Clip shortcut \"{}\": {}", next_cl, e))?;
    if cl_changed && !old_cl.trim().is_empty() {
      let _ = gsm.unregister(&old_cl);
    }
    if let Ok(mut g) = state.0.lock() {
      g.clip_hotkey = next_cl;
    }
  }
  Ok(())
}

pub fn pause_perf_hotkeys(app: &AppHandle) {
  let Some((ov, cl)) = with_perf(app, |g| (g.overlay_hotkey.clone(), g.clip_hotkey.clone())) else { return; };
  let mut gsm = app.global_shortcut_manager();
  if !ov.trim().is_empty() {
    let _ = gsm.unregister(&ov);
  }
  if !cl.trim().is_empty() {
    let _ = gsm.unregister(&cl);
  }
}

pub fn resume_perf_hotkeys(app: &AppHandle) {
  let Some((ov, cl)) = with_perf(app, |g| (g.overlay_hotkey.clone(), g.clip_hotkey.clone())) else { return; };
  let mut gsm = app.global_shortcut_manager();
  if !ov.trim().is_empty() && !gsm.is_registered(&ov).unwrap_or(false) {
    let h = app.clone();
    let _ = gsm.register(&ov, move || toggle_overlay_from_hotkey(&h));
  }
  if !cl.trim().is_empty() && !gsm.is_registered(&cl).unwrap_or(false) {
    let h = app.clone();
    let _ = gsm.register(&cl, move || {
      let hc = h.clone();
      std::thread::spawn(move || {
        autoclip::record_and_fire_highlight(&hc, "Hotkey Clip", "manual", "Instant Hotkey Save", 0);
      });
    });
  }
}

// ---------------------------------------------------------------------------
// Local clip playback server (127.0.0.1 only)
// ---------------------------------------------------------------------------

static CLIP_SERVER_START: Mutex<()> = Mutex::new(());
static CLIP_TOKEN: OnceLock<String> = OnceLock::new();

// FIX #69: a random secret, new on every launch. Without it the server refuses every request.
fn make_clip_token() -> Option<String> {
  let mut bytes = [0u8; 16];
  let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), bytes.len() as u32, 0x0000_0002) };
  if status != 0 { return None; }
  Some(bytes.iter().map(|b| format!("{:02x}", b)).collect())
}

// FIX #70: the link belongs to the file itself, so a refreshed list cannot make it open another clip
fn clip_id(path: &Path) -> String {
  let mut h = DefaultHasher::new();
  normalize_path_key(path).hash(&mut h);
  format!("{:016x}", h.finish())
}

// FIX #71: keep reading until the request headers are complete
fn read_request_head(s: &mut TcpStream) -> Option<String> {
  s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
  let mut data: Vec<u8> = Vec::with_capacity(2048);
  let mut buf = [0u8; 2048];
  loop {
    let n = s.read(&mut buf).ok()?;
    if n == 0 { return None; }
    data.extend_from_slice(&buf[..n]);
    if data.windows(4).any(|w| w == b"\r\n\r\n") {
      return Some(String::from_utf8_lossy(&data).into_owned());
    }
    if data.len() > 16 * 1024 { return None; }
  }
}

fn header_value<'a>(head: &'a str, name: &str) -> Option<&'a str> {
  head.lines().skip(1).find_map(|ln| {
    let (k, v) = ln.split_once(':')?;
    if k.trim().eq_ignore_ascii_case(name) { Some(v.trim()) } else { None }
  })
}

enum ByteRange {
  Full,
  Part(u64, u64),
  Invalid,
}

fn parse_range(value: Option<&str>, total: u64) -> ByteRange {
  let Some(raw) = value else { return ByteRange::Full; };
  let low = raw.to_ascii_lowercase();
  let Some(spec) = low.strip_prefix("bytes=") else { return ByteRange::Full; };
  if spec.contains(',') { return ByteRange::Full; }
  let Some((a, b)) = spec.split_once('-') else { return ByteRange::Full; };
  let (a, b) = (a.trim(), b.trim());
  if a.is_empty() {
    return match b.parse::<u64>() {
      Ok(0) => ByteRange::Invalid,
      Ok(n) => ByteRange::Part(total.saturating_sub(n), total - 1),
      Err(_) => ByteRange::Full,
    };
  }
  let Ok(start) = a.parse::<u64>() else { return ByteRange::Full; };
  if start >= total { return ByteRange::Invalid; }
  let end = if b.is_empty() { total - 1 } else { b.parse::<u64>().unwrap_or(total - 1).min(total - 1) };
  if start > end { ByteRange::Full } else { ByteRange::Part(start, end) }
}

fn send_http_error(s: &mut TcpStream, status: &str) {
  let _ = s.write_all(format!("HTTP/1.1 {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", status).as_bytes());
}

fn serve_clip_request(app: &AppHandle, s: &mut TcpStream, port: u16) {
  let Some(head) = read_request_head(s) else { return; };
  let mut first_line = head.lines().next().unwrap_or("").split_whitespace();
  let method = first_line.next().unwrap_or("");
  let target = first_line.next().unwrap_or("");
  if method != "GET" {
    send_http_error(s, "405 Method Not Allowed");
    return;
  }
  // FIX #69: blocks web pages that point their own domain name at this PC
  let expected_host = format!("127.0.0.1:{}", port);
  if header_value(&head, "host") != Some(expected_host.as_str()) {
    send_http_error(s, "403 Forbidden");
    return;
  }
  let path_only = target.split('?').next().unwrap_or("");
  let parts = path_only.strip_prefix("/clip/").and_then(|r| r.split_once('/'));
  let Some((token, id)) = parts else {
    send_http_error(s, "404 Not Found");
    return;
  };
  if CLIP_TOKEN.get().map(|t| t.as_str()) != Some(token) {
    send_http_error(s, "403 Forbidden");
    return;
  }

  let clip = with_perf(app, |g| g.indexed_clips.iter().find(|p| clip_id(p) == id).cloned()).flatten();
  let Some(path) = clip else {
    send_http_error(s, "404 Not Found");
    return;
  };
  let Ok(mut file) = std::fs::File::open(&path) else {
    send_http_error(s, "404 Not Found");
    return;
  };
  let total = file.metadata().map(|m| m.len()).unwrap_or(0);
  if total == 0 {
    send_http_error(s, "404 Not Found");
    return;
  }
  let mime = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
    "webm" => "video/webm",
    "mkv" => "video/x-matroska",
    _ => "video/mp4",
  };

  match parse_range(header_value(&head, "range"), total) {
    ByteRange::Invalid => {
      let _ = s.write_all(
        format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", total).as_bytes(),
      );
    }
    ByteRange::Part(start, end) => {
      if file.seek(SeekFrom::Start(start)).is_err() { return; }
      let chunk = end - start + 1;
      let hdr = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        mime, start, end, total, chunk
      );
      if s.write_all(hdr.as_bytes()).is_ok() {
        let mut lim = file.take(chunk);
        let _ = std::io::copy(&mut lim, s);
      }
    }
    ByteRange::Full => {
      let hdr = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        mime, total
      );
      if s.write_all(hdr.as_bytes()).is_ok() {
        let _ = std::io::copy(&mut file, s);
      }
    }
  }
}

// Returns the port and secret that make up a clip link.
fn ensure_clips_http_server(app: &AppHandle) -> Option<(u16, String)> {
  let _starting = match CLIP_SERVER_START.lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  if let (Some(Some(port)), Some(token)) = (with_perf(app, |g| g.clips_server_port), CLIP_TOKEN.get()) {
    return Some((port, token.clone()));
  }
  if CLIP_TOKEN.get().is_none() {
    let _ = CLIP_TOKEN.set(make_clip_token()?);
  }
  let token = CLIP_TOKEN.get()?.clone();
  let listener = TcpListener::bind("127.0.0.1:0").ok()?;
  let port = listener.local_addr().ok()?.port();
  with_perf(app, |g| { g.clips_server_port = Some(port); });

  let handle = app.clone();
  std::thread::spawn(move || {
    for stream in listener.incoming().flatten() {
      let h = handle.clone();
      std::thread::spawn(move || {
        let mut s = stream;
        serve_clip_request(&h, &mut s, port);
      });
    }
  });
  Some((port, token))
}

#[tauri::command]
pub async fn list_saved_clips(window: tauri::Window, app: AppHandle, custom_folder: String) -> Result<Vec<ClipEntry>, String> {
  crate::security::assert_main_window(&window)?;
  if !custom_folder.trim().is_empty() && crate::security::is_unc_or_network_path(&custom_folder) {
    return Err("Network share (UNC) clip folders are blocked.".into());
  }
  let server = ensure_clips_http_server(&app);
  let (eff_cf, cur_be) = with_perf(&app, |g| {
    let cf = if !custom_folder.trim().is_empty() {
      custom_folder.trim().trim_matches('"').replace('/', "\\")
    } else {
      g.custom_clips_folder.clone()
    };
    if !custom_folder.trim().is_empty() {
      g.custom_clips_folder = cf.clone();
    }
    (cf, g.clip_backend.clone())
  })
  .unwrap_or_else(|| (String::new(), "nvidia".into()));

  let handle = app.clone();
  tauri::async_runtime::spawn_blocking(move || {
    let zm_root = PathBuf::from(zm_clips_root(&eff_cf));
    let mut found = collect_gallery_clips(&eff_cf, &cur_be);
    let total_bytes: u64 = found.iter().filter(|x| x.0.starts_with(&zm_root) && is_rotatable_clip(&cur_be, &x.0)).map(|x| x.2).sum();
    let used_mb = total_bytes / (1024 * 1024);
    with_perf(&handle, |g| {
      g.clip_storage_used_mb = used_mb;
      if g.clip_storage_limit_gb > 0 && total_bytes > (g.clip_storage_limit_gb as u64) * 1024 * 1024 * 1024 {
        g.clip_storage_warning = format!("Storage limit reached: {:.1} / {} GB", (total_bytes as f64) / 1073741824.0, g.clip_storage_limit_gb);
      } else {
        g.clip_storage_warning.clear();
      }
    });
    found.truncate(40);
    let paths: Vec<PathBuf> = found.iter().map(|x| x.0.clone()).collect();
    with_perf(&handle, |g| { g.indexed_clips = paths; });
    let now = StdSysTime::now();
    found
      .into_iter()
      .enumerate()
      .map(|(idx, (p, mt, sz))| {
        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("clip.mp4").to_string();
        let mins = now.duration_since(mt).map(|d| d.as_secs() / 60).unwrap_or(0);
        let age = if mins < 1 {
          "Just now".to_string()
        } else if mins < 60 {
          format!("{}m ago", mins)
        } else if mins < 1440 {
          format!("{}h ago", mins / 60)
        } else {
          format!("{}d ago", mins / 1440)
        };
        ClipEntry {
          index: idx,
          file_name: fname,
          full_path: p.to_string_lossy().replace('/', "\\"),
          size_mb: match mp4_trim::read_mp4_duration_sec_fast(&p) {
            Some(sec) => format!("{:.1}s | {:.1} MB", sec, (sz as f64) / 1048576.0),
            None => format!("{:.1} MB", (sz as f64) / 1048576.0),
          },
          modified_label: age,
          stream_url: match &server {
            Some((port, token)) => format!("http://127.0.0.1:{}/clip/{}/{}", port, token, clip_id(&p)),
            None => String::new(),
          },
        }
      })
      .collect::<Vec<ClipEntry>>()
  })
  .await
  .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_clips_folder(window: tauri::Window, app: AppHandle, state: State<'_, PerfClipsState>) -> Result<String, String> {
  crate::security::assert_main_window(&window)?;
  // FIX #11: pass main window HWND so folder dialog opens in front of pinned ZM Core window
  let owner = app
    .get_window("main")
    .and_then(|w| w.hwnd().ok())
    .map(|h| h.0 as isize)
    .unwrap_or(0);
  let (tx, rx) = std::sync::mpsc::channel::<String>();
  std::thread::spawn(move || unsafe {
    let co = CoInitializeEx(std::ptr::null_mut(), 0x2);
    let mut disp = [0u16; 260];
    let title = wide_null("Select Folder for Saved Highlight Clips");
    let mut bi = BrowseInfoW {
      hwnd_owner: owner as *mut c_void,
      pidl_root: std::ptr::null_mut(),
      psz_display_name: disp.as_mut_ptr(),
      lpsz_title: title.as_ptr(),
      ul_flags: 0x0001 | 0x0040,
      lpfn: std::ptr::null(),
      l_param: 0,
      i_image: 0,
    };
    let pidl = SHBrowseForFolderW(&mut bi);
    let mut out = String::new();
    if !pidl.is_null() {
      let mut path_buf = [0u16; 1024];
      if SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) != 0 {
        let end = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
        out = String::from_utf16_lossy(&path_buf[..end]).trim().to_string();
      }
      CoTaskMemFree(pidl);
    }
    if co >= 0 {
      CoUninitialize();
    }
    let _ = tx.send(out);
  });

  let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().unwrap_or_default())
    .await
    .map_err(|e| e.to_string())?;

  if !picked.is_empty() {
    let clean = picked.trim().trim_matches('"').replace('/', "\\");
    if let Ok(mut g) = state.0.lock() {
      g.custom_clips_folder = clean.clone();
    }
    return Ok(clean);
  }
  Ok(String::new())
}

// FIX #29/#79: open Explorer de-elevated and never create arbitrary directories from target_path
#[tauri::command]
pub async fn open_clip_in_explorer(window: tauri::Window, app: AppHandle, target_path: Option<String>) -> Result<(), String> {
  crate::security::assert_main_window(&window)?;
  let raw = target_path.unwrap_or_default();
  let clean = raw.trim().trim_matches('"').replace('/', "\\");
  let fallback_dir = resolve_true_captures_dir_for_app(&app);

  tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
    if !clean.is_empty() {
      let p = PathBuf::from(&clean);
      if p.is_file() {
        let mut opened_via_com = false;
        unsafe {
          let co = CoInitializeEx(std::ptr::null_mut(), 0x2);
          let w = wide_null(&p.to_string_lossy());
          let pidl = ILCreateFromPathW(w.as_ptr());
          if !pidl.is_null() {
            if SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0) >= 0 {
              opened_via_com = true;
            }
            ILFree(pidl);
          }
          if co >= 0 {
            CoUninitialize();
          }
        }
        if opened_via_com {
          return Ok(());
        }
        let select_arg = format!("/select,\"{}\"", p.display());
        return clean_command(WIN_EXPLORER)
          .raw_arg(&select_arg)
          .spawn()
          .map(|_| ())
          .map_err(|e| e.to_string());
      }
      if p.is_dir() {
        open_folder(&p);
        return Ok(());
      }
    }

    if fallback_dir.is_dir() {
      open_folder(&fallback_dir);
      return Ok(());
    }
    Err("The clips folder does not exist yet. Save a clip first.".into())
  })
  .await
  .map_err(|e| e.to_string())?
}

fn open_folder(dir: &Path) {
  if Path::new(WIN_EXPLORER).is_file() && clean_command(WIN_EXPLORER).arg(dir).spawn().is_ok() {
    return;
  }
  let op = wide_null("open");
  let dir_w = wide_null(&dir.to_string_lossy());
  unsafe {
    ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), dir_w.as_ptr(), std::ptr::null(), std::ptr::null(), 1);
  }
}