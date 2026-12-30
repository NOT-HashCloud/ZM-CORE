use crate::security::{
  assert_trusted_window, is_valid_btih_magnet, secure_curl_get, validate_public_web_url,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tauri::Window;

const MAX_QUERIES: usize = 30;
const MAX_SOURCES: usize = 12;
const MAX_FEED_BYTES: usize = 48 * 1024 * 1024;
const WATCH_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) ZMCore/3.1";

// FIX #205/#211/#214/#215/#218 (Choice 1-B): Hydra JSON + RSS/Atom + custom HTTPS sources
// protected by per-hop public-IP DNS pinning and strict output link sanitization.
#[derive(Deserialize, Clone)]
pub struct WatchSourceCfg {
  pub id: String,
  pub label: String,
  pub url: String,
  pub kind: String, // "hydra_json" | "rss" | "reddit_json"
  pub primary: bool,
}

#[derive(Serialize, Clone)]
pub struct WatchMatch {
  pub query: String,
  pub source_id: String,
  pub source_label: String,
  pub title: String,
  pub date: String,
  pub is_primary: bool,
  pub url: String,
  pub page_url: String,
}

#[derive(Serialize, Clone)]
pub struct WatchSourceStatus {
  pub id: String,
  pub label: String,
  pub ok: bool,
  pub items_scanned: usize,
  pub error: String,
}

#[derive(Serialize, Clone)]
pub struct WatchCheckReport {
  pub matches: Vec<WatchMatch>,
  pub sources: Vec<WatchSourceStatus>,
}

// FIX #215/#218: allow public https/http links or strict magnet:?xt=urn:btih: links only
fn sanitize_output_link(raw: &str) -> String {
  let t = raw.trim();
  if is_valid_btih_magnet(t) {
    return t.to_string();
  }
  validate_public_web_url(t, true).map(|u| u.to_string()).unwrap_or_default()
}

fn sanitize_web_page_url(raw: &str) -> String {
  validate_public_web_url(raw.trim(), true).map(|u| u.to_string()).unwrap_or_default()
}

fn url_encode_query(s: &str) -> String {
  let mut out = String::new();
  for b in s.trim().bytes() {
    if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
      out.push(b as char);
    } else if b == b' ' {
      out.push('+');
    } else {
      out.push_str(&format!("%{:02X}", b));
    }
  }
  out
}

