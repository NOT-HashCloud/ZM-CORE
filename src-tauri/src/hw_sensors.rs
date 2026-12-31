use crate::oem_pizza;
use crate::win_utils::wide_null;
use serde::Serialize;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_FMT_NOCAP100: u32 = 0x0000_8000;
const FILE_MAP_READ_ACCESS: u32 = 0x0004;
const DXGI_ERR_WAIT_TIMEOUT: i32 = 0x887A_0027u32 as i32;
const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
const ENUM_CURRENT_SETTINGS: u32 = 0xFFFF_FFFF;

const HOLD_READING: Duration = Duration::from_secs(5);
const MIN_CPU_SAMPLE_GAP: Duration = Duration::from_millis(400);
const NVML_RETRY: Duration = Duration::from_secs(30);
const FRAME_HISTORY: usize = 1000;
const MIN_FRAMES_FOR_LOW: usize = 100;

pub(crate) static REAL_LIVE_FPS: AtomicU32 = AtomicU32::new(0);
pub(crate) static REAL_LIVE_1PCT: AtomicU32 = AtomicU32::new(0);
pub(crate) static LAST_INTEREST_SEC: AtomicU64 = AtomicU64::new(0);
static FPS_WORKER_STARTED: OnceLock<()> = OnceLock::new();

#[repr(C)]
#[derive(Copy, Clone)]
struct Guid { d1: u32, d2: u16, d3: u16, d4: [u8; 8] }

const IID_IDXGIFACTORY1: Guid = Guid {
  d1: 0x770aae78, d2: 0xf26f, d3: 0x4dba,
  d4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
};
const IID_IDXGIOUTPUT1: Guid = Guid {
  d1: 0x00cddea8, d2: 0x939b, d3: 0x4b83,
  d4: [0xa3, 0x40, 0xa6, 0x85, 0x22, 0x66, 0x66, 0xcc],
};

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub(crate) struct DxgiOutduplFrameInfo {
  last_present_time: i64,
  last_mouse_update_time: i64,
  accumulated_frames: u32,
  rects_coalesced: i32,
  protected_content_masked_out: i32,
  ptr_pos_x: i32,
  ptr_pos_y: i32,
  ptr_visible: i32,
  total_metadata_buffer_size: u32,
  pointer_shape_buffer_size: u32,
}

#[repr(C)]
struct DxgiOutputDesc {
  device_name: [u16; 32],
  left: i32,
  top: i32,
  right: i32,
  bottom: i32,
  attached_to_desktop: i32,
  rotation: i32,
  monitor: *mut c_void,
}

#[repr(C)]
struct MonitorInfoExW {
  cb_size: u32,
  rc_monitor: [i32; 4],
  rc_work: [i32; 4],
  dw_flags: u32,
  sz_device: [u16; 32],
}

#[repr(C)]
struct DevModeW {
  dm_device_name: [u16; 32],
  dm_spec_version: u16,
  dm_driver_version: u16,
  dm_size: u16,
  dm_driver_extra: u16,
  dm_fields: u32,
  dm_position_and_orient: [u32; 4],
  dm_color: i16,
  dm_duplex: i16,
  dm_y_resolution: i16,
  dm_tt_option: i16,
  dm_collate: i16,
  dm_form_name: [u16; 32],
  dm_log_pixels: u16,
  dm_bits_per_pel: u32,
  dm_pels_width: u32,
  dm_pels_height: u32,
  dm_display_flags: u32,
  dm_display_frequency: u32,
  dm_extra: [u32; 8],
}

