use crate::games::{clean_candidate_title, inspect_local_game_clues, is_generic_bad_clue, map_known_codename};
use crate::win_utils::{clean_command, SYS32_CURL, SYS32_PING};
use serde::Serialize;
use std::collections::HashSet;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::os::windows::process::CommandExt;
use std::time::{Duration, Instant};

const NO_WIN: u32 = 0x08000000;

#[derive(Serialize, Clone)]
pub struct PingResult {
  pub target: String,
  pub reachable: bool,
  pub avg_ms: u32,
  pub min_ms: u32,
  pub max_ms: u32,
  pub jitter_ms: u32,
  pub loss_pct: u32,
  pub samples: Vec<u32>,
  pub method: String,
  pub grade: String,
}

#[derive(Serialize, Clone)]
pub struct GameLookupInfo {
  pub found: bool,
  pub app_id: u64,
  pub title: String,
  pub is_online: bool,
  pub cover_url: String,
  pub release_date: String,
  pub coming_soon: bool,
  pub genres: Vec<String>,
}

// FIX #201: multi-candidate response so the user can pick from real .exe/folder/Steam matches or enter manually
#[derive(Serialize, Clone)]
pub struct GameCandidate {
  pub title: String,
  pub source: String,
  pub app_id: u64,
  pub cover_url: String,
  pub is_online: bool,
  pub release_date: String,
  pub coming_soon: bool,
  pub genres: Vec<String>,
}

#[derive(Serialize, Clone)]
pub struct GameCandidatesResponse {
  pub best_guess_name: String,
  pub detected_clues: Vec<String>,
  pub candidates: Vec<GameCandidate>,
}

fn tcp_probe_once(addr: &SocketAddr, timeout_ms: u64) -> Option<u32> {
  let t0 = Instant::now();
  match TcpStream::connect_timeout(addr, Duration::from_millis(timeout_ms)) {
    Ok(stream) => {
      let ms = (t0.elapsed().as_secs_f64() * 1000.0).round() as u32;
      let _ = stream.shutdown(std::net::Shutdown::Both);
      Some(ms.max(1))
    }
    Err(e) => {
      if e.kind() == std::io::ErrorKind::ConnectionRefused {
        let ms = (t0.elapsed().as_secs_f64() * 1000.0).round() as u32;
        if ms < (timeout_ms as u32) {
          return Some(ms.max(1));
        }
      }
      None
    }
  }
}

fn icmp_probe_once(host_only: &str, timeout_ms: u64) -> Option<u32> {
  let clean: String = host_only
    .chars()
    .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
    .collect();
  if clean.is_empty() {
    return None;
  }
  let w_str = timeout_ms.to_string();
  // FIX #5/#30: use absolute System32 PING.EXE and strip WebView2 env var
  let out = clean_command(SYS32_PING)
    .args(["-n", "1", "-w", &w_str, &clean])
    .creation_flags(NO_WIN)
    .output()
    .ok()?;
  let txt = String::from_utf8_lossy(&out.stdout);
  for token in txt.split_whitespace() {
    let low = token.to_ascii_lowercase();
    if low.contains("ms") && (low.contains('=') || low.contains('<')) {
      if low.contains("<1ms") {
        return Some(1);
      }
      let digits: String = low.chars().filter(|c| c.is_ascii_digit()).collect();
      if let Ok(v) = digits.parse::<u32>() {
        if v > 0 && v <= (timeout_ms as u32) {
          return Some(v);
        }
      }
    }
  }
  None
}

fn split_host_port(raw: &str) -> (String, u16) {
  let t = raw.trim();
  if let Some((h, p)) = t.rsplit_once(':') {
    if let Ok(port) = p.parse::<u16>() {
      return (h.trim().to_string(), port);
    }
  }
  (t.to_string(), 443)
}

// FIX #301: refuse local, private-LAN, and loopback targets in ping probes
pub(crate) fn validate_public_ping_host(host_port: &str) -> Result<(String, u16), String> {
  let (raw_host, port) = split_host_port(host_port);
  let host = raw_host.trim().trim_start_matches('[').trim_end_matches(']').to_string();
  if port == 0 || crate::security::is_blocked_hostname(&host) {
    return Err("Local and internal network hostnames are blocked.".into());
  }
  if let Ok(ip) = host.parse::<std::net::IpAddr>() {
    if !crate::security::is_public_global_ip(ip) {
      return Err("Private, loopback, and local-network IP addresses are blocked.".into());
    }
  }
  Ok((host, port))
}

