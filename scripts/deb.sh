#!/bin/sh
# Packages a built wbd as a .deb that puts it in /usr/bin, with a systemd user service that
# runs it for every user while WSL runs:
#
#   scripts/deb.sh path/to/wbd out/
#
# It prints the path of the package it wrote. The version is the one the
# binary reports. A dash becomes a tilde, so 0.2.0-alpha.1 sorts before 0.2.0
# the way Debian versions do.
set -e
binary="$1"
out="$2"
version=$("$binary" --version | tr '-' '~')
root=$(mktemp -d)
chmod 755 "$root"
trap 'rm -rf "$root"' EXIT
dist="$(dirname "$0")/../crates/wbd/dist"
install -D -m 755 "$binary" "$root/usr/bin/wbd"
install -D -m 644 "$dist/wbd.service" "$root/usr/lib/systemd/user/wbd.service"
mkdir -p "$root/DEBIAN"
install -m 755 "$dist/postinst" "$dist/prerm" "$root/DEBIAN/"
cat > "$root/DEBIAN/control" <<EOF
Package: wbd
Version: $version
Architecture: amd64
Maintainer: maxjay <me@maxjay.dev>
Section: devel
Priority: optional
Homepage: https://workbench.maxjay.dev
Description: Workbench's daemon in WSL
 It does the work the Workbench window asks for, next to your code, the
 agents and dova. It runs as a systemd user service while WSL does.
EOF
mkdir -p "$out"
deb="$out/wbd_${version}_amd64.deb"
dpkg-deb --root-owner-group --build "$root" "$deb" > /dev/null
echo "$deb"