#[repr(C)]
pub(crate) struct SystemInfo {
  oem_id: u32,
  page_size: u32,
  min_app_addr: *mut c_void,
  max_app_addr: *mut c_void,
  active_proc_mask: usize,
  num_processors: u32,
  proc_type: u32,
  alloc_granularity: u32,
  proc_level: u16,
  proc_revision: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub(crate) struct ProcessorPowerInfo {
  number: u32,
  max_mhz: u32,
  current_mhz: u32,
  mhz_limit: u32,
  max_idle_state: u32,
  current_idle_state: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub(crate) struct PdhFmtCounterValue {
  c_status: u32,
  _pad: u32,
  double_value: f64,
}

#[repr(C)]
pub(crate) struct PdhFmtItemW {
  sz_name: *const u16,
  fmt_value: PdhFmtCounterValue,
}

#[repr(C)]
#[derive(Default)]
struct NvmlUtilization { gpu: u32, memory: u32 }

#[repr(C)]
#[derive(Default)]
struct NvmlMemory { total: u64, free: u64, used: u64 }

#[link(name = "kernel32")]
extern "system" {
  fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
  fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
  fn GetSystemInfo(lp_system_info: *mut SystemInfo);
  fn OpenFileMappingA(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u8) -> *mut c_void;
  fn MapViewOfFile(h_map: *mut c_void, dw_access: u32, off_hi: u32, off_lo: u32, bytes: usize) -> *const u8;
  fn UnmapViewOfFile(lp_base: *const u8) -> i32;
  fn CloseHandle(h_obj: *mut c_void) -> i32;
  fn QueryPerformanceFrequency(lp_freq: *mut i64) -> i32;
}

#[link(name = "user32")]
extern "system" {
  fn GetForegroundWindow() -> *mut c_void;
  fn MonitorFromWindow(hwnd: *mut c_void, dw_flags: u32) -> *mut c_void;
  fn EnumDisplaySettingsW(device_name: *const u16, mode_num: u32, dev_mode: *mut DevModeW) -> i32;
}

#[link(name = "powrprof")]
extern "system" {
  fn CallNtPowerInformation(
    information_level: i32,
    input_buffer: *const c_void,
    input_buffer_length: u32,
    output_buffer: *mut c_void,
    output_buffer_length: u32,
  ) -> i32;
}

#[link(name = "pdh")]
extern "system" {
  fn PdhOpenQueryW(sz_data_source: *const u16, dw_user_data: usize, ph_query: *mut *mut c_void) -> u32;
  fn PdhAddEnglishCounterW(h_query: *mut c_void, sz_full_counter_path: *const u16, dw_user_data: usize, ph_counter: *mut *mut c_void) -> u32;
  fn PdhCollectQueryData(h_query: *mut c_void) -> u32;
  fn PdhGetFormattedCounterValue(h_counter: *mut c_void, dw_format: u32, lpdw_type: *mut u32, p_value: *mut PdhFmtCounterValue) -> u32;
  fn PdhGetFormattedCounterArrayW(
    h_counter: *mut c_void,
    dw_format: u32,
    lpdw_buffer_size: *mut u32,
    lpdw_item_count: *mut u32,
    item_buffer: *mut PdhFmtItemW,
  ) -> u32;
}

#[derive(Serialize, Clone, Default)]
pub struct CpuSnap {
  pub util_pct: u32,
  pub clock_mhz: u32,
  pub base_mhz: u32,
  pub power_w: f32,
  pub temp_c: u32,
  pub has_power: bool,
  pub has_temp: bool,
  pub temp_is_zone: bool,
  pub fps: u32,
  pub fps_1pct_low: u32,
  pub fps_is_game: bool,
  pub fps_drawn: u32, // what the game really draws, which can be more than the screen shows
}

#[derive(Serialize, Clone, Default)]
pub struct GpuRawSnap {
  pub available: bool,
  pub name: String,
  pub load_pct: u32,
  pub temp_c: u32,
  pub vram_used_mb: u32,
  pub vram_total_mb: u32,
  pub clock_mhz: u32,
  pub mem_clock_mhz: u32,
  pub power_w: u32,
  pub power_exact_w: f32,
  pub voltage_v: f32,
  pub has_voltage: bool,
  pub fan_pct: u32,
  pub has_load: bool,
  pub has_temp: bool,
  pub has_vram: bool,
  pub has_clock: bool,
  pub has_mem_clock: bool,
  pub has_power: bool,
  pub has_fan: bool,
}

type NvmlInitFn = unsafe extern "C" fn() -> i32;
type NvmlGetDevFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type NvmlGetNameFn = unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32;
type NvmlGetU32TypeFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type NvmlGetU32Fn = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type NvmlGetUtilFn = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type NvmlGetMemFn = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32;

type CreateDxgiFactory1Fn = unsafe extern "system" fn(*const Guid, *mut *mut c_void) -> i32;
type D3D11CreateDeviceFn = unsafe extern "system" fn(
  *mut c_void, u32, *mut c_void, u32, *const u32, u32, u32, *mut *mut c_void, *mut u32, *mut *mut c_void,
) -> i32;

struct NvmlTable {
  dev: *mut c_void,
  gpu_name: String,
  get_clock: Option<NvmlGetU32TypeFn>,
  get_temp: Option<NvmlGetU32TypeFn>,
  get_power: Option<NvmlGetU32Fn>,
  get_fan: Option<NvmlGetU32Fn>,
  get_fan_v2: Option<NvmlGetU32TypeFn>,
  get_util: Option<NvmlGetUtilFn>,
  get_mem: Option<NvmlGetMemFn>,
}

#[derive(Default)]
struct Held {
  val: f32,
  at: Option<Instant>,
}

impl Held {
  fn update(&mut self, fresh: Option<f32>) -> Option<f32> {
    if let Some(v) = fresh {
      self.val = v;
      self.at = Some(Instant::now());
      return Some(v);
    }
    match self.at {
      Some(t) if t.elapsed() <= HOLD_READING => Some(self.val),
      _ => None,
    }
  }
}

struct SensorEngine {
  pdh_query: *mut c_void,
  c_perf: *mut c_void,
  c_base_freq: *mut c_void,
  c_util: *mut c_void,
  c_energy_pwr: *mut c_void,
  c_esif_temp: *mut c_void,
  nvml: Option<NvmlTable>,
  nvml_next_try: Instant,
  cpu_power: Held,
  core_temp: Held,
  esif_first_seen: Option<f64>,
  esif_is_live: bool,
  last_cpu: Option<(Instant, CpuSnap)>,
}

unsafe impl Send for SensorEngine {}

static ENGINE: OnceLock<Mutex<SensorEngine>> = OnceLock::new();

fn now_epoch_sec() -> u64 {
  SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

unsafe fn vtbl_slot(obj: *mut c_void, slot: usize) -> *const c_void {
  let vtbl = *(obj as *const *const *const c_void);
  *vtbl.add(slot)
}

unsafe fn com_addref(obj: *mut c_void) {
  if !obj.is_null() {
    let f: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(vtbl_slot(obj, 1));
    f(obj);
  }
}

unsafe fn com_release(obj: *mut c_void) {
  if !obj.is_null() {
    let f: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(vtbl_slot(obj, 2));
    f(obj);
  }
}

unsafe fn load_proc<T: Copy>(module: *mut c_void, sym_nul: &[u8]) -> Option<T> {
  if module.is_null() || std::mem::size_of::<T>() != std::mem::size_of::<*const c_void>() {
    return None;
  }
  let p = GetProcAddress(module, sym_nul.as_ptr());
  if p.is_null() { None } else { Some(std::mem::transmute_copy(&p)) }
}

// ---------------------------------------------------------------------------
// Active Monitor Refresh Rate (FIX #80/#213)
// ---------------------------------------------------------------------------

pub fn active_monitor_refresh_hz() -> u32 {
  unsafe {
    let mon = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
    if mon.is_null() { return 0; }
    type GetMonInfoExFn = unsafe extern "system" fn(*mut c_void, *mut MonitorInfoExW) -> i32;
    let u32_w = wide_null("user32.dll");
    let Some(get_mi) = load_proc::<GetMonInfoExFn>(LoadLibraryW(u32_w.as_ptr()), b"GetMonitorInfoW\0") else {
      return 0;
    };
    let mut mi: MonitorInfoExW = std::mem::zeroed();
    mi.cb_size = std::mem::size_of::<MonitorInfoExW>() as u32;
    if get_mi(mon, &mut mi) == 0 {
      return 0;
    }
    let mut dm: DevModeW = std::mem::zeroed();
    dm.dm_size = std::mem::size_of::<DevModeW>() as u16;
    if EnumDisplaySettingsW(mi.sz_device.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm) != 0 {
      if (24..=1000).contains(&dm.dm_display_frequency) {
        return dm.dm_display_frequency;
      }
    }
    0
  }
}

// ---------------------------------------------------------------------------
// Desktop FPS (FIX #228: 0.50 s minimum window prevents burst DWM spike numbers)
// ---------------------------------------------------------------------------

fn foreground_monitor() -> isize {
  unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY) as isize }
}

struct Duplication {
  dupl: *mut c_void,
  dev: *mut c_void,
  wanted_monitor: isize,
}

impl Duplication {
  unsafe fn release(self) {
    com_release(self.dupl);
    com_release(self.dev);
  }
}

unsafe fn open_duplication(
  create_fac: CreateDxgiFactory1Fn,
  create_dev: D3D11CreateDeviceFn,
  wanted_monitor: isize,
) -> Option<Duplication> {
  let mut factory: *mut c_void = std::ptr::null_mut();
  if create_fac(&IID_IDXGIFACTORY1, &mut factory) < 0 || factory.is_null() {
    return None;
  }
  let enum_adapters: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
    std::mem::transmute(vtbl_slot(factory, 7));

  let mut sel_adapter: *mut c_void = std::ptr::null_mut();
  let mut sel_output: *mut c_void = std::ptr::null_mut();

  'scan: for ai in 0..8u32 {
    let mut adp: *mut c_void = std::ptr::null_mut();
    if enum_adapters(factory, ai, &mut adp) < 0 || adp.is_null() { break; }
    let enum_outputs: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
      std::mem::transmute(vtbl_slot(adp, 7));
    for oi in 0..8u32 {
      let mut out: *mut c_void = std::ptr::null_mut();
      if enum_outputs(adp, oi, &mut out) < 0 || out.is_null() { break; }
      let get_desc: unsafe extern "system" fn(*mut c_void, *mut DxgiOutputDesc) -> i32 =
        std::mem::transmute(vtbl_slot(out, 7));
      let mut desc: DxgiOutputDesc = std::mem::zeroed();
      let usable = get_desc(out, &mut desc) >= 0 && desc.attached_to_desktop != 0;
      let exact = usable && desc.monitor as isize == wanted_monitor;
      if exact || (usable && sel_output.is_null()) {
        com_release(sel_output);
        com_release(sel_adapter);
        com_addref(adp);
        sel_adapter = adp;
        sel_output = out;
      } else {
        com_release(out);
      }
      if exact {
        com_release(adp);
        break 'scan;
      }
    }
    com_release(adp);
  }
  com_release(factory);
  if sel_adapter.is_null() || sel_output.is_null() {
    com_release(sel_output);
    com_release(sel_adapter);
    return None;
  }

