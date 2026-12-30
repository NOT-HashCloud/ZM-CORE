# FIX #287: reads the CPU temperature, power and clock with LibreHardwareMonitor.
# ZM Core sends one line for each reading it wants. The answer is: temperature,power x 10,clock
$ErrorActionPreference = 'Stop'
try {
  $dir = [IO.Path]::GetDirectoryName($env:ZM_SENSOR_DLL)
  $find = [ResolveEventHandler]{
    param($who, $ask)
    $file = [IO.Path]::Combine($dir, $ask.Name.Split(',')[0] + '.dll')
    if ([IO.File]::Exists($file)) { [Reflection.Assembly]::LoadFrom($file) } else { $null }
  }
  [AppDomain]::CurrentDomain.add_AssemblyResolve($find)
  [void][Reflection.Assembly]::LoadFrom($env:ZM_SENSOR_DLL)
  $pc = New-Object LibreHardwareMonitor.Hardware.Computer
  $pc.IsCpuEnabled = $true
  $pc.Open()
} catch {
  [Console]::Out.WriteLine('ERR ' + ($_.Exception.Message -replace '\s+', ' '))
  exit 1
}
if ($env:ZM_SENSOR_TEST) {
  [Console]::Out.WriteLine('OK')
  exit 0
}
while ($null -ne [Console]::In.ReadLine()) {
  $main = 0; $hottest = 0; $watts = 0; $clock = 0
  try {
    foreach ($part in $pc.Hardware) {
      $part.Update()
      foreach ($s in $part.Sensors) {
        if ($null -eq $s.Value) { continue }
        $kind = [string]$s.SensorType
        if ($kind -eq 'Temperature') {
          if ($s.Name -match 'Tctl|Package') { $main = [Math]::Max($main, $s.Value) }
          elseif ($s.Name -notmatch 'Distance') { $hottest = [Math]::Max($hottest, $s.Value) }
        } elseif ($kind -eq 'Power') {
          if ($s.Name -match '^(CPU )?Package') { $watts = [Math]::Max($watts, $s.Value) }
        } elseif ($kind -eq 'Clock') {
          if ($s.Name -match 'Core' -and $s.Name -notmatch 'Average|Effective') { $clock = [Math]::Max($clock, $s.Value) }
        }
      }
    }
    if ($main -eq 0) { $main = $hottest }
    $answer = '{0},{1},{2}' -f [int]$main, [int]($watts * 10), [int]$clock
  } catch { $answer = '0,0,0' }
  [Console]::Out.WriteLine($answer)
  [Console]::Out.Flush()
}