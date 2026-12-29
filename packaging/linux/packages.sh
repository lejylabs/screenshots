#!/usr/bin/env bash
# Makes an Arch package and an RPM with the same files as a Debian package.
#   packages.sh <file.deb>      writes both and their checksums beside it
# Needs dpkg, rpm, zstd and bsdtar (libarchive-tools). Nothing is compiled.
set -euo pipefail
deb=$(realpath "$1")
base=${deb%.deb}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
dpkg-deb -R "$deb" "$work/root"
version=$(sed -n 's/^Version: //p' "$work/root/DEBIAN/control")
rm -r "$work/root/DEBIAN"
summary="Native screenshot capture and sharing application"
url=https://github.com/lejylabs/screenshots
SOURCE_DATE_EPOCH=$(stat -c %Y "$work/root/usr/lib/screenshots/BUILD-INFO.json")
export SOURCE_DATE_EPOCH

# Arch, CachyOS, Manjaro, EndeavourOS. pacman sorts 0.1.4nightly before 0.1.4 and does not know "~".
arch=$work/arch
cp -a "$work/root" "$arch"
{
  printf '%s = %s\n' pkgname screenshots pkgbase screenshots pkgver "${version//\~/}-1" pkgdesc "$summary" \
    url "$url" builddate "$SOURCE_DATE_EPOCH" packager "Screenshots contributors" \
    size "$(du -sb "$arch" | cut -f1)" arch x86_64 license GPL-3.0-or-later
  for name in glibc gcc-libs libpipewire libx11 libxcb wayland libglvnd libxkbcommon libxkbcommon-x11 dbus ca-certificates; do
    echo "depend = $name"
  done
  echo "optdepend = vulkan-driver: faster drawing than OpenGL"
} > "$arch/.PKGINFO"
(
  cd "$arch"
  LANG=C bsdtar -czf .MTREE --format=mtree --uid 0 --gid 0 \
    --options='!all,use-set,type,uid,gid,mode,time,size,sha256,link' .PKGINFO usr
  LANG=C bsdtar -cf - --uid 0 --gid 0 --uname root --gname root .PKGINFO .MTREE usr | zstd -q -19 -T0 -o "$base.pkg.tar.zst"
)

# Fedora and openSUSE. rpmbuild finds the libraries of the programs by itself, so the names fit both.
cat > "$work/screenshots.spec" <<S
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
%global _binary_payload w19.zstdio
Name: screenshots
Version: $version
Release: 1
Summary: $summary
License: GPL-3.0-or-later
URL: $url
AutoProv: no
Requires: ca-certificates
Requires: libEGL.so.1()(64bit), libwayland-client.so.0()(64bit), libwayland-egl.so.1()(64bit)
%description
$summary.
%install
cp -a "$work/root/." "%{buildroot}/"
%files
%defattr(-,root,root,-)
/usr/bin/screenshots
/usr/lib/screenshots
/usr/share/applications/me.lejy.screenshots.desktop
/usr/share/doc/screenshots
/usr/share/icons/hicolor/64x64/apps/me.lejy.screenshots.png
S
rpmbuild -bb --quiet --target x86_64 --define "_topdir $work/rpm" "$work/screenshots.spec"
mv "$work"/rpm/RPMS/x86_64/*.rpm "$base.rpm"

cd "$(dirname "$base")"
for file in "$base.pkg.tar.zst" "$base.rpm"; do
  sha256sum "$(basename "$file")" > "$file.sha256"
done
