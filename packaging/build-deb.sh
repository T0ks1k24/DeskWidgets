#!/bin/sh
# Builds dist/deskwidgets_<version>_<arch>.deb with dpkg-deb (no debhelper needed).
# The package is one executable (widgets, fonts and icons are inside it) plus the menu entry, the icon
# and the udev rule for wireless mice. Each user then opens "DeskWidgets" from the app menu.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=$("$ROOT/packaging/version.sh")
ARCH=$(dpkg --print-architecture)
PKG="$ROOT/build/deb/deskwidgets_${VERSION}_${ARCH}"

(cd "$ROOT" && cargo build --release --locked)

rm -rf "$PKG"
"$ROOT/packaging/stage.sh" "$PKG" "$ROOT/target/release/deskwidgets"
mkdir -p "$PKG/DEBIAN" "$ROOT/dist"

SIZE=$(du -sk "$PKG/usr" | awk '{print $1}')
sed -e "s/@VERSION@/$VERSION/" -e "s/@SIZE@/$SIZE/" -e "s/@ARCH@/$ARCH/" "$ROOT/packaging/control.in" > "$PKG/DEBIAN/control"
cp "$ROOT/packaging/postinst" "$ROOT/packaging/postrm" "$PKG/DEBIAN/"
chmod 755 "$PKG" "$PKG/DEBIAN" "$PKG/DEBIAN/postinst" "$PKG/DEBIAN/postrm"

fakeroot dpkg-deb --build -Zxz "$PKG" "$ROOT/dist/" >/dev/null
echo "$ROOT/dist/deskwidgets_${VERSION}_${ARCH}.deb"