  let mut dev: *mut c_void = std::ptr::null_mut();
  let mut hr = create_dev(
    sel_adapter, 0, std::ptr::null_mut(), 0x20, std::ptr::null(), 0, 7,
    &mut dev, std::ptr::null_mut(), std::ptr::null_mut(),
  );
  if hr < 0 || dev.is_null() {
    hr = create_dev(
      sel_adapter, 0, std::ptr::null_mut(), 0, std::ptr::null(), 0, 7,
      &mut dev, std::ptr::null_mut(), std::ptr::null_mut(),
    );
  }
  com_release(sel_adapter);
  if hr < 0 || dev.is_null() {
    com_release(sel_output);
    return None;
  }

  let qi: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32 =
    std::mem::transmute(vtbl_slot(sel_output, 0));
  let mut out1: *mut c_void = std::ptr::null_mut();
  let hr_qi = qi(sel_output, &IID_IDXGIOUTPUT1, &mut out1);
  com_release(sel_output);
  if hr_qi < 0 || out1.is_null() {
    com_release(dev);
    return None;
  }

  let dup_fn: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32 =
    std::mem::transmute(vtbl_slot(out1, 22));
  let mut dupl: *mut c_void = std::ptr::null_mut();
  let hr_dup = dup_fn(out1, dev, &mut dupl);
  com_release(out1);
  if hr_dup < 0 || dupl.is_null() {
    com_release(dev);
    return None;
  }
  Some(Duplication { dupl, dev, wanted_monitor })
}

struct FpsTracker {
  win: VecDeque<(Instant, u32)>,
  frame_ms: VecDeque<f64>,
  prev_qpc: i64,
  last_publish: Instant,
}

impl FpsTracker {
  fn new() -> Self {
    Self {
      win: VecDeque::with_capacity(512),
      frame_ms: VecDeque::with_capacity(FRAME_HISTORY + 8),
      prev_qpc: 0,
      last_publish: Instant::now(),
    }
  }

  fn reset(&mut self) {
    self.win.clear();
    self.frame_ms.clear();
    self.prev_qpc = 0;
    REAL_LIVE_FPS.store(0, Ordering::Relaxed);
    REAL_LIVE_1PCT.store(0, Ordering::Relaxed);
  }

  fn on_frame(&mut self, now: Instant, present_qpc: i64, accumulated: u32, qpc_freq: f64) {
    if present_qpc <= 0 || present_qpc == self.prev_qpc { return; }
    let n = accumulated.clamp(1, 120);
    if self.prev_qpc > 0 && present_qpc > self.prev_qpc {
      let ms = ((present_qpc - self.prev_qpc) as f64) * 1000.0 / qpc_freq / (n as f64);
      if (0.8..=250.0).contains(&ms) {
        for _ in 0..n { self.frame_ms.push_back(ms); }
        while self.frame_ms.len() > FRAME_HISTORY { self.frame_ms.pop_front(); }
      }
    }
    self.prev_qpc = present_qpc;
    self.win.push_back((now, n));
  }

  fn publish(&mut self, now: Instant) {
    if now.duration_since(self.last_publish) < Duration::from_millis(250) { return; }
    self.last_publish = now;
    while let Some(&(t, _)) = self.win.front() {
      if now.duration_since(t).as_secs_f64() > 1.10 { self.win.pop_front(); } else { break; }
    }

    let mut fps = 0u32;
    if self.win.len() >= 6 {
      if let (Some(first), Some(last)) = (self.win.front(), self.win.back()) {
        let span = last.0.duration_since(first.0).as_secs_f64();
        if span >= 0.50 {
          let frames: u32 = self.win.iter().skip(1).map(|&(_, c)| c).sum();
          fps = ((frames as f64) / span).round() as u32;
        }
      }
    }
    if fps == 0 || fps > 720 {
      self.frame_ms.clear();
      REAL_LIVE_FPS.store(0, Ordering::Relaxed);
      REAL_LIVE_1PCT.store(0, Ordering::Relaxed);
      return;
    }

    let low = if self.frame_ms.len() >= MIN_FRAMES_FOR_LOW {
      let mut sorted: Vec<f64> = self.frame_ms.iter().copied().collect();
      sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
      let idx = (((sorted.len() as f64) * 0.99).ceil() as usize).saturating_sub(1).min(sorted.len() - 1);
      ((1000.0 / sorted[idx]).round() as u32).clamp(1, fps)
    } else {
      0
    };
    REAL_LIVE_FPS.store(fps, Ordering::Relaxed);
    REAL_LIVE_1PCT.store(low, Ordering::Relaxed);
  }
}

fn ensure_fps_worker() {
  FPS_WORKER_STARTED.get_or_init(|| {
    thread::spawn(|| unsafe { fps_worker_loop() });
  });
}