fn norm_q(s: &str) -> String {
  let spaced: String = s
    .chars()
    .map(|c| if c.is_alphanumeric() { c.to_lowercase().next().unwrap_or(c) } else { ' ' })
    .collect();
  spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn matches_game_title(query: &str, candidate: &str) -> bool {
  let q_raw = norm_q(query);
  let q = q_raw.strip_prefix("the ").unwrap_or(&q_raw);
  let c = norm_q(candidate);
  if q.len() < 2 || c.is_empty() {
    return false;
  }
  if c.contains(q) {
    return true;
  }
  let tokens: Vec<&str> = q
    .split_whitespace()
    .filter(|w| w.len() >= 3 && !matches!(*w, "the" | "and" | "for" | "with" | "edition" | "repack"))
    .collect();
  if tokens.is_empty() {
    return false;
  }
  let hits = tokens.iter().filter(|t| c.contains(*t)).count();
  hits == tokens.len()
}

fn fallback_site_page_url(src: &WatchSourceCfg, title_or_q: &str) -> String {
  let enc = url_encode_query(title_or_q);
  if enc.is_empty() {
    return String::new();
  }
  let id_low = src.id.to_ascii_lowercase();
  let url_low = src.url.to_ascii_lowercase();
  if id_low == "fitgirl" || url_low.contains("fitgirl") {
    format!("https://fitgirl-repacks.site/?s={}", enc)
  } else if id_low == "dodi" || url_low.contains("dodi") {
    format!("https://dodi-repacks.site/?s={}", enc)
  } else if id_low == "steamrip" || url_low.contains("steamrip") {
    format!("https://steamrip.com/?s={}", enc)
  } else if id_low == "onlinefix" || url_low.contains("onlinefix") {
    format!("https://online-fix.me/index.php?do=search&subaction=search&story={}", enc)
  } else {
    String::new()
  }
}

// FIX #218: route all feed & search fetches through DNS-pinned, per-hop redirect-checked secure_curl_get
fn fetch_feed_secure(raw_url: &str, max_sec: u32) -> Result<String, String> {
  secure_curl_get(raw_url, max_sec, MAX_FEED_BYTES, 4, WATCH_UA)
}

fn scan_hydra_json(body: &str, src: &WatchSourceCfg, queries: &[String]) -> Result<(usize, Vec<WatchMatch>), String> {
  let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "Invalid JSON feed.".to_string())?;
  let list = v
    .get("downloads")
    .and_then(|d| d.as_array())
    .or_else(|| v.as_array())
    .ok_or_else(|| "Missing Hydra 'downloads' array.".to_string())?;

  let mut hits = Vec::new();
  let mut seen = HashSet::new();
  for item in list {
    let title = item.get("title").and_then(|x| x.as_str()).unwrap_or("").trim();
    if title.is_empty() {
      continue;
    }
    let date = item
      .get("uploadDate")
      .or_else(|| item.get("date"))
      .and_then(|x| x.as_str())
      .unwrap_or("")
      .chars()
      .take(10)
      .collect::<String>();

    let mut direct_http = sanitize_web_page_url(item.get("url").and_then(|x| x.as_str()).unwrap_or(""));
    let mut direct_any = direct_http.clone();
    if let Some(uris) = item.get("uris").and_then(|u| u.as_array()) {
      for u in uris {
        let raw_u = u.as_str().unwrap_or("");
        let clean = sanitize_output_link(raw_u);
        if clean.is_empty() { continue; }
        if direct_any.is_empty() { direct_any = clean.clone(); }
        if direct_http.is_empty() && (clean.starts_with("https://") || clean.starts_with("http://")) {
          direct_http = clean;
        }
      }
    }
    let primary_link = if !direct_http.is_empty() { direct_http.clone() } else { direct_any };

    for q in queries {
      if matches_game_title(q, title) {
        let key = format!("{}|{}|{}", src.id, norm_q(q), norm_q(title));
        if seen.insert(key) {
          let page_url = if !direct_http.is_empty() {
            direct_http.clone()
          } else {
            fallback_site_page_url(src, q)
          };
          hits.push(WatchMatch {
            query: q.clone(),
            source_id: src.id.clone(),
            source_label: src.label.clone(),
            title: title.chars().take(180).collect(),
            date: date.clone(),
            is_primary: src.primary,
            url: primary_link.clone(),
            page_url,
          });
        }
      }
    }
  }
  Ok((list.len(), hits))
}

fn scan_reddit_json(body: &str, src: &WatchSourceCfg, queries: &[String]) -> Result<(usize, Vec<WatchMatch>), String> {
  let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "Invalid Reddit JSON.".to_string())?;
  let children = v
    .pointer("/data/children")
    .and_then(|c| c.as_array())
    .ok_or_else(|| "Missing Reddit listing.".to_string())?;

  let mut hits = Vec::new();
  let mut seen = HashSet::new();
  for ch in children {
    let Some(data) = ch.get("data") else { continue; };
    let title = data.get("title").and_then(|x| x.as_str()).unwrap_or("").trim();
    if title.is_empty() {
      continue;
    }
    let permalink = data
      .get("permalink")
      .and_then(|x| x.as_str())
      .filter(|p| p.starts_with('/'))
      .map(|p| sanitize_web_page_url(&format!("https://www.reddit.com{}", p)))
      .unwrap_or_default();
    for q in queries {
      if matches_game_title(q, title) {
        let key = format!("{}|{}|{}", src.id, norm_q(q), norm_q(title));
        if seen.insert(key) {
          hits.push(WatchMatch {
            query: q.clone(),
            source_id: src.id.clone(),
            source_label: src.label.clone(),
            title: title.chars().take(180).collect(),
            date: String::new(),
            is_primary: src.primary,
            url: permalink.clone(),
            page_url: permalink.clone(),
          });
        }
      }
    }
  }
  Ok((children.len(), hits))
}

