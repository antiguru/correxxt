# windows.ps1 BIN HOST: layouts for ooRexx's rexxapi.dll on Windows, run without Git Bash. BIN
# holds the oracle's DLLs and rxapi.exe, HOST is the probe host.
param([string]$Bin, [string]$Host_)
$ErrorActionPreference = 'Continue'
$Bin = (Resolve-Path $Bin).Path; $Host_ = (Resolve-Path $Host_).Path
$root = Join-Path $env:RUNNER_TEMP 'rxq'; Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
New-Item -ItemType Directory $root | Out-Null
$sys = "C:\Windows\System32;C:\Windows"
function Dlls($dir) { New-Item -ItemType Directory -Force $dir | Out-Null; Copy-Item "$Bin\*.dll" $dir }
function Stop-Rxapi { Get-Process rxapi -ErrorAction SilentlyContinue | ForEach-Object { $_.Path; Stop-Process -Id $_.Id -Force } }
function Run($label, $dll, $path, $exe = $Host_) {
  Stop-Rxapi | Out-Null
  $out = Join-Path $root 'out.txt'; $err = Join-Path $root 'err.txt'
  # Through cmd, whose exit code is the host's, and with the output in files: the service the
  # host starts keeps the handles it inherits, and a wait for the process tree would wait for it.
  $psi = New-Object System.Diagnostics.ProcessStartInfo 'cmd.exe', "/d /c `"`"$exe`" `"$dll`" > `"$out`" 2> `"$err`"`""
  $psi.UseShellExecute = $false
  $psi.WorkingDirectory = $env:TEMP
  $psi.EnvironmentVariables['PATH'] = $path
  $p = [System.Diagnostics.Process]::Start($psi)
  if (-not $p.WaitForExit(30000)) { Write-Output "ooRexx Windows | $label | no end within 30 s"; $p.Kill(); return }
  Start-Sleep 2
  $code = $p.ExitCode; $hex = '0x{0:X8}' -f $code
  $o = (Get-Content $out -Raw) -replace "`r?`n", ' '; $e = (Get-Content $err -Raw) -replace "`r?`n", ' '
  $started = (Stop-Rxapi) -join ' '
  Write-Output "ooRexx Windows | $label | exit $code ($hex) | stdout: $o | stderr: $e | started: $started"
}
Get-ChildItem $Bin -Filter *.dll | ForEach-Object { $_.Name } | Write-Output
Dlls "$root\D1"; Copy-Item "$Bin\rxapi.exe" "$root\D1\"
Dlls "$root\D2"
New-Item -ItemType Directory "$root\P" | Out-Null; Copy-Item "$Bin\rxapi.exe" "$root\P\"
Dlls "$root\PD"; Copy-Item "$Bin\rxapi.exe" "$root\PD\"
New-Item -ItemType Directory "$root\H" | Out-Null; Copy-Item $Host_ "$root\H\host.exe"; Copy-Item "$Bin\rxapi.exe" "$root\H\"
Dlls "$root\HD"; Copy-Item $Host_ "$root\HD\host.exe"; Copy-Item "$Bin\rxapi.exe" "$root\HD\"
Run "rxapi.exe beside the DLL" "$root\D1\rexxapi.dll" $sys
Run "none" "$root\D2\rexxapi.dll" $sys
Run "PATH only, rxapi.exe alone" "$root\D2\rexxapi.dll" "$root\P;$sys"
Run "PATH only, rxapi.exe with the DLLs" "$root\D2\rexxapi.dll" "$root\PD;$sys"
Run "beside the host only, rxapi.exe alone" "$root\D2\rexxapi.dll" $sys "$root\H\host.exe"
Run "beside the host only, with the DLLs" "$root\D2\rexxapi.dll" $sys "$root\HD\host.exe"
Run "PATH with the DLL folder, rxapi.exe alone on PATH" "$root\D2\rexxapi.dll" "$root\P;$root\D2;$sys"
# The service program on its own, from each place, as the host would start it.
foreach ($d in 'P', 'PD', 'H') {
  $psi = New-Object System.Diagnostics.ProcessStartInfo "$root\$d\rxapi.exe"
  $psi.UseShellExecute = $false
  $psi.EnvironmentVariables['PATH'] = $sys
  $p = [System.Diagnostics.Process]::Start($psi)
  Start-Sleep 2
  $alive = -not $p.HasExited; $code = if ($p.HasExited) { '0x{0:X8}' -f $p.ExitCode } else { '-' }
  Stop-Rxapi | Out-Null
  Write-Output "rxapi.exe from $d alone: running after 2 s: $alive, exit $code"
}
