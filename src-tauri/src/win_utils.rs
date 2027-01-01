#![allow(dead_code)]
use serde::Serialize;
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Manager};

// FIX #5: single constant for WebView2 arguments env var so every spawned child removes it
pub const WEBVIEW2_ENV_KEY: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";

// FIX #30: absolute Windows / System32 paths so elevated child spawns never search current dir or untrusted PATH
pub const SYS32_POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
pub const SYS32_POWERCFG: &str = r"C:\Windows\System32\powercfg.exe";
pub const SYS32_REG: &str = r"C:\Windows\System32\reg.exe";
pub const SYS32_PING: &str = r"C:\Windows\System32\PING.EXE";
pub const SYS32_CURL: &str = r"C:\Windows\System32\curl.exe";
pub const SYS32_SCHTASKS: &str = r"C:\Windows\System32\schtasks.exe";
pub const SYS32_TASKLIST: &str = r"C:\Windows\System32\tasklist.exe";
pub const WIN_EXPLORER: &str = r"C:\Windows\explorer.exe";

const PROCESS_QUERY_INFORMATION_ACCESS: u32 = 0x0400;
const TOKEN_DUPLICATE_ACCESS: u32 = 0x0002;
const TOKEN_PRIMARY_RIGHTS: u32 = 0x0001 | 0x0002 | 0x0008 | 0x0080 | 0x0100;
const SECURITY_IMPERSONATION_LVL: i32 = 2;
const TOKEN_TYPE_PRIMARY: i32 = 1;

#[derive(Serialize)]
pub struct LocalClock {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub iso_date: String,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct SystemTime {
    w_year: u16, w_month: u16, w_day_of_week: u16, w_day: u16,
    w_hour: u16, w_minute: u16, w_second: u16, w_milliseconds: u16,
}

#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32, hwnd_owner: *mut c_void, h_instance: *mut c_void,
    lpstr_filter: *const u16, lpstr_custom_filter: *mut u16, n_max_cust_filter: u32, n_filter_index: u32,
    lpstr_file: *mut u16, n_max_file: u32, lpstr_file_title: *mut u16, n_max_file_title: u32,
    lpstr_initial_dir: *const u16, lpstr_title: *const u16, flags: u32, n_file_offset: u16, n_file_extension: u16,
    lpstr_def_ext: *const u16, l_cust_data: isize, lpfn_hook: *const c_void, lp_template_name: *const u16,
    pv_reserved: *mut c_void, dw_reserved: u32, flags_ex: u32,
}

#[repr(C)]
struct ShFileInfoW {
    h_icon: *mut c_void, i_icon: i32, dw_attributes: u32,
    sz_display_name: [u16; 260], sz_type_name: [u16; 80],
}

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32, bi_width: i32, bi_height: i32, bi_planes: u16, bi_bit_count: u16,
    bi_compression: u32, bi_size_image: u32, bi_x_pels_per_meter: i32, bi_y_pels_per_meter: i32,
    bi_clr_used: u32, bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo { bmi_header: BitmapInfoHeader, bmi_colors: [u32; 1] }

// FIX #29: Win32 startup/process structs for de-elevated CreateProcessWithTokenW launching
#[repr(C)]
struct StartupInfoW {
    cb: u32,
    lp_reserved: *mut u16,
    lp_desktop: *mut u16,
    lp_title: *mut u16,
    dw_x: u32,
    dw_y: u32,
    dw_x_size: u32,
    dw_y_size: u32,
    dw_x_count_chars: u32,
    dw_y_count_chars: u32,
    dw_fill_attribute: u32,
    dw_flags: u32,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    h_std_input: *mut c_void,
    h_std_output: *mut c_void,
    h_std_error: *mut c_void,
}

