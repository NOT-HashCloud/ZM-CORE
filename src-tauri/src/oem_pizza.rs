use crate::win_utils::{clean_command, wide_null, SYS32_POWERCFG, SYS32_SCHTASKS};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, WindowBuilder, WindowUrl};

const NO_WIN: u32 = 0x0800_0000;
const POWERSHELL_EXE: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
const SYS32_ICACLS: &str = r"C:\Windows\System32\icacls.exe";

const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
const KEY_READ_VAL: u32 = 0x20019;
const SWP_NOACTIVATE_BIT: u32 = 0x0010;
const FILE_ATTRIBUTE_NORMAL_VAL: u32 = 0x0000_0080;
const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;
const EVENT_MODIFY_STATE_ACCESS: u32 = 0x0002;
const ERROR_ALREADY_EXISTS_CODE: u32 = 183;
const ERROR_ACCESS_DENIED_CODE: u32 = 5;

const HW_BRIDGE_TASK_NAME: &str = "ZMCore_HwBridge";
const HW_BRIDGE_MUTEX_NAME: &str = "Local\\ZMCore.HwBridgeSingle";
const HW_BRIDGE_WAKE_EVENT: &str = "Local\\ZMCore.HwBridgeWake";
const HW_BRIDGE_DONE_EVENT: &str = "Local\\ZMCore.HwBridgeDone";
const MAIN_APP_MUTEX_NAME: &str = "Local\\ZMCore.SingleInstance";

#[repr(C)]
#[derive(Copy, Clone)]
struct Guid { d1: u32, d2: u16, d3: u16, d4: [u8; 8] }

// FIX #227: Windows 11 Base Balanced Scheme + Effective Power Overlay GUIDs (matching G-Helper PowerNative.cs)
const SCHEME_BALANCED_BASE: Guid = Guid { d1: 0x381b_4222, d2: 0xf694, d3: 0x41f0, d4: [0x96, 0x85, 0xff, 0x5b, 0xb2, 0x60, 0xdf, 0x2e] };
const OVERLAY_BETTER_BATTERY: Guid = Guid { d1: 0x961c_c777, d2: 0x2547, d3: 0x4f9d, d4: [0x81, 0x74, 0x7d, 0x86, 0x18, 0x1b, 0x8a, 0x7a] };
const OVERLAY_BALANCED: Guid = Guid { d1: 0, d2: 0, d3: 0, d4: [0; 8] };
const OVERLAY_BEST_PERFORMANCE: Guid = Guid { d1: 0xded5_74b5, d2: 0x45a0, d3: 0x4f42, d4: [0x87, 0x37, 0x46, 0x34, 0x5c, 0x09, 0xc2, 0x38] };

#[repr(C)]
#[derive(Default)]
struct SystemPowerStatus { ac_line_status: u8, battery_flag: u8, battery_life_percent: u8, system_status_flag: u8, battery_life_time: u32, battery_full_life_time: u32 }

#[repr(C)]
#[derive(Default)]
struct WinLocalTime { year: u16, month: u16, dow: u16, day: u16, hour: u16, min: u16, sec: u16, ms: u16 }

