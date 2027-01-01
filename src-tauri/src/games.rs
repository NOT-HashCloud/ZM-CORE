use crate::win_utils::{
  clean_command, open_via_explorer_or_shell, shell_execute_open, split_exe_and_args,
  try_spawn_exe_with_desktop_token, wide_null,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// FIX #111: detect_laptop_info and set_laptop_mode are gone. oem_pizza.rs is the only power-mode code.
// FIX #208: drive-wide PC game scanner across all fixed drives with strict non-game/uninstaller/system exclusions.

const ERROR_ELEVATION_REQUIRED: u32 = 740;
const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const DRIVE_FIXED: u32 = 3;
const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;

#[derive(Deserialize)]
pub struct CompanionTarget { pub name: String, pub path: String }
#[derive(Serialize, Clone)]
pub struct DetectedApp { pub id: String, pub name: String, pub category: String, pub path: String, pub installed: bool }

// FIX #201: structured local clues extracted from an .exe / .lnk / .url / command line and its parent folders
#[derive(Serialize, Clone, Default)]
pub struct LocalGameClues {
  pub steam_app_id: Option<u64>,
  pub exact_title: Option<String>,
  pub pe_product_name: Option<String>,
  pub pe_file_desc: Option<String>,
  pub folder_names: Vec<String>,
  pub exe_stem_clean: Option<String>,
}

#[repr(C)]
struct ProcessEntry32W {
  dw_size: u32, cnt_usage: u32, th32_process_id: u32, th32_default_heap_id: usize,
  th32_module_id: u32, cnt_threads: u32, th32_parent_process_id: u32,
  pc_pri_class_base: i32, dw_flags: u32, sz_exe_file: [u16; 260],
}

#[repr(C)]
struct Guid { d1: u32, d2: u16, d3: u16, d4: [u8; 8] }
const CLSID_SHELL_LINK: Guid = Guid { d1: 0x0002_1401, d2: 0, d3: 0, d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };
const IID_ISHELL_LINK_W: Guid = Guid { d1: 0x0002_14F9, d2: 0, d3: 0, d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };
const IID_IPERSIST_FILE: Guid = Guid { d1: 0x0000_010B, d2: 0, d3: 0, d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };

#[link(name = "advapi32")]
extern "system" {
  fn RegGetValueW(hkey: isize, sub_key: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, cb: *mut u32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
  fn GetLogicalDrives() -> u32;
  fn GetDriveTypeW(root: *const u16) -> u32;
  fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
  fn Process32FirstW(snap: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
  fn Process32NextW(snap: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
  fn CloseHandle(h: *mut c_void) -> i32;
  fn LoadLibraryW(name: *const u16) -> *mut c_void;
  fn FreeLibrary(h_mod: *mut c_void) -> i32;
  fn GetProcAddress(h_mod: *mut c_void, proc_name: *const u8) -> *const c_void;
}
#[link(name = "ole32")]
extern "system" {
  fn CoInitializeEx(pv: *mut c_void, co: u32) -> i32;
  fn CoUninitialize();
  fn CoCreateInstance(clsid: *const Guid, outer: *mut c_void, ctx: u32, iid: *const Guid, out: *mut *mut c_void) -> i32;
}

// ======================= LAUNCHING =======================

fn split_args(s: &str) -> Vec<String> {
  let (mut out, mut cur, mut q) = (Vec::new(), String::new(), false);
  for ch in s.chars() {
    if ch == '"' { q = !q; }
    else if ch.is_whitespace() && !q { if !cur.is_empty() { out.push(cur.clone()); cur.clear(); } }
    else { cur.push(ch); }
  }
  if !cur.is_empty() { out.push(cur); }
  out
}

// FIX #218: restrict protocol launches to explicit game launcher schemes only
fn is_allowed_uri(s: &str) -> bool {
  crate::security::is_allowed_game_launcher_uri(s)
}

const CREATE_DEFAULT_ERROR_MODE: u32 = 0x0400_0000;

fn launch_exe_target(exe_path: &Path, raw_args: &str) -> Result<(), String> {
  let parent = exe_path.parent();
  match try_spawn_exe_with_desktop_token(exe_path, raw_args, parent) {
    Ok(()) => Ok(()),
    Err(code) => {
      if raw_args.trim().is_empty() && code != ERROR_ELEVATION_REQUIRED {
        if open_via_explorer_or_shell(&exe_path.to_string_lossy(), parent).is_ok() {
          return Ok(());
        }
      }
      if code != ERROR_ELEVATION_REQUIRED {
        let mut cmd = clean_command(exe_path);
        cmd.creation_flags(CREATE_DEFAULT_ERROR_MODE);
        if let Some(d) = parent.filter(|d| d.is_dir()) {
          cmd.current_dir(d);
        }
        for a in split_args(raw_args) {
          cmd.arg(a);
        }
        if cmd.spawn().is_ok() {
          return Ok(());
        }
      }
      let args_opt = if raw_args.trim().is_empty() { None } else { Some(raw_args.trim()) };
      shell_execute_open(&exe_path.to_string_lossy(), args_opt, parent)
    }
  }
}

pub fn spawn_target_sync(raw: &str) -> Result<(), String> {
  let t = raw.trim();
  if t.is_empty() {
    return Err("No file has been chosen.".into());
  }
  // FIX #218: block SMB/UNC network share paths
  if crate::security::is_unc_or_network_path(t) {
    return Err("Network share (UNC) paths are blocked for security.".into());
  }

  if is_allowed_uri(t) && !Path::new(t).exists() {
    return open_via_explorer_or_shell(t, None);
  }

  let uq = t.trim_matches('"').trim();
  let p = Path::new(uq);
  if p.exists() {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "exe" {
      // FIX #316: Vanguard blocks direct LeagueClient.exe / Riot binary execution; launch via RiotClientServices.exe
      if let Some((rc_exe, rc_args)) = resolve_riot_redirect_for_exe(p) {
        return launch_exe_target(&rc_exe, &rc_args);
      }
      return launch_exe_target(p, "");
    }
    if ext == "lnk" {
      let (target_opt, lnk_args) = resolve_lnk_with_com(p);
      if let Some(target_exe) = target_opt {
        let stem_low = target_exe.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        let has_riot_arg = extract_riot_launch_product(&lnk_args).is_some();
        if stem_low.starts_with("riotclient") || has_riot_arg {
          if target_exe.is_file() {
            return launch_exe_target(&target_exe, &lnk_args);
          }
          if has_riot_arg {
            if let Some(live_rc) = find_live_riot_client(None) {
              return launch_exe_target(&live_rc, &lnk_args);
            }
          }
        }
        if target_exe.is_file() {
          if let Some((rc_exe, rc_args)) = resolve_riot_redirect_for_exe(&target_exe) {
            return launch_exe_target(&rc_exe, &rc_args);
          }
        }
      }
      return open_via_explorer_or_shell(&p.to_string_lossy(), p.parent());
    }
    if ext == "url" {
      return open_via_explorer_or_shell(&p.to_string_lossy(), p.parent());
    }
    return Err("Only .exe, .lnk and .url files can be launched.".into());
  }

  if let Some((exe, args)) = split_exe_and_args(t) {
    let ep = Path::new(&exe);
    if !exe.to_ascii_lowercase().ends_with(".exe") {
      return Err("Only .exe files can be launched with options.".into());
    }
    if ep.exists() {
      if args.trim().is_empty() {
        if let Some((rc_exe, rc_args)) = resolve_riot_redirect_for_exe(ep) {
          return launch_exe_target(&rc_exe, &rc_args);
        }
      }
      return launch_exe_target(ep, &args);
    }
    if extract_riot_launch_product(&args).is_some() {
      if let Some(live_rc) = find_live_riot_client(None) {
        return launch_exe_target(&live_rc, &args);
      }
    }
    return Err(format!("This file no longer exists: {}", exe));
  }

  Err(format!("This file or link was not found: {}", uq))
}

fn proc_stem(name: &str, path: &str) -> String {
  if name.to_ascii_lowercase().contains("discord") || path.to_ascii_lowercase().contains("discord") {
    return "discord.exe".into();
  }
  let clean = split_exe_and_args(path).map(|x| x.0).unwrap_or_else(|| path.trim_matches('"').to_string());
  if let Some(f) = Path::new(&clean).file_name().and_then(|n| n.to_str()) {
    let fl = f.to_ascii_lowercase();
    if fl.ends_with(".exe") && fl != "update.exe" { return fl; }
  }
  String::new()
}

fn running_exes() -> HashSet<String> {
  let mut set = HashSet::new();
  unsafe {
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap.is_null() || (snap as isize) == -1 { return set; }
    let mut pe: ProcessEntry32W = std::mem::zeroed();
    pe.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
    if Process32FirstW(snap, &mut pe) != 0 {
      loop {
        let end = pe.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(pe.sz_exe_file.len());
        set.insert(String::from_utf16_lossy(&pe.sz_exe_file[..end]).to_ascii_lowercase());
        if Process32NextW(snap, &mut pe) == 0 { break; }
      }
    }
    CloseHandle(snap);
  }
  set
}

#[tauri::command]
pub async fn launch_single(window: tauri::Window, target: String) -> Result<(), String> {
  crate::security::assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || spawn_target_sync(&target))
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn launch_bundle(window: tauri::Window, main_target: String, companions: Vec<CompanionTarget>) -> Result<u32, String> {
  crate::security::assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<u32, String> {
    let running = running_exes();
    let mut launched = 0u32;
    for comp in companions.iter() {
      if comp.path.trim().is_empty() { continue; }
      let exe = proc_stem(&comp.name, &comp.path);
      if !exe.is_empty() && running.contains(&exe) { continue; }
      if spawn_target_sync(&comp.path).is_ok() {
        launched += 1;
      }
    }
    if !main_target.trim().is_empty() {
      spawn_target_sync(&main_target)?;
      launched += 1;
    }
    Ok(launched)
  })
  .await
  .map_err(|e| e.to_string())?
}

// ======================= SMART CLUE EXTRACTION (FIX #201) =======================

pub fn map_known_codename(token: &str) -> Option<(&'static str, Option<u64>)> {
  let c = compact(token);
  match c.as_str() {
    "2xko" | "lion" | "projectl" => Some(("2XKO", None)),
    "leagueoflegends" | "leagueclient" | "leagueclientux" | "lol" => Some(("League of Legends", None)),
    "teamfighttactics" | "tft" => Some(("Teamfight Tactics", None)),
    "valorant" => Some(("VALORANT", None)),
    "bacon" | "lor" | "legendsofruneterra" => Some(("Legends of Runeterra", None)),
    "genshinimpact" | "yuanshen" => Some(("Genshin Impact", None)),
    "starrail" | "honkaistarrail" => Some(("Honkai: Star Rail", None)),
    "zenlesszonezero" | "zzz" => Some(("Zenless Zone Zero", None)),
    "wutheringwaves" | "wutheringwavesgame" => Some(("Wuthering Waves", Some(3513350))),
    "b1" | "blackmythwukong" => Some(("Black Myth: Wukong", Some(2358720))),
    "eldenring" => Some(("ELDEN RING", Some(1245620))),
    "sekiro" => Some(("Sekiro: Shadows Die Twice", Some(814380))),
    "darksoulsiii" | "darksouls3" => Some(("DARK SOULS III", Some(374320))),
    "darksoulsremastered" => Some(("DARK SOULS: REMASTERED", Some(570940))),
    "darksoulsii" | "darksouls2" => Some(("DARK SOULS II: Scholar of the First Sin", Some(335300))),
    "lop" | "liesofp" => Some(("Lies of P", Some(1627720))),
    "armoredcore6" | "armoredcorevi" => Some(("ARMORED CORE VI FIRES OF RUBICON", Some(1888160))),
    "cyberpunk2077" => Some(("Cyberpunk 2077", Some(1091500))),
    "witcher3" => Some(("The Witcher 3: Wild Hunt", Some(292030))),
    "bg3" | "bg3dx11" | "baldursgate3" => Some(("Baldur's Gate 3", Some(1086940))),
    "rdr2" | "reddeadredemption2" => Some(("Red Dead Redemption 2", Some(1174180))),
    "ghostoftsushima" => Some(("Ghost of Tsushima DIRECTOR'S CUT", Some(2215430))),
    "godofwarragnarok" | "gowr" => Some(("God of War Ragnarök", Some(2322010))),
    "fc24" | "easportsfc24" => Some(("EA SPORTS FC 24", Some(2195250))),
    "fc25" | "easportsfc25" => Some(("EA SPORTS FC 25", Some(2669320))),
    "fc26" | "easportsfc26" => Some(("EA SPORTS FC 26", None)),
    "expedition33" | "sandfall" => Some(("Clair Obscur: Expedition 33", Some(1903340))),
    "silksong" | "hollowknightsilksong" => Some(("Hollow Knight: Silksong", Some(1030300))),
    "hades2" | "hadesii" => Some(("Hades II", Some(1145350))),
    "metaphor" | "metaphorrefantazio" => Some(("Metaphor: ReFantazio", Some(2679460))),
    "p3r" | "persona3reload" => Some(("Persona 3 Reload", Some(2161700))),
    "p5r" | "persona5royal" => Some(("Persona 5 Royal", Some(1687950))),
    "re4" | "residentevil4" => Some(("Resident Evil 4", Some(2050650))),
    "cs2" | "counterstrike2" => Some(("Counter-Strike 2", Some(730))),
    _ => None,
  }
}

pub fn is_generic_bad_clue(raw: &str) -> bool {
  let n = norm(raw);
  if n.chars().count() < 2 {
    return true;
  }
  const BAD_EXACT: &[&str] = &[
    "binaries", "win64", "win32", "wingdk", "x64", "x86", "bin", "game", "games", "pc", "live",
    "retail", "shipping", "release", "build", "builds", "engine", "data", "content", "client",
    "app", "apps", "common", "steamapps", "repacks", "repack", "fitgirl repacks", "dodi repacks",
    "program files", "program files x86", "users", "public", "desktop", "onedrive", "documents",
    "downloads", "shortcuts", "launcher", "launch", "play", "start", "loader", "bootstrappackagedgame",
    "unrealgame", "ue4game", "ue5game", "unreal engine", "unity", "unity player", "application",
    "windows application", "package", "main", "executable", "crack", "onlinefix", "goldberg",
    "steam", "epic games", "riot games", "riot client", "riotclientservices", "riot client services",
    "riotclientux", "riot client ux", "riotclientcrashhandler", "ea games", "gog games", "ubisoft",
    "xboxgames", "hydra", "zm core", "000000000000",
  ];
  if BAD_EXACT.contains(&n.as_str()) {
    return true;
  }
  if n.chars().all(|c| c.is_ascii_digit()) {
    return true;
  }
  n.starts_with("microsoft ") || n.starts_with("unreal ") || n.starts_with("unity ")
}

fn split_camel_words(s: &str) -> String {
  if s.contains(' ') || s.chars().count() < 4 {
    return s.to_string();
  }
  let up_clean = s.to_ascii_uppercase();
  if up_clean == "2XKO" || s.chars().all(|c| !c.is_ascii_lowercase()) {
    return s.to_string();
  }
  let chars: Vec<char> = s.chars().collect();
  let mut out = String::with_capacity(s.len() + 4);
  for i in 0..chars.len() {
    let cur = chars[i];
    if i > 0 {
      let prev = chars[i - 1];
      let next_is_low = chars.get(i + 1).map(|c| c.is_ascii_lowercase()).unwrap_or(false);
      let boundary = (prev.is_ascii_lowercase() && cur.is_ascii_uppercase())
        || (prev.is_ascii_alphabetic() && cur.is_ascii_digit())
        || (prev.is_ascii_uppercase() && cur.is_ascii_uppercase() && next_is_low);
      if boundary {
        out.push(' ');
      }
    }
    out.push(cur);
  }
  out
}

fn is_version_or_scene_token(tok: &str) -> bool {
  let low_t = tok.trim_matches(|c: char| !c.is_alphanumeric() && c != '.').to_ascii_lowercase();
  if low_t.is_empty() {
    return false;
  }
  const SCENE: &[&str] = &[
    "fitgirl", "repack", "repacks", "dodi", "elamigos", "codex", "rune", "tenoke", "flt",
    "skidrow", "cpy", "empress", "razor1911", "steamrip", "gog", "p2p", "x64", "win64",
    "dx11", "dx12", "vulkan", "shipping", "wingdk", "win32",
  ];
  if SCENE.contains(&low_t.as_str()) {
    return true;
  }
  if let Some(rest) = low_t.strip_prefix('v') {
    if rest.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
      && rest.chars().all(|c| c.is_ascii_digit() || c == '.' || c == 'a' || c == 'b')
    {
      return true;
    }
  }
  false
}

pub fn clean_candidate_title(raw: &str) -> String {
  let mut s = raw
    .trim()
    .trim_matches('"')
    .replace('\u{2122}', "")
    .replace('\u{00AE}', "")
    .replace('\u{00A9}', "");

  for ext in [" - Shortcut", " - shortcut", ".exe", ".EXE", ".lnk", ".LNK", ".url", ".URL"] {
    if let Some(idx) = s.rfind(ext) {
      if idx + ext.len() == s.len() {
        s.truncate(idx);
      }
    }
  }

  for suf in [
    "-Win64-Shipping", "_Win64_Shipping", "-WinGDK-Shipping", "-Win32-Shipping",
    "_Win64-Shipping", "-Win64-Test", "_x64_rwdi", "_x64", "-x64", "_dx12", "-dx12", "_dx11", "-dx11",
  ] {
    let low_s = s.to_ascii_lowercase();
    let low_suf = suf.to_ascii_lowercase();
    if low_s.ends_with(&low_suf) && s.len() > suf.len() {
      let cut = s.len() - suf.len();
      s.truncate(cut);
    }
  }

  let mut no_brackets = String::with_capacity(s.len());
  let chars: Vec<char> = s.chars().collect();
  let mut i = 0;
  while i < chars.len() {
    if chars[i] == '[' {
      while i < chars.len() && chars[i] != ']' { i += 1; }
      i += 1;
      no_brackets.push(' ');
      continue;
    }
    if chars[i] == '(' {
      let start = i + 1;
      let mut end = start;
      while end < chars.len() && chars[end] != ')' { end += 1; }
      if end < chars.len() {
        let inside: String = chars[start..end].iter().collect();
        let in_low = inside.to_ascii_lowercase();
        let noisy = ["repack", "fitgirl", "dodi", "64-bit", "64bit", "32-bit", "x64", "win64", "dx11", "dx12", "build", "ver", "v1", "v2", "v3", "multi", "gog", "steamrip", "online"]
          .iter()
          .any(|k| in_low.contains(k));
        if noisy {
          i = end + 1;
          no_brackets.push(' ');
          continue;
        }
      }
    }
    let ch = chars[i];
    no_brackets.push(if ch == '_' { ' ' } else { ch });
    i += 1;
  }

  let mut tokens: Vec<String> = no_brackets
    .split_whitespace()
    .map(|t| t.trim_matches(|c: char| c == '-' || c == '|').to_string())
    .filter(|t| !t.is_empty() && !is_version_or_scene_token(t))
    .collect();

  if tokens.len() == 1 && tokens[0].contains('.') {
    tokens = tokens[0]
      .split(|c| c == '.' || c == '-')
      .filter(|t| !t.is_empty() && !is_version_or_scene_token(t))
      .map(|t| t.to_string())
      .collect();
  }

  if tokens.len() == 1 {
    let split = split_camel_words(&tokens[0]);
    tokens = split.split_whitespace().map(|x| x.to_string()).collect();
  }

  while tokens.last().map(|t| is_version_or_scene_token(t) || (t.eq_ignore_ascii_case("game") && tokens.len() > 2)).unwrap_or(false) {
    tokens.pop();
  }

  let joined = tokens.join(" ").trim().to_string();
  if let Some((mapped, _)) = map_known_codename(&joined) {
    return mapped.to_string();
  }
  joined
}

fn read_pe_version_strings(exe: &Path) -> (Option<String>, Option<String>) {
  type FnGetVerSizeW = unsafe extern "system" fn(*const u16, *mut u32) -> u32;
  type FnGetVerInfoW = unsafe extern "system" fn(*const u16, u32, u32, *mut c_void) -> i32;
  type FnVerQueryW = unsafe extern "system" fn(*const c_void, *const u16, *mut *const c_void, *mut u32) -> i32;

  if !exe.is_file() {
    return (None, None);
  }
  unsafe {
    let dll_w = wide_null("version.dll");
    let h_dll = LoadLibraryW(dll_w.as_ptr());
    if h_dll.is_null() {
      return (None, None);
    }
    let res = (|| -> (Option<String>, Option<String>) {
      let p_sz = GetProcAddress(h_dll, b"GetFileVersionInfoSizeW\0".as_ptr());
      let p_inf = GetProcAddress(h_dll, b"GetFileVersionInfoW\0".as_ptr());
      let p_qry = GetProcAddress(h_dll, b"VerQueryValueW\0".as_ptr());
      if p_sz.is_null() || p_inf.is_null() || p_qry.is_null() {
        return (None, None);
      }
      let get_size: FnGetVerSizeW = std::mem::transmute(p_sz);
      let get_info: FnGetVerInfoW = std::mem::transmute(p_inf);
      let ver_query: FnVerQueryW = std::mem::transmute(p_qry);

      let file_w = wide_null(&exe.to_string_lossy());
      let mut handle: u32 = 0;
      let sz = get_size(file_w.as_ptr(), &mut handle);
      if sz == 0 || sz > 4 * 1024 * 1024 {
        return (None, None);
      }
      let mut buf = vec![0u8; sz as usize];
      if get_info(file_w.as_ptr(), 0, sz, buf.as_mut_ptr() as *mut c_void) == 0 {
        return (None, None);
      }

      let mut langs: Vec<(u16, u16)> = Vec::new();
      let tr_w = wide_null(r"\VarFileInfo\Translation");
      let mut tr_ptr: *const c_void = std::ptr::null();
      let mut tr_len: u32 = 0;
      if ver_query(buf.as_ptr() as *const c_void, tr_w.as_ptr(), &mut tr_ptr, &mut tr_len) != 0
        && !tr_ptr.is_null()
        && tr_len >= 4
      {
        let count = ((tr_len as usize) / 4).min(16);
        let base = tr_ptr as *const u16;
        for idx in 0..count {
          let lang = std::ptr::read_unaligned(base.add(idx * 2));
          let cp = std::ptr::read_unaligned(base.add(idx * 2 + 1));
          langs.push((lang, cp));
        }
      }
      for fb in [(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0409, 0x0000), (0x0000, 0x04B0), (0x0000, 0x04E4)] {
        if !langs.contains(&fb) {
          langs.push(fb);
        }
      }

      let read_key = |field: &str| -> Option<String> {
        for &(lang, cp) in &langs {
          let sub = format!("\\StringFileInfo\\{:04x}{:04x}\\{}", lang, cp, field);
          let sub_w = wide_null(&sub);
          let mut v_ptr: *const c_void = std::ptr::null();
          let mut v_len: u32 = 0;
          if ver_query(buf.as_ptr() as *const c_void, sub_w.as_ptr(), &mut v_ptr, &mut v_len) != 0
            && !v_ptr.is_null()
            && v_len > 0
          {
            let max_u16 = (v_len as usize).min(512);
            let mut chars = Vec::with_capacity(max_u16);
            let u16_ptr = v_ptr as *const u16;
            for k in 0..max_u16 {
              let ch = std::ptr::read_unaligned(u16_ptr.add(k));
              if ch == 0 {
                break;
              }
              chars.push(ch);
            }
            let raw_txt = String::from_utf16_lossy(&chars);
            let cleaned = clean_candidate_title(&raw_txt);
            if !cleaned.is_empty() && !is_generic_bad_clue(&cleaned) && !is_non_game_name(&cleaned) {
              return Some(cleaned);
            }
          }
        }
        None
      };

      (read_key("ProductName"), read_key("FileDescription"))
    })();
    FreeLibrary(h_dll);
    res
  }
}

fn parse_appid_from_ini_text(txt: &str) -> Option<u64> {
  for line in txt.lines() {
    let l = line.trim();
    if l.is_empty() || l.starts_with('#') || l.starts_with(';') || l.starts_with("//") {
      continue;
    }
    if let Some((k, v)) = l.split_once('=') {
      let key = k.trim().to_ascii_lowercase();
      if matches!(key.as_str(), "appid" | "steamappid" | "steam_appid" | "gameid") {
        let digits: String = v.trim().chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(id) = digits.parse::<u64>() {
          if id >= 10 {
            return Some(id);
          }
        }
      }
    }
  }
  None
}

fn find_appid_or_title_in_dir(dir: &Path) -> (Option<u64>, Option<String>) {
  for rel in ["steam_appid.txt", r"steam_settings\steam_appid.txt"] {
    let p = dir.join(rel);
    if p.is_file() {
      if let Ok(txt) = std::fs::read_to_string(&p) {
        let digits: String = txt.trim().chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(id) = digits.parse::<u64>() {
          if id >= 10 {
            return (Some(id), None);
          }
        }
      }
    }
  }
  const INIS: &[&str] = &[
    "steam_emu.ini", "tenoke.ini", "RUNE.ini", "CODEX.ini", "OnlineFix.ini",
    "hlm.ini", "CPY.ini", "ALI213.ini", "cream_api.ini", "ColdClientLoader.ini",
  ];
  for ini in INIS {
    let p = dir.join(ini);
    if p.is_file() {
      if let Ok(bytes) = std::fs::read(&p) {
        let txt = String::from_utf8_lossy(&bytes[..bytes.len().min(65_536)]);
        if let Some(id) = parse_appid_from_ini_text(&txt) {
          return (Some(id), None);
        }
      }
    }
  }
  if let Ok(rd) = std::fs::read_dir(dir) {
    for ent in rd.flatten().take(80) {
      let fname = ent.file_name().to_string_lossy().to_ascii_lowercase();
      if fname.starts_with("goggame-") && fname.ends_with(".info") {
        if let Ok(txt) = std::fs::read_to_string(ent.path()) {
          if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
            if let Some(nm) = v.get("name").and_then(|x| x.as_str()) {
              let cl = clean_candidate_title(nm);
              if !cl.is_empty() && !is_generic_bad_clue(&cl) {
                return (None, Some(cl));
              }
            }
          }
        }
      }
    }
  }
  (None, None)
}

fn match_steam_acf_for_install_dir(steamapps_dir: &Path, install_dir_name: &str) -> (Option<u64>, Option<String>) {
  let Ok(rd) = std::fs::read_dir(steamapps_dir) else { return (None, None); };
  for ent in rd.flatten() {
    let fname = ent.file_name().to_string_lossy().to_ascii_lowercase();
    if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
      continue;
    }
    let Ok(txt) = std::fs::read_to_string(ent.path()) else { continue; };
    let (mut id, mut name, mut inst) = (String::new(), String::new(), String::new());
    for (k, v) in txt.lines().filter_map(vdf_pair) {
      match k.as_str() {
        "appid" if id.is_empty() => id = v,
        "name" if name.is_empty() => name = v,
        "installdir" if inst.is_empty() => inst = v,
        _ => {}
      }
    }
    if !inst.is_empty() && inst.eq_ignore_ascii_case(install_dir_name) {
      let parsed_id = id.parse::<u64>().ok().filter(|&x| x >= 10);
      let parsed_nm = if name.trim().is_empty() { None } else { Some(name.trim().to_string()) };
      return (parsed_id, parsed_nm);
    }
  }
  (None, None)
}

fn is_shared_root_dir(dir: &Path) -> bool {
  if dir.parent().is_none() {
    return true;
  }
  let Some(name) = dir.file_name().and_then(|n| n.to_str()) else { return true; };
  let n = norm(name);
  matches!(
    n.as_str(),
    "games" | "pc games" | "repacks" | "fitgirl repacks" | "dodi repacks" | "common" | "steamapps"
      | "program files" | "program files x86" | "epic games" | "riot games" | "ea games" | "gog games"
      | "xboxgames" | "users" | "desktop" | "downloads" | "onedrive"
  )
}

pub fn inspect_local_game_clues(raw_path: &str) -> LocalGameClues {
  let mut clues = LocalGameClues::default();
  let trimmed = raw_path.trim();
  if trimmed.is_empty() {
    return clues;
  }

  let low_raw = trimmed.to_ascii_lowercase();
  if let Some(rest) = low_raw.strip_prefix("steam://rungameid/").or_else(|| low_raw.strip_prefix("steam://launch/")) {
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if let Ok(id) = digits.parse::<u64>() {
      clues.steam_app_id = Some(id);
    }
    return clues;
  }

  if let Some(idx) = low_raw.find("--launch-product=") {
    let after = &low_raw[idx + "--launch-product=".len()..];
    let prod: String = after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    if let Some((title, app_id)) = map_known_codename(&prod) {
      clues.exact_title = Some(title.to_string());
      if app_id.is_some() { clues.steam_app_id = app_id; }
      return clues;
    }
  }

  let unquoted = trimmed.trim_matches('"').trim();
  let base_path_str = if Path::new(unquoted).exists() {
    unquoted.to_string()
  } else if let Some((exe, _)) = split_exe_and_args(trimmed) {
    exe
  } else {
    unquoted.to_string()
  };

  let p = Path::new(&base_path_str);
  let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();

  if ext == "url" && p.is_file() {
    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
      let cl = clean_candidate_title(stem);
      if !cl.is_empty() && !is_generic_bad_clue(&cl) {
        clues.folder_names.push(cl);
      }
    }
    if let Ok(bytes) = std::fs::read(p) {
      let txt = String::from_utf8_lossy(&bytes);
      if let Some(pos) = txt.to_ascii_lowercase().find("steam://rungameid/") {
        let after = &txt[pos + "steam://rungameid/".len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(id) = digits.parse::<u64>() {
          clues.steam_app_id = Some(id);
        }
      }
    }
    return clues;
  }

  let mut exe_path: Option<PathBuf> = None;
  if ext == "lnk" && p.is_file() {
    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
      let cl = clean_candidate_title(stem);
      if !cl.is_empty() && !is_generic_bad_clue(&cl) {
        clues.folder_names.push(cl);
      }
    }
    // FIX #282: inspect .lnk arguments first so Riot shortcuts resolve the real game instead of RiotClientServices.exe
    let (target, lnk_args) = resolve_lnk_with_com(p);
    if let Some(prod) = extract_riot_launch_product(&lnk_args) {
      if let Some((title, app_id)) = map_known_codename(&prod) {
        clues.exact_title = Some(title.to_string());
        if app_id.is_some() { clues.steam_app_id = app_id; }
        return clues;
      }
    }
    if let Some(tp) = target {
      if tp.is_file() {
        let stem_low = tp.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if stem_low != "riotclientservices" && stem_low != "riotclientux" {
          exe_path = Some(tp);
        }
      }
    }
  } else if p.is_file() {
    exe_path = Some(p.to_path_buf());
  } else if p.is_dir() {
    if let Some(dn) = p.file_name().and_then(|s| s.to_str()) {
      let cl = clean_candidate_title(dn);
      if !cl.is_empty() && !is_generic_bad_clue(&cl) {
        clues.folder_names.push(cl);
      }
    }
    let (aid, gtitle) = find_appid_or_title_in_dir(p);
    if aid.is_some() { clues.steam_app_id = aid; }
    if gtitle.is_some() { clues.exact_title = gtitle; }
    return clues;
  }

  let Some(exe) = exe_path else { return clues; };
  let exe_stem_low = exe.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
  if exe_stem_low == "riotclientservices" || exe_stem_low == "riotclientux" {
    return clues;
  }

  let (pe_prod, pe_desc) = read_pe_version_strings(&exe);
  clues.pe_product_name = pe_prod;
  clues.pe_file_desc = pe_desc;

  if let Some(stem) = exe.file_stem().and_then(|s| s.to_str()) {
    let raw_stem_clean = stem
      .trim_end_matches("-Win64-Shipping")
      .trim_end_matches("_Win64_Shipping")
      .trim_end_matches("-WinGDK-Shipping")
      .trim_end_matches("-Win32-Shipping");
    if let Some((mapped, app_id)) = map_known_codename(raw_stem_clean) {
      clues.exact_title = Some(mapped.to_string());
      if clues.steam_app_id.is_none() { clues.steam_app_id = app_id; }
    }
    let cl = clean_candidate_title(stem);
    if !cl.is_empty() && !is_generic_bad_clue(&cl) && !is_helper_exe(stem) {
      clues.exe_stem_clean = Some(cl);
    }
  }

  let mut cur_dir = exe.parent();
  let mut depth = 0usize;
  while let Some(dir) = cur_dir {
    if depth > 6 || dir.parent().is_none() {
      break;
    }

    if let (Some(parent), Some(dir_name)) = (dir.parent(), dir.file_name().and_then(|n| n.to_str())) {
      if parent.file_name().map(|n| n.eq_ignore_ascii_case("common")).unwrap_or(false) {
        if let Some(steamapps) = parent.parent() {
          if steamapps.file_name().map(|n| n.eq_ignore_ascii_case("steamapps")).unwrap_or(false) {
            let (acf_id, acf_title) = match_steam_acf_for_install_dir(steamapps, dir_name);
            if clues.steam_app_id.is_none() && acf_id.is_some() { clues.steam_app_id = acf_id; }
            if clues.exact_title.is_none() && acf_title.is_some() { clues.exact_title = acf_title; }
          }
        }
      }
    }

    if is_shared_root_dir(dir) {
      break;
    }

    if clues.steam_app_id.is_none() || clues.exact_title.is_none() {
      let (aid, gtitle) = find_appid_or_title_in_dir(dir);
      if clues.steam_app_id.is_none() && aid.is_some() { clues.steam_app_id = aid; }
      if clues.exact_title.is_none() && gtitle.is_some() { clues.exact_title = gtitle; }
    }

    if let Some(folder_raw) = dir.file_name().and_then(|n| n.to_str()) {
      if let Some((mapped, app_id)) = map_known_codename(folder_raw) {
        if clues.exact_title.is_none() { clues.exact_title = Some(mapped.to_string()); }
        if clues.steam_app_id.is_none() && app_id.is_some() { clues.steam_app_id = app_id; }
      }
      let cl = clean_candidate_title(folder_raw);
      if !cl.is_empty()
        && !is_generic_bad_clue(&cl)
        && !is_non_game_name(&cl)
        && !clues.folder_names.iter().any(|existing| compact(existing) == compact(&cl))
      {
        clues.folder_names.push(cl);
      }
    }

    cur_dir = dir.parent();
    depth += 1;
  }

  if clues.steam_app_id.is_none() {
    let mut check_dir = exe.parent();
    for _ in 0..5 {
      let Some(d) = check_dir else { break; };
      if is_shared_root_dir(d) { break; }
      let sw = d.join(r"Engine\Binaries\ThirdParty\Steamworks");
      if sw.is_dir() {
        if let Ok(rd) = std::fs::read_dir(&sw) {
          for ent in rd.flatten().take(6) {
            let w64 = ent.path().join("Win64");
            if w64.is_dir() {
              let (aid, _) = find_appid_or_title_in_dir(&w64);
              if aid.is_some() {
                clues.steam_app_id = aid;
                break;
              }
            }
          }
        }
      }
      if clues.steam_app_id.is_some() { break; }
      check_dir = d.parent();
    }
  }

  clues
}