fn xml_unescape(s: &str) -> String {
  s.replace("&amp;", "&")
    .replace("&lt;", "<")
    .replace("&gt;", ">")
    .replace("&quot;", "\"")
    .replace("&#39;", "'")
    .replace("&#8211;", "-")
    .replace("&#8217;", "'")
    .replace("<![CDATA[", "")
    .replace("]]>", "")
    .trim()
    .to_string()
}

fn xml_tag_value(block: &str, tag: &str) -> String {
  let open = format!("<{}", tag);
  let close = format!("</{}>", tag);
  let Some(start_idx) = block.find(&open) else { return String::new(); };
  let after_open = &block[start_idx..];
  let Some(gt_rel) = after_open.find('>') else { return String::new(); };
  let content_start = &after_open[gt_rel + 1..];
  let Some(end_rel) = content_start.find(&close) else { return String::new(); };
  xml_unescape(&content_start[..end_rel])
}

fn atom_link_href(block: &str) -> String {
  let Some(pos) = block.find("<link") else { return String::new(); };
  let tail = &block[pos..];
  let Some(end_tag) = tail.find('>') else { return String::new(); };
  let tag_str = &tail[..end_tag];
  if let Some(hpos) = tag_str.find("href=\"") {
    let rest = &tag_str[hpos + 6..];
    if let Some(qend) = rest.find('"') {
      return xml_unescape(&rest[..qend]);
    }
  }
  String::new()
}

fn scan_rss_or_atom(body: &str, src: &WatchSourceCfg, queries: &[String]) -> (usize, Vec<WatchMatch>) {
  let mut count = 0usize;
  let mut hits = Vec::new();
  let mut seen = HashSet::new();

  let use_atom = !body.contains("<item>") && body.contains("<entry");
  let delim = if use_atom { "<entry" } else { "<item>" };
  let end_delim = if use_atom { "</entry>" } else { "</item>" };

  for chunk in body.split(delim).skip(1).take(500) {
    let block = chunk.split(end_delim).next().unwrap_or(chunk);
    let title = xml_tag_value(block, "title");
    if title.is_empty() {
      continue;
    }
    count += 1;
    let raw_link = if use_atom {
      atom_link_href(block)
    } else {
      xml_tag_value(block, "link")
    };
    let link = sanitize_web_page_url(&raw_link);
    let raw_date = if use_atom {
      let u = xml_tag_value(block, "updated");
      if u.is_empty() { xml_tag_value(block, "published") } else { u }
    } else {
      xml_tag_value(block, "pubDate")
    };
    let short_date: String = if use_atom {
      raw_date.chars().take(10).collect()
    } else {
      raw_date.chars().take(16).collect()
    };

    for q in queries {
      if matches_game_title(q, &title) {
        let key = format!("{}|{}|{}", src.id, norm_q(q), norm_q(&title));
        if seen.insert(key) {
          hits.push(WatchMatch {
            query: q.clone(),
            source_id: src.id.clone(),
            source_label: src.label.clone(),
            title: title.chars().take(180).collect(),
            date: short_date.clone(),
            is_primary: src.primary,
            url: link.clone(),
            page_url: link.clone(),
          });
        }
      }
    }
  }
  (count, hits)
}

fn live_search_url_for_source(src: &WatchSourceCfg, query: &str) -> Option<String> {
  let enc = url_encode_query(query);
  if enc.is_empty() {
    return None;
  }
  let id_low = src.id.to_ascii_lowercase();
  let url_low = src.url.to_ascii_lowercase();
  if id_low == "fitgirl" || url_low.contains("fitgirl") {
    Some(format!("https://fitgirl-repacks.site/?s={}&feed=rss2", enc))
  } else if id_low == "dodi" || url_low.contains("dodi") {
    Some(format!("https://dodi-repacks.site/?s={}&feed=rss2", enc))
  } else if id_low == "crackwatch" || url_low.contains("crackwatch") {
    Some(format!("https://www.reddit.com/r/CrackWatch/search.rss?q={}&restrict_sr=1&sort=new", enc))
  } else {
    None
  }
}

