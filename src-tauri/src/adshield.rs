// ZM Core v3.5.3 -- adshield.rs
// FIX #257: decides which ads and trackers are blocked in the Websites tab.
// The rules come from EasyList and EasyPrivacy, which are downloaded once a week. Only addresses that
// belong to another site than the open page are checked, so a site cannot be broken by its own files.

use crate::security::{appdata_zmcore_dir, secure_curl_get};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const LISTS: [(&str, &str); 2] = [
  ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
  ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
];
const LIST_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MAX_LIST_BYTES: usize = 24 * 1024 * 1024;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) ZMCore/3.5";

// Used until the lists are downloaded, and when there is no internet.
const BUILT_IN: &[&str] = &[
  "doubleclick.net", "googlesyndication.com", "googleadservices.com", "googletagservices.com", "google-analytics.com",
  "amazon-adsystem.com", "adnxs.com", "adsrvr.org", "rubiconproject.com", "pubmatic.com", "openx.net", "criteo.com",
  "criteo.net", "casalemedia.com", "taboola.com", "outbrain.com", "scorecardresearch.com", "quantserve.com",
  "moatads.com", "smartadserver.com", "3lift.com", "sharethrough.com", "indexww.com", "bidswitch.net", "adform.net",
  "advertising.com", "media.net", "mgid.com", "revcontent.com", "popads.net", "popcash.net", "propellerads.com",
  "adsterra.com", "exoclick.com", "juicyads.com", "onclickads.net", "hotjar.com", "yieldmo.com", "gumgum.com",
  "teads.tv", "sovrn.com", "lijit.com", "zedo.com", "nitropay.com", "venatusmedia.com", "playwire.com",
];

struct AllowRule {
  path: String,
  pages: Vec<String>, // empty means every page
}

#[derive(Default)]
struct Rules {
  hosts: HashSet<String>,
  paths: HashMap<String, Vec<String>>,
  allowed: HashMap<String, Vec<AllowRule>>,
}

struct Page {
  host: String,
  blocked: u32,
}

#[derive(Serialize, Clone, Default)]
pub struct ShieldStatus {
  pub on: bool,
  pub site: String,
  pub site_off: bool,
  pub blocked: u32,
  pub rules: usize,
}

static ON: AtomicBool = AtomicBool::new(false);
static RULES: Mutex<Option<Arc<Rules>>> = Mutex::new(None);
static OFF_SITES: Mutex<Vec<String>> = Mutex::new(Vec::new());
// The page that is open in each website window.
static PAGES: Mutex<BTreeMap<String, Page>> = Mutex::new(BTreeMap::new());

// ======================= RULES =======================

// "a.b.example.com" also counts as "b.example.com" and "example.com".
fn host_and_parents(host: &str) -> impl Iterator<Item = &str> {
  std::iter::successors(Some(host), |h| h.split_once('.').map(|x| x.1)).filter(|h| h.contains('.'))
}

// The part of an address that belongs to one owner: "www.example.com" becomes "example.com".
fn site_of(host: &str) -> String {
  let parts: Vec<&str> = host.split('.').collect();
  let n = parts.len();
  let long_ending = n >= 3 && parts[n - 1].len() == 2 && parts[n - 2].len() <= 3; // such as .co.uk
  let keep = if long_ending { 3 } else { 2 };
  parts[n.saturating_sub(keep)..].join(".")
}

impl Rules {
  // Reads one line of a list. Rules that ZM Core cannot follow exactly are left out.
  fn add_line(&mut self, line: &str) {
    let (allow, rule) = match line.strip_prefix("@@") {
      Some(rest) => (true, rest),
      None => (false, line),
    };
    let Some(rule) = rule.strip_prefix("||") else { return; };
    let (address, options) = rule.split_once('$').unwrap_or((rule, ""));

    let mut pages: Vec<String> = Vec::new();
    let mut has_kind = false;
    let mut useful_kind = false;
    for option in options.split(',').filter(|o| !o.is_empty()) {
      if let Some(list) = option.strip_prefix("domain=") {
        pages = list.split('|').map(|p| p.to_ascii_lowercase()).collect();
        continue;
      }
      match option {
        "third-party" | "3p" => {}
        "script" | "image" | "media" => {
          has_kind = true;
          useful_kind = true;
        }
        "stylesheet" | "subdocument" | "xmlhttprequest" | "object" | "other" | "ping" | "font" | "websocket" | "popup" => {
          has_kind = true;
        }
        _ => return,
      }
    }
    if (has_kind && !useful_kind) || pages.iter().any(|p| p.starts_with('~')) || (!allow && !pages.is_empty()) {
      return;
    }

    let address = match address.split_once('*') {
      Some((start, _)) if allow => start,
      Some(_) => return,
      None => address,
    };
    let end = address.find(|c: char| matches!(c, '/' | '^' | ':' | '?' | '|')).unwrap_or(address.len());
    let host = address[..end].to_ascii_lowercase();
    let path = address[end..].trim_matches(|c: char| c == '^' || c == '|').to_ascii_lowercase();
    let host_ok = host.contains('.')
      && !host.ends_with('.')
      && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    if !host_ok || path.contains('^') || (!path.is_empty() && !path.starts_with('/')) {
      return;
    }

    if allow {
      self.allowed.entry(host).or_default().push(AllowRule { path, pages });
    } else if path.is_empty() {
      self.hosts.insert(host);
    } else {
      self.paths.entry(host).or_default().push(path);
    }
  }