#[link(name = "advapi32")]
extern "system" {
  fn RegOpenKeyExW(h_key: isize, sub_key: *const u16, options: u32, sam: u32, phk: *mut isize) -> i32;
  fn RegQueryValueExW(h_key: isize, val_name: *const u16, res: *const u32, lp_type: *mut u32, lp_data: *mut u8, lpcb_data: *mut u32) -> i32;
  fn RegCloseKey(h_key: isize) -> i32;
  fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
    sddl: *const u16,
    rev: u32,
    sd: *mut *mut c_void,
    sd_size: *mut u32,
  ) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
  fn CreateFileW(name: *const u16, access: u32, share: u32, sec: *mut c_void, disp: u32, flags: u32, tmpl: *mut c_void) -> *mut c_void;
  fn DeviceIoControl(dev: *mut c_void, code: u32, in_b: *const c_void, in_sz: u32, out_b: *mut c_void, out_sz: u32, ret: *mut u32, ov: *mut c_void) -> i32;
  fn CloseHandle(h: *mut c_void) -> i32;
  fn GetSystemPowerStatus(sps: *mut SystemPowerStatus) -> i32;
  fn GetLastError() -> u32;
  fn GetLocalTime(st: *mut WinLocalTime);
  fn LoadLibraryW(name: *const u16) -> *mut c_void;
  fn FreeLibrary(h_mod: *mut c_void) -> i32;
  fn GetProcAddress(h_mod: *mut c_void, proc_name: *const u8) -> *const c_void;
  fn CreateMutexW(lp_mutex_attributes: *mut c_void, b_initial_owner: i32, lp_name: *const u16) -> *mut c_void;
  fn OpenMutexW(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u16) -> *mut c_void;
  fn CreateEventW(lp_event_attributes: *mut c_void, b_manual_reset: i32, b_initial_state: i32, lp_name: *const u16) -> *mut c_void;
  fn OpenEventW(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u16) -> *mut c_void;
  fn SetEvent(h_event: *mut c_void) -> i32;
  fn ResetEvent(h_event: *mut c_void) -> i32;
  fn WaitForSingleObject(h_handle: *mut c_void, dw_milliseconds: u32) -> u32;
  fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
}
#[link(name = "user32")]
extern "system" {
  fn SetWindowPos(hwnd: *mut c_void, after: *mut c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
}
#[link(name = "shell32")]
extern "system" {
  fn IsUserAnAdmin() -> i32;
  fn ShellExecuteW(hwnd: *mut c_void, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show_cmd: i32) -> isize;
}

#[derive(Serialize, Clone)]
pub struct OemPowerModeOption {
  pub id: String, pub label: String, pub desc: String,
  pub color: String, pub tier: String, pub lamp_note: String,
}

#[derive(Serialize, Clone)]
pub struct OemDeviceProfile {
  pub vendor_id: String, pub hardware_model: String, pub software_name: String,
  pub software_detected: bool, pub is_admin: bool, pub active_mode: String,
  pub modes: Vec<OemPowerModeOption>,
}

// FIX #228/#261/#262: live hardware sensor & ETW Game FPS snapshot shared directly or via --hw-bridge
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub(crate) struct AsusEcTelemetry {
  pub cpu_temp_c: Option<u32>,
  pub gpu_temp_c: Option<u32>,
  pub cpu_fan_rpm: Option<u32>,
  pub gpu_fan_rpm: Option<u32>,
  pub cpu_power_w: Option<f32>,
  pub cpu_clock_mhz: Option<u32>,
  pub cpu_exact: bool, // true when the temperature comes from LibreHardwareMonitor
  pub active_mode: String,
  pub game_fps: u32,
  pub game_1pct_low: u32,
  pub ts_ms: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct HwBridgeCmd {
  seq: u64,
  mode: String,
  stop_asus_services: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct HwBridgeReply {
  seq: u64,
  ok: bool,
  message: String,
  active_mode: String,
  ts_ms: u64,
}

static DETECT_LOGGED_ONCE: OnceLock<()> = OnceLock::new();
static POWER_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static BRIDGE_CMD_SEQ: AtomicU64 = AtomicU64::new(1);
static OSD_GEN: AtomicU64 = AtomicU64::new(0);
static ASUS_LAST_MODE: Mutex<String> = Mutex::new(String::new());
static MODE_CHANGE_LOCK: Mutex<()> = Mutex::new(());

fn is_process_admin() -> bool { unsafe { IsUserAnAdmin() != 0 } }

fn now_ms() -> u64 {
  SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn zmcore_appdata_dir() -> PathBuf {
  let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
  let dir = PathBuf::from(base).join("ZMCore");
  let _ = std::fs::create_dir_all(&dir);
  dir
}

fn write_json_atomic<T: Serialize>(path: &Path, val: &T) -> Result<(), String> {
  let bytes = serde_json::to_vec(val).map_err(|e| e.to_string())?;
  // The bridge runs as admin, so never follow a link planted in this user-writable folder.
  if let Some(dir) = path.parent() {
    let is_link = std::fs::symlink_metadata(dir).map(|m| m.file_type().is_symlink()).unwrap_or(true);
    if is_link {
      return Err("The ZM Core data folder is missing or is a link.".into());
    }
  }
  let tmp = path.with_extension("tmp");
  let _ = std::fs::remove_file(&tmp);
  {
    let mut f = OpenOptions::new()
      .write(true)
      .create_new(true)
      .open(&tmp)
      .map_err(|e| e.to_string())?;
    f.write_all(&bytes).map_err(|e| e.to_string())?;
    let _ = f.flush();
  }
  std::fs::rename(&tmp, path).map_err(|e| {
    let _ = std::fs::remove_file(&tmp);
    e.to_string()
  })
}

fn power_log(msg: &str) {
  let lock = POWER_LOG_LOCK.get_or_init(|| Mutex::new(()));
  let _guard = lock.lock().ok();
  let dir = zmcore_appdata_dir();
  let path = dir.join("power_log.txt");
  if let Ok(meta) = std::fs::metadata(&path) {
    if meta.len() > 65_536 {
      let _ = std::fs::rename(&path, dir.join("power_log.old.txt"));
    }
  }
  let mut st = WinLocalTime::default();
  unsafe { GetLocalTime(&mut st); }
  let line = format!(
    "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] {}\r\n",
    st.year, st.month, st.day, st.hour, st.min, st.sec, msg
  );
  if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
    let _ = f.write_all(line.as_bytes());
  }
}

fn reg_read_hklm_str(subkey: &str, value: &str) -> String {
  unsafe {
    let sk = wide_null(subkey);
    let vn = wide_null(value);
    let mut hk: isize = 0;
    if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sk.as_ptr(), 0, KEY_READ_VAL, &mut hk) != 0 || hk == 0 { return String::new(); }
    let mut dtype: u32 = 0;
    let mut buf = [0u16; 256];
    let mut cb: u32 = (buf.len() * 2) as u32;
    let st = RegQueryValueExW(hk, vn.as_ptr(), std::ptr::null(), &mut dtype, buf.as_mut_ptr() as *mut u8, &mut cb);
    RegCloseKey(hk);
    if st != 0 || cb < 2 { return String::new(); }
    let u16_len = (cb as usize / 2).min(buf.len());
    let end = buf[..u16_len].iter().position(|&c| c == 0).unwrap_or(u16_len);
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
  }
}

fn any_path_exists(paths: &[&str]) -> bool { paths.iter().any(|p| Path::new(p).exists()) }

fn is_on_battery() -> bool {
  let mut sps = SystemPowerStatus::default();
  unsafe { GetSystemPowerStatus(&mut sps) != 0 && sps.ac_line_status == 0 }
}

fn bios_summary_lower() -> (String, String) {
  let bios = r"HARDWARE\DESCRIPTION\System\BIOS";
  let mfg = reg_read_hklm_str(bios, "SystemManufacturer");
  let prod = reg_read_hklm_str(bios, "SystemProductName");
  let fam = reg_read_hklm_str(bios, "SystemFamily");
  let model = if !prod.is_empty() && prod != "System Product Name" {
    if !mfg.is_empty() && !prod.to_ascii_lowercase().contains(&mfg.to_ascii_lowercase()) { format!("{} {}", mfg, prod) } else { prod.clone() }
  } else if !fam.is_empty() { fam.clone() } else if !mfg.is_empty() { mfg.clone() } else { "Windows PC".into() };
  (format!("{} {} {}", mfg, prod, fam).to_ascii_lowercase(), model)
}

// FIX #274: strict ASUS TUF/ROG vs ProArt/Studiobook/VivoBook/ZenBook model classifier
pub(crate) fn is_asus_vivo_proart_model(all_model_low: &str) -> bool {
  (all_model_low.contains("proart")
    || all_model_low.contains("studiobook")
    || all_model_low.contains("vivobook")
    || all_model_low.contains("zenbook")
    || all_model_low.contains("expertbook"))
    && !all_model_low.contains("tuf")
    && !all_model_low.contains("rog")
}

// ======================= ASUS TUF / ROG / PROART FIRMWARE CLONE (FIX #227, #228, #274) =======================

const ASUS_IOCTL_ATKACPI: u32 = 0x0022_240C;
const ASUS_DSTS: u32 = 0x5354_5344;
const ASUS_DEVS: u32 = 0x5356_4544;
const ASUS_MODE_MAIN: u32 = 0x0012_0075; // TUF & ROG: 0 = Balanced/Performance, 1 = Turbo, 2 = Silent
const ASUS_MODE_VIVO: u32 = 0x0011_0019; // ProArt / VivoBook / ZenBook: 0 = Standard, 1 = Whisper, 2 = Performance, 3 = Full Speed
const ASUS_TEMP_CPU: u32 = 0x0012_0094;  // CPU Package Temp (C + 0x00010000)
const ASUS_TEMP_GPU: u32 = 0x0012_0097;  // GPU Temp (C + 0x00010000)
const ASUS_FAN_CPU: u32 = 0x0011_0013;   // CPU Fan (100 RPM units + 0x00010000)
const ASUS_FAN_GPU: u32 = 0x0011_0014;   // GPU Fan (100 RPM units + 0x00010000)
const ASUS_PRESENCE_BIT: u32 = 0x0001_0000;
const ASUS_UNSUPPORTED: u32 = 0xFFFF_FFFE;

// Same rule as G-Helper: the presence bit must be set and the value not negative.
fn asus_supported(r: &Result<u32, String>) -> bool {
  matches!(r, Ok(v) if (ASUS_PRESENCE_BIT..0x8000_0000).contains(v))
}

unsafe fn open_atkacpi_handle() -> Result<*mut c_void, u32> {
  let path = wide_null(r"\\.\ATKACPI");
  let h = CreateFileW(path.as_ptr(), 0xC000_0000, 3, std::ptr::null_mut(), 3, FILE_ATTRIBUTE_NORMAL_VAL, std::ptr::null_mut());
  if !h.is_null() && (h as isize) != -1 {
    return Ok(h);
  }
  let err1 = GetLastError();
  let h2 = CreateFileW(path.as_ptr(), 0, 3, std::ptr::null_mut(), 3, FILE_ATTRIBUTE_NORMAL_VAL, std::ptr::null_mut());
  if !h2.is_null() && (h2 as isize) != -1 {
    return Ok(h2);
  }
  Err(err1)
}

fn asus_acpi_call_16(method: u32, dev_id: u32, arg: u32) -> Result<u32, String> {
  unsafe {
    let h = open_atkacpi_handle().map_err(|e| format!("ATKACPI open err={}", e))?;
    let mut in_buf = [0u8; 16];
    in_buf[0..4].copy_from_slice(&method.to_le_bytes());
    in_buf[4..8].copy_from_slice(&8u32.to_le_bytes());
    in_buf[8..12].copy_from_slice(&dev_id.to_le_bytes());
    in_buf[12..16].copy_from_slice(&arg.to_le_bytes());

    let mut out_buf = [0u8; 16];
    let mut ret: u32 = 0;
    let ok = DeviceIoControl(
      h,
      ASUS_IOCTL_ATKACPI,
      in_buf.as_ptr() as *const c_void,
      in_buf.len() as u32,
      out_buf.as_mut_ptr() as *mut c_void,
      out_buf.len() as u32,
      &mut ret,
      std::ptr::null_mut(),
    );
    let err = if ok == 0 { GetLastError() } else { 0 };
    CloseHandle(h);
    if ok == 0 || ret < 4 {
      return Err(format!("IOCTL ok={} ret={} err={}", ok, ret, err));
    }
    Ok(u32::from_le_bytes([out_buf[0], out_buf[1], out_buf[2], out_buf[3]]))
  }
}

fn decode_asus_dsts_scalar(raw: u32) -> Option<u32> {
  if raw == ASUS_UNSUPPORTED || raw == 0xFFFF_FFFF {
    return None;
  }
  if raw >= ASUS_PRESENCE_BIT {
    Some(raw - ASUS_PRESENCE_BIT)
  } else {
    Some(raw)
  }
}

fn asus_read_live_mode_direct(vivo: bool) -> Option<String> {
  // FIX #284: TUF and ROG laptops accept a mode but do not report it back, so this value is not trusted there.
  if !vivo {
    return None;
  }
  let raw = asus_acpi_call_16(ASUS_DSTS, ASUS_MODE_VIVO, 0).ok()?;
  if !asus_supported(&Ok(raw)) {
    return None;
  }
  // Some models (ProArt) add extra flag bits, so only the low byte is the mode.
  let code = raw & 0xFF;
  let id = match code {
    0 => "balance",
    1 => "silent",
    2 => "turbo",
    3 => "fullspeed",
    _ => return None,
  };
  Some(id.to_string())
}

fn sample_asus_ec_direct(vivo: bool) -> AsusEcTelemetry {
  let cpu_temp_c = asus_acpi_call_16(ASUS_DSTS, ASUS_TEMP_CPU, 0)
    .ok()
    .and_then(decode_asus_dsts_scalar)
    .filter(|&c| (18..=115).contains(&c));
  let gpu_temp_c = asus_acpi_call_16(ASUS_DSTS, ASUS_TEMP_GPU, 0)
    .ok()
    .and_then(decode_asus_dsts_scalar)
    .filter(|&c| (18..=115).contains(&c));
  let cpu_fan_rpm = asus_acpi_call_16(ASUS_DSTS, ASUS_FAN_CPU, 0)
    .ok()
    .and_then(|r| if r >= ASUS_PRESENCE_BIT { decode_asus_dsts_scalar(r) } else { None })
    .filter(|&v| v <= 95)
    .map(|v| v * 100);
  let gpu_fan_rpm = asus_acpi_call_16(ASUS_DSTS, ASUS_FAN_GPU, 0)
    .ok()
    .and_then(|r| if r >= ASUS_PRESENCE_BIT { decode_asus_dsts_scalar(r) } else { None })
    .filter(|&v| v <= 95)
    .map(|v| v * 100);
  let active_mode = asus_read_live_mode_direct(vivo).unwrap_or_default();
  AsusEcTelemetry {
    cpu_temp_c,
    gpu_temp_c,
    cpu_fan_rpm,
    gpu_fan_rpm,
    active_mode,
    ts_ms: now_ms(),
    ..Default::default()
  }
}

// FIX #228/#261/#262: read ASUS EC, Lenovo WMI CPU/GPU temps, and elevated ETW Game FPS from --hw-bridge
pub(crate) fn read_asus_ec_sensors() -> AsusEcTelemetry {
  let (all_bios, _) = bios_summary_lower();
  let dir = zmcore_appdata_dir();
  let _ = std::fs::write(dir.join("hw_bridge_interest.txt"), now_ms().to_string());

  let bridge_snap = std::fs::read_to_string(dir.join("hw_bridge_telemetry.json"))
    .ok()
    .and_then(|raw| serde_json::from_str::<AsusEcTelemetry>(&raw).ok())
    .filter(|p| now_ms().saturating_sub(p.ts_ms) <= 6_000);

  if all_bios.contains("asus") {
    let vivo = is_asus_vivo_proart_model(&all_bios);
    let mut direct = sample_asus_ec_direct(vivo);
    if let Some(b) = bridge_snap {
      if direct.cpu_temp_c.is_none() { direct.cpu_temp_c = b.cpu_temp_c; }
      if direct.gpu_temp_c.is_none() { direct.gpu_temp_c = b.gpu_temp_c; }
      if direct.cpu_fan_rpm.is_none() { direct.cpu_fan_rpm = b.cpu_fan_rpm; }
      if direct.gpu_fan_rpm.is_none() { direct.gpu_fan_rpm = b.gpu_fan_rpm; }
      if direct.active_mode.is_empty() { direct.active_mode = b.active_mode; }
      if b.cpu_exact {
        direct.cpu_temp_c = b.cpu_temp_c;
        direct.cpu_exact = true;
      }
      direct.cpu_power_w = b.cpu_power_w;
      direct.cpu_clock_mhz = b.cpu_clock_mhz;
      direct.game_fps = b.game_fps;
      direct.game_1pct_low = b.game_1pct_low;
    }
    return direct;
  }

  bridge_snap.unwrap_or_default()
}

// FIX #227: modern CIM call (works on Windows 11 24H2/25H2 where deprecated Get-WmiObject fails)
fn asus_wmi_exists() -> bool {
  let script = "if (Get-CimInstance -Namespace root/wmi -ClassName AsusAtkWmi_WMNB -EA SilentlyContinue) { Write-Output '1' }";
  matches!(run_powershell(script), Ok(s) if s.trim() == "1")
}

fn asus_wmi_devs(dev_id: u32, ctrl_val: u32) -> Result<u32, String> {
  let script = format!(
    "$r = Invoke-CimMethod -Namespace root/wmi -ClassName AsusAtkWmi_WMNB -MethodName DEVS -Arguments @{{ Device_ID = [uint32]{}; Control_status = [uint32]{} }} -EA Stop; Write-Output $r.result",
    dev_id, ctrl_val
  );
  let txt = run_powershell(&script).map_err(|c| format!("CIM DEVS exit={}", c))?;
  txt.trim().parse::<u32>().map_err(|_| format!("CIM DEVS non-numeric='{}'", txt))
}

// FIX #227/#274: detect ASUS hardware even when running de-elevated and separate TUF/ROG vs ProArt/VivoBook
fn asus_firmware_kind(all_model_low: &str) -> Option<bool> {
  let model_is_vivo = is_asus_vivo_proart_model(all_model_low);

  let main_res = asus_acpi_call_16(ASUS_DSTS, ASUS_MODE_MAIN, 0);
  let vivo_res = asus_acpi_call_16(ASUS_DSTS, ASUS_MODE_VIVO, 0);

  if DETECT_LOGGED_ONCE.set(()).is_ok() {
    power_log(&format!(
      "ASUS detect admin={} model='{}' DSTS(0x00120075)={:?} DSTS(0x00110019)={:?}",
      is_process_admin(), all_model_low, main_res, vivo_res
    ));
  }

  if asus_supported(&main_res) && !asus_supported(&vivo_res) { return Some(false); }
  if asus_supported(&vivo_res) && !asus_supported(&main_res) { return Some(true); }
  if asus_supported(&main_res) && asus_supported(&vivo_res) { return Some(model_is_vivo); }

  let atk_exists = match unsafe { open_atkacpi_handle() } {
    Ok(h) => { unsafe { CloseHandle(h); } true }
    Err(code) => code == 5 || any_path_exists(&[
      r"C:\Windows\System32\drivers\AsIO3.sys",
      r"C:\Windows\System32\DriverStore\FileRepository",
      r"C:\Program Files\ASUS\ARMOURY CRATE Service",
    ]) && !reg_read_hklm_str(r"SYSTEM\CurrentControlSet\Services\AsusSAIO", "ImagePath").is_empty()
      || !reg_read_hklm_str(r"SYSTEM\CurrentControlSet\Services\ATKWMIACPIIO", "ImagePath").is_empty()
      || !reg_read_hklm_str(r"SYSTEM\CurrentControlSet\Services\ASUSOptimization", "ImagePath").is_empty(),
  };

  if atk_exists || asus_wmi_exists() {
    return Some(model_is_vivo);
  }
  None
}

fn asus_mode_pair(mode_id: &str, use_vivo_dev: bool) -> (u32, u32) {
  match (mode_id, use_vivo_dev) {
    ("silent", false) => (ASUS_MODE_MAIN, 2),
    ("turbo", false) => (ASUS_MODE_MAIN, 1),
    (_, false) => (ASUS_MODE_MAIN, 0),
    ("silent", true) => (ASUS_MODE_VIVO, 1),
    ("turbo", true) => (ASUS_MODE_VIVO, 2),
    ("fullspeed", true) => (ASUS_MODE_VIVO, 3),
    (_, true) => (ASUS_MODE_VIVO, 0),
  }
}

fn sync_windows_balanced_and_overlay(mode_id: &str) -> (bool, bool) {
  let target_ov = match mode_id {
    "silent" | "quiet" => &OVERLAY_BETTER_BATTERY,
    "turbo" | "performance" | "fullspeed" => &OVERLAY_BEST_PERFORMANCE,
    _ => &OVERLAY_BALANCED,
  };
  unsafe {
    let dll = wide_null("powrprof.dll");
    let h = LoadLibraryW(dll.as_ptr());
    if h.is_null() {
      return (false, false);
    }
    let mut base_ok = false;
    let sym_base = GetProcAddress(h, b"PowerSetActiveScheme\0".as_ptr());
    if !sym_base.is_null() {
      let set_base: unsafe extern "system" fn(isize, *const Guid) -> u32 = std::mem::transmute(sym_base);
      base_ok = set_base(0, &SCHEME_BALANCED_BASE as *const Guid) == 0;
    } else if active_plan_guid().as_deref() != Some("381b4222-f694-41f0-9685-ff5bb260df2e") {
      base_ok = powercfg(&["/setactive", "381b4222-f694-41f0-9685-ff5bb260df2e"]).is_some();
    }

    let sym_ov = GetProcAddress(h, b"PowerSetActiveOverlayScheme\0".as_ptr());
    let ov_ok = if !sym_ov.is_null() {
      let set_ov: unsafe extern "system" fn(*const Guid) -> u32 = std::mem::transmute(sym_ov);
      set_ov(target_ov as *const Guid) == 0
    } else {
      false
    };
    FreeLibrary(h);
    (base_ok, ov_ok)
  }
}

// FIX #227/#274: strict ASUS mode switch — never pokes VivoBook 0x00110019 on TUF or TUF 0x00120075 on ProArt
fn asus_apply_direct(mode_id: &str, vivo_hint: bool) -> Result<bool, String> {
  let on_bat = is_on_battery();
  let (base_ok, ov_ok) = sync_windows_balanced_and_overlay(mode_id);

  let main_dsts = asus_acpi_call_16(ASUS_DSTS, ASUS_MODE_MAIN, 0);
  let vivo_dsts = asus_acpi_call_16(ASUS_DSTS, ASUS_MODE_VIVO, 0);
  let acpi_answered = main_dsts.is_ok() || vivo_dsts.is_ok();
  let mut attempts: Vec<String> = vec![format!("DSTS main={:?} vivo={:?}", main_dsts, vivo_dsts)];

  let dev_order: Vec<bool> = if asus_supported(&main_dsts) && !asus_supported(&vivo_dsts) {
    vec![false]
  } else if asus_supported(&vivo_dsts) && !asus_supported(&main_dsts) {
    vec![true]
  } else {
    vec![vivo_hint]
  };

  let mut accepted = false;
  let mut confirmed = false;
  let mut readback: Option<String> = None;

  'devices: for &use_vivo in &dev_order {
    let (dev, val) = asus_mode_pair(mode_id, use_vivo);
    for attempt in 1..=2u64 {
      match asus_acpi_call_16(ASUS_DEVS, dev, val) {
        Ok(code) => {
          std::thread::sleep(Duration::from_millis(150 * attempt));
          let rb = asus_read_live_mode_direct(use_vivo);
          attempts.push(format!("DEVS(0x{:08X},{})->0x{:08X} readback={:?}", dev, val, code, rb));
          let matches_mode = rb.as_deref() == Some(mode_id);
          let no_readback = rb.is_none();
          if rb.is_some() { readback = rb; }
          if matches_mode || (code == 1 && no_readback) {
            accepted = true;
            // TUF and ROG only answer "accepted", so that answer is the confirmation.
            confirmed = matches_mode || !use_vivo;
            break 'devices;
          }
        }
        Err(e) => {
          attempts.push(format!("DEVS(0x{:08X},{}) ERR({})", dev, val, e));
          break;
        }
      }
    }
  }

  if !accepted && !acpi_answered {
    let (dev, val) = asus_mode_pair(mode_id, vivo_hint);
    let res = asus_wmi_devs(dev, val);
    attempts.push(format!("WMI(0x{:08X},{})->{:?}", dev, val, res));
    if matches!(res, Ok(1)) {
      accepted = true;
    }
  }

  power_log(&format!(
    "ASUS apply mode='{}' bat={} base_bal={} overlay={} accepted={} readback={:?} [{}]",
    mode_id, on_bat, base_ok, ov_ok, accepted, readback, attempts.join("; ")
  ));

  if accepted { return Ok(confirmed); }
  if matches!(mode_id, "turbo" | "fullspeed") && on_bat {
    return Err("Plug in the charger to use this mode.".into());
  }
  if let Some(cur) = readback {
    return Err(format!("The laptop stayed in {} mode. See power_log.txt.", cur));
  }
  Err("ASUS fan firmware did not accept the switch. Check %APPDATA%\\ZMCore\\power_log.txt.".into())
}

// ======================= POWER MODES & SENSORS: LENOVO FIRMWARE (FIX #262) =======================

fn run_powershell(script: &str) -> Result<String, i32> {
  let out = clean_command(POWERSHELL_EXE)
    .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
    .creation_flags(NO_WIN)
    .output()
    .map_err(|_| -1)?;
  if out.status.success() {
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
  } else {
    Err(out.status.code().unwrap_or(-1))
  }
}

fn lenovo_read_mode() -> Option<u32> {
  let script = "$g = Get-CimInstance -Namespace root/wmi -ClassName LENOVO_GAMEZONE_DATA -EA Stop; \
    $r = Invoke-CimMethod -InputObject $g -MethodName GetSmartFanMode -EA Stop; Write-Output $r.Data";
  run_powershell(script).ok()?.parse::<u32>().ok()
}

// FIX #308: check instant Lenovo driver registry keys first instead of spawning a cold powershell.exe
fn lenovo_has_driver() -> bool {
  !reg_read_hklm_str(r"SYSTEM\CurrentControlSet\Services\AcpiVPC", "ImagePath").is_empty()
    || !reg_read_hklm_str(r"SYSTEM\CurrentControlSet\Services\EnergyDrv", "ImagePath").is_empty()
    || lenovo_read_mode().is_some()
}

// FIX #262: warm persistent PowerShell CIM pipe inside --hw-bridge so Lenovo CPU/GPU temps read in <5ms with 0 process-spawn churn
struct LenovoWarmWorker {
  child: Child,
  stdin: ChildStdin,
  stdout: BufReader<ChildStdout>,
}

impl LenovoWarmWorker {
  fn spawn() -> Option<Self> {
    let ps_loop = "$ErrorActionPreference='SilentlyContinue'; \
      $g=Get-CimInstance -Namespace root/wmi -ClassName LENOVO_GAMEZONE_DATA; \
      while(($l=[Console]::In.ReadLine()) -ne $null){ \
        if($l -eq 'QUIT'){break}; \
        $c=0;$u=0;$m=0; \
        if($g){ \
          $rc=Invoke-CimMethod -InputObject $g -MethodName GetCPUTemp; if($rc -and $rc.Data){$c=[int]$rc.Data}; \
          $rg=Invoke-CimMethod -InputObject $g -MethodName GetGPUTemp; if($rg -and $rg.Data){$u=[int]$rg.Data}; \
          $rm=Invoke-CimMethod -InputObject $g -MethodName GetSmartFanMode; if($rm -and $rm.Data){$m=[int]$rm.Data}; \
        }; \
        [Console]::Out.WriteLine(\"$c,$u,$m\"); \
        [Console]::Out.Flush(); \
      }";
    let mut child = clean_command(POWERSHELL_EXE)
      .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps_loop])
      .creation_flags(NO_WIN)
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::null())
      .spawn()
      .ok()?;
    crate::security::assign_child_to_worker_job(&child);
    let stdin = child.stdin.take()?;
    let stdout = BufReader::new(child.stdout.take()?);
    Some(Self { child, stdin, stdout })
  }

  fn sample(&mut self) -> Option<(Option<u32>, Option<u32>, String)> {
    if self.stdin.write_all(b"S\n").is_err() || self.stdin.flush().is_err() {
      return None;
    }
    let mut line = String::new();
    if self.stdout.read_line(&mut line).unwrap_or(0) == 0 {
      return None;
    }
    let mut parts = line.trim().split(',');
    let cpu = parts.next().and_then(|s| s.parse::<u32>().ok()).filter(|&v| (18..=118).contains(&v));
    let gpu = parts.next().and_then(|s| s.parse::<u32>().ok()).filter(|&v| (18..=115).contains(&v));
    let mode = match parts.next().and_then(|s| s.parse::<u32>().ok()) {
      Some(1) => "quiet".to_string(),
      Some(2) => "balance".to_string(),
      Some(3) => "performance".to_string(),
      _ => String::new(),
    };
    Some((cpu, gpu, mode))
  }

  fn shutdown(&mut self) {
    let _ = self.stdin.write_all(b"QUIT\n");
    let _ = self.stdin.flush();
    let _ = self.child.kill();
    let _ = self.child.wait();
  }
}

