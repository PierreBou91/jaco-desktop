# Desktop integration (Linux, GNOME on Wayland)

How Jaco gets text into the focused field of another app, what we learned, and where it was tested.

## How it works

1. A GNOME custom shortcut (`Super+Alt+Space`, installed by `scripts/gnome-shortcut.sh`) runs
   `gdbus call --session --dest dev.pbou.Jaco --object-path /dev/pbou/Jaco --method dev.pbou.Jaco.Toggle`.
2. The daemon (`jaco daemon`) keeps the model loaded. The first `Toggle` starts recording, the second
   stops it and transcribes.
3. Delivery (`crates/jaco-daemon/src/sink/ibus.rs`): the daemon is an IBus input method engine named
   `jaco`, registered at runtime over IBus's own D-Bus (no component file installed anywhere). It
   notes the current global engine (your layout, e.g. `xkb:us:alt-intl:eng`), makes `jaco` global,
   waits for IBus to focus it on the field, refuses password fields, commits the text as one UTF-8
   string, and makes your engine global again.

Jaco switches engines only around the commit, not for the whole dictation (Myna switches at the
start). Simpler, and your layout is never replaced while you speak. Costs: a password field is refused
only at the stop, and if focus moves to another field mid-dictation, the text goes there.

## Lessons taken from Myna's design notes

Canonical's Myna (`client/.kb/desktop-integration.md` and `platform-layer.md`, AGPL-3.0: read, not
copied) solved the same problem on Ubuntu 26.04. What applies to us, in our words:

- **Serve before registering.** IBus asks our process for the engine (`Factory.CreateEngine`) when we
  switch to it. The factory and engine objects must already answer, or the switch waits 15 s and fails.
- **Remember the previous engine, never our own.** Restore it afterwards. Before committing, check
  `jaco` is still global: GNOME Shell re-applies its input source when IBus restarts, and the user can
  switch mid-dictation.
- **Match the real engine's interface exactly.** IBus ignores error replies, so a wrong declaration
  fails silently. Checked against the running `ibus-engine-simple`: `FocusId` and
  `ActiveSurroundingText` answer plain booleans (though declared `(b)`), `ContentType (uu)` is
  write-only.
- **Engine calls in order.** zbus handles each call in its own task by default; focus calls must not
  overtake each other, so the engine interface is dispatched one call at a time.
- **No subscription to ibus-daemon's signals with zbus.** Older IBus (before 1.5.31) broadcasts from
  a non-unique name and zbus panics on it. We have 1.5.34, but there is no need to listen anyway.
- **Password fields.** IBus tells the engine the field's purpose and hints by setting `ContentType`
  right after focusing it. Secure: purpose PASSWORD (8) or PIN (9), or the HIDDEN_TEXT hint (1 << 12).
  GNOME sends PIN fields as hidden text. PRIVATE alone is not secure (browsers set it in private windows).
- **A held shortcut repeats its command.** GNOME runs it again after 500 ms, then every 30 ms. Jaco
  ignores a `Toggle` within 800 ms of the previous one. Limit: a stop pressed under 0.8 s after the
  start is ignored.
- **Focus blips** from the shortcut's key grab are an X11 effect (Myna measured them on Xubuntu).
  Not expected on GNOME Wayland, where the compositor handles the shortcut: to verify.
- **Our exit drops the user's input method.** When a component registered at runtime goes away,
  ibus-daemon looks for the current global engine among runtime-registered engines only; the xkb
  layouts are not among them, so it leaves no global engine at all (seen here: `ibus engine` said
  "No engine is set" after the daemon exited). Myna saw it on Plasma; it happens on GNOME too. On a
  clean exit (Ctrl+C, SIGTERM) Jaco disconnects, waits for IBus to drop the engine, and sets it again.
  After a crash it stays unset: `Super+Space` or `ibus engine xkb:us:alt-intl:eng` brings it back.
- Myna's later concerns are not in phase 1: live preedit text, a space between two dictations
  (needs the text around the cursor), sounds, a status pill, Plasma and Xfce.

## Measured

2026-11-28, IBus 1.5.34, GNOME 50.1 Wayland. Test with a private IBus field of our own (a Python
input context), so nothing was typed into real apps:

- `"Ça marche : l'élève a reçu 3 € à Noël, naïve œuvre."` arrived exactly.
- A field set to purpose PASSWORD: refused ("the focused field is a password field"), nothing typed.
- Your input source was `xkb:us:alt-intl:eng` before and after every delivery.
- Delivery cost: engine switch 1 to 8 ms, then a fixed 50 ms wait for the content type, restore about
  1 ms. So about 60 ms added to the stop-to-text time.
- Clean exit: input source `xkb:us:alt-intl:eng` kept (before the fix: none left).
- Six `Toggle` calls 30 ms apart (a held key) started one recording; the stop 2.9 s later worked.
  Quiet room: "no speech", nothing typed.

## App test matrix

Dictate (or use `TypeText`, see README) into each, with French accents. To fill in.

| App | Toolkit | Result | Notes |
|---|---|---|---|
| GNOME Text Editor | GTK4 | | |
| Firefox | GTK3 | | |
| VS Code | Electron | | |
| GNOME Terminal or Ptyxis | VTE | | |
| A Qt app | Qt | | |
| A Flatpak app | | | |
| A password field (e.g. Firefox login) | | must refuse | |
