// ZM Core v3.5.0 -- etw_fps.rs
// FIX #261: Zero-anti-cheat-risk Win32 OS ETW real In-Game FPS & 1% Low tracker.
// Listens passively to Windows kernel/runtime DXGI::Present_Start (ID 42) and D3D9::Present_Start (ID 1)
// filtered strictly by the active foreground game PID (zero DLL injection, zero process memory reads).

use crate::win_utils::wide_null;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WNODE_FLAG_TRACED_GUID: u32 = 0x0002_0000;
const EVENT_TRACE_REAL_TIME_MODE: u32 = 0x0000_0100;
const EVENT_TRACE_CONTROL_STOP: u32 = 1;
const EVENT_CONTROL_CODE_ENABLE_PROVIDER: u32 = 1;
const TRACE_LEVEL_INFORMATION: u8 = 4;
const PROCESS_TRACE_MODE_REAL_TIME: u32 = 0x0000_0100;
const PROCESS_TRACE_MODE_RAW_TIMESTAMP: u32 = 0x0000_1000;
const PROCESS_TRACE_MODE_EVENT_RECORD: u32 = 0x1000_0000;
const INVALID_PROCESSTRACE_HANDLE: u64 = u64::MAX;
const ERROR_ACCESS_DENIED: u32 = 5;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

const EVENT_ID_DXGI_PRESENT_START: u16 = 42;
const EVENT_ID_D3D9_PRESENT_START: u16 = 1;
const DXGI_PRESENT_TEST_FLAG: u32 = 0x0000_0001;
const EVENT_HEADER_FLAG_32_BIT: u16 = 0x0020;
const SESSION_NAME: &str = "ZMCoreFpsEtwSession";
const MAX_QPC_SAMPLES: usize = 1200;
const MIN_SAMPLES_FOR_1PCT: usize = 60;

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default)]
pub(crate) struct EtwGuid {
  pub d1: u32,
  pub d2: u16,
  pub d3: u16,
  pub d4: [u8; 8],
}

// Microsoft-Windows-DXGI {CA11C036-0102-4A2D-A6AD-F03CFED5D3C9}
const DXGI_PROVIDER_GUID: EtwGuid = EtwGuid {
  d1: 0xCA11_C036,
  d2: 0x0102,
  d3: 0x4A2D,
  d4: [0xA6, 0xAD, 0xF0, 0x3C, 0xFE, 0xD5, 0xD3, 0xC9],
};

