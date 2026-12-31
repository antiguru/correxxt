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
# APT names an archive after the variant that its package is built for, not after the architecture.
printf 'variant package archive' > "$work/cache/native_1%3a2-3_amd64v3.deb"
cp "$work/cache/native_1%3a2-3_amd64v3.deb" "$work/cache/native_1%3a2-3_amd64.deb"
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
    elif [ "$2" = 'native:amd64=1:2-3' ]; then
      echo "SHA256: $EXPECTED_NATIVE"
    fi
    ;;
esac
MOCK
cat > "$work/bin/dpkg-deb" <<'MOCK'
#!/bin/sh
case "$3" in
  Package)
    case "$2" in *tampered*) echo tampered ;; *old*) echo old ;; *native*) echo native ;; *) echo ours ;; esac ;;
  Version) echo '1:2-3' ;;
  Architecture) case "$2" in *native*) echo amd64 ;; *) echo i386 ;; esac ;;
  Architecture-Variant) case "$2" in *native*) echo amd64v3 ;; esac ;;
esac
MOCK
chmod +x "$work/bin/"*
export PATH="$work/bin:$PATH" LOG="$work/log" APT_DEB_CACHE="$work/cache"
EXPECTED=$(sha256sum "$work/cache/ours_1%3a2-3_i386.deb" | cut -d ' ' -f1)
EXPECTED_NATIVE=$(sha256sum "$work/cache/native_1%3a2-3_amd64v3.deb" | cut -d ' ' -f1)
export EXPECTED EXPECTED_NATIVE

scripts/apt-install.sh gcc-multilib zlib1g:i386 2> "$work/err"
test ! -e "$work/cache/tampered_1%3a2-3_i386.deb"
test ! -e "$work/cache/other_1%3a2-3_i386.deb"
test ! -e "$work/cache/old_1%3a2-3_i386.deb"
test ! -L "$work/cache/symlink_1%3a2-3_i386.deb"
test ! -e "$work/cache/native_1%3a2-3_amd64.deb"
test "$(grep -c '^cp ' "$LOG")" = 2
grep -q "cp -- $work/cache/native_1%3a2-3_amd64v3.deb /var/cache/apt/archives/" "$LOG"
grep -q "cp -- $work/cache/ours_1%3a2-3_i386.deb /var/cache/apt/archives/" "$LOG"
grep -q '^apt-get update$' "$LOG"
grep -q '^apt-get install -y --download-only gcc-multilib zlib1g:i386$' "$LOG"
grep -q '^apt-get install -y gcc-multilib zlib1g:i386$' "$LOG"
# Every archive the installer leaves out is named with the check it fails.
while read -r line; do
  grep -Fxq "Not reusing $line" "$work/err"
done <<'REASONS'
native_1%3a2-3_amd64.deb: not the file name APT gives this package
old_1%3a2-3_i386.deb: version or SHA256 not in the current indexes
other_1%3a2-3_i386.deb: not the file name APT gives this package
symlink_1%3a2-3_i386.deb: not a regular file
tampered_1%3a2-3_i386.deb: version or SHA256 not in the current indexes
REASONS
test "$(wc -l < "$work/err")" = 5

rm "$LOG"
unset APT_DEB_CACHE
scripts/apt-install.sh subversion
test "$(wc -l < "$LOG")" = 2
grep -q '^apt-get update$' "$LOG"
grep -q '^apt-get install -y subversion$' "$LOG"
echo 'APT cache tests passed'
