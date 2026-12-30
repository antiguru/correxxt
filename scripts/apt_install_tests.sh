#!/bin/sh
# Exercise the installer without root or a network. The cache is advisory:
# only an archive matching the named package and signed index may reach APT.
set -eu
cd "$(git rev-parse --show-toplevel)"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin" "$work/cache"
printf 'valid package archive' > "$work/cache/ours_1%3a2-3_i386.deb"
cp "$work/cache/ours_1%3a2-3_i386.deb" "$work/cache/other_1%3a2-3_i386.deb"
printf tampered > "$work/cache/tampered_1%3a2-3_i386.deb"
printf obsolete > "$work/cache/old_1%3a2-3_i386.deb"
ln -s "$work/cache/ours_1%3a2-3_i386.deb" "$work/cache/symlink_1%3a2-3_i386.deb"

cat > "$work/bin/sudo" <<'MOCK'
#!/bin/sh
echo "$*" >> "$LOG"
MOCK
cat > "$work/bin/apt-cache" <<'MOCK'
#!/bin/sh
case "$1" in
  policy) echo 'o=Ubuntu,' ;;
  show)
    if [ "$2" = 'ours:i386=1:2-3' ] || [ "$2" = 'tampered:i386=1:2-3' ]; then
      echo "SHA256: $EXPECTED"
    fi
    ;;
esac
MOCK
cat > "$work/bin/dpkg-deb" <<'MOCK'
#!/bin/sh
case "$3" in
  Package)
    case "$2" in *tampered*) echo tampered ;; *old*) echo old ;; *) echo ours ;; esac ;;
  Version) echo '1:2-3' ;;
  Architecture) echo i386 ;;
esac
MOCK
chmod +x "$work/bin/"*
export PATH="$work/bin:$PATH" LOG="$work/log" APT_DEB_CACHE="$work/cache"
EXPECTED=$(sha256sum "$work/cache/ours_1%3a2-3_i386.deb" | cut -d ' ' -f1)
export EXPECTED

scripts/apt-install.sh gcc-multilib zlib1g:i386
test ! -e "$work/cache/tampered_1%3a2-3_i386.deb"
test ! -e "$work/cache/other_1%3a2-3_i386.deb"
test ! -e "$work/cache/old_1%3a2-3_i386.deb"
test ! -L "$work/cache/symlink_1%3a2-3_i386.deb"
test "$(grep -c '^cp ' "$LOG")" = 1
grep -q "cp -- $work/cache/ours_1%3a2-3_i386.deb /var/cache/apt/archives/" "$LOG"
grep -q '^apt-get update$' "$LOG"
grep -q '^apt-get install -y --download-only gcc-multilib zlib1g:i386$' "$LOG"
grep -q '^apt-get install -y gcc-multilib zlib1g:i386$' "$LOG"

rm "$LOG"
unset APT_DEB_CACHE
scripts/apt-install.sh subversion
test "$(wc -l < "$LOG")" = 2
grep -q '^apt-get update$' "$LOG"
grep -q '^apt-get install -y subversion$' "$LOG"
echo 'APT cache tests passed'
