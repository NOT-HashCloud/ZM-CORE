// ZM Core v3.3 -- security.rs
// FIX #218: 6-Layer Network & IPC Hardening (Window-label firewall, DNS-pinned per-hop curl,
//           Windows DPAPI secret vault, UNC block & game launcher URI allowlist).
// FIX #231: OS-Level Locked Sandbox (Medium-Integrity asInvoker UI, SetDllDirectoryW("") anti-hijack,
//           SetProcessMitigationPolicy NoRemoteImages/NoLowMandatoryLabelImages/DisableExtensionPoints,
//           and Win32 Job Object jails for network & background child processes).

use crate::win_utils::{clean_command, open_via_explorer_or_shell, wide_null, SYS32_CURL};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::OnceLock;
use tauri::Window;

const NO_WIN: u32 = 0x0800_0000;
const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x0000_0001;
const DPAPI_ENTROPY: &[u8] = b"ZMCore-v3.1-DPAPI-KeyVault-Entropy-2026";
const CURL_META_MARKER: &[u8] = b"\n__ZM_CURL_META__:";

// Win32 Job Object & Process Mitigation constants
const JOB_INFO_BASIC_UI_RESTRICTIONS: i32 = 4;
const JOB_INFO_EXTENDED_LIMIT: i32 = 9;
const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
const JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION: u32 = 0x0000_0400;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

const JOB_UI_RESTRICT_NETWORK_CHILD: u32 = 0x0000_0002 // READCLIPBOARD
  | 0x0000_0004 // WRITECLIPBOARD
  | 0x0000_0008 // SYSTEMPARAMETERS
  | 0x0000_0010 // DISPLAYSETTINGS
  | 0x0000_0020 // GLOBALATOMS
  | 0x0000_0080; // EXITWINDOWS

const MITIGATION_EXTENSION_POINT_DISABLE: i32 = 7;
const MITIGATION_IMAGE_LOAD: i32 = 10;

static NETWORK_CHILD_JOB: OnceLock<usize> = OnceLock::new();
static WORKER_CHILD_JOB: OnceLock<usize> = OnceLock::new();

#[repr(C)]
struct DataBlob {
  cb_data: u32,
  pb_data: *mut u8,
}

#[repr(C)]
#[derive(Default)]
struct JobBasicLimitInfo {
  per_process_user_time_limit: i64,
  per_job_user_time_limit: i64,
  limit_flags: u32,
  _pad0: u32,
  minimum_working_set_size: usize,
  maximum_working_set_size: usize,
  active_process_limit: u32,
  _pad1: u32,
  affinity: usize,
  priority_class: u32,
  scheduling_class: u32,
}

#[repr(C)]
#[derive(Default)]
struct JobExtendedLimitInfo {
  basic: JobBasicLimitInfo,
  io_info: [u64; 6],
  process_memory_limit: usize,
  job_memory_limit: usize,
  peak_process_memory_used: usize,
  peak_job_memory_used: usize,
}

#[repr(C)]
struct JobBasicUiRestrictions {
  ui_restrictions_class: u32,
}

