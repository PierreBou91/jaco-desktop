# Step 3 plan: knowing that Jaco is listening

Status: approved on 2026-11-28 with the recommended answers to Q1 to Q3. Done the same day.

Problem (Pierre, 2026-11-28): while dictating, nothing shows that Jaco is recording, so you are never
sure it hears you. Two answers, built together: a microphone button in the top bar that shows the
state (and toggles on click), and optional start and stop sounds. Live text stays for after phase 1.

## 1. The daemon publishes a richer state

Already there: the `State` property on `dev.pbou.Jaco` ("idle", "recording", "transcribing"), with
change signals. Added:

- "error" for 2 seconds (5 after the first test: too short to read) when a dictation ends without text being typed (password field, no field
  focused, IBus refused), then back to "idle". A `LastMessage` property says why, for the tooltip.
- "no speech" is not an error: back to "idle" directly (it could become a short flash later).

## 2. The top bar button (a GNOME Shell extension)

In `gnome-extension/jaco@pbou.dev/` (JavaScript, GNOME 50 module format), about 150 lines:

- A microphone icon in the top bar, next to the system icons.
- Look per state (see Q1 for colours):
  - daemon not running: dimmed icon, tooltip "Jaco is not running";
  - idle: plain white microphone;
  - recording: coloured microphone;
  - transcribing: the same colour, pulsing;
  - error: red for 2 seconds (5 after the first test), tooltip with the reason.
- Left click: `Toggle`, the same call as the shortcut. No menu (a menu would take keyboard focus).
- It follows the daemon by watching its D-Bus name and the `State` changes, so it updates whether the
  dictation was started by the shortcut or by the click.
- **The main question to answer:** does a click on the button take keyboard focus away from the text
  field? If it does, the text cannot land there. Tested in GNOME Text Editor, Firefox and Herdr.

Install: a link from `~/.local/share/gnome-shell/extensions/jaco@pbou.dev` to the repo folder, then
`gnome-extensions enable jaco@pbou.dev`. Undo: `gnome-extensions disable jaco@pbou.dev` and delete the
link. **On Wayland, GNOME Shell only discovers a new extension, or reloads a changed one, at login**:
so a logout and login after installing, and after each change (see Q3).

## 3. Optional sounds

- A short rising tone when recording starts, a falling one when it stops, a low double tone on error.
- Synthesised by the daemon itself (a few lines of Rust, played through `cpal`, which we already use):
  no sound files, so no licence question.
- The start tone plays while the microphone opens. Check that it does not end up in the transcript.
- On or off with a daemon option, `--sounds` (the config file comes in step 4). Default: see Q2.

## Order of work

1. Daemon: "error" state, `LastMessage`, sounds. Testable at once with the shortcut (about 1 hour).
2. Extension, then install, then a logout and login, then the focus test (1 to 2 hours, more if it
   needs fixes, each fix costing a re-login).
3. Results in `docs/desktop-integration.md`.

## Not in this step

Live text, a menu (model choice, settings), the daemon starting by itself at login (a systemd user
service: worth doing soon, separate decision), packaging the extension.

## Questions for Pierre

- Q1. Colour while recording: Jaco's orange `#FF8A4C` (the brand, and it leaves red free for errors),
  or red (the universal recording colour, but then the error state needs another sign).
  Recommended: orange.
- Q2. Sounds on or off by default? Recommended: on while you try it, then you decide.
- Q3. How to develop the extension? GNOME's nested test shell (`gnome-shell --devkit`) would let me
  test it in a window without logging you out, but it needs the `mutter-dev-bin` package
  (`sudo apt install mutter-dev-bin`, undo with `sudo apt remove mutter-dev-bin`).
  Recommended: install it, use the nested shell while building, and do one real logout at the end
  for the focus test (the nested shell cannot answer that question honestly). Without it, each
  change costs you a logout.
