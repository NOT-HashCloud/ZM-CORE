// ZM Core v3.5.3 -- web_engine.rs
// Talks to the browser engine (WebView2) for the things Tauri has no function for:
//   FIX #256: puts a hidden website to sleep, and wakes it without a reload.
//   FIX #257: stops ads before they are loaded. adshield.rs decides what counts as an ad.

use crate::adshield;
use crate::win_utils::wide_null;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;
use webview2_com::Microsoft::Web::WebView2::Win32::{
  ICoreWebView2Controller, ICoreWebView2_3, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
  COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
};
use webview2_com::{
  take_pwstr, NewWindowRequestedEventHandler, TrySuspendCompletedHandler,
  WebResourceRequestedEventHandler,
};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::Com::IStream;
use windows::Win32::System::WinRT::EventRegistrationToken;

const SLEEP_AFTER: Duration = Duration::from_secs(60);

// FIX #302: track hide/wake tickets per website window label instead of one shared global flag.
static TICKETS: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

fn next_ticket(label: &str) -> u64 {
  let mut map = match TICKETS.lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  let entry = map.entry(label.to_string()).or_insert(0);
  *entry = entry.wrapping_add(1);
  *entry
}

fn ticket_matches(label: &str, expected: u64) -> bool {
  let map = match TICKETS.lock() {
    Ok(g) => g,
    Err(p) => p.into_inner(),
  };
  map.get(label).copied() == Some(expected)
}

pub fn clear_ticket(label: &str) {
  if let Ok(mut map) = TICKETS.lock() {
    map.remove(label);
  }
}

// Tries once a minute while the website stays hidden. The engine refuses while sound is playing.
pub fn sleep_when_hidden(window: &tauri::Window) {
  let label = window.label().to_string();
  let ticket = next_ticket(&label);
  let window = window.clone();
  std::thread::spawn(move || loop {
    std::thread::sleep(SLEEP_AFTER);
    if !ticket_matches(&label, ticket) || window.is_visible().unwrap_or(true) {
      return;
    }
    let check_label = label.clone();
    let check_win = window.clone();
    let asked = window.with_webview(move |view| {
      if ticket_matches(&check_label, ticket) && !check_win.is_visible().unwrap_or(true) {
        let _ = suspend(&view.controller());
      }
    });
    if asked.is_err() {
      return;
    }
  });
}

fn suspend(controller: &ICoreWebView2Controller) -> windows::core::Result<()> {
  unsafe {
    let core: ICoreWebView2_3 = controller.CoreWebView2()?.cast()?;
    let mut asleep = BOOL::default();
    core.IsSuspended(&mut asleep)?;
    if asleep.as_bool() {
      return Ok(());
    }
    // The engine only sleeps when it knows that nobody can see the page.
    controller.SetIsVisible(false)?;
    core.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))))
  }
}

fn resume_controller(controller: &ICoreWebView2Controller) -> windows::core::Result<()> {
  unsafe {
    if let Ok(core) = controller.CoreWebView2() {
      if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
        let _ = core3.Resume();
      }
    }
    controller.SetIsVisible(true)
  }
}

// FIX #302: cancels any pending sleep timer, calls ICoreWebView2_3::Resume(), and restores controller visibility.
pub fn wake(window: &tauri::Window) {
  next_ticket(window.label());
  let _ = window.with_webview(|view| {
    let _ = resume_controller(&view.controller());
  });
}

// FIX #301: locks WebView2 host messaging and host objects before opening the first external address,
// so untrusted pages in wv_site_* cannot send IPC messages to Tauri commands or built-in modules.
pub fn attach_shield_and_open(window: &tauri::Window, initial_url: String) {
  let label = window.label().to_string();
  let _ = window.with_webview(move |view| {
    let ctrl = view.controller();
    let _ = watch_requests(&ctrl, label);
    unsafe {
      if let Ok(core) = ctrl.CoreWebView2() {
        let addr = wide_null(&initial_url);
        let _ = core.Navigate(PCWSTR::from_raw(addr.as_ptr()));
      }
    }
  });
}

