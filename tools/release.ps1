# Builds ZM Core, compiles the update installer and pushes the code. Pause Kaspersky first.
$root = Split-Path $PSScriptRoot
Set-Location $root
$ver = [regex]::Match([IO.File]::ReadAllText("$root\src-tauri\Cargo.toml"), '(?m)^version = "([\d.]+)"').Groups[1].Value
Write-Host "Building ZM Core $ver" -ForegroundColor Cyan
$start = Get-Date
& "$root\build_rust_app.bat"
$exe = Get-Item "$root\ZM-Core.exe"
if ($exe.LastWriteTime -lt $start -or $exe.VersionInfo.ProductVersion -notlike "$ver*") { Write-Host 'STOPPED: the build failed. See the error above.' -ForegroundColor Red; exit 1 }
$places = @("$env:LOCALAPPDATA\Programs", "${env:ProgramFiles(x86)}", $env:ProgramFiles, 'C:\', 'D:\') | Where-Object { Test-Path $_ }
$iscc = Get-ChildItem $places -Filter ISCC.exe -Recurse -Depth 2 -File -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $iscc) { Write-Host 'STOPPED: Inno Setup was not found.' -ForegroundColor Red; exit 1 }
& $iscc.FullName "$root\setup_zm_core_update.iss"
if ($LASTEXITCODE -ne 0) { Write-Host 'STOPPED: the installer did not compile.' -ForegroundColor Red; exit 1 }
git push -q
if ($LASTEXITCODE -eq 0) { Write-Host 'Pushed.' -ForegroundColor Green } else { Write-Host 'The push failed. Run git push.' -ForegroundColor Yellow }
$out = Get-Item "$root\installer_output\ZM_Core_v${ver}_Update_Setup.exe" -ErrorAction SilentlyContinue
if ($out) { Write-Host "DONE: $($out.FullName)" -ForegroundColor Green; explorer.exe "/select,$($out.FullName)" }