#[repr(C)]
struct ProcessInformation {
    h_process: *mut c_void,
    h_thread: *mut c_void,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(st: *mut SystemTime);
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> *mut c_void;
    fn CloseHandle(h_object: *mut c_void) -> i32;
    fn GetLastError() -> u32;
}
#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process_handle: *mut c_void, desired_access: u32, token_handle: *mut *mut c_void) -> i32;
    fn DuplicateTokenEx(
        h_existing_token: *mut c_void,
        dw_desired_access: u32,
        lp_token_attributes: *mut c_void,
        impersonation_level: i32,
        token_type: i32,
        ph_new_token: *mut *mut c_void,
    ) -> i32;
    fn CreateProcessWithTokenW(
        h_token: *mut c_void,
        dw_logon_flags: u32,
        lp_application_name: *const u16,
        lp_command_line: *mut u16,
        dw_creation_flags: u32,
        lp_environment: *mut c_void,
        lp_current_directory: *const u16,
        lp_startup_info: *const StartupInfoW,
        lp_process_information: *mut ProcessInformation,
    ) -> i32;
}
#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(pv: *mut c_void, co: u32) -> i32;
    fn CoUninitialize();
}
#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn SHGetFileInfoW(path: *const u16, attr: u32, psfi: *mut ShFileInfoW, cb: u32, flags: u32) -> usize;
    fn ExtractIconExW(file: *const u16, idx: i32, large: *mut *mut c_void, small: *mut *mut c_void, n: u32) -> u32;
    fn ShellExecuteW(
        hwnd: *mut c_void,
        op: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show_cmd: i32,
    ) -> isize;
}
#[link(name = "user32")]
extern "system" {
    fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    fn DrawIconEx(hdc: *mut c_void, x: i32, y: i32, hico: *mut c_void, w: i32, h: i32, step: u32, br: *mut c_void, fl: u32) -> i32;
    fn DestroyIcon(hico: *mut c_void) -> i32;
    fn GetShellWindow() -> *mut c_void;
    fn GetWindowThreadProcessId(hwnd: *mut c_void, lpdw_process_id: *mut u32) -> u32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn CreateDIBSection(hdc: *mut c_void, pbmi: *const BitmapInfo, usage: u32, bits: *mut *mut u8, sec: *mut c_void, off: u32) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, h: *mut c_void) -> *mut c_void;
    fn DeleteObject(ho: *mut c_void) -> i32;
}

pub fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

// FIX #5: construct a Command that never leaks WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS to children
pub fn clean_command<S: AsRef<OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_remove(WEBVIEW2_ENV_KEY);
    cmd
}

// FIX #11: get the main ZM Core HWND so Win32 file dialogs never hide behind an always-on-top window
pub fn main_hwnd_usize(app: &AppHandle) -> usize {
    app.get_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as usize)
        .unwrap_or(0)
}