#[link(name = "crypt32")]
extern "system" {
  fn CryptProtectData(
    p_data_in: *const DataBlob,
    sz_data_descr: *const u16,
    p_optional_entropy: *const DataBlob,
    pv_reserved: *mut c_void,
    p_prompt_struct: *mut c_void,
    dw_flags: u32,
    p_data_out: *mut DataBlob,
  ) -> i32;
  fn CryptUnprotectData(
    p_data_in: *const DataBlob,
    ppsz_data_descr: *mut *mut u16,
    p_optional_entropy: *const DataBlob,
    pv_reserved: *mut c_void,
    p_prompt_struct: *mut c_void,
    dw_flags: u32,
    p_data_out: *mut DataBlob,
  ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
  fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
  fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
  fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
}

unsafe fn k32_proc<T: Copy>(sym_nul: &[u8]) -> Option<T> {
  if std::mem::size_of::<T>() != std::mem::size_of::<*const c_void>() {
    return None;
  }
  let k32 = wide_null("kernel32.dll");
  let h = GetModuleHandleW(k32.as_ptr());
  if h.is_null() {
    return None;
  }
  let p = GetProcAddress(h, sym_nul.as_ptr());
  if p.is_null() { None } else { Some(std::mem::transmute_copy(&p)) }
}

// ======================= 0. OS-LEVEL SANDBOX & JOB JAILS (#231) =======================

pub fn apply_process_sandbox_mitigations() {
  unsafe {
    type SetErrorModeFn = unsafe extern "system" fn(u32) -> u32;
    type SetDllDirFn = unsafe extern "system" fn(*const u16) -> i32;
    type SetMitigationFn = unsafe extern "system" fn(i32, *const c_void, usize) -> i32;

    if let Some(set_err) = k32_proc::<SetErrorModeFn>(b"SetErrorMode\0") {
      // SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX
      let _ = set_err(0x0001 | 0x0002 | 0x8000);
    }
    if let Some(set_dll) = k32_proc::<SetDllDirFn>(b"SetDllDirectoryW\0") {
      // Remove current working directory from Windows DLL search path
      let empty = [0u16; 1];
      let _ = set_dll(empty.as_ptr());
    }
    if let Some(set_mit) = k32_proc::<SetMitigationFn>(b"SetProcessMitigationPolicy\0") {
      // Block legacy AppInit_DLLs & remote SetWindowsHookEx DLL injection into ZM-Core.exe
      let ext_disable: u32 = 0x1;
      let _ = set_mit(
        MITIGATION_EXTENSION_POINT_DISABLE,
        &ext_disable as *const u32 as *const c_void,
        std::mem::size_of::<u32>(),
      );
      // Block loading DLLs from remote UNC/SMB network shares or Low-Integrity untrusted folders
      let img_policy: u32 = 0x1 | 0x2;
      let _ = set_mit(
        MITIGATION_IMAGE_LOAD,
        &img_policy as *const u32 as *const c_void,
        std::mem::size_of::<u32>(),
      );
    }
  }
}

unsafe fn create_restricted_job(max_active_procs: u32, restrict_ui: bool) -> usize {
  type CreateJobFn = unsafe extern "system" fn(*mut c_void, *const u16) -> *mut c_void;
  type SetJobInfoFn = unsafe extern "system" fn(*mut c_void, i32, *const c_void, u32) -> i32;

  let (Some(create_job), Some(set_info)) = (
    k32_proc::<CreateJobFn>(b"CreateJobObjectW\0"),
    k32_proc::<SetJobInfoFn>(b"SetInformationJobObject\0"),
  ) else {
    return 0;
  };

  let job = create_job(std::ptr::null_mut(), std::ptr::null());
  if job.is_null() {
    return 0;
  }

  let mut ext = JobExtendedLimitInfo::default();
  ext.basic.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
    | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
  ext.basic.active_process_limit = max_active_procs.max(2);
  let _ = set_info(
    job,
    JOB_INFO_EXTENDED_LIMIT,
    &ext as *const JobExtendedLimitInfo as *const c_void,
    std::mem::size_of::<JobExtendedLimitInfo>() as u32,
  );

  if restrict_ui {
    let ui = JobBasicUiRestrictions {
      ui_restrictions_class: JOB_UI_RESTRICT_NETWORK_CHILD,
    };
    let _ = set_info(
      job,
      JOB_INFO_BASIC_UI_RESTRICTIONS,
      &ui as *const JobBasicUiRestrictions as *const c_void,
      std::mem::size_of::<JobBasicUiRestrictions>() as u32,
    );
  }
  job as usize
}

fn assign_handle_to_job(job_handle: usize, proc_handle: *mut c_void) {
  if job_handle == 0 || proc_handle.is_null() {
    return;
  }
  unsafe {
    type AssignJobFn = unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32;
    if let Some(assign) = k32_proc::<AssignJobFn>(b"AssignProcessToJobObject\0") {
      let _ = assign(job_handle as *mut c_void, proc_handle);
    }
  }
}

pub fn assign_child_to_network_job(child: &Child) {
  let job = *NETWORK_CHILD_JOB.get_or_init(|| unsafe { create_restricted_job(14, true) });
  assign_handle_to_job(job, child.as_raw_handle() as *mut c_void);
}

pub fn assign_child_to_worker_job(child: &Child) {
  let job = *WORKER_CHILD_JOB.get_or_init(|| unsafe { create_restricted_job(8, false) });
  assign_handle_to_job(job, child.as_raw_handle() as *mut c_void);
}

pub fn hardened_webview2_browser_args() -> &'static str {
  "--disable-background-networking --no-pings --disable-domain-reliability --disable-client-side-phishing-detection --disable-sync --disable-features=Translate,BackForwardCache,msEdgeSidebarV2,msHubApps"
}