fn lenovo_apply_direct(mode_id: &str) -> Result<(), String> {
  let value = match mode_id { "quiet" => 1, "performance" => 3, _ => 2 };
  if value == 3 && is_on_battery() {
    return Err("Plug in the charger to use Performance mode.".into());
  }
  let _ = sync_windows_balanced_and_overlay(mode_id);
  let script = format!(
    "$g = Get-CimInstance -Namespace root/wmi -ClassName LENOVO_GAMEZONE_DATA -EA Stop; \
     Invoke-CimMethod -InputObject $g -MethodName SetSmartFanMode -Arguments @{{ Data = [uint32]{0} }} -EA Stop | Out-Null; \
     for ($i = 0; $i -lt 6; $i++) {{ Start-Sleep -Milliseconds 100; \
     $now = (Invoke-CimMethod -InputObject $g -MethodName GetSmartFanMode -EA Stop).Data; \
     if ([uint32]$now -eq [uint32]{0}) {{ exit 0 }} }}; exit 2",
    value
  );
  match run_powershell(&script) {
    Ok(_) => Ok(()),
    Err(2) => Err("The laptop did not switch modes. Check that the charger is plugged in.".into()),
    Err(_) => Err("The Lenovo power driver did not answer.".into()),
  }
}

// ======================= POWER MODES: WINDOWS POWER PLANS =======================