#[tauri::command]
pub async fn check_repack_watch(
  window: Window,
  queries: Vec<String>,
  sources: Vec<WatchSourceCfg>,
) -> Result<WatchCheckReport, String> {
  assert_trusted_window(&window)?;
  tauri::async_runtime::spawn_blocking(move || -> WatchCheckReport {
    let clean_queries: Vec<String> = queries
      .into_iter()
      .map(|s| s.trim().chars().take(100).collect::<String>())
      .filter(|s| s.len() >= 2)
      .take(MAX_QUERIES)
      .collect();

    let mut all_matches: Vec<WatchMatch> = Vec::new();
    let mut statuses: Vec<WatchSourceStatus> = Vec::new();
    let mut global_seen: HashSet<String> = HashSet::new();

    for src in sources.into_iter().take(MAX_SOURCES) {
      if src.url.trim().is_empty() {
        statuses.push(WatchSourceStatus {
          id: src.id,
          label: src.label,
          ok: false,
          items_scanned: 0,
          error: "No URL configured.".into(),
        });
        continue;
      }

      let mut source_ok = false;
      let mut source_scanned: usize = 0;
      let mut source_err = String::new();
      let mut matched_with_direct_page: HashSet<String> = HashSet::new();

      match fetch_feed_secure(src.url.trim(), 20) {
        Ok(body) => {
          let parsed = match src.kind.as_str() {
            "rss" => Ok(scan_rss_or_atom(&body, &src, &clean_queries)),
            "reddit_json" => {
              if body.trim_start().starts_with('<') {
                Ok(scan_rss_or_atom(&body, &src, &clean_queries))
              } else {
                scan_reddit_json(&body, &src, &clean_queries)
              }
            }
            _ => scan_hydra_json(&body, &src, &clean_queries),
          };
          match parsed {
            Ok((count, hits)) => {
              source_ok = true;
              source_scanned = count;
              for h in hits {
                if !h.page_url.is_empty() && !h.page_url.contains("?s=") {
                  matched_with_direct_page.insert(norm_q(&h.query));
                }
                let gkey = format!("{}|{}|{}", h.source_id, norm_q(&h.query), norm_q(&h.title));
                if global_seen.insert(gkey) {
                  all_matches.push(h);
                }
              }
            }
            Err(e) => {
              source_err = e;
            }
          }
        }
        Err(e) => {
          source_err = e;
        }
      }

      for q in clean_queries.iter().take(8) {
        let qk = norm_q(q);
        if matched_with_direct_page.contains(&qk) {
          continue;
        }
        let Some(search_url) = live_search_url_for_source(&src, q) else { break; };
        if let Ok(search_body) = fetch_feed_secure(&search_url, 10) {
          let one_q = vec![q.clone()];
          let (sc, sh) = scan_rss_or_atom(&search_body, &src, &one_q);
          if sc > 0 || search_body.contains("<rss") || search_body.contains("<feed") {
            source_ok = true;
            source_err.clear();
            source_scanned += sc;
          }
          for h in sh {
            let mut upgraded = false;
            for ex in all_matches.iter_mut() {
              if ex.source_id == h.source_id && norm_q(&ex.query) == qk && !h.page_url.is_empty() {
                ex.page_url = h.page_url.clone();
                if ex.url.is_empty() {
                  ex.url = h.page_url.clone();
                }
                upgraded = true;
              }
            }
            if !upgraded {
              let gkey = format!("{}|{}|{}", h.source_id, qk, norm_q(&h.title));
              if global_seen.insert(gkey) {
                all_matches.push(h);
              }
            }
          }
        }
      }

      statuses.push(WatchSourceStatus {
        id: src.id,
        label: src.label,
        ok: source_ok,
        items_scanned: source_scanned,
        error: if source_ok { String::new() } else { source_err },
      });
    }

    all_matches.sort_by(|a, b| b.is_primary.cmp(&a.is_primary));
    WatchCheckReport {
      matches: all_matches,
      sources: statuses,
    }
  })
  .await
  .map_err(|e| e.to_string())
}