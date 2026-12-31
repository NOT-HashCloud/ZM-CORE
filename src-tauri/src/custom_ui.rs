// ZM Core v3.2 -- custom_ui.rs
// FIX #219: In-app Game Wallpaper Browser (Animated + Static HD/4K + Official Key Art)
//           with DNS-pinned HTTPS image fetching and Win32 SPI_SETDESKWALLPAPER desktop apply.
// FIX #222/#224: Changeable ZM Core App Icon with premultiplied-alpha multi-size .ico encoding
//           (16x16, 32x32, 48x48, 128x128), crisp 32x32 system tray downsample, Tauri 1.8.3
//           native .exe icon restore, and Desktop/Start Menu .lnk shortcut icon sync.
// FIX #225: Focus-Paused Live Video Wallpapers (L1-B local .mp4/.webm importer + 1-click direct
//           animated .mp4/.webm DNS-pinned HTTPS downloader, streamed in 64 KB chunks via a
//           token-authenticated 127.0.0.1 HTTP Range server with zero localStorage bloat).

use crate::security::{
  appdata_zmcore_dir, assert_main_window, assert_trusted_window, is_unc_or_network_path,
  resolve_and_pin_https, secure_curl_get, validate_public_web_url,
};
use crate::win_utils::{clean_command, wide_null, SYS32_CURL, SYS32_POWERSHELL};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::c_void;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Icon, Manager, Window};

const NO_WIN: u32 = 0x0800_0000;
const SPI_SETDESKWALLPAPER: u32 = 0x0014;
const SPIF_UPDATEINIFILE: u32 = 0x0001;
const SPIF_SENDCHANGE: u32 = 0x0002;
const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
const SHCNF_IDLIST: u32 = 0x0000;
const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const STGM_READWRITE: u32 = 0x0000_0002;

const MAX_WALLPAPER_BYTES: usize = 28 * 1024 * 1024;
const MAX_LIVE_DOWNLOAD_BYTES: usize = 56 * 1024 * 1024;
const MAX_LOCAL_LIVE_BYTES: u64 = 180 * 1024 * 1024;
const MAX_CONCURRENT_LIVE_STREAMS: usize = 8;

const WALL_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) ZMCore/3.2";
const BIN_META_MARKER: &[u8] = b"\n__ZM_BIN_META__:";
const ICON_STATE_MAGIC: &[u8; 8] = b"ZMICON01";

static LIVE_SERVER_TOKEN: OnceLock<String> = OnceLock::new();
static LIVE_SERVER_PORT: OnceLock<u16> = OnceLock::new();
static LIVE_WP_STATE: OnceLock<Mutex<LiveWpActive>> = OnceLock::new();
static ACTIVE_LIVE_STREAMS: AtomicUsize = AtomicUsize::new(0);
// FIX #278: the animated preview has its own slot, so it never touches the wallpaper in use.
static PREVIEW_STATE: OnceLock<Mutex<LiveWpActive>> = OnceLock::new();
static PREVIEW_TICKET: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Default)]
struct LiveWpActive {
  path: PathBuf,
  mime: String,
  ext: String,
  name: String,
  generation: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct LiveWpMetaDisk {
  file_name: String,
  display_name: String,
  mime: String,
  ext: String,
}

#[derive(Serialize, Clone, Default)]
pub struct LiveWallpaperInfo {
  pub stream_url: String,
  pub name: String,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct ComGuid {
  d1: u32,
  d2: u16,
  d3: u16,
  d4: [u8; 8],
}

const CLSID_SHELL_LINK: ComGuid = ComGuid {
  d1: 0x0002_1401,
  d2: 0,
  d3: 0,
  d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46],
};
const IID_ISHELL_LINK_W: ComGuid = ComGuid {
  d1: 0x0002_14F9,
  d2: 0,
  d3: 0,
  d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46],
};
const IID_IPERSIST_FILE: ComGuid = ComGuid {
  d1: 0x0000_010B,
  d2: 0,
  d3: 0,
  d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46],
};

#[link(name = "user32")]
extern "system" {
  fn SystemParametersInfoW(ui_action: u32, ui_param: u32, pv_param: *mut c_void, f_win_ini: u32) -> i32;
  fn LoadImageW(inst: *mut c_void, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> *mut c_void;
  fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
  fn SetClassLongPtrW(hwnd: *mut c_void, index: i32, value: isize) -> usize;
}

#[link(name = "shell32")]
extern "system" {
  fn SHChangeNotify(w_event_id: i32, u_flags: u32, dw_item1: *const c_void, dw_item2: *const c_void);
  fn ExtractIconExW(file: *const u16, idx: i32, large: *mut *mut c_void, small: *mut *mut c_void, n: u32) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
  fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
  fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
}

#[link(name = "advapi32")]
extern "system" {
  fn RegGetValueW(
    hkey: isize,
    sub_key: *const u16,
    value: *const u16,
    flags: u32,
    kind: *mut u32,
    data: *mut c_void,
    cb: *mut u32,
  ) -> i32;
  fn SystemFunction036(random_buffer: *mut u8, random_buffer_length: u32) -> u8;
}

#[link(name = "ole32")]
extern "system" {
  fn CoInitializeEx(pv: *mut c_void, co: u32) -> i32;
  fn CoUninitialize();
}

#[derive(Serialize, Clone)]
pub struct WallpaperItem {
  pub id: String,
  pub title: String,
  pub source: String,
  pub is_live: bool,
  pub resolution: String,
  pub thumb_url: String,
  pub full_url: String,
  pub page_url: String,
}

#[derive(Serialize, Clone)]
pub struct WallpaperSearchReport {
  pub items: Vec<WallpaperItem>,
  pub sources_note: String,
}

// ======================= PURE-RUST BASE64 =======================

const B64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8]) -> String {
  let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
  for chunk in data.chunks(3) {
    let b0 = chunk[0] as u32;
    let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
    let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
    let n = (b0 << 16) | (b1 << 8) | b2;
    out.push(B64_CHARS[((n >> 18) & 63) as usize] as char);
    out.push(B64_CHARS[((n >> 12) & 63) as usize] as char);
    if chunk.len() > 1 {
      out.push(B64_CHARS[((n >> 6) & 63) as usize] as char);
    } else {
      out.push('=');
    }
    if chunk.len() > 2 {
      out.push(B64_CHARS[(n & 63) as usize] as char);
    } else {
      out.push('=');
    }
  }
  out
}

fn b64_val(b: u8) -> Option<u32> {
  match b {
    b'A'..=b'Z' => Some((b - b'A') as u32),
    b'a'..=b'z' => Some((b - b'a' + 26) as u32),
    b'0'..=b'9' => Some((b - b'0' + 52) as u32),
    b'+' | b'-' => Some(62),
    b'/' | b'_' => Some(63),
    _ => None,
  }
}

fn b64_decode(raw: &str) -> Result<Vec<u8>, String> {
  let clean: Vec<u8> = raw
    .bytes()
    .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
    .collect();
  let mut out = Vec::with_capacity((clean.len() * 3) / 4 + 3);
  for chunk in clean.chunks(4) {
    if chunk.len() < 2 {
      return Err("Malformed base64 data.".into());
    }
    let v0 = b64_val(chunk[0]).ok_or_else(|| "Invalid base64 byte.".to_string())?;
    let v1 = b64_val(chunk[1]).ok_or_else(|| "Invalid base64 byte.".to_string())?;
    let v2 = if chunk.len() > 2 {
      b64_val(chunk[2]).ok_or_else(|| "Invalid base64 byte.".to_string())?
    } else {
      0
    };
    let v3 = if chunk.len() > 3 {
      b64_val(chunk[3]).ok_or_else(|| "Invalid base64 byte.".to_string())?
    } else {
      0
    };
    let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
    out.push(((n >> 16) & 0xFF) as u8);
    if chunk.len() > 2 {
      out.push(((n >> 8) & 0xFF) as u8);
    }
    if chunk.len() > 3 {
      out.push((n & 0xFF) as u8);
    }
  }
  Ok(out)
}

// ======================= DNS-PINNED BINARY FETCH =======================

fn split_bin_meta(stdout: &[u8]) -> Option<(&[u8], u16, String)> {
  let pos = stdout
    .windows(BIN_META_MARKER.len())
    .rposition(|w| w == BIN_META_MARKER)?;
  let body = &stdout[..pos];
  let meta = String::from_utf8_lossy(&stdout[pos + BIN_META_MARKER.len()..]);
  let (code_s, redir_s) = meta
    .trim_end_matches(|c| c == '\r' || c == '\n')
    .split_once('\t')
    .unwrap_or((meta.trim(), ""));
  let code = code_s.trim().parse::<u16>().unwrap_or(0);
  Some((body, code, redir_s.trim().to_string()))
}

fn secure_curl_get_bytes(raw_url: &str, max_sec: u32, max_bytes: usize) -> Result<Vec<u8>, String> {
  if !Path::new(SYS32_CURL).is_file() {
    return Err("System curl.exe was not found.".into());
  }
  let mut cur_url = raw_url.trim().to_string();
  let t_str = max_sec.clamp(5, 55).to_string();
  let capped_limit = max_bytes.clamp(8192, MAX_LIVE_DOWNLOAD_BYTES);
  let max_sz_str = capped_limit.to_string();

  for hop in 0..=4 {
    let (parsed, pin_opt) = resolve_and_pin_https(&cur_url)?;
    let url_str = parsed.to_string();

    let mut cmd = clean_command(SYS32_CURL);
    cmd.args([
      "-q",
      "-s",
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
      WALL_UA,
      "-w",
      "\n__ZM_BIN_META__:%{http_code}\t%{redirect_url}",
    ]);
    if let Some(ref pin) = pin_opt {
      cmd.args(["--resolve", pin]);
    }
    cmd.args(["--", &url_str]);
    cmd.creation_flags(NO_WIN);

    let out = cmd.output().map_err(|e| format!("curl failed: {}", e))?;
    if !out.status.success() {
      return Err(format!("Media download failed (code {:?}).", out.status.code()));
    }
    let Some((body, http_code, redir)) = split_bin_meta(&out.stdout) else {
      return Err("Malformed response from curl.".into());
    };

    if matches!(http_code, 301 | 302 | 303 | 307 | 308) {
      if hop >= 4 || redir.is_empty() {
        return Err("Too many redirects.".into());
      }
      let next = url::Url::parse(&redir)
        .or_else(|_| parsed.join(&redir))
        .map_err(|_| "Invalid redirect URL.".to_string())?;
      cur_url = next.to_string();
      continue;
    }

    if !(200..300).contains(&http_code) {
      return Err(format!("Remote host returned HTTP {}.", http_code));
    }
    if body.len() < 64 {
      return Err("Downloaded media was empty.".into());
    }
    return Ok(body[..body.len().min(capped_limit)].to_vec());
  }
  Err("Redirect limit exceeded.".into())
}

