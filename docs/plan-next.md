# Jaco desktop: next steps after phase 1

Status: approved on 2026-11-28 with the recommended answers to Q1 to Q3 (Q4 left for step D).
Steps A to D done (2026-11-28 and 29); step E (Windows, then macOS) not started, macOS research
note written (`research-macos.md`, 2026-12-04).

Phase 1 is done: dictation into any app on GNOME, from a shortcut or a top bar button, dictations of
any length, Parakeet v3 fp32 on the GPU by default. Below, the next steps in the order I recommend.
Each one ends with something you can try. Effort is in evenings like today's.

## Step A: everyday comfort (one evening)

Small things that make Jaco usable all day without thinking about it.

1. **The daemon starts at login**, so no terminal has to stay open: a systemd user service
   (`~/.config/systemd/user/jaco.service`), installed and removed by a script, logs readable with
   `journalctl --user -u jaco`. A change to your desktop: see Q2.
2. **Live and replay must cut the same way.** In your test, the live dictation lost a word ("dis")
   that the replay kept. Find why and fix it, with a test that replays a recording through the live
   path.
3. **No stray full stops and capitals at pauses** ("ce que je dis. même avec"). When a piece ends
   because you paused, not because the sentence ended, join it to the next one: decided from the
   punctuation the model put and the length of the pause. Measured on your saved recording and on
   FLEURS, kept only if it does not add errors.
4. **A space between two dictations** typed one after the other into the same field: IBus can tell
   the engine the character before the cursor ("surrounding text", Myna does it); add a space when
   that character is a letter or punctuation.

## Step B: live text while you speak (two evenings)

The real answer to "is it hearing me?": the words appear in the field as you speak, underlined
(provisional, "preedit" text), and become normal text at the stop.

- Every half second, the sentence being spoken is transcribed again and shown underlined; when you
  pause, it is final. Parakeet fp32 takes about 0.15 s for a 15 s sentence, so it keeps up easily.
- The IBus engine then stays active for the whole dictation (it is switched only around the commit
  today): this reverses a phase 1 decision, see Q3.
- Tested in GNOME Text Editor, Firefox, Herdr, VS Code. Some apps handle preedit text badly; for
  those, a setting turns live text off and Jaco types at the stop as now.
- The phone app already does this ("simulated streaming", `LiveTranscriber.kt`): port its logic.

## Step C: a settings window (two or three evenings)

A real window instead of editing `config.toml`, built with GPUI like the Herdr app, in Jaco's look
(dark theme, orange `#FF8A4C` on `#131211`, Inter), English and French.

- Choose the model, with a download manager: each model pinned by commit, size and SHA-256 (the
  phone's rule), progress shown, and its measured accuracy and speed next to it.
- Language, sounds, live text on or off, the keyboard shortcut.
- Opened from the top bar button (a right click or a small menu).
- First, an hour reading Herdr's GPUI kit (`~/.config/herdr-app/`) to reuse its patterns.

## Step D: install without Cargo (one or two evenings)

So that Jaco can be installed on another Linux machine, a laptop included, without building it.

- A package with the binary, the sherpa-onnx libraries, the GNOME extension, the shortcut and the
  login service; models downloaded at first start.
- The GPU libraries are 1.2 GB: offered as an optional download rather than in the package.
- Format to choose (Q4). Flatpak's sandbox makes an IBus engine hard, so a `.deb` or a plain archive
  with an install script is more likely.

## Step E: Windows, then macOS (research first)

The code is ready for it (only `sink/` and `control.rs` are Linux-specific), but each system types
text differently:

- Windows: a Text Services Framework input method (the clean route, like IBus) or Unicode keyboard
  events (simpler); CUDA works there too.
- macOS: an Input Method Kit input method, or the accessibility API; no CUDA (CPU or Core ML).
- First a short research note with options and a recommendation, as for Linux.

## Not planned unless you want it

- Voice commands ("new line", "delete that").
- Sync with the phone (history, settings).
- More models (Canary 1B v2 with spoken language detection, Qwen3-ASR 1.7B): in `backlog.md`.

## Questions for Pierre

- Q1. This order (A, B, C, D, E)? Recommended: yes. Live text (B) before the window (C), because it
  changes daily use the most and the window will need its on/off setting anyway.
- Q2. For step A: may the daemon start at your login through a systemd user service? It writes one
  file in `~/.config/systemd/user/`; `systemctl --user disable --now jaco` and deleting the file undo
  it. Recommended: yes.
- Q3. For step B: OK to keep the IBus engine active during the whole dictation (needed for live
  text)? Your keyboard layout keeps working meanwhile (the engine passes keys through), which we
  will check. Recommended: yes.
- Q4. For step D, later: which install format matters to you (a `.deb` for Ubuntu, an archive with a
  script, Flatpak)? No need to answer now.
