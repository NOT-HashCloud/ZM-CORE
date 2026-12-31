; ZM Core update installer. The version is read from ZM-Core.exe, so build the app first.
; Edit whats_new.txt to change the "What's new" page.
; - Ships asInvoker ZM-Core.exe (so fursonek/smooth Alt+Tab works natively when ZM Core is focused).
; - Registers zero-network ZMCore_HwBridge scheduled task (/RL HIGHEST + *S-1-5-4:(RX)) so ASUS TUF
;   fan modes and EC CPU/GPU/Fan sensors work with zero UAC prompts.
; - Preserves all %APPDATA%\ZMCore and %LOCALAPPDATA%\com.zmcore.companion user data.

#define MyAppName "ZM Core"
#define MyAppVersion GetStringFileInfo(AddBackslash(SourcePath) + "ZM-Core.exe", "ProductVersion")
#if MyAppVersion == ""
  #error ZM-Core.exe is missing or has no version. Run build_rust_app.bat first.
#endif
#define MyAppExeName "ZM-Core.exe"
#define MyFwRuleName "ZM Core Block External Inbound"
#define MyBridgeTaskName "ZMCore_HwBridge"
; FIX #287: the sensor files are only on the build PC. Without them the installer leaves the option out.
#define HasSensors FileExists(AddBackslash(SourcePath) + "sensors\LibreHardwareMonitorLib.dll")

[Setup]
AppId={{B7B5D0E4-5E1E-4C53-9A53-2D6F7C0A9E41}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion} (Update)
DefaultDirName={autopf}\ZM Core
UsePreviousAppDir=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=installer_output
OutputBaseFilename=ZM_Core_v{#MyAppVersion}_Update_Setup
InfoBeforeFile=whats_new.txt
UninstallDisplayIcon={app}\{#MyAppExeName}
SetupIconFile=src-tauri\icons\icon.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
CloseApplicationsFilter=ZM-Core.exe
RestartApplications=no
; The shortcut is in the user's own Start Menu, so ZM Core can change its icon (FIX #285)
UsedUserAreasWarning=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Update Desktop shortcut"; GroupDescription: "Additional icons:"; Flags: unchecked
#if HasSensors
Name: "sensors"; Description: "Exact CPU sensors (installs the PawnIO driver, which some anti-cheats block)"; GroupDescription: "Hardware:"; Flags: unchecked
#endif

[Files]
; FIX #264: never bundle extractable AI keys inside public-repo installers
Source: "ZM-Core.exe"; DestDir: "{app}"; Flags: ignoreversion
#if HasSensors
Source: "sensors\*"; DestDir: "{app}\sensors"; Flags: ignoreversion; Tasks: sensors
#endif

[InstallDelete]
Type: files; Name: "{app}\happy_pizza.zmv"
Type: files; Name: "{commonprograms}\{#MyAppName}.lnk"
Type: files; Name: "{commondesktop}\{#MyAppName}.lnk"; Tasks: desktopicon

[Icons]
Name: "{userprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{userdesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
#if HasSensors
Filename: "{app}\sensors\PawnIO_setup.exe"; Parameters: "-install"; StatusMsg: "Installing the sensor driver..."; Tasks: sensors; Check: SensorDriverMissing
#endif
Filename: "{win}\explorer.exe"; Parameters: """{app}\{#MyAppExeName}"""; Description: "Launch {#MyAppName} {#MyAppVersion}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Code]
function SensorDriverMissing: Boolean;
begin
  Result := not RegKeyExists(HKLM64, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  // FIX #305: stop the hardware bridge task and any sensor PowerShell worker holding LibreHardwareMonitorLib.dll
  // without killing games that were launched from ZM Core.
  Exec(ExpandConstant('{sys}\schtasks.exe'), '/End /TN "{#MyBridgeTaskName}"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM ZM-Core.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  if FileExists(ExpandConstant('{app}\sensors\LibreHardwareMonitorLib.dll')) then
  begin
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /FI "MODULES eq LibreHardwareMonitorLib.dll" /IM powershell.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;
  Sleep(1500);
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ResultCode: Integer;
  NetshPath: String;
  SchtasksPath: String;
  IcaclsPath: String;
  RegPath: String;
  ExePath: String;
  BridgeTaskFile: String;
begin
  if CurStep = ssPostInstall then
  begin
    NetshPath := ExpandConstant('{sys}\netsh.exe');
    SchtasksPath := ExpandConstant('{sys}\schtasks.exe');
    IcaclsPath := ExpandConstant('{sys}\icacls.exe');
    RegPath := ExpandConstant('{sys}\reg.exe');
    ExePath := ExpandConstant('{app}\{#MyAppExeName}');
    BridgeTaskFile := ExpandConstant('{sys}\Tasks\{#MyBridgeTaskName}');

    // 1. Inbound external LAN/WAN firewall block (preserves 127.0.0.1 loopback)
    Exec(NetshPath, 'advfirewall firewall delete rule name="{#MyFwRuleName}"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Exec(NetshPath,
      'advfirewall firewall add rule name="{#MyFwRuleName}" dir=in action=block program="' + ExePath +
      '" remoteip=0.0.0.0-126.255.255.255,128.0.0.0-255.255.255.255 enable=yes profile=any',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode);

    // 2. Register zero-network ASUS/Lenovo hardware bridge task & grant Interactive Read/Execute (*S-1-5-4:(RX))
    Exec(SchtasksPath,
      '/Create /F /TN "{#MyBridgeTaskName}" /SC ONLOGON /RL HIGHEST /TR "\"' + ExePath + '\" --hw-bridge"',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
      '-NoProfile -NonInteractive -Command "$t = Get-ScheduledTask -TaskName {#MyBridgeTaskName}; ' +
      '$t.Settings.DisallowStartIfOnBatteries = $false; $t.Settings.StopIfGoingOnBatteries = $false; ' +
      '$t.Settings.ExecutionTimeLimit = ''PT0S''; Set-ScheduledTask -InputObject $t"',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    if FileExists(BridgeTaskFile) then
    begin
      Exec(IcaclsPath, '"' + BridgeTaskFile + '" /grant *S-1-5-4:(RX)', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    end;
    Exec(SchtasksPath, '/Run /TN "{#MyBridgeTaskName}"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);

    // 3. If user previously enabled elevated autostart ("ZM Core" task), migrate it cleanly to de-elevated HKCU\...\Run
    if Exec(SchtasksPath, '/Query /TN "ZM Core"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0) then
    begin
      Exec(SchtasksPath, '/Delete /F /TN "ZM Core"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
      Exec(RegPath,
        'add "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v ZMCore /t REG_SZ /d "\"' + ExePath + '\"" /f',
        '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ResultCode: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    Exec(ExpandConstant('{sys}\schtasks.exe'), '/End /TN "{#MyBridgeTaskName}"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM ZM-Core.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    if FileExists(ExpandConstant('{app}\sensors\LibreHardwareMonitorLib.dll')) then
    begin
      Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /FI "MODULES eq LibreHardwareMonitorLib.dll" /IM powershell.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    end;
    Sleep(600);
    Exec(ExpandConstant('{sys}\netsh.exe'), 'advfirewall firewall delete rule name="{#MyFwRuleName}"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Exec(ExpandConstant('{sys}\schtasks.exe'), '/Delete /F /TN "{#MyBridgeTaskName}"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;
end;