fn detect_image_mime_ext(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
  if bytes.len() >= 3 && bytes[0..3] == [0xFF, 0xD8, 0xFF] {
    Some(("image/jpeg", "jpg"))
  } else if bytes.len() >= 8 && bytes[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
    Some(("image/png", "png"))
  } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
    Some(("image/webp", "webp"))
  } else if bytes.len() >= 2 && &bytes[0..2] == b"BM" {
    Some(("image/bmp", "bmp"))
  } else {
    None
  }
}

fn detect_video_mime_ext(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
  if bytes.len() >= 12 && matches!(&bytes[4..8], b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide") {
    Some(("video/mp4", "mp4"))
  } else if bytes.len() >= 4 && bytes[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
    Some(("video/webm", "webm"))
  } else {
    None
  }
}

// ======================= FIX #219: GAME WALLPAPER SEARCH =======================

fn url_encode_q(s: &str) -> String {
  let mut out = String::new();
  for b in s.trim().bytes() {
    if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
      out.push(b as char);
    } else if b == b' ' {
      out.push_str("%20");
    } else {
      out.push_str(&format!("%{:02X}", b));
    }
  }
  out
}

fn clean_https_url(raw: &str) -> String {
  let t = raw.trim();
  if let Ok(u) = validate_public_web_url(t, false) {
    return u.to_string();
  }
  String::new()
}

fn strip_html_entities(raw: &str) -> String {
  let mut no_tags = String::with_capacity(raw.len());
  let mut in_tag = false;
  for ch in raw.chars() {
    if ch == '<' {
      in_tag = true;
    } else if ch == '>' {
      in_tag = false;
    } else if !in_tag {
      no_tags.push(ch);
    }
  }
  no_tags
    .replace("&amp;", "&")
    .replace("&#038;", "&")
    .replace("&quot;", "\"")
    .replace("&#8211;", "-")
    .replace("&#8212;", "-")
    .replace("&#8217;", "'")
    .replace("&#039;", "'")
    .replace("&apos;", "'")
    .replace("<![CDATA[", "")
    .replace("]]>", "")
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ")
}

fn extract_attr(tag: &str, attr: &str) -> String {
  let pat_dq = format!("{}=\"", attr);
  if let Some(pos) = tag.find(&pat_dq) {
    let rest = &tag[pos + pat_dq.len()..];
    if let Some(end) = rest.find('"') {
      return rest[..end].to_string();
    }
  }
  let pat_sq = format!("{}='", attr);
  if let Some(pos) = tag.find(&pat_sq) {
    let rest = &tag[pos + pat_sq.len()..];
    if let Some(end) = rest.find('\'') {
      return rest[..end].to_string();
    }
  }
  String::new()
}

fn search_animated_wallpapers(query: &str, page: u32) -> Vec<WallpaperItem> {
  let mut out = Vec::new();
  let mut seen = HashSet::new();
  let enc = url_encode_q(query);

  let wp_url = if enc.is_empty() {
    format!("https://moewalls.com/wp-json/wp/v2/posts?per_page=20&page={}&_embed=1", page)
  } else {
    format!("https://moewalls.com/wp-json/wp/v2/posts?search={}&per_page=20&page={}&_embed=1", enc, page)
  };

  if let Ok(body) = secure_curl_get(&wp_url, 9, 4 * 1024 * 1024, 2, WALL_UA) {
    if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&body) {
      for post in arr.into_iter().take(20) {
        let link = clean_https_url(post.get("link").and_then(|x| x.as_str()).unwrap_or(""));
        if link.is_empty() || !seen.insert(link.clone()) {
          continue;
        }
        let raw_title = post
          .pointer("/title/rendered")
          .and_then(|x| x.as_str())
          .unwrap_or("Animated Wallpaper");
        let title = strip_html_entities(raw_title)
          .trim_end_matches("Live Wallpaper")
          .trim()
          .to_string();
        let thumb = post
          .pointer("/yoast_head_json/og_image/0/url")
          .and_then(|x| x.as_str())
          .or_else(|| post.pointer("/_embedded/wp:featuredmedia/0/source_url").and_then(|x| x.as_str()))
          .or_else(|| post.get("jetpack_featured_media_url").and_then(|x| x.as_str()))
          .map(clean_https_url)
          .unwrap_or_default();
        if thumb.is_empty() {
          continue;
        }
        let id_num = post.get("id").and_then(|x| x.as_u64()).unwrap_or(out.len() as u64);
        out.push(WallpaperItem {
          id: format!("mw_{}", id_num),
          title: if title.is_empty() { "Animated Scene".into() } else { title },
          source: "Animated".into(),
          is_live: true,
          resolution: "Animated Loop".into(),
          thumb_url: thumb.clone(),
          full_url: thumb,
          page_url: link,
        });
      }
    }
  }

  if !out.is_empty() || page > 1 {
    return out;
  }

  let html_url = if enc.is_empty() {
    "https://moewalls.com/category/games/".to_string()
  } else {
    format!("https://moewalls.com/?s={}", enc)
  };
  if let Ok(html) = secure_curl_get(&html_url, 9, 3 * 1024 * 1024, 2, WALL_UA) {
    for chunk in html.split("<article").skip(1).take(14) {
      let block = chunk.split("</article>").next().unwrap_or(chunk);
      let Some(a_pos) = block.find("<a ") else { continue; };
      let a_tag = block[a_pos..].split('>').next().unwrap_or("");
      let href = clean_https_url(&extract_attr(a_tag, "href"));
      if href.is_empty() || !href.contains("moewalls.com/") || !seen.insert(href.clone()) {
        continue;
      }
      let title_attr = extract_attr(a_tag, "title");
      let Some(img_pos) = block.find("<img ") else { continue; };
      let img_tag = block[img_pos..].split('>').next().unwrap_or("");
      let raw_img = ["data-src", "data-lazy-src", "src"]
        .iter()
        .map(|k| extract_attr(img_tag, k))
        .find(|v| v.starts_with("https://"))
        .unwrap_or_default();
      let thumb = clean_https_url(&raw_img);
      if thumb.is_empty() {
        continue;
      }
      let alt = if !title_attr.is_empty() {
        title_attr
      } else {
        extract_attr(img_tag, "alt")
      };
      let clean_t = strip_html_entities(&alt)
        .trim_end_matches("Live Wallpaper")
        .trim()
        .to_string();
      out.push(WallpaperItem {
        id: format!("mwh_{}", out.len()),
        title: if clean_t.is_empty() { "Animated Scene".into() } else { clean_t },
        source: "Animated".into(),
        is_live: true,
        resolution: "Animated Loop".into(),
        thumb_url: thumb.clone(),
        full_url: thumb,
        page_url: href,
      });
    }
  }
  out
}

fn clean_min_res(raw: &str) -> String {
  match raw.trim() {
    r @ ("2560x1440" | "3440x1440" | "3840x2160" | "7680x4320") => r.to_string(),
    _ => "1920x1080".into(),
  }
}

fn search_hd_static(query: &str, min_res: &str, page: u32) -> Vec<WallpaperItem> {
  let mut out = Vec::new();
  let q = query.trim();
  let url = format!(
    "https://wallhaven.cc/api/v1/search?q={}&categories=110&purity=100&atleast={}&ratios={}&sorting=relevance&page={}",
    url_encode_q(if q.is_empty() { "video games" } else { q }),
    min_res,
    if min_res == "3440x1440" { "21x9" } else { "16x9,16x10" },
    page
  );
  let Ok(body) = secure_curl_get(&url, 10, 2 * 1024 * 1024, 2, WALL_UA) else { return out; };
  let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else { return out; };
  let Some(arr) = v.get("data").and_then(|d| d.as_array()) else { return out; };
  for item in arr {
    let text = |k: &str| item.get(k).and_then(|x| x.as_str()).unwrap_or("");
    let id = text("id");
    let full = clean_https_url(text("path"));
    let thumb = clean_https_url(item.pointer("/thumbs/large").and_then(|x| x.as_str()).unwrap_or(""));
    let size = item.get("file_size").and_then(|x| x.as_u64()).unwrap_or(0);
    if id.is_empty() || full.is_empty() || thumb.is_empty() || size > MAX_WALLPAPER_BYTES as u64 { continue; }
    out.push(WallpaperItem {
      id: format!("wh_{}", id),
      title: if q.is_empty() { format!("Game Wallpaper #{}", id) } else { q.to_string() },
      source: "Wallhaven".into(),
      is_live: false,
      resolution: text("resolution").to_string(),
      thumb_url: thumb,
      full_url: full,
      page_url: clean_https_url(text("url")),
    });
  }
  out
}

fn search_wallpapers_com(query: &str, page: u32) -> Vec<WallpaperItem> {
  let slug = query
    .to_lowercase()
    .split(|c: char| !c.is_ascii_alphanumeric())
    .filter(|w| !w.is_empty())
    .collect::<Vec<_>>()
    .join("-");
  if slug.is_empty() || page > 3 { return Vec::new(); }
  let url = format!("https://wallpapers.com/api/v1/keyword/{}?limit={}", slug, page * 20);
  let Ok(body) = secure_curl_get(&url, 9, 1024 * 1024, 2, WALL_UA) else { return Vec::new(); };
  let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else { return Vec::new(); };
  let Some(arr) = v.get("items").and_then(|x| x.as_array()) else { return Vec::new(); };
  arr
    .iter()
    .skip(((page - 1) * 20) as usize)
    .filter_map(|it| {
      let text = |k: &str| it.get(k).and_then(|x| x.as_str()).unwrap_or("");
      let (full, thumb) = (clean_https_url(text("high")), clean_https_url(text("thumb")));
      if full.is_empty() || thumb.is_empty() { return None; }
      Some(WallpaperItem {
        id: format!("wc_{}", it.get("id").and_then(|x| x.as_u64()).unwrap_or(0)),
        title: text("title").to_string(),
        source: "Wallpapers.com".into(),
        is_live: false,
        resolution: "HD".into(),
        thumb_url: thumb,
        full_url: full,
        page_url: clean_https_url(text("url")),
      })
    })
    .collect()
}