unsafe fn fps_worker_loop() {
  let w_dxgi = wide_null("dxgi.dll");
  let w_d3d = wide_null("d3d11.dll");
  let h_dxgi = LoadLibraryW(w_dxgi.as_ptr());
  let h_d3d = LoadLibraryW(w_d3d.as_ptr());
  let Some(create_fac) = load_proc::<CreateDxgiFactory1Fn>(h_dxgi, b"CreateDXGIFactory1\0") else { return; };
  let Some(create_dev) = load_proc::<D3D11CreateDeviceFn>(h_d3d, b"D3D11CreateDevice\0") else { return; };

  let mut qpc_freq: i64 = 10_000_000;
  let _ = QueryPerformanceFrequency(&mut qpc_freq);
  let qpc_f = qpc_freq.max(1000) as f64;

  let mut current: Option<Duplication> = None;
  let mut tracker = FpsTracker::new();
  let mut fail_streak: u32 = 0;
  let mut last_monitor_check = Instant::now();

  loop {
    let wanted = now_epoch_sec().saturating_sub(LAST_INTEREST_SEC.load(Ordering::Relaxed)) <= 5;
    if !wanted {
      if let Some(d) = current.take() { d.release(); }
      tracker.reset();
      fail_streak = 0;
      thread::sleep(Duration::from_millis(500));
      continue;
    }

    if current.is_some() && last_monitor_check.elapsed() >= Duration::from_secs(2) {
      last_monitor_check = Instant::now();
      let active_monitor = foreground_monitor();
      let moved = current.as_ref().map(|d| d.wanted_monitor != active_monitor).unwrap_or(false);
      if moved && active_monitor != 0 {
        if let Some(d) = current.take() { d.release(); }
        tracker.reset();
      }
    }

    if current.is_none() {
      match open_duplication(create_fac, create_dev, foreground_monitor()) {
        Some(d) => {
          current = Some(d);
          fail_streak = 0;
          last_monitor_check = Instant::now();
          tracker.reset();
        }
        None => {
          tracker.reset();
          let wait_sec = (2u64 << fail_streak.min(3)).min(10);
          fail_streak = fail_streak.saturating_add(1);
          thread::sleep(Duration::from_secs(wait_sec));
          continue;
        }
      }
    }

    let dupl = match current.as_ref() {
      Some(d) => d.dupl,
      None => continue,
    };
    let acquire: unsafe extern "system" fn(*mut c_void, u32, *mut DxgiOutduplFrameInfo, *mut *mut c_void) -> i32 =
      std::mem::transmute(vtbl_slot(dupl, 8));
    let release_frame: unsafe extern "system" fn(*mut c_void) -> i32 =
      std::mem::transmute(vtbl_slot(dupl, 14));

    let mut info = DxgiOutduplFrameInfo::default();
    let mut resource: *mut c_void = std::ptr::null_mut();
    let hr = acquire(dupl, 110, &mut info, &mut resource);
    if hr >= 0 {
      com_release(resource);
      let _ = release_frame(dupl);
      let now = Instant::now();
      tracker.on_frame(now, info.last_present_time, info.accumulated_frames, qpc_f);
      tracker.publish(now);
    } else if hr == DXGI_ERR_WAIT_TIMEOUT {
      tracker.publish(Instant::now());
    } else {
      if let Some(d) = current.take() { d.release(); }
      tracker.reset();
      thread::sleep(Duration::from_millis(250));
    }
  }
}

// ---------------------------------------------------------------------------
// NVIDIA GPU (NVML + nvmlDeviceGetFanSpeed_v2 + ASUS EC fallback)
// ---------------------------------------------------------------------------

unsafe fn init_nvml() -> Option<NvmlTable> {
  let candidates = [
    r"C:\Windows\System32\nvml.dll",
    r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
  ];
  let mut h_mod: *mut c_void = std::ptr::null_mut();
  for c in candidates {
    if Path::new(c).exists() {
      let w = wide_null(c);
      h_mod = LoadLibraryW(w.as_ptr());
      if !h_mod.is_null() { break; }
    }
  }
  if h_mod.is_null() { return None; }

  let init_fn = load_proc::<NvmlInitFn>(h_mod, b"nvmlInit_v2\0")
    .or_else(|| load_proc::<NvmlInitFn>(h_mod, b"nvmlInit\0"))?;
  if init_fn() != 0 { return None; }

  let get_dev = load_proc::<NvmlGetDevFn>(h_mod, b"nvmlDeviceGetHandleByIndex_v2\0")
    .or_else(|| load_proc::<NvmlGetDevFn>(h_mod, b"nvmlDeviceGetHandleByIndex\0"))?;
  let mut dev: *mut c_void = std::ptr::null_mut();
  if get_dev(0, &mut dev) != 0 || dev.is_null() { return None; }

  let mut gpu_name = "NVIDIA GPU".to_string();
  if let Some(name_fn) = load_proc::<NvmlGetNameFn>(h_mod, b"nvmlDeviceGetName\0") {
    let mut nbuf = [0u8; 96];
    if name_fn(dev, nbuf.as_mut_ptr(), 95) == 0 {
      let end = nbuf.iter().position(|&b| b == 0).unwrap_or(nbuf.len());
      let s = String::from_utf8_lossy(&nbuf[..end]).replace("NVIDIA ", "").trim().to_string();
      if !s.is_empty() { gpu_name = s; }
    }
  }

  Some(NvmlTable {
    dev,
    gpu_name,
    get_clock: load_proc(h_mod, b"nvmlDeviceGetClockInfo\0"),
    get_temp: load_proc(h_mod, b"nvmlDeviceGetTemperature\0"),
    get_power: load_proc(h_mod, b"nvmlDeviceGetPowerUsage\0"),
    get_fan: load_proc(h_mod, b"nvmlDeviceGetFanSpeed\0"),
    get_fan_v2: load_proc(h_mod, b"nvmlDeviceGetFanSpeed_v2\0"),
    get_util: load_proc(h_mod, b"nvmlDeviceGetUtilizationRates\0"),
    get_mem: load_proc(h_mod, b"nvmlDeviceGetMemoryInfo\0"),
  })
}

unsafe fn nv_u32(f: Option<NvmlGetU32Fn>, dev: *mut c_void) -> Option<u32> {
  let f = f?;
  let mut v = 0u32;
  if f(dev, &mut v) == 0 { Some(v) } else { None }
}

unsafe fn nv_u32_typed(f: Option<NvmlGetU32TypeFn>, dev: *mut c_void, kind: u32) -> Option<u32> {
  let f = f?;
  let mut v = 0u32;
  if f(dev, kind, &mut v) == 0 { Some(v) } else { None }
}

