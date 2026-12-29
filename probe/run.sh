#!/bin/bash
# Runs the host of drop.c against one build: run.sh LABEL TARGET_DEBUG_DIR.
# Cases: a host started as root that stays root; one that drops to nobody;
# a set-user-id root host run by nobody that sets its real ids to root; and
# one that keeps them. The last two get PATH and REXX_API_DIR of nobody's
# choosing, with an rxapi that only records who ran it.
set -u
label=$1; debug=$2
R=/private/tmp/c4zq-$label
nob=$(id -u nobody); nobg=$(id -g nobody)

sudo -n rm -rf "$R"
mkdir -p "$R/lib" "$R/real" "$R/evil" "$R/api-root"
cp "$debug/librexx.dylib" "$R/lib/"
cp "$debug/rxapi" "$R/real/"
cc -o "$R/drop" "$(dirname "$0")/drop.c"
printf '#!/bin/sh\nid > %s/evil/ran\n' "$R" > "$R/evil/rxapi"
chmod 755 "$R/evil/rxapi"
chmod -R a+rX "$R"
chmod 777 "$R/evil"
chmod 700 "$R/api-root"
sudo -n chown root:wheel "$R/api-root"
sudo -n mkdir -m 700 "$R/api-nobody"
sudo -n chown "$nob:$nobg" "$R/api-nobody"
sudo -n cp "$R/drop" "$R/raised"
sudo -n chown root:wheel "$R/raised"
sudo -n chmod 4755 "$R/raised"
echo "== $label: started as root, stays root"
sudo -n env -i PATH="$R/real:/usr/bin:/bin" REXX_API_DIR="$R/api-root" \
  perl -e 'alarm 60; exec @ARGV' "$R/drop" "$R/lib/librexx.dylib" stay 0
echo "== $label: started as root, drops to nobody ($nob)"
sudo -n env -i PATH="$R/real:/usr/bin:/bin" REXX_API_DIR="$R/api-nobody" \
  perl -e 'alarm 60; exec @ARGV' "$R/drop" "$R/lib/librexx.dylib" drop "$nob"
echo "== $label: set-user-id root, run by nobody, sets its real ids to root"
sudo -n -u nobody env -i PATH="$R/evil:/usr/bin:/bin" REXX_API_DIR="$R/evil/api" \
  perl -e 'alarm 60; exec @ARGV' "$R/raised" "$R/lib/librexx.dylib" raise 0
echo "evil rxapi ran as: $(cat "$R/evil/ran" 2>/dev/null || echo nobody, it did not run)"
sudo -n rm -f "$R/evil/ran"; sudo -n rm -rf "$R/evil/api"
echo "== $label: set-user-id root, run by nobody, keeps its ids"
sudo -n -u nobody env -i PATH="$R/evil:/usr/bin:/bin" REXX_API_DIR="$R/evil/api" \
  perl -e 'alarm 60; exec @ARGV' "$R/raised" "$R/lib/librexx.dylib" keep 0
echo "evil rxapi ran as: $(cat "$R/evil/ran" 2>/dev/null || echo nobody, it did not run)"
sudo -n env REXX_API_DIR="$R/api-root" "$R/real/rxapi" --stop >/dev/null 2>&1
sudo -n -u nobody env REXX_API_DIR="$R/api-nobody" "$R/real/rxapi" --stop >/dev/null 2>&1
true