fn search_gog_art(query: &str) -> Vec<WallpaperItem> {
  let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
  let want = plain(query);
  let mut out = Vec::new();
  if want.len() < 3 { return out; }
  let url = format!("https://catalog.gog.com/v1/catalog?limit=10&query=like:{}&productType=in:game", url_encode_q(query));
  let Ok(body) = secure_curl_get(&url, 9, 2 * 1024 * 1024, 2, WALL_UA) else { return out; };
  let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else { return out; };
  for list in ["products", "dreamlistGames"] {
    let Some(arr) = v.get(list).and_then(|x| x.as_array()) else { continue; };
    for game in arr {
      let title = game.get("title").and_then(|x| x.as_str()).unwrap_or("");
      if !plain(title).starts_with(&want) || out.len() >= 12 { continue; }
      let page = clean_https_url(game.get("storeLink").and_then(|x| x.as_str()).unwrap_or(""));
      let Some(shots) = game.get("screenshots").and_then(|x| x.as_array()) else { continue; };
      for (i, s) in shots.iter().take(8).enumerate() {
        let full = clean_https_url(&s.as_str().unwrap_or("").replace("_{formatter}", ""));
        if full.is_empty() { continue; }
        out.push(WallpaperItem {
          id: format!("gog_{}_{}", plain(title), i),
          title: format!("{} - Shot {}", title, i + 1),
          source: "GOG".into(),
          is_live: false,
          resolution: "Screenshot".into(),
          thumb_url: full.clone(),
          full_url: full,
          page_url: page.clone(),
        });
      }
    }
  }
  out
}

fn search_official_game_art(query: &str) -> Vec<WallpaperItem> {
  let mut out = Vec::new();
  let q = query.trim();
  if q.is_empty() {
    return out;
  }
  let search_url = format!(
    "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
    url_encode_q(q)
  );
  let Ok(s_body) = secure_curl_get(&search_url, 7, 1024 * 1024, 2, WALL_UA) else {
    return out;
  };
  let Ok(sv) = serde_json::from_str::<serde_json::Value>(&s_body) else {
    return out;
  };
  let Some(items) = sv.get("items").and_then(|x| x.as_array()) else {
    return out;
  };

  for game in items.iter().take(2) {
    let Some(appid) = game.get("id").and_then(|x| x.as_u64()) else { continue; };
    let gname = game
      .get("name")
      .and_then(|x| x.as_str())
      .unwrap_or(q)
      .trim()
      .to_string();

    let hero = format!("https://cdn.akamai.steamstatic.com/steam/apps/{}/library_hero.jpg", appid);
    let page = format!("https://store.steampowered.com/app/{}/", appid);
    out.push(WallpaperItem {
      id: format!("st_hero_{}", appid),
      title: format!("{} — Key Art", gname),
      source: "Key Art".into(),
      is_live: false,
      resolution: "1920x620".into(),
      thumb_url: hero.clone(),
      full_url: hero,
      page_url: page.clone(),
    });

    let det_url = format!(
      "https://store.steampowered.com/api/appdetails?appids={}&filters=screenshots",
      appid
    );
    if let Ok(d_body) = secure_curl_get(&det_url, 7, 1024 * 1024, 2, WALL_UA) {
      if let Ok(dv) = serde_json::from_str::<serde_json::Value>(&d_body) {
        let ptr = format!("/{}/data/screenshots", appid);
        if let Some(shots) = dv.pointer(&ptr).and_then(|x| x.as_array()) {
          for (idx, sh) in shots.iter().take(4).enumerate() {
            let th = clean_https_url(sh.get("path_thumbnail").and_then(|x| x.as_str()).unwrap_or(""));
            let fl = clean_https_url(sh.get("path_full").and_then(|x| x.as_str()).unwrap_or(""));
            if !th.is_empty() && !fl.is_empty() {
              out.push(WallpaperItem {
                id: format!("st_ss_{}_{}", appid, idx),
                title: format!("{} — Scene {}", gname, idx + 1),
                source: "Official HD".into(),
                is_live: false,
                resolution: "1920x1080".into(),
                thumb_url: th,
                full_url: fl,
                page_url: page.clone(),
              });
            }
          }
        }
      }
    }
  }
  out
}

#[tauri::command]
pub async fn search_game_wallpapers(
  window: Window,
  query: String,
  filter: String,
  resolution: Option<String>,
  page: Option<u32>,
) -> Result<WallpaperSearchReport, String> {
  assert_trusted_window(&window)?;
  let min_res = clean_min_res(&resolution.unwrap_or_default());
  let pg = page.unwrap_or(1).clamp(1, 20);
  let q: String = query.trim().chars().take(90).collect();
  let flt = filter.trim().to_ascii_lowercase();

  tauri::async_runtime::spawn_blocking(move || -> WallpaperSearchReport {
    let want_live = flt != "static";
    let want_static = flt != "live";

    let h_moe = if want_live {
      let q_cl = q.clone();
      Some(std::thread::spawn(move || search_animated_wallpapers(&q_cl, pg)))
    } else {
      None
    };
    let h_wh = if want_static {
      let q_cl = q.clone();
      let r_cl = min_res.clone();
      Some(std::thread::spawn(move || search_hd_static(&q_cl, &r_cl, pg)))
    } else {
      None
    };
    // These sites do not state an exact size, so they are only used for the 1080p choice.
    let any_size = want_static && !q.is_empty() && min_res == "1920x1080";
    let h_wc = if any_size {
      let q_cl = q.clone();
      Some(std::thread::spawn(move || search_wallpapers_com(&q_cl, pg)))
    } else {
      None
    };
    let h_gog = if any_size && pg == 1 {
      let q_cl = q.clone();
      Some(std::thread::spawn(move || search_gog_art(&q_cl)))
    } else {
      None
    };
    let h_st = if any_size && pg == 1 {
      let q_cl = q.clone();
      Some(std::thread::spawn(move || search_official_game_art(&q_cl)))
    } else {
      None
    };

    let moe = h_moe.and_then(|h| h.join().ok()).unwrap_or_default();
    let wh = h_wh.and_then(|h| h.join().ok()).unwrap_or_default();
    let st = h_st.and_then(|h| h.join().ok()).unwrap_or_default();

    let note = format!(
      "Animated: {} · Static HD: {} · Official Art: {}",
      moe.len(),
      wh.len(),
      st.len()
    );

    let wc = h_wc.and_then(|h| h.join().ok()).unwrap_or_default();
    let gog = h_gog.and_then(|h| h.join().ok()).unwrap_or_default();
    let note = format!("{} · Wallpapers.com: {} · GOG: {}", note, wc.len(), gog.len());
    let mut items = Vec::with_capacity(moe.len() + wh.len() + st.len());
    items.extend(moe);
    items.extend(wh);
    items.extend(wc);
    items.extend(st);
    items.extend(gog);

    WallpaperSearchReport {
      items,
      sources_note: note,
    }
  })
  .await
  .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn fetch_wallpaper_data_url(window: Window, image_url: String) -> Result<String, String> {
  assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    let bytes = secure_curl_get_bytes(&image_url, 20, MAX_WALLPAPER_BYTES)?;
    let (mime, _) = detect_image_mime_ext(&bytes)
      .ok_or_else(|| "Remote URL did not return a valid PNG, JPEG, or WEBP image.".to_string())?;
    Ok(format!("data:{};base64,{}", mime, b64_encode(&bytes)))
  })
  .await
  .map_err(|e| e.to_string())?
}

fn apply_windows_desktop_file(path: &Path) -> Result<String, String> {
  let full = path.to_string_lossy().to_string();
  let w = wide_null(&full);
  let ok = unsafe {
    SystemParametersInfoW(
      SPI_SETDESKWALLPAPER,
      0,
      w.as_ptr() as *mut c_void,
      SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
    )
  };
  if ok == 0 {
    Err("Windows rejected the desktop wallpaper update.".into())
  } else {
    Ok(full)
  }
}

fn wallpapers_cache_dir() -> PathBuf {
  let dir = appdata_zmcore_dir().join("wallpapers");
  let _ = std::fs::create_dir_all(&dir);
  dir
}

// Prunes only old static desktop images (zm_wallpaper_*), never touching active zm_live_* video files
fn prune_old_wallpapers(dir: &Path) {
  let Ok(rd) = std::fs::read_dir(dir) else { return; };
  let mut files: Vec<(SystemTime, PathBuf)> = rd
    .flatten()
    .filter_map(|e| {
      let nm = e.file_name().to_string_lossy().to_string();
      if !nm.starts_with("zm_wallpaper_") {
        return None;
      }
      let m = e.metadata().ok()?;
      if !m.is_file() {
        return None;
      }
      Some((m.modified().unwrap_or(UNIX_EPOCH), e.path()))
    })
    .collect();
  // FIX #280: Windows only needs the picture in use, so older ones are removed.
  if files.len() <= 1 {
    return;
  }
  files.sort_by(|a, b| b.0.cmp(&a.0));
  for (_, old) in files.into_iter().skip(1) {
    let _ = std::fs::remove_file(old);
  }
}

#[tauri::command]
pub async fn set_desktop_wallpaper_from_url(window: Window, image_url: String) -> Result<String, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    let bytes = secure_curl_get_bytes(&image_url, 22, MAX_WALLPAPER_BYTES)?;
    let (_, ext) = detect_image_mime_ext(&bytes)
      .ok_or_else(|| "Downloaded file is not a valid image.".to_string())?;
    if ext == "webp" {
      return Ok(format!("WEBP_CONVERT:data:image/webp;base64,{}", b64_encode(&bytes)));
    }
    let dir = wallpapers_cache_dir();
    let ts = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map(|d| d.as_millis())
      .unwrap_or(1);
    let dest = dir.join(format!("zm_wallpaper_{}.{}", ts, ext));
    std::fs::write(&dest, &bytes).map_err(|e| format!("Could not save wallpaper: {}", e))?;
    prune_old_wallpapers(&dir);
    apply_windows_desktop_file(&dest)
  })
  .await
  .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn set_desktop_wallpaper_data_url(window: Window, data_url: String) -> Result<String, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    let (_, b64_part) = data_url
      .trim()
      .split_once(";base64,")
      .ok_or_else(|| "Expected a base64 image data URL.".to_string())?;
    let bytes = b64_decode(b64_part)?;
    let (_, ext) = detect_image_mime_ext(&bytes)
      .ok_or_else(|| "Decoded image was not PNG/JPEG.".to_string())?;
    let dir = wallpapers_cache_dir();
    let ts = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map(|d| d.as_millis())
      .unwrap_or(1);
    let dest = dir.join(format!("zm_wallpaper_{}.{}", ts, ext));
    std::fs::write(&dest, &bytes).map_err(|e| format!("Could not save wallpaper: {}", e))?;
    prune_old_wallpapers(&dir);
    apply_windows_desktop_file(&dest)
  })
  .await
  .map_err(|e| e.to_string())?
}

