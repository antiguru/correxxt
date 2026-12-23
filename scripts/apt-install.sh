#!/bin/sh
# Installs Debian packages on a GitHub-hosted Ubuntu runner, as a workflow step needs them.
#
# Usage: apt-install.sh PACKAGE...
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

attempt=1
while :; do
  if sudo apt-get update; then
    if ! ubuntu_indexed && [ ! -e /etc/apt/sources.list.d/ci-ubuntu-archive.sources ]; then
      add_archive
      continue
    fi
    if sudo apt-get install -y "$@"; then
      exit 0
    fi
  fi
  echo "apt-get failed (attempt $attempt)" >&2
  [ "$attempt" -ge 3 ] && exit 1
  attempt=$((attempt + 1))
  sleep 15
done