struct PlanDef {
  mode: &'static str,
  template: &'static str,
  zm_copy: &'static str,
  name: &'static str,
}

const PLANS: [PlanDef; 4] = [
  PlanDef { mode: "silent", template: "a1841308-3541-4fab-bc81-f71556f20b4a", zm_copy: "5a4d0001-434f-4552-8a4d-5a4d434f5245", name: "Power saver" },
  PlanDef { mode: "balance", template: "381b4222-f694-41f0-9685-ff5bb260df2e", zm_copy: "5a4d0002-434f-4552-8a4d-5a4d434f5245", name: "Balanced" },
  PlanDef { mode: "performance", template: "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c", zm_copy: "5a4d0003-434f-4552-8a4d-5a4d434f5245", name: "High performance" },
  PlanDef { mode: "turbo", template: "e9a42b02-d5df-448d-aa00-03f14749eb61", zm_copy: "5a4d0004-434f-4552-8a4d-5a4d434f5245", name: "Ultimate Performance" },
];

fn powercfg(args: &[&str]) -> Option<String> {
  let out = clean_command(SYS32_POWERCFG).args(args).creation_flags(NO_WIN).output().ok()?;
  if out.status.success() { Some(String::from_utf8_lossy(&out.stdout).to_ascii_lowercase()) } else { None }
}

