#!/usr/bin/env bash
# Starts the Jaco daemon at every login, as a systemd user service (no terminal to keep open).
#   ./scripts/autostart.sh install     write ~/.config/systemd/user/jaco.service, enable and start it
#   ./scripts/autostart.sh uninstall   stop, disable and delete it
#   ./scripts/autostart.sh restart     after a rebuild (the running daemon keeps the old binary)
# Logs: journalctl --user -u jaco -f      Status: systemctl --user status jaco
# The service runs this repository's ./target/release/jaco with the settings of
# ~/.config/jaco/config.toml.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
UNIT="$UNIT_DIR/jaco.service"

case "${1:-}" in
  install)
    [ -x "$ROOT/target/release/jaco" ] || { echo "build first: cargo build --release" >&2; exit 1; }
    mkdir -p "$UNIT_DIR"
    cat > "$UNIT" <<EOF
[Unit]
Description=Jaco offline dictation daemon
Documentation=https://github.com/PierreBou91/jaco-desktop
# Within the graphical session: it needs the session's display, IBus and PipeWire.
PartOf=graphical-session.target
After=graphical-session.target org.freedesktop.IBus.session.GNOME.service

[Service]
ExecStart=$ROOT/target/release/jaco daemon
# IBus may not be up yet right at login: try again.
Restart=on-failure
RestartSec=5

[Install]
WantedBy=graphical-session.target
EOF
    systemctl --user daemon-reload
    systemctl --user enable --now jaco.service
    echo "installed: $UNIT (logs: journalctl --user -u jaco -f)"
    ;;
  uninstall)
    systemctl --user disable --now jaco.service 2>/dev/null || true
    rm -f "$UNIT"
    systemctl --user daemon-reload
    echo "removed"
    ;;
  restart)
    systemctl --user restart jaco.service
    echo "restarted"
    ;;
  *)
    echo "usage: $0 install | uninstall | restart" >&2
    exit 2
    ;;
esac
