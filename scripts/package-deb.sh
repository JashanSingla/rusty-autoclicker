#!/usr/bin/env bash
set -euo pipefail

# Builds a .deb package.
# Prefers cargo-deb if installed. Falls back to a manual dpkg-deb layout.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(grep '^version' Cargo.toml | head -n1 | cut -d'"' -f2)"
ARCH="$(dpkg --print-architecture 2>/dev/null || uname -m)"
case "$ARCH" in
  x86_64) ARCH="amd64" ;;
  aarch64) ARCH="arm64" ;;
esac
OUT_DIR="$ROOT/dist"
mkdir -p "$OUT_DIR"

echo "==> Building release binary"
cargo build --release

if command -v cargo-deb >/dev/null 2>&1; then
  echo "==> Using cargo-deb"
  cargo deb --no-build
  echo "==> Done (see target/debian/)"
  exit 0
fi

echo "==> cargo-deb not found; building .deb manually with dpkg-deb"
PKG_ROOT="$OUT_DIR/autoclick_${VERSION}_${ARCH}"
rm -rf "$PKG_ROOT"
mkdir -p "$PKG_ROOT/DEBIAN" "$PKG_ROOT/usr/bin" "$PKG_ROOT/usr/share/applications" "$PKG_ROOT/usr/share/doc/autoclick"

# Best-effort runtime deps for manual package (cargo-deb uses $auto).
DEPENDS="libc6, libxkbcommon-x11-0, libxkbcommon0, libvulkan1, libwayland-client0"
cat > "$PKG_ROOT/DEBIAN/control" <<EOF
Package: autoclick
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Depends: ${DEPENDS}
Maintainer: Jashan <janusingla3007@gmail.com>
Description: Native Linux autoclicker (Rust + GPUI + uinput)
 A lightweight Linux autoclicker built with Rust, GPUI and the kernel uinput interface.
EOF

install -m 0755 "$ROOT/target/release/autoclick" "$PKG_ROOT/usr/bin/autoclick"
install -m 0644 "$ROOT/packaging/autoclick.desktop" "$PKG_ROOT/usr/share/applications/autoclick.desktop"
install -m 0644 "$ROOT/README.md" "$PKG_ROOT/usr/share/doc/autoclick/README.md"

dpkg-deb --build "$PKG_ROOT" "$OUT_DIR/autoclick_${VERSION}_${ARCH}.deb"
echo "==> Built $OUT_DIR/autoclick_${VERSION}_${ARCH}.deb"
