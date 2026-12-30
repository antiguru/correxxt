#!/bin/bash
# Probe for #2428 on a macOS runner: run.sh TARGET_DEBUG_DIR. Each case runs drop.c, which loads
# librexx and registers a function, and prints what the registration answers. The installation is
# $R/lib and $R/bin; every environment names an rxapi on PATH, a REXX_API_DIR, an XDG_RUNTIME_DIR
# and a TMPDIR of the caller's, whose rxapi only records who ran it.
set -u
debug=$1
R=/private/tmp/c4zq-probe
nob=4294967294
case_() { echo "== $1"; }
clean() { sudo -n rm -rf "/tmp/correxxt-$nob" /tmp/correxxt-0 "$R/evil/ran" "$R/evil/api" "$R/evil/xdg" "$R/evil/tmp"; }
stop() { for p in $(pgrep -x rxapi); do sudo -n kill "$p" 2>/dev/null; done; sleep 0.5; }
evilenv=(PATH="$R/evil:/usr/bin:/bin" REXX_API_DIR="$R/evil/api" XDG_RUNTIME_DIR="$R/evil/xdg" TMPDIR="$R/evil/tmp")
report() {
  echo "caller's rxapi ran as: $(cat "$R/evil/ran" 2>/dev/null || echo nobody, it did not run)"
  for d in "/tmp/correxxt-$nob" /tmp/correxxt-0 "$R/evil/api" "$R/evil/xdg/correxxt" "$R/evil/tmp/correxxt-$nob" "$R/evil/tmp/correxxt-0"; do
    [ -e "$d" ] && echo "made: $(ls -ld "$d")"
  done
  echo "rxapi running: $(ps -axo uid=,command= | grep '[r]xapi' | tr '\n' ';')"
}

sudo -n rm -rf "$R"; mkdir -p "$R/lib" "$R/bin" "$R/evil"
cp "$debug/librexx.dylib" "$R/lib/"; cp "$debug/rxapi" "$R/bin/"
cc -o "$R/drop" "$(dirname "$0")/drop.c"
printf '#!/bin/sh\nid > %s/evil/ran\n' "$R" > "$R/evil/rxapi"; chmod 755 "$R/evil/rxapi"
chmod -R a+rX "$R"; chmod 777 "$R/evil"
sudo -n cp "$R/drop" "$R/raised"; sudo -n chown root:wheel "$R/raised"; sudo -n chmod 4755 "$R/raised"

echo "cwd: $(pwd) $(ls -ld "$(pwd)" | cut -c1-10); home: $(ls -ld "$HOME" | cut -c1-10)"
clean; stop
case_ "root host drops to nobody, run from /: served in the fixed directory, from the installation"
(cd / && sudo -n env -i "${evilenv[@]}" perl -e 'alarm 60; exec @ARGV' "$R/drop" "$R/lib/librexx.dylib" drop "$nob")
report; stop

clean; stop
case_ "root host drops to nobody, run from a directory nobody may not enter"
sudo -n env -i "${evilenv[@]}" perl -e 'alarm 60; exec @ARGV' "$R/drop" "$R/lib/librexx.dylib" drop "$nob"
report; stop

echo "-- the installation's rxapi run by hand as nobody, as the host starts it"
sudo -n -u nobody env -i REXX_API_DIR="/tmp/correxxt-$nob" REXX_API_DETACH=1 perl -e 'alarm 20; exec @ARGV' "$R/bin/rxapi"; echo "detach rc=$?"
sleep 1; echo "rxapi running: $(ps -axo uid=,command= | grep '[r]xapi' | tr '\n' ';')"; ls -la "/tmp/correxxt-$nob"
sudo -n -u nobody env -i REXX_API_DIR="/tmp/correxxt-$nob" perl -e 'alarm 5; exec @ARGV' "$R/bin/rxapi" 2>&1 | head -5; echo "foreground rc=${PIPESTATUS[0]}"
echo "-- the host again, with the service already running"
sudo -n -u nobody env -i REXX_API_DIR="/tmp/correxxt-$nob" REXX_API_DETACH=1 "$R/bin/rxapi"; sleep 1
sudo -n env -i "${evilenv[@]}" perl -e 'alarm 60; exec @ARGV' "$R/drop" "$R/lib/librexx.dylib" drop "$nob"
report; stop

clean
case_ "set-user-id root host run by nobody sets its real ids to root: served the same way"
sudo -n -u nobody env -i "${evilenv[@]}" perl -e 'alarm 60; exec @ARGV' "$R/raised" "$R/lib/librexx.dylib" raise 0
report; stop

clean
case_ "set-user-id root host run by nobody keeps its ids: refused"
sudo -n -u nobody env -i "${evilenv[@]}" perl -e 'alarm 60; exec @ARGV' "$R/raised" "$R/lib/librexx.dylib" keep 0
report; stop

clean
case_ "the fixed directory made first by another user (root, 0700): refused"
sudo -n mkdir -m 700 "/tmp/correxxt-$nob"
sudo -n env -i "${evilenv[@]}" perl -e 'alarm 60; exec @ARGV' "$R/drop" "$R/lib/librexx.dylib" drop "$nob"
report; stop

clean
case_ "the fixed directory a link to a private directory of nobody's: refused"
sudo -n mkdir -m 700 "$R/nobodys"; sudo -n chown nobody "$R/nobodys"; sudo -n ln -s "$R/nobodys" "/tmp/correxxt-$nob"
sudo -n env -i "${evilenv[@]}" perl -e 'alarm 60; exec @ARGV' "$R/drop" "$R/lib/librexx.dylib" drop "$nob"
report; stop; sudo -n rm -rf "$R/nobodys"

clean
case_ "the fixed directory of nobody's but open to others (0777): refused"
sudo -n mkdir -m 777 "/tmp/correxxt-$nob"; sudo -n chown nobody "/tmp/correxxt-$nob"; sudo -n chmod 777 "/tmp/correxxt-$nob"
sudo -n env -i "${evilenv[@]}" perl -e 'alarm 60; exec @ARGV' "$R/drop" "$R/lib/librexx.dylib" drop "$nob"
report; stop

clean
case_ "no rxapi in the installation: refused, and the caller's is not run"
sudo -n mv "$R/bin/rxapi" "$R/bin/rxapi.away"
sudo -n env -i "${evilenv[@]}" perl -e 'alarm 60; exec @ARGV' "$R/drop" "$R/lib/librexx.dylib" drop "$nob"
report; stop; sudo -n mv "$R/bin/rxapi.away" "$R/bin/rxapi"
clean
true
