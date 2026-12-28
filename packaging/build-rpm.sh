#!/bin/sh
# Builds dist/deskwidgets-<version>-1.x86_64.rpm with rpmbuild (also available on Debian and Ubuntu).
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=$("$ROOT/packaging/version.sh")
WORK="$ROOT/build/rpm"

(cd "$ROOT" && cargo build --release --locked)

rm -rf "$WORK"
"$ROOT/packaging/stage.sh" "$WORK/stage" "$ROOT/target/release/deskwidgets"
mkdir -p "$ROOT/dist"
rpmbuild -bb "$ROOT/packaging/deskwidgets.spec" --target x86_64 \
    --define "_topdir $WORK" --define "_rpmdir $ROOT/dist" --define "_build_name_fmt %{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}.rpm" \
    --define "version_from_cargo $VERSION" --define "stage $WORK/stage" >/dev/null
echo "$ROOT/dist/deskwidgets-${VERSION}-1.x86_64.rpm"
