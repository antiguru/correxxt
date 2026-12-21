#!/usr/bin/env bash
# Controls for check-glibc-floor.sh, run with a stand-in `readelf` first on PATH, which prints the
# version-needs section that the file `<name>.needs` beside each checked file holds, or fails where
# the file `<name>.fails` is there.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
mkdir "$scratch/bin"
cat > "$scratch/bin/readelf" <<'STUB'
#!/usr/bin/env bash
file=${!#}
if [ -e "$file.fails" ]; then
  echo "readelf: Error: $file: cannot read" >&2
  exit 1
fi
cat "$file.needs"
STUB
chmod +x "$scratch/bin/readelf"

# needs GLIBC_VERSION[:weak]...: a version-needs section of libc.so.6 with those entries.
needs() {
  echo "Version needs section '.gnu.version_r' contains 1 entry:"
  echo " Addr: 0x0000000000000500  Offset: 0x00000500  Link: 7 (.dynstr)"
  echo "  000000: Version: 1  File: libc.so.6  Cnt: $#"
  local entry flags
  for entry in "$@"; do
    flags=none
    [ "${entry#*:}" = weak ] && flags=WEAK
    echo "  0x0010:   Name: GLIBC_${entry%%:*}  Flags: $flags  Version: 2"
  done
}

# program DIR NAME: an executable ELF named NAME in DIR, whose needs the caller writes.
program() {
  mkdir -p "$1"
  printf '\177ELF\002\001\001' > "$1/$2"
  chmod +x "$1/$2"
}

failures=0
# check CASE STATUS TEXT: the check of the directory CASE with floor 2.39 answers STATUS and prints
# a line that is TEXT.
check() {
  local status=0
  PATH="$scratch/bin:$PATH" bash "$here/check-glibc-floor.sh" 2.39 "$scratch/$1" \
    > "$scratch/out.txt" 2>&1 || status=$?
  if [ "$status" != "$2" ] || ! grep -qxF -- "$3" "$scratch/out.txt"; then
    echo "FAIL $1: expected status $2 and the line '$3', got status $status:" >&2
    sed 's/^/    /' "$scratch/out.txt" >&2
    failures=$((failures + 1))
  fi
}

# A program readelf cannot read fails the check, rather than reading as needing nothing.
program "$scratch/unreadable" rexx
touch "$scratch/unreadable/rexx.fails"
check unreadable 1 "::error file=$scratch/unreadable/rexx::readelf could not read the version needs of $scratch/unreadable/rexx"

# A program with no versioned glibc needs passes.
program "$scratch/none" rexx
needs > "$scratch/none/rexx.needs"
check none 0 "$scratch/none/rexx: needs no versioned glibc"

# A need above the floor fails; one only a weak reference makes does not count.
program "$scratch/above" rexx
needs 2.17 2.40 > "$scratch/above/rexx.needs"
check above 1 "::error file=$scratch/above/rexx::$scratch/above/rexx needs glibc 2.40, newer than the floor 2.39"
program "$scratch/weak" rexx
needs 2.17 2.40:weak > "$scratch/weak/rexx.needs"
check weak 0 "$scratch/weak/rexx: needs glibc 2.17"

# One unreadable program among readable ones still fails the check.
program "$scratch/mixed" a
needs 2.17 > "$scratch/mixed/a.needs"
program "$scratch/mixed" b
touch "$scratch/mixed/b.fails"
check mixed 1 "$scratch/mixed/a: needs glibc 2.17"

# A listing that fails partway fails the check, though it named a program that passes: a stand-in
# `find` names one and then fails.
program "$scratch/partial" rexx
needs 2.17 > "$scratch/partial/rexx.needs"
mkdir "$scratch/findbin"
cat > "$scratch/findbin/find" <<STUB
#!/usr/bin/env bash
printf '%s\\0' "$scratch/partial/rexx"
echo "find: '$scratch/partial/gone': Input/output error" >&2
exit 1
STUB
chmod +x "$scratch/findbin/find"
status=0
PATH="$scratch/findbin:$scratch/bin:$PATH" bash "$here/check-glibc-floor.sh" 2.39 "$scratch/partial" \
  > "$scratch/out.txt" 2>&1 || status=$?
if [ "$status" = 0 ]; then
  echo "FAIL partial: a failed listing passed:" >&2
  sed 's/^/    /' "$scratch/out.txt" >&2
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures control(s) failed" >&2
  exit 1
fi
echo "all controls passed"
