#!/usr/bin/env bash
# Installs the packages in a directory on fresh systems, which have only what a package asks for,
# and starts the program once.
#   check-packages.sh <directory> <expected version>      needs Docker
set -uo pipefail
directory=$(realpath "$1") version=$2
check() {
  local image=$1 install=$2 reported
  reported=$(docker run --rm -e DEBIAN_FRONTEND=noninteractive -v "$directory:/packages:ro" "$image" \
    sh -c "# A package server may refuse for a moment.
      for try in 1 2 3; do
        ( $install ) > /tmp/log 2>&1 && break
        tail -n 30 /tmp/log >&2
        [ \$try -lt 3 ] || exit 1
        sleep 30
      done
      # The menu entry without a file. There is no desktop here, and the program has to get as far as saying so.
      eval \"\$(sed -n 's/^Exec=//; s/ %f$//p' /usr/share/applications/net.shotlet.shotlet.desktop)\" 2>&1 |
        grep -q 'graphical desktop session' || { echo 'The menu entry does not start the program' >&2; exit 1; }
      shotlet --version")
  if [ "$reported" != "shotlet $version" ]; then
    echo "::error::$image: the package does not install or start: $reported"
    return 1
  fi
  echo "$image: $reported"
}
apt="apt-get update && apt-get install -y --no-install-recommends /packages/*.deb"
jobs=()
check ubuntu:24.04 "$apt" & jobs+=($!)
check debian:13 "$apt" & jobs+=($!)
check archlinux:latest "pacman -Syu --noconfirm && pacman -U --noconfirm /packages/*.pkg.tar.zst" & jobs+=($!)
check fedora:latest "dnf install -y --setopt=install_weak_deps=False /packages/*.rpm" & jobs+=($!)
check opensuse/tumbleweed "zypper -n install --no-recommends --allow-unsigned-rpm /packages/*.rpm" & jobs+=($!)
failed=0
for job in "${jobs[@]}"; do wait "$job" || failed=1; done
exit $failed