unsafe fn sample_gpu(nv: &NvmlTable, ec_gpu_temp: Option<u32>) -> GpuRawSnap {
  let clock = nv_u32_typed(nv.get_clock, nv.dev, 0).filter(|&mhz| mhz <= 4500);
  let mem_clock = nv_u32_typed(nv.get_clock, nv.dev, 2).filter(|&mhz| mhz <= 16000);
  let temp = nv_u32_typed(nv.get_temp, nv.dev, 0)
    .filter(|&c| (15..=115).contains(&c))
    .or(ec_gpu_temp);
  let power_mw = nv_u32(nv.get_power, nv.dev).filter(|&mw| mw <= 800_000);
  let fan = nv_u32(nv.get_fan, nv.dev)
    .or_else(|| nv_u32_typed(nv.get_fan_v2, nv.dev, 0))
    .filter(|&pct| pct <= 100);
  let load = nv.get_util.and_then(|f| {
    let mut u = NvmlUtilization::default();
    if f(nv.dev, &mut u) == 0 { Some(u.gpu.min(100)) } else { None }
  });
  let mem = nv.get_mem.and_then(|f| {
    let mut m = NvmlMemory::default();
    if f(nv.dev, &mut m) == 0 && m.total > 0 { Some((m.used, m.total)) } else { None }
  });
  let watts = power_mw.map(|mw| (mw as f32) / 1000.0);

  GpuRawSnap {
    available: load.is_some() || temp.is_some() || clock.is_some() || mem.is_some(),
    name: nv.gpu_name.clone(),
    load_pct: load.unwrap_or(0),
    temp_c: temp.unwrap_or(0),
    vram_used_mb: mem.map(|m| (m.0 / 1_048_576) as u32).unwrap_or(0),
    vram_total_mb: mem.map(|m| (m.1 / 1_048_576) as u32).unwrap_or(0),
    clock_mhz: clock.unwrap_or(0),
    mem_clock_mhz: mem_clock.unwrap_or(0),
    power_w: watts.map(|w| w.round() as u32).unwrap_or(0),
    power_exact_w: watts.unwrap_or(0.0),
    voltage_v: 0.0,
    has_voltage: false,
    fan_pct: fan.unwrap_or(0).min(100),
    has_load: load.is_some(),
    has_temp: temp.is_some(),
    has_vram: mem.is_some(),
    has_clock: clock.is_some(),
    has_mem_clock: mem_clock.is_some(),
    has_power: watts.is_some(),
    has_fan: fan.is_some(),
  }
}

// ---------------------------------------------------------------------------
// CPU sensors (HWiNFO64 SHM + MSI Afterburner MAHM + Core Temp + ASUS EC + PDH)
// ---------------------------------------------------------------------------

unsafe fn add_counter(q: *mut c_void, path: &str) -> *mut c_void {
  let w = wide_null(path);
  let mut c: *mut c_void = std::ptr::null_mut();
  if PdhAddEnglishCounterW(q, w.as_ptr(), 0, &mut c) == 0 { c } else { std::ptr::null_mut() }
}

unsafe fn init_engine() -> SensorEngine {
  let null = std::ptr::null_mut::<c_void>();
  let mut eng = SensorEngine {
    pdh_query: null,
    c_perf: null,
    c_base_freq: null,
    c_util: null,
    c_energy_pwr: null,
    c_esif_temp: null,
    nvml: None,
    nvml_next_try: Instant::now(),
    cpu_power: Held::default(),
    core_temp: Held::default(),
    esif_first_seen: None,
    esif_is_live: false,
    last_cpu: None,
  };

  let mut q: *mut c_void = std::ptr::null_mut();
  if PdhOpenQueryW(std::ptr::null(), 0, &mut q) == 0 && !q.is_null() {
    eng.pdh_query = q;
    eng.c_perf = add_counter(q, r"\Processor Information(_Total)\% Processor Performance");
    // FIX #228: exact nominal reference frequency in MHz so (% Processor Performance * base) never double-boosts
    eng.c_base_freq = add_counter(q, r"\Processor Information(_Total)\Processor Frequency");
    // FIX #290: "Processor Utility" also rises with turbo speed and read about 4 points too high.
    eng.c_util = add_counter(q, r"\Processor Information(_Total)\% Processor Time");
    if eng.c_util.is_null() {
      eng.c_util = add_counter(q, r"\Processor(_Total)\% Processor Time");
    }
    eng.c_energy_pwr = add_counter(q, r"\Energy Meter(*)\Power");
    eng.c_esif_temp = add_counter(q, r"\EsifDeviceInformation(*)\Temperature");
    // Collect two samples separated by 90 ms so rate counters are fully primed on tick 1
    let _ = PdhCollectQueryData(q);
    thread::sleep(Duration::from_millis(90));
    let _ = PdhCollectQueryData(q);
  }
  eng
}

fn engine_mutex() -> &'static Mutex<SensorEngine> {
  ENGINE.get_or_init(|| unsafe { Mutex::new(init_engine()) })
}

unsafe fn utf16_ptr_to_lower(p: *const u16) -> String {
  if p.is_null() { return String::new(); }
  let mut len = 0usize;
  while len < 260 && *p.add(len) != 0 { len += 1; }
  String::from_utf16_lossy(std::slice::from_raw_parts(p, len)).to_ascii_lowercase()
}

unsafe fn read_pdh_scalar(counter: *mut c_void, flags: u32) -> Option<f64> {
  if counter.is_null() { return None; }
  let mut ctype: u32 = 0;
  let mut val = PdhFmtCounterValue::default();
  if PdhGetFormattedCounterValue(counter, flags, &mut ctype, &mut val) == 0
    && val.c_status <= 1
    && val.double_value.is_finite()
  {
    Some(val.double_value)
  } else {
    None
  }
}

unsafe fn read_pdh_array(counter: *mut c_void, flags: u32) -> Vec<(String, f64)> {
  if counter.is_null() { return Vec::new(); }
  let mut buf_sz: u32 = 0;
  let mut item_cnt: u32 = 0;
  let _ = PdhGetFormattedCounterArrayW(counter, flags, &mut buf_sz, &mut item_cnt, std::ptr::null_mut());
  if buf_sz == 0 || buf_sz > 2_000_000 { return Vec::new(); }
  let words = ((buf_sz as usize) + 15) / 8;
  let mut raw = vec![0u64; words];
  let st = PdhGetFormattedCounterArrayW(counter, flags, &mut buf_sz, &mut item_cnt, raw.as_mut_ptr() as *mut PdhFmtItemW);
  if st != 0 || item_cnt == 0 { return Vec::new(); }
  let items = std::slice::from_raw_parts(raw.as_ptr() as *const PdhFmtItemW, item_cnt as usize);
  let mut out = Vec::with_capacity(item_cnt as usize);
  for it in items {
    if it.fmt_value.c_status <= 1 && it.fmt_value.double_value.is_finite() {
      out.push((utf16_ptr_to_lower(it.sz_name), it.fmt_value.double_value));
    }
  }
  out
}

fn pick_package_watts(items: &[(String, f64)]) -> Option<f32> {
  let best = items
    .iter()
    .filter(|(name, _)| name.contains("pkg") || name.contains("cpu"))
    .map(|(_, mw)| (*mw / 1000.0) as f32)
    .fold(0.0f32, f32::max);
  if (0.8..=320.0).contains(&best) { Some(best) } else { None }
}

