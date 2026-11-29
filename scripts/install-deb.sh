#!/usr/bin/env bash
# Builds the package from this repository and installs it (or upgrades the installed one), then
# restarts the daemon so the new version runs at once. Asks for your password (sudo apt install).
#   ./scripts/install-deb.sh
set -euo pipefail
cd "$(dirname "$0")/.."
OLD_EXT="$(cat /usr/share/gnome-shell/extensions/jaco@pbou.dev/extension.js 2>/dev/null || true)"
./scripts/build-deb.sh
DEB="$(ls dist/jaco_*.deb | head -1)"
sudo apt install -y "./$DEB"
systemctl --user daemon-reload
if systemctl --user is-active --quiet jaco.service; then
  systemctl --user restart jaco.service
  echo "== the daemon was restarted on the new version"
else
  echo "== the daemon is not running: open Jaco (Activities) and press Start, or log out and in"
fi
pkill -x jaco-settings 2>/dev/null && echo "== the settings window was closed: open it again for the new version" || true
if [ "$OLD_EXT" != "$(cat gnome-extension/jaco@pbou.dev/extension.js)" ]; then
  echo "== the top bar button changed: it updates after your next login"
fi
