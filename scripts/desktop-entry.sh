#!/usr/bin/env bash
# Adds (or removes) "Jaco" to GNOME's Activities: it opens the settings window. The top bar
# button's right click opens it through this entry too.
#   ./scripts/desktop-entry.sh install | uninstall
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FILE="${XDG_DATA_HOME:-$HOME/.local/share}/applications/dev.pbou.Jaco.Settings.desktop"
case "${1:-}" in
  install)
    [ -x "$ROOT/target/release/jaco-settings" ] || { echo "build first: cargo build --release" >&2; exit 1; }
    mkdir -p "$(dirname "$FILE")"
    cat > "$FILE" <<EOF2
[Desktop Entry]
Type=Application
Name=Jaco
GenericName=Dictation settings
Name[fr]=Jaco
GenericName[fr]=Réglages de la dictée
Comment=Offline speech to text: model, language, live text, shortcut
Comment[fr]=Dictée hors ligne : modèle, langue, texte en direct, raccourci
Exec=$ROOT/target/release/jaco-settings
Icon=audio-input-microphone
Categories=Utility;Accessibility;
Keywords=dictation;speech;voice;dictée;voix;
StartupWMClass=dev.pbou.Jaco.Settings
EOF2
    echo "installed: $FILE"
    ;;
  uninstall)
    rm -f "$FILE"
    echo "removed"
    ;;
  *)
    echo "usage: $0 install | uninstall" >&2
    exit 2
    ;;
esac