// FIX #29: duplicate the unelevated desktop Explorer shell's primary token and spawn an .exe
// with its arguments, working directory, and clean user-profile environment.
pub fn try_spawn_exe_with_desktop_token(exe: &Path, raw_args: &str, work_dir: Option<&Path>) -> Result<(), u32> {
    unsafe {
        let shell_hwnd = GetShellWindow();
        if shell_hwnd.is_null() {
            return Err(1);
        }
        let mut shell_pid: u32 = 0;
        GetWindowThreadProcessId(shell_hwnd, &mut shell_pid);
        if shell_pid == 0 || shell_pid == GetCurrentProcessId() {
            return Err(2);
        }
        let h_proc = OpenProcess(PROCESS_QUERY_INFORMATION_ACCESS, 0, shell_pid);
        if h_proc.is_null() {
            return Err(GetLastError().max(1));
        }
        let mut h_tok: *mut c_void = std::ptr::null_mut();
        if OpenProcessToken(h_proc, TOKEN_DUPLICATE_ACCESS, &mut h_tok) == 0 || h_tok.is_null() {
            let err = GetLastError().max(1);
            CloseHandle(h_proc);
            return Err(err);
        }
        let mut h_primary: *mut c_void = std::ptr::null_mut();
        let dup_ok = DuplicateTokenEx(
            h_tok,
            TOKEN_PRIMARY_RIGHTS,
            std::ptr::null_mut(),
            SECURITY_IMPERSONATION_LVL,
            TOKEN_TYPE_PRIMARY,
            &mut h_primary,
        );
        CloseHandle(h_tok);
        CloseHandle(h_proc);
        if dup_ok == 0 || h_primary.is_null() {
            return Err(GetLastError().max(1));
        }

        let exe_str = exe.to_string_lossy();
        let app_w = wide_null(&exe_str);
        let cmd_str = if raw_args.trim().is_empty() {
            format!("\"{}\"", exe_str)
        } else {
            format!("\"{}\" {}", exe_str, raw_args.trim())
        };
        let mut cmd_w = wide_null(&cmd_str);
        let dir_w_opt = work_dir.filter(|d| d.is_dir()).map(|d| wide_null(&d.to_string_lossy()));
        let dir_ptr = dir_w_opt.as_ref().map(|v| v.as_ptr()).unwrap_or(std::ptr::null());

        let mut si: StartupInfoW = std::mem::zeroed();
        si.cb = std::mem::size_of::<StartupInfoW>() as u32;
        let mut pi: ProcessInformation = std::mem::zeroed();

        // lp_environment = null -> Windows creates a clean environment from the unelevated user's profile
        let ok = CreateProcessWithTokenW(
            h_primary,
            0,
            app_w.as_ptr(),
            cmd_w.as_mut_ptr(),
            0x0400_0000,
            std::ptr::null_mut(),
            dir_ptr,
            &si,
            &mut pi,
        );
        let err = GetLastError();
        CloseHandle(h_primary);

        if ok != 0 {
            if !pi.h_thread.is_null() { CloseHandle(pi.h_thread); }
            if !pi.h_process.is_null() { CloseHandle(pi.h_process); }
            Ok(())
        } else {
            Err(err.max(1))
        }
    }
}

// FIX #29/#112: open a URI (steam://, com.epicgames.launcher:// with &, https://) or shortcut
// unelevated via C:\Windows\explorer.exe, falling back to ShellExecuteW "open" (never cmd /C start).
pub fn open_via_explorer_or_shell(target: &str, work_dir: Option<&Path>) -> Result<(), String> {
    let explorer = Path::new(WIN_EXPLORER);
    if explorer.is_file() {
        let mut cmd = clean_command(explorer);
        cmd.arg(target);
        if let Some(d) = work_dir.filter(|d| d.is_dir()) {
            cmd.current_dir(d);
        }
        if cmd.spawn().is_ok() {
            return Ok(());
        }
    }
    shell_execute_open(target, None, work_dir)
}

pub fn shell_execute_open(file: &str, params: Option<&str>, work_dir: Option<&Path>) -> Result<(), String> {
    let op_w = wide_null("open");
    let file_w = wide_null(file);
    let params_w = params.map(|p| wide_null(p));
    let dir_w = work_dir.filter(|d| d.is_dir()).map(|d| wide_null(&d.to_string_lossy()));
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op_w.as_ptr(),
            file_w.as_ptr(),
            params_w.as_ref().map(|v| v.as_ptr()).unwrap_or(std::ptr::null()),
            dir_w.as_ref().map(|v| v.as_ptr()).unwrap_or(std::ptr::null()),
            1,
        )
    };
    if r > 32 {
        Ok(())
    } else {
        Err(format!("Windows could not open \"{}\" (ShellExecute code {}).", file, r))
    }
}

pub fn b64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((bytes.len() + 2) / 3) * 4);
    for c in bytes.chunks(3) {
        let (b0, b1, b2) = (c[0] as u32, if c.len() > 1 { c[1] as u32 } else { 0 }, if c.len() > 2 { c[2] as u32 } else { 0 });
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if c.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 { c = if (c & 1) != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }; }
    }
    c ^ 0xFFFF_FFFF
}