// ======================= FIX #225: FOCUS-PAUSED LIVE VIDEO WALLPAPERS =======================

fn live_wp_mutex() -> &'static Mutex<LiveWpActive> {
  LIVE_WP_STATE.get_or_init(|| Mutex::new(LiveWpActive::default()))
}

fn live_meta_path() -> PathBuf {
  wallpapers_cache_dir().join("live_wallpaper_meta.json")
}

fn generate_live_token_32() -> String {
  let mut raw = [0u8; 16];
  let ok = unsafe { SystemFunction036(raw.as_mut_ptr(), raw.len() as u32) };
  if ok == 0 || raw.iter().all(|&b| b == 0) {
    let nanos = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0x7f4a_7c15_9e37_79b9);
    let mix = nanos ^ ((std::process::id() as u128) << 64) ^ 0xa5a5_5a5a_c3c3_3c3cu128;
    raw.copy_from_slice(&mix.to_le_bytes());
  }
  let mut s = String::with_capacity(32);
  for b in raw {
    s.push_str(&format!("{:02x}", b));
  }
  s
}

fn live_server_token() -> &'static str {
  LIVE_SERVER_TOKEN.get_or_init(generate_live_token_32).as_str()
}

struct StreamPermit;
impl Drop for StreamPermit {
  fn drop(&mut self) {
    ACTIVE_LIVE_STREAMS.fetch_sub(1, Ordering::SeqCst);
  }
}

fn handle_live_video_client(mut stream: TcpStream) {
  let prev = ACTIVE_LIVE_STREAMS.fetch_add(1, Ordering::SeqCst);
  let _permit = StreamPermit;
  if prev >= MAX_CONCURRENT_LIVE_STREAMS {
    return;
  }
  if !stream.peer_addr().map(|a| a.ip().is_loopback()).unwrap_or(false) {
    return;
  }
  let _ = stream.set_read_timeout(Some(Duration::from_millis(2000)));
  let _ = stream.set_write_timeout(Some(Duration::from_secs(12)));

  let mut hdr_buf: Vec<u8> = Vec::with_capacity(2048);
  let mut chunk = [0u8; 2048];
  let deadline = Instant::now() + Duration::from_secs(2);
  let hdr_end = loop {
    if let Some(pos) = hdr_buf.windows(4).position(|w| w == b"\r\n\r\n") {
      break pos;
    }
    if hdr_buf.len() >= 16 * 1024 || Instant::now() >= deadline {
      return;
    }
    match stream.read(&mut chunk) {
      Ok(0) | Err(_) => return,
      Ok(n) => hdr_buf.extend_from_slice(&chunk[..n]),
    }
  };

  let req_txt = String::from_utf8_lossy(&hdr_buf[..hdr_end]);
  let mut lines = req_txt.split("\r\n");
  let first = lines.next().unwrap_or("");
  let mut parts = first.split_whitespace();
  let method = parts.next().unwrap_or("");
  let path = parts.next().unwrap_or("");
  if method != "GET" && method != "HEAD" {
    let _ = stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    return;
  }

  let expected_prefix = format!("/zm_live/{}/", live_server_token());
  if !path.starts_with(&expected_prefix) {
    let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    return;
  }

  let mut range_hdr: Option<String> = None;
  for line in lines {
    if let Some((k, v)) = line.split_once(':') {
      if k.trim().eq_ignore_ascii_case("range") {
        range_hdr = Some(v.trim().to_string());
        break;
      }
    }
  }

  let wants_preview = path[expected_prefix.len()..].starts_with("preview");
  let slot = if wants_preview { preview_mutex() } else { live_wp_mutex() };
  let (file_path, mime) = {
    let guard = match slot.lock() {
      Ok(g) => g,
      Err(p) => p.into_inner(),
    };
    (guard.path.clone(), guard.mime.clone())
  };

  if file_path.as_os_str().is_empty() || !file_path.is_file() {
    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    return;
  }
  let Ok(mut file) = File::open(&file_path) else {
    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    return;
  };
  let Ok(meta) = file.metadata() else { return; };
  let total_len = meta.len();
  if total_len == 0 {
    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    return;
  }
  let ctype = if mime.is_empty() { "video/mp4" } else { mime.as_str() };

  let (status_line, start_pos, send_len, content_range_line) = if let Some(ref rh) = range_hdr {
    if let Some(spec) = rh.strip_prefix("bytes=").or_else(|| rh.strip_prefix("BYTES=")) {
      let first_range = spec.split(',').next().unwrap_or(spec).trim();
      let (s_part, e_part) = first_range.split_once('-').unwrap_or((first_range, ""));
      let start = s_part.trim().parse::<u64>().unwrap_or(0);
      let end = if e_part.trim().is_empty() {
        total_len - 1
      } else {
        e_part.trim().parse::<u64>().unwrap_or(total_len - 1).min(total_len - 1)
      };
      if start >= total_len || start > end {
        let hdr = format!(
          "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
          total_len
        );
        let _ = stream.write_all(hdr.as_bytes());
        return;
      }
      let len = end - start + 1;
      (
        "HTTP/1.1 206 Partial Content",
        start,
        len,
        format!("Content-Range: bytes {}-{}/{}\r\n", start, end, total_len),
      )
    } else {
      ("HTTP/1.1 200 OK", 0u64, total_len, String::new())
    }
  } else {
    ("HTTP/1.1 200 OK", 0u64, total_len, String::new())
  };

  let resp_hdr = format!(
    "{}\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\n{}Content-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nAccess-Control-Allow-Origin: https://tauri.localhost\r\nConnection: close\r\n\r\n",
    status_line, ctype, content_range_line, send_len
  );
  if stream.write_all(resp_hdr.as_bytes()).is_err() {
    return;
  }
  if method == "HEAD" {
    let _ = stream.flush();
    return;
  }
  if start_pos > 0 && file.seek(SeekFrom::Start(start_pos)).is_err() {
    return;
  }

  let mut remaining = send_len;
  let mut buf = [0u8; 65_536];
  while remaining > 0 {
    let want = (remaining as usize).min(buf.len());
    match file.read(&mut buf[..want]) {
      Ok(0) | Err(_) => break,
      Ok(n) => {
        if stream.write_all(&buf[..n]).is_err() {
          break;
        }
        remaining = remaining.saturating_sub(n as u64);
      }
    }
  }
  let _ = stream.flush();
}

fn ensure_live_video_server() -> Result<u16, String> {
  if let Some(&p) = LIVE_SERVER_PORT.get() {
    return Ok(p);
  }
  let listener = TcpListener::bind("127.0.0.1:0")
    .map_err(|e| format!("Could not bind local live-wallpaper server: {}", e))?;
  let port = listener
    .local_addr()
    .map_err(|e| format!("Could not read local server port: {}", e))?
    .port();

  if LIVE_SERVER_PORT.set(port).is_ok() {
    std::thread::spawn(move || {
      for stream in listener.incoming().flatten() {
        std::thread::spawn(move || handle_live_video_client(stream));
      }
    });
  }
  Ok(*LIVE_SERVER_PORT.get().unwrap_or(&port))
}

fn cleanup_old_live_videos(dir: &Path, keep_file_name: &str) {
  let Ok(rd) = std::fs::read_dir(dir) else { return; };
  for ent in rd.flatten() {
    let nm = ent.file_name().to_string_lossy().to_string();
    if nm.starts_with("zm_live_") && !nm.eq_ignore_ascii_case(keep_file_name) {
      let _ = std::fs::remove_file(ent.path());
    }
  }
}

fn activate_saved_live_video(file_name: &str, display_name: &str, mime: &str, ext: &str) -> Result<LiveWallpaperInfo, String> {
  let dir = wallpapers_cache_dir();
  let full_path = dir.join(file_name);
  if !full_path.is_file() {
    return Err("Saved live wallpaper video was not found.".into());
  }
  let port = ensure_live_video_server()?;
  let clean_name: String = display_name.trim().chars().take(80).collect();
  let shown = if clean_name.is_empty() { "Live Wallpaper".to_string() } else { clean_name };

  let gen = {
    let mut g = match live_wp_mutex().lock() {
      Ok(guard) => guard,
      Err(p) => p.into_inner(),
    };
    g.generation = g.generation.wrapping_add(1).max(1);
    g.path = full_path;
    g.mime = mime.to_string();
    g.ext = ext.to_string();
    g.name = shown.clone();
    g.generation
  };

  let meta = LiveWpMetaDisk {
    file_name: file_name.to_string(),
    display_name: shown.clone(),
    mime: mime.to_string(),
    ext: ext.to_string(),
  };
  if let Ok(json) = serde_json::to_string(&meta) {
    let _ = std::fs::write(live_meta_path(), json);
  }
  cleanup_old_live_videos(&dir, file_name);

  let stream_url = format!(
    "http://127.0.0.1:{}/zm_live/{}/v{}.{}",
    port,
    live_server_token(),
    gen,
    ext
  );
  Ok(LiveWallpaperInfo {
    stream_url,
    name: shown,
  })
}

