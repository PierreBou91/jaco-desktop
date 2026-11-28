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

With live text on (the default since plan-next step B), the engine is global for the whole
dictation: switched at the start (once the recording has started, so no word is lost), password
fields refused right then, provisional text shown while speaking, the final text committed and the
user's engine given back at the stop. With live text off, the engine is switched only around the
commit, as in phase 1. If focus moves to another field mid-dictation, the text goes there.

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

## Top bar button (step 3)

`gnome-extension/jaco@pbou.dev/`, installed with `scripts/gnome-extension.sh install` (a link in
`~/.local/share/gnome-shell/extensions`, enabled in `org.gnome.shell enabled-extensions`). It watches
`dev.pbou.Jaco`'s `State` and `LastMessage`: dimmed when the daemon is not running, white when idle,
orange `#FF8A4C` while recording, pulsing orange while transcribing, red for 5 s on error with the
reason under the icon. A click calls `Toggle`; no menu, `can_focus` false.

Tried first in a nested GNOME Shell (`scripts/nested-shell.sh`, needs `mutter-dev-bin`), 2026-11-28:
every state looked right to Pierre, a dictation by clicking typed into the nested Text Editor, and
the error showed "no text field has focus". The real session answered the focus question (below).

Real session, after a re-login (2026-11-28): the button and the shortcut typed into GNOME Text
Editor, Firefox and Herdr; a click on the button does not take focus from the field. Only the very
first try (in Herdr) typed nothing, probably because the daemon was still loading its model: it took
its D-Bus name only once loaded, so a press then did nothing, silently. Now the daemon answers at once
and loads in the background ("loading" state, dimmed pulsing icon); a dictation started meanwhile is
typed once the model is ready (tested in the nested shell with Cohere, 5 s to load).

What the nested runs taught (fixed):
- **GNOME restarts ibus-daemon** (with `-r --xim`, e.g. when Xwayland starts): the new daemon listens
  at a new address. The daemon now asks `ibus address` at every connection and, when a delivery fails
  on the connection, reconnects and retries the same text once, so the dictation is not lost.
- **With no field focused, IBus focuses engines on an internal context, client "fake"**: a commit
  there reaches nothing but looked successful. "fake" now counts as no field.
- **Traps for testing on this desktop**: IBus runs as the systemd user unit
  `org.freedesktop.IBus.session.GNOME.service`, so `ibus restart` restarts the real session's IBus
  whatever the environment says. Stop a nested IBus by its PID instead. And only ever delete or
  restore the IBus address file your own test created: the session's own may have been rewritten
  legitimately in the meantime.

## Everyday comfort (plan-next step A, 2026-11-28)

- **Starts at login**: `scripts/autostart.sh` installs `~/.config/systemd/user/jaco.service`, bound
  to `graphical-session.target` (GNOME exports `WAYLAND_DISPLAY` to the user manager by then, which
  `ibus address` needs), after `org.freedesktop.IBus.session.GNOME.service`, restarted on failure.
  A clean stop (SIGTERM) keeps the user's input method, as Ctrl+C does.
- **One daemon only**: zbus's default name request lets a newcomer replace the owner, which once left
  a terminal daemon running without its D-Bus name next to the service. The name is now requested
  without replacement, before IBus is touched: a second daemon that had registered with IBus and
  left made IBus switch the user's input source to the other daemon's `jaco` engine.
- **A space between dictations**: the engine now says `ActiveSurroundingText` true and keeps the
  character before the cursor (`SetSurroundingText`, sent by fields with the SURROUNDING_TEXT
  capability, waited for up to 150 ms). A space goes before the text after a letter, digit or
  punctuation; not after a space or an opening bracket or quote, not at the start, not before
  closing punctuation. Tested in a nested session with a private field ("Bonjour." gives
  " Ça marche"). ibus-daemon reads `ActiveSurroundingText` once per engine name and keeps it until it
  restarts, so on a running session it takes effect after the next login.

## Live text (plan-next step B, 2026-11-28)

- About every 0.5 s while Silero hears speech, the sentence being spoken is transcribed again and
  shown as the field's provisional text (`UpdatePreeditText`), cursor at the end, mode CLEAR
  (dropped, not committed, if focus leaves). Each finished sentence is typed as soon as it ends,
  so only the sentence being spoken is provisional: in Herdr, which draws provisional text on one
  line without wrapping, a whole dictation as provisional text ran off the edge (Pierre,
  2026-11-28). A sentence's final full stop is held back (shown, not typed) until the next sentence
  starts: a lowercase start drops it. Nothing typed is ever erased, so this works in fields that do
  not report the text around the cursor; the result is the same text as joining the sentences.
  At the stop: the last sentence and a held full stop are typed, the engine given back.
- Herdr's field: purpose 0 (free form), no hints, capabilities 0x9 (provisional text, focus), no
  text around the cursor. Nothing tells it apart as a terminal.
- The provisional text carries no attributes: on IBus 1.5.33 and 1.5.34 a non-empty attribute
  list corrupts GNOME Shell's memory and eventually crashes it (Myna's notes; fixed in IBus 1.5.35).
  The field draws its own underline.
- GNOME Shell's IBus manager only records the new global engine name; it does not switch back.
- No field focused at the start: no live text, the text is typed at the stop. Another input method
  taking over mid-dictation: typed at the stop the one-shot way.
- Tested end to end in a nested session with a private field and `JACO_TEST_MIC` (a WAV played as
  the microphone): first words 2 s after the start, an update every 0.55 s, the last ones corrected
  by context ("avant les années" to "avant les élections fédérales"); with 30 s and three
  sentences, each typed at its pause (13.0 s, 22.7 s), the last one at the stop, 100 ms after it.
- Pierre in Herdr (2026-11-28, before sentences were typed as they end): updates smooth, no
  flicker, no duplicates; GNOME's input source indicator does not change while dictating.
- Pierre in Herdr after the change (2026-11-28): each sentence becomes normal text at the pause,
  long dictations wrap, and typing on the keyboard during a dictation works.

## App test matrix

Dictate (or use `TypeText`, see README) into each, with French accents. To fill in.

| App | Toolkit | Result | Notes |
|---|---|---|---|
| Herdr (its terminal, running Claude Code) | GPUI | works, live text too | Pierre, 2026-11-28; no text around the cursor, so no automatic space between dictations |
| WhatsApp Web in Firefox | GTK3 | works | Pierre, 2026-11-28 |
| GNOME Text Editor | GTK4 | works | Pierre, 2026-11-28, shortcut and button |
| Firefox | GTK3 | works | Pierre, 2026-11-28 |
| VS Code | Electron | | |
| GNOME Terminal or Ptyxis | VTE | | |
| A Qt app | Qt | | |
| A Flatpak app | | | |
| A password field (e.g. Firefox login) | | must refuse | deferred (Pierre, 2026-11-28); refusal tested with a private IBus field only |
