#!/usr/bin/env bash
# Split the package produced by cargo-deb into a runtime and an SDK package.
# cargo-deb 3.8.0 detects dynamic libraries by the destination's .so suffix;
# keep that suffix through its dependency scan and debug-symbol split, then
# move the stripped libraries to their SONAMEs. Build-id debug files do not
# depend on the installation names and the .ddeb stays unchanged.
set -euo pipefail

if [ "$#" -ne 2 ]; then
    echo "usage: $0 CARGO_DEB_RUNTIME.deb OUT_DIRECTORY" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
input=$1
out=$2
fail() { echo "split-debian-package: $*" >&2; exit 1; }
[ "$(dpkg-deb -f "$input" Package)" = correxxt ] || fail "expected a correxxt package"
version=$(dpkg-deb -f "$input" Version)
arch=$(dpkg-deb -f "$input" Architecture)
maintainer=$(dpkg-deb -f "$input" Maintainer)
[ -n "$version" ] && [ -n "$arch" ] && [ -n "$maintainer" ] ||
    fail "package metadata is incomplete"
runtime_name="correxxt_${version}_${arch}.deb"
sdk_name="correxxt-dev_${version}_${arch}.deb"

mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
runtime=$work/runtime
sdk=$work/sdk
dpkg-deb --raw-extract "$input" "$runtime"
mkdir -p "$sdk/DEBIAN" "$sdk/usr/lib" "$sdk/usr/include" "$sdk/usr/share/doc/correxxt-dev"

for library in librexx librexxapi; do
    plain=$runtime/usr/lib/$library.so
    soname=$plain.4
    [ -f "$plain" ] && [ ! -L "$plain" ] && [ -L "$soname" ] &&
        [ "$(readlink "$soname")" = "$library.so" ] ||
        fail "unexpected runtime layout for $library (already split?)"
    rm "$soname"
    mv "$plain" "$soname"
    ln -s "$library.so.4" "$sdk/usr/lib/$library.so"
done

# Match the Unix flat include layout, so the compiler can find both the
# public API headers and their platform-specific includes without -I flags.
install -m 644 "$root"/include/*.h "$root"/include/platform/unix/*.h "$sdk/usr/include/"
for file in copyright LICENSE-MIT LICENSE-APACHE NOTICE; do
    install -m 644 "$runtime/usr/share/doc/correxxt/$file" "$sdk/usr/share/doc/correxxt-dev/"
done

# The actual upstream Debian package is monolithic (oorexx); the runtime
# already conflicts with/replaces/provides it. The SDK depends on our exact
# runtime version, so it cannot coexist with that package either. There is
# no separate upstream oorexx-dev package to replace.
cat > "$sdk/DEBIAN/control" <<EOF
Package: correxxt-dev
Version: $version
Architecture: $arch
Section: libdevel
Priority: optional
Maintainer: $maintainer
Depends: correxxt (= $version)
Description: Development headers and linker names for correxxt
 The C and C++ headers and unversioned linker names for the Rexx APIs.
 Install the corresponding correxxt runtime to run programs.
EOF

# Keep cargo-deb's runtime dependencies/control scripts, but refresh file
# identity after moving the shared libraries. Debian uses the ldconfig
# trigger for libraries in /usr/lib.
if ! grep -qx 'activate-noawait ldconfig' "$runtime/DEBIAN/triggers" 2>/dev/null; then
    printf '%s\n' 'activate-noawait ldconfig' >> "$runtime/DEBIAN/triggers"
fi
refresh_metadata() {
    local tree=$1 size
    size=$(find "$tree/usr" -type f -printf '%s\n' | awk '{ n += int(($1 + 1023) / 1024) } END { print n }')
    if grep -q '^Installed-Size:' "$tree/DEBIAN/control"; then
        sed -i "s/^Installed-Size:.*/Installed-Size: $size/" "$tree/DEBIAN/control"
    else
        printf 'Installed-Size: %s\n' "$size" >> "$tree/DEBIAN/control"
    fi
    (cd "$tree" && find usr -type f -print0 | LC_ALL=C sort -z | xargs -0 md5sum) > "$tree/DEBIAN/md5sums"
}
refresh_metadata "$runtime"
refresh_metadata "$sdk"

# Use the source commit's date when the build has not supplied its own.
# Set directory and symlink timestamps too, for repeatable repacking.
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git -C "$root" show -s --format=%ct HEAD)}
for tree in "$runtime" "$sdk"; do
    find "$tree" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
done
dpkg-deb --root-owner-group --threads-max=1 --build "$runtime" "$work/$runtime_name"
dpkg-deb --root-owner-group --threads-max=1 --build "$sdk" "$work/$sdk_name"
mv "$work/$runtime_name" "$work/$sdk_name" "$out/"