pub(crate) fn norm_raw_temp_to_celsius(v: f64) -> Option<f64> {
  let c = if (20.0..=108.0).contains(&v) { v }
    else if (293.0..=381.0).contains(&v) { v - 273.15 }
    else if (2930.0..=3810.0).contains(&v) { (v / 10.0) - 273.15 }
    else { return None; };
  if (20.0..=108.0).contains(&c) { Some(c) } else { None }
}

fn hottest_esif_cpu(items: &[(String, f64)]) -> Option<f64> {
  items
    .iter()
    .filter(|(name, _)| name.contains("cpu") || name.contains("proc") || name.contains("pkg") || name.contains("tcpu"))
    .filter_map(|(_, v)| norm_raw_temp_to_celsius(*v))
    .fold(None, |best: Option<f64>, c| Some(best.map_or(c, |b| b.max(c))))
}

unsafe fn shm_u32(base: *const u8, off: usize) -> u32 {
  u32::from_le_bytes([*base.add(off), *base.add(off + 1), *base.add(off + 2), *base.add(off + 3)])
}

unsafe fn shm_f32(base: *const u8, off: usize) -> f32 {
  let mut b = [0u8; 4];
  std::ptr::copy_nonoverlapping(base.add(off), b.as_mut_ptr(), 4);
  f32::from_le_bytes(b)
}

unsafe fn shm_f64(base: *const u8, off: usize) -> f64 {
  let mut b = [0u8; 8];
  std::ptr::copy_nonoverlapping(base.add(off), b.as_mut_ptr(), 8);
  f64::from_le_bytes(b)
}

unsafe fn shm_cstr_lower(base: *const u8, off: usize, max_len: usize) -> String {
  let slice = std::slice::from_raw_parts(base.add(off), max_len);
  let end = slice.iter().position(|&c| c == 0).unwrap_or(max_len);
  String::from_utf8_lossy(&slice[..end]).trim().to_ascii_lowercase()
}

// FIX #213/#228: stride-safe HWiNFO64 shared memory reader (extracts CPU Package Temp C, Power W, and Clock MHz)
unsafe fn read_hwinfo_shm() -> (Option<f64>, Option<f32>, Option<u32>) {
  let magic = u32::from_le_bytes(*b"HWiS");
  for name in [b"Global\\HWiNFO_SENS_SM2\0".as_slice(), b"Local\\HWiNFO_SENS_SM2\0".as_slice()] {
    let h = OpenFileMappingA(FILE_MAP_READ_ACCESS, 0, name.as_ptr());
    if h.is_null() { continue; }
    let hdr = MapViewOfFile(h, FILE_MAP_READ_ACCESS, 0, 0, 44);
    if hdr.is_null() {
      let _ = CloseHandle(h);
      continue;
    }
    let sig = shm_u32(hdr, 0);
    let off_s = shm_u32(hdr, 20) as usize;
    let sz_s = shm_u32(hdr, 24) as usize;
    let num_s = (shm_u32(hdr, 28) as usize).min(256);
    let off_r = shm_u32(hdr, 32) as usize;
    let sz_r = shm_u32(hdr, 36) as usize;
    let num_r = (shm_u32(hdr, 40) as usize).min(4096);
    let _ = UnmapViewOfFile(hdr);

    let end_s = off_s.saturating_add(sz_s.saturating_mul(num_s));
    let end_r = off_r.saturating_add(sz_r.saturating_mul(num_r));
    let total = end_s.max(end_r);
    if sig != magic || sz_r < 316 || total < 44 || total > 16 * 1024 * 1024 {
      let _ = CloseHandle(h);
      continue;
    }

    let base = MapViewOfFile(h, FILE_MAP_READ_ACCESS, 0, 0, total);
    if base.is_null() {
      let _ = CloseHandle(h);
      continue;
    }

    // Standard _HWiNFO_SENSORS_READING_ELEMENT is 316 bytes (Value at 284); if string buffers grew, Value is 32B from end
    let val_off_in_r = 284usize;
    let unit_off_in_r = 268usize;

    let mut sensors: Vec<String> = Vec::with_capacity(num_s);
    if sz_s >= 136 {
      for i in 0..num_s {
        let off = off_s + i * sz_s;
        if off + 136 <= total {
          sensors.push(shm_cstr_lower(base, off + 8, 128));
        }
      }
    }

    let mut best_temp: Option<(u8, f64)> = None;
    let mut best_pwr: Option<(u8, f32)> = None;
    let mut best_clk: u32 = 0;

    for i in 0..num_r {
      let off = off_r + i * sz_r;
      if off + val_off_in_r + 8 > total { break; }
      let t_kind = shm_u32(base, off);
      let s_idx = shm_u32(base, off + 4) as usize;
      let val = shm_f64(base, off + val_off_in_r);
      if !val.is_finite() { continue; }

      let s_name = sensors.get(s_idx).map(|s| s.as_str()).unwrap_or("");
      let is_gpu_or_disk = s_name.contains("gpu")
        || s_name.contains("nvidia")
        || s_name.contains("geforce")
        || s_name.contains("radeon")
        || s_name.contains("nvme")
        || s_name.contains("ssd")
        || s_name.contains("drive");
      if is_gpu_or_disk && !s_name.starts_with("cpu") { continue; }
      let is_cpu_sensor = s_name.contains("cpu")
        || s_name.contains("ryzen")
        || s_name.contains("intel")
        || s_name.contains("amd")
        || s_name.contains("dts")
        || s_name.contains("enhanced");

      if t_kind == 1 && (18.0..=112.0).contains(&val) {
        let lbl = shm_cstr_lower(base, off + 12, 128);
        if lbl.contains("distance") || lbl.contains("throttl") || lbl.contains("limit") || lbl.contains("gpu") {
          continue;
        }
        let prio = if lbl.contains("tctl/tdie") || lbl.contains("cpu package") || (is_cpu_sensor && lbl.contains("package")) {
          3
        } else if lbl.contains("core max") || lbl.contains("tdie") || lbl.contains("cpu die") || lbl.contains("tctl") {
          2
        } else if is_cpu_sensor && lbl.contains("cpu") {
          1
        } else {
          0
        };
        if prio > 0 && best_temp.map(|(p, _)| prio > p).unwrap_or(true) {
          best_temp = Some((prio, val));
        }
      } else if t_kind == 6 && is_cpu_sensor && (400.0..=6500.0).contains(&val) {
        let unit = shm_cstr_lower(base, off + unit_off_in_r, 16);
        let lbl = shm_cstr_lower(base, off + 12, 128);
        if unit.contains("mhz") && (lbl.contains("core") || lbl.contains("clock")) && !lbl.contains("bus") && !lbl.contains("ring") && !lbl.contains("fclk") && !lbl.contains("uclk") {
          best_clk = best_clk.max(val.round() as u32);
        }
      } else if t_kind == 5 && (0.5..=350.0).contains(&val) {
        let unit = shm_cstr_lower(base, off + unit_off_in_r, 16);
        if !unit.starts_with('w') { continue; }
        let lbl = shm_cstr_lower(base, off + 12, 128);
        if lbl.contains("gpu") || lbl.contains("limit") { continue; }
        let prio = if lbl.contains("cpu package power") || (is_cpu_sensor && lbl.contains("package power")) {
          2
        } else if is_cpu_sensor && (lbl.contains("cpu ppt") || lbl.contains("cpu power") || lbl.contains("package")) {
          1
        } else {
          0
        };
        if prio > 0 && best_pwr.map(|(p, _)| prio > p).unwrap_or(true) {
          best_pwr = Some((prio, val as f32));
        }
      }
    }

    let _ = UnmapViewOfFile(base);
    let _ = CloseHandle(h);
    if best_temp.is_some() || best_pwr.is_some() || best_clk > 0 {
      return (best_temp.map(|x| x.1), best_pwr.map(|x| x.1), if best_clk > 0 { Some(best_clk) } else { None });
    }
  }
  (None, None, None)
}