fn compute_ping_sync(host_port: &str, count: u32) -> PingResult {
  let n = count.clamp(1, 10);
  let (host, port) = match validate_public_ping_host(host_port) {
    Ok(pair) => pair,
    Err(_) => {
      return PingResult {
        target: host_port.to_string(),
        reachable: false,
        avg_ms: 0,
        min_ms: 0,
        max_ms: 0,
        jitter_ms: 0,
        loss_pct: 100,
        samples: Vec::new(),
        method: "BLOCKED".to_string(),
        grade: "Blocked".to_string(),
      };
    }
  };
  let resolved: Vec<SocketAddr> = format!("{}:{}", host, port)
    .to_socket_addrs()
    .map(|it| it.collect())
    .unwrap_or_default();
  if resolved.iter().any(|sa| !crate::security::is_public_global_ip(sa.ip())) {
    return PingResult {
      target: host_port.to_string(),
      reachable: false,
      avg_ms: 0,
      min_ms: 0,
      max_ms: 0,
      jitter_ms: 0,
      loss_pct: 100,
      samples: Vec::new(),
      method: "BLOCKED".to_string(),
      grade: "Blocked".to_string(),
    };
  }
  let sock_opt = resolved
    .iter()
    .find(|a| a.is_ipv4())
    .copied()
    .or_else(|| resolved.first().copied());
  let mut samples = Vec::new();
  let mut method = "TCP".to_string();
  // Riot addresses answer ping requests, not web connections.
  let mut use_icmp = sock_opt.is_none() || host.starts_with("104.160.");
  for idx in 0..n {
    let mut sample = None;
    if !use_icmp {
      if let Some(ref sa) = sock_opt {
        sample = tcp_probe_once(sa, 1400);
      }
      if sample.is_none() && idx == 0 {
        if let Some(icmp_ms) = icmp_probe_once(&host, 1200) {
          use_icmp = true;
          method = "ICMP".to_string();
          sample = Some(icmp_ms);
        }
      }
    } else {
      method = "ICMP".to_string();
      sample = icmp_probe_once(&host, 1200);
    }
    if let Some(ms) = sample {
      samples.push(ms);
    }
    if idx == 1 && samples.is_empty() {
      break;
    }
    if idx + 1 < n {
      std::thread::sleep(Duration::from_millis(40));
    }
  }
  let sent = n as usize;
  let recv = samples.len();
  if recv == 0 {
    return PingResult {
      target: host_port.to_string(),
      reachable: false,
      avg_ms: 0,
      min_ms: 0,
      max_ms: 0,
      jitter_ms: 0,
      loss_pct: 100,
      samples,
      method,
      grade: "Unreachable".to_string(),
    };
  }
  let min_ms = *samples.iter().min().unwrap_or(&0);
  let max_ms = *samples.iter().max().unwrap_or(&0);
  let sum: u32 = samples.iter().sum();
  let avg_ms = ((sum as f64) / (recv as f64)).round() as u32;
  let jitter_ms = if recv > 1 {
    let mut diff_sum = 0u32;
    for w in samples.windows(2) {
      diff_sum += w[0].abs_diff(w[1]);
    }
    ((diff_sum as f64) / ((recv - 1) as f64)).round() as u32
  } else {
    0
  };
  let loss_pct = (((sent - recv) * 100) / sent) as u32;
  let grade = if loss_pct >= 25 || avg_ms > 140 {
    "Lag Spike"
  } else if jitter_ms > 22 {
    "High Jitter"
  } else if avg_ms <= 85 {
    "Queue Ready"
  } else {
    "Playable"
  }
  .to_string();
  PingResult {
    target: host_port.to_string(),
    reachable: true,
    avg_ms,
    min_ms,
    max_ms,
    jitter_ms,
    loss_pct,
    samples,
    method,
    grade,
  }
}

#[tauri::command]
pub async fn measure_ping_target(window: tauri::Window, host_port: String, sample_count: u32) -> Result<PingResult, String> {
  crate::security::assert_trusted_window(&window)?;
  validate_public_ping_host(&host_port)?;
  tauri::async_runtime::spawn_blocking(move || compute_ping_sync(&host_port, sample_count))
    .await
    .map_err(|e| e.to_string())
}