#[tauri::command]
pub async fn get_live_wallpaper_stream(window: Window) -> Result<LiveWallpaperInfo, String> {
  assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(|| -> Result<LiveWallpaperInfo, String> {
    {
      let cur = match live_wp_mutex().lock() {
        Ok(g) => g.clone(),
        Err(p) => p.into_inner().clone(),
      };
      if cur.path.is_file() && cur.generation > 0 {
        let port = ensure_live_video_server()?;
        let ext = if cur.ext.is_empty() { "mp4" } else { cur.ext.as_str() };
        return Ok(LiveWallpaperInfo {
          stream_url: format!("http://127.0.0.1:{}/zm_live/{}/v{}.{}", port, live_server_token(), cur.generation, ext),
          name: cur.name,
        });
      }
    }

    let meta_file = live_meta_path();
    let Ok(raw) = std::fs::read_to_string(&meta_file) else {
      return Ok(LiveWallpaperInfo::default());
    };
    let Ok(meta) = serde_json::from_str::<LiveWpMetaDisk>(&raw) else {
      return Ok(LiveWallpaperInfo::default());
    };
    let clean_fn = meta.file_name.trim();
    if clean_fn.is_empty() || clean_fn.contains('\\') || clean_fn.contains('/') || clean_fn.contains("..") {
      return Ok(LiveWallpaperInfo::default());
    }
    let candidate = wallpapers_cache_dir().join(clean_fn);
    let Ok(mut f) = File::open(&candidate) else {
      return Ok(LiveWallpaperInfo::default());
    };
    let mut head = [0u8; 16];
    let n = f.read(&mut head).unwrap_or(0);
    let Some((mime, ext)) = detect_video_mime_ext(&head[..n]) else {
      return Ok(LiveWallpaperInfo::default());
    };
    activate_saved_live_video(clean_fn, &meta.display_name, mime, ext)
  })
  .await
  .map_err(|e| e.to_string())?
}

// FIX #288: RustyFiles can replace the file window PowerShell opens, so ZM Core opens its own.
#[tauri::command]
pub async fn pick_live_wallpaper_file(window: Window, app: AppHandle) -> Result<LiveWallpaperInfo, String> {
  assert_main_window(&window)?;
  let owner = crate::vault_io::owner_hwnd_val(&app);
  tauri::async_runtime::spawn_blocking(move || -> Result<LiveWallpaperInfo, String> {
    let filter = crate::vault_io::make_filter_wide(&[("Videos (*.mp4;*.webm)", "*.mp4;*.webm")]);
    let chosen = crate::vault_io::run_file_dialog_blocking(owner, false, "Choose a Live Video Wallpaper", "", "mp4", filter);
    if chosen.is_empty() {
      return Ok(LiveWallpaperInfo::default());
    }
    if is_unc_or_network_path(&chosen) {
      return Err("Network share (UNC) video paths are blocked for security.".into());
    }
    let src_path = PathBuf::from(&chosen);
    let meta = std::fs::metadata(&src_path).map_err(|e| format!("Could not read video file: {}", e))?;
    if !meta.is_file() || meta.len() < 64 {
      return Err("Selected video file is empty.".into());
    }
    if meta.len() > MAX_LOCAL_LIVE_BYTES {
      return Err("Choose a video loop under 180 MB.".into());
    }

    let mut head = [0u8; 16];
    {
      let mut f = File::open(&src_path).map_err(|e| format!("Could not open video file: {}", e))?;
      let n = f.read(&mut head).map_err(|e| format!("Could not inspect video header: {}", e))?;
      if n < 12 {
        return Err("File is too short to be a valid MP4 or WebM video.".into());
      }
    }
    let (mime, ext) = detect_video_mime_ext(&head)
      .ok_or_else(|| "Only standard .mp4 and .webm video files are supported.".to_string())?;

    let stem = src_path
      .file_stem()
      .and_then(|s| s.to_str())
      .unwrap_or("Local Live Video")
      .replace(['_', '-'], " ");

    let dir = wallpapers_cache_dir();
    let ts = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map(|d| d.as_millis())
      .unwrap_or(1);
    let dest_name = format!("zm_live_{}.{}", ts, ext);
    let dest_path = dir.join(&dest_name);
    std::fs::copy(&src_path, &dest_path).map_err(|e| format!("Could not import video wallpaper: {}", e))?;

    activate_saved_live_video(&dest_name, &stem, mime, ext)
  })
  .await
  .map_err(|e| e.to_string())?
}

fn extract_direct_video_urls_from_html(raw_html: &str, base_url: &str) -> Vec<String> {
  let norm = raw_html
    .replace("\\/", "/")
    .replace("&amp;", "&")
    .replace("&#038;", "&");
  let base_parsed = url::Url::parse(base_url).ok();
  let mut scored: Vec<(i32, String)> = Vec::new();
  let mut seen: HashSet<String> = HashSet::new();

  for quote in ['"', '\''] {
    for seg in norm.split(quote) {
      let cand = seg.trim();
      if cand.len() < 10
        || cand.len() > 900
        || cand.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"'))
      {
        continue;
      }
      let path_part = cand.split(['?', '#']).next().unwrap_or(cand).to_ascii_lowercase();
      let is_mp4 = path_part.ends_with(".mp4");
      let is_webm = path_part.ends_with(".webm");
      if !is_mp4 && !is_webm {
        continue;
      }
      let resolved = if cand.starts_with("https://") {
        Some(cand.to_string())
      } else if cand.starts_with("//") {
        Some(format!("https:{}", cand))
      } else if let Some(ref b) = base_parsed {
        b.join(cand).ok().map(|u| u.to_string())
      } else {
        None
      };
      let Some(full) = resolved else { continue; };
      let Ok(valid_u) = validate_public_web_url(&full, false) else { continue; };
      let u_str = valid_u.to_string();
      if seen.insert(u_str.clone()) {
        let low = u_str.to_ascii_lowercase();
        let mut score = if is_mp4 { 30 } else { 15 };
        if low.contains("1080") || low.contains("hd") || low.contains("full") {
          score += 12;
        }
        if low.contains("preview") || low.contains("uploads") || low.contains("video") {
          score += 6;
        }
        if low.contains("thumb") || low.contains("small") || low.contains("180p") || low.contains("240p") {
          score -= 18;
        }
        scored.push((score, u_str));
      }
    }
  }

  scored.sort_by(|a, b| b.0.cmp(&a.0));
  scored.into_iter().map(|(_, u)| u).collect()
}

// FIX #225 (Choice L1-B): 1-click direct animated .mp4/.webm extractor & DNS-pinned downloader
#[tauri::command]
pub async fn install_live_wallpaper_from_page(
  window: Window,
  page_url: String,
  title: String,
) -> Result<LiveWallpaperInfo, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<LiveWallpaperInfo, String> {
    let clean_page = validate_public_web_url(&page_url, false)?.to_string();
    // FIX #278: if the preview already downloaded this video, use that copy.
    let (file, mime, ext) = match take_previewed_video(&clean_page) {
      Some(ready) => ready,
      None => download_live_video(clean_page, "zm_live_")?,
    };
    activate_saved_live_video(&file, &title, &mime, &ext)
  })
  .await
  .map_err(|e| e.to_string())?
}

fn preview_mutex() -> &'static Mutex<LiveWpActive> {
  PREVIEW_STATE.get_or_init(|| Mutex::new(LiveWpActive::default()))
}

// Deletes preview videos. Also cancels a preview that is still downloading.
pub fn clear_preview_files() {
  PREVIEW_TICKET.fetch_add(1, Ordering::SeqCst);
  if let Ok(files) = std::fs::read_dir(wallpapers_cache_dir()) {
    for f in files.flatten() {
      if f.file_name().to_string_lossy().starts_with("zm_preview_") {
        let _ = std::fs::remove_file(f.path());
      }
    }
  }
}

fn take_previewed_video(page: &str) -> Option<(String, String, String)> {
  let slot = match preview_mutex().lock() {
    Ok(g) => g.clone(),
    Err(p) => p.into_inner().clone(),
  };
  if slot.name != page || !slot.path.is_file() {
    return None;
  }
  let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(1);
  let file = format!("zm_live_{}.{}", stamp, slot.ext);
  std::fs::copy(&slot.path, wallpapers_cache_dir().join(&file)).ok()?;
  Some((file, slot.mime, slot.ext))
}

// FIX #278: downloads the video for the preview window, so it moves instead of showing a still picture.
#[tauri::command]
pub async fn preview_live_wallpaper(window: Window, page_url: String) -> Result<LiveWallpaperInfo, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<LiveWallpaperInfo, String> {
    let page = validate_public_web_url(&page_url, false)?.to_string();
    let port = ensure_live_video_server()?;
    clear_preview_files();
    let ticket = PREVIEW_TICKET.load(Ordering::SeqCst);
    let (file, mime, ext) = download_live_video(page.clone(), "zm_preview_")?;
    let full = wallpapers_cache_dir().join(&file);
    if PREVIEW_TICKET.load(Ordering::SeqCst) != ticket {
      let _ = std::fs::remove_file(&full);
      return Err("Another preview was opened.".into());
    }
    let mut slot = match preview_mutex().lock() {
      Ok(g) => g,
      Err(p) => p.into_inner(),
    };
    slot.path = full;
    slot.mime = mime;
    slot.ext = ext.clone();
    slot.name = page;
    Ok(LiveWallpaperInfo {
      stream_url: format!("http://127.0.0.1:{}/zm_live/{}/preview{}.{}", port, live_server_token(), ticket, ext),
      name: String::new(),
    })
  })
  .await
  .map_err(|e| e.to_string())?
}

#[derive(Serialize, Clone, Default)]
pub struct WallpaperCacheInfo {
  pub size_mb: String,
  pub files: u32,
}

// FIX #280: shows how much space wallpapers use, opens the folder, or removes files that are not in use.
#[tauri::command]
pub async fn wallpaper_cache(window: Window, action: String, keep_live: bool) -> Result<WallpaperCacheInfo, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> Result<WallpaperCacheInfo, String> {
    let dir = wallpapers_cache_dir();
    if action == "open" {
      crate::win_utils::open_via_explorer_or_shell(&dir.to_string_lossy(), None)?;
    }
    if action == "clean" {
      clear_preview_files();
      prune_old_wallpapers(&dir);
      if keep_live {
        let in_use = std::fs::read_to_string(live_meta_path())
          .ok()
          .and_then(|raw| serde_json::from_str::<LiveWpMetaDisk>(&raw).ok())
          .map(|m| m.file_name)
          .unwrap_or_default();
        if !in_use.is_empty() {
          cleanup_old_live_videos(&dir, &in_use);
        }
      } else {
        let _ = std::fs::remove_file(live_meta_path());
        cleanup_old_live_videos(&dir, "");
      }
    }
    let (mut bytes, mut files) = (0u64, 0u32);
    for f in std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
      if let Ok(m) = f.metadata() {
        if m.is_file() {
          bytes += m.len();
          files += 1;
        }
      }
    }
    Ok(WallpaperCacheInfo { size_mb: format!("{:.1}", (bytes as f64) / 1_048_576.0), files })
  })
  .await
  .map_err(|e| e.to_string())?
}