// ======================= 1. WINDOW-LABEL IPC FIREWALL =======================

pub(crate) fn is_trusted_window_label(lbl: &str) -> bool {
  lbl == "main"
    || lbl == "zm_overlay"
    || lbl == "zm_mode_osd"
    || lbl == "zm_toast"
    || lbl.starts_with("zm_toast_")
}

pub fn assert_trusted_window(window: &Window) -> Result<(), String> {
  if is_trusted_window_label(window.label()) {
    Ok(())
  } else {
    Err("Blocked: untrusted window context.".into())
  }
}

pub fn assert_main_window(window: &Window) -> Result<(), String> {
  if window.label() == "main" {
    Ok(())
  } else {
    Err("Blocked: command restricted to ZM Core main window.".into())
  }
}

// ======================= 2. PUBLIC IP & DNS PINNING =======================

pub fn is_public_global_ip(ip: IpAddr) -> bool {
  match ip {
    IpAddr::V4(v4) => {
      let o = v4.octets();
      if v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
      {
        return false;
      }
      if o[0] == 0
        || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        || o[0] >= 240
      {
        return false;
      }
      true
    }
    IpAddr::V6(v6) => {
      if let Some(mapped_v4) = v6.to_ipv4_mapped() {
        return is_public_global_ip(IpAddr::V4(mapped_v4));
      }
      let segs = v6.segments();
      if v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || (segs[0] & 0xfe00) == 0xfc00
        || (segs[0] & 0xffc0) == 0xfe80
        || (segs[0] == 0x2001 && segs[1] == 0x0db8)
      {
        return false;
      }
      true
    }
  }
}

pub fn is_blocked_hostname(raw_host: &str) -> bool {
  let h = raw_host
    .trim()
    .trim_start_matches('[')
    .trim_end_matches(']')
    .trim_end_matches('.')
    .to_ascii_lowercase();
  if h.is_empty() || h == "localhost" || h == "0.0.0.0" {
    return true;
  }
  for suf in [".localhost", ".local", ".internal", ".home.arpa", ".lan", ".intranet", ".localdomain"] {
    if h.ends_with(suf) {
      return true;
    }
  }
  if !h.contains('.') && h.parse::<IpAddr>().is_err() {
    return true;
  }
  false
}

pub fn validate_public_web_url(raw: &str, allow_http: bool) -> Result<url::Url, String> {
  let clean = raw.trim();
  if clean.is_empty() || clean.len() > 2048 || clean.chars().any(|c| c.is_control()) {
    return Err("URL is empty, too long, or contains control characters.".into());
  }
  let parsed = url::Url::parse(clean).map_err(|_| "That is not a valid web address.".to_string())?;
  let scheme_ok = parsed.scheme() == "https" || (allow_http && parsed.scheme() == "http");
  if !scheme_ok {
    return Err(if allow_http {
      "Only http and https web addresses are allowed.".into()
    } else {
      "Only HTTPS addresses are allowed.".into()
    });
  }
  if !parsed.username().is_empty() || parsed.password().is_some() {
    return Err("URLs containing embedded credentials are blocked.".into());
  }
  let host = parsed.host_str().ok_or_else(|| "URL is missing a hostname.".to_string())?;
  if is_blocked_hostname(host) {
    return Err("Localhost and internal network hostnames are blocked.".into());
  }
  let stripped = host.trim_start_matches('[').trim_end_matches(']');
  if let Ok(ip) = stripped.parse::<IpAddr>() {
    if !is_public_global_ip(ip) {
      return Err("Private, loopback, and local-network IP addresses are blocked.".into());
    }
  }
  Ok(parsed)
}