// FIX #5/#30: use absolute C:\Windows\System32\curl.exe only and strip WebView2 env var
fn curl_get_json(url: &str) -> Option<serde_json::Value> {
  if !std::path::Path::new(SYS32_CURL).is_file() {
    return None;
  }
  let out = clean_command(SYS32_CURL)
    .args(["-q", "-A", "ZMCore/3.4 (https://github.com/NOT-HashCloud/ZM-CORE)", "-s", "-L", "--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "--noproxy", "*", "--max-redirs", "2", "--max-filesize", "2097152", "--max-time", "5", url])
    .creation_flags(NO_WIN)
    .output()
    .ok()?;
  if !out.status.success() || out.stdout.is_empty() {
    return None;
  }
  serde_json::from_slice(&out.stdout).ok()
}

fn url_encode_term(s: &str) -> String {
  let mut out = String::new();
  for b in s.trim().bytes() {
    if b.is_ascii_alphanumeric() || b == b'-' {
      out.push(b as char);
    } else if b == b' ' {
      out.push_str("%20");
    } else {
      out.push_str(&format!("%{:02X}", b));
    }
  }
  out
}

fn norm_title(s: &str) -> String {
  let spaced: String = s
    .chars()
    .map(|c| if c.is_alphanumeric() { c.to_lowercase().next().unwrap_or(c) } else { ' ' })
    .collect();
  spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sig_tokens(s: &str) -> Vec<String> {
  const STOP: &[&str] = &["the", "of", "and", "edition", "deluxe", "ultimate", "complete", "director", "cut", "goty", "game"];
  norm_title(s)
    .split_whitespace()
    .filter(|w| w.len() >= 2 && !STOP.contains(w))
    .map(|w| w.to_string())
    .collect()
}

// FIX #201: scores how closely a Steam result matches the query; prevents inventing random unrelated games
fn title_similarity_score(query: &str, candidate: &str) -> i32 {
  let q = norm_title(query);
  let c = norm_title(candidate);
  if q.is_empty() || c.is_empty() {
    return 0;
  }
  if q == c {
    return 100;
  }
  let q_compact = q.replace(' ', "");
  let c_compact = c.replace(' ', "");
  if q_compact == c_compact {
    return 98;
  }
  if q_compact.len() >= 4 && (c.starts_with(&q) || q.starts_with(&c)) {
    return 86;
  }
  let qt = sig_tokens(query);
  let ct = sig_tokens(candidate);
  if qt.is_empty() || ct.is_empty() {
    return if q_compact.len() >= 4 && c_compact.contains(&q_compact) { 60 } else { 0 };
  }
  let hits = qt.iter().filter(|w| ct.iter().any(|cw| cw == *w || (w.len() >= 4 && cw.starts_with(w.as_str())))).count();
  if hits == 0 {
    return 0;
  }
  let q_ratio = (hits * 100) / qt.len();
  let c_ratio = (hits * 100) / ct.len();
  if hits == qt.len() {
    return (72 + (c_ratio as i32) / 5).min(92);
  }
  ((q_ratio * 2 + c_ratio) / 3) as i32
}

// FIX #201: derives the full 460x215 header.jpg URL while preserving Steam's 2025/2026 asset hash path
fn upgrade_steam_cover_url(app_id: u64, tiny_image: &str) -> String {
  let t = tiny_image.trim();
  if t.starts_with("https://") {
    for marker in ["capsule_231x87.jpg", "capsule_sm_120.jpg", "capsule_184x69.jpg"] {
      if t.contains(marker) {
        return t.replace(marker, "header.jpg");
      }
    }
    return t.to_string();
  }
  if app_id > 0 {
    format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/header.jpg", app_id)
  } else {
    String::new()
  }
}

fn infer_offline_by_title(title: &str) -> bool {
  let low = title.to_ascii_lowercase();
  [
    "elden ring", "dark souls", "baldur", "sekiro", "cyberpunk", "witcher", "black myth",
    "lies of p", "armored core", "silksong", "hollow knight", "hades", "god of war",
    "tsushima", "expedition 33", "metaphor", "persona", "disco elysium", "alan wake",
  ]
  .iter()
  .any(|k| low.contains(k))
}

fn fetch_steam_appdetails(app_id: u64, fallback_title: &str, fallback_cover: &str) -> Option<GameCandidate> {
  if app_id == 0 {
    return None;
  }
  let details_url = format!("https://store.steampowered.com/api/appdetails?appids={}&l=english", app_id);
  let det_root = curl_get_json(&details_url)?;
  let key = app_id.to_string();
  let entry = det_root.get(&key)?;
  if !entry.get("success").and_then(|v| v.as_bool()).unwrap_or(false) {
    return None;
  }
  let data = entry.get("data")?;
  let title = data
    .get("name")
    .and_then(|v| v.as_str())
    .filter(|s| !s.trim().is_empty())
    .unwrap_or(fallback_title)
    .to_string();
  if title.trim().is_empty() {
    return None;
  }

  let cover_url = data
    .get("header_image")
    .and_then(|v| v.as_str())
    .filter(|s| s.starts_with("https://"))
    .map(|s| s.to_string())
    .unwrap_or_else(|| upgrade_steam_cover_url(app_id, fallback_cover));

  let (mut coming_soon, mut release_date) = (false, String::new());
  if let Some(rel) = data.get("release_date") {
    coming_soon = rel.get("coming_soon").and_then(|v| v.as_bool()).unwrap_or(false);
    release_date = rel.get("date").and_then(|v| v.as_str()).unwrap_or("").to_string();
  }

  let (mut is_online, mut has_single, mut has_pvp_or_mmo) = (false, false, false);
  if let Some(cats) = data.get("categories").and_then(|v| v.as_array()) {
    for c in cats {
      let cid = c.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
      let desc = c.get("description").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
      if cid == 2 {
        has_single = true;
      }
      if matches!(cid, 20 | 36 | 49) || desc.contains("online pvp") || desc.contains("mmo") {
        has_pvp_or_mmo = true;
        is_online = true;
      } else if matches!(cid, 1 | 38) && !has_single {
        is_online = true;
      }
    }
  }
  if (has_single && !has_pvp_or_mmo) || infer_offline_by_title(&title) {
    is_online = false;
  }

  let mut genres = Vec::new();
  if let Some(gs) = data.get("genres").and_then(|v| v.as_array()) {
    for g in gs.iter().take(3) {
      if let Some(d) = g.get("description").and_then(|v| v.as_str()) {
        genres.push(d.to_string());
      }
    }
  }

  Some(GameCandidate {
    title,
    source: "Steam".into(),
    app_id,
    cover_url,
    is_online,
    release_date,
    coming_soon,
    genres,
  })
}

fn encode_b64_bytes(input: &[u8]) -> String {
  const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
  for chunk in input.chunks(3) {
    let b0 = chunk[0] as u32;
    let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
    let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
    let n = (b0 << 16) | (b1 << 8) | b2;
    out.push(TBL[((n >> 18) & 0x3F) as usize] as char);
    out.push(TBL[((n >> 12) & 0x3F) as usize] as char);
    out.push(if chunk.len() > 1 { TBL[((n >> 6) & 0x3F) as usize] as char } else { '=' });
    out.push(if chunk.len() > 2 { TBL[(n & 0x3F) as usize] as char } else { '=' });
  }
  out
}

// Crisp offline-safe SVG data-URI cover for non-Steam Riot / Gacha titles so covers always display under CSP
fn make_svg_banner_data_url(title: &str, subtitle: &str, accent_hex: &str) -> String {
  let safe_t: String = title.chars().filter(|c| !matches!(c, '<' | '>' | '&' | '"' | '\'')).take(32).collect();
  let safe_s: String = subtitle.chars().filter(|c| !matches!(c, '<' | '>' | '&' | '"' | '\'')).take(36).collect();
  let svg = format!(
    "<svg xmlns='http://www.w3.org/2000/svg' width='460' height='215' viewBox='0 0 460 215'>\
     <defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'>\
     <stop offset='0%' stop-color='{acc}' stop-opacity='0.36'/>\
     <stop offset='100%' stop-color='#0b0e15' stop-opacity='0.98'/></linearGradient></defs>\
     <rect width='460' height='215' fill='#0b0e15'/>\
     <rect width='460' height='215' fill='url(#g)'/>\
     <rect x='18' y='22' width='4' height='46' rx='2' fill='{acc}'/>\
     <text x='32' y='46' fill='#f8fafc' font-family='Segoe UI,system-ui,sans-serif' font-size='23' font-weight='800'>{t}</text>\
     <text x='32' y='66' fill='#9ca3af' font-family='Segoe UI,system-ui,sans-serif' font-size='12' font-weight='600'>{s}</text>\
     </svg>",
    acc = accent_hex,
    t = safe_t,
    s = safe_s
  );
  format!("data:image/svg+xml;base64,{}", encode_b64_bytes(svg.as_bytes()))
}

fn builtin_non_steam_candidates(query: &str) -> Vec<GameCandidate> {
  struct Entry {
    keys: &'static [&'static str],
    title: &'static str,
    genre: &'static str,
    accent: &'static str,
    online: bool,
  }
  const CATALOG: &[Entry] = &[
    Entry { keys: &["2xko", "lion", "project l"], title: "2XKO", genre: "Tag Fighting", accent: "#a3e635", online: true },
    Entry { keys: &["league of legends", "leagueclient", "lol"], title: "League of Legends", genre: "MOBA", accent: "#d4a446", online: true },
    Entry { keys: &["teamfight tactics", "tft"], title: "Teamfight Tactics", genre: "Auto Battler", accent: "#38bdf8", online: true },
    Entry { keys: &["valorant"], title: "VALORANT", genre: "Tactical Shooter", accent: "#f43f5e", online: true },
    Entry { keys: &["legends of runeterra", "bacon"], title: "Legends of Runeterra", genre: "Card Strategy", accent: "#eab308", online: true },
    Entry { keys: &["genshin", "yuanshen"], title: "Genshin Impact", genre: "Open-World Action RPG", accent: "#38bdf8", online: true },
    Entry { keys: &["star rail", "honkai"], title: "Honkai: Star Rail", genre: "Turn-Based Sci-Fi RPG", accent: "#818cf8", online: true },
    Entry { keys: &["zenless", "zzz"], title: "Zenless Zone Zero", genre: "Urban Action RPG", accent: "#f59e0b", online: true },
  ];
  let q_low = norm_title(query);
  if q_low.is_empty() {
    return Vec::new();
  }
  let mut out = Vec::new();
  for e in CATALOG {
    if e.keys.iter().any(|k| q_low == *k || (q_low.len() >= 3 && (q_low.contains(k) || k.contains(&q_low)))) {
      out.push(GameCandidate {
        title: e.title.into(),
        source: "Built-in Profile".into(),
        app_id: 0,
        cover_url: make_svg_banner_data_url(e.title, e.genre, e.accent),
        is_online: e.online,
        release_date: String::new(),
        coming_soon: false,
        genres: vec![e.genre.into()],
      });
    }
  }
  out
}

fn lookup_steam_sync(query: &str) -> Result<GameLookupInfo, String> {
  let clean_q = clean_candidate_title(query);
  let empty = GameLookupInfo {
    found: false,
    app_id: 0,
    title: if clean_q.is_empty() { query.trim().to_string() } else { clean_q.clone() },
    is_online: false,
    cover_url: String::new(),
    release_date: String::new(),
    coming_soon: false,
    genres: Vec::new(),
  };
  if clean_q.is_empty() || is_generic_bad_clue(&clean_q) {
    return Ok(empty);
  }

  // Check if known codename maps directly to a Steam AppID
  if let Some((_, Some(known_id))) = map_known_codename(&clean_q) {
    if let Some(det) = fetch_steam_appdetails(known_id, &clean_q, "") {
      return Ok(GameLookupInfo {
        found: true,
        app_id: det.app_id,
        title: det.title,
        is_online: det.is_online,
        cover_url: det.cover_url,
        release_date: det.release_date,
        coming_soon: det.coming_soon,
        genres: det.genres,
      });
    }
  }

  let enc = url_encode_term(&clean_q);
  if enc.is_empty() {
    return Ok(empty);
  }
  let search_url = format!("https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US", enc);
  let Some(search_val) = curl_get_json(&search_url) else { return Err("Steam did not answer.".to_string()); };
  let Some(items) = search_val.get("items").and_then(|i| i.as_array()) else {
    return Ok(empty);
  };

  // FIX #201: pick highest-scoring match and REJECT results below threshold 48 so random names are never made up
  let best = items
    .iter()
    .filter_map(|v| {
      let nm = v.get("name").and_then(|n| n.as_str()).unwrap_or("");
      let sc = title_similarity_score(&clean_q, nm);
      if sc >= 48 { Some((sc, v)) } else { None }
    })
    .max_by_key(|(sc, _)| *sc)
    .map(|(_, v)| v);

  let Some(first) = best else {
    return Ok(empty);
  };
  let app_id = first.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
  let title = first.get("name").and_then(|v| v.as_str()).unwrap_or(&clean_q).to_string();
  let tiny_img = first.get("tiny_image").and_then(|v| v.as_str()).unwrap_or("");
  if app_id == 0 {
    return Ok(empty);
  }

  if let Some(det) = fetch_steam_appdetails(app_id, &title, tiny_img) {
    return Ok(GameLookupInfo {
      found: true,
      app_id: det.app_id,
      title: det.title,
      is_online: det.is_online,
      cover_url: det.cover_url,
      release_date: det.release_date,
      coming_soon: det.coming_soon,
      genres: det.genres,
    });
  }

  Ok(GameLookupInfo {
    found: true,
    app_id,
    title: title.clone(),
    is_online: !infer_offline_by_title(&title),
    cover_url: upgrade_steam_cover_url(app_id, tiny_img),
    release_date: String::new(),
    coming_soon: false,
    genres: Vec::new(),
  })
}

// Each source keeps its own label, so details from one store are never mixed into another.
fn extra_source_candidates(query: &str) -> Vec<GameCandidate> {
  let mut out: Vec<GameCandidate> = Vec::new();
  let enc = url_encode_term(query);
  if enc.is_empty() { return out; }

  if let Some(v) = curl_get_json(&format!("https://catalog.gog.com/v1/catalog?limit=10&query=like:{}&productType=in:game", enc)) {
    let mut best: Option<(i32, GameCandidate)> = None;
    for list in ["products", "dreamlistGames"] {
      let Some(arr) = v.get(list).and_then(|x| x.as_array()) else { continue; };
      for g in arr {
        let title = g.get("title").and_then(|x| x.as_str()).unwrap_or("");
        let score = title_similarity_score(query, title);
        if score < 80 || best.as_ref().map(|b| b.0 >= score).unwrap_or(false) { continue; }
        let has = |slug: &str| {
          g.get("features").and_then(|x| x.as_array())
            .map(|f| f.iter().any(|x| x.get("slug").and_then(|s| s.as_str()) == Some(slug)))
            .unwrap_or(false)
        };
        let genres = g.get("genres").and_then(|x| x.as_array())
          .map(|a| a.iter().take(3).filter_map(|x| x.get("name").and_then(|n| n.as_str()).map(|s| s.to_string())).collect())
          .unwrap_or_default();
        best = Some((score, GameCandidate {
          title: title.to_string(),
          source: "GOG".into(),
          app_id: 0,
          cover_url: g.get("coverHorizontal").and_then(|x| x.as_str()).filter(|s| s.starts_with("https://")).unwrap_or("").to_string(),
          is_online: has("multi") && !has("single"),
          release_date: g.get("releaseDate").and_then(|x| x.as_str()).unwrap_or("").to_string(),
          coming_soon: false,
          genres,
        }));
      }
    }
    if let Some((_, c)) = best { out.push(c); }
  }

  let wiki = format!(
    "https://en.wikipedia.org/w/api.php?action=query&format=json&generator=search&gsrlimit=5&gsrsearch={}%20video%20game&prop=pageimages%7Cdescription&piprop=thumbnail&pithumbsize=460",
    enc
  );
  if let Some(pages) = curl_get_json(&wiki).and_then(|v| v.pointer("/query/pages").and_then(|p| p.as_object().cloned())) {
    let best = pages.values().filter_map(|p| {
      let title = p.get("title").and_then(|x| x.as_str())?;
      let desc = p.get("description").and_then(|x| x.as_str()).unwrap_or("");
      let clean = title.split(" (").next().unwrap_or(title);
      let score = title_similarity_score(query, clean);
      if score < 80 || !desc.to_ascii_lowercase().contains("video game") { return None; }
      Some((score, clean.to_string(), desc.to_string(), p.pointer("/thumbnail/source").and_then(|x| x.as_str()).unwrap_or("").to_string()))
    }).max_by_key(|x| x.0);
    if let Some((_, title, desc, cover)) = best {
      out.push(GameCandidate {
        is_online: !infer_offline_by_title(&title) && desc.to_ascii_lowercase().contains("online"),
        title,
        source: "Wikipedia".into(),
        app_id: 0,
        cover_url: cover,
        release_date: String::new(),
        coming_soon: false,
        genres: vec![desc],
      });
    }
  }
  out
}

// Steam first. The others are only used when Steam has no match.
fn lookup_any_source(query: &str) -> Result<GameLookupInfo, String> {
  let steam = lookup_steam_sync(query);
  if steam.as_ref().map(|s| s.found).unwrap_or(false) { return steam; }
  match extra_source_candidates(&clean_candidate_title(query)).into_iter().next() {
    Some(c) => Ok(GameLookupInfo {
      found: true,
      app_id: 0,
      title: c.title,
      is_online: c.is_online,
      cover_url: c.cover_url,
      release_date: c.release_date,
      coming_soon: false,
      genres: c.genres,
    }),
    None => steam,
  }
}

#[tauri::command]
pub async fn lookup_game_metadata(window: tauri::Window, query: String) -> Result<GameLookupInfo, String> {
  crate::security::assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || lookup_any_source(&query))
    .await
    .map_err(|e| e.to_string())?
}

fn push_unique_candidate(
  candidates: &mut Vec<GameCandidate>,
  seen_app_ids: &mut HashSet<u64>,
  seen_titles: &mut HashSet<String>,
  mut c: GameCandidate,
) {
  if c.title.trim().is_empty() {
    return;
  }
  if c.app_id > 0 && !seen_app_ids.insert(c.app_id) {
    return;
  }
  let nt = norm_title(&c.title);
  if c.app_id == 0 && !seen_titles.insert(nt.clone()) {
    return;
  }
  seen_titles.insert(nt);
  if c.cover_url.is_empty() && c.app_id > 0 {
    c.cover_url = upgrade_steam_cover_url(c.app_id, "");
  }
  candidates.push(c);
}

// FIX #201: combines .exe PE metadata, game folder clues, local steam_appid/ini files, built-in Riot/Gacha profiles,
// and top Steam search hits into a visual candidate list for 1-click user selection.
fn suggest_candidates_sync(target_path: Option<String>, query: Option<String>) -> GameCandidatesResponse {
  let raw_path = target_path.unwrap_or_default();
  let raw_query = query.unwrap_or_default();
  let local = inspect_local_game_clues(&raw_path);

  let mut detected_clues: Vec<String> = Vec::new();
  let mut push_clue = |s: &str| {
    let cl = clean_candidate_title(s);
    if !cl.is_empty()
      && !is_generic_bad_clue(&cl)
      && !detected_clues.iter().any(|e| norm_title(e) == norm_title(&cl))
    {
      detected_clues.push(cl);
    }
  };

  // FIX #201b: exact game/product clue (e.g. Riot --launch-product=bacon -> Legends of Runeterra) beats stale raw_query
  if let Some(ref exact) = local.exact_title {
    push_clue(exact);
  }
  let skip_stale_query = local.exact_title.is_some() && raw_path.to_ascii_lowercase().contains("--launch-product=");
  if !skip_stale_query && !raw_query.trim().is_empty() {
    push_clue(&raw_query);
  }
  if let Some(ref prod) = local.pe_product_name {
    push_clue(prod);
  }
  for f in &local.folder_names {
    push_clue(f);
  }
  if let Some(ref desc) = local.pe_file_desc {
    push_clue(desc);
  }
  if let Some(ref stem) = local.exe_stem_clean {
    push_clue(stem);
  }

  let mut candidates: Vec<GameCandidate> = Vec::new();
  let mut seen_app_ids: HashSet<u64> = HashSet::new();
  let mut seen_titles: HashSet<String> = HashSet::new();

  // 1. Exact Steam AppID found inside game folder (steam_appid.txt / emulator .ini / appmanifest.acf / steam://)
  let mut exact_appid = local.steam_app_id;
  if exact_appid.is_none() {
    for cl in &detected_clues {
      if let Some((_, Some(id))) = map_known_codename(cl) {
        exact_appid = Some(id);
        break;
      }
    }
  }
  if let Some(aid) = exact_appid {
    if let Some(mut det) = fetch_steam_appdetails(aid, local.exact_title.as_deref().unwrap_or(""), "") {
      det.source = "Game File AppID".into();
      push_unique_candidate(&mut candidates, &mut seen_app_ids, &mut seen_titles, det);
    }
  }

  // 2. Built-in Riot & Gacha profiles (2XKO, LoL, TFT, Genshin, HSR, ZZZ)
  for cl in detected_clues.iter().take(3) {
    for b in builtin_non_steam_candidates(cl) {
      push_unique_candidate(&mut candidates, &mut seen_app_ids, &mut seen_titles, b);
    }
  }

  // 3. Query Steam storesearch for up to the top 2 distinct clues
  let mut searched_terms: HashSet<String> = HashSet::new();
  for cl in detected_clues.iter() {
    if candidates.len() >= 6 || searched_terms.len() >= 2 {
      break;
    }
    let key = norm_title(cl);
    if key.is_empty() || !searched_terms.insert(key) {
      continue;
    }
    let enc = url_encode_term(cl);
    if enc.is_empty() {
      continue;
    }
    let search_url = format!("https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US", enc);
    let Some(search_val) = curl_get_json(&search_url) else { continue; };
    let Some(items) = search_val.get("items").and_then(|i| i.as_array()) else { continue; };

    let mut ranked: Vec<(i32, &serde_json::Value)> = items
      .iter()
      .filter_map(|v| {
        let nm = v.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let id = v.get("id").and_then(|n| n.as_u64()).unwrap_or(0);
        if nm.is_empty() || id == 0 {
          return None;
        }
        let sc = title_similarity_score(cl, nm);
        let min_sc = if !raw_query.trim().is_empty() && norm_title(&raw_query) == norm_title(cl) { 15 } else { 35 };
        if sc >= min_sc { Some((sc, v)) } else { None }
      })
      .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0));

    for (idx_hit, (_, item)) in ranked.into_iter().take(5).enumerate() {
      if candidates.len() >= 6 {
        break;
      }
      let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
      if seen_app_ids.contains(&id) {
        continue;
      }
      let title = item.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
      let tiny = item.get("tiny_image").and_then(|v| v.as_str()).unwrap_or("");

      // Enrich the #1 Steam hit with full appdetails (genres + release date + online flag)
      if idx_hit == 0 && candidates.is_empty() {
        if let Some(det) = fetch_steam_appdetails(id, &title, tiny) {
          push_unique_candidate(&mut candidates, &mut seen_app_ids, &mut seen_titles, det);
          continue;
        }
      }
      push_unique_candidate(
        &mut candidates,
        &mut seen_app_ids,
        &mut seen_titles,
        GameCandidate {
          title: title.clone(),
          source: "Steam Match".into(),
          app_id: id,
          cover_url: upgrade_steam_cover_url(id, tiny),
          is_online: !infer_offline_by_title(&title),
          release_date: String::new(),
          coming_soon: false,
          genres: Vec::new(),
        },
      );
    }
  }

  // 3b. The same game from GOG and Wikipedia, shown next to Steam under its own label
  if let Some(cl) = detected_clues.first() {
    candidates.extend(extra_source_candidates(cl));
  }

  // 4. Always include local file/folder name option if no candidate matches it yet, so offline/non-Steam games are selectable
  if let Some(first_local) = local
    .exact_title
    .as_ref()
    .or(local.pe_product_name.as_ref())
    .or_else(|| local.folder_names.first())
    .or(local.exe_stem_clean.as_ref())
  {
    let clean_loc = clean_candidate_title(first_local);
    if !clean_loc.is_empty()
      && !is_generic_bad_clue(&clean_loc)
      && !candidates.iter().any(|c| norm_title(&c.title) == norm_title(&clean_loc))
    {
      push_unique_candidate(
        &mut candidates,
        &mut seen_app_ids,
        &mut seen_titles,
        GameCandidate {
          title: clean_loc.clone(),
          source: "From Game Folder / .exe".into(),
          app_id: 0,
          cover_url: make_svg_banner_data_url(&clean_loc, "Local PC Game", "#76b900"),
          is_online: !infer_offline_by_title(&clean_loc),
          release_date: String::new(),
          coming_soon: false,
          genres: Vec::new(),
        },
      );
    }
  }

  let best_guess_name = local
    .exact_title
    .or_else(|| candidates.first().map(|c| c.title.clone()))
    .or(local.pe_product_name)
    .or_else(|| local.folder_names.into_iter().next())
    .or(local.exe_stem_clean)
    .unwrap_or_else(|| clean_candidate_title(&raw_query));

  GameCandidatesResponse {
    best_guess_name,
    detected_clues,
    candidates,
  }
}

#[tauri::command]
pub async fn suggest_game_candidates(
  window: tauri::Window,
  target_path: Option<String>,
  query: Option<String>,
) -> Result<GameCandidatesResponse, String> {
  crate::security::assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || suggest_candidates_sync(target_path, query))
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn ping_refuses_local_and_private_addresses() {
    for bad in ["127.0.0.1:443", "192.168.1.1:80", "10.0.0.1:443", "localhost:443", "router.lan:443"] {
      assert!(validate_public_ping_host(bad).is_err(), "allowed: {}", bad);
    }
    assert!(validate_public_ping_host("1.1.1.1:443").is_ok());
    assert!(validate_public_ping_host("104.160.141.3:443").is_ok());
    assert!(validate_public_ping_host("dynamodb.eu-central-1.amazonaws.com:443").is_ok());
  }
}