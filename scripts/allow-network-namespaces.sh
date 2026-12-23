#!/bin/sh
# Lets an unprivileged user make a network namespace on a GitHub-hosted Ubuntu runner, and fails
# unless one can then be made.
#
# Usage: allow-network-namespaces.sh
#
# `tests/udp_send_timeout.rs` runs `rexx` in a network namespace of its own (`unshare -rn`) and
# fails where it cannot make one. Ubuntu's AppArmor refuses an unprivileged user namespace while
# `kernel.apparmor_restrict_unprivileged_userns` is 1, so this sets it to 0 where the system has
# it. Runs `sudo` itself, so a step calls it without.
set -eu

if [ -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]; then
  sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
fi
unshare -rn ip link add d0 type dummy