// Microsoft-Windows-D3D9 {783ACA0A-790E-4D7F-8451-AA850511C6B9}
const D3D9_PROVIDER_GUID: EtwGuid = EtwGuid {
  d1: 0x783A_CA0A,
  d2: 0x790E,
  d3: 0x4D7F,
  d4: [0x84, 0x51, 0xAA, 0x85, 0x05, 0x11, 0xC6, 0xB9],
};

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub(crate) struct WnodeHeader {
  pub buffer_size: u32,
  pub provider_id: u32,
  pub historical_context: u64,
  pub time_stamp: i64,
  pub guid: EtwGuid,
  pub client_context: u32,
  pub flags: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub(crate) struct EventTraceProperties {
  pub wnode: WnodeHeader,
  pub buffer_size: u32,
  pub minimum_buffers: u32,
  pub maximum_buffers: u32,
  pub maximum_file_size: u32,
  pub log_file_mode: u32,
  pub flush_timer: u32,
  pub enable_flags: u32,
  pub age_limit: i32,
  pub number_of_buffers: u32,
  pub free_buffers: u32,
  pub events_lost: u32,
  pub buffers_written: u32,
  pub log_buffers_lost: u32,
  pub real_time_buffers_lost: u32,
  pub logger_thread_id: *mut c_void,
  pub log_file_name_offset: u32,
  pub logger_name_offset: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub(crate) struct EventTraceHeader {
  pub size: u16,
  pub field_type_flags: u16,
  pub version: u32,
  pub thread_id: u32,
  pub process_id: u32,
  pub time_stamp: i64,
  pub guid: EtwGuid,
  pub kernel_time: u32,
  pub user_time: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub(crate) struct EventTrace {
  pub header: EventTraceHeader,
  pub instance_id: u32,
  pub parent_instance_id: u32,
  pub parent_guid: EtwGuid,
  pub mof_data: *mut c_void,
  pub mof_length: u32,
  pub client_context: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub(crate) struct TraceLogfileHeader {
  pub buffer_size: u32,
  pub version: u32,
  pub provider_version: u32,
  pub number_of_processors: u32,
  pub end_time: i64,
  pub timer_resolution: u32,
  pub maximum_file_size: u32,
  pub log_file_mode: u32,
  pub buffers_written: u32,
  pub start_buffers: u32,
  pub pointer_size: u32,
  pub events_lost: u32,
  pub cpu_speed_in_mhz: u32,
  pub logger_name: *mut u16,
  pub log_file_name: *mut u16,
  pub time_zone: [u32; 43],
  pub _pad_tz: u32,
  pub boot_time: i64,
  pub perf_freq: i64,
  pub start_time: i64,
  pub reserved_flags: u32,
  pub buffers_lost: u32,
}

#[repr(C)]
pub(crate) struct EventTraceLogfileW {
  pub log_file_name: *mut u16,
  pub logger_name: *mut u16,
  pub current_time: i64,
  pub buffers_read: u32,
  pub process_trace_mode: u32,
  pub current_event: EventTrace,
  pub logfile_header: TraceLogfileHeader,
  pub buffer_callback: *const c_void,
  pub buffer_size: u32,
  pub filled: u32,
  pub events_lost: u32,
  pub _pad_cb: u32,
  pub event_record_callback: Option<unsafe extern "system" fn(*mut EventRecord)>,
  pub is_kernel_trace: u32,
  pub _pad_ctx: u32,
  pub context: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub(crate) struct EventDescriptor {
  pub id: u16,
  pub version: u8,
  pub channel: u8,
  pub level: u8,
  pub opcode: u8,
  pub task: u16,
  pub keyword: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub(crate) struct EventHeader {
  pub size: u16,
  pub header_type: u16,
  pub flags: u16,
  pub event_property: u16,
  pub thread_id: u32,
  pub process_id: u32,
  pub time_stamp: i64,
  pub provider_id: EtwGuid,
  pub event_descriptor: EventDescriptor,
  pub processor_time: u64,
  pub activity_id: EtwGuid,
}

#[repr(C)]
pub(crate) struct EventRecord {
  pub event_header: EventHeader,
  pub buffer_context: [u8; 4],
  pub extended_data_count: u16,
  pub user_data_length: u16,
  pub extended_data: *mut c_void,
  pub user_data: *const u8,
  pub user_context: *mut c_void,
}

#[link(name = "advapi32")]
extern "system" {
  fn StartTraceW(trace_handle: *mut u64, instance_name: *const u16, properties: *mut EventTraceProperties) -> u32;
  fn ControlTraceW(trace_handle: u64, instance_name: *const u16, properties: *mut EventTraceProperties, control_code: u32) -> u32;
  fn EnableTraceEx2(
    trace_handle: u64,
    provider_id: *const EtwGuid,
    control_code: u32,
    level: u8,
    match_any_keyword: u64,
    match_all_keyword: u64,
    timeout: u32,
    enable_parameters: *const c_void,
  ) -> u32;
  fn OpenTraceW(logfile: *mut EventTraceLogfileW) -> u64;
  fn ProcessTrace(handle_array: *const u64, handle_count: u32, start_time: *const c_void, end_time: *const c_void) -> u32;
  fn CloseTrace(trace_handle: u64) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
  fn QueryPerformanceFrequency(lp_freq: *mut i64) -> i32;
  fn QueryPerformanceCounter(lp_count: *mut i64) -> i32;
  fn GetCurrentProcessId() -> u32;
  fn OpenProcess(desired_access: u32, inherit: i32, pid: u32) -> *mut c_void;
  fn QueryFullProcessImageNameW(proc: *mut c_void, flags: u32, exe_name: *mut u16, size: *mut u32) -> i32;
  fn CloseHandle(h: *mut c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
  fn GetForegroundWindow() -> *mut c_void;
  fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
}

static TARGET_FG_PID: AtomicU32 = AtomicU32::new(0);
static ETW_GAME_FPS: AtomicU32 = AtomicU32::new(0);
static ETW_GAME_1PCT: AtomicU32 = AtomicU32::new(0);
static ETW_LAST_WANTED_SEC: AtomicU64 = AtomicU64::new(0);
static ETW_SESSION_RUNNING: AtomicBool = AtomicBool::new(false);
static ETW_SUPERVISOR_ONCE: OnceLock<()> = OnceLock::new();
static PRESENT_RING: OnceLock<Mutex<PresentRing>> = OnceLock::new();

// FIX #289: one game can have several picture streams (swap chains).
// Each one is counted on its own, otherwise their frames are added together.
#[derive(Default)]
struct PresentChain {
  qpc_times: VecDeque<i64>,
  frame_ms: VecDeque<f64>,
}

struct PresentRing {
  pid: u32,
  chains: HashMap<u64, PresentChain>,
}

impl PresentRing {
  fn new() -> Self {
    Self { pid: 0, chains: HashMap::new() }
  }
  fn clear(&mut self, next_pid: u32) {
    self.pid = next_pid;
    self.chains.clear();
  }
}

fn ring_mutex() -> &'static Mutex<PresentRing> {
  PRESENT_RING.get_or_init(|| Mutex::new(PresentRing::new()))
}

fn now_sec() -> u64 {
  SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn qpc_freq_f64() -> f64 {
  static FREQ: OnceLock<f64> = OnceLock::new();
  *FREQ.get_or_init(|| unsafe {
    let mut f: i64 = 10_000_000;
    let _ = QueryPerformanceFrequency(&mut f);
    (f.max(1000)) as f64
  })
}

fn qpc_now() -> i64 {
  unsafe {
    let mut c: i64 = 0;
    let _ = QueryPerformanceCounter(&mut c);
    c
  }
}

pub(crate) fn is_non_game_foreground_exe(exe_low: &str) -> bool {
  matches!(
    exe_low,
    "" | "zm-core.exe" | "explorer.exe" | "dwm.exe" | "searchhost.exe" | "shellexperiencehost.exe"
      | "startmenuexperiencehost.exe" | "applicationframehost.exe" | "textinputhost.exe" | "lockapp.exe"
      | "taskmgr.exe" | "cmd.exe" | "powershell.exe" | "pwsh.exe" | "conhost.exe" | "windowsterminal.exe"
      | "msedgewebview2.exe" | "msedge.exe" | "chrome.exe" | "firefox.exe" | "brave.exe" | "opera.exe" | "vivaldi.exe"
      | "discord.exe" | "spotify.exe" | "steam.exe" | "steamwebhelper.exe" | "epicgameslauncher.exe" | "epicwebhelper.exe"
      | "riot client.exe" | "smooth.exe" | "rustyfiles.exe" | "riotclientservices.exe" | "riotclientux.exe" | "riotclientuxrender.exe" | "leagueclient.exe" | "leagueclientux.exe" | "leagueclientuxrender.exe"
      | "eadesktop.exe" | "code.exe" | "devenv.exe" | "vlc.exe" | "mpv.exe" | "potplayermini64.exe" | "mpc-hc64.exe"
  )
}

fn query_pid_exe_lower(pid: u32) -> String {
  if pid <= 4 {
    return String::new();
  }
  unsafe {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h.is_null() {
      return String::new();
    }
    let mut buf = [0u16; 520];
    let mut sz = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut sz);
    let _ = CloseHandle(h);
    if ok == 0 || sz == 0 {
      return String::new();
    }
    let full = String::from_utf16_lossy(&buf[..(sz as usize).min(buf.len())]);
    Path::new(&full)
      .file_name()
      .and_then(|s| s.to_str())
      .unwrap_or("")
      .to_ascii_lowercase()
  }
}

fn refresh_foreground_game_pid(cached: &mut (u32, bool)) -> u32 {
  unsafe {
    let hwnd = GetForegroundWindow();
    if hwnd.is_null() {
      TARGET_FG_PID.store(0, Ordering::Relaxed);
      return 0;
    }
    let mut pid: u32 = 0;
    let _ = GetWindowThreadProcessId(hwnd, &mut pid);
    if pid <= 4 || pid == GetCurrentProcessId() {
      TARGET_FG_PID.store(0, Ordering::Relaxed);
      return 0;
    }
    let is_game_candidate = if cached.0 == pid {
      cached.1
    } else {
      let ex = query_pid_exe_lower(pid);
      let ok = !ex.is_empty() && !is_non_game_foreground_exe(&ex);
      *cached = (pid, ok);
      ok
    };
    let eff = if is_game_candidate { pid } else { 0 };
    let prev = TARGET_FG_PID.swap(eff, Ordering::Relaxed);
    if prev != eff {
      if let Ok(mut g) = ring_mutex().lock() {
        g.clear(eff);
      }
      if eff == 0 {
        ETW_GAME_FPS.store(0, Ordering::Relaxed);
        ETW_GAME_1PCT.store(0, Ordering::Relaxed);
      }
    }
    eff
  }
}

unsafe extern "system" fn on_etw_event(rec_ptr: *mut EventRecord) {
  if rec_ptr.is_null() {
    return;
  }
  let rec = &*rec_ptr;
  let target_pid = TARGET_FG_PID.load(Ordering::Relaxed);
  if target_pid == 0 || rec.event_header.process_id != target_pid {
    return;
  }
  let is_dxgi = rec.event_header.provider_id == DXGI_PROVIDER_GUID
    && rec.event_header.event_descriptor.id == EVENT_ID_DXGI_PRESENT_START;
  let is_d3d9 = !is_dxgi
    && rec.event_header.provider_id == D3D9_PROVIDER_GUID
    && rec.event_header.event_descriptor.id == EVENT_ID_D3D9_PRESENT_START;
  if !is_dxgi && !is_d3d9 {
    return;
  }
  // The event starts with the address of the stream, then the flags. Addresses are shorter in 32-bit games.
  let ptr_len: usize = if (rec.event_header.flags & EVENT_HEADER_FLAG_32_BIT) != 0 { 4 } else { 8 };
  let mut chain_id: u64 = 0;
  if rec.user_data_length as usize >= ptr_len + 4 && !rec.user_data.is_null() {
    let b = std::slice::from_raw_parts(rec.user_data, ptr_len + 4);
    chain_id = b[..ptr_len].iter().rev().fold(0u64, |id, &x| (id << 8) | x as u64);
    let flags = u32::from_le_bytes([b[ptr_len], b[ptr_len + 1], b[ptr_len + 2], b[ptr_len + 3]]);
    if is_dxgi && (flags & DXGI_PRESENT_TEST_FLAG) != 0 {
      return;
    }
  }
  let ts = rec.event_header.time_stamp;
  if ts <= 0 {
    return;
  }
  let freq = qpc_freq_f64();
  if let Ok(mut g) = ring_mutex().lock() {
    let game: &mut PresentRing = &mut *g;
    if game.pid != target_pid {
      game.clear(target_pid);
    }
    if game.chains.len() >= 16 && !game.chains.contains_key(&chain_id) {
      game.chains.clear();
    }
    let ring = game.chains.entry(chain_id).or_default();
    let prev_opt = ring.qpc_times.back().copied();
    if let Some(prev_ts) = prev_opt {
      if ts <= prev_ts {
        return;
      }
      let dt_ms = ((ts - prev_ts) as f64) * 1000.0 / freq;
      if dt_ms < 0.25 {
        return;
      }
      if dt_ms <= 250.0 {
        ring.frame_ms.push_back(dt_ms);
        while ring.frame_ms.len() > MAX_QPC_SAMPLES {
          ring.frame_ms.pop_front();
        }
      }
    }
    ring.qpc_times.push_back(ts);
    while ring.qpc_times.len() > 512 {
      ring.qpc_times.pop_front();
    }
  }
}

pub(crate) fn compute_fps_from_qpc_window(qpc_times: &mut VecDeque<i64>, frame_ms: &VecDeque<f64>, now_qpc: i64, freq: f64) -> (u32, u32) {
  // FIX #289: Windows delivers frames in packets about once a second. Measuring back from the newest
  // frame, not from now, stops the reading from dropping to zero between two packets.
  let Some(&newest) = qpc_times.back() else {
    return (0, 0);
  };
  let cutoff = newest - ((freq * 1.15) as i64);
  while let Some(&front) = qpc_times.front() {
    if front < cutoff {
      qpc_times.pop_front();
    } else {
      break;
    }
  }
  if qpc_times.len() < 5 {
    return (0, 0);
  }
  let (Some(&first), Some(&last)) = (qpc_times.front(), qpc_times.back()) else {
    return (0, 0);
  };
  if ((now_qpc - last) as f64) / freq > 2.5 {
    return (0, 0);
  }
  let span_sec = ((last - first) as f64) / freq;
  if span_sec < 0.35 {
    return (0, 0);
  }
  let frames = (qpc_times.len() - 1) as f64;
  let fps = (frames / span_sec).round() as u32;
  if fps == 0 || fps > 1000 {
    return (0, 0);
  }
  let low = if frame_ms.len() >= MIN_SAMPLES_FOR_1PCT {
    let mut sorted: Vec<f64> = frame_ms.iter().copied().collect();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = (((sorted.len() as f64) * 0.99).ceil() as usize).saturating_sub(1).min(sorted.len() - 1);
    ((1000.0 / sorted[idx]).round() as u32).clamp(1, fps)
  } else {
    0
  };
  (fps, low)
}

fn alloc_trace_props_buf() -> Vec<u8> {
  let total = std::mem::size_of::<EventTraceProperties>() + 256;
  let mut buf = vec![0u8; total];
  unsafe {
    let p = &mut *(buf.as_mut_ptr() as *mut EventTraceProperties);
    p.wnode.buffer_size = total as u32;
    p.wnode.client_context = 1;
    p.wnode.flags = WNODE_FLAG_TRACED_GUID;
    p.buffer_size = 64;
    p.minimum_buffers = 4;
    p.maximum_buffers = 16;
    p.log_file_mode = EVENT_TRACE_REAL_TIME_MODE;
    p.flush_timer = 1;
    p.logger_name_offset = std::mem::size_of::<EventTraceProperties>() as u32;
  }
  buf
}

pub fn stop_etw_session_now() {
  let name_w = wide_null(SESSION_NAME);
  let mut buf = alloc_trace_props_buf();
  unsafe {
    let _ = ControlTraceW(
      0,
      name_w.as_ptr(),
      buf.as_mut_ptr() as *mut EventTraceProperties,
      EVENT_TRACE_CONTROL_STOP,
    );
  }
  ETW_SESSION_RUNNING.store(false, Ordering::Relaxed);
  ETW_GAME_FPS.store(0, Ordering::Relaxed);
  ETW_GAME_1PCT.store(0, Ordering::Relaxed);
}

fn spawn_consumer_session() -> Result<u64, u32> {
  stop_etw_session_now();
  let name_w = wide_null(SESSION_NAME);
  let mut buf = alloc_trace_props_buf();
  let mut session_handle: u64 = 0;
  let st = unsafe {
    StartTraceW(
      &mut session_handle,
      name_w.as_ptr(),
      buf.as_mut_ptr() as *mut EventTraceProperties,
    )
  };
  if st != 0 {
    return Err(st);
  }
  unsafe {
    let _ = EnableTraceEx2(
      session_handle,
      &DXGI_PROVIDER_GUID,
      EVENT_CONTROL_CODE_ENABLE_PROVIDER,
      TRACE_LEVEL_INFORMATION,
      u64::MAX,
      0,
      0,
      std::ptr::null(),
    );
    let _ = EnableTraceEx2(
      session_handle,
      &D3D9_PROVIDER_GUID,
      EVENT_CONTROL_CODE_ENABLE_PROVIDER,
      TRACE_LEVEL_INFORMATION,
      u64::MAX,
      0,
      0,
      std::ptr::null(),
    );
  }
  let mut name_mut = wide_null(SESSION_NAME);
  let mut logfile: EventTraceLogfileW = unsafe { std::mem::zeroed() };
  logfile.logger_name = name_mut.as_mut_ptr();
  logfile.process_trace_mode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
  logfile.event_record_callback = Some(on_etw_event);
  let open_h = unsafe { OpenTraceW(&mut logfile) };
  if open_h == INVALID_PROCESSTRACE_HANDLE || open_h == 0 {
    stop_etw_session_now();
    return Err(1);
  }
  ETW_SESSION_RUNNING.store(true, Ordering::SeqCst);
  thread::spawn(move || {
    let handles = [open_h];
    unsafe {
      let _ = ProcessTrace(handles.as_ptr(), 1, std::ptr::null(), std::ptr::null());
      let _ = CloseTrace(open_h);
    }
    ETW_SESSION_RUNNING.store(false, Ordering::SeqCst);
  });
  Ok(open_h)
}

fn ensure_etw_supervisor() {
  ETW_SUPERVISOR_ONCE.get_or_init(|| {
    thread::spawn(|| {
      let mut cached_pid = (0u32, false);
      let mut access_denied_until: Option<Instant> = None;
      let freq = qpc_freq_f64();
      loop {
        let wanted = now_sec().saturating_sub(ETW_LAST_WANTED_SEC.load(Ordering::Relaxed)) <= 6;
        if !wanted {
          if ETW_SESSION_RUNNING.load(Ordering::Relaxed) {
            stop_etw_session_now();
          }
          thread::sleep(Duration::from_millis(600));
          continue;
        }
        if let Some(until) = access_denied_until {
          if Instant::now() < until {
            thread::sleep(Duration::from_millis(1000));
            continue;
          }
          access_denied_until = None;
        }
        if !ETW_SESSION_RUNNING.load(Ordering::SeqCst) {
          match spawn_consumer_session() {
            Ok(_) => {}
            Err(code) => {
              if code == ERROR_ACCESS_DENIED {
                access_denied_until = Some(Instant::now() + Duration::from_secs(60));
              } else {
                access_denied_until = Some(Instant::now() + Duration::from_secs(10));
              }
              thread::sleep(Duration::from_millis(500));
              continue;
            }
          }
        }
        let fg = refresh_foreground_game_pid(&mut cached_pid);
        if fg == 0 {
          ETW_GAME_FPS.store(0, Ordering::Relaxed);
          ETW_GAME_1PCT.store(0, Ordering::Relaxed);
        } else if let Ok(mut g) = ring_mutex().lock() {
          let ring: &mut PresentRing = &mut *g;
          let now = qpc_now();
          // The busiest stream is the game picture.
          let (fps, low) = ring
            .chains
            .values_mut()
            .map(|c| compute_fps_from_qpc_window(&mut c.qpc_times, &c.frame_ms, now, freq))
            .max()
            .unwrap_or((0, 0));
          ETW_GAME_FPS.store(fps, Ordering::Relaxed);
          ETW_GAME_1PCT.store(low, Ordering::Relaxed);
        }
        thread::sleep(Duration::from_millis(250));
      }
    });
  });
}

pub fn sample_etw_game_fps(active_interest: bool) -> Option<(u32, u32)> {
  if active_interest {
    ETW_LAST_WANTED_SEC.store(now_sec(), Ordering::Relaxed);
    ensure_etw_supervisor();
  }
  let fps = ETW_GAME_FPS.load(Ordering::Relaxed);
  if fps > 0 {
    Some((fps, ETW_GAME_1PCT.load(Ordering::Relaxed)))
  } else {
    None
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const FREQ: f64 = 10_000_000.0;

  // One second of a game that runs at a steady 60 FPS.
  fn steady_60() -> VecDeque<i64> {
    (0..=60).map(|i| 1_000_000 + i * 166_667).collect()
  }

  #[test]
  fn fps_stays_steady_between_two_packets() {
    let frame_ms: VecDeque<f64> = vec![16.6667; 60].into();
    let mut times = steady_60();
    let last = *times.back().unwrap();
    // FIX #289: 0.9 seconds without news from Windows must not change the reading.
    assert_eq!(compute_fps_from_qpc_window(&mut times, &frame_ms, last + 9_000_000, FREQ), (60, 60));
    assert_eq!(compute_fps_from_qpc_window(&mut times, &frame_ms, last + 30_000_000, FREQ), (0, 0));
    assert_eq!(compute_fps_from_qpc_window(&mut VecDeque::new(), &frame_ms, last, FREQ), (0, 0));
  }

  #[test]
  fn one_percent_low_shows_the_stutter() {
    let mut frame_ms: VecDeque<f64> = vec![16.6667; 59].into();
    frame_ms.push_back(50.0);
    let mut times = steady_60();
    let last = *times.back().unwrap();
    assert_eq!(compute_fps_from_qpc_window(&mut times, &frame_ms, last, FREQ), (60, 20));
  }

  #[test]
  fn launchers_are_not_measured_as_games() {
    assert!(is_non_game_foreground_exe("riot client.exe"));
    assert!(is_non_game_foreground_exe("zm-core.exe"));
    assert!(!is_non_game_foreground_exe("lor.exe"));
    assert!(!is_non_game_foreground_exe("league of legends.exe"));
  }
}