fn is_guid(t: &str) -> bool {
  t.len() == 36
    && t.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

fn guids_in(text: &str) -> Vec<String> {
  text.split_whitespace().filter(|t| is_guid(t)).map(|t| t.to_string()).collect()
}

fn active_plan_guid() -> Option<String> {
  guids_in(&powercfg(&["/getactivescheme"])?).into_iter().next()
}

fn find_or_make_plan(def: &PlanDef) -> Result<String, String> {
  let listed = guids_in(&powercfg(&["/list"]).ok_or("Windows did not list its power plans.")?);
  for id in [def.template, def.zm_copy] {
    if listed.iter().any(|g| g == id) { return Ok(id.to_string()); }
  }
  let missing = format!("This PC does not offer the {} power plan.", def.name);
  if powercfg(&["/duplicatescheme", def.template, def.zm_copy]).is_none() { return Err(missing); }
  let _ = powercfg(&["/changename", def.zm_copy, &format!("{} (ZM Core)", def.name)]);
  let listed = guids_in(&powercfg(&["/list"]).unwrap_or_default());
  if listed.iter().any(|g| g == def.zm_copy) { Ok(def.zm_copy.to_string()) } else { Err(missing) }
}

fn plan_apply(mode_id: &str) -> Result<(), String> {
  let (_, ov_ok) = sync_windows_balanced_and_overlay(mode_id);
  let def = PLANS.iter().find(|p| p.mode == mode_id).ok_or("Unknown power mode.")?;
  if let Ok(guid) = find_or_make_plan(def) {
    if powercfg(&["/setactive", &guid]).is_some() && active_plan_guid().as_deref() == Some(guid.as_str()) {
      return Ok(());
    }
  }
  if ov_ok {
    Ok(())
  } else {
    Err(format!("Windows refused to switch to the {} power plan.", def.name))
  }
}

fn plan_active_mode() -> String {
  let Some(active) = active_plan_guid() else { return String::new(); };
  PLANS
    .iter()
    .find(|p| p.template == active || p.zm_copy == active)
    .map(|p| p.mode.to_string())
    .unwrap_or_default()
}

// ======================= FIX #287: EXACT CPU SENSORS (LIBREHARDWAREMONITOR) =======================
// Only used when "Exact CPU sensors" was ticked in the installer. Otherwise the Windows and ASUS values stay in use.

const CPU_SENSOR_PS: &str = include_str!("cpu_sensor.ps1");

#[derive(Copy, Clone)]
struct CpuReading {
  temp_c: Option<u32>,
  power_w: Option<f32>,
  clock_mhz: Option<u32>,
}

static CPU_READING: Mutex<Option<(Instant, CpuReading)>> = Mutex::new(None);

fn fresh_cpu_reading() -> Option<CpuReading> {
  let saved = *CPU_READING.lock().ok()?;
  saved.filter(|(at, _)| at.elapsed() <= Duration::from_secs(5)).map(|(_, reading)| reading)
}

// ZM Core writes the time into this file while someone is looking at the sensors.
fn is_interest_fresh(file: &Path) -> bool {
  std::fs::read_to_string(file)
    .ok()
    .and_then(|s| s.trim().parse::<u64>().ok())
    .map(|ts| now_ms().saturating_sub(ts) <= 6_000)
    .unwrap_or(false)
}

fn parse_cpu_reading(line: &str) -> Option<CpuReading> {
  let mut numbers = line.split(',').map(|n| n.trim().parse::<u32>().ok());
  let (temp, power, clock) = (numbers.next()??, numbers.next()??, numbers.next()??);
  Some(CpuReading {
    temp_c: Some(temp).filter(|t| (18..=115).contains(t)),
    power_w: Some(power as f32 / 10.0).filter(|w| (0.5..=350.0).contains(w)),
    clock_mhz: Some(clock).filter(|m| (400..=6500).contains(m)),
  })
}

fn start_cpu_sensor_thread(
  interest_file: PathBuf,
  stop_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Option<std::thread::JoinHandle<()>> {
  let dll = std::env::current_exe()
    .ok()
    .and_then(|exe| exe.parent().map(|dir| dir.join("sensors").join("LibreHardwareMonitorLib.dll")))
    .filter(|dll| dll.is_file())?;
  Some(std::thread::spawn(move || {
    while !is_interest_fresh(&interest_file) {
      if stop_flag.load(Ordering::Relaxed) {
        return;
      }
      std::thread::sleep(Duration::from_millis(500));
    }
    if stop_flag.load(Ordering::Relaxed) {
      return;
    }
    let Ok(mut child) = clean_command(POWERSHELL_EXE)
      .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", CPU_SENSOR_PS])
      .env("ZM_SENSOR_DLL", &dll)
      .creation_flags(NO_WIN)
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::null())
      .spawn()
    else {
      return;
    };
    // FIX #305: bind cpu_sensor.ps1 to the kill-on-close worker Job Object so an abrupt bridge kill
    // immediately releases LibreHardwareMonitorLib.dll, and send QUIT on normal daemon shutdown.
    crate::security::assign_child_to_worker_job(&child);
    let (Some(mut ask), Some(out)) = (child.stdin.take(), child.stdout.take()) else {
      let _ = child.kill();
      let _ = child.wait();
      return;
    };
    let mut answers = BufReader::new(out);
    let mut logged = false;
    while !stop_flag.load(Ordering::Relaxed) {
      if is_interest_fresh(&interest_file) {
        if ask.write_all(b"S\n").is_err() || ask.flush().is_err() {
          power_log("CPU sensors stopped answering");
          break;
        }
        let mut line = String::new();
        if answers.read_line(&mut line).unwrap_or(0) == 0 {
          power_log("CPU sensors stopped answering");
          break;
        }
        let Some(reading) = parse_cpu_reading(&line) else {
          power_log(&format!("CPU sensors failed: {}", line.trim()));
          break;
        };
        if !logged {
          logged = true;
          power_log(&format!("CPU sensors work: temperature,power x 10,clock = {}", line.trim()));
        }
        if let Ok(mut saved) = CPU_READING.lock() {
          *saved = Some((Instant::now(), reading));
        }
      }
      for _ in 0..4 {
        if stop_flag.load(Ordering::Relaxed) {
          break;
        }
        std::thread::sleep(Duration::from_millis(250));
      }
    }
    let _ = ask.write_all(b"QUIT\n");
    let _ = ask.flush();
    drop(ask);
    for _ in 0..10 {
      if matches!(child.try_wait(), Ok(Some(_))) {
        return;
      }
      std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
  }))
}

// ======================= HEADLESS ZERO-NETWORK HARDWARE BRIDGE (#231 / #232 / #261 / #262) =======================

fn is_valid_power_enum(s: &str) -> bool {
  matches!(s, "silent" | "balance" | "turbo" | "quiet" | "performance" | "fullspeed")
}

fn apply_hardware_mode_direct(mode_id: &str) -> Result<String, String> {
  if !is_valid_power_enum(mode_id) {
    return Err("Rejected unknown power mode enum.".into());
  }
  let d = detect_device();
  match d.backend {
    Backend::Asus { vivo } => {
      let confirmed = asus_apply_direct(mode_id, vivo)?;
      Ok(if confirmed { mode_id.to_string() } else { String::new() })
    }
    Backend::Lenovo => {
      lenovo_apply_direct(mode_id)?;
      Ok(mode_id.to_string())
    }
    Backend::Plans => {
      plan_apply(mode_id)?;
      Ok(mode_id.to_string())
    }
  }
}

#[repr(C)]
struct WinSecurityAttributes {
  n_length: u32,
  lp_security_descriptor: *mut c_void,
  b_inherit_handle: i32,
}

// FIX #312: grant Interactive Users (S-1-5-4) SYNCHRONIZE + EVENT_MODIFY_STATE at Medium Integrity (ME)
// so non-admin ZM-Core.exe can detect and wake the elevated --hw-bridge without falling back to a UAC prompt.
struct BridgeSecAttrs {
  sa: WinSecurityAttributes,
}

impl BridgeSecAttrs {
  fn for_interactive_users() -> Option<Self> {
    let sddl = wide_null("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00100002;;;IU)S:(ML;;NW;;;ME)");
    let mut sd: *mut c_void = std::ptr::null_mut();
    let ok = unsafe {
      ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, std::ptr::null_mut())
    };
    if ok == 0 || sd.is_null() {
      return None;
    }
    Some(Self {
      sa: WinSecurityAttributes {
        n_length: std::mem::size_of::<WinSecurityAttributes>() as u32,
        lp_security_descriptor: sd,
        b_inherit_handle: 0,
      },
    })
  }

  fn as_mut_ptr(&mut self) -> *mut c_void {
    &mut self.sa as *mut WinSecurityAttributes as *mut c_void
  }
}

impl Drop for BridgeSecAttrs {
  fn drop(&mut self) {
    if !self.sa.lp_security_descriptor.is_null() {
      unsafe {
        let _ = LocalFree(self.sa.lp_security_descriptor);
      }
      self.sa.lp_security_descriptor = std::ptr::null_mut();
    }
  }
}

fn is_named_mutex_held(name: &str) -> bool {
  let w = wide_null(name);
  let h = unsafe { OpenMutexW(SYNCHRONIZE_ACCESS, 0, w.as_ptr()) };
  if h.is_null() {
    // ERROR_ACCESS_DENIED proves an elevated holder owns the mutex even before an ACL refresh.
    unsafe { GetLastError() == ERROR_ACCESS_DENIED_CODE }
  } else {
    unsafe { CloseHandle(h); }
    true
  }
}

pub(crate) fn is_hw_bridge_running() -> bool {
  is_named_mutex_held(HW_BRIDGE_MUTEX_NAME)
}

fn register_hw_bridge_scheduled_task() -> Result<(), String> {
  let exe = std::env::current_exe().map_err(|e| e.to_string())?;
  let low = exe.to_string_lossy().to_ascii_lowercase();
  // An admin task must never point at a folder that normal programs can write to.
  if !low.starts_with(r"c:\program files\") && !low.starts_with(r"c:\program files (x86)\") {
    power_log(&format!("Bridge not registered: {} is outside Program Files", exe.display()));
    return Err("Install ZM Core with the installer to enable the hardware bridge.".into());
  }
  let tr_arg = format!("\"{}\" --hw-bridge", exe.display());
  let out = clean_command(SYS32_SCHTASKS)
    .args(["/Create", "/F", "/TN", HW_BRIDGE_TASK_NAME, "/SC", "ONLOGON", "/RL", "HIGHEST", "/TR", &tr_arg])
    .creation_flags(NO_WIN)
    .output()
    .map_err(|e| e.to_string())?;
  if !out.status.success() {
    return Err("schtasks /Create failed for ZMCore_HwBridge.".into());
  }
  let battery_fix = format!(
    "$t = Get-ScheduledTask -TaskName {} -EA Stop; \
     $t.Settings.DisallowStartIfOnBatteries = $false; \
     $t.Settings.StopIfGoingOnBatteries = $false; \
     $t.Settings.ExecutionTimeLimit = 'PT0S'; \
     Set-ScheduledTask -InputObject $t -EA Stop | Out-Null",
    HW_BRIDGE_TASK_NAME
  );
  if let Err(code) = run_powershell(&battery_fix) {
    power_log(&format!("Bridge battery settings failed, exit={}", code));
  }
  let task_file = r"C:\Windows\System32\Tasks\ZMCore_HwBridge";
  if Path::new(SYS32_ICACLS).is_file() && Path::new(task_file).is_file() {
    let _ = clean_command(SYS32_ICACLS)
      .args([task_file, "/grant", "*S-1-5-4:(RX)"])
      .creation_flags(NO_WIN)
      .output();
  }
  let _ = clean_command(SYS32_SCHTASKS)
    .args(["/Run", "/TN", HW_BRIDGE_TASK_NAME])
    .creation_flags(NO_WIN)
    .output();
  power_log("Registered and started ZMCore_HwBridge scheduled task");
  Ok(())
}

fn run_hw_bridge_daemon_loop() {
  let mut sec_attrs = BridgeSecAttrs::for_interactive_users();
  let sa_ptr = sec_attrs
    .as_mut()
    .map(|s| s.as_mut_ptr())
    .unwrap_or(std::ptr::null_mut());
  let m_name = wide_null(HW_BRIDGE_MUTEX_NAME);
  let h_mutex = unsafe { CreateMutexW(sa_ptr, 0, m_name.as_ptr()) };
  if h_mutex.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS_CODE {
    if !h_mutex.is_null() { unsafe { CloseHandle(h_mutex); } }
    return;
  }

  let w_wake = wide_null(HW_BRIDGE_WAKE_EVENT);
  let w_done = wide_null(HW_BRIDGE_DONE_EVENT);
  let h_wake = unsafe { CreateEventW(sa_ptr, 0, 0, w_wake.as_ptr()) };
  let h_done = unsafe { CreateEventW(sa_ptr, 1, 0, w_done.as_ptr()) };
  drop(sec_attrs);

  let dir = zmcore_appdata_dir();
  let cmd_path = dir.join("hw_bridge_cmd.json");
  let rep_path = dir.join("hw_bridge_reply.json");
  let tel_path = dir.join("hw_bridge_telemetry.json");
  let int_path = dir.join("hw_bridge_interest.txt");

  let (all_bios, _) = bios_summary_lower();
  let is_asus = all_bios.contains("asus");
  let is_lenovo = all_bios.contains("lenovo");
  let vivo = is_asus_vivo_proart_model(&all_bios);
  let mut lenovo_worker: Option<LenovoWarmWorker> = None;
  let mut lenovo_retry_at = Instant::now();
  let cpu_stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
  let cpu_thread = start_cpu_sensor_thread(int_path.clone(), cpu_stop.clone());

  let mut last_seq: u64 = std::fs::read_to_string(&rep_path)
    .ok()
    .and_then(|s| serde_json::from_str::<HwBridgeReply>(&s).ok())
    .map(|r| r.seq)
    .filter(|&s| s <= now_ms().saturating_mul(10).saturating_add(100))
    .unwrap_or(0);
  let mut orphan_since: Option<Instant> = None;
  let mut last_tel_write = Instant::now() - Duration::from_secs(10);

  loop {
    if let Ok(raw_cmd) = std::fs::read_to_string(&cmd_path) {
      if let Ok(cmd) = serde_json::from_str::<HwBridgeCmd>(&raw_cmd) {
        if cmd.seq > last_seq {
          last_seq = cmd.seq;
          let rep = if cmd.mode.is_empty() {
            HwBridgeReply { seq: cmd.seq, ok: true, message: "OK".into(), active_mode: String::new(), ts_ms: now_ms() }
          } else {
            match apply_hardware_mode_direct(cmd.mode.trim()) {
              Ok(act) => HwBridgeReply { seq: cmd.seq, ok: true, message: "Applied".into(), active_mode: act, ts_ms: now_ms() },
              Err(err) => HwBridgeReply { seq: cmd.seq, ok: false, message: err, active_mode: String::new(), ts_ms: now_ms() },
            }
          };
          let _ = write_json_atomic(&rep_path, &rep);
          if !h_done.is_null() {
            unsafe { SetEvent(h_done); }
          }
        }
      }
    }

    let interest_fresh = is_interest_fresh(&int_path);
    let tel_gap = if interest_fresh { Duration::from_millis(850) } else { Duration::from_millis(3000) };

    if last_tel_write.elapsed() >= tel_gap {
      last_tel_write = Instant::now();
      let (game_fps, game_1pct_low) = crate::etw_fps::sample_etw_game_fps(interest_fresh).unwrap_or((0, 0));

      let mut snap = if is_asus {
        sample_asus_ec_direct(vivo)
      } else if is_lenovo {
        // FIX #308: keep one warm Lenovo CIM pipe alive instead of spawning cold powershell.exe every 3 seconds
        if lenovo_worker.is_none() && Instant::now() >= lenovo_retry_at {
          lenovo_worker = LenovoWarmWorker::spawn();
          if lenovo_worker.is_none() {
            lenovo_retry_at = Instant::now() + Duration::from_secs(30);
          }
        }
        let mut sampled = None;
        if let Some(ref mut w) = lenovo_worker {
          sampled = w.sample();
          if sampled.is_none() {
            w.shutdown();
          }
        }
        if sampled.is_none() && lenovo_worker.is_some() {
          lenovo_worker = None;
          lenovo_retry_at = Instant::now() + Duration::from_secs(30);
        }
        let (cpu_temp_c, gpu_temp_c, active_mode) = sampled.unwrap_or((None, None, String::new()));
        AsusEcTelemetry {
          cpu_temp_c,
          gpu_temp_c,
          active_mode,
          ts_ms: now_ms(),
          ..Default::default()
        }
      } else {
        AsusEcTelemetry { ts_ms: now_ms(), ..Default::default() }
      };

      if let Some(exact) = fresh_cpu_reading() {
        if exact.temp_c.is_some() {
          snap.cpu_temp_c = exact.temp_c;
          snap.cpu_exact = true;
        }
        snap.cpu_power_w = exact.power_w;
        snap.cpu_clock_mhz = exact.clock_mhz;
      }
      snap.game_fps = game_fps;
      snap.game_1pct_low = game_1pct_low;
      snap.ts_ms = now_ms();
      let _ = write_json_atomic(&tel_path, &snap);
    }

    // Exit automatically 12 seconds after main ZM-Core.exe quits so zero daemon remains running
    if is_named_mutex_held(MAIN_APP_MUTEX_NAME) {
      orphan_since = None;
    } else {
      let since = *orphan_since.get_or_insert_with(Instant::now);
      if since.elapsed() >= Duration::from_secs(12) {
        break;
      }
    }

    if !h_wake.is_null() {
      unsafe { WaitForSingleObject(h_wake, 850); }
    } else {
      std::thread::sleep(Duration::from_millis(850));
    }
  }

  cpu_stop.store(true, Ordering::SeqCst);
  if let Some(h) = cpu_thread {
    let _ = h.join();
  }
  if let Some(mut w) = lenovo_worker {
    w.shutdown();
  }
  crate::etw_fps::stop_etw_session_now();
  if !h_wake.is_null() { unsafe { CloseHandle(h_wake); } }
  if !h_done.is_null() { unsafe { CloseHandle(h_done); } }
  unsafe { CloseHandle(h_mutex); }
}

// Intercepts `--hw-bridge` and `--setup-hw-bridge` at the very start of main() before Tauri initializes.
pub fn maybe_run_cli_hardware_helper() -> bool {
  let args: Vec<String> = std::env::args().skip(1).collect();
  let Some(first) = args.first().map(|s| s.as_str()) else {
    return false;
  };
  if first == "--hw-bridge" {
    run_hw_bridge_daemon_loop();
    return true;
  }
  if first == "--setup-hw-bridge" {
    let _ = register_hw_bridge_scheduled_task();
    if let Some(initial_mode) = args.get(1).map(|s| s.trim()) {
      if is_valid_power_enum(initial_mode) {
        let dir = zmcore_appdata_dir();
        let rep = match apply_hardware_mode_direct(initial_mode) {
          Ok(act) => HwBridgeReply { seq: 0, ok: true, message: "Applied".into(), active_mode: act, ts_ms: now_ms() },
          Err(err) => HwBridgeReply { seq: 0, ok: false, message: err, active_mode: String::new(), ts_ms: now_ms() },
        };
        let _ = write_json_atomic(&dir.join("hw_bridge_reply.json"), &rep);
      }
    }
    return true;
  }
  false
}

pub fn start_hw_bridge_if_needed() {
  let (_, model) = bios_summary_lower();
  power_log(&format!(
    "ZM Core {} started admin={} bridge={} model='{}' folder='{}'",
    env!("CARGO_PKG_VERSION"), is_process_admin(), is_named_mutex_held(HW_BRIDGE_MUTEX_NAME), model,
    zmcore_appdata_dir().display()
  ));
  if is_process_admin() || is_named_mutex_held(HW_BRIDGE_MUTEX_NAME) {
    return;
  }
  let _ = clean_command(SYS32_SCHTASKS)
    .args(["/Run", "/TN", HW_BRIDGE_TASK_NAME])
    .creation_flags(NO_WIN)
    .output();
}

fn send_mode_via_hw_bridge(mode_id: &str, stop_asus_services: bool) -> Result<String, String> {
  if !is_named_mutex_held(HW_BRIDGE_MUTEX_NAME) {
    let _ = clean_command(SYS32_SCHTASKS)
      .args(["/Run", "/TN", HW_BRIDGE_TASK_NAME])
      .creation_flags(NO_WIN)
      .output();
    let t0 = Instant::now();
    while !is_named_mutex_held(HW_BRIDGE_MUTEX_NAME) && t0.elapsed() < Duration::from_millis(1400) {
      std::thread::sleep(Duration::from_millis(45));
    }
  }

  if !is_named_mutex_held(HW_BRIDGE_MUTEX_NAME) {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let op = wide_null("runas");
    let file_w = wide_null(&exe.to_string_lossy());
    let params_w = wide_null(&format!("--setup-hw-bridge {}", mode_id));
    let r = unsafe {
      ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file_w.as_ptr(), params_w.as_ptr(), std::ptr::null(), 0)
    };
    if r <= 32 {
      return Err("Hardware fan control needs one-time Administrator setup (click Yes on the Windows prompt).".into());
    }
    let t0 = Instant::now();
    let rep_path = zmcore_appdata_dir().join("hw_bridge_reply.json");
    while t0.elapsed() < Duration::from_millis(4500) {
      std::thread::sleep(Duration::from_millis(80));
      if let Ok(raw) = std::fs::read_to_string(&rep_path) {
        if let Ok(rep) = serde_json::from_str::<HwBridgeReply>(&raw) {
          if now_ms().saturating_sub(rep.ts_ms) <= 5000 {
            return if rep.ok { Ok(rep.active_mode) } else { Err(rep.message) };
          }
        }
      }
      if is_named_mutex_held(HW_BRIDGE_MUTEX_NAME) {
        break;
      }
    }
  }

  let dir = zmcore_appdata_dir();
  let seq = now_ms().saturating_mul(10) + (BRIDGE_CMD_SEQ.fetch_add(1, Ordering::SeqCst) % 9);
  let w_done = wide_null(HW_BRIDGE_DONE_EVENT);
  let h_done = unsafe { OpenEventW(SYNCHRONIZE_ACCESS | EVENT_MODIFY_STATE_ACCESS, 0, w_done.as_ptr()) };
  if !h_done.is_null() {
    unsafe { ResetEvent(h_done); }
  }

  let cmd = HwBridgeCmd {
    seq,
    mode: mode_id.to_string(),
    stop_asus_services,
  };
  write_json_atomic(&dir.join("hw_bridge_cmd.json"), &cmd)?;

  let w_wake = wide_null(HW_BRIDGE_WAKE_EVENT);
  let h_wake = unsafe { OpenEventW(EVENT_MODIFY_STATE_ACCESS, 0, w_wake.as_ptr()) };
  if !h_wake.is_null() {
    unsafe {
      SetEvent(h_wake);
      CloseHandle(h_wake);
    }
  }

  if !h_done.is_null() {
    unsafe {
      WaitForSingleObject(h_done, 3200);
      CloseHandle(h_done);
    }
  } else {
    std::thread::sleep(Duration::from_millis(450));
  }

  let rep_path = dir.join("hw_bridge_reply.json");
  let t0 = Instant::now();
  while t0.elapsed() < Duration::from_millis(1200) {
    if let Ok(raw) = std::fs::read_to_string(&rep_path) {
      if let Ok(rep) = serde_json::from_str::<HwBridgeReply>(&raw) {
        if rep.seq == seq {
          return if rep.ok { Ok(rep.active_mode) } else { Err(rep.message) };
        }
      }
    }
    std::thread::sleep(Duration::from_millis(45));
  }
  Err("Hardware fan bridge timed out — check %APPDATA%\\ZMCore\\power_log.txt.".into())
}