// Finds the video on a wallpaper page and saves it. Returns the file name, type and ending.
fn download_live_video(clean_page: String, prefix: &str) -> Result<(String, String, String), String> {
    let lower_path = clean_page.split(['?', '#']).next().unwrap_or(&clean_page).to_ascii_lowercase();

    let candidates = if lower_path.ends_with(".mp4") || lower_path.ends_with(".webm") {
      vec![clean_page.clone()]
    } else {
      let html = secure_curl_get(&clean_page, 14, 3 * 1024 * 1024, 3, WALL_UA)?;
      extract_direct_video_urls_from_html(&html, &clean_page)
    };

    if candidates.is_empty() {
      return Err("No direct .mp4/.webm loop found on that page — click Source to download manually, then pick it locally.".into());
    }

    let mut last_err = String::from("Video download failed.");
    for vid_url in candidates.into_iter().take(3) {
      match secure_curl_get_bytes(&vid_url, 45, MAX_LIVE_DOWNLOAD_BYTES) {
        Ok(bytes) => {
          if let Some((mime, ext)) = detect_video_mime_ext(&bytes) {
            let dir = wallpapers_cache_dir();
            let ts = SystemTime::now()
              .duration_since(UNIX_EPOCH)
              .map(|d| d.as_millis())
              .unwrap_or(1);
            let dest_name = format!("{}{}.{}", prefix, ts, ext);
            let dest_path = dir.join(&dest_name);
            std::fs::write(&dest_path, &bytes)
              .map_err(|e| format!("Could not save animated video: {}", e))?;
            return Ok((dest_name, mime.to_string(), ext.to_string()));
          } else {
            last_err = "Remote link did not return a valid MP4/WebM stream.".into();
          }
        }
        Err(e) => {
          last_err = e;
        }
      }
    }
    Err(last_err)
}

// ======================= FIX #277: YOUR OWN FONT =======================

#[repr(C)]
struct LogFontW {
  numbers: [i32; 5],
  italic: u8,
  underline: u8,
  strike_out: u8,
  char_set: u8,
  precision: [u8; 4],
  face_name: [u16; 32],
}

type FontFoundFn = unsafe extern "system" fn(*const LogFontW, *const c_void, u32, isize) -> i32;

#[link(name = "gdi32")]
extern "system" {
  fn EnumFontFamiliesExW(hdc: *mut c_void, filter: *const LogFontW, found: FontFoundFn, list: isize, flags: u32) -> i32;
}
#[link(name = "user32")]
extern "system" {
  fn GetDC(hwnd: *mut c_void) -> *mut c_void;
  fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
}

// Windows calls this once for every installed font.
unsafe extern "system" fn font_found(font: *const LogFontW, _metrics: *const c_void, _kind: u32, list: isize) -> i32 {
  if !font.is_null() && list != 0 {
    let names = &mut *(list as *mut std::collections::BTreeSet<String>);
    let face = (*font).face_name;
    let end = face.iter().position(|&c| c == 0).unwrap_or(face.len());
    let name = String::from_utf16_lossy(&face[..end]);
    if !name.is_empty() && !name.starts_with('@') {
      names.insert(name);
    }
  }
  1
}

// The names shown in the font list.
#[tauri::command]
pub async fn list_installed_fonts(window: Window) -> Result<Vec<String>, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(|| {
    let mut names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    unsafe {
      let mut filter: LogFontW = std::mem::zeroed();
      filter.char_set = 1; // every language
      let hdc = GetDC(std::ptr::null_mut());
      if !hdc.is_null() {
        let list = &mut names as *mut std::collections::BTreeSet<String> as isize;
        EnumFontFamiliesExW(hdc, &filter, font_found, list, 0);
        ReleaseDC(std::ptr::null_mut(), hdc);
      }
    }
    names.into_iter().collect::<Vec<String>>()
  })
  .await
  .map_err(|e| e.to_string())
}

#[derive(Serialize, Clone, Default)]
pub struct OwnFont {
  pub name: String,
  pub data_url: String,
}

fn own_font_dir() -> PathBuf {
  let dir = appdata_zmcore_dir().join("fonts");
  let _ = std::fs::create_dir_all(&dir);
  dir
}

// Looks at the first bytes, so a renamed file that is not a font is refused.
fn font_file_kind(bytes: &[u8]) -> Option<&'static str> {
  if bytes.starts_with(b"\x00\x01\x00\x00") || bytes.starts_with(b"true") {
    Some("ttf")
  } else if bytes.starts_with(b"OTTO") {
    Some("otf")
  } else if bytes.starts_with(b"wOFF") {
    Some("woff")
  } else if bytes.starts_with(b"wOF2") {
    Some("woff2")
  } else {
    None
  }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub(crate) struct OwnFontBackup {
  pub name: String,
  pub data_base64: String,
}

// FIX #299: keep user-loaded .ttf/.otf/.woff2 font file inside Full Backup when <= 8 MB
pub(crate) fn export_own_font_for_backup() -> Option<OwnFontBackup> {
  let dir = own_font_dir();
  for ext in ["ttf", "otf", "woff", "woff2"] {
    let p = dir.join(format!("own_font.{}", ext));
    if let Ok(bytes) = std::fs::read(&p) {
      if !bytes.is_empty() && bytes.len() <= 8 * 1024 * 1024 && font_file_kind(&bytes).is_some() {
        let name = std::fs::read_to_string(dir.join("own_font_name.txt")).unwrap_or_else(|_| "My Font".into());
        return Some(OwnFontBackup { name, data_base64: b64_encode(&bytes) });
      }
    }
  }
  None
}

pub(crate) fn restore_own_font_from_backup(fb: &OwnFontBackup) -> Result<(), String> {
  if fb.data_base64.trim().is_empty() {
    return Ok(());
  }
  let bytes = b64_decode(&fb.data_base64)?;
  if bytes.is_empty() || bytes.len() > 20 * 1024 * 1024 {
    return Err("Backup font file exceeds size limit.".into());
  }
  let ext = font_file_kind(&bytes).ok_or_else(|| "Backup font file header is invalid.".to_string())?;
  let clean_name: String = fb
    .name
    .chars()
    .filter(|c| c.is_alphanumeric() || matches!(*c, ' ' | '-' | '_'))
    .take(60)
    .collect();
  let shown = if clean_name.trim().is_empty() { "My Font".to_string() } else { clean_name };
  let dir = own_font_dir();
  if let Ok(old_files) = std::fs::read_dir(&dir) {
    for old in old_files.flatten() {
      let _ = std::fs::remove_file(old.path());
    }
  }
  std::fs::write(dir.join(format!("own_font.{}", ext)), &bytes).map_err(|e| e.to_string())?;
  let _ = std::fs::write(dir.join("own_font_name.txt"), shown);
  Ok(())
}

fn read_own_font() -> Result<OwnFont, String> {
  let dir = own_font_dir();
  for ext in ["ttf", "otf", "woff", "woff2"] {
    if let Ok(bytes) = std::fs::read(dir.join(format!("own_font.{}", ext))) {
      let name = std::fs::read_to_string(dir.join("own_font_name.txt")).unwrap_or_else(|_| "My Font".into());
      return Ok(OwnFont { name, data_url: format!("data:font/{};base64,{}", ext, b64_encode(&bytes)) });
    }
  }
  Err("The saved font file is missing.".into())
}

// Loads the font again when ZM Core starts.
#[tauri::command]
pub async fn get_own_font(window: Window) -> Result<OwnFont, String> {
  assert_main_window(&window)?;
  tauri::async_runtime::spawn_blocking(read_own_font).await.map_err(|e| e.to_string())?
}

// Lets the user choose a font file and keeps a copy, so it works without installing it in Windows.
#[tauri::command]
pub async fn pick_own_font_file(window: Window, app: AppHandle) -> Result<OwnFont, String> {
  assert_main_window(&window)?;
  let owner = crate::vault_io::owner_hwnd_val(&app);
  tauri::async_runtime::spawn_blocking(move || -> Result<OwnFont, String> {
    let filter = crate::vault_io::make_filter_wide(&[("Fonts (*.ttf;*.otf;*.woff;*.woff2)", "*.ttf;*.otf;*.woff;*.woff2")]);
    let picked = crate::vault_io::run_file_dialog_blocking(owner, false, "Choose a Font File", "", "ttf", filter);
    if picked.is_empty() {
      return Ok(OwnFont::default());
    }
    let path = PathBuf::from(&picked);
    let bytes = std::fs::read(&path).map_err(|e| format!("Could not read the font: {}", e))?;
    if bytes.len() > 20 * 1024 * 1024 {
      return Err("Choose a font file under 20 MB.".into());
    }
    let ext = font_file_kind(&bytes).ok_or_else(|| "That file is not a font.".to_string())?;
    let name: String = path
      .file_stem()
      .and_then(|s| s.to_str())
      .unwrap_or("My Font")
      .chars()
      .filter(|c| c.is_alphanumeric() || matches!(*c, ' ' | '-' | '_'))
      .take(60)
      .collect();
    let dir = own_font_dir();
    if let Ok(old_files) = std::fs::read_dir(&dir) {
      for old in old_files.flatten() {
        let _ = std::fs::remove_file(old.path());
      }
    }
    std::fs::write(dir.join(format!("own_font.{}", ext)), &bytes).map_err(|e| format!("Could not save the font: {}", e))?;
    let _ = std::fs::write(dir.join("own_font_name.txt"), &name);
    read_own_font()
  })
  .await
  .map_err(|e| e.to_string())?
}

// ======================= FIX #222/#224: MULTI-SIZE SHARP APP ICON =======================

fn icon_rgba_state_path() -> PathBuf {
  appdata_zmcore_dir().join("custom_app_icon.rgba")
}

