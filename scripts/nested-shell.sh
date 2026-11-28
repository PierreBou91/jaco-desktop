#!/usr/bin/env bash
# Runs a nested GNOME Shell in a window, to try the top bar extension without logging out.
# Kept apart from your session: its own session bus, the IBus daemon the nested shell starts for its
# own display, and a Jaco daemon of its own on both (sounds on). Apps opened inside the window type
# through that IBus. Needs mutter-dev-bin (the viewer window) and a built ./target/release/jaco.
# Close the window to end it. Arguments go to `jaco daemon` (e.g. -m cohere-2b -l fr).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUSDIR="$HOME/.config/ibus/bus"

# Address files that are new or different since the copy in $1/bus-before.
changed_files() {
  for f in "$BUSDIR"/*; do
    cmp -s "$f" "$1/bus-before/$(basename "$f")" || basename "$f"
  done
}

if [ "${1:-}" = "--inside" ]; then
  # Runs on the nested session's private bus (started below by dbus-run-session).
  RUN="$2"
  shift 2
  unset IBUS_ADDRESS
  gnome-shell --devkit --wayland 2>&1 | grep --line-buffered -v "St-CRITICAL" | sed -u "s/^/[nested shell] /" &

  # The nested shell starts an IBus daemon for its own display, which writes an address file:
  # a new one, or a stale one from an earlier run rewritten.
  new=""
  for _ in $(seq 100); do
    # Never your session's own files ($WAYLAND_DISPLAY and $DISPLAY here are still yours).
    new="$(changed_files "$RUN" | grep -v -e "-unix-${WAYLAND_DISPLAY:-none}\$" -e "-unix-${DISPLAY#:}\$" | head -1 || true)"
    [ -n "$new" ] && break
    sleep 0.2
  done
  if [ -z "$new" ]; then
    echo "[nested] the nested shell started no IBus daemon" >&2
    exit 1
  fi
  # The file is named <machine id>-unix-<display>. Giving the daemon that display makes
  # `ibus address` find the nested IBus, even after the nested shell restarts it.
  display="${new#*-unix-}"
  echo "$new" > "$RUN/nested-file"
  echo "[nested] IBus of the nested session: display $display"
  WAYLAND_DISPLAY="$display" "$ROOT/target/release/jaco" daemon "$@" > >(sed -u "s/^/[nested daemon] /") 2>&1 &
  JACO_PID=$!

  # Run until the nested shell exits (window closed).
  sleep 2
  while gdbus introspect --session --dest org.gnome.Shell --object-path /org/gnome/Shell >/dev/null 2>&1; do
    sleep 1
  done
  kill -INT "$JACO_PID" 2>/dev/null || true
  sleep 1
  exit 0
fi

RUN="$(mktemp -d "${TMPDIR:-/tmp}/jaco-nested.XXXXXX")"
# ibus-daemon writes its address in $BUSDIR, named after the display. Keep a copy: it finds the
# nested session's new file, and checks that your session's files are untouched afterwards.
cp -a "$BUSDIR" "$RUN/bus-before"

dbus-run-session -- "$0" --inside "$RUN" "$@" || true

# Undo what the nested session's IBus wrote, and only that: its own display's file. Never touch
# another one: your session's IBus may have restarted meanwhile and rewritten its file legitimately.
if [ -s "$RUN/nested-file" ]; then
  f="$(cat "$RUN/nested-file")"
  if [ -e "$RUN/bus-before/$f" ]; then cp -a "$RUN/bus-before/$f" "$BUSDIR/$f"; else rm -f "$BUSDIR/$f"; fi
fi
left="$(changed_files "$RUN")"
if [ -z "$left" ]; then
  echo "your IBus address files are unchanged"
else
  echo "note: these IBus address files changed during the run (not by this script, left as they are):" >&2
  echo "$left" >&2
fi