// ======================= FIX #284: FAN MODE CHECK =======================
// The owner sets a mode in Armoury Crate, then clicks the same name in ZM Core.
// Comparing the saved values shows which one really follows the mode. Nothing is changed here.

const FAN_CHECK_VALUES: [(u32, &str); 11] = [
  (ASUS_MODE_MAIN, "TUF/ROG mode"),
  (ASUS_MODE_VIVO, "ProArt mode"),
  (0x0011_0018, "Fan boost mode"),
  (ASUS_FAN_CPU, "CPU fan"),
  (ASUS_FAN_GPU, "GPU fan"),
  (ASUS_TEMP_CPU, "CPU temperature"),
  (ASUS_TEMP_GPU, "GPU temperature"),
  (0x0012_00A0, "Power limit A0"),
  (0x0012_00A3, "Power limit A3"),
  (0x0012_00B0, "Power limit B0"),
  (0x0012_00C1, "Power limit C1"),
];

// The Windows power mode. Armoury Crate may change it together with the fans.
fn windows_power_mode_name() -> String {
  unsafe {
    let dll = wide_null("powrprof.dll");
    let h = LoadLibraryW(dll.as_ptr());
    if h.is_null() {
      return "unknown".into();
    }
    let mut name = "unknown".to_string();
    let found = GetProcAddress(h, b"PowerGetEffectiveOverlayScheme\0".as_ptr());
    if !found.is_null() {
      let read_mode: unsafe extern "system" fn(*mut Guid) -> u32 = std::mem::transmute(found);
      let mut id = OVERLAY_BALANCED;
      if read_mode(&mut id) == 0 {
        name = match id.d1 {
          0 => "Balanced".to_string(),
          0x961c_c777 => "Best power efficiency".to_string(),
          0xded5_74b5 => "Best performance".to_string(),
          other => format!("other 0x{:08X}", other),
        };
      }
    }
    FreeLibrary(h);
    name
  }
}

// The one value that follows Armoury Crate on this laptop, and what it is in each mode.
#[derive(Serialize, Deserialize, Clone, Default)]
struct ModeSignal {
  name: String,
  silent: String,
  balance: String,
  turbo: String,
}

type SignalValues = std::collections::BTreeMap<String, String>;

static FAN_CHECK_STEPS: Mutex<std::collections::BTreeMap<String, SignalValues>> = Mutex::new(std::collections::BTreeMap::new());
static SIGNAL_AFTER_APPLY: Mutex<Option<String>> = Mutex::new(None);

fn mode_signal_path() -> PathBuf {
  zmcore_appdata_dir().join("fan_mode_signal.json")
}

fn load_mode_signal() -> Option<ModeSignal> {
  let raw = std::fs::read_to_string(mode_signal_path()).ok()?;
  serde_json::from_str(&raw).ok()
}

// Runs "reg query" and returns every value it lists as (signal name, data).
fn registry_values(query: &[&str]) -> Vec<(String, String)> {
  let Ok(out) = clean_command(crate::win_utils::SYS32_REG)
    .arg("query")
    .args(query)
    .creation_flags(NO_WIN)
    .output()
  else {
    return Vec::new();
  };
  let text = String::from_utf8_lossy(&out.stdout).to_string();
  let mut key = String::new();
  let mut found = Vec::new();
  for line in text.lines() {
    if line.starts_with("HKEY_") {
      key = line.trim().to_string();
      continue;
    }
    let Some((name, rest)) = line.trim().split_once("    REG_") else { continue; };
    let data = rest.split_once("    ").map(|x| x.1.trim()).unwrap_or("");
    if !name.starts_with('(') && data.len() <= 120 {
      found.push((format!("reg:{}|{}", key, name), data.to_string()));
    }
  }
  found
}

