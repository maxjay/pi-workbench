#!/bin/sh
# Packages a built wbd as a .deb that puts it in /usr/bin:
#
#   scripts/deb.sh path/to/wbd out/
#
# It prints the path of the package it wrote.
set -e
binary="$1"
out="$2"
version=$("$binary" --version)
root=$(mktemp -d)
chmod 755 "$root"
trap 'rm -rf "$root"' EXIT
install -D -m 755 "$binary" "$root/usr/bin/wbd"
mkdir -p "$root/DEBIAN"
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
 agents and dova. wbd serve listens on 127.0.0.1:7140.
EOF
mkdir -p "$out"
deb="$out/wbd_${version}_amd64.deb"
dpkg-deb --root-owner-group --build "$root" "$deb" > /dev/null
echo "$deb"