pub fn resolve_and_pin_https(raw_url: &str) -> Result<(url::Url, Option<String>), String> {
  let parsed = validate_public_web_url(raw_url, false)?;
  let host_raw = parsed.host_str().ok_or_else(|| "Missing host.".to_string())?;
  let host_clean = host_raw.trim_start_matches('[').trim_end_matches(']');
  let port = parsed.port_or_known_default().unwrap_or(443);

  if let Ok(ip) = host_clean.parse::<IpAddr>() {
    if !is_public_global_ip(ip) {
      return Err("Non-public IP literal blocked.".into());
    }
    return Ok((parsed, None));
  }

  let addrs: Vec<SocketAddr> = (host_clean, port)
    .to_socket_addrs()
    .map_err(|_| format!("Could not resolve DNS for {}.", host_clean))?
    .collect();
  if addrs.is_empty() {
    return Err(format!("DNS returned no addresses for {}.", host_clean));
  }
  for sa in &addrs {
    if !is_public_global_ip(sa.ip()) {
      return Err(format!("Blocked {}: DNS resolved to a non-public IP address.", host_clean));
    }
  }

  let chosen = addrs
    .iter()
    .find(|sa| sa.is_ipv4())
    .or_else(|| addrs.first())
    .ok_or_else(|| "No usable public IP found.".to_string())?;

  let pin = match chosen.ip() {
    IpAddr::V4(v4) => format!("{}:{}:{}", host_clean, port, v4),
    IpAddr::V6(v6) => format!("{}:{}:[{}]", host_clean, port, v6),
  };
  Ok((parsed, Some(pin)))
}

fn split_curl_meta(stdout: &[u8]) -> Option<(&[u8], u16, String)> {
  let pos = stdout
    .windows(CURL_META_MARKER.len())
    .rposition(|w| w == CURL_META_MARKER)?;
  let body = &stdout[..pos];
  let meta = String::from_utf8_lossy(&stdout[pos + CURL_META_MARKER.len()..]);
  let (code_s, redir_s) = meta
    .trim_end_matches(|c| c == '\r' || c == '\n')
    .split_once('\t')
    .unwrap_or((meta.trim(), ""));
  let code = code_s.trim().parse::<u16>().unwrap_or(0);
  Some((body, code, redir_s.trim().to_string()))
}

pub fn secure_curl_get(
  raw_url: &str,
  max_sec: u32,
  max_bytes: usize,
  max_hops: usize,
  user_agent: &str,
) -> Result<String, String> {
  if !Path::new(SYS32_CURL).is_file() {
    return Err("System curl.exe was not found.".into());
  }
  let mut cur_url = raw_url.trim().to_string();
  let t_str = max_sec.clamp(4, 25).to_string();
  let max_sz_str = max_bytes.clamp(4096, 64 * 1024 * 1024).to_string();

  for hop in 0..=max_hops.min(5) {
    let (parsed, pin_opt) = resolve_and_pin_https(&cur_url)?;
    let url_str = parsed.to_string();

    let mut cmd = clean_command(SYS32_CURL);
    cmd.args([
      "-q",
      "-s",
      "--compressed",
      "--proto",
      "=https",
      "--tlsv1.2",
      "--noproxy",
      "*",
      "--max-redirs",
      "0",
      "--max-time",
      &t_str,
      "--max-filesize",
      &max_sz_str,
      "-A",
      user_agent,
      "-w",
      "\n__ZM_CURL_META__:%{http_code}\t%{redirect_url}",
    ]);
    if let Some(ref pin) = pin_opt {
      cmd.args(["--resolve", pin]);
    }
    cmd.args(["--", &url_str]);
    cmd.stdin(Stdio::null())
      .stdout(Stdio::piped())
      .stderr(Stdio::piped())
      .creation_flags(NO_WIN);

    let child = cmd.spawn().map_err(|e| format!("curl spawn failed: {}", e))?;
    assign_child_to_network_job(&child);
    let out = child.wait_with_output().map_err(|e| format!("curl wait failed: {}", e))?;
    if !out.status.success() {
      return Err(format!("HTTPS fetch failed (code {:?})", out.status.code()));
    }
    let Some((body, http_code, redir)) = split_curl_meta(&out.stdout) else {
      return Err("Malformed response from curl.".into());
    };

    if matches!(http_code, 301 | 302 | 303 | 307 | 308) {
      if hop >= max_hops.min(5) {
        return Err("Too many HTTPS redirects.".into());
      }
      if redir.is_empty() {
        return Err(format!("Redirect HTTP {} without target Location.", http_code));
      }
      let next = url::Url::parse(&redir)
        .or_else(|_| parsed.join(&redir))
        .map_err(|_| "Invalid redirect target URL.".to_string())?;
      cur_url = next.to_string();
      continue;
    }

    if !(200..300).contains(&http_code) {
      return Err(format!("Remote server returned HTTP {}.", http_code));
    }
    if body.is_empty() {
      return Err("Remote server returned an empty response.".into());
    }
    let capped = &body[..body.len().min(max_bytes)];
    return Ok(String::from_utf8_lossy(capped).into_owned());
  }

  Err("Redirect limit exceeded.".into())
}

