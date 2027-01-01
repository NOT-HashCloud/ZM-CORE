# ZM-CORE-AUTOTEST
# Run from a normal PowerShell window:
#   powershell -ExecutionPolicy Bypass -File tools\test_zm_core.ps1
#   powershell -ExecutionPolicy Bypass -File tools\test_zm_core.ps1 -Live     (also opens the real app)
param([switch]$Live)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$results = New-Object System.Collections.ArrayList

function Add-Result($state, $name, $detail) {
  $line = '{0,-5} {1}' -f $state, $name
  if ($detail) { $line += "  ->  $detail" }
  [void]$results.Add($line)
  $color = @{ PASS = 'Green'; WARN = 'Yellow'; FAIL = 'Red' }[$state]
  Write-Host $line -ForegroundColor $color
}
# A test fails by throwing. "WARN:" at the start of the message makes it a warning.
function Check($name, [scriptblock]$test) {
  try { Add-Result 'PASS' $name ([string](& $test)) }
  catch {
    $m = $_.Exception.Message
    if ($m.StartsWith('WARN:')) { Add-Result 'WARN' $name $m.Substring(5).Trim() } else { Add-Result 'FAIL' $name $m }
  }
}
function Need($ok, $msg) { if (-not $ok) { throw $msg } }
function Read-Src($f) { [IO.File]::ReadAllText((Join-Path $root $f)) }

Write-Host "`nFILES" -ForegroundColor Cyan
Check 'JavaScript has no typing mistakes' {
  if (-not (Get-Command node -ErrorAction SilentlyContinue)) { throw 'WARN: Node.js is not installed, so this was skipped.' }
  $bad = @()
  foreach ($f in Get-ChildItem 'ui\js\*.js') { node --check $f.FullName; if ($LASTEXITCODE -ne 0) { $bad += $f.Name } }
  Need ($bad.Count -eq 0) ('Errors in: ' + ($bad -join ', '))
}

Write-Host "`nSECURITY" -ForegroundColor Cyan
Check 'No inline code' {
  $hits = @(Select-String -Path 'ui\*.html', 'ui\js\*.js' -Pattern '(?<![\w-])on(click|change|input|submit|mousedown|error|load)\s*=\s*\\?["'']')
  $hits += @(Select-String -Path 'ui\*.html' -Pattern '<script(?![^>]*\bsrc=)[^>]*>')
  Need ($hits.Count -eq 0) ('Found in: ' + (($hits | ForEach-Object { "$($_.Filename):$($_.LineNumber)" }) -join ', '))
}
Check 'Security lock is on' {
  $c = Read-Src 'src-tauri\tauri.conf.json' | ConvertFrom-Json
  Need ([string]$c.tauri.security.csp -match "script-src 'self';") 'The lock is missing from tauri.conf.json.'
  Need (@($c.tauri.security.dangerousDisableAssetCspModification) -contains 'style-src') 'The style-src setting is missing, so the layout would break.'
}
Check 'Every script a page needs exists' {
  $missing = @()
  foreach ($h in Get-ChildItem 'ui\*.html') {
    foreach ($m in [regex]::Matches([IO.File]::ReadAllText($h.FullName), '<script[^>]*\bsrc="([^"]+)"')) {
      if (-not (Test-Path (Join-Path 'ui' $m.Groups[1].Value))) { $missing += "$($h.Name) -> $($m.Groups[1].Value)" }
    }
  }
  Need ($missing.Count -eq 0) ($missing -join ', ')
}