  fn blocks(&self, host: &str, path: &str, page: &str) -> bool {
    let on_page = |r: &AllowRule| r.pages.is_empty() || host_and_parents(page).any(|h| r.pages.iter().any(|p| p == h));
    let allowed = host_and_parents(host)
      .filter_map(|h| self.allowed.get(h))
      .flatten()
      .any(|r| path.starts_with(r.path.as_str()) && on_page(r));
    if allowed {
      return false;
    }
    host_and_parents(host).any(|h| {
      self.hosts.contains(h)
        || self.paths.get(h).map(|list| list.iter().any(|p| path.starts_with(p.as_str()))).unwrap_or(false)
    })
  }

  fn count(&self) -> usize {
    self.hosts.len() + self.paths.values().map(|v| v.len()).sum::<usize>()
  }
}

// ======================= LISTS ON DISK =======================

fn shield_dir() -> PathBuf {
  let dir = appdata_zmcore_dir().join("adshield");
  let _ = std::fs::create_dir_all(&dir);
  dir
}

// Returns the saved list, and downloads it first when it is missing or older than a week.
fn list_text(name: &str, address: &str) -> Option<String> {
  let file = shield_dir().join(name);
  let fresh = std::fs::metadata(&file)
    .and_then(|m| m.modified())
    .ok()
    .and_then(|t| t.elapsed().ok())
    .map(|age| age < LIST_AGE)
    .unwrap_or(false);
  if !fresh {
    if let Ok(text) = secure_curl_get(address, 25, MAX_LIST_BYTES, 3, USER_AGENT) {
      if text.starts_with("[Adblock") {
        let _ = std::fs::write(&file, &text);
        return Some(text);
      }
    }
  }
  std::fs::read_to_string(&file).ok()
}

fn set_rules(rules: Option<Arc<Rules>>) {
  if let Ok(mut saved) = RULES.lock() {
    *saved = rules;
  }
}

fn built_in_rules() -> Rules {
  let mut rules = Rules::default();
  rules.hosts.extend(BUILT_IN.iter().map(|h| h.to_string()));
  rules
}

// ======================= USED BY THE WEBSITES TAB =======================

pub fn start(on: bool) {
  let saved = std::fs::read_to_string(shield_dir().join("off_sites.json"))
    .ok()
    .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
    .unwrap_or_default();
  if let Ok(mut sites) = OFF_SITES.lock() {
    *sites = saved;
  }
  set_on(on);
}

pub fn set_on(on: bool) {
  set_on_and_then(on, || {});
}

// FIX #307: runs a completion hook after rules are cleared or loaded so open website tabs reload with the new rules.
pub fn set_on_and_then<F>(on: bool, on_ready: F)
where
  F: FnOnce() + Send + 'static,
{
  ON.store(on, Ordering::SeqCst);
  if !on {
    set_rules(None);
    on_ready();
    return;
  }
  set_rules(Some(Arc::new(built_in_rules())));
  std::thread::spawn(move || {
    let mut rules = built_in_rules();
    for (name, address) in LISTS {
      if let Some(text) = list_text(name, address) {
        for line in text.lines() {
          rules.add_line(line.trim());
        }
      }
    }
    if ON.load(Ordering::SeqCst) {
      set_rules(Some(Arc::new(rules)));
      on_ready();
    }
  });
}

pub fn page_opened(label: &str, address: &url::Url) {
  let Some(host) = address.host_str() else { return; };
  if let Ok(mut pages) = PAGES.lock() {
    pages.insert(label.to_string(), Page { host: host.to_ascii_lowercase(), blocked: 0 });
  }
}

pub fn page_closed(label: &str) {
  if let Ok(mut pages) = PAGES.lock() {
    pages.remove(label);
  }
}

fn page_host(label: &str) -> Option<String> {
  PAGES.lock().ok()?.get(label).map(|p| p.host.clone())
}

fn is_off_for(site: &str) -> bool {
  OFF_SITES.lock().map(|sites| sites.iter().any(|s| s == site)).unwrap_or(false)
}

