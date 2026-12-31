use crate::win_utils::wide_null;
use std::ffi::c_void;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[repr(C)]
pub(crate) struct OpenFileNameW {
  pub(crate) l_struct_size: u32,
  pub(crate) hwnd_owner: *mut c_void,
  pub(crate) h_instance: *mut c_void,
  pub(crate) lpstr_filter: *const u16,
  pub(crate) lpstr_custom_filter: *mut u16,
  pub(crate) n_max_cust_filter: u32,
  pub(crate) n_filter_index: u32,
  pub(crate) lpstr_file: *mut u16,
  pub(crate) n_max_file: u32,
  pub(crate) lpstr_file_title: *mut u16,
  pub(crate) n_max_file_title: u32,
  pub(crate) lpstr_initial_dir: *const u16,
  pub(crate) lpstr_title: *const u16,
  pub(crate) flags: u32,
  pub(crate) n_file_offset: u16,
  pub(crate) n_file_extension: u16,
  pub(crate) lpstr_def_ext: *const u16,
  l_cust_data: isize,
  lpfn_hook: *const c_void,
  lp_template_name: *const u16,
  pv_reserved: *mut c_void,
  dw_reserved: u32,
  flags_ex: u32,
}

#[link(name = "comdlg32")]
extern "system" {
  fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
  fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
}

const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
const OFN_EXPLORER: u32 = 0x0008_0000;

// FIX #17: serialize profile backup reads and atomic writes across async tasks
static PROFILE_IO_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub(crate) fn encode_base64(bytes: &[u8]) -> String {
  const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let mut out = Vec::with_capacity(((bytes.len() + 2) / 3) * 4);
  for chunk in bytes.chunks(3) {
    let b0 = chunk[0] as u32;
    let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
    let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
    let n = (b0 << 16) | (b1 << 8) | b2;
    out.push(TBL[((n >> 18) & 63) as usize]);
    out.push(TBL[((n >> 12) & 63) as usize]);
    out.push(if chunk.len() > 1 { TBL[((n >> 6) & 63) as usize] } else { b'=' });
    out.push(if chunk.len() > 2 { TBL[(n & 63) as usize] } else { b'=' });
  }
  unsafe { String::from_utf8_unchecked(out) }
}

fn appdata_profile_path() -> PathBuf {
  let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
  let dir = PathBuf::from(base).join("ZMCore");
  let _ = std::fs::create_dir_all(&dir);
  dir.join("zm_core_profile.json")
}

pub(crate) fn owner_hwnd_val(app: &AppHandle) -> isize {
  app.get_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0)
}

pub(crate) fn make_filter_wide(pairs: &[(&str, &str)]) -> Vec<u16> {
  let mut v = Vec::new();
  for (lbl, pat) in pairs {
    v.extend(lbl.encode_utf16());
    v.push(0);
    v.extend(pat.encode_utf16());
    v.push(0);
  }
  v.push(0);
  v
}

pub(crate) fn run_file_dialog_blocking(owner: isize, save: bool, title: &str, def_name: &str, def_ext: &str, filter: Vec<u16>) -> String {
  let (tx, rx) = std::sync::mpsc::channel::<String>();
  let title_w = wide_null(title);
  let ext_w = wide_null(def_ext);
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
    ofn.flags = if save {
      OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR
    } else {
      OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR
    };
    let ok = if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) };
    let res = if ok != 0 {
      let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
      String::from_utf16_lossy(&file_buf[..end]).trim().to_string()
    } else {
      String::new()
    };
    let _ = tx.send(res);
  });
  rx.recv().unwrap_or_default()
}

fn non_empty_array(v: &serde_json::Value, key: &str) -> bool {
  v.get(key)
    .and_then(|x| x.as_array())
    .map(|arr| !arr.is_empty())
    .unwrap_or(false)
}

// FIX #176: check whether games, sites, or offlineGames has at least one saved item
fn value_has_library_items(v: &serde_json::Value) -> bool {
  non_empty_array(v, "games")
    || non_empty_array(v, "sites")
    || non_empty_array(v, "offlineGames")
}

// FIX #176/#299: detect notes, wallpapers, themes, layouts, fonts, Home blocks, icons, gacha, repack watch,
// hotkeys, clip settings, and HUD customizations so look-only profiles are never skipped on AppData restore.
fn str_differs_ci(obj: &serde_json::Value, key: &str, def_val: &str) -> bool {
  obj
    .get(key)
    .and_then(|x| x.as_str())
    .map(|s| {
      let t = s.trim();
      !t.is_empty() && !t.eq_ignore_ascii_case(def_val)
    })
    .unwrap_or(false)
}

