#!/usr/bin/env bash
set -euo pipefail

# Builds a minimal AppImage.
# Requires: appimagetool in PATH (or APPIMAGETOOL env var pointing to it).
# Note: GPUI apps may still depend on system GPU/runtime libs.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(grep '^version' Cargo.toml | head -n1 | cut -d'"' -f2)"
APPIMAGETOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
OUT_DIR="$ROOT/dist"
APPDIR="$OUT_DIR/AppDir"

if [[ -z "$APPIMAGETOOL" ]]; then
  echo "appimagetool not found."
  echo "Install it from https://github.com/AppImage/appimagetool/releases and re-run."
  echo "Tip: set APPIMAGETOOL=/path/to/appimagetool"
  exit 1
fi

echo "==> Building release binary"
cargo build --release

rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/256x256/apps"

install -m 0755 "$ROOT/target/release/autoclick" "$APPDIR/usr/bin/autoclick"
install -m 0644 "$ROOT/packaging/autoclick.desktop" "$APPDIR/usr/share/applications/autoclick.desktop"
cp "$ROOT/packaging/autoclick.desktop" "$APPDIR/autoclick.desktop"

# Minimal icon placeholder if imagemagick is available.
if command -v convert >/dev/null 2>&1; then
  convert -size 256x256 xc:'#1a1d21' -fill '#d7dbe0' -gravity center -pointsize 72 -annotate 0 'AC' "$APPDIR/usr/share/icons/hicolor/256x256/apps/autoclick.png" || true
fi
if [[ -f "$APPDIR/usr/share/icons/hicolor/256x256/apps/autoclick.png" ]]; then
  cp "$APPDIR/usr/share/icons/hicolor/256x256/apps/autoclick.png" "$APPDIR/autoclick.png"
fi

cat > "$APPDIR/AppRun" <<'APP'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/autoclick" "$@"
APP
chmod +x "$APPDIR/AppRun"

echo "==> Packaging AppImage"
mkdir -p "$OUT_DIR"
ARCH="$(uname -m)"
( cd "$OUT_DIR" && "$APPIMAGETOOL" "$APPDIR" "Rusty-Autoclicker-${VERSION}-${ARCH}.AppImage" )
echo "==> Done"
