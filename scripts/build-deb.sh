#!/usr/bin/env bash
# Builds dist/jaco_<version>_amd64.deb: the daemon, the settings window, the top bar extension, the
# login service and the Activities entry, for every user of an Ubuntu machine. No model inside (each
# user downloads one from the settings window); NVIDIA's libraries are a per-user download too.
#   ./scripts/build-deb.sh
# Needs: the CUDA build of sherpa-onnx (scripts/fetch-gpu-libs.sh puts it in
# ~/.local/share/jaco/gpu-libs/lib, or set SHERPA_ONNX_LIB_DIR), the GPUI build packages (README).
# Plan: docs/plan-step-d.md.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
# Every build gets its own, increasing version, so installing it again upgrades: the Cargo version,
# the number of commits, the commit (".dirty" when files are changed but not committed).
BASE="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
VERSION="$BASE+git$(git rev-list --count HEAD).$(git rev-parse --short HEAD)"
[ -z "$(git status --porcelain)" ] || VERSION="$VERSION.dirty"
LIBS="${SHERPA_ONNX_LIB_DIR:-$HOME/.local/share/jaco/gpu-libs/lib}"
# The libraries the package carries: sherpa-onnx and ONNX Runtime with its CUDA part. NVIDIA's own
# libraries (cuBLAS, cuDNN, ...) are not redistributed: each user downloads them.
SHIPPED_LIBS=(libsherpa-onnx-c-api.so libonnxruntime.so libonnxruntime_providers_shared.so libonnxruntime_providers_cuda.so)
for l in "${SHIPPED_LIBS[@]}"; do
  [ -e "$LIBS/$l" ] || { echo "missing $LIBS/$l: run scripts/fetch-gpu-libs.sh first" >&2; exit 1; }
done

echo "== building $VERSION (release, no debug information)"
TARGET="$ROOT/target/deb"
CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=symbols SHERPA_ONNX_LIB_DIR="$LIBS" \
  cargo build --release --target-dir "$TARGET" -p jaco-cli -p jaco-settings
BIN="$TARGET/release"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
PKG="$STAGE/jaco_${VERSION}_amd64"
install -d "$PKG/DEBIAN" "$PKG/usr/lib/jaco" "$PKG/usr/bin" "$PKG/usr/lib/systemd/user" \
  "$PKG/usr/share/gnome-shell/extensions/jaco@pbou.dev" "$PKG/usr/share/applications" "$PKG/usr/share/doc/jaco"