// FIX #228: read MSI Afterburner / RivaTuner MAHMSharedMemory when open
unsafe fn read_mahm_shm() -> (Option<f64>, Option<f32>, Option<u32>) {
  let h = OpenFileMappingA(FILE_MAP_READ_ACCESS, 0, b"MAHMSharedMemory\0".as_ptr());
  if h.is_null() { return (None, None, None); }
  let hdr = MapViewOfFile(h, FILE_MAP_READ_ACCESS, 0, 0, 32);
  if hdr.is_null() {
    let _ = CloseHandle(h);
    return (None, None, None);
  }
  let sig = shm_u32(hdr, 0);
  let hdr_sz = shm_u32(hdr, 8) as usize;
  let num_e = (shm_u32(hdr, 12) as usize).min(256);
  let sz_e = shm_u32(hdr, 16) as usize;
  let _ = UnmapViewOfFile(hdr);

  let magic_mahm = u32::from_be_bytes(*b"MAHM");
  let magic_le = u32::from_le_bytes(*b"MAHM");
  let total = hdr_sz.saturating_add(num_e.saturating_mul(sz_e));
  if (sig != magic_mahm && sig != magic_le) || sz_e < 1320 || total > 4 * 1024 * 1024 {
    let _ = CloseHandle(h);
    return (None, None, None);
  }
  let base = MapViewOfFile(h, FILE_MAP_READ_ACCESS, 0, 0, total);
  if base.is_null() {
    let _ = CloseHandle(h);
    return (None, None, None);
  }

  let mut cpu_temp: Option<f64> = None;
  let mut cpu_pwr: Option<f32> = None;
  let mut cpu_clk: Option<u32> = None;

  for i in 0..num_e {
    let off = hdr_sz + i * sz_e;
    if off + 1304 > total { break; }
    let name = shm_cstr_lower(base, off, 260);
    let data = shm_f32(base, off + 1300);
    if !data.is_finite() { continue; }
    if name == "cpu temperature" && (18.0..=112.0).contains(&data) {
      cpu_temp = Some(data as f64);
    } else if name == "cpu power" && (0.8..=320.0).contains(&data) {
      cpu_pwr = Some(data);
    } else if name == "cpu clock" && (400.0..=6500.0).contains(&data) {
      cpu_clk = Some(data.round() as u32);
    }
  }
  let _ = UnmapViewOfFile(base);
  let _ = CloseHandle(h);
  (cpu_temp, cpu_pwr, cpu_clk)
}

unsafe fn read_coretemp_shm_c() -> Option<f64> {
  for shm_name in [b"CoreTempMappingObjectEx\0".as_slice(), b"CoreTempMappingObject\0".as_slice()] {
    let h = OpenFileMappingA(FILE_MAP_READ_ACCESS, 0, shm_name.as_ptr());
    if h.is_null() { continue; }
    let base = MapViewOfFile(h, FILE_MAP_READ_ACCESS, 0, 0, 2700);
    let mut best: Option<f64> = None;
    if !base.is_null() {
      let tj_max = shm_u32(base, 1024) as f64;
      let core_cnt = shm_u32(base, 1536).min(128) as usize;
      let is_fahr = *base.add(2684) != 0;
      let is_delta = *base.add(2685) != 0;
      let readable = !is_delta || (!is_fahr && (60.0..=125.0).contains(&tj_max));
      if readable {
        for idx in 0..core_cnt {
          let mut t = f32::from_bits(shm_u32(base, 1544 + idx * 4)) as f64;
          if is_delta { t = tj_max - t; }
          else if is_fahr { t = (t - 32.0) * (5.0 / 9.0); }
          if t.is_finite() && (18.0..=112.0).contains(&t) {
            best = Some(best.map_or(t, |b| b.max(t)));
          }
        }
      }
      let _ = UnmapViewOfFile(base);
    }
    let _ = CloseHandle(h);
    if best.is_some() { return best; }
  }
  None
}

unsafe fn read_cpu_base_and_cur_mhz() -> (u32, u32) {
  let mut si: SystemInfo = std::mem::zeroed();
  GetSystemInfo(&mut si);
  let n_cpu = (si.num_processors as usize).clamp(1, 128);
  let mut ppi = vec![ProcessorPowerInfo::default(); n_cpu];
  let st = CallNtPowerInformation(
    11, std::ptr::null(), 0,
    ppi.as_mut_ptr() as *mut c_void,
    (n_cpu * std::mem::size_of::<ProcessorPowerInfo>()) as u32,
  );
  if st != 0 { return (0, 0); }
  let max_all = ppi.iter().map(|p| p.max_mhz).max().unwrap_or(0);
  let cur_all = ppi.iter().map(|p| p.current_mhz).max().unwrap_or(0);
  let first = ppi[0].max_mhz;
  (if first > 400 { first } else { max_all }, cur_all)
}