fn downsample_rgba_premul(src: &[u8], src_w: u32, src_h: u32, dst_sz: u32) -> Vec<u8> {
  if src_w == dst_sz && src_h == dst_sz {
    return src.to_vec();
  }
  let mut out = vec![0u8; (dst_sz as usize) * (dst_sz as usize) * 4];
  let scale_x = (src_w as f32) / (dst_sz as f32);
  let scale_y = (src_h as f32) / (dst_sz as f32);

  for dy in 0..dst_sz {
    let sy0 = (dy as f32) * scale_y;
    let sy1 = ((dy + 1) as f32) * scale_y;
    let y_start = (sy0.floor() as u32).min(src_h.saturating_sub(1));
    let y_end = (sy1.ceil() as u32).min(src_h);

    for dx in 0..dst_sz {
      let sx0 = (dx as f32) * scale_x;
      let sx1 = ((dx + 1) as f32) * scale_x;
      let x_start = (sx0.floor() as u32).min(src_w.saturating_sub(1));
      let x_end = (sx1.ceil() as u32).min(src_w);

      let mut sum_pr = 0.0f32;
      let mut sum_pg = 0.0f32;
      let mut sum_pb = 0.0f32;
      let mut sum_a = 0.0f32;
      let mut total_w = 0.0f32;

      for sy in y_start..y_end {
        let wy = (sy1.min((sy + 1) as f32) - sy0.max(sy as f32)).max(0.0);
        if wy <= 0.0 {
          continue;
        }
        for sx in x_start..x_end {
          let wx = (sx1.min((sx + 1) as f32) - sx0.max(sx as f32)).max(0.0);
          let w = wx * wy;
          if w <= 0.0 {
            continue;
          }
          let idx = ((sy * src_w + sx) as usize) * 4;
          let a = (src[idx + 3] as f32) / 255.0;
          sum_pr += (src[idx] as f32) * a * w;
          sum_pg += (src[idx + 1] as f32) * a * w;
          sum_pb += (src[idx + 2] as f32) * a * w;
          sum_a += a * w;
          total_w += w;
        }
      }

      let out_idx = ((dy * dst_sz + dx) as usize) * 4;
      if total_w > 0.0 && sum_a > 0.0005 {
        let avg_a = (sum_a / total_w).clamp(0.0, 1.0);
        let r = (sum_pr / sum_a).round().clamp(0.0, 255.0) as u8;
        let g = (sum_pg / sum_a).round().clamp(0.0, 255.0) as u8;
        let b = (sum_pb / sum_a).round().clamp(0.0, 255.0) as u8;
        out[out_idx] = r;
        out[out_idx + 1] = g;
        out[out_idx + 2] = b;
        out[out_idx + 3] = (avg_a * 255.0).round().clamp(0.0, 255.0) as u8;
      }
    }
  }
  out
}

fn build_ico_dib_frame(rgba: &[u8], sz: u32) -> Vec<u8> {
  let px_bytes = (sz as usize) * (sz as usize) * 4;
  let mask_row_bytes = (((sz as usize) + 31) / 32) * 4;
  let mask_total = mask_row_bytes * (sz as usize);
  let mut dib = Vec::with_capacity(40 + px_bytes + mask_total);

  dib.extend_from_slice(&40u32.to_le_bytes());
  dib.extend_from_slice(&(sz as i32).to_le_bytes());
  dib.extend_from_slice(&((sz as i32) * 2).to_le_bytes());
  dib.extend_from_slice(&1u16.to_le_bytes());
  dib.extend_from_slice(&32u16.to_le_bytes());
  dib.extend_from_slice(&0u32.to_le_bytes());
  dib.extend_from_slice(&((px_bytes + mask_total) as u32).to_le_bytes());
  dib.extend_from_slice(&[0u8; 16]);

  let row_stride = (sz as usize) * 4;
  for y in (0..(sz as usize)).rev() {
    let row = &rgba[y * row_stride..(y + 1) * row_stride];
    for px in row.chunks_exact(4) {
      dib.push(px[2]);
      dib.push(px[1]);
      dib.push(px[0]);
      dib.push(px[3]);
    }
  }

  for y in (0..(sz as usize)).rev() {
    let row = &rgba[y * row_stride..(y + 1) * row_stride];
    let mut mask_row = vec![0u8; mask_row_bytes];
    for x in 0..(sz as usize) {
      if row[x * 4 + 3] == 0 {
        mask_row[x / 8] |= 0x80 >> (x % 8);
      }
    }
    dib.extend_from_slice(&mask_row);
  }
  dib
}

fn encode_multi_rgba_to_ico(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
  if width == 0 || width > 256 || height == 0 || height > 256 {
    return Err("Icon dimensions must be between 1 and 256.".into());
  }
  if rgba.len() != (width as usize) * (height as usize) * 4 {
    return Err("RGBA buffer size does not match width x height.".into());
  }

  let sizes: [u32; 4] = [16, 32, 48, 128];
  let mut frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
  for &sz in &sizes {
    let scaled = downsample_rgba_premul(rgba, width, height, sz);
    frames.push((sz, build_ico_dib_frame(&scaled, sz)));
  }

  let count = frames.len() as u16;
  let header_bytes = 6 + (frames.len() * 16);
  let total_dib: usize = frames.iter().map(|(_, d)| d.len()).sum();
  let mut out = Vec::with_capacity(header_bytes + total_dib);

  out.extend_from_slice(&[0, 0, 1, 0]);
  out.extend_from_slice(&count.to_le_bytes());

  let mut offset = header_bytes as u32;
  for (sz, dib) in &frames {
    let dim_b = if *sz >= 256 { 0u8 } else { *sz as u8 };
    out.push(dim_b);
    out.push(dim_b);
    out.push(0);
    out.push(0);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&(dib.len() as u32).to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    offset = offset.saturating_add(dib.len() as u32);
  }

  for (_, dib) in frames {
    out.extend_from_slice(&dib);
  }
  Ok(out)
}

fn fnv1a_32(data: &[u8]) -> u32 {
  let mut h: u32 = 0x811c_9dc5;
  for &b in data {
    h ^= b as u32;
    h = h.wrapping_mul(0x0100_0193);
  }
  h
}

fn reg_hkcu_str(sub_key: &str, value: &str) -> Option<String> {
  let (k, v) = (wide_null(sub_key), wide_null(value));
  let mut buf = [0u16; 1024];
  let mut cb = (buf.len() * 2) as u32;
  let status = unsafe {
    RegGetValueW(
      HKEY_CURRENT_USER,
      k.as_ptr(),
      v.as_ptr(),
      RRF_RT_REG_SZ,
      std::ptr::null_mut(),
      buf.as_mut_ptr() as *mut c_void,
      &mut cb,
    )
  };
  if status != 0 {
    return None;
  }
  let len = ((cb as usize) / 2).min(buf.len());
  let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
  let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
  if s.is_empty() { None } else { Some(s) }
}

unsafe fn vtbl_fn(obj: *mut c_void, slot: usize) -> *const c_void {
  let vtbl = *(obj as *const *const *const c_void);
  *vtbl.add(slot)
}

unsafe fn com_rel(obj: *mut c_void) {
  if !obj.is_null() {
    let f: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(vtbl_fn(obj, 2));
    f(obj);
  }
}

// FIX #285: smooth shows the icon of the Start Menu shortcut. The shared shortcut in ProgramData needs
// admin rights, so ZM Core uses one in the user's own Start Menu.
fn own_start_shortcut() -> Option<PathBuf> {
  let place = r"Microsoft\Windows\Start Menu\Programs\ZM Core.lnk";
  let own = PathBuf::from(std::env::var("APPDATA").ok()?).join(place);
  if !own.is_file() {
    let shared = PathBuf::from(std::env::var("ProgramData").ok()?).join(place);
    std::fs::copy(shared, &own).ok()?;
  }
  Some(own)
}

// An update writes a fresh shortcut with the normal icon, so this is checked at every start.
fn start_shortcut_uses(icon_file: &Path) -> bool {
  let name = icon_file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
  let wanted: Vec<u8> = name.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
  if wanted.is_empty() {
    return true;
  }
  own_start_shortcut()
    .and_then(|p| std::fs::read(p).ok())
    .map(|bytes| bytes.windows(wanted.len()).any(|w| w == wanted.as_slice()))
    .unwrap_or(true)
}

fn update_zm_shortcuts_icon(icon_file: &Path) -> usize {
  type CoCreateFn = unsafe extern "system" fn(
    *const ComGuid,
    *mut c_void,
    u32,
    *const ComGuid,
    *mut *mut c_void,
  ) -> i32;

  let mut candidates: Vec<PathBuf> = Vec::new();
  if let Some(real_desk) = reg_hkcu_str(
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders",
    "Desktop",
  ) {
    candidates.push(PathBuf::from(real_desk).join("ZM Core.lnk"));
  }
  if let Ok(up) = std::env::var("USERPROFILE") {
    let p = PathBuf::from(&up);
    candidates.push(p.join("Desktop").join("ZM Core.lnk"));
    candidates.push(p.join(r"OneDrive\Desktop\ZM Core.lnk"));
  }
  let own_start = own_start_shortcut();
  candidates.extend(own_start.clone());
  if let Ok(ad) = std::env::var("APPDATA") {
    candidates.push(PathBuf::from(ad).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\ZM Core.lnk"));
  }
  if let Ok(pd) = std::env::var("ProgramData") {
    candidates.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs\ZM Core.lnk"));
  }
  candidates.push(PathBuf::from(r"C:\Users\Public\Desktop\ZM Core.lnk"));

  let mut seen = HashSet::new();
  let existing: Vec<PathBuf> = candidates
    .into_iter()
    .filter(|p| p.is_file() && seen.insert(p.to_string_lossy().to_ascii_lowercase()))
    .collect();
  if existing.is_empty() {
    return 0;
  }

  let mut updated = 0usize;
  unsafe {
    let ole_w = wide_null("ole32.dll");
    let h_ole = LoadLibraryW(ole_w.as_ptr());
    if h_ole.is_null() {
      return 0;
    }
    let p_create = GetProcAddress(h_ole, b"CoCreateInstance\0".as_ptr());
    if p_create.is_null() {
      return 0;
    }
    let co_create: CoCreateFn = std::mem::transmute(p_create);

    let co = CoInitializeEx(std::ptr::null_mut(), 0x2);
    let icon_w = wide_null(&icon_file.to_string_lossy());

    for lnk in existing {
      let mut link: *mut c_void = std::ptr::null_mut();
      if co_create(&CLSID_SHELL_LINK, std::ptr::null_mut(), 1, &IID_ISHELL_LINK_W, &mut link) < 0 || link.is_null() {
        continue;
      }
      let qi: unsafe extern "system" fn(*mut c_void, *const ComGuid, *mut *mut c_void) -> i32 =
        std::mem::transmute(vtbl_fn(link, 0));
      let mut pfile: *mut c_void = std::ptr::null_mut();
      if qi(link, &IID_IPERSIST_FILE, &mut pfile) >= 0 && !pfile.is_null() {
        let load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32 =
          std::mem::transmute(vtbl_fn(pfile, 5));
        let save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32 =
          std::mem::transmute(vtbl_fn(pfile, 6));
        let set_icon: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32 =
          std::mem::transmute(vtbl_fn(link, 17));

        let lnk_w = wide_null(&lnk.to_string_lossy());
        if load(pfile, lnk_w.as_ptr(), STGM_READWRITE) >= 0 {
          if set_icon(link, icon_w.as_ptr(), 0) >= 0 && save(pfile, lnk_w.as_ptr(), 1) >= 0 {
            updated += 1;
          }
        }
        com_rel(pfile);
      }
      com_rel(link);
    }

    if co >= 0 {
      CoUninitialize();
    }
    if updated > 0 {
      // smooth only looks again when a file is added or removed there, so do that for a moment.
      if let Some(lnk) = own_start {
        let signal_file = lnk.with_extension("tmp");
        if std::fs::write(&signal_file, b"").is_ok() {
          let _ = std::fs::remove_file(&signal_file);
        }
      }
      SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());
    }
  }
  updated
}