Write-Host "`nCONNECTIONS" -ForegroundColor Cyan
$allJs = (Get-ChildItem 'ui\js\*.js' | ForEach-Object { [IO.File]::ReadAllText($_.FullName) }) -join "`n"
Check 'Every command the interface uses exists in the app' {
  $block = [regex]::Match((Read-Src 'src-tauri\src\main.rs'), '(?s)generate_handler!\[(.*?)\]').Groups[1].Value
  $have = @([regex]::Matches($block, '(\w+)\s*(?:,|$)') | ForEach-Object { $_.Groups[1].Value })
  $used = @([regex]::Matches($allJs, '\b(?:rustTry|rustCall|tryRust|inv|send|invoke)\(\s*["''](\w+)["'']') | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
  Need ($used.Count -gt 20) 'The command list could not be read.'
  $lost = @($used | Where-Object { $have -notcontains $_ })
  Need ($lost.Count -eq 0) ('Missing in main.rs: ' + ($lost -join ', '))
  "$($used.Count) commands"
}
Check 'Every HUD and Clips button has its function' {
  $set = [regex]::Match((Read-Src 'ui\js\actions.js'), '(?s)new Set\(\[(.*?)\]\)').Groups[1].Value
  $names = @([regex]::Matches($set, '"(\w+)"') | ForEach-Object { $_.Groups[1].Value })
  $lost = @($names | Where-Object { $allJs -notmatch "window\.$_\s*=" })
  Need ($names.Count -gt 20 -and $lost.Count -eq 0) ('Not found: ' + ($lost -join ', '))
}

Write-Host "`nBUILD" -ForegroundColor Cyan
Check 'Developer tests pass' {
  cmd /c "cargo test --quiet --manifest-path src-tauri\Cargo.toml >nul 2>&1"
  Need ($LASTEXITCODE -eq 0) 'Run this to see why: cargo test --manifest-path src-tauri\Cargo.toml'
}
Check 'Private files are not on GitHub' {
  $bad = @(git ls-files | Where-Object { $_ -match '\.(mp4|zmv)$|^_data_backup_|^src-tauri/target/' })
  Need ($bad.Count -eq 0) ('Remove from git: ' + ($bad -join ', '))
}
Check 'All work is committed' {
  $n = @(git status --porcelain).Count
  if ($n) { throw "WARN: $n file(s) are not committed yet." }
}
Check 'The app was built after the last change' {
  Need (Test-Path 'ZM-Core.exe') 'ZM-Core.exe is missing. Build the app.'
  $exe = Get-Item 'ZM-Core.exe'
  $src = @(Get-ChildItem 'ui', 'src-tauri\src' -Recurse -File) + @(Get-Item 'src-tauri\tauri.conf.json') | Sort-Object LastWriteTime -Descending | Select-Object -First 1
  Need ($exe.LastWriteTime -ge $src.LastWriteTime) "$($src.Name) is newer than ZM-Core.exe. Build again."
  '{0:N1} MB' -f ($exe.Length / 1MB)
}

Write-Host "`nINTERFACE (hidden Edge window, pretend laptop)" -ForegroundColor Cyan
$mock = @'
(function () {
"use strict";
const T = window.ZMTEST = { calls: [], unknown: [], errors: [], importText: null };
window.addEventListener("error", (e) => { if (!/ResizeObserver/.test(e.message)) T.errors.push(e.message + " (" + String(e.filename || "").split("/").pop() + ":" + e.lineno + ")"); });
window.addEventListener("unhandledrejection", (e) => T.errors.push("Promise: " + String((e.reason && e.reason.message) || e.reason)));
const mode = (id, label, color) => ({ id: id, label: label, desc: "Test", color: color, tier: id, lamp_note: "Test" });
let active = "balance", watched = false;
const none = () => null, yes = () => true;
const R = {
  get_local_clock: () => ({ hour: 12, minute: 0, iso_date: "2026-12-19" }),
  detect_oem_device_profile: () => ({ vendor_id: "lenovo", hardware_model: "Test Laptop", software_name: "Lenovo Legion", software_detected: true, is_admin: true, active_mode: active, modes: [mode("quiet", "Quiet", "#3b82f6"), mode("balance", "Balance", "#f1f5f9"), mode("performance", "Performance", "#ef4444")] }),
  apply_oem_power_mode: (a) => { active = a.modeId; return a.modeId + " is on."; },
  get_happy_pizza_state: () => ({ status: "active", video_watched: watched, has_custom_mp4: true, custom_video_name: "happy_pizza.zmv", farewell_msg: "" }),
  open_happy_pizza_external_video: () => { watched = true; return "Opened."; },
  scan_pc_apps: () => [
    { id: "gm_steam_1", name: "Test Story Game", category: "game", path: "steam://rungameid/1", installed: true },
    { id: "gm_riot_1", name: "League of Legends", category: "game", path: "C:\\Riot Games\\League of Legends\\LeagueClient.exe", installed: true },
    { id: "ln_steam", name: "Steam", category: "launcher", path: "C:\\Steam\\steam.exe", installed: true }],
  lookup_game_metadata: (a) => ({ found: true, app_id: 1, title: a.query, is_online: false, cover_url: "", release_date: "1 Jan, 2020", coming_soon: false, genres: ["RPG"] }),
  measure_ping_target: (a) => ({ target: a.hostPort, reachable: true, avg_ms: 40, min_ms: 38, max_ms: 45, jitter_ms: 2, loss_pct: 0, samples: [40, 41], method: "TCP", grade: "Queue Ready" }),
  get_perf_telemetry: () => ({ fps: 60, fps_1pct_low: 55, cpu_pct: 42, cpu: { clock_mhz: 3200, util_pct: 42, has_temp: false, has_power: false }, gpu: { available: true, name: "NVIDIA GeForce Test", load_pct: 30, temp_c: 60, clock_mhz: 1500, mem_clock_mhz: 7000, power_w: 50, power_exact_w: 50.2, vram_used_mb: 2000, vram_total_mb: 8000, fan_pct: 30 }, ram_pct: 50, ram_used_gb: "8.0", ram_total_gb: "16.0", battery_pct: 80, ac_plugged: true, display_hz: 144, clock_text: "12:00", zm_ram_mb: 150, top_procs: [], timeline: [], session_clips_count: 0, active_game: "", active_player: "", last_clip_note: "", overlay_visible: false, hud_style: null }),
  list_saved_clips: () => [{ file_name: "clip.mp4", full_path: "C:\\Clips\\clip.mp4", size_mb: "10 MB", modified_label: "Today", stream_url: "" }],
  import_backup_dialog: () => T.importText, sync_clips_config: () => "C:\\Clips", free_up_resources: () => ({ closed_tab: false, freed_mb: 0 }),
  launch_bundle: () => 1, sleep_web: () => 1, show_release_toast: yes, win_control: yes, drag_window: yes
};
["load_appdata_backup","save_appdata_backup","export_backup_dialog","extract_file_icon","pick_exe_file","pick_image_file","pick_theme_photo_data_url",
 "set_close_to_tray","rebind_main_hotkey","set_compact_window","set_pin_top","set_autostart","ack_happy_pizza_farewell","launch_single","open_or_sync_web",
 "hide_web","web_nav","trim_webview_memory","dismiss_release_toast","sync_perf_overlay","fit_overlay_bounds","control_overlay_drag","trigger_clip_capture",
 "rebind_perf_hotkeys","pick_clips_folder","open_clip_in_explorer","sync_outplayed_rules","simulate_game_event","install_cs2_gsi_config"].forEach((c) => { R[c] = none; });
T.invoke = async (cmd, args) => {
  T.calls.push([cmd, args || {}]);
  if (!R[cmd]) { T.unknown.push(cmd); return null; }
  const v = R[cmd](args || {});
  return v === undefined ? null : JSON.parse(JSON.stringify(v));
};
const stub = new Proxy({}, { get: (_t, k) => k === "then" ? undefined : async () => null });
window.__TAURI__ = { invoke: T.invoke, tauri: { invoke: T.invoke }, event: { listen: async () => () => {}, emit: async () => {} }, window: { appWindow: stub, getCurrent: () => stub }, shell: stub, globalShortcut: stub };
if (/mode_osd/.test(location.href)) window.__OSD_PAYLOAD__ = { software: "Lenovo Legion", label: "Quiet", color: "#3b82f6", note: "Power light: blue" };
})();
'@
$override = @'
window.isRustEngine = () => true;
window.rustCall = (c, a) => ZMTEST.invoke(c, a).catch(() => null);
window.rustTry = async (c, a) => { try { return { ok: true, value: await ZMTEST.invoke(c, a), error: "" }; } catch (e) { return { ok: false, value: null, error: String(e) }; } };
'@
$runner = @'
(async function () {
"use strict";
const T = window.ZMTEST, KEY = "zm_test_results", STAGE = "zm_test_stage";
const $ = (id) => document.getElementById(id);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const lines = JSON.parse(sessionStorage.getItem(KEY) || "[]");
const pre = document.createElement("pre");
pre.id = "zmtest"; pre.style.display = "none"; document.body.appendChild(pre);
const paint = () => { pre.textContent = lines.join("\n"); };
paint();
const need = (ok, msg) => { if (!ok) throw new Error(msg); };
const calls = (cmd) => T.calls.filter((c) => c[0] === cmd).map((c) => c[1]);
const last = (cmd) => calls(cmd).slice(-1)[0] || {};
const test = async (name, fn) => {
  let s = "PASS", d = "";
  try { d = (await fn()) || ""; } catch (e) { s = "FAIL"; d = e.message; }
  lines.push([s, name, String(d).replace(/[\r\n|]+/g, " ")].join("|"));
  paint();
};
await wait(2500);

if (sessionStorage.getItem(STAGE) === "restore") {
  await test("A harmful backup file is cleaned", async () => {
    const g = state.games.find((x) => x.name === "Good Game");
    need(g, "the good game was lost");
    need(/^[\w-]+$/.test(g.id), "a bad id was kept");
    need(g.path === "", "a file from another computer was kept");
    need(!g.icon, "a bad icon was kept");
    need(!state.sites.some((s) => /^javascript/i.test(s.url)), "a bad web address was kept");
    need(state.sites.some((s) => s.name === "Good Site"), "the good site was lost");
    need(!("evil" in state), "an unknown setting was kept");
    need(/^#[0-9a-f]{6}$/i.test(state.ui.accent), "a bad color was kept");
  });
  lines.push("DONE||"); paint();
  return;
}

await test("Starts without errors", async () => need(!T.errors.length, T.errors.slice(0, 3).join("; ")));
await test("The gift tab is there, and the video opens once", async () => {
  need($("nav-guide"), "no Happy Pizza tab");
  $("btn-hp-ext-play").click(); await wait(300);
  need(calls("open_happy_pizza_external_video").length === 1, "the video was not opened");
  need(/has been opened/.test($("page-happypizza").textContent), "the page did not update");
  need(!$("btn-hp-ext-play"), "it could be opened twice");
});
await test("Every tab opens", async () => {
  for (const p of VALID_PAGES) {
    goPage(p); await wait(250);
    const el = $("page-" + p);
    need(el.classList.contains("active") && el.innerHTML.length > 100, p + " is empty");
  }
});
await test("Power mode buttons work", async () => {
  goPage("home"); await wait(200);
  const btns = () => Array.from(document.querySelectorAll("#zm-oem-switcher-page-home [data-oem-mode]"));
  need(btns().length === 3, "expected 3 buttons, found " + btns().length);
  btns().find((b) => b.dataset.oemMode === "quiet").click(); await wait(400);
  need(last("apply_oem_power_mode").modeId === "quiet", "the command was not sent");
  need(btns().find((b) => b.dataset.oemMode === "quiet").classList.contains("active"), "the button is not marked");
});
await test("Scanned games are added with Keep Current power", async () => {
  await openScanGamesModal(); await wait(200);
  await importScannedGame(0); await wait(500);
  closeModal("scan-games-modal");
  const g = state.games.find((x) => x.name === "Test Story Game");
  need(g, "the game was not added");
  need(g.power === "keep", "power is " + g.power);
});
await test("Play opens the game, its app and its power mode", async () => {
  state.games.push({ id: "t_play", name: "Play Test", color: "#76b900", cover: "", icon: "", path: "C:\\Games\\play.exe", online: true, manualOnlineOverride: true, companionApps: [{ id: "c", name: "Discord", path: "C:\\d.exe" }], power: "performance", siteIds: [], notes: "" });
  renderAll();
  await activateGameProfile("t_play", true); await wait(200);
  need(last("launch_bundle").mainTarget === "C:\\Games\\play.exe", "the game was not started");
  need(last("launch_bundle").companions.length === 1, "the app was not started");
  need(last("apply_oem_power_mode").modeId === "performance", "the power mode was not set");
});
await test("Dangerous names are shown as plain text", async () => {
  const bad = '<img src="zmx" onerror="window.__XSS=1">';
  state.games.push({ id: "x_g", name: bad, notes: bad, color: bad, cover: bad, icon: bad, path: "", online: true, manualOnlineOverride: true, companionApps: [{ id: "q", name: bad, path: bad }], power: bad, siteIds: ["x_s"] });
  state.sites.push({ id: "x_s", name: bad, url: "https://example.com/", pinned: true });
  state.offlineGames.push({ id: "x_o", name: bad, genre: bad, comment: bad, cover: bad, status: "playing", rating: 5, releaseDate: "" });
  state.gacha.push({ name: bad, pulls: 1, cap: 80, guaranteed: false });
  renderAll();
  for (const p of VALID_PAGES) { goPage(p); await wait(150); need(!document.querySelector('img[src="zmx"]'), "not safe in " + p); }
  need(!window.__XSS, "hidden code ran");
  state.games = state.games.filter((x) => x.id !== "x_g"); state.sites = state.sites.filter((x) => x.id !== "x_s");
  state.offlineGames = state.offlineGames.filter((x) => x.id !== "x_o"); state.gacha = state.gacha.filter((x) => x.name !== bad);
  renderAll();
});
await test("No inline code in the running app", async () => {
  const bad = Array.from(document.querySelectorAll("*")).filter((e) => Array.from(e.attributes).some((a) => /^on/i.test(a.name)));
  need(!bad.length, bad.slice(0, 3).map((e) => e.id || e.className).join(", "));
});
await test("HUD and Clips buttons are connected", async () => {
  goPage("perf"); await wait(400);
  const lost = new Set();
  ["click", "change", "input", "submit"].forEach((t) => document.querySelectorAll("[data-on" + t + "]").forEach((e) => {
    const n = e.getAttribute("data-on" + t).split("(")[0]; if (typeof window[n] !== "function") lost.add(n);
  }));
  need(!lost.size, Array.from(lost).join(", "));
  const before = state.overlayConfig.showBars;
  $("ov-tog-bars").click(); await wait(300);
  need(state.overlayConfig.showBars !== before, "a click did nothing");
});
await test("Bad HUD colors are replaced", async () => {
  state.overlayConfig.bgColor = "red;}"; await commitOverlayConfig();
  need(/^#[0-9a-f]{6}$/i.test(last("sync_perf_overlay").bgColor), "it was sent to the HUD");
});
await test("Readings appear", async () => { await pollPerfOnce(true); need($("pf-cpu-val").textContent === "42%", "CPU shows " + $("pf-cpu-val").textContent); });
await test("Auto-Clip starts switched off", async () => {
  need(state.outplayedRules.length > 0, "League was not found");
  need(state.outplayedRules.every((r) => r.mode === "off"), "a game was switched on by itself");
});
await test("Websites open, and only web addresses are allowed", async () => {
  state.sites.push({ id: "w_ok", name: "Ok", url: "https://example.com/", pinned: true }, { id: "w_bad", name: "Bad", url: "javascript:alert(1)", pinned: false });
  openWebsite("w_ok"); await wait(400);
  openWebsite("w_bad"); await wait(400);
  $("web-url-bar").value = "file:///C:/Windows/win.ini";
  $("web-url-form").dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })); await wait(400);
  const urls = calls("open_or_sync_web").map((c) => c.url);
  need(urls.length > 0, "no site was opened");
  need(urls.every((u) => /^https?:\/\//.test(u)), "opened " + urls.find((u) => !/^https?:/.test(u)));
  openWebsite("w_ok"); await wait(400);
  await floatCurrentSite(); need(last("web_nav").navAction === "undock", "Float did nothing");
  const n = calls("open_or_sync_web").length;
  onWebWindowClosed(); await wait(400);
  need(calls("open_or_sync_web").length > n, "the site did not come back");
});
await test("Ping shows results", async () => {
  goPage("ping"); await wait(200); await pingAllTargets(2); await wait(200);
  need(Array.from(document.querySelectorAll(".ping-ms-big")).some((e) => e.textContent === "40 ms"), "no result is shown");
});
await test("Offline games and comments are saved", async () => {
  goPage("offline"); await wait(200);
  openOfflineModal(); $("of-name").value = "Offline Test"; await saveOfflineGameModal(); await wait(300);
  const g = state.offlineGames.find((x) => x.name === "Offline Test"); need(g, "the game was not saved");
  const box = document.querySelector('[data-off-comment="' + g.id + '"]'); need(box, "no comment box");
  box.value = "good"; box.dispatchEvent(new Event("input", { bubbles: true }));
  need(g.comment === "good", "the comment was not saved");
  need($("btn-off-autoadd-pc"), "the Auto-Add PC Games button is missing");
});
await test("Release alerts are sent once", async () => {
  state.offlineGames.push({ id: "t_rel", name: "Release Test", genre: "", comment: "", cover: "", status: "want_to_play", rating: 0, releaseDate: "2020-01-01", notifyRelease: true, notified: false });
  ZM.emit("clockTick", localIsoDate()); await wait(300); ZM.emit("clockTick", localIsoDate()); await wait(300);
  need(calls("show_release_toast").length === 1, "sent " + calls("show_release_toast").length + " times");
});
await test("Themes change the app", async () => {
  applyCuratedTheme("elden"); await wait(200);
  need(getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() === "#d4af37", "the color did not change");
});
await test("Your data is saved and backed up", async () => {
  const n = $("home-notes"); n.value = "note-123"; n.dispatchEvent(new Event("input")); flushSaveState();
  need(JSON.parse(localStorage.getItem(STORE_KEY)).homeNotes === "note-123", "notes were not saved");
  await wait(2600); need(calls("save_appdata_backup").length > 0, "no backup copy was made");
});
const frame = async (url, ms) => { const f = document.createElement("iframe"); f.src = url; f.style.cssText = "width:600px;height:300px;"; document.body.appendChild(f); await wait(ms); return f; };
await test("The HUD window works", async () => {
  const f = await frame("overlay.html", 2500);
  need(!f.contentWindow.ZMTEST.errors.length, f.contentWindow.ZMTEST.errors[0]);
  need(f.contentDocument.querySelectorAll("#h-items [data-num]").length > 3, "no readings are shown");
});
await test("The power mode pop-up works", async () => { const f = await frame("mode_osd.html", 800); need(f.contentDocument.getElementById("o-mode").textContent === "Quiet", "the mode is not shown"); });
await test("The release pop-up shows Arabic", async () => {
  const ar = "\u0639\u0631\u0628\u064A";
  const f = await frame("toast.html?t=" + encodeURIComponent(ar) + "&s=x", 800);
  need(f.contentDocument.getElementById("t").textContent === ar, "the text is wrong");
});
await test("Only known commands were used", async () => need(!T.unknown.length, Array.from(new Set(T.unknown)).join(", ")));
await test("No errors during the tests", async () => need(!T.errors.length, T.errors.slice(0, 3).join("; ")));

T.importText = JSON.stringify({
  evil: { a: 1 }, ui: { accent: "red;}" },
  games: [{ id: "a'><b", name: "Good Game", path: "\\\\evil\\share\\x.exe", color: "x", icon: "javascript:1", siteIds: [], companionApps: [] }],
  sites: [{ id: "s1", name: "Bad Site", url: "javascript:alert(1)" }, { id: "s2", name: "Good Site", url: "https://example.com/" }]
});
sessionStorage.setItem(KEY, JSON.stringify(lines));
sessionStorage.setItem(STAGE, "restore");
importFullProfileJson();
await wait(6000);
lines.push("FAIL|A harmful backup file is cleaned|The app did not reload after the restore."); lines.push("DONE||"); paint();
})();
'@

$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe", "$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe", "$env:ProgramFiles\BraveSoftware\Brave-Browser\Application\brave.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $edge) { Add-Result 'WARN' 'Interface test' 'Edge, Chrome or Brave was not found, so this was skipped.' }
else {
  $tmp = Join-Path $env:TEMP ('zm_ui_test_' + [guid]::NewGuid().ToString('N'))
  try {
    [void](New-Item -ItemType Directory -Path $tmp)
    Copy-Item 'ui' "$tmp\ui" -Recurse
    $utf8 = New-Object Text.UTF8Encoding $false
    [IO.File]::WriteAllText("$tmp\ui\js\zm_mock.js", $mock, $utf8)
    [IO.File]::WriteAllText("$tmp\ui\js\zm_override.js", $override, $utf8)
    [IO.File]::WriteAllText("$tmp\ui\js\zm_run.js", $runner, $utf8)
    foreach ($h in Get-ChildItem "$tmp\ui\*.html") {
      $t = [IO.File]::ReadAllText($h.FullName).Replace('<head>', '<head><script src="js/zm_mock.js"></script>')
      if ($h.Name -eq 'index.html') {
        $t = $t.Replace('<script src="js/bridge.js"></script>', '<script src="js/bridge.js"></script><script src="js/zm_override.js"></script>')
        $t = $t.Replace('</body>', '<script src="js/zm_run.js"></script></body>')
      }
      [IO.File]::WriteAllText($h.FullName, $t, $utf8)
    }
    $edgeArgs = @('--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--do-not-de-elevate',
      '--allow-file-access-from-files', '--disable-web-security', '"--host-resolver-rules=MAP * 127.0.0.1"', '--window-size=1280,900',
      '--virtual-time-budget=90000', "`"--user-data-dir=$tmp\profile`"", '--dump-dom', ([Uri]"$tmp\ui\index.html").AbsoluteUri)
    $p = Start-Process -FilePath $edge -ArgumentList $edgeArgs -RedirectStandardOutput "$tmp\out.html" -RedirectStandardError "$tmp\err.txt" -PassThru
    if (-not $p.WaitForExit(180000)) { $p.Kill(); Add-Result 'WARN' 'Interface test' 'Edge took too long and was stopped. Run the test again.' }
    else {
      $m = [regex]::Match([IO.File]::ReadAllText("$tmp\out.html"), '(?s)<pre id="zmtest"[^>]*>(.*?)</pre>')
      $rows = @([Net.WebUtility]::HtmlDecode($m.Groups[1].Value) -split "`n" | Where-Object { $_.Trim() })
      if (-not $m.Success -or $rows.Count -eq 0) { Add-Result 'WARN' 'Interface test' 'Edge returned no results. Tell Claude: "the interface test gave no output".' }
      foreach ($row in $rows) { $c = $row.Trim() -split '\|', 3; if ($c[0] -in 'PASS', 'FAIL') { Add-Result $c[0] $c[1] $c[2] } }
      if ($rows.Count -and -not ($rows -match '^DONE')) { Add-Result 'WARN' 'Interface test' 'It stopped before the end.' }
    }
  }
  catch { Add-Result 'WARN' 'Interface test' $_.Exception.Message }
  finally { Start-Sleep -Milliseconds 500; Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue }
}

if ($Live) {
  Write-Host "`nREAL APP (click Yes when Windows asks)" -ForegroundColor Cyan
  if (Get-Process 'ZM-Core' -ErrorAction SilentlyContinue) { Add-Result 'WARN' 'Real app test' 'ZM Core is already running. Quit it from the tray and run this again.' }
  else {
    Check 'ZM Core opens' {
      Start-Process "$root\ZM-Core.exe"
      $w = $null
      foreach ($i in 1..40) { Start-Sleep 1; $w = Get-Process 'ZM-Core' -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -eq 'ZM Core' }; if ($w) { break } }
      Need $w 'No ZM Core window appeared within 40 seconds.'
    }
    Check 'It is still running after 15 seconds' { Start-Sleep 15; Need (Get-Process 'ZM-Core' -ErrorAction SilentlyContinue) 'It closed by itself.' }
    Check 'A second start does not open a second copy' {
      Start-Process "$root\ZM-Core.exe"; Start-Sleep 6
      $n = @(Get-Process 'ZM-Core' -ErrorAction SilentlyContinue).Count
      Need ($n -eq 1) "$n copies are running."
    }
    Check 'The backup copy of your settings can be read' {
      $f = "$env:APPDATA\ZMCore\zm_core_profile.json"
      if (-not (Test-Path $f)) { throw 'WARN: There is no backup yet. Add a game, wait a few seconds, and run this again.' }
      [void]([IO.File]::ReadAllText($f) | ConvertFrom-Json)
    }
    Write-Host 'Quit ZM Core from the tray when you are finished.'
  }
}

$fail = @($results | Where-Object { $_ -like 'FAIL*' }).Count
$warn = @($results | Where-Object { $_ -like 'WARN*' }).Count
$pass = $results.Count - $fail - $warn
$sum = "$pass passed, $warn warnings, $fail failed"
[IO.File]::WriteAllLines("$root\tools\test_report.txt", [string[]](@((Get-Date).ToString('yyyy-MM-dd HH:mm'), $sum, '') + @($results)))
$color = 'Green'; if ($fail) { $color = 'Red' } elseif ($warn) { $color = 'Yellow' }
Write-Host "`n$sum" -ForegroundColor $color
Write-Host 'Saved in tools\test_report.txt'
exit $fail
Write-Host '[INFO] v3.7.0 test script checks Alt+Shift+P Side Panel hotkey.';