// A file that is removed as soon as the request is finished.
struct TempFile(PathBuf);

impl TempFile {
  fn create(text: &str) -> Result<Self, String> {
    let stamp = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let path = appdata_zmcore_dir().join(format!("request_{}.tmp", stamp));
    std::fs::write(&path, text).map_err(|e| format!("Could not prepare the request: {}", e))?;
    Ok(Self(path))
  }
}

impl Drop for TempFile {
  fn drop(&mut self) {
    let _ = std::fs::remove_file(&self.0);
  }
}

fn curl_config_quote(s: &str) -> String {
  let mut out = String::with_capacity(s.len() + 16);
  out.push('"');
  for c in s.chars() {
    match c {
      '\\' => out.push_str("\\\\"),
      '"' => out.push_str("\\\""),
      '\n' => out.push_str("\\n"),
      '\r' => out.push_str("\\r"),
      '\t' => out.push_str("\\t"),
      _ => out.push(c),
    }
  }
  out.push('"');
  out
}

// Headers and body go to curl through stdin, so API keys never appear in the process list.
pub fn secure_curl_post_json(
  raw_url: &str,
  body_json: &str,
  extra_hdrs: &[(&str, &str)],
  max_sec: u32,
  max_bytes: usize,
) -> Result<String, String> {
  if !Path::new(SYS32_CURL).is_file() {
    return Err("System curl.exe was not found.".into());
  }
  let (parsed, pin_opt) = resolve_and_pin_https(raw_url)?;
  let url_str = parsed.to_string();
  let t_str = max_sec.clamp(6, 30).to_string();
  let max_sz_str = max_bytes.clamp(4096, 8 * 1024 * 1024).to_string();

  let mut cfg = String::with_capacity(body_json.len() + 512);
  cfg.push_str("header = \"Content-Type: application/json\"\n");
  for (k, v) in extra_hdrs {
    if !k.chars().any(|c| c.is_control()) && !v.chars().any(|c| c.is_control()) {
      cfg.push_str(&format!("header = {}\n", curl_config_quote(&format!("{}: {}", k, v))));
    }
  }
  // Older curl versions refuse very long lines, so a request with a picture goes through a temporary file.
  let big_body = if body_json.len() > 60_000 { Some(TempFile::create(body_json)?) } else { None };
  let data = match &big_body {
    Some(file) => format!("@{}", file.0.display()),
    None => body_json.to_string(),
  };
  cfg.push_str(&format!("data-binary = {}\n", curl_config_quote(&data)));

  let mut cmd = clean_command(SYS32_CURL);
  cmd.args([
    "-q",
    "-s",
    "-S",
    "--proto",
    "=https",
    "--tlsv1.2",
    "--noproxy",
    "*",
    "--max-redirs",
    "0",
    "--max-time",
    &t_str,
    "--max-filesize",
    &max_sz_str,
    "-X",
    "POST",
    "-K",
    "-",
  ]);
  if let Some(ref pin) = pin_opt {
    cmd.args(["--resolve", pin]);
  }
  cmd.args(["--", &url_str]);
  cmd.stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .creation_flags(NO_WIN);

  let mut child = cmd.spawn().map_err(|e| format!("spawn curl failed: {}", e))?;
  assign_child_to_network_job(&child);
  if let Some(mut stdin) = child.stdin.take() {
    let _ = stdin.write_all(cfg.as_bytes());
  }
  let out = child.wait_with_output().map_err(|e| format!("curl wait failed: {}", e))?;
  if !out.status.success() {
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    return Err(if err.is_empty() { format!("exit {:?}", out.status.code()) } else { err });
  }
  let slice = &out.stdout[..out.stdout.len().min(max_bytes)];
  Ok(String::from_utf8_lossy(slice).into_owned())
}

// ======================= 3. WINDOWS DPAPI SECRET VAULT =======================

