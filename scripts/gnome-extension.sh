#!/usr/bin/env bash
# Installs (or removes) Jaco's top bar button, a GNOME Shell extension, from this repository.
#   ./scripts/gnome-extension.sh install     link it into ~/.local/share/gnome-shell/extensions and enable it
#   ./scripts/gnome-extension.sh uninstall   disable it and remove the link
# On Wayland, GNOME Shell discovers a new extension, or reloads a changed one, only at login.
set -euo pipefail

UUID=jaco@pbou.dev
SRC="$(cd "$(dirname "$0")/.." && pwd)/gnome-extension/$UUID"
LINK="$HOME/.local/share/gnome-shell/extensions/$UUID"

# Prints org.gnome.shell enabled-extensions with UUID added (add) or removed (remove).
edit_enabled() {
  gsettings get org.gnome.shell enabled-extensions | python3 -I -c '
import ast, sys
raw = sys.stdin.read().strip().removeprefix("@as ")
uuids = [u for u in ast.literal_eval(raw) if u != sys.argv[2]]
if sys.argv[1] == "add":
    uuids.append(sys.argv[2])
print(str(uuids))' "$1" "$UUID"
}

case "${1:-}" in
  install)
    mkdir -p "$(dirname "$LINK")"
    ln -sfn "$SRC" "$LINK"
    # Enabling through the Shell works only once it knows the extension; else record it for next login.
    if gnome-extensions enable "$UUID" 2>/dev/null; then
      echo "installed and enabled"
    else
      gsettings set org.gnome.shell enabled-extensions "$(edit_enabled add)"
      echo "installed; log out and back in to load it"
    fi
    ;;
  uninstall)
    gnome-extensions disable "$UUID" 2>/dev/null || true
    gsettings set org.gnome.shell enabled-extensions "$(edit_enabled remove)"
    rm -f "$LINK"
    echo "removed"
    ;;
  *)
    echo "usage: $0 install | uninstall" >&2
    exit 2
    ;;
esac