unsafe fn sample_cpu(eng: &mut SensorEngine, fallback_cpu_pct: u32, bridge: &oem_pizza::AsusEcTelemetry) -> CpuSnap {
  if !eng.pdh_query.is_null() {
    let _ = PdhCollectQueryData(eng.pdh_query);
  }

  let (nt_base_mhz, cur_mhz) = read_cpu_base_and_cur_mhz();
  let pdh_base_mhz = read_pdh_scalar(eng.c_base_freq, PDH_FMT_DOUBLE)
    .map(|v| v.round() as u32)
    .filter(|&m| (400..=6000).contains(&m))
    .unwrap_or(0);
  let base_mhz = if pdh_base_mhz > 0 { pdh_base_mhz } else { nt_base_mhz };

  let perf_pct = read_pdh_scalar(eng.c_perf, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100)
    .filter(|&p| (5.0..=230.0).contains(&p))
    .unwrap_or(0.0);

  let (hw_temp, hw_power, hw_clk) = read_hwinfo_shm();
  let (ab_temp, ab_power, ab_clk) = if hw_temp.is_none() || hw_power.is_none() {
    read_mahm_shm()
  } else {
    (None, None, None)
  };

  let clock_mhz = bridge.cpu_clock_mhz.or(hw_clk).or(ab_clk).unwrap_or_else(|| {
    if perf_pct > 5.0 && base_mhz > 0 {
      (((base_mhz as f64) * (perf_pct / 100.0)).round() as u32).clamp(400, 6200)
    } else {
      cur_mhz.clamp(0, 6200)
    }
  });

  let util_pct = read_pdh_scalar(eng.c_util, PDH_FMT_DOUBLE)
    .map(|v| (v.clamp(0.0, 100.0).round() as u32).min(100))
    .unwrap_or(fallback_cpu_pct);

  let fresh_power = bridge.cpu_power_w
    .or(hw_power)
    .or(ab_power)
    .or_else(|| pick_package_watts(&read_pdh_array(eng.c_energy_pwr, PDH_FMT_DOUBLE)));
  let power = eng.cpu_power.update(fresh_power);

  // FIX #228: hardware die / EC temperature priority (no fake 100C ACPI motherboard zones!)
  // FIX #287: the LibreHardwareMonitor value comes first when it is installed.
  let exact_temp = if bridge.cpu_exact { bridge.cpu_temp_c.map(f64::from) } else { None };
  let mut fresh_core = exact_temp
    .or(hw_temp)
    .or(ab_temp)
    .or_else(|| read_coretemp_shm_c())
    .or_else(|| bridge.cpu_temp_c.map(f64::from));

  if fresh_core.is_none() {
    if let Some(esif_c) = hottest_esif_cpu(&read_pdh_array(eng.c_esif_temp, PDH_FMT_DOUBLE)) {
      match eng.esif_first_seen {
        None => eng.esif_first_seen = Some(esif_c),
        Some(first) => if (first - esif_c).abs() > 0.15 { eng.esif_is_live = true; },
      }
      if eng.esif_is_live {
        fresh_core = Some(esif_c);
      }
    }
  }
  let temp = eng.core_temp.update(fresh_core.map(|t| t as f32));

  CpuSnap {
    util_pct,
    clock_mhz,
    base_mhz,
    power_w: power.unwrap_or(0.0),
    temp_c: temp.map(|t| t.round() as u32).unwrap_or(0),
    has_power: power.is_some(),
    has_temp: temp.is_some(),
    temp_is_zone: false,
    fps: 0,
    fps_1pct_low: 0,
    fps_is_game: false,
    fps_drawn: 0,
  }
}

pub fn sample_hardware_sync(fallback_cpu_pct: u32, poll_gpu: bool) -> (CpuSnap, Option<GpuRawSnap>) {
  LAST_INTEREST_SEC.store(now_epoch_sec(), Ordering::Relaxed);
  ensure_fps_worker();

  let asus_ec = oem_pizza::read_asus_ec_sensors();

  let mut guard = match engine_mutex().lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  let eng: &mut SensorEngine = &mut guard;

  let mut gpu_opt: Option<GpuRawSnap> = None;
  if poll_gpu {
    unsafe {
      if eng.nvml.is_none() && Instant::now() >= eng.nvml_next_try {
        eng.nvml = init_nvml();
        eng.nvml_next_try = Instant::now() + NVML_RETRY;
      }
      let snap = match eng.nvml.as_ref() {
        Some(nv) => sample_gpu(nv, asus_ec.gpu_temp_c),
        None => GpuRawSnap::default(),
      };
      if eng.nvml.is_some() && !snap.available {
        eng.nvml = None;
        eng.nvml_next_try = Instant::now() + NVML_RETRY;
      }
      gpu_opt = Some(snap);
    }
  }

  let recent = match eng.last_cpu.as_ref() {
    Some((at, snap)) if at.elapsed() < MIN_CPU_SAMPLE_GAP => Some(snap.clone()),
    _ => None,
  };
  let mut cpu = match recent {
    Some(snap) => snap,
    None => {
      let snap = unsafe { sample_cpu(eng, fallback_cpu_pct, &asus_ec) };
      eng.last_cpu = Some((Instant::now(), snap.clone()));
      snap
    }
  };
  // FIX #261/#289/#308: when --hw-bridge is running, let the elevated bridge own the single ETW session
  // instead of spawning a duplicate ETW supervisor in the UI process whenever game_fps is 0.
  let from_bridge = if asus_ec.game_fps > 0 { Some((asus_ec.game_fps, asus_ec.game_1pct_low)) } else { None };
  let game = if oem_pizza::is_hw_bridge_running() {
    from_bridge
  } else {
    from_bridge.or_else(|| crate::etw_fps::sample_etw_game_fps(true))
  };
  if let Some((drawn, low)) = game {
    // A screen cannot show more pictures than its refresh rate, so the HUD shows what is visible.
    let hz = active_monitor_refresh_hz();
    let shown = if hz > 0 && drawn > hz + 2 { hz } else { drawn };
    cpu.fps = shown;
    cpu.fps_1pct_low = low.min(shown);
    cpu.fps_drawn = drawn;
    cpu.fps_is_game = true;
  } else {
    cpu.fps = REAL_LIVE_FPS.load(Ordering::Relaxed);
    cpu.fps_1pct_low = REAL_LIVE_1PCT.load(Ordering::Relaxed);
    cpu.fps_is_game = false;
  }
  (cpu, gpu_opt)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn temperatures_and_power_use_the_right_units() {
    let near = |raw: f64, want: f64| norm_raw_temp_to_celsius(raw).map(|c| (c - want).abs() < 0.1).unwrap_or(false);
    assert!(near(74.2, 74.2));
    assert!(near(343.15, 70.0));
    assert!(near(3431.5, 70.0));
    for bad in [0.0, 2732.0, 4500.0, f64::NAN, f64::INFINITY] {
      assert!(norm_raw_temp_to_celsius(bad).is_none(), "accepted: {}", bad);
    }
    assert_eq!(hottest_esif_cpu(&[("cpu".to_string(), 60.0), ("battery".to_string(), 90.0)]), Some(60.0));
    assert_eq!(pick_package_watts(&[("rapl_pkg".to_string(), 45_000.0)]), Some(45.0));
  }
}