pub fn dpapi_encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
  if plain.is_empty() {
    return Err("Cannot encrypt empty secret.".into());
  }
  unsafe {
    let in_blob = DataBlob {
      cb_data: plain.len() as u32,
      pb_data: plain.as_ptr() as *mut u8,
    };
    let ent_blob = DataBlob {
      cb_data: DPAPI_ENTROPY.len() as u32,
      pb_data: DPAPI_ENTROPY.as_ptr() as *mut u8,
    };
    let descr = wide_null("ZMCoreSecret");
    let mut out_blob = DataBlob {
      cb_data: 0,
      pb_data: std::ptr::null_mut(),
    };
    let ok = CryptProtectData(
      &in_blob,
      descr.as_ptr(),
      &ent_blob,
      std::ptr::null_mut(),
      std::ptr::null_mut(),
      CRYPTPROTECT_UI_FORBIDDEN,
      &mut out_blob,
    );
    if ok == 0 || out_blob.pb_data.is_null() || out_blob.cb_data == 0 {
      return Err("Windows DPAPI encryption failed.".into());
    }
    let out = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize).to_vec();
    let _ = LocalFree(out_blob.pb_data as *mut c_void);
    Ok(out)
  }
}

pub fn dpapi_decrypt(cipher: &[u8]) -> Result<Vec<u8>, String> {
  if cipher.is_empty() || cipher.len() > 256 * 1024 {
    return Err("Invalid DPAPI blob size.".into());
  }
  unsafe {
    let in_blob = DataBlob {
      cb_data: cipher.len() as u32,
      pb_data: cipher.as_ptr() as *mut u8,
    };
    let ent_blob = DataBlob {
      cb_data: DPAPI_ENTROPY.len() as u32,
      pb_data: DPAPI_ENTROPY.as_ptr() as *mut u8,
    };
    let mut out_blob = DataBlob {
      cb_data: 0,
      pb_data: std::ptr::null_mut(),
    };
    let ok = CryptUnprotectData(
      &in_blob,
      std::ptr::null_mut(),
      &ent_blob,
      std::ptr::null_mut(),
      std::ptr::null_mut(),
      CRYPTPROTECT_UI_FORBIDDEN,
      &mut out_blob,
    );
    if ok == 0 || out_blob.pb_data.is_null() {
      return Err("Windows DPAPI decryption failed.".into());
    }
    let len = out_blob.cb_data as usize;
    let out = std::slice::from_raw_parts(out_blob.pb_data, len).to_vec();
    for i in 0..len {
      std::ptr::write_volatile(out_blob.pb_data.add(i), 0);
    }
    let _ = LocalFree(out_blob.pb_data as *mut c_void);
    Ok(out)
  }
}

pub fn appdata_zmcore_dir() -> PathBuf {
  let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
  let dir = PathBuf::from(base).join("ZMCore");
  let _ = std::fs::create_dir_all(&dir);
  dir
}

pub fn write_dpapi_file_atomic(path: &Path, plain: &[u8]) -> Result<(), String> {
  let enc = dpapi_encrypt(plain)?;
  let tmp = path.with_extension("dpapi.tmp");
  {
    let mut f = File::create(&tmp).map_err(|e| format!("Could not create DPAPI temp file: {}", e))?;
    f.write_all(&enc).map_err(|e| format!("Could not write DPAPI file: {}", e))?;
    f.flush().map_err(|e| format!("Could not flush DPAPI file: {}", e))?;
    let _ = f.sync_all();
  }
  std::fs::rename(&tmp, path).map_err(|e| {
    let _ = std::fs::remove_file(&tmp);
    format!("Could not save DPAPI file: {}", e)
  })
}

pub fn read_dpapi_file(path: &Path) -> Option<Vec<u8>> {
  let bytes = std::fs::read(path).ok()?;
  dpapi_decrypt(&bytes).ok()
}

pub fn wipe_and_delete_file(path: &Path) {
  if let Ok(meta) = std::fs::metadata(path) {
    let len = meta.len().min(1024 * 1024) as usize;
    if len > 0 {
      if let Ok(mut f) = OpenOptions::new().write(true).open(path) {
        let zeros = vec![0u8; len];
        let _ = f.write_all(&zeros);
        let _ = f.flush();
        let _ = f.sync_all();
      }
    }
  }
  let _ = std::fs::remove_file(path);
}