fn value_has_extra_profile_data(v: &serde_json::Value) -> bool {
  let has_notes = v
    .get("homeNotes")
    .and_then(|x| x.as_str())
    .map(|s| !s.trim().is_empty())
    .unwrap_or(false);
  let has_ui_custom = v
    .get("ui")
    .map(|u| {
      non_empty_array(u, "customThemes")
        || non_empty_array(u, "homeBlocks")
        || non_empty_array(u, "hiddenTabs")
        || u.get("wallpaperDataUrl").and_then(|x| x.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false)
        || u.get("customFont").and_then(|x| x.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false)
        || u.get("customGreeting").and_then(|x| x.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false)
        || u.get("ownFontFile").and_then(|x| x.as_bool()).unwrap_or(false)
        || str_differs_ci(u, "wallpaperKind", "image")
        || str_differs_ci(u, "themeId", "geforce")
        || str_differs_ci(u, "accent", "#76b900")
        || str_differs_ci(u, "layoutMode", "classic")
        || str_differs_ci(u, "fontPreset", "system")
        || str_differs_ci(u, "tabStyle", "pill")
        || str_differs_ci(u, "cardFinish", "matte")
        || str_differs_ci(u, "density", "normal")
        || str_differs_ci(u, "appIconId", "default")
        || str_differs_ci(u, "userName", "Player")
        || str_differs_ci(u, "badge", "ZM CORE")
        || u.get("fontScale").and_then(|x| x.as_u64()).map(|n| n != 100).unwrap_or(false)
        || u.get("autostart").and_then(|x| x.as_bool()).unwrap_or(false)
        || u.get("pinnedTop").and_then(|x| x.as_bool()).unwrap_or(false)
        || u.get("miniMode").and_then(|x| x.as_bool()).unwrap_or(false)
    })
    .unwrap_or(false);
  let has_gacha = v
    .get("gacha")
    .and_then(|x| x.as_array())
    .map(|arr| {
      arr.len() > 1
        || arr.iter().any(|b| {
          b.get("pulls").and_then(|p| p.as_u64()).unwrap_or(0) > 0
            || str_differs_ci(b, "name", "Limited Banner")
        })
    })
    .unwrap_or(false);
  let has_repack = v
    .get("repackWatch")
    .map(|rw| non_empty_array(rw, "items") || non_empty_array(rw, "customSources"))
    .unwrap_or(false);
  let has_hotkeys = v
    .get("hotkeys")
    .map(|hk| {
      str_differs_ci(hk, "main", "Alt+Shift+Z")
        || str_differs_ci(hk, "overlay", "Alt+Shift+O")
        || str_differs_ci(hk, "clip", "Alt+Shift+C")
    })
    .unwrap_or(false);
  let has_clips_cfg = v
    .get("clipsConfig")
    .map(|cc| {
      cc.get("customFolder").and_then(|x| x.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false)
        || str_differs_ci(cc, "backend", "nvidia")
        || cc.get("durationSec").and_then(|x| x.as_u64()).map(|n| n != 30).unwrap_or(false)
        || cc.get("maxStorageGb").and_then(|x| x.as_u64()).unwrap_or(0) > 0
    })
    .unwrap_or(false);
  let has_hud_cfg = v
    .get("overlayConfig")
    .map(|oc| {
      oc.get("visible").and_then(|x| x.as_bool()).unwrap_or(false)
        || oc.get("noBg").and_then(|x| x.as_bool()).unwrap_or(false)
        || str_differs_ci(oc, "preset", "nvidia_stats")
        || str_differs_ci(oc, "backdrop", "nv_tiles")
    })
    .unwrap_or(false);
  let has_autoclip = v
    .get("outplayedRules")
    .and_then(|x| x.as_array())
    .map(|arr| arr.iter().any(|r| r.get("mode").and_then(|m| m.as_str()) == Some("auto")))
    .unwrap_or(false);
  has_notes
    || has_ui_custom
    || has_gacha
    || has_repack
    || has_hotkeys
    || has_clips_cfg
    || has_hud_cfg
    || has_autoclip
    || non_empty_array(v, "customPingTargets")
    || non_empty_array(v, "photos")
    || non_empty_array(v, "savedThemes")
}

fn read_valid_json_obj(path: &Path) -> Option<(String, serde_json::Value)> {
  if !path.is_file() {
    return None;
  }
  let raw = std::fs::read_to_string(path).ok()?;
  let parsed = serde_json::from_str::<serde_json::Value>(&raw).ok()?;
  if !parsed.is_object() {
    return None;
  }
  Some((raw, parsed))
}