// ======================= SCAN HELPERS =======================

fn reg_str(root: isize, key: &str, value: &str) -> Option<String> {
  let (k, v) = (wide_null(key), wide_null(value));
  let mut buf = [0u16; 1024];
  let mut cb = (buf.len() * 2) as u32;
  let status = unsafe {
    RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut cb)
  };
  if status != 0 { return None; }
  let len = ((cb as usize) / 2).min(buf.len());
  let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
  let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
  if s.is_empty() { None } else { Some(s) }
}

fn fixed_drives() -> Vec<String> {
  let mask = unsafe { GetLogicalDrives() };
  (0u8..26)
    .filter(|i| mask & (1u32 << i) != 0)
    .map(|i| format!("{}:\\", (b'A' + i) as char))
    .filter(|root| unsafe { GetDriveTypeW(wide_null(root).as_ptr()) } == DRIVE_FIXED)
    .collect()
}

fn env_dir(name: &str, fallback: &str) -> PathBuf {
  PathBuf::from(std::env::var(name).unwrap_or_else(|_| fallback.to_string()))
}

fn norm(name: &str) -> String {
  let mut out = String::new();
  let mut gap = false;
  for c in name.chars() {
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

fn compact(name: &str) -> String { norm(name).replace(' ', "") }

fn stable_id(prefix: &str, key: &str) -> String {
  let mut h: u64 = 0xcbf2_9ce4_8422_2325;
  for b in key.to_lowercase().bytes() {
    h ^= b as u64;
    h = h.wrapping_mul(0x0000_0100_0000_01b3);
  }
  format!("gm_{}_{:016x}", prefix, h)
}

fn is_non_game_name(name: &str) -> bool {
  const EXACT: &[&str] = &[
    "microsoft edge", "edge", "google chrome", "chrome", "opera", "opera browser", "opera gx browser", "firefox", "brave",
    "vivaldi", "tor browser", "recycle bin", "notepad", "cursor", "windsurf", "git", "git bash", "github desktop",
    "docker desktop", "postman", "whatsapp", "telegram", "discord", "spotify", "zoom", "zoom workplace", "skype", "slack",
    "anydesk", "teamviewer", "obs studio", "streamlabs desktop", "vlc media player", "potplayer", "itunes", "winrar",
    "7 zip file manager", "qbittorrent", "utorrent", "free download manager", "internet download manager", "steam",
    "steamvr", "epic games", "epic games launcher", "epic online services", "ea", "ea app", "ea desktop",
    "riot client", "riot client services", "riotclientservices", "riotclientux",
    "battle net", "ubisoft connect", "gog galaxy", "xbox", "hydra", "hydra launcher", "geforce experience",
    "armoury crate", "myasus", "g helper", "lenovo vantage", "msi afterburner", "rivatuner statistics server", "hwinfo64",
    "wallpaper engine", "lossless scaling", "soundpad", "rainmeter", "sharex", "lightshot", "capcut", "clipchamp",
    "blender", "unity hub", "unreal engine", "godot", "cheat engine", "wemod", "vortex", "curseforge", "overwolf",
    "porofessor", "blitz", "medal", "zm core", "core temp", "cloudflare warp", "cores", "shortcuts", "launcher",
    "controllerlab", "auraforge",
  ];
  const STARTS: &[&str] = &[
    "uninstall", "setup", "install ", "visual studio", "kaspersky", "avast", "malwarebytes", "bitdefender", "microsoft ",
    "adobe ", "davinci resolve", "nvidia ", "amd software", "crystaldisk", "cpu z", "gpu z", "python ", "node js",
    "steamworks ", "inno setup", "libreoffice", "wps office", "jetbrains",
  ];
  let n = norm(name);
  n.chars().count() < 2 || EXACT.contains(&n.as_str()) || STARTS.iter().any(|p| n.starts_with(p))
}

fn is_helper_exe(stem: &str) -> bool {
  const PARTS: &[&str] = &[
    "unins", "setup", "install", "crash", "redist", "directx", "dxsetup", "dotnet", "touchup", "cleanup", "activation",
    "easyanticheat", "battleye", "beservice", "updater", "helper", "prereq", "cefprocess", "subprocess", "reporter",
    "quicksfv", "verify", "md5", "sfv", "vc_redist", "vcredist", "physx", "openal", "ue4prereq", "ueprereq",
    "language", "config", "settings", "benchmark", "dedicated", "server", "editor", "modmanager",
    "riotclientservices", "riotclientux", "riotclientcrashhandler",
  ];
  let s = stem.to_lowercase();
  PARTS.iter().any(|p| s.contains(p))
}

fn pick_game_exe(dir: &Path, name: &str) -> Option<PathBuf> {
  const SKIP_DIRS: &[&str] = &["redist", "_redist", "_commonredist", "commonredist", "support", "directx", "engine", "dotnet", "easyanticheat", "battleye", "__installer", "crashreportclient"];
  let want = compact(name);
  let initials: String = norm(name).split(' ').filter_map(|w| w.chars().next()).collect();
  let mut best: Option<(i64, PathBuf)> = None;
  let mut todo: Vec<(PathBuf, i64)> = vec![(dir.to_path_buf(), 0)];
  let mut visited = 0;

  while let Some((d, depth)) = todo.pop() {
    visited += 1;
    if visited > 150 { break; }
    let Ok(rd) = std::fs::read_dir(&d) else { continue; };
    for ent in rd.flatten() {
      let p = ent.path();
      let Ok(meta) = ent.metadata() else { continue; };
      if meta.is_dir() {
        let dn = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
        if depth < 4 && !SKIP_DIRS.contains(&dn.as_str()) { todo.push((p, depth + 1)); }
        continue;
      }
      let is_exe = p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("exe")).unwrap_or(false);
      let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
      if !is_exe || is_helper_exe(&stem) { continue; }
      let s = compact(&stem);
      let mut score = ((meta.len() / 1_048_576) as i64).min(50) - depth * 6;
      if s == want { score += 100; }
      else if s.chars().count() >= 3 && want.chars().count() >= 3 && (want.contains(&s) || s.contains(&want)) { score += 60; }
      else if initials.chars().count() >= 2 && s == initials { score += 40; }
      if s.contains("shipping") { score += 18; }
      if s.contains("launcher") { score -= 15; }
      if best.as_ref().map(|b| score > b.0).unwrap_or(true) { best = Some((score, p)); }
    }
  }
  best.map(|b| b.1)
}

struct Found {
  out: Vec<DetectedApp>,
  names: HashSet<String>,
  paths: HashSet<String>,
}

impl Found {
  fn add_game(&mut self, prefix: &str, key: &str, name: &str, path: String) {
    let name = name.trim();
    let pkey = path.trim().to_ascii_lowercase();
    if name.is_empty() || pkey.is_empty() || self.paths.contains(&pkey) || !self.names.insert(compact(name)) {
      return;
    }
    self.paths.insert(pkey);
    self.out.push(DetectedApp {
      id: stable_id(prefix, key), name: name.to_string(), category: "game".into(), path, installed: true,
    });
  }

  fn add_app(&mut self, id: &str, name: &str, category: &str, path: Option<String>, fallback: &str) {
    let installed = path.is_some();
    self.out.push(DetectedApp {
      id: id.into(), name: name.into(), category: category.into(),
      path: path.unwrap_or_else(|| fallback.to_string()), installed,
    });
  }
}

fn first_existing(list: &[PathBuf]) -> Option<String> {
  list.iter().find(|p| p.exists()).map(|p| p.to_string_lossy().to_string())
}

// ======================= STEAM =======================

fn vdf_pair(line: &str) -> Option<(String, String)> {
  let parts: Vec<&str> = line.split('"').collect();
  if parts.len() < 4 { return None; }
  Some((parts[1].to_ascii_lowercase(), parts[3].replace("\\\\", "\\")))
}

fn steam_root(x86: &Path, pf: &Path) -> Option<PathBuf> {
  let from_reg = reg_str(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")
    .or_else(|| reg_str(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"))
    .map(|s| PathBuf::from(s.replace('/', "\\")));
  from_reg
    .into_iter()
    .chain([x86.join("Steam"), pf.join("Steam")])
    .find(|p| p.join("steam.exe").is_file())
}

fn scan_steam(found: &mut Found, root: &Path) {
  const NOT_GAMES: &[&str] = &["228980", "431960", "993090", "629520", "365670", "1905180", "250820"];
  let mut libs: Vec<PathBuf> = vec![root.to_path_buf()];
  if let Ok(txt) = std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")) {
    for (key, value) in txt.lines().filter_map(vdf_pair) {
      if key == "path" { libs.push(PathBuf::from(value)); }
    }
  }
  let mut seen_libs = HashSet::new();
  for lib in libs {
    if !seen_libs.insert(lib.to_string_lossy().to_lowercase()) { continue; }
    let Ok(rd) = std::fs::read_dir(lib.join("steamapps")) else { continue; };
    for ent in rd.flatten() {
      let file = ent.file_name().to_string_lossy().to_lowercase();
      if !file.starts_with("appmanifest_") || !file.ends_with(".acf") { continue; }
      let Ok(txt) = std::fs::read_to_string(ent.path()) else { continue; };
      let (mut id, mut name, mut flags) = (String::new(), String::new(), 4u32);
      for (key, value) in txt.lines().filter_map(vdf_pair) {
        match key.as_str() {
          "appid" if id.is_empty() => id = value,
          "name" if name.is_empty() => name = value,
          "stateflags" => flags = value.parse().unwrap_or(4),
          _ => {}
        }
      }
      let n = norm(&name);
      let tool = n.starts_with("steam linux runtime") || n.starts_with("steamworks")
        || n.starts_with("proton experimental") || n.starts_with("proton hotfix")
        || n.strip_prefix("proton ").and_then(|r| r.chars().next()).map(|c| c.is_ascii_digit()).unwrap_or(false);
      let fully_installed = flags & 4 != 0;
      if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) || tool || !fully_installed || NOT_GAMES.contains(&id.as_str()) { continue; }
      found.add_game("steam", &id, &name, format!("steam://rungameid/{}", id));
    }
  }
}

// ======================= RIOT (FIX #316) =======================

pub(crate) fn norm_win_path_key(s: &str) -> String {
  s.trim()
    .trim_matches('"')
    .trim_matches('\'')
    .replace('/', "\\")
    .trim_end_matches('\\')
    .to_ascii_lowercase()
}

pub(crate) fn path_is_within(child_norm: &str, parent_norm: &str) -> bool {
  !parent_norm.is_empty()
    && (child_norm == parent_norm
      || (child_norm.starts_with(parent_norm)
        && child_norm.as_bytes().get(parent_norm.len()) == Some(&b'\\')))
}

pub(crate) fn parse_riot_client_installs_candidates(json_text: &str, target: Option<&Path>) -> Vec<PathBuf> {
  let Ok(v) = serde_json::from_str::<serde_json::Value>(json_text) else {
    return Vec::new();
  };
  let mut out: Vec<PathBuf> = Vec::new();
  let mut seen: HashSet<String> = HashSet::new();
  let mut push_rc = |raw: &str| {
    let clean = raw.trim().trim_matches('"').replace('/', "\\");
    let key = clean.to_ascii_lowercase();
    if !clean.is_empty() && seen.insert(key) {
      out.push(PathBuf::from(clean));
    }
  };

  if let (Some(tp), Some(assoc)) = (target, v.get("associated_client").and_then(|x| x.as_object())) {
    let tp_norm = norm_win_path_key(&tp.to_string_lossy());
    let mut matched: Vec<(usize, String)> = assoc
      .iter()
      .filter_map(|(inst_dir, rc_val)| {
        let rc_str = rc_val.as_str()?;
        let inst_norm = norm_win_path_key(inst_dir);
        if path_is_within(&tp_norm, &inst_norm) {
          Some((inst_norm.len(), rc_str.to_string()))
        } else {
          None
        }
      })
      .collect();
    matched.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, rc_str) in matched {
      push_rc(&rc_str);
    }
  }

  for k in ["rc_live", "rc_default", "rc_esports"] {
    if let Some(s) = v.get(k).and_then(|x| x.as_str()) {
      push_rc(s);
    }
  }
  if let Some(pl) = v.get("patchlines").and_then(|x| x.as_object()) {
    for val in pl.values() {
      if let Some(s) = val.as_str() {
        push_rc(s);
      }
    }
  }
  if let Some(assoc) = v.get("associated_client").and_then(|x| x.as_object()) {
    for val in assoc.values() {
      if let Some(s) = val.as_str() {
        push_rc(s);
      }
    }
  }
  out
}

fn riot_client_for_target(program_data: &Path, drives: &[String], target: Option<&Path>) -> Option<PathBuf> {
  let from_file = std::fs::read_to_string(program_data.join(r"Riot Games\RiotClientInstalls.json"))
    .ok()
    .map(|t| parse_riot_client_installs_candidates(&t, target))
    .unwrap_or_default();
  from_file
    .into_iter()
    .chain(drives.iter().map(|d| PathBuf::from(d).join(r"Riot Games\Riot Client\RiotClientServices.exe")))
    .chain(drives.iter().map(|d| PathBuf::from(d).join(r"Games\Riot Games\Riot Client\RiotClientServices.exe")))
    .find(|p| p.is_file())
}

fn riot_client_path(program_data: &Path, drives: &[String]) -> Option<PathBuf> {
  riot_client_for_target(program_data, drives, None)
}

fn find_live_riot_client(target: Option<&Path>) -> Option<PathBuf> {
  let pd = env_dir("ProgramData", r"C:\ProgramData");
  let drives = fixed_drives();
  riot_client_for_target(&pd, &drives, target)
}

pub(crate) fn parse_riot_install_path_from_yaml(yaml_text: &str) -> Option<PathBuf> {
  yaml_text
    .lines()
    .find_map(|l| l.trim().strip_prefix("product_install_full_path:"))
    .map(|v| v.trim().trim_matches('"').trim_matches('\'').replace('/', "\\"))
    .filter(|s| !s.is_empty())
    .map(PathBuf::from)
}

pub(crate) fn infer_riot_product_from_exe_path(exe_path: &Path) -> Option<(String, String)> {
  let stem = exe_path.file_stem().and_then(|s| s.to_str())?.to_ascii_lowercase();
  let p_norm = norm_win_path_key(&exe_path.to_string_lossy());
  let patchline = if p_norm.contains("(pbe)") || p_norm.contains("\\pbe\\") || p_norm.ends_with("\\pbe") {
    "pbe"
  } else {
    "live"
  };
  match stem.as_str() {
    "leagueclient" | "leagueclientux" | "league of legends" => {
      let prod = if p_norm.contains("teamfight tactics") || p_norm.contains("teamfighttactics") {
        "teamfighttactics"
      } else {
        "league_of_legends"
      };
      Some((prod.to_string(), patchline.to_string()))
    }
    "valorant" | "valorant-win64-shipping" => Some(("valorant".to_string(), patchline.to_string())),
    "lor" => {
      if p_norm.contains("\\lor\\") || p_norm.contains("runeterra") || p_norm.contains("riot") {
        Some(("bacon".to_string(), patchline.to_string()))
      } else {
        None
      }
    }
    "lion-win64-shipping" | "2xko" | "2xko-win64-shipping" => {
      Some(("lion".to_string(), patchline.to_string()))
    }
    _ => None,
  }
}

fn resolve_riot_product_for_exe_in(exe_path: &Path, program_data: &Path) -> Option<(String, String)> {
  let exe_norm = norm_win_path_key(&exe_path.to_string_lossy());
  let mut best: Option<(usize, String, String)> = None;
  if let Ok(rd) = std::fs::read_dir(program_data.join(r"Riot Games\Metadata")) {
    for ent in rd.flatten() {
      let dir_name = ent.file_name().to_string_lossy().to_string();
      let Some((product, patchline)) = dir_name.split_once('.') else { continue; };
      let lower = product.to_ascii_lowercase();
      if patchline.is_empty() || patchline.contains('.') || lower.contains("riot_client") || lower.contains("vanguard") {
        continue;
      }
      let settings = ent.path().join(format!("{}.product_settings.yaml", dir_name));
      let Ok(txt) = std::fs::read_to_string(&settings) else { continue; };
      let Some(install) = parse_riot_install_path_from_yaml(&txt) else { continue; };
      let inst_norm = norm_win_path_key(&install.to_string_lossy());
      if path_is_within(&exe_norm, &inst_norm) {
        if best.as_ref().map(|b| inst_norm.len() > b.0).unwrap_or(true) {
          best = Some((inst_norm.len(), product.to_string(), patchline.to_string()));
        }
      }
    }
  }
  if let Some((_, prod, patch)) = best {
    return Some((prod, patch));
  }
  let (mut prod, patch) = infer_riot_product_from_exe_path(exe_path)?;
  if prod == "lion" && !program_data.join(r"Riot Games\Metadata\lion.live").is_dir() && program_data.join(r"Riot Games\Metadata\2xko.live").is_dir() {
    prod = "2xko".to_string();
  }
  Some((prod, patch))
}

fn resolve_riot_redirect_for_exe(exe_path: &Path) -> Option<(PathBuf, String)> {
  let pd = env_dir("ProgramData", r"C:\ProgramData");
  let (prod, patch) = resolve_riot_product_for_exe_in(exe_path, &pd)?;
  let drives = fixed_drives();
  let rc = riot_client_for_target(&pd, &drives, Some(exe_path))?;
  Some((rc, format!("--launch-product={} --launch-patchline={}", prod, patch)))
}

fn upgrade_scanned_riot_exe(exe: &Path) -> Option<(String, String)> {
  let pd = env_dir("ProgramData", r"C:\ProgramData");
  let (prod, patch) = resolve_riot_product_for_exe_in(exe, &pd)?;
  let title = map_known_codename(&prod).map(|(t, _)| t.to_string()).unwrap_or_default();
  let drives = fixed_drives();
  let cmd = if let Some(rc) = riot_client_for_target(&pd, &drives, Some(exe)) {
    format!("\"{}\" --launch-product={} --launch-patchline={}", rc.display(), prod, patch)
  } else {
    exe.to_string_lossy().to_string()
  };
  Some((title, cmd))
}

fn scan_riot(found: &mut Found, program_data: &Path, drives: &[String], client: Option<&Path>) {
  if let Ok(rd) = std::fs::read_dir(program_data.join(r"Riot Games\Metadata")) {
    for ent in rd.flatten() {
      let dir_name = ent.file_name().to_string_lossy().to_string();
      let Some((product, patchline)) = dir_name.split_once('.') else { continue; };
      let lower = product.to_lowercase();
      if patchline != "live" || lower.contains("riot_client") || lower.contains("vanguard") { continue; }
      let settings = ent.path().join(format!("{}.product_settings.yaml", dir_name));
      let Ok(txt) = std::fs::read_to_string(&settings) else { continue; };
      let Some(install) = parse_riot_install_path_from_yaml(&txt) else { continue; };
      if !install.is_dir() { continue; }

      let known = match lower.as_str() {
        "league_of_legends" => Some(("League of Legends", vec![install.join("LeagueClient.exe")])),
        "valorant" => Some(("VALORANT", vec![install.join("VALORANT.exe"), install.join(r"live\VALORANT.exe")])),
        _ => None,
      };
      if let Some((name, exes)) = known {
        if let Some(exe) = first_existing(&exes) {
          let launch = riot_client_for_target(program_data, drives, Some(&install))
            .or_else(|| client.map(Path::to_path_buf))
            .map(|rc| format!("\"{}\" --launch-product={} --launch-patchline={}", rc.display(), product, patchline))
            .unwrap_or(exe);
          found.add_game("riot", product, name, launch);
        }
        continue;
      }
      let mut folder = install.as_path();
      if folder.file_name().map(|n| n.eq_ignore_ascii_case("live")).unwrap_or(false) {
        folder = folder.parent().unwrap_or(folder);
      }
      let raw_folder_name = folder.file_name().and_then(|n| n.to_str()).unwrap_or("");
      let resolved_name = map_known_codename(&lower)
        .or_else(|| map_known_codename(raw_folder_name))
        .map(|(t, _)| t.to_string())
        .unwrap_or_else(|| clean_candidate_title(raw_folder_name));
      if let Some(rc) = riot_client_for_target(program_data, drives, Some(&install)).or_else(|| client.map(Path::to_path_buf)) {
        if !resolved_name.is_empty() {
          found.add_game(
            "riot",
            product,
            &resolved_name,
            format!("\"{}\" --launch-product={} --launch-patchline={}", rc.display(), product, patchline),
          );
        }
      }
    }
  }
  for d in drives {
    let base = PathBuf::from(d).join("Riot Games");
    if let Some(p) = first_existing(&[base.join(r"League of Legends\LeagueClient.exe")]) {
      let launch = riot_client_for_target(program_data, drives, Some(Path::new(&p)))
        .or_else(|| client.map(Path::to_path_buf))
        .map(|rc| format!("\"{}\" --launch-product=league_of_legends --launch-patchline=live", rc.display()))
        .unwrap_or(p);
      found.add_game("riot", "league_of_legends", "League of Legends", launch);
    }
    if let Some(p) = first_existing(&[base.join(r"VALORANT\live\VALORANT.exe")]) {
      let launch = riot_client_for_target(program_data, drives, Some(Path::new(&p)))
        .or_else(|| client.map(Path::to_path_buf))
        .map(|rc| format!("\"{}\" --launch-product=valorant --launch-patchline=live", rc.display()))
        .unwrap_or(p);
      found.add_game("riot", "valorant", "VALORANT", launch);
    }
    let lion_exe = base.join(r"2XKO\Live\Lion\Binaries\Win64\Lion-Win64-Shipping.exe");
    let twox_exe = base.join(r"2XKO\Live\2XKO.exe");
    if let Some(p) = first_existing(&[lion_exe.clone(), twox_exe]) {
      let prod_id = if lion_exe.is_file() || program_data.join(r"Riot Games\Metadata\lion.live").is_dir() { "lion" } else { "2xko" };
      let launch = riot_client_for_target(program_data, drives, Some(Path::new(&p)))
        .or_else(|| client.map(Path::to_path_buf))
        .map(|rc| format!("\"{}\" --launch-product={} --launch-patchline=live", rc.display(), prod_id))
        .unwrap_or(p);
      found.add_game("riot", prod_id, "2XKO", launch);
    }
  }
}

// ======================= EPIC =======================

fn scan_epic(found: &mut Found, program_data: &Path) {
  let Ok(rd) = std::fs::read_dir(program_data.join(r"Epic\EpicGamesLauncher\Data\Manifests")) else { return; };
  for ent in rd.flatten() {
    let p = ent.path();
    if p.extension().and_then(|e| e.to_str()) != Some("item") { continue; }
    let Some(v) = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { continue; };
    let text = |key: &str| v.get(key).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let is_game = v
      .get("AppCategories")
      .and_then(|c| c.as_array())
      .map(|c| c.iter().any(|x| x.as_str() == Some("games")))
      .unwrap_or(true);
    let incomplete = v.get("bIsIncompleteInstall").and_then(|x| x.as_bool()).unwrap_or(false);
    let (name, launch, app) = (text("DisplayName"), text("LaunchExecutable"), text("AppName"));
    if !is_game || incomplete || launch.is_empty() || is_non_game_name(&name) { continue; }
    let exe = PathBuf::from(text("InstallLocation")).join(launch.replace('/', "\\"));
    if exe.is_file() {
      let key = if app.is_empty() { name.clone() } else { app };
      found.add_game("epic", &key, &name, exe.to_string_lossy().replace('/', "\\"));
    }
  }
}

// ======================= GAME FOLDERS =======================

fn scan_game_folders(found: &mut Found, drives: &[String], x86: &Path) {
  let mut roots = vec![x86.join(r"Ubisoft\Ubisoft Game Launcher\games")];
  for d in drives {
    for sub in ["EA Games", r"Program Files\EA Games", "GOG Games", r"Program Files (x86)\GOG Galaxy\Games", "Games", "FitGirl Repacks", "DODI Repacks"] {
      roots.push(PathBuf::from(d).join(sub));
    }
  }
  for root in roots {
    let Ok(rd) = std::fs::read_dir(&root) else { continue; };
    for ent in rd.flatten().take(300) {
      let dir = ent.path();
      if !dir.is_dir() { continue; }
      let raw_name = ent.file_name().to_string_lossy().trim().to_string();
      let clean_name = clean_candidate_title(&raw_name);
      let base_name = if !clean_name.is_empty() { clean_name } else { raw_name.clone() };
      if is_non_game_name(&base_name) || found.names.contains(&compact(&base_name)) { continue; }
      if let Some(exe) = pick_game_exe(&dir, &base_name) {
        if let Some((riot_title, riot_cmd)) = upgrade_scanned_riot_exe(&exe) {
          if !riot_title.is_empty() && !found.names.contains(&compact(&riot_title)) {
            found.add_game("dir", &dir.to_string_lossy(), &riot_title, riot_cmd);
          }
          continue;
        }
        let final_name = if is_generic_bad_clue(&base_name) || base_name.chars().count() <= 3 {
          let (pe_prod, pe_desc) = read_pe_version_strings(&exe);
          pe_prod.or(pe_desc).unwrap_or(base_name)
        } else {
          base_name
        };
        if !is_non_game_name(&final_name) && !is_generic_bad_clue(&final_name) {
          found.add_game("dir", &dir.to_string_lossy(), &final_name, exe.to_string_lossy().to_string());
        }
      }
    }
  }
}

// ======================= DRIVE-WIDE PC GAME SCANNER (FIX #208) =======================

fn is_excluded_drive_dir(name_low: &str) -> bool {
  if name_low.is_empty() || name_low.starts_with('.') || name_low.starts_with('$') {
    return true;
  }
  const EXCLUDE: &[&str] = &[
    "windows", "programdata", "users", "recovery", "perflogs", "msocache", "intel", "amd",
    "nvidia", "drivers", "temp", "tmp", "appdata", "common files", "windowsapps", "windows defender",
    "windows mail", "windows media player", "windows nt", "windows photo viewer", "windows portable devices",
    "windows security", "windows sidebar", "internet explorer", "microsoft", "microsoft.net",
    "microsoft office", "microsoft visual studio", "microsoft sdks", "reference assemblies",
    "dotnet", "nodejs", "python", "python311", "python312", "python313", "git", "docker", "oracle",
    "java", "jetbrains", "android", "adobe", "autodesk", "kaspersky lab", "avast software", "avg",
    "bitdefender", "malwarebytes", "obs-studio", "discord", "spotify", "google", "mozilla firefox",
    "opera", "bravesoftware", "vivaldi", "steam", "steamapps", "epic games", "riot games", "ea games",
    "ubisoft", "gog galaxy", "node_modules", "target", "_archive", "dist", "installer_output",
    "cache", "shadercache", "logs", "crashdumps", "redist", "_redist", "_commonredist", "directx",
    "support", "easyanticheat", "battleye", "__installer", "system volume information",
    "controllerlab", "auraforge", "videos", "music", "pictures", "backups",
  ];
  EXCLUDE.contains(&name_low) || name_low.starts_with("_data_backup") || name_low.starts_with("windows.")
}

// Checks whether a directory contains unmistakable PC game runtime / engine signatures
fn dir_has_game_signature(dir: &Path) -> bool {
  let Ok(rd) = std::fs::read_dir(dir) else { return false; };
  let mut has_exe = false;
  let mut has_unity_data = false;
  let mut has_engine_dir = false;
  let mut has_binaries_dir = false;

  for ent in rd.flatten().take(120) {
    let fname = ent.file_name().to_string_lossy().to_ascii_lowercase();
    let is_dir = ent.file_type().map(|t| t.is_dir()).unwrap_or(false);
    if is_dir {
      if fname.ends_with("_data") { has_unity_data = true; }
      else if fname == "engine" { has_engine_dir = true; }
      else if fname == "binaries" { has_binaries_dir = true; }
      continue;
    }
    if fname.ends_with(".exe") {
      let stem = fname.trim_end_matches(".exe");
      if !is_helper_exe(stem) {
        has_exe = true;
      }
      if fname.ends_with("-win64-shipping.exe") || fname.ends_with("_win64_shipping.exe") {
        return true;
      }
    }
    if matches!(
      fname.as_str(),
      "unityplayer.dll" | "gameassembly.dll" | "steam_api.dll" | "steam_api64.dll"
        | "eossdk-win64-shipping.dll" | "bink2w64.dll" | "binkw64.dll" | "fmod.dll"
        | "fmodstudio.dll" | "nvngx_dlss.dll" | "dstorage.dll" | "steam_appid.txt"
        | "steam_emu.ini" | "tenoke.ini" | "rune.ini" | "codex.ini" | "onlinefix.ini"
        | "galaxy64.dll" | "uplay_r1_loader64.dll" | "uplay_r2_loader64.dll"
    ) || fname.starts_with("oo2core_")
      || (fname.starts_with("goggame-") && fname.ends_with(".info"))
    {
      return true;
    }
  }

  if has_exe && has_unity_data {
    return true;
  }
  if has_engine_dir && dir.join(r"Engine\Binaries").is_dir() {
    return true;
  }
  if has_binaries_dir && (dir.join(r"Binaries\Win64").is_dir() || dir.join(r"Binaries\Win32").is_dir()) {
    return true;
  }
  // Check common 1-level-deep game binary subdirs (e.g. bin\x64, x64, Game)
  for sub in [r"bin\x64", "x64", "bin", "Game", "Shipping"] {
    let sd = dir.join(sub);
    if sd.is_dir() {
      if sd.join("steam_api64.dll").is_file()
        || sd.join("steam_api.dll").is_file()
        || sd.join("UnityPlayer.dll").is_file()
        || sd.join("bink2w64.dll").is_file()
        || sd.join("steam_appid.txt").is_file()
      {
        return true;
      }
    }
  }
  false
}

// FIX #208: walks all fixed drives (bounded depth & 6 s budget) to discover standalone, repack,
// portable, and custom-location PC games while ignoring Windows/utility/uninstaller folders.
fn scan_all_drives_for_games(found: &mut Found, drives: &[String], profile: &Path) {
  let deadline = Instant::now() + Duration::from_secs(6);
  let mut visited_dirs: usize = 0;
  let mut queue: Vec<(PathBuf, u8)> = Vec::new();

  for d in drives {
    queue.push((PathBuf::from(d), 0));
  }
  // Also include user-created Games folder inside user profile if present
  let user_games = profile.join("Games");
  if user_games.is_dir() {
    queue.push((user_games, 1));
  }

  while let Some((dir, depth)) = queue.pop() {
    if visited_dirs >= 4500 || Instant::now() >= deadline {
      break;
    }
    visited_dirs += 1;

    if depth >= 1 {
      if let Some(dname) = dir.file_name().and_then(|n| n.to_str()) {
        let low_nm = dname.to_ascii_lowercase();
        if is_excluded_drive_dir(&low_nm) {
          continue;
        }
        if dir_has_game_signature(&dir) {
          let (_, gog_title) = find_appid_or_title_in_dir(&dir);
          let clean_dir = clean_candidate_title(dname);
          let base_name = gog_title.unwrap_or_else(|| if !clean_dir.is_empty() { clean_dir } else { dname.to_string() });
          if !is_non_game_name(&base_name) && !found.names.contains(&compact(&base_name)) {
            if let Some(exe) = pick_game_exe(&dir, &base_name) {
              if let Some((riot_title, riot_cmd)) = upgrade_scanned_riot_exe(&exe) {
                if !riot_title.is_empty() && !found.names.contains(&compact(&riot_title)) {
                  found.add_game("drive", &dir.to_string_lossy(), &riot_title, riot_cmd);
                }
                continue;
              }
              let final_name = if is_generic_bad_clue(&base_name) || base_name.chars().count() <= 3 {
                let (pe_prod, pe_desc) = read_pe_version_strings(&exe);
                pe_prod.or(pe_desc).unwrap_or(base_name)
              } else {
                base_name
              };
              if !is_non_game_name(&final_name) && !is_generic_bad_clue(&final_name) {
                found.add_game("drive", &dir.to_string_lossy(), &final_name, exe.to_string_lossy().to_string());
              }
            }
          }
          // Stop descending once a game root directory is identified
          continue;
        }
      }
    }

    if depth >= 3 {
      continue;
    }
    let Ok(rd) = std::fs::read_dir(&dir) else { continue; };
    for ent in rd.flatten().take(200) {
      let Ok(ft) = ent.file_type() else { continue; };
      if !ft.is_dir() || ft.is_symlink() {
        continue;
      }
      let p = ent.path();
      let low_nm = ent.file_name().to_string_lossy().to_ascii_lowercase();
      if !is_excluded_drive_dir(&low_nm) {
        queue.push((p, depth + 1));
      }
    }
  }
}

// ======================= SHORTCUTS =======================

unsafe fn com_slot(obj: *mut c_void, slot: usize) -> *const c_void {
  let vtbl = *(obj as *const *const *const c_void);
  *vtbl.add(slot)
}

unsafe fn com_release(obj: *mut c_void) {
  if obj.is_null() { return; }
  let f: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(com_slot(obj, 2));
  f(obj);
}

// FIX #282: read both IShellLinkW::GetPath (slot 3) and GetArguments (slot 10) for Riot game shortcuts
pub(crate) fn shortcut_target_and_args(lnk: &Path) -> (Option<PathBuf>, String) {
  unsafe {
    let mut link: *mut c_void = std::ptr::null_mut();
    if CoCreateInstance(&CLSID_SHELL_LINK, std::ptr::null_mut(), 1, &IID_ISHELL_LINK_W, &mut link) < 0 || link.is_null() {
      return (None, String::new());
    }
    let query: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32 = std::mem::transmute(com_slot(link, 0));
    let mut file: *mut c_void = std::ptr::null_mut();
    let mut target = None;
    let mut args_out = String::new();
    if query(link, &IID_IPERSIST_FILE, &mut file) >= 0 && !file.is_null() {
      let load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32 = std::mem::transmute(com_slot(file, 5));
      let w = wide_null(&lnk.to_string_lossy());
      if load(file, w.as_ptr(), 0) >= 0 {
        let get_path: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32 = std::mem::transmute(com_slot(link, 3));
        let mut buf = [0u16; 1024];
        if get_path(link, buf.as_mut_ptr(), buf.len() as i32, std::ptr::null_mut(), 0) >= 0 {
          let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
          if end > 0 { target = Some(PathBuf::from(String::from_utf16_lossy(&buf[..end]))); }
        }
        let get_args: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> i32 = std::mem::transmute(com_slot(link, 10));
        let mut abuf = [0u16; 1024];
        if get_args(link, abuf.as_mut_ptr(), abuf.len() as i32) >= 0 {
          let aend = abuf.iter().position(|&c| c == 0).unwrap_or(abuf.len());
          if aend > 0 { args_out = String::from_utf16_lossy(&abuf[..aend]).trim().to_string(); }
        }
      }
      com_release(file);
    }
    com_release(link);
    (target, args_out)
  }
}

pub(crate) fn resolve_lnk_with_com(lnk: &Path) -> (Option<PathBuf>, String) {
  let co = unsafe { CoInitializeEx(std::ptr::null_mut(), 0x2) };
  let out = shortcut_target_and_args(lnk);
  if co >= 0 {
    unsafe { CoUninitialize(); }
  }
  out
}

pub(crate) fn extract_riot_launch_product(text: &str) -> Option<String> {
  let low = text.to_ascii_lowercase();
  let idx = low.find("--launch-product=")?;
  let after = &low[idx + "--launch-product=".len()..];
  let prod: String = after
    .chars()
    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
    .collect();
  if prod.is_empty() || prod.contains("riot_client") || prod.contains("vanguard") {
    None
  } else {
    Some(prod)
  }
}

fn is_game_shortcut(p: &Path, ext: &str) -> bool {
  if ext == "url" {
    let Ok(bytes) = std::fs::read(p) else { return false; };
    let low = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
    return ["steam://rungameid/", "com.epicgames.launcher://apps/", "uplay://launch/", "link2ea://launchgame/"]
      .iter()
      .any(|u| low.contains(u));
  }
  const GAME_DIRS: &[&str] = &[
    r"\steamapps\common\", r"\epic games\", r"\riot games\", r"\ea games\", r"\gog games\", r"\gog galaxy\games\",
    r"\ubisoft game launcher\games\", r"\xboxgames\", r"\games\", r"\fitgirl repacks\", r"\dodi repacks\",
  ];
  const NOT_GAME_DIRS: &[&str] = &[r"\epic games\launcher\", r"\riot games\riot client\", r"\windows\"];
  let (Some(target), lnk_args) = shortcut_target_and_args(p) else { return false; };
  if extract_riot_launch_product(&lnk_args).is_some() && target.is_file() {
    return true;
  }
  let low = target.to_string_lossy().to_lowercase();
  let stem = target.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
  if !low.ends_with(".exe") || !target.is_file() || is_helper_exe(&stem) || NOT_GAME_DIRS.iter().any(|d| low.contains(d)) {
    return false;
  }
  GAME_DIRS.iter().any(|d| low.contains(d))
    || target.parent().map(dir_has_game_signature).unwrap_or(false)
}

fn collect_shortcuts(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
  let Ok(rd) = std::fs::read_dir(dir) else { return; };
  for ent in rd.flatten() {
    if out.len() >= 1500 { return; }
    let p = ent.path();
    if p.is_dir() {
      if depth > 0 { collect_shortcuts(&p, depth - 1, out); }
      continue;
    }
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "lnk" || ext == "url" { out.push(p); }
  }
}

fn scan_shortcuts(found: &mut Found, profile: &Path, app_data: &Path, program_data: &Path) {
  let mut links: Vec<PathBuf> = Vec::new();
  let mut desktops = vec![profile.join("Desktop"), profile.join(r"OneDrive\Desktop"), PathBuf::from(r"C:\Users\Public\Desktop")];
  if let Some(real) = reg_str(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders", "Desktop") {
    desktops.insert(0, PathBuf::from(real));
  }
  let mut seen = HashSet::new();
  for d in desktops {
    if seen.insert(d.to_string_lossy().to_lowercase()) { collect_shortcuts(&d, 0, &mut links); }
  }
  for base in [app_data, program_data] {
    collect_shortcuts(&base.join(r"Microsoft\Windows\Start Menu\Programs"), 2, &mut links);
  }

  let co = unsafe { CoInitializeEx(std::ptr::null_mut(), 0x2) };
  for p in links {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let raw_stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").trim();
    let clean_nm = clean_candidate_title(raw_stem);
    let name = if !clean_nm.is_empty() { clean_nm } else { raw_stem.trim_end_matches(" - Shortcut").to_string() };
    if is_non_game_name(&name) || is_generic_bad_clue(&name) || found.names.contains(&compact(&name)) { continue; }
    if is_game_shortcut(&p, &ext) {
      found.add_game("link", &name, &name, p.to_string_lossy().to_string());
    }
  }
  if co >= 0 { unsafe { CoUninitialize(); } }
}

// ======================= FULL SCAN =======================

#[tauri::command]
pub async fn scan_pc_apps(window: tauri::Window) -> Result<Vec<DetectedApp>, String> {
  crate::security::assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(|| {
    let la = env_dir("LOCALAPPDATA", "");
    let ad = env_dir("APPDATA", "");
    let pf = env_dir("ProgramFiles", r"C:\Program Files");
    let x86 = env_dir("ProgramFiles(x86)", r"C:\Program Files (x86)");
    let pd = env_dir("ProgramData", r"C:\ProgramData");
    let up = env_dir("USERPROFILE", "");
    let drives = fixed_drives();
    let start_menu = ad.join(r"Microsoft\Windows\Start Menu\Programs");
    let steam = steam_root(&x86, &pf);
    let riot = riot_client_path(&pd, &drives);
    let mut found = Found { out: Vec::new(), names: HashSet::new(), paths: HashSet::new() };

    found.add_app("ln_hydra", "Hydra Launcher", "launcher", first_existing(&[
      la.join(r"Programs\hydra\Hydra.exe"),
      la.join(r"hydra-launcher\Hydra.exe"),
      pf.join(r"Hydra\Hydra.exe"),
      start_menu.join("Hydra.lnk"),
    ]), "");
    found.add_app("ln_ea", "EA App", "launcher", first_existing(&[
      pf.join(r"Electronic Arts\EA Desktop\EA Desktop\EADesktop.exe"),
      pf.join(r"Electronic Arts\EA Desktop\EA Desktop\EALauncher.exe"),
      x86.join(r"Origin\Origin.exe"),
    ]), "");
    found.add_app("ln_steam", "Steam", "launcher",
      steam.as_ref().map(|r| r.join("steam.exe").to_string_lossy().to_string()), "steam://open/main");
    found.add_app("ln_riot", "Riot Client", "launcher",
      riot.as_ref().map(|p| p.to_string_lossy().to_string()), "");
    found.add_app("ln_epic", "Epic Games", "launcher", first_existing(&[
      x86.join(r"Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"),
      pf.join(r"Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"),
      x86.join(r"Epic Games\Launcher\Portal\Binaries\Win32\EpicGamesLauncher.exe"),
    ]), "");

    let discord_updater = la.join(r"Discord\Update.exe");
    let discord = if discord_updater.is_file() {
      Some(format!("\"{}\" --processStart Discord.exe", discord_updater.display()))
    } else {
      first_existing(&[start_menu.join(r"Discord Inc\Discord.lnk")])
    };
    found.add_app("cp_discord", "Discord", "companion", discord, "");
    found.add_app("cp_spotify", "Spotify", "companion", first_existing(&[
      ad.join(r"Spotify\Spotify.exe"),
      start_menu.join("Spotify.lnk"),
    ]), "");
    found.add_app("cp_obs", "OBS Studio", "companion", first_existing(&[
      pf.join(r"obs-studio\bin\64bit\obs64.exe"),
    ]), "");

    if let Some(root) = steam.as_ref() { scan_steam(&mut found, root); }
    scan_riot(&mut found, &pd, &drives, riot.as_deref());
    scan_epic(&mut found, &pd);
    scan_game_folders(&mut found, &drives, &x86);
    scan_shortcuts(&mut found, &up, &ad, &pd);
    // FIX #208: scan all fixed drives for standalone/repack/custom-folder games
    scan_all_drives_for_games(&mut found, &drives, &up);
    found.out
  })
  .await
  .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn game_titles_are_cleaned() {
    assert_eq!(clean_candidate_title("Elden Ring [FitGirl Repack]"), "ELDEN RING");
    assert_eq!(clean_candidate_title("Some_Game-Win64-Shipping.exe"), "Some Game");
    assert_eq!(clean_candidate_title("Stray v1.5.2"), "Stray");
  }

  #[test]
  fn launcher_files_and_options_are_read() {
    assert_eq!(extract_riot_launch_product("--launch-product=bacon --launch-patchline=live"), Some("bacon".to_string()));
    assert_eq!(extract_riot_launch_product("--launch-product=riot_client"), None);
    assert_eq!(split_args(r#"-a "two words" -b"#), vec!["-a", "two words", "-b"]);
    assert_eq!(vdf_pair("\t\"appid\"\t\t\"570\""), Some(("appid".to_string(), "570".to_string())));
    assert_eq!(parse_appid_from_ini_text("; note\nAppId=1245620\n"), Some(1245620));
  }

  #[test]
  fn helpers_and_network_files_are_refused() {
    assert!(is_helper_exe("UnityCrashHandler64"));
    assert!(!is_helper_exe("eldenring"));
    assert!(is_non_game_name("Riot Client"));
    assert!(!is_non_game_name("Hades"));
    assert!(spawn_target_sync(r"\\server\share\game.exe").is_err());
    assert!(spawn_target_sync("").is_err());
  }

  #[test]
  fn riot_product_args_and_direct_exes_redirect_to_riot_client() {
    assert_eq!(
      extract_riot_launch_product("--launch-product=league_of_legends --launch-patchline=live"),
      Some("league_of_legends".to_string())
    );
    assert_eq!(
      infer_riot_product_from_exe_path(Path::new(r"D:\Games\League of Legends\LeagueClient.exe")),
      Some(("league_of_legends".to_string(), "live".to_string()))
    );
    assert_eq!(
      infer_riot_product_from_exe_path(Path::new(r"D:\Games\League of Legends (PBE)\LeagueClient.exe")),
      Some(("league_of_legends".to_string(), "pbe".to_string()))
    );
    assert_eq!(
      infer_riot_product_from_exe_path(Path::new(r"D:\Games\Teamfight Tactics\Live\LeagueClient.exe")),
      Some(("teamfighttactics".to_string(), "live".to_string()))
    );
    assert_eq!(
      infer_riot_product_from_exe_path(Path::new(r"C:\Riot Games\VALORANT\live\VALORANT.exe")),
      Some(("valorant".to_string(), "live".to_string()))
    );
    assert_eq!(
      infer_riot_product_from_exe_path(Path::new(r"D:\Games\LoR\live\Game\LoR.exe")),
      Some(("bacon".to_string(), "live".to_string()))
    );
    assert_eq!(
      infer_riot_product_from_exe_path(Path::new(r"C:\Riot Games\2XKO\Live\Lion\Binaries\Win64\Lion-Win64-Shipping.exe")),
      Some(("lion".to_string(), "live".to_string()))
    );
    assert_eq!(
      infer_riot_product_from_exe_path(Path::new(r"D:\Games\ELDEN RING\Game\eldenring.exe")),
      None
    );

    let sample_json = r#"{
      "associated_client": {
        "D:/Games/League of Legends/": "D:/Games/000000000000/RiotClientServices.exe"
      },
      "rc_default": "C:/Riot Games/Riot Client/RiotClientServices.exe"
    }"#;
    let cands = parse_riot_client_installs_candidates(
      sample_json,
      Some(Path::new(r"D:\Games\League of Legends\LeagueClient.exe")),
    );
    assert_eq!(cands[0], PathBuf::from(r"D:\Games\000000000000\RiotClientServices.exe"));
    assert_eq!(
      parse_riot_install_path_from_yaml("product_install_full_path: \"D:/Games/League of Legends\"\n"),
      Some(PathBuf::from(r"D:\Games\League of Legends"))
    );
    assert!(path_is_within(
      &norm_win_path_key(r"D:\Games\League of Legends\LeagueClient.exe"),
      &norm_win_path_key("D:/Games/League of Legends/")
    ));
    assert!(!path_is_within(
      &norm_win_path_key(r"D:\Games\League of Legends (PBE)\LeagueClient.exe"),
      &norm_win_path_key("D:/Games/League of Legends/")
    ));
  }
}