fn png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let st = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(body);
    let c = crc32(&out[st..]);
    out.extend_from_slice(&c.to_be_bytes());
}

fn rgba_to_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let stride = (w * 4) as usize;
    let mut raw = Vec::with_capacity(((w * 4 + 1) * h) as usize);
    for y in 0..(h as usize) {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }
    let mut z = vec![0x78, 0x01];
    let (mut pos, n) = (0usize, raw.len());
    loop {
        let len = (n - pos).min(65535);
        let fin = if pos + len >= n { 1u8 } else { 0u8 };
        z.push(fin);
        let l16 = len as u16;
        z.extend_from_slice(&l16.to_le_bytes());
        z.extend_from_slice(&(l16 ^ 0xFFFF).to_le_bytes());
        z.extend_from_slice(&raw[pos..pos + len]);
        pos += len;
        if fin == 1 { break; }
    }
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in &raw { s1 = (s1 + b as u32) % 65521; s2 = (s2 + s1) % 65521; }
    z.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());
    let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png_chunk(&mut png, b"IHDR", &ihdr);
    png_chunk(&mut png, b"IDAT", &z);
    png_chunk(&mut png, b"IEND", &[]);
    png
}

pub fn split_exe_and_args(s: &str) -> Option<(String, String)> {
    let t = s.trim();
    if let Some(r) = t.strip_prefix('"') {
        if let Some(q) = r.find('"') {
            return Some((r[..q].to_string(), r[q + 1..].trim().to_string()));
        }
    }
    if let Some(i) = t.to_ascii_lowercase().find(".exe ") {
        return Some((t[..i + 4].to_string(), t[i + 5..].trim().to_string()));
    }
    None
}

// FIX #11: bind ofn.hwnd_owner to the main window HWND so file dialogs appear above pinned windows
fn open_dialog_sync(owner_hwnd: usize, filter: &[u16], title: &str, keep_lnk: bool) -> String {
    unsafe {
        let co = CoInitializeEx(std::ptr::null_mut(), 0x2);
        let mut buf = vec![0u16; 1024];
        let tw = wide_null(title);
        let mut flags = 0x0008_0000 | 0x0000_1000 | 0x0000_0800 | 0x0000_0008 | 0x0000_0004;
        if keep_lnk { flags |= 0x0010_0000; }
        let mut ofn: OpenFileNameW = std::mem::zeroed();
        ofn.l_struct_size = std::mem::size_of::<OpenFileNameW>() as u32;
        ofn.hwnd_owner = owner_hwnd as *mut c_void;
        ofn.lpstr_filter = filter.as_ptr();
        ofn.n_filter_index = 1;
        ofn.lpstr_file = buf.as_mut_ptr();
        ofn.n_max_file = buf.len() as u32;
        ofn.lpstr_title = tw.as_ptr();
        ofn.flags = flags;
        let ok = GetOpenFileNameW(&mut ofn);
        if co >= 0 { CoUninitialize(); }
        if ok != 0 {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..end]).trim().to_string()
        } else {
            String::new()
        }
    }
}