fn write_bytes_atomically(dest: &Path, bytes: &[u8], keep_bak: bool) -> Result<(), String> {
  let tmp = dest.with_extension("json.tmp");
  let bak = dest.with_extension("json.bak");
  {
    let mut f = File::create(&tmp).map_err(|e| format!("Could not create temp backup file: {}", e))?;
    f.write_all(bytes).map_err(|e| format!("Could not write temp backup file: {}", e))?;
    f.flush().map_err(|e| format!("Could not flush temp backup file: {}", e))?;
    f.sync_all().map_err(|e| format!("Could not sync temp backup file: {}", e))?;
  }

  if keep_bak && dest.is_file() && read_valid_json_obj(dest).is_some() {
    let _ = std::fs::copy(dest, &bak);
  }

  let mut last_err = String::new();
  for attempt in 0..3 {
    match std::fs::rename(&tmp, dest) {
      Ok(()) => return Ok(()),
      Err(e) => {
        last_err = e.to_string();
        if attempt < 2 {
          std::thread::sleep(Duration::from_millis(25));
        }
      }
    }
  }
  let _ = std::fs::remove_file(&tmp);
  Err(format!("Could not atomically replace backup file: {}", last_err))
}

// FIX #301: restrict profile backup and photo commands strictly to the main ZM Core window
#[tauri::command]
pub async fn pick_theme_photo_data_url(window: tauri::Window, app: AppHandle) -> Result<String, String> {
  crate::security::assert_main_window(&window)?;
  let owner = owner_hwnd_val(&app);
  tauri::async_runtime::spawn_blocking(move || {
    let filter = make_filter_wide(&[
      ("Images (*.png;*.jpg;*.jpeg;*.webp;*.bmp)", "*.png;*.jpg;*.jpeg;*.webp;*.bmp"),
      ("All Files (*.*)", "*.*"),
    ]);
    let picked = run_file_dialog_blocking(owner, false, "Select Photo / Wallpaper for Theme Extraction", "", "png", filter);
    if picked.is_empty() {
      return Ok(String::new());
    }
    let p = Path::new(&picked);
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    if bytes.is_empty() || bytes.len() > 22 * 1024 * 1024 {
      return Err("Image must be under 22 MB".into());
    }
    let mime = match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
      "png" => "image/png",
      "webp" => "image/webp",
      "bmp" => "image/bmp",
      _ => "image/jpeg",
    };
    Ok(format!("data:{};base64,{}", mime, encode_base64(&bytes)))
  })
  .await
  .map_err(|e| e.to_string())?
}

// FIX #17/#176: save AppData backup atomically (.tmp -> rename + .bak) and refuse to overwrite
// an existing populated backup with an empty library unless force is true.
#[tauri::command]
pub async fn save_appdata_backup(window: tauri::Window, json_payload: String, force: Option<bool>) -> Result<String, String> {
  crate::security::assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || {
    let lock = PROFILE_IO_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().ok();

    if json_payload.trim().len() < 10 {
      return Err("Empty payload".into());
    }
    let incoming_val: serde_json::Value = serde_json::from_str(&json_payload)
      .map_err(|e| format!("Invalid backup JSON: {}", e))?;
    if !incoming_val.is_object() {
      return Err("Backup payload must be a JSON object".into());
    }

    let dest = appdata_profile_path();
    let bak = dest.with_extension("json.bak");
    let force_write = force.unwrap_or(false);

    if !force_write {
      if let Some((_, existing_val)) = read_valid_json_obj(&dest).or_else(|| read_valid_json_obj(&bak)) {
        let ex_has_lib = value_has_library_items(&existing_val);
        let in_has_lib = value_has_library_items(&incoming_val);
        let ex_has_any = ex_has_lib || value_has_extra_profile_data(&existing_val);
        let in_has_any = in_has_lib || value_has_extra_profile_data(&incoming_val);
        if (ex_has_lib && !in_has_lib) || (ex_has_any && !in_has_any) {
          return Err(
            "Refused to overwrite non-empty AppData backup with an empty state (pass force: true to override)."
              .into(),
          );
        }
      }
    }

    write_bytes_atomically(&dest, json_payload.as_bytes(), true)?;
    Ok(dest.to_string_lossy().to_string())
  })
  .await
  .map_err(|e| e.to_string())?
}