fn read_mode_signal(name: &str) -> Option<String> {
  if let Some(id) = name.strip_prefix("acpi:") {
    let id = u32::from_str_radix(id, 16).ok()?;
    return asus_acpi_call_16(ASUS_DSTS, id, 0).ok().map(|v| format!("{:08X}", v));
  }
  if let Some(place) = name.strip_prefix("reg:") {
    let (key, value) = place.split_once('|')?;
    return registry_values(&[key, "/v", value]).into_iter().next().map(|x| x.1);
  }
  match name {
    "windows mode" => Some(windows_power_mode_name()),
    "windows plan" => active_plan_guid(),
    _ => None,
  }
}

// Everything that might follow the mode. Temperatures and fan speeds change by themselves, so they are left out.
fn collect_mode_signals() -> SignalValues {
  let mut names = vec!["windows mode".to_string(), "windows plan".to_string()];
  for (id, _) in FAN_CHECK_VALUES {
    if ![ASUS_FAN_CPU, ASUS_FAN_GPU, ASUS_TEMP_CPU, ASUS_TEMP_GPU].contains(&id) {
      names.push(format!("acpi:{:08X}", id));
    }
  }
  let mut all = SignalValues::new();
  for name in names {
    if let Some(value) = read_mode_signal(&name) {
      all.insert(name, value);
    }
  }
  for hive in [r"HKLM\SOFTWARE\ASUS", r"HKLM\SOFTWARE\WOW6432Node\ASUS", r"HKCU\SOFTWARE\ASUS"] {
    all.extend(registry_values(&[hive, "/s"]));
  }
  all
}

// Saves one step. The last step looks for a value that is different in every mode
// and comes back when Silent is chosen again.
fn save_fan_check_step(label: &str, report: &mut String) -> Result<String, String> {
  let mut steps = FAN_CHECK_STEPS.lock().map_err(|e| e.to_string())?;
  steps.insert(label.to_string(), collect_mode_signals());
  if label != "Silent again" {
    return Ok(format!("{} is saved.", label));
  }
  let (Some(silent), Some(balance), Some(turbo), Some(again)) =
    (steps.get("Silent"), steps.get("Performance"), steps.get("Turbo"), steps.get("Silent again"))
  else {
    return Err("Do the first three steps first.".into());
  };

  let mut best: Option<ModeSignal> = None;
  let mut listed = 0;
  for (name, s) in silent {
    let (Some(b), Some(t), Some(s2)) = (balance.get(name), turbo.get(name), again.get(name)) else { continue; };
    if s == b && s == t {
      continue;
    }
    if listed < 60 {
      listed += 1;
      report.push_str(&format!("Changed: {} = {} | {} | {} | {}\r\n", name, s, b, t, s2));
    }
    if best.is_none() && s == s2 && s != b && s != t && b != t {
      best = Some(ModeSignal { name: name.clone(), silent: s.clone(), balance: b.clone(), turbo: t.clone() });
    }
  }
  match best {
    Some(signal) => {
      write_json_atomic(&mode_signal_path(), &signal)?;
      report.push_str(&format!("Learned: {}\r\n", signal.name));
      Ok("Done. ZM Core now follows Armoury Crate.".into())
    }
    None => {
      report.push_str("Learned: nothing\r\n");
      Ok("Saved, but no value follows the mode. Send the Support Report.".into())
    }
  }
}

// The current mode on a TUF or ROG laptop, once the Fan Mode Check has been done.
fn learned_asus_mode() -> Option<String> {
  let signal = load_mode_signal()?;
  let now = read_mode_signal(&signal.name)?;
  // A mode set in ZM Core counts until Armoury Crate changes something after it.
  let set_here = ASUS_LAST_MODE.lock().ok()?.clone();
  let unchanged = SIGNAL_AFTER_APPLY.lock().ok()?.as_deref() == Some(now.as_str());
  if !set_here.is_empty() && unchanged {
    return Some(set_here);
  }
  if now == signal.silent {
    Some("silent".into())
  } else if now == signal.balance {
    Some("balance".into())
  } else if now == signal.turbo {
    Some("turbo".into())
  } else {
    None
  }
}

fn remember_signal_after_apply() {
  let now = load_mode_signal().and_then(|s| read_mode_signal(&s.name));
  if let Ok(mut saved) = SIGNAL_AFTER_APPLY.lock() {
    *saved = now;
  }
}

#[tauri::command]
pub async fn capture_fan_mode(window: tauri::Window, label: String) -> Result<String, String> {
  crate::security::assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    if !matches!(label.as_str(), "Silent" | "Performance" | "Turbo" | "Silent again") {
      return Err("Unknown fan mode.".into());
    }
    let (all, model) = bios_summary_lower();
    if !all.contains("asus") {
      return Err("This check is only for ASUS laptops.".into());
    }
    // Give the fans a moment to react to the new mode.
    std::thread::sleep(Duration::from_secs(3));

    let mut st = WinLocalTime::default();
    unsafe { GetLocalTime(&mut st); }
    let mut text = format!(
      "=== {} set in Armoury Crate | {:04}-{:02}-{:02} {:02}:{:02}:{:02} ===\r\nLaptop: {} | On battery: {}\r\n",
      label, st.year, st.month, st.day, st.hour, st.min, st.sec, model, is_on_battery()
    );
    for (id, name) in FAN_CHECK_VALUES {
      let value = match asus_acpi_call_16(ASUS_DSTS, id, 0) {
        Ok(v) => format!("0x{:08X}", v),
        Err(e) => format!("no answer ({})", e),
      };
      text.push_str(&format!("{} (0x{:08X}) = {}\r\n", name, id, value));
    }
    text.push_str(&format!(
      "ZM Core reads this as: {:?}\r\n",
      asus_read_live_mode_direct(is_asus_vivo_proart_model(&all))
    ));
    text.push_str(&format!("Windows power mode: {}\r\n", windows_power_mode_name()));
    text.push_str(&format!("Windows power plan: {}\r\n", active_plan_guid().unwrap_or_else(|| "unknown".into())));
    let result = save_fan_check_step(&label, &mut text);
    text.push_str("\r\n");

    let path = zmcore_appdata_dir().join("fan_mode_check.txt");
    if std::fs::metadata(&path).map(|m| m.len() > 100_000).unwrap_or(false) {
      let _ = std::fs::remove_file(&path);
    }
    let mut file = OpenOptions::new()
      .create(true)
      .append(true)
      .open(&path)
      .map_err(|e| format!("Could not save the check: {}", e))?;
    file.write_all(text.as_bytes()).map_err(|e| format!("Could not save the check: {}", e))?;
    result
  })
  .await
  .map_err(|e| e.to_string())?
}

// ======================= POWER MODES: PROFILES =======================

#[derive(Copy, Clone, PartialEq)]
enum Backend {
  Asus { vivo: bool },
  Lenovo,
  Plans,
}

fn mode_opt(id: &str, label: &str, desc: &str, color: &str, tier: &str, note: &str) -> OemPowerModeOption {
  OemPowerModeOption {
    id: id.into(), label: label.into(), desc: desc.into(),
    color: color.into(), tier: tier.into(), lamp_note: note.into(),
  }
}

fn asus_modes(has_ghelper: bool) -> Vec<OemPowerModeOption> {
  let everyday = if has_ghelper { "Balanced" } else { "Performance" };
  vec![
    mode_opt("silent", "Silent", "Quieter fans and lower power", "#3b82f6", "silent", "ASUS Silent fan profile"),
    mode_opt("balance", everyday, "Everyday mode for games and apps", "#22c55e", "balance", &format!("ASUS {} fan profile", everyday)),
    mode_opt("turbo", "Turbo", "Highest power and fan curve (requires charger)", "#ef4444", "turbo", "ASUS Turbo fan profile"),
  ]
}

fn asus_vivo_modes() -> Vec<OemPowerModeOption> {
  vec![
    mode_opt("silent", "Whisper", "Quieter fans and lower power", "#3b82f6", "silent", "ASUS Whisper fan profile"),
    mode_opt("balance", "Standard", "Everyday mode for games and apps", "#22c55e", "balance", "ASUS Standard fan profile"),
    mode_opt("turbo", "Performance", "More power and stronger cooling", "#f59e0b", "turbo", "ASUS Performance fan profile"),
    mode_opt("fullspeed", "Full Speed", "Fans at full speed, loudest", "#ef4444", "turbo", "ASUS Full Speed fan profile"),
  ]
}

fn lenovo_modes() -> Vec<OemPowerModeOption> {
  vec![
    mode_opt("quiet", "Quiet", "Quieter fans and lower power", "#3b82f6", "quiet", "Power light: blue"),
    mode_opt("balance", "Balance", "Everyday balanced mode", "#f1f5f9", "balance", "Power light: white"),
    mode_opt("performance", "Performance", "Highest power (requires charger)", "#ef4444", "performance", "Power light: red"),
  ]
}

fn plan_modes() -> Vec<OemPowerModeOption> {
  vec![
    mode_opt("silent", "Power Saver", "Windows Power saver plan", "#3b82f6", "silent", "Windows power plan"),
    mode_opt("balance", "Balanced", "Windows Balanced plan", "#22c55e", "balance", "Windows power plan"),
    mode_opt("performance", "High Performance", "Windows High performance plan", "#f59e0b", "performance", "Windows power plan"),
    mode_opt("turbo", "Ultimate", "Windows Ultimate Performance plan", "#ef4444", "turbo", "Windows power plan"),
  ]
}

struct Detected {
  backend: Backend,
  vendor_id: String,
  hardware_model: String,
  software_name: String,
  has_ghelper: bool,
}

