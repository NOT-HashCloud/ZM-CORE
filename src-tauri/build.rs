// ZM Core v3.3 -- build.rs
// FIX #231/#232: embed Tauri's standard asInvoker manifest (with Common-Controls v6) instead of
// requireAdministrator. Running the UI/WebView/Network process at Medium Integrity lets fursonek/smooth
// Alt+Tab work natively when ZM Core is focused and keeps all browser/network code out of Admin space,
// while elevated OEM fan/EC access runs in the windowless, zero-network `--hw-bridge` helper.
fn main() {
  tauri_build::build();
}