fn hicon_to_data_url(hicon: *mut c_void) -> Option<String> {
    if hicon.is_null() { return None; }
    const SZ: i32 = 48;
    unsafe {
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        if hdc.is_null() { return None; }
        let mut bmi: BitmapInfo = std::mem::zeroed();
        bmi.bmi_header.bi_size = std::mem::size_of::<BitmapInfoHeader>() as u32;
        bmi.bmi_header.bi_width = SZ;
        bmi.bmi_header.bi_height = -SZ;
        bmi.bmi_header.bi_planes = 1;
        bmi.bmi_header.bi_bit_count = 32;
        let pass = |fill: u8| -> Option<Vec<u8>> {
            let mut bits: *mut u8 = std::ptr::null_mut();
            let hbm = CreateDIBSection(hdc, &bmi, 0, &mut bits, std::ptr::null_mut(), 0);
            if hbm.is_null() || bits.is_null() {
                if !hbm.is_null() { DeleteObject(hbm); }
                return None;
            }
            let len = (SZ * SZ * 4) as usize;
            std::ptr::write_bytes(bits, fill, len);
            let old = SelectObject(hdc, hbm);
            let _ = DrawIconEx(hdc, 0, 0, hicon, SZ, SZ, 0, std::ptr::null_mut(), 0x0003);
            let v = std::slice::from_raw_parts(bits, len).to_vec();
            SelectObject(hdc, old);
            DeleteObject(hbm);
            Some(v)
        };
        let (bp, wp) = (pass(0), pass(255));
        DeleteDC(hdc);
        let mut bgra = bp?;
        let max_a = bgra.chunks_exact(4).map(|p| p[3]).max().unwrap_or(0);
        let max_c = bgra.chunks_exact(4).map(|p| p[0].max(p[1]).max(p[2])).max().unwrap_or(0);
        if max_a == 0 {
            if let Some(w) = wp {
                let mut vis = false;
                for (pb, pw) in bgra.chunks_exact_mut(4).zip(w.chunks_exact(4)) {
                    if pb[0] == 0 && pb[1] == 0 && pb[2] == 0 && pw[0] == 255 && pw[1] == 255 && pw[2] == 255 {
                        pb[3] = 0;
                    } else {
                        pb[3] = 255;
                        vis = true;
                    }
                }
                if !vis && max_c == 0 { return None; }
            }
        }
        let mut rgba = Vec::with_capacity(bgra.len());
        for p in bgra.chunks_exact(4) {
            if p[3] == 0 { rgba.extend_from_slice(&[0, 0, 0, 0]); }
            else { rgba.extend_from_slice(&[p[2], p[1], p[0], p[3]]); }
        }
        Some(format!("data:image/png;base64,{}", b64_encode(&rgba_to_png(SZ as u32, SZ as u32, &rgba))))
    }
}

pub fn extract_icon_sync(target_path: &str) -> String {
    if let Some(id) = target_path.trim().to_ascii_lowercase().strip_prefix("steam://rungameid/") {
        let cid: String = id.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !cid.is_empty() {
            for r in [
                std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into()),
                std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into()),
            ] {
                let jpg = PathBuf::from(r).join(r"Steam\appcache\librarycache").join(format!("{}_icon.jpg", cid));
                if let Ok(bytes) = std::fs::read(&jpg) {
                    return format!("data:image/jpeg;base64,{}", b64_encode(&bytes));
                }
            }
        }
    }
    let mut clean = split_exe_and_args(target_path).map(|x| x.0).unwrap_or_else(|| target_path.trim().trim_matches('"').to_string());
    if clean.is_empty() || clean.contains("://") { return String::new(); }
    if clean.to_ascii_lowercase().ends_with(r"discord\update.exe") {
        if let Some(p) = Path::new(&clean).parent() {
            let ic = p.join("app.ico");
            if ic.exists() { clean = ic.to_string_lossy().to_string(); }
        }
    }
    if clean.to_ascii_lowercase().ends_with(".url") {
        if let Ok(txt) = std::fs::read_to_string(&clean) {
            for ln in txt.lines() {
                if let Some(ic) = ln.trim().strip_prefix("IconFile=") {
                    let t = ic.trim().trim_matches('"');
                    if Path::new(t).exists() { clean = t.to_string(); break; }
                }
            }
        }
    }
    if !Path::new(&clean).exists() { return String::new(); }
    unsafe {
        let co = CoInitializeEx(std::ptr::null_mut(), 0x2);
        let w = wide_null(&clean);
        let mut hico: *mut c_void = std::ptr::null_mut();
        if ExtractIconExW(w.as_ptr(), 0, &mut hico, std::ptr::null_mut(), 1) == 0 || hico.is_null() {
            let mut sh: ShFileInfoW = std::mem::zeroed();
            if SHGetFileInfoW(w.as_ptr(), 0, &mut sh, std::mem::size_of::<ShFileInfoW>() as u32, 0x0100) != 0 {
                hico = sh.h_icon;
            }
        }
        let out = if !hico.is_null() {
            let s = hicon_to_data_url(hico).unwrap_or_default();
            DestroyIcon(hico);
            s
        } else {
            String::new()
        };
        if co >= 0 { CoUninitialize(); }
        out
    }
}