fn detect_device() -> Detected {
  let (all, hardware_model) = bios_summary_lower();
  let has_ghelper = any_path_exists(&[r"C:\Program Files\GHelper\GHelper.exe", r"C:\GHelper\GHelper.exe"]);

  if all.contains("asus") {
    if let Some(vivo) = asus_firmware_kind(&all) {
      let vendor_id = if all.contains("tuf") { "asus_tuf" } else if all.contains("rog") { "asus_rog" } else { "asus" };
      let sw_name = if vendor_id == "asus_tuf" {
        "ASUS TUF"
      } else if vendor_id == "asus_rog" {
        "ASUS ROG"
      } else if all.contains("proart") || all.contains("studiobook") {
        "ASUS ProArt"
      } else {
        "ASUS"
      };
      return Detected {
        backend: Backend::Asus { vivo }, vendor_id: vendor_id.into(), hardware_model,
        software_name: sw_name.into(), has_ghelper,
      };
    }
  }
  if all.contains("lenovo") && lenovo_has_driver() {
    return Detected {
      backend: Backend::Lenovo, vendor_id: "lenovo".into(), hardware_model,
      software_name: "Lenovo Legion".into(), has_ghelper: false,
    };
  }
  let software_name = if all.contains("asus") {
    "Windows power plans (ASUS System Control Interface driver missing)"
  } else if all.contains("lenovo") {
    "Windows power plans (Lenovo driver not found)"
  } else {
    "Windows power plans"
  };
  Detected {
    backend: Backend::Plans, vendor_id: "windows_pc".into(), hardware_model,
    software_name: software_name.into(), has_ghelper: false,
  }
}

fn modes_for(d: &Detected) -> Vec<OemPowerModeOption> {
  match d.backend {
    Backend::Asus { vivo: true } => asus_vivo_modes(),
    Backend::Asus { .. } => asus_modes(d.has_ghelper),
    Backend::Lenovo => lenovo_modes(),
    Backend::Plans => plan_modes(),
  }
}

#[tauri::command]
pub async fn detect_oem_device_profile(window: tauri::Window, override_vendor: Option<String>) -> Result<OemDeviceProfile, String> {
  crate::security::assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || {
    let wanted = override_vendor.unwrap_or_default().trim().to_ascii_lowercase();
    let bridge_ready = is_process_admin() || is_named_mutex_held(HW_BRIDGE_MUTEX_NAME);

    if !wanted.is_empty() && wanted != "auto" {
      let (name, modes) = if wanted.starts_with("asus") {
        ("ASUS TUF", asus_modes(false))
      } else if wanted == "lenovo" {
        ("Lenovo Legion", lenovo_modes())
      } else {
        ("Windows power plans", plan_modes())
      };
      return OemDeviceProfile {
        vendor_id: wanted, hardware_model: "Preview".into(), software_name: name.into(),
        software_detected: false, is_admin: bridge_ready, active_mode: String::new(), modes,
      };
    }

    let d = detect_device();
    let active_mode = match d.backend {
      Backend::Asus { vivo } => {
        asus_read_live_mode_direct(vivo)
          .or_else(|| if vivo { None } else { learned_asus_mode() })
          .or_else(|| {
            let ec = read_asus_ec_sensors();
            if ec.active_mode.is_empty() { None } else { Some(ec.active_mode) }
          })
          .unwrap_or_else(|| ASUS_LAST_MODE.lock().map(|g| g.clone()).unwrap_or_default())
      }
      // FIX #308: read cached --hw-bridge mode first; only spawn lenovo_read_mode() if bridge telemetry is absent.
      Backend::Lenovo => {
        let cached = read_asus_ec_sensors().active_mode;
        if !cached.is_empty() {
          cached
        } else {
          match lenovo_read_mode() {
            Some(1) => "quiet".to_string(),
            Some(2) => "balance".to_string(),
            Some(3) => "performance".to_string(),
            _ => String::new(),
          }
        }
      },
      Backend::Plans => plan_active_mode(),
    };
    let modes = modes_for(&d);
    OemDeviceProfile {
      vendor_id: d.vendor_id, hardware_model: d.hardware_model, software_name: d.software_name,
      software_detected: d.backend != Backend::Plans, is_admin: true, active_mode, modes,
    }
  })
  .await
  .map_err(|e| e.to_string())
}

fn spawn_desktop_mode_osd(app: &AppHandle, software: &str, mode: &OemPowerModeOption) {
  let gen = OSD_GEN.fetch_add(1, Ordering::SeqCst) + 1;
  let h = app.clone();
  let payload = serde_json::json!({
    "software": software, "label": mode.label, "color": mode.color, "note": mode.lamp_note
  }).to_string();

  tauri::async_runtime::spawn(async move {
    let existing = h.get_window("zm_mode_osd");
    let is_new = existing.is_none();
    let ow = match existing {
      Some(w) => w,
      None => {
        let built = WindowBuilder::new(&h, "zm_mode_osd", WindowUrl::App("mode_osd.html".into()))
          .initialization_script(&format!("window.__OSD_PAYLOAD__={};", payload))
          .title("").decorations(false).transparent(true).always_on_top(true).skip_taskbar(true)
          .resizable(false).focused(false).visible(false).inner_size(330.0, 98.0).build();
        let Ok(w) = built else { return; };
        w
      }
    };

    let monitor = h
      .get_window("main")
      .and_then(|w| w.current_monitor().ok().flatten())
      .or_else(|| ow.primary_monitor().ok().flatten());
    if let Some(mon) = monitor {
      let (mp, ms, sc) = (mon.position(), mon.size(), mon.scale_factor());
      let (pw, ph) = ((330.0 * sc).round() as i32, (98.0 * sc).round() as i32);
      let x = mp.x + ((ms.width as i32) - pw) / 2;
      let y = mp.y + (ms.height as i32) - ph - ((105.0 * sc).round() as i32);
      if let Ok(hwnd) = ow.hwnd() {
        unsafe {
          let _ = SetWindowPos(hwnd.0 as *mut c_void, (-1isize) as *mut c_void, x, y, pw, ph, SWP_NOACTIVATE_BIT);
        }
      }
    }
    crate::perf_clips::run_overlay_shield_on_ui_thread(&ow, false, true);
    if !is_new {
      let _ = ow.eval(&format!("window.__OSD_PAYLOAD__={0};if(window.showOsdPayload)window.showOsdPayload({0});", payload));
    }

    let visible_ms = if is_new { 3200 } else { 2400 };
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(Duration::from_millis(visible_ms))).await;
    if OSD_GEN.load(Ordering::SeqCst) == gen {
      if let Some(w) = h.get_window("zm_mode_osd") { let _ = w.close(); }
    }
  });
}

#[tauri::command]
pub async fn apply_oem_power_mode(
  window: tauri::Window, app: AppHandle, mode_id: String, tier: Option<String>, software_name: Option<String>, vendor_id: Option<String>,
) -> Result<String, String> {
  crate::security::assert_trusted_window(&window)?;
  let _ = (tier, software_name, vendor_id);
  let (software, mode, confirmed) = tauri::async_runtime::spawn_blocking(move || -> Result<(String, OemPowerModeOption, bool), String> {
    let _changing = MODE_CHANGE_LOCK.try_lock().map_err(|_| "A mode change is already in progress.".to_string())?;
    let d = detect_device();
    let norm_id = match mode_id.trim().to_ascii_lowercase().as_str() {
      "asus_turbo" => "turbo".to_string(),
      "balanced" => "balance".to_string(),
      other => other.to_string(),
    };
    let mode = modes_for(&d)
      .into_iter()
      .find(|m| m.id == norm_id)
      .ok_or_else(|| format!("This PC has no \"{}\" power mode.", mode_id))?;

    let mut confirmed = true;
    match d.backend {
      Backend::Asus { vivo } => {
        match asus_apply_direct(&mode.id, vivo) {
          Ok(c) => confirmed = c,
          Err(e) => {
            let reachable = asus_acpi_call_16(ASUS_DSTS, ASUS_MODE_MAIN, 0).is_ok()
              || asus_acpi_call_16(ASUS_DSTS, ASUS_MODE_VIVO, 0).is_ok();
            if reachable || is_process_admin() { return Err(e); }
            confirmed = !send_mode_via_hw_bridge(&mode.id, false)?.is_empty();
          }
        }
        if let Ok(mut g) = ASUS_LAST_MODE.lock() { *g = mode.id.clone(); }
        remember_signal_after_apply();
      }
      Backend::Lenovo => {
        let _ = sync_windows_balanced_and_overlay(&mode.id);
        if is_process_admin() {
          lenovo_apply_direct(&mode.id)?;
        } else if lenovo_apply_direct(&mode.id).is_err() {
          let _ = send_mode_via_hw_bridge(&mode.id, false)?;
        }
      }
      Backend::Plans => plan_apply(&mode.id)?,
    }
    Ok((d.software_name, mode, confirmed))
  })
  .await
  .map_err(|e| e.to_string())??;

  spawn_desktop_mode_osd(&app, &software, &mode);
  Ok(if confirmed {
    format!("{}: {} is on.", software, mode.label)
  } else {
    format!("{}: {} was sent, but the laptop did not confirm it.", software, mode.label)
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn each_asus_family_gets_its_own_mode_numbers() {
    assert!(is_asus_vivo_proart_model("asustek proart studiobook h5600qm"));
    assert!(!is_asus_vivo_proart_model("asustek asus tuf gaming f15"));
    assert_eq!(asus_mode_pair("silent", false), (ASUS_MODE_MAIN, 2));
    assert_eq!(asus_mode_pair("turbo", false), (ASUS_MODE_MAIN, 1));
    assert_eq!(asus_mode_pair("silent", true), (ASUS_MODE_VIVO, 1));
    assert_eq!(asus_mode_pair("turbo", true), (ASUS_MODE_VIVO, 2));
    // FIX #284: a TUF laptop does not report its mode, so ZM Core must not pretend to know it.
    assert_eq!(asus_read_live_mode_direct(false), None);
  }

  #[test]
  fn asus_answers_are_decoded() {
    assert_eq!(decode_asus_dsts_scalar(0x0001_0045), Some(69));
    assert_eq!(decode_asus_dsts_scalar(ASUS_UNSUPPORTED), None);
    assert!(asus_supported(&Ok(0x0001_0002)));
    assert!(!asus_supported(&Ok(0)));
    assert!(!asus_supported(&Ok(ASUS_UNSUPPORTED)));
  }

  #[test]
  fn sensor_lines_and_mode_names_are_checked() {
    let good = parse_cpu_reading("72,453,4100").unwrap();
    assert_eq!((good.temp_c, good.clock_mhz), (Some(72), Some(4100)));
    assert!((good.power_w.unwrap() - 45.3).abs() < 0.01);
    assert_eq!(parse_cpu_reading("0,0,0").unwrap().temp_c, None);
    assert!(parse_cpu_reading("error").is_none());
    assert!(is_valid_power_enum("turbo"));
    assert!(!is_valid_power_enum("turbo & calc.exe"));
  }

  #[test]
  fn bridge_security_descriptor_builds_for_interactive_users() {
    assert!(BridgeSecAttrs::for_interactive_users().is_some());
  }
}
