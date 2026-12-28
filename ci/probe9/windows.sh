#!/bin/bash
# windows.sh BIN HOST: layouts for ooRexx's rexxapi.dll on Windows. BIN holds its DLLs and
# rxapi.exe, HOST is the probe host.
set -u
bin=$1; host=$(realpath "$2")
root=$(cygpath -u "$RUNNER_TEMP")/rxp; rm -rf "$root"; mkdir -p "$root"
sys=/c/Windows/System32:/c/Windows
dlls() { mkdir -p "$1"; cp "$bin"/*.dll "$1/"; }
stop() { powershell -NoProfile -Command "Get-Process rxapi -ErrorAction SilentlyContinue | ForEach-Object { \$_.Path; Stop-Process -Id \$_.Id -Force }" | tr '\r\n' '  '; }
run() {
  label=$1; dll=$2; path=$3; exe=${4:-$host}
  stop > /dev/null
  out=$(cd /tmp && PATH="$path" "$exe" "$(cygpath -w "$dll")" 2>&1 | tr '\r\n' '  ')
  sleep 2
  echo "ooRexx Windows | $label | answer $out | started: $(stop)"
}
dlls "$root/D1"; cp "$bin/rxapi.exe" "$root/D1/"
dlls "$root/D2"
mkdir -p "$root/P"; cp "$bin/rxapi.exe" "$root/P/"
dlls "$root/D4/lib"; mkdir -p "$root/D4/bin"; cp "$bin/rxapi.exe" "$root/D4/bin/"
mkdir -p "$root/H"; cp "$host" "$root/H/host.exe"; cp "$bin/rxapi.exe" "$root/H/"
run "rxapi.exe beside the DLL" "$root/D1/rexxapi.dll" "$sys"
run "none" "$root/D2/rexxapi.dll" "$sys"
run "PATH only" "$root/D2/rexxapi.dll" "$(cygpath -u "$root/P"):$sys"
run "beside the DLL and PATH" "$root/D1/rexxapi.dll" "$(cygpath -u "$root/P"):$sys"
run "DLL in lib, rxapi.exe in ../bin" "$root/D4/lib/rexxapi.dll" "$sys"
run "beside the host program only" "$root/D2/rexxapi.dll" "$sys" "$root/H/host.exe"
mkdir -p "$root/H2"; cp "$host" "$root/H2/host.exe"; cp "$bin/rxapi.exe" "$root/H2/"
run "beside the host program and beside the DLL" "$root/D1/rexxapi.dll" "$sys" "$root/H2/host.exe"
run "beside the host program and DLL in lib with ../bin" "$root/D4/lib/rexxapi.dll" "$sys" "$root/H2/host.exe"
run "beside the host program and PATH" "$root/D2/rexxapi.dll" "$(cygpath -u "$root/P"):$sys" "$root/H2/host.exe"
run "DLL in lib with ../bin, and PATH" "$root/D4/lib/rexxapi.dll" "$(cygpath -u "$root/P"):$sys"