fn remove_old_custom_icos(dir: &Path, keep_name: Option<&str>) {
  let Ok(rd) = std::fs::read_dir(dir) else { return; };
  for ent in rd.flatten() {
    let nm = ent.file_name().to_string_lossy().to_string();
    if nm.starts_with("custom_app_icon_") && nm.ends_with(".ico") {
      if keep_name.map(|k| !nm.eq_ignore_ascii_case(k)).unwrap_or(true) {
        let _ = std::fs::remove_file(ent.path());
      }
    }
  }
}

fn apply_rgba_to_window_and_tray(app: &AppHandle, rgba: &[u8], width: u32, height: u32) {
  if let Some(w) = app.get_window("main") {
    let _ = w.set_icon(Icon::Rgba {
      rgba: rgba.to_vec(),
      width,
      height,
    });
  }
  let tray_rgba = downsample_rgba_premul(rgba, width, height, 32);
  let _ = app.tray_handle().set_icon(Icon::Rgba {
    rgba: tray_rgba,
    width: 32,
    height: 32,
  });
}

// FIX #285: a window has a small and a big icon. Only the small one was changed, but Alt+Tab
// tools such as smooth can read the big one. The icon stays in memory because Windows keeps using it.
fn set_big_window_icon(app: &AppHandle, file: &Path) {
  let Some(hwnd) = app.get_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as *mut c_void) else {
    return;
  };
  let full = file.to_string_lossy().to_string();
  let name = wide_null(&full);
  unsafe {
    let icon = if full.to_ascii_lowercase().ends_with(".ico") {
      LoadImageW(std::ptr::null_mut(), name.as_ptr(), 1, 48, 48, 0x0010)
    } else {
      let mut big: *mut c_void = std::ptr::null_mut();
      ExtractIconExW(name.as_ptr(), 0, &mut big, std::ptr::null_mut(), 1);
      big
    };
    if icon.is_null() {
      return;
    }
    SendMessageW(hwnd, 0x0080, 1, icon as isize); // WM_SETICON, big icon
    SetClassLongPtrW(hwnd, -14, icon as isize); // the icon for all ZM Core windows
  }
}

fn saved_custom_ico() -> Option<PathBuf> {
  std::fs::read_dir(appdata_zmcore_dir()).ok()?.flatten().map(|e| e.path()).find(|p| {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.starts_with("custom_app_icon_") && name.ends_with(".ico")
  })
}

pub fn restore_saved_app_icon_on_boot(app: &AppHandle) {
  let path = icon_rgba_state_path();
  let Ok(bytes) = std::fs::read(&path) else { return; };
  if bytes.len() < 16 || &bytes[0..8] != ICON_STATE_MAGIC {
    return;
  }
  let width = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
  let height = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
  if !(16..=256).contains(&width) || !(16..=256).contains(&height) {
    return;
  }
  let expected = (width as usize) * (height as usize) * 4;
  if bytes.len() != 16 + expected {
    return;
  }
  apply_rgba_to_window_and_tray(app, &bytes[16..], width, height);
  if let Some(ico) = saved_custom_ico() {
    set_big_window_icon(app, &ico);
    std::thread::spawn(move || {
      if !start_shortcut_uses(&ico) {
        update_zm_shortcuts_icon(&ico);
      }
    });
  }
}

#[tauri::command]
pub async fn apply_custom_app_icon(
  window: Window,
  app: AppHandle,
  rgba_base64: String,
  width: u32,
  height: u32,
) -> Result<String, String> {
  assert_main_window(&window)?;
  if !(16..=256).contains(&width) || !(16..=256).contains(&height) {
    return Err("Icon size must be between 16x16 and 256x256.".into());
  }
  let rgba = b64_decode(&rgba_base64)?;
  let expected = (width as usize) * (height as usize) * 4;
  if rgba.len() != expected {
    return Err("Decoded icon pixels did not match expected RGBA size.".into());
  }

  let app_cl = app.clone();
  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    let dir = appdata_zmcore_dir();
    let ico_bytes = encode_multi_rgba_to_ico(&rgba, width, height)?;
    let hash = fnv1a_32(&rgba);
    let ico_name = format!("custom_app_icon_{:08x}.ico", hash);
    let ico_path = dir.join(&ico_name);
    std::fs::write(&ico_path, &ico_bytes).map_err(|e| format!("Could not write .ico file: {}", e))?;
    remove_old_custom_icos(&dir, Some(&ico_name));

    let mut state_blob = Vec::with_capacity(16 + rgba.len());
    state_blob.extend_from_slice(ICON_STATE_MAGIC);
    state_blob.extend_from_slice(&width.to_le_bytes());
    state_blob.extend_from_slice(&height.to_le_bytes());
    state_blob.extend_from_slice(&rgba);
    std::fs::write(icon_rgba_state_path(), &state_blob)
      .map_err(|e| format!("Could not persist custom icon: {}", e))?;

    apply_rgba_to_window_and_tray(&app_cl, &rgba, width, height);
    set_big_window_icon(&app_cl, &ico_path);
    let lnk_cnt = update_zm_shortcuts_icon(&ico_path);
    Ok(if lnk_cnt > 0 {
      format!("Applied multi-size icon to window, tray, and {} shortcut(s).", lnk_cnt)
    } else {
      "Applied multi-size icon to window, taskbar, and system tray.".into()
    })
  })
  .await
  .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reset_default_app_icon(window: Window, app: AppHandle) -> Result<String, String> {
  assert_main_window(&window)?;
  let app_cl = app.clone();
  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    let dir = appdata_zmcore_dir();
    let _ = std::fs::remove_file(icon_rgba_state_path());
    remove_old_custom_icos(&dir, None);

    const EXTRACT_EXE_ICON_PS: &str = r#"
Add-Type -AssemblyName System.Drawing
try {
  $ico = [System.Drawing.Icon]::ExtractAssociatedIcon($env:ZM_EXE_PATH)
  if (-not $ico) { exit 0 }
  $bmp = New-Object System.Drawing.Bitmap(64, 64, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $srcBmp = $ico.ToBitmap()
  $g.DrawImage($srcBmp, 0, 0, 64, 64)
  $srcBmp.Dispose(); $g.Dispose(); $ico.Dispose()
  $rect = New-Object System.Drawing.Rectangle(0, 0, 64, 64)
  $data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $bytes = New-Object byte[] (64 * 64 * 4)
  [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $bytes, 0, $bytes.Length)
  $bmp.UnlockBits($data); $bmp.Dispose()
  [Console]::Out.Write([Convert]::ToBase64String($bytes))
} catch {}
"#;
    if let Ok(exe) = std::env::current_exe() {
      if let Ok(out) = clean_command(SYS32_POWERSHELL)
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", EXTRACT_EXE_ICON_PS])
        .env("ZM_EXE_PATH", &exe)
        .creation_flags(NO_WIN)
        .output()
      {
        let b64 = String::from_utf8_lossy(&out.stdout);
        if let Ok(mut rgba) = b64_decode(b64.trim()) {
          if rgba.len() == 64 * 64 * 4 {
            for px in rgba.chunks_exact_mut(4) {
              px.swap(0, 2);
            }
            apply_rgba_to_window_and_tray(&app_cl, &rgba, 64, 64);
          }
        }
      }
      let _ = update_zm_shortcuts_icon(&exe);
      set_big_window_icon(&app_cl, &exe);
    }
    Ok("Restored original ZM Core icon.".into())
  })
  .await
  .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn pick_custom_icon_data_url(window: Window, app: AppHandle) -> Result<String, String> {
  assert_main_window(&window)?;
  let owner = crate::vault_io::owner_hwnd_val(&app);
  tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
    let kinds = "*.ico;*.png;*.jpg;*.jpeg;*.webp;*.bmp";
    let filter = crate::vault_io::make_filter_wide(&[("Icons and images", kinds)]);
    let picked = crate::vault_io::run_file_dialog_blocking(owner, false, "Choose an Icon or Image", "", "png", filter);
    if picked.is_empty() {
      return Ok(String::new());
    }
    let raw_path: &str = &picked;
    if is_unc_or_network_path(raw_path) {
      return Err("Network share paths are blocked.".into());
    }
    let bytes = std::fs::read(raw_path).map_err(|e| format!("Could not read image: {}", e))?;
    if bytes.len() > 10 * 1024 * 1024 {
      return Err("Choose an icon or image under 10 MB.".into());
    }
    let mime = if let Some((m, _)) = detect_image_mime_ext(&bytes) {
      m
    } else if raw_path.to_ascii_lowercase().ends_with(".ico") {
      "image/x-icon"
    } else {
      return Err("Unsupported image file.".into());
    };
    Ok(format!("data:{};base64,{}", mime, b64_encode(&bytes)))
  })
  .await
  .map_err(|e| e.to_string())?
}