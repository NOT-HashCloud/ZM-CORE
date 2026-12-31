// ZM Core v3.5.3 -- web_engine.rs
// Talks to the browser engine (WebView2) for the things Tauri has no function for:
//   FIX #256: puts a hidden website to sleep, and wakes it without a reload.
//   FIX #257: stops ads before they are loaded. adshield.rs decides what counts as an ad.

use crate::adshield;
use crate::win_utils::wide_null;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use webview2_com::Microsoft::Web::WebView2::Win32::{
  ICoreWebView2Controller, ICoreWebView2_3, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
  COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
};
use webview2_com::{take_pwstr, TrySuspendCompletedHandler, WebResourceRequestedEventHandler};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::Com::IStream;
use windows::Win32::System::WinRT::EventRegistrationToken;

const SLEEP_AFTER: Duration = Duration::from_secs(60);

// Every hide and every show gets a new number, so an old timer notices that it is out of date.
static TICKET: AtomicU64 = AtomicU64::new(0);
static MAY_BE_ASLEEP: AtomicBool = AtomicBool::new(false);

// Tries once a minute while the website stays hidden. The engine refuses while sound is playing.
pub fn sleep_when_hidden(window: &tauri::Window) {
  let ticket = TICKET.fetch_add(1, Ordering::SeqCst) + 1;
  let window = window.clone();
  std::thread::spawn(move || loop {
    std::thread::sleep(SLEEP_AFTER);
    if TICKET.load(Ordering::SeqCst) != ticket || window.is_visible().unwrap_or(true) {
      return;
    }
    let asked = window.with_webview(move |view| {
      if TICKET.load(Ordering::SeqCst) == ticket {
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
    MAY_BE_ASLEEP.store(true, Ordering::SeqCst);
    controller.SetIsVisible(false)?;
    core.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))))
  }
}

// Making the page visible again also wakes it.
pub fn wake(window: &tauri::Window) {
  TICKET.fetch_add(1, Ordering::SeqCst);
  if MAY_BE_ASLEEP.swap(false, Ordering::SeqCst) {
    let _ = window.with_webview(|view| {
      let _ = unsafe { view.controller().SetIsVisible(true) };
    });
  }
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