// FIX #318: block internal Edge/Chromium pages (chrome-search://local-ntp/local-ntp.html, edge://,
// chrome://, about:, javascript:, file:) and non-user-initiated popups while allowing user-clicked https:// OAuth popups.
pub fn should_block_new_window_uri(raw_uri: &str, user_initiated: bool) -> bool {
  if !user_initiated {
    return true;
  }
  let trimmed = raw_uri.trim();
  if trimmed.is_empty() {
    return true;
  }
  match url::Url::parse(trimmed) {
    Ok(parsed) => {
      let scheme_ok = matches!(parsed.scheme(), "http" | "https");
      let host_ok = parsed.host_str().map(|h| !h.is_empty()).unwrap_or(false);
      !(scheme_ok && host_ok)
    }
    Err(_) => true,
  }
}

// Only scripts, pictures and videos are watched. Page data such as logins and forms is never touched.
fn watch_requests(
  controller: &ICoreWebView2Controller,
  label: String,
) -> windows::core::Result<()> {
  unsafe {
    let core = controller.CoreWebView2()?;
    if let Ok(settings) = core.Settings() {
      let _ = settings.SetIsWebMessageEnabled(false);
      let _ = settings.SetAreHostObjectsAllowed(false);
    }
    let mut nw_token = EventRegistrationToken::default();
    let _ = core.add_NewWindowRequested(
      &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
          let mut uri_pw = PWSTR::null();
          args.Uri(&mut uri_pw)?;
          let uri = take_pwstr(uri_pw);
          let mut user_init = BOOL::default();
          let _ = args.IsUserInitiated(&mut user_init);
          if should_block_new_window_uri(&uri, user_init.as_bool()) {
            args.SetHandled(true)?;
          }
        }
        Ok(())
      })),
      &mut nw_token,
    );
    let engine = core.cast::<ICoreWebView2_3>()?.Environment()?;
    let every_address = wide_null("*");
    for kind in [
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
      COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA,
    ] {
      core.AddWebResourceRequestedFilter(PCWSTR::from_raw(every_address.as_ptr()), kind)?;
    }
    let mut token = EventRegistrationToken::default();
    core.add_WebResourceRequested(
      &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
          let mut address = PWSTR::null();
          args.Request()?.Uri(&mut address)?;
          if adshield::should_block(&label, &take_pwstr(address)) {
            let (reason, headers) = (wide_null("Blocked"), wide_null(""));
            let answer = engine.CreateWebResourceResponse(
              None::<&IStream>,
              403,
              PCWSTR::from_raw(reason.as_ptr()),
              PCWSTR::from_raw(headers.as_ptr()),
            )?;
            args.SetResponse(&answer)?;
          }
        }
        Ok(())
      })),
      &mut token,
    )
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn each_website_window_has_its_own_sleep_ticket() {
    let t1 = next_ticket("wv_site_test_1");
    let t2 = next_ticket("wv_site_test_2");
    assert!(ticket_matches("wv_site_test_1", t1));
    assert!(ticket_matches("wv_site_test_2", t2));
    let t1_wake = next_ticket("wv_site_test_1");
    assert!(!ticket_matches("wv_site_test_1", t1));
    assert!(ticket_matches("wv_site_test_1", t1_wake));
    assert!(ticket_matches("wv_site_test_2", t2));
    clear_ticket("wv_site_test_1");
    clear_ticket("wv_site_test_2");
    assert!(!ticket_matches("wv_site_test_1", t1_wake));
  }

  #[test]
  fn browser_ntp_and_unprompted_popups_are_blocked() {
    assert!(should_block_new_window_uri("chrome-search://local-ntp/local-ntp.html", true));
    assert!(should_block_new_window_uri("edge://newtab", true));
    assert!(should_block_new_window_uri("chrome://settings", true));
    assert!(should_block_new_window_uri("about:blank", true));
    assert!(should_block_new_window_uri("javascript:alert(1)", true));
    assert!(should_block_new_window_uri("", true));
    assert!(should_block_new_window_uri("https://ads.example.com/popup", false));
    assert!(!should_block_new_window_uri("https://accounts.google.com/o/oauth2/v2/auth", true));
  }
}