async fn run_on_dedicated_sta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (tx, rx) = std::sync::mpsc::channel::<T>();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    tauri::async_runtime::spawn_blocking(move || rx.recv().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

pub(crate) fn local_clock_now() -> LocalClock {
    unsafe {
        let mut st = SystemTime::default();
        GetLocalTime(&mut st);
        LocalClock {
            year: st.w_year,
            month: st.w_month,
            day: st.w_day,
            hour: st.w_hour,
            minute: st.w_minute,
            iso_date: format!("{:04}-{:02}-{:02}", st.w_year, st.w_month, st.w_day),
        }
    }
}

// FIX #301: restrict all win_utils commands to trusted ZM Core windows
#[tauri::command]
pub fn get_local_clock(window: tauri::Window) -> Result<LocalClock, String> {
    crate::security::assert_trusted_window(&window)?;
    Ok(local_clock_now())
}

// FIX #11: pass main window owner HWND into open_dialog_sync
#[tauri::command]
pub async fn pick_exe_file(window: tauri::Window, app: AppHandle) -> Result<String, String> {
    crate::security::assert_main_window(&window)?;
    let owner = main_hwnd_usize(&app);
    run_on_dedicated_sta(move || {
        let mut f = Vec::new();
        for p in ["Games, Apps & Shortcuts (*.exe;*.lnk;*.url)", "*.exe;*.lnk;*.url", "All Files (*.*)", "*.*"] {
            f.extend(OsStr::new(p).encode_wide());
            f.push(0);
        }
        f.push(0);
        open_dialog_sync(owner, &f, "Select Game or Companion App", true)
    })
    .await
}

// FIX #11: pass main window owner HWND into open_dialog_sync
#[tauri::command]
pub async fn pick_image_file(window: tauri::Window, app: AppHandle) -> Result<String, String> {
    crate::security::assert_main_window(&window)?;
    let owner = main_hwnd_usize(&app);
    run_on_dedicated_sta(move || {
        let mut f = Vec::new();
        for p in ["Images & Icons (*.png;*.jpg;*.jpeg;*.webp;*.ico;*.bmp)", "*.png;*.jpg;*.jpeg;*.webp;*.ico;*.bmp", "All Files (*.*)", "*.*"] {
            f.extend(OsStr::new(p).encode_wide());
            f.push(0);
        }
        f.push(0);
        let picked = open_dialog_sync(owner, &f, "Select Image or Icon", false);
        if picked.is_empty() { return String::new(); }
        let ext = Path::new(&picked).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if ext == "ico" || ext == "exe" || ext == "lnk" { return extract_icon_sync(&picked); }
        if let Ok(bytes) = std::fs::read(&picked) {
            let mime = match ext.as_str() { "png" => "image/png", "webp" => "image/webp", "bmp" => "image/bmp", "gif" => "image/gif", _ => "image/jpeg" };
            return format!("data:{};base64,{}", mime, b64_encode(&bytes));
        }
        String::new()
    })
    .await
}

#[tauri::command]
pub async fn extract_file_icon(window: tauri::Window, target_path: String) -> Result<String, String> {
    crate::security::assert_trusted_window(&window)?;
    run_on_dedicated_sta(move || extract_icon_sync(&target_path)).await
}