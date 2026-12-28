#!/bin/bash
# unix.sh ENGINE LIBDIR RXAPI DLL: layouts for one engine's API library on macOS. LIBDIR holds the
# engine's libraries, RXAPI is its service program, DLL the API library's file name.
set -u
engine=$1; libdir=$2; rxapi=$3; dll=$4
root=$(mktemp -d); log=$root/started.log
wrap() { mkdir -p "$(dirname "$1")"; printf '#!/bin/sh\necho "$0" >> %s\nexec %s "$@"\n' "$log" "$rxapi" > "$1"; chmod +x "$1"; }
layout() { rm -rf "$root/$1"; mkdir -p "$root/$1/lib"; cp -a "$libdir"/lib*.dylib "$root/$1/lib/"; }
run() {
  label=$1; lib=$2; path=$3
  : > "$log"
  before=$(pgrep -x rxapi | sort)
  out=$(cd /tmp && env -i HOME="$HOME" PATH="$path" "$root/host" "$lib" 2>&1)
  sleep 1
  for pid in $(pgrep -x rxapi | sort); do echo "$before" | grep -qx "$pid" || kill "$pid"; done
  echo "$engine | $label | answer $out | started: $(tr '\n' ' ' < "$log")"
}
cc -o "$root/host" ci/probe9/host.c
layout A; wrap "$root/A/bin/rxapi"; run "bin beside lib" "$root/A/lib/$dll" /usr/bin:/bin
layout B; wrap "$root/B/lib/rxapi"; run "beside the library" "$root/B/lib/$dll" /usr/bin:/bin
layout C; run "none" "$root/C/lib/$dll" /usr/bin:/bin
wrap "$root/P/rxapi"; run "PATH only" "$root/C/lib/$dll" "$root/P:/usr/bin:/bin"
run "bin beside lib and PATH" "$root/A/lib/$dll" "$root/P:/usr/bin:/bin"
mkdir -p "$root/E/lib"; ln -s "$root/A/lib/$dll" "$root/E/lib/$dll"; run "library file a link into A" "$root/E/lib/$dll" /usr/bin:/bin
cp "$root/host" "$root/G-host"; wrap "$root/rxapi-beside-host-dir/rxapi"
mkdir -p "$root/hd"; cp "$root/host" "$root/hd/host"; wrap "$root/hd/rxapi"
: > "$log"; out=$(cd /tmp && env -i HOME="$HOME" PATH=/usr/bin:/bin "$root/hd/host" "$root/C/lib/$dll" 2>&1); sleep 1
for pid in $(pgrep -x rxapi); do kill "$pid"; done
echo "$engine | beside the host program only | answer $out | started: $(tr '\n' ' ' < "$log")"
