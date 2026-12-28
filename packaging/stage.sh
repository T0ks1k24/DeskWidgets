#!/bin/sh
# Lays out the installed files under a root folder, the same for every Linux package:
#   packaging/stage.sh <root> <binary>
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
DEST=$1
BINARY=$2
APP_ID=io.github.toksik.DeskWidgets
DOC="$DEST/usr/share/doc/deskwidgets"

mkdir -p "$DEST/usr/bin" "$DEST/usr/share/applications" "$DEST/usr/share/icons/hicolor/scalable/apps" \
    "$DOC" "$DEST/usr/lib/udev/rules.d"

install -m 755 "$BINARY" "$DEST/usr/bin/deskwidgets"
cp "$ROOT/assets/icons/$APP_ID.svg" "$DEST/usr/share/icons/hicolor/scalable/apps/"
cp "$ROOT/packaging/linux/$APP_ID.Gallery.desktop" "$DEST/usr/share/applications/"
cp "$ROOT/assets/udev/70-deskwidgets-hid.rules" "$DEST/usr/lib/udev/rules.d/"

cp "$ROOT/README.md" "$DOC/"
cp "$ROOT/LICENSE" "$DOC/copyright"
printf '\nThe bundled icon font (Material Design Icons) has its own license, see\nassets/fonts/LICENSE-MaterialDesignIcons.txt in the source, copied below.\n\n' \
    >> "$DOC/copyright"
cat "$ROOT/assets/fonts/LICENSE-MaterialDesignIcons.txt" >> "$DOC/copyright"
gzip -9n -c "$ROOT/CHANGELOG.md" > "$DOC/changelog.gz"

# predictable permissions regardless of the umask of whoever builds it
find "$DEST" -type d -exec chmod 755 {} +
find "$DEST" -type f -exec chmod 644 {} +
chmod 755 "$DEST/usr/bin/deskwidgets"