echo "== files"
install -m 755 "$BIN/jaco" "$BIN/jaco-settings" "$PKG/usr/lib/jaco/"
for l in "${SHIPPED_LIBS[@]}"; do install -m 644 "$(readlink -f "$LIBS/$l")" "$PKG/usr/lib/jaco/$l"; done
install -m 755 scripts/fetch-gpu-libs.sh "$PKG/usr/lib/jaco/"
ln -s ../lib/jaco/jaco "$PKG/usr/bin/jaco"
ln -s ../lib/jaco/jaco-settings "$PKG/usr/bin/jaco-settings"
install -m 644 gnome-extension/jaco@pbou.dev/* "$PKG/usr/share/gnome-shell/extensions/jaco@pbou.dev/"

cat > "$PKG/usr/lib/systemd/user/jaco.service" <<'EOF'
[Unit]
Description=Jaco offline dictation daemon
Documentation=https://github.com/PierreBou91/jaco-desktop
PartOf=graphical-session.target
After=graphical-session.target org.freedesktop.IBus.session.GNOME.service

[Service]
ExecStart=/usr/lib/jaco/jaco daemon
Restart=on-failure
RestartSec=5

[Install]
WantedBy=graphical-session.target
EOF

cat > "$PKG/usr/share/applications/dev.pbou.Jaco.Settings.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Jaco
GenericName=Dictation settings
Name[fr]=Jaco
GenericName[fr]=Réglages de la dictée
Comment=Offline speech to text: model, language, live text, shortcut
Comment[fr]=Dictée hors ligne : modèle, langue, texte en direct, raccourci
Exec=/usr/bin/jaco-settings
Icon=audio-input-microphone
Categories=Utility;Accessibility;
Keywords=dictation;speech;voice;dictée;voix;
StartupWMClass=dev.pbou.Jaco.Settings
EOF

{
  echo "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/"
  echo "Upstream-Name: Jaco desktop"
  echo "Source: https://github.com/PierreBou91/jaco-desktop"
  echo
  echo "Files: usr/lib/jaco/jaco usr/lib/jaco/jaco-settings usr/share/gnome-shell/extensions/*"
  echo "Copyright: 2026 Pierre Bouriat"
  echo "License: Apache-2.0"
  echo " Built into jaco: Silero VAD (MIT, Silero Team). Built into jaco-settings: the Inter font"
  echo " (SIL Open Font License 1.1, Rasmus Andersson). Their texts follow."
  echo
  echo "Files: usr/lib/jaco/libsherpa-onnx-c-api.so"
  echo "Copyright: Xiaomi Corporation and the sherpa-onnx authors"
  echo "License: Apache-2.0"
  echo
  echo "Files: usr/lib/jaco/libonnxruntime*.so"
  echo "Copyright: Microsoft Corporation"
  echo "License: MIT"
  echo " sherpa-onnx's build of ONNX Runtime 1.28.2; the licence and third-party notices below are"
  echo " those of ONNX Runtime 1.28.0 (the closest official release, from its PyPI package)."
  for f in third_party/licenses/*.txt LICENSE; do
    echo
    echo "==== $(basename "$f")"
    cat "$f"
  done
} > "$PKG/usr/share/doc/jaco/copyright"
cp NOTICE "$PKG/usr/share/doc/jaco/NOTICE"

echo "== dependencies"
# The Ubuntu packages providing the libraries the binaries and shipped libraries link to, plus those
# GPUI opens at run time (Wayland, Vulkan, fonts) and IBus itself. Not ONNX Runtime's CUDA part: it
# links to the NVIDIA driver, but is only opened on a machine that has one (a laptop without an
# NVIDIA card must be able to install Jaco).
deps=()
for f in "$PKG/usr/lib/jaco/jaco" "$PKG/usr/lib/jaco/jaco-settings" "$PKG/usr/lib/jaco/libsherpa-onnx-c-api.so" \
         "$PKG/usr/lib/jaco/libonnxruntime.so" "$PKG/usr/lib/jaco/libonnxruntime_providers_shared.so"; do
  while read -r lib; do
    [ -n "$lib" ] && [ -e "$lib" ] || continue
    pkg="$(dpkg -S "$(readlink -f "$lib")" 2>/dev/null | head -1 | cut -d: -f1)" || true
    [ -n "$pkg" ] && deps+=("$pkg")
  done < <(LD_LIBRARY_PATH="$PKG/usr/lib/jaco" ldd "$f" 2>/dev/null | awk '/=> \// {print $3}' | grep -v "$PKG")
done
for p in libwayland-client0 libwayland-cursor0 libvulkan1 libfontconfig1 libfreetype6 libasound2t64 ibus; do deps+=("$p"); done
DEPENDS="$(printf '%s\n' "${deps[@]}" | sort -u | paste -sd, | sed 's/,/, /g')"
echo "Depends: $DEPENDS"
SIZE_KB="$(du -sk "$PKG/usr" | cut -f1)"

cat > "$PKG/DEBIAN/control" <<EOF
Package: jaco
Version: $VERSION
Architecture: amd64
Maintainer: Pierre Bouriat <https://github.com/PierreBou91>
Installed-Size: $SIZE_KB
Depends: $DEPENDS
Recommends: gnome-shell
Section: utils
Priority: optional
Homepage: https://github.com/PierreBou91/jaco-desktop
Description: offline dictation: speak, and the text appears in any app
 Jaco turns speech into text on this computer, without internet, and types it
 into the focused field of any app (GNOME on Wayland, through an IBus input
 method). Start and stop from a keyboard shortcut or the top bar button.
 Models (NVIDIA Parakeet and others) are downloaded from the settings window;
 an NVIDIA graphics card is used when present.
EOF

cat > "$PKG/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
# The daemon starts at every user's login (it is a per-user service).
if [ "$1" = "configure" ]; then
  systemctl --global enable jaco.service >/dev/null 2>&1 || true
fi
EOF
cat > "$PKG/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "remove" ]; then
  systemctl --global disable jaco.service >/dev/null 2>&1 || true
fi
EOF
chmod 755 "$PKG/DEBIAN/postinst" "$PKG/DEBIAN/prerm"

mkdir -p dist
rm -f dist/jaco_*.deb # one package at a time: each is about 230 MB
dpkg-deb --root-owner-group -Zxz --build "$PKG" dist/ >/dev/null
DEB="dist/jaco_${VERSION}_amd64.deb"
echo "== built $DEB ($(du -h "$DEB" | cut -f1), installed $((SIZE_KB / 1024)) MB)"
