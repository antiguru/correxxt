#!/bin/sh
# Installs Debian packages on a GitHub-hosted Ubuntu runner, as a workflow step needs them.
#
# Usage: [APT_DEB_CACHE=/path] apt-install.sh PACKAGE...
#
# Some runner images list no Ubuntu archive among their apt sources, only
# packages.microsoft.com, so `apt-get install` finds none of the archive's packages
# there (#1524). When `apt-get update` has fetched no index from Ubuntu, this adds the
# archive for the runner's release and updates again. The update and install are then
# tried three times, as a mirror can fail for a moment. Runs `sudo` itself, so a step
# calls it without.
set -eu

ubuntu_indexed() {
  apt-cache policy | grep -q 'o=Ubuntu,'
}

add_archive() {
  . /etc/os-release
  arch=$(dpkg --print-architecture)
  case $arch in
    amd64 | i386) archive=http://archive.ubuntu.com/ubuntu security=http://security.ubuntu.com/ubuntu ;;
    *) archive=http://ports.ubuntu.com/ubuntu-ports security=$archive ;;
  esac
  keyring=
  for candidate in /usr/share/keyrings/ubuntu-archive-keyring.gpg /usr/share/keyrings/ubuntu-archive-keyring.pgp; do
    if [ -e "$candidate" ]; then
      keyring=$candidate
      break
    fi
  done
  echo "No Ubuntu archive in the apt sources; adding $archive for $VERSION_CODENAME." >&2
  {
    printf 'Types: deb\nURIs: %s\nSuites: %s %s-updates %s-backports\n' \
      "$archive" "$VERSION_CODENAME" "$VERSION_CODENAME" "$VERSION_CODENAME"
    printf 'Components: main restricted universe multiverse\n'
    if [ -n "$keyring" ]; then printf 'Signed-By: %s\n' "$keyring"; fi
    printf '\nTypes: deb\nURIs: %s\nSuites: %s-security\n' "$security" "$VERSION_CODENAME"
    printf 'Components: main restricted universe multiverse\n'
    if [ -n "$keyring" ]; then printf 'Signed-By: %s\n' "$keyring"; fi
  } | sudo tee /etc/apt/sources.list.d/ci-ubuntu-archive.sources >/dev/null
}

# Cache only package bytes; never cache indexes, dpkg state or installed files.
# A restored archive is not trusted merely because it has the right size or came
# from Actions. Match its identity and SHA256 against the freshly read indexes
# before placing it where APT might reuse it. Invalid/obsolete packages are
# ignored, so the normal download is the fallback. `reason` says which check
# failed, for the log: a cache that serves nothing otherwise looks like one that works.
valid_package() {
  reason='not a regular file'
  [ -f "$1" ] && [ ! -L "$1" ] || return 1
  reason='not a package'
  package=$(dpkg-deb -f "$1" Package) || return 1
  version=$(dpkg-deb -f "$1" Version) || return 1
  arch=$(dpkg-deb -f "$1" Architecture) || return 1
  variant=$(dpkg-deb -f "$1" Architecture-Variant) || return 1
  # APT escapes the version epoch in archive file names, and a package built for a
  # variant of its architecture has the variant there: amd64v3, where its
  # Architecture field and the index say amd64. Refuse a different file name even
  # if the contents are a valid other package.
  reason='not the file name APT gives this package'
  encoded_version=$(printf '%s' "$version" | sed 's/:/%3a/g')
  [ "${1##*/}" = "${package}_${encoded_version}_${variant:-$arch}.deb" ] || return 1
  reason='invalid control field'
  case "$package" in '' | *[!a-z0-9.+-]*) return 1 ;; esac
  case "$arch" in '' | *[!a-z0-9-]*) return 1 ;; esac
  case "$variant" in *[!a-z0-9-]*) return 1 ;; esac
  case "$version" in '' | *[!a-zA-Z0-9.+:~-]*) return 1 ;; esac
  reason='version or SHA256 not in the current indexes'
  hash=$(sha256sum "$1") || return 1
  hash=${hash%% *}
  apt-cache show "$package:$arch=$version" 2>/dev/null | grep -Fxq "SHA256: $hash"
}

restore_packages() {
  mkdir -p "$APT_DEB_CACHE"
  for archive in "$APT_DEB_CACHE"/*.deb; do
    [ -e "$archive" ] || [ -L "$archive" ] || continue
    if valid_package "$archive"; then
      sudo cp -- "$archive" /var/cache/apt/archives/
    else
      echo "Not reusing ${archive##*/}: $reason" >&2
      # Keep the next saved cache bounded to packages whose bytes still
      # match the signed indexes. Never recurse into a restored directory.
      rm -f -- "$archive" || :
    fi
  done
}

install_packages() {
  if [ -n "${APT_DEB_CACHE:-}" ]; then
    restore_packages || :
    # Download explicitly so the files can be copied before the runner's
    # APT cleanup hook removes them after installation.
    sudo apt-get install -y --download-only "$@" || return 1
    for archive in /var/cache/apt/archives/*.deb; do
      [ -f "$archive" ] || continue
      cp --remove-destination -- "$archive" "$APT_DEB_CACHE/" || :
    done
  fi
  sudo apt-get install -y "$@"
}

attempt=1
while :; do
  if sudo apt-get update; then
    if ! ubuntu_indexed && [ ! -e /etc/apt/sources.list.d/ci-ubuntu-archive.sources ]; then
      add_archive
      continue
    fi
    if install_packages "$@"; then
      exit 0
    fi
  fi
  echo "apt-get failed (attempt $attempt)" >&2
  [ "$attempt" -ge 3 ] && exit 1
  attempt=$((attempt + 1))
  sleep 15
done
