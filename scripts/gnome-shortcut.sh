#!/usr/bin/env bash
# Adds (or removes) a GNOME custom keyboard shortcut that toggles Jaco dictation.
#   ./scripts/gnome-shortcut.sh install [ACCELERATOR]   (default <Super><Alt>space)
#   ./scripts/gnome-shortcut.sh uninstall
# Touches only GNOME's custom-keybindings list and Jaco's own entry in it; other custom shortcuts stay.
set -euo pipefail

SCHEMA=org.gnome.settings-daemon.plugins.media-keys
ENTRY=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/jaco/
COMMAND='gdbus call --session --dest dev.pbou.Jaco --object-path /dev/pbou/Jaco --method dev.pbou.Jaco.Toggle'

# Prints the custom-keybindings list with ENTRY added (add) or removed (remove).
edit_list() {
  gsettings get "$SCHEMA" custom-keybindings | python3 -I -c '
import ast, sys
raw = sys.stdin.read().strip().removeprefix("@as ")
paths = [p for p in ast.literal_eval(raw) if p != sys.argv[2]]
if sys.argv[1] == "add":
    paths.append(sys.argv[2])
print(str(paths))' "$1" "$ENTRY"
}

case "${1:-}" in
  install)
    binding="${2:-<Super><Alt>space}"
    gsettings set "$SCHEMA.custom-keybinding:$ENTRY" name 'Jaco dictation'
    gsettings set "$SCHEMA.custom-keybinding:$ENTRY" command "$COMMAND"
    gsettings set "$SCHEMA.custom-keybinding:$ENTRY" binding "$binding"
    gsettings set "$SCHEMA" custom-keybindings "$(edit_list add)"
    echo "installed: $binding runs: $COMMAND"
    ;;
  uninstall)
    gsettings set "$SCHEMA" custom-keybindings "$(edit_list remove)"
    gsettings reset-recursively "$SCHEMA.custom-keybinding:$ENTRY"
    echo "removed"
    ;;
  *)
    echo "usage: $0 install [ACCELERATOR] | uninstall" >&2
    exit 2
    ;;
esac
