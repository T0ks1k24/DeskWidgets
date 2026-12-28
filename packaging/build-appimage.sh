#!/bin/sh
# Builds dist/DeskWidgets-<version>-x86_64.AppImage. The tools are pinned releases, checked by checksum.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=$("$ROOT/packaging/version.sh")
WORK="$ROOT/build/appimage"
TOOLS="$ROOT/build/tools"
APP_ID=io.github.toksik.DeskWidgets

fetch() { # <url> <sha256> <file>
    if ! echo "$2  $3" | sha256sum -c --status 2>/dev/null; then
        curl -fsSL "$1" -o "$3"
        echo "$2  $3" | sha256sum -c --status || { echo "checksum mismatch: $1" >&2; exit 1; }
    fi
    chmod 755 "$3"
}

mkdir -p "$TOOLS" "$ROOT/dist"
fetch https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 "$TOOLS/appimagetool"
fetch https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d "$TOOLS/runtime"

(cd "$ROOT" && cargo build --release --locked)

rm -rf "$WORK"
"$ROOT/packaging/stage.sh" "$WORK/AppDir" "$ROOT/target/release/deskwidgets"
cp "$ROOT/assets/icons/$APP_ID.svg" "$ROOT/packaging/linux/$APP_ID.Gallery.desktop" "$WORK/AppDir/"
ln -s usr/bin/deskwidgets "$WORK/AppDir/AppRun"

OUT="$ROOT/dist/DeskWidgets-${VERSION}-x86_64.AppImage"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOLS/appimagetool" --no-appstream --runtime-file "$TOOLS/runtime" "$WORK/AppDir" "$OUT" >/dev/null
echo "$OUT"