// FIX #17/#176: load AppData backup and fall back to .bak if the primary file was interrupted or corrupted.
#[tauri::command]
pub async fn load_appdata_backup(window: tauri::Window) -> Result<String, String> {
  crate::security::assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(|| {
    let lock = PROFILE_IO_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().ok();

    let src = appdata_profile_path();
    if let Some((raw, _)) = read_valid_json_obj(&src) {
      return Ok(raw);
    }
    let bak = src.with_extension("json.bak");
    if let Some((bak_raw, _)) = read_valid_json_obj(&bak) {
      return Ok(bak_raw);
    }
    Ok(String::new())
  })
  .await
  .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
#[serde(default)]
pub struct AppdataBackupBundle {
  pub version: u32,
  pub playtime: Option<serde_json::Value>,
  pub guide: Option<crate::guide_ai::GuideBackupBundle>,
  pub web_prefs: Option<crate::webdock::WebPrefs>,
  pub adshield_off_sites: Option<Vec<String>>,
  pub own_font: Option<crate::custom_ui::OwnFontBackup>,
}

fn collect_appdata_backup_bundle() -> AppdataBackupBundle {
  AppdataBackupBundle {
    version: 1,
    playtime: crate::game_watcher::export_playtime_for_backup(),
    guide: Some(crate::guide_ai::export_guide_for_backup()),
    web_prefs: Some(crate::webdock::export_web_prefs_for_backup()),
    adshield_off_sites: Some(crate::adshield::export_off_sites()),
    own_font: crate::custom_ui::export_own_font_for_backup(),
  }
}

fn attach_appdata_bundle_to_state_json(state_json: &str, bundle: &AppdataBackupBundle) -> Result<String, String> {
  let mut root: serde_json::Value = serde_json::from_str(state_json)
    .map_err(|e| format!("Invalid state JSON for backup: {}", e))?;
  let obj = root.as_object_mut().ok_or_else(|| "State JSON must be an object.".to_string())?;
  let bval = serde_json::to_value(bundle).map_err(|e| e.to_string())?;
  obj.insert("zmAppdata".to_string(), bval);
  serde_json::to_string_pretty(&root).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_backup_dialog(window: tauri::Window, app: AppHandle, json_payload: String) -> Result<String, String> {
  crate::security::assert_main_window(&window)?;
  let owner = owner_hwnd_val(&app);
  tauri::async_runtime::spawn_blocking(move || {
    let filter = make_filter_wide(&[("ZM Core Backup (*.json)", "*.json")]);
    let dest = run_file_dialog_blocking(owner, true, "Export ZM Core Full Backup", "ZM_Core_Backup.json", "json", filter);
    if dest.is_empty() {
      return Ok(String::new());
    }
    let bundle = collect_appdata_backup_bundle();
    let full_json = attach_appdata_bundle_to_state_json(&json_payload, &bundle)
      .unwrap_or_else(|_| json_payload);
    let dest_path = Path::new(&dest);
    if write_bytes_atomically(dest_path, full_json.as_bytes(), false).is_err() {
      std::fs::write(dest_path, full_json.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(dest)
  })
  .await
  .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn import_backup_dialog(window: tauri::Window, app: AppHandle) -> Result<String, String> {
  crate::security::assert_main_window(&window)?;
  let owner = owner_hwnd_val(&app);
  tauri::async_runtime::spawn_blocking(move || {
    let filter = make_filter_wide(&[("ZM Core Backup (*.json)", "*.json"), ("All Files (*.*)", "*.*")]);
    let src = run_file_dialog_blocking(owner, false, "Import ZM Core Full Backup", "", "json", filter);
    if src.is_empty() {
      return Ok(String::new());
    }
    let meta = std::fs::metadata(&src).map_err(|e| e.to_string())?;
    if meta.len() > 35 * 1024 * 1024 {
      return Err("This file is too large to be a ZM Core backup.".into());
    }
    std::fs::read_to_string(&src).map_err(|e| e.to_string())
  })
  .await
  .map_err(|e| e.to_string())?
}

// FIX #299: restores AppData playtime, Guide AI chats/notes/wrong answers, Web Shield prefs, and own font
// only after customize_vault.js has validated the backup JSON structure.
#[tauri::command]
pub async fn restore_appdata_backup_bundle(window: tauri::Window, bundle: AppdataBackupBundle) -> Result<(), String> {
  crate::security::assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
    let mut errs: Vec<String> = Vec::new();
    if let Some(ref pt) = bundle.playtime {
      if let Err(e) = crate::game_watcher::restore_playtime_from_backup(pt) {
        errs.push(e);
      }
    }
    if let Some(ref gd) = bundle.guide {
      if let Err(e) = crate::guide_ai::restore_guide_from_backup(gd) {
        errs.push(e);
      }
    }
    if let Some(wp) = bundle.web_prefs {
      if let Err(e) = crate::webdock::restore_web_prefs_from_backup(wp) {
        errs.push(e);
      }
    }
    if let Some(sites) = bundle.adshield_off_sites {
      if let Err(e) = crate::adshield::restore_off_sites(sites) {
        errs.push(e);
      }
    }
    if let Some(ref font_b) = bundle.own_font {
      if let Err(e) = crate::custom_ui::restore_own_font_from_backup(font_b) {
        errs.push(e);
      }
    }
    if errs.is_empty() {
      Ok(())
    } else {
      Err(errs.join(" | "))
    }
  })
  .await
  .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn pictures_are_encoded_correctly() {
    for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
      assert_eq!(encode_base64(plain.as_bytes()), coded);
    }
  }

  // Works in the temporary folder. Your real backup is never opened.
  #[test]
  fn a_backup_keeps_the_copy_before_it() {
    let file = std::env::temp_dir().join(format!("zm_core_test_{}.json", std::process::id()));
    let copy = file.with_extension("json.bak");
    write_bytes_atomically(&file, br#"{"games":[1]}"#, true).unwrap();
    write_bytes_atomically(&file, br#"{"games":[2]}"#, true).unwrap();
    let (now, before) = (std::fs::read_to_string(&file).unwrap(), std::fs::read_to_string(&copy).unwrap());
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&copy);
    assert_eq!(now, r#"{"games":[2]}"#);
    assert_eq!(before, r#"{"games":[1]}"#);
  }

  #[test]
  fn look_only_profiles_count_as_saved_user_data() {
    let empty: serde_json::Value = serde_json::from_str(
      r##"{"games":[],"sites":[],"offlineGames":[],"homeNotes":"","gacha":[{"name":"Limited Banner","pulls":0}],"ui":{"themeId":"geforce","accent":"#76b900","layoutMode":"classic","fontPreset":"system","tabStyle":"pill","cardFinish":"matte","density":"normal","appIconId":"default","userName":"Player","badge":"ZM CORE","fontScale":100}}"##,
    ).unwrap();
    assert!(!value_has_library_items(&empty) && !value_has_extra_profile_data(&empty));
    let themed: serde_json::Value = serde_json::from_str(r#"{"ui":{"layoutMode":"hub"}}"#).unwrap();
    assert!(value_has_extra_profile_data(&themed));
    let hotkeys: serde_json::Value = serde_json::from_str(r#"{"hotkeys":{"clip":"F10"}}"#).unwrap();
    assert!(value_has_extra_profile_data(&hotkeys));
  }

  #[test]
  fn full_backup_attaches_and_sanitizes_appdata_bundle() {
    let pt = serde_json::json!({
      "entries": [{
        "key": "lib_1",
        "name": "Elden Ring",
        "exe_name": "eldenring.exe",
        "exe_path": "\\\\evil\\share\\eldenring.exe",
        "kind": "offline",
        "total_seconds": 7200,
        "finished": true
      }],
      "break_minutes": 9999
    });
    let clean_pt = crate::game_watcher::sanitize_backup_playtime_value(&pt).unwrap();
    assert_eq!(clean_pt["entries"][0]["exe_path"], "");
    assert_eq!(clean_pt["entries"][0]["finished"], true);
    assert_eq!(clean_pt["break_minutes"], 480);

    let chats = serde_json::json!({
      "profile": { "player_name": "Player", "game_progress": { "Elden Ring": "Leyndell" } },
      "threads": [{ "id": "gt_1", "title": "Boss help", "game": "Elden Ring", "messages": [{ "role": "user", "text": "hi" }] }]
    });
    let clean_chats = crate::guide_ai::sanitize_guide_chats_value(&chats).unwrap();
    assert_eq!(clean_chats["profile"]["game_progress"]["Elden Ring"], "Leyndell");

    let bundle = AppdataBackupBundle {
      version: 1,
      playtime: Some(clean_pt),
      guide: Some(crate::guide_ai::GuideBackupBundle {
        chats: Some(clean_chats),
        player_notes_txt: Some("Dex build".into()),
        wrong_answers: None,
      }),
      ..Default::default()
    };
    let merged = attach_appdata_bundle_to_state_json(r#"{"games":[]}"#, &bundle).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&merged).unwrap();
    assert_eq!(parsed["zmAppdata"]["version"], 1);
    assert_eq!(parsed["zmAppdata"]["guide"]["player_notes_txt"], "Dex build");
  }
}