// ======================= 4. EXTERNAL LINKS & LAUNCH GUARDS =======================

pub fn is_valid_btih_magnet(raw: &str) -> bool {
  let t = raw.trim();
  if t.len() < 28 || t.len() > 2048 || t.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | '`')) {
    return false;
  }
  t.to_ascii_lowercase().starts_with("magnet:?xt=urn:btih:")
}

pub fn open_external_link_safe(raw: &str) -> Result<(), String> {
  let t = raw.trim();
  if is_valid_btih_magnet(t) {
    return open_via_explorer_or_shell(t, None);
  }
  let parsed = validate_public_web_url(t, true)?;
  open_via_explorer_or_shell(parsed.as_str(), None)
}

pub fn is_unc_or_network_path(raw: &str) -> bool {
  let t = raw.trim().trim_matches('"').trim();
  t.starts_with(r"\\") || t.starts_with("//")
}

pub fn is_allowed_game_launcher_uri(raw: &str) -> bool {
  let t = raw.trim();
  if t.is_empty() || t.len() > 1024 || t.chars().any(|c| c.is_control() || c == '"') {
    return false;
  }
  let Some((scheme, rest)) = t.split_once("://") else {
    return false;
  };
  if rest.trim().is_empty() {
    return false;
  }
  matches!(
    scheme.to_ascii_lowercase().as_str(),
    "steam"
      | "com.epicgames.launcher"
      | "riotclient"
      | "uplay"
      | "link2ea"
      | "origin2"
      | "battlenet"
      | "xbox"
      | "gogalaxy"
  )
}

#[tauri::command]
pub async fn open_external_link(window: Window, url: String) -> Result<(), String> {
  assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || open_external_link_safe(&url))
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn only_public_web_addresses_are_allowed() {
    for bad in [
      "", "http://localhost/", "http://127.0.0.1/", "http://2130706433/", "http://192.168.1.1/", "http://10.0.0.5/",
      "http://[::1]/", "http://router.lan/", "http://intranet/", "file:///C:/Windows/win.ini", "javascript:alert(1)",
      "https://user:pw@example.com/",
    ] {
      assert!(validate_public_web_url(bad, true).is_err(), "allowed: {}", bad);
    }
    assert!(validate_public_web_url("https://example.com/page", false).is_ok());
    assert!(validate_public_web_url("http://example.com/", true).is_ok());
    assert!(validate_public_web_url("http://example.com/", false).is_err());
  }

  #[test]
  fn private_ip_ranges_are_not_public() {
    for bad in ["172.16.0.1", "100.64.0.1", "169.254.1.1", "0.0.0.0", "::1", "fe80::1", "::ffff:192.168.0.1"] {
      assert!(!is_public_global_ip(bad.parse().unwrap()), "allowed: {}", bad);
    }
    assert!(is_public_global_ip("8.8.8.8".parse().unwrap()));
  }

  #[test]
  fn only_game_links_and_local_files_can_be_opened() {
    assert!(is_allowed_game_launcher_uri("steam://rungameid/730"));
    for bad in ["steam://", "ms-settings:display", "file://C:/x.exe", "javascript://x"] {
      assert!(!is_allowed_game_launcher_uri(bad), "allowed: {}", bad);
    }
    assert!(is_unc_or_network_path(r"\\server\share\x.exe"));
    assert!(!is_unc_or_network_path(r"C:\Games\x.exe"));
    assert!(is_valid_btih_magnet("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567"));
    assert!(!is_valid_btih_magnet("magnet:?xt=urn:sha1:0123456789abcdef0123456789abcdef01234567"));
  }

  #[test]
  fn saved_keys_are_encrypted_and_readable_again() {
    let secret = b"not-a-real-key";
    let hidden = dpapi_encrypt(secret).unwrap();
    assert!(!hidden.windows(secret.len()).any(|w| w == secret));
    assert_eq!(dpapi_decrypt(&hidden).unwrap(), secret);
  }

  #[test]
  fn website_windows_are_never_trusted_for_commands() {
    assert!(is_trusted_window_label("main"));
    assert!(is_trusted_window_label("zm_overlay"));
    assert!(is_trusted_window_label("zm_toast_2"));
    assert!(!is_trusted_window_label("wv_site_1"));
    assert!(!is_trusted_window_label(""));
  }
}