// Asked for every script, picture and video a website wants to load.
pub fn should_block(label: &str, address: &str) -> bool {
  if !ON.load(Ordering::Relaxed) {
    return false;
  }
  let Ok(target) = url::Url::parse(address) else { return false; };
  let (Some(host), Some(page)) = (target.host_str().map(|h| h.to_ascii_lowercase()), page_host(label)) else {
    return false;
  };
  let site = site_of(&page);
  if site_of(&host) == site || is_off_for(&site) {
    return false;
  }
  let Some(rules) = RULES.lock().ok().and_then(|r| r.clone()) else { return false; };
  let path = target[url::Position::BeforePath..].to_ascii_lowercase();
  if !rules.blocks(&host, &path, &page) {
    return false;
  }
  if let Ok(mut pages) = PAGES.lock() {
    if let Some(p) = pages.get_mut(label) {
      p.blocked += 1;
    }
  }
  true
}

pub fn toggle_site(label: &str) -> Result<(), String> {
  let site = page_host(label).map(|h| site_of(&h)).ok_or("No website is open.")?;
  let list = {
    let mut sites = OFF_SITES.lock().map_err(|e| e.to_string())?;
    if sites.iter().any(|s| *s == site) {
      sites.retain(|s| *s != site);
    } else {
      sites.push(site);
    }
    sites.clone()
  };
  let json = serde_json::to_string(&list).map_err(|e| e.to_string())?;
  std::fs::write(shield_dir().join("off_sites.json"), json).map_err(|e| e.to_string())
}

pub fn status(label: &str) -> ShieldStatus {
  let site = page_host(label).map(|h| site_of(&h)).unwrap_or_default();
  ShieldStatus {
    on: ON.load(Ordering::Relaxed),
    site_off: is_off_for(&site),
    blocked: PAGES.lock().ok().and_then(|p| p.get(label).map(|x| x.blocked)).unwrap_or(0),
    rules: RULES.lock().ok().and_then(|r| r.as_ref().map(|x| x.count())).unwrap_or(0),
    site,
  }
}

// FIX #299: include per-site Shield exceptions in Full Backup export & restore
pub(crate) fn export_off_sites() -> Vec<String> {
  OFF_SITES.lock().map(|g| g.clone()).unwrap_or_default()
}

pub(crate) fn restore_off_sites(raw_list: Vec<String>) -> Result<(), String> {
  let mut clean: Vec<String> = Vec::new();
  for item in raw_list.into_iter().take(500) {
    let s = item.trim().to_ascii_lowercase();
    let ok = s.len() >= 3
      && s.len() <= 120
      && s.contains('.')
      && !s.starts_with('.')
      && !s.ends_with('.')
      && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    if ok && !clean.contains(&s) {
      clean.push(s);
    }
  }
  let json = serde_json::to_string(&clean).map_err(|e| e.to_string())?;
  std::fs::write(shield_dir().join("off_sites.json"), json).map_err(|e| e.to_string())?;
  if let Ok(mut g) = OFF_SITES.lock() {
    *g = clean;
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  fn rules(lines: &[&str]) -> Rules {
    let mut r = Rules::default();
    lines.iter().for_each(|l| r.add_line(l));
    r
  }

  #[test]
  fn hosts_and_paths_are_blocked() {
    let r = rules(&["||ads.example.com^$third-party", "||example.net/banner/"]);
    assert!(r.blocks("ads.example.com", "/x.js", "page.com"));
    assert!(r.blocks("cdn.ads.example.com", "/x.js", "page.com"));
    assert!(!r.blocks("example.com", "/x.js", "page.com"));
    assert!(r.blocks("example.net", "/banner/a.png", "page.com"));
    assert!(!r.blocks("example.net", "/photos/a.png", "page.com"));
  }

  #[test]
  fn exceptions_count_only_on_their_own_site() {
    let r = rules(&["||tracker.com^", "@@||tracker.com/player.js$domain=goodsite.com"]);
    assert!(!r.blocks("tracker.com", "/player.js", "www.goodsite.com"));
    assert!(r.blocks("tracker.com", "/player.js", "other.com"));
    assert!(r.blocks("tracker.com", "/other.js", "www.goodsite.com"));
  }

  #[test]
  fn rules_that_cannot_be_followed_are_left_out() {
    let r = rules(&[
      "! comment", "##.banner", "||a.com^$popup", "||b.com^$domain=x.com", "||c.com/*/ad.js", "||d.com^$redirect=noop.js",
    ]);
    assert_eq!(r.count(), 0);
    assert_eq!(site_of("www.example.com"), "example.com");
    assert_eq!(site_of("a.b.bbc.co.uk"), "bbc.co.uk");
  }
}
