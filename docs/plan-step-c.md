# Step C plan: a settings window

Status: approved on 2026-11-28 with the recommended answers to Q1 to Q5. Built the same day (see
`decisions.md`; the top bar button opens the window on right click, without a menu).

A real window instead of editing `~/.config/jaco/config.toml`, in Jaco's look (dark, orange
`#FF8A4C` on `#131211`, Inter), English and French.

## What it looks like (one page)

```
+------------------------------------------------------------------------+
|  Jaco                                                   Ready  (o)     |
|                                                                        |
|  MODEL                                                                 |
|  (o) Parakeet v3, full precision   GPU   5.8 % errors   0.1 s   On disk|
|  ( ) Parakeet v3, compact (phone)  CPU   7.2 % errors   0.3 s   On disk|
|  ( ) Whisper large-v3              GPU   4.8 % errors   0.7 s  [Get 6 GB]
|  ( ) Canary 1B v2                  GPU   5.0 % errors   0.3 s  [Get 2 GB]
|      errors: measured on French and English; time: for 10 s of speech  |
|  Runs on        [ GPU | CPU ]                                          |
|  Language       [ Detect automatically   v ]                           |
|                                                                        |
|  DICTATION                                                             |
|  Live text      [on ]   words appear while you speak                   |
|  Sounds         [on ]   start, stop, error                             |
|  Shortcut       Super+Alt+Space                          [ Change ]    |
|  Keep recordings[off]   to compare models on your voice                |
|                                                                        |
|  Window language [ English v ]                                         |
+------------------------------------------------------------------------+
```

- The header shows the daemon's state (the same as the top bar button) and the model loaded.
- Choosing a model on disk switches to it at once (the daemon reloads, about 1 to 6 s, the header
  says "Loading"). A model not on disk shows its size and a download button; the download is
  pinned by commit, size and SHA-256 (the phone's rule), with a progress bar, and can be cancelled.
- The numbers are the ones measured in `docs/measurements.md`; only measured models are listed.
- "Language" lists only what the chosen model accepts (Canary must be told; Parakeet and Whisper
  detect).

## How it is built

- A new crate, `crates/jaco-settings`, a binary `jaco-settings`: GPUI through longbridge's
  `gpui-kit` 0.11 (Apache 2.0, the component library Herdr's mods are built on: buttons, switches,
  selects, progress bars). Inter is bundled (OFL, the phone app's files).
- It edits `config.toml` keeping its comments, and asks the daemon to reload through a new D-Bus
  method (`Reload`), so the window and the daemon stay separate programs.
- The model catalog with pinned hashes moves from `scripts/fetch-models.sh` into `jaco-core`, so the
  window, the daemon and the script share it; downloads are done in Rust, checked as they arrive.
- The shortcut is read from and written to GNOME's settings (what `gnome-shortcut.sh` does).
- Opened from the top bar button (right click, a "Settings" item) and from an app launcher entry
  "Jaco" in Activities (see Q2).
- Order: (1) a hello window, to check GPUI builds and opens on this machine (needs the packages
  below); (2) the page with real settings; (3) downloads; (4) opening it from the button; (5) French.

## Before building: packages to install

GPUI compiles against five development libraries that are missing here. In your terminal:

```sh
sudo apt install libxkbcommon-dev libxkbcommon-x11-dev libfontconfig-dev libfreetype-dev libx11-xcb-dev
```

Undo: `sudo apt remove` with the same names. They only add header files for compiling.

## Questions for Pierre

- Q1. One page as above, or tabs (Model, Dictation)? Recommended: one page; it all fits.
- Q2. Also an app launcher entry "Jaco" in Activities (a file in `~/.local/share/applications`,
  easy to delete)? Recommended: yes, besides the top bar button's menu.
- Q3. Changes apply at once (no Save button)? Recommended: yes, as GNOME's own settings do.
- Q4. Change the shortcut from the window? Recommended: yes (it writes the same GNOME setting as
  the script).
- Q5. Window language: follow the system's (French or English), with the menu to override?
  Recommended: yes.
