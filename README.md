# Jaco desktop

The desktop sibling of [Jaco](https://github.com/PierreBou91/jaco), the offline speech-to-text app for
Android: speak, and the text appears in the focused field of any app. Fully offline. Rust, sherpa-onnx.

Phase 1, done on 2026-11-28: dictation on Linux (GNOME on Wayland, through an IBus input method),
from a keyboard shortcut or a top bar button, dictations of any length, several models measured.
See `docs/plan-phase1.md` and `docs/plan-step3.md`; what was measured and decided is in `docs/`.

Since then (`docs/plan-next.md`): the daemon starts at login, live text while you speak, a settings
window, a `.deb` package. Next, Windows and macOS (research first: `docs/research-macos.md`).
Coding agents: start with `AGENTS.md`.

## Layout

| Path | What |
|---|---|
| `crates/jaco-core` | Audio in, sentence cutting (Silero VAD), model catalog, transcription, settings, sounds, WER. No platform-specific code. |
| `crates/jaco-daemon` | The dictation daemon: D-Bus `Toggle`, records, transcribes, types (IBus). |
| `crates/jaco-cli` | The `jaco` command, to try and measure models, and run the daemon. |
| `crates/jaco-settings` | The settings window (GPUI with gpui-kit). |
| `scripts/fetch-gpu-libs.sh` | Fetches the CUDA build and NVIDIA libraries for the GPU. |
| `scripts/gnome-shortcut.sh` | Adds or removes the GNOME keyboard shortcut. |
| `gnome-extension/` | The top bar microphone button (GNOME Shell extension). |
| `scripts/gnome-extension.sh` | Installs or removes that extension. |
| `scripts/nested-shell.sh` | Tries the extension in a nested GNOME window (needs `mutter-dev-bin`). |
| `scripts/fetch-models.sh` | Downloads models (wraps `jaco fetch`), pinned by commit and SHA-256. |
| `scripts/bench.sh` | Compares models on the FLEURS test clips (WER and speed). |
| `scripts/compare.sh` | Replays one of your recordings through several models. |
| `assets/`, `third_party/` | Silero VAD (built into the daemon), the Inter font (built into the window), their licences. |
| `docs/` | Plans, decisions, measurements, desktop integration notes, backlog. |

## Install (Ubuntu, a package)

```sh
./scripts/install-deb.sh                      # from this repository: build, install or upgrade, restart
sudo apt install ./jaco_<version>_amd64.deb   # a package built elsewhere (./scripts/build-deb.sh)
```

Each build has its own increasing version (`0.1.0+git<commits>.<commit>`), so installing a newer
one upgrades the installed one. `install-deb.sh` also restarts the daemon; a changed top bar button
updates after the next login.

Then open "Jaco" in Activities: its "Set up" section downloads a model (and, with an NVIDIA card,
NVIDIA's libraries), sets the keyboard shortcut and enables the top bar button (visible after the
next login). The daemon starts at every login. `sudo apt remove jaco` removes it; models and
settings stay in `~/.local/share/jaco` and `~/.config/jaco`.

## Build

CPU only (works anywhere):

```sh
cargo build --release
```

With an NVIDIA GPU (driver 580 or newer):

```sh
./scripts/fetch-gpu-libs.sh                       # once, about 1.75 GB, into ~/.local/share/jaco/gpu-libs
cp .cargo/config.toml.example .cargo/config.toml  # then replace /home/YOU with your home folder
cargo build --release
```

When switching between the CPU and the GPU build, also run `cargo clean -p sherpa-onnx-sys --release`
first: the crate copies its libraries next to the binary only when it rebuilds.

## Try it

Models are sherpa-onnx packages in `~/.local/share/jaco/models` (the `models_dir` setting, or
`$JACO_MODELS_DIR`, changes it):

```sh
./target/release/jaco fetch                   # the default, Parakeet v3 fp32 (2.5 GB, for the GPU)
./target/release/jaco fetch parakeet-v3       # the phone's model (640 MB, int8, for the CPU)
./target/release/jaco models                  # all models, what is on disk, what can be fetched
```

Each download is pinned by commit, every file checked by size and SHA-256
(`crates/jaco-core/src/models.rs`); `scripts/fetch-models.sh` does the same.

```sh
./target/release/jaco models                                  # what is known and on disk
./target/release/jaco listen                                  # Parakeet int8 on the CPU: speak, press Enter
./target/release/jaco listen -m parakeet-v3-fp32 -p cuda      # the default model, on the GPU
./target/release/jaco transcribe --vad recording.wav          # a file, cut at the pauses like the daemon
```

A `.txt` next to a WAV (what was said) gives the WER. `-p cuda` stops with an error if the GPU is
not really used; `--debug` shows ONNX Runtime's own logs. Measuring models: `scripts/bench.sh`
(needs the FLEURS test clips, see `docs/measurements.md`).

## Dictate into any app (Linux, GNOME)

```sh
./scripts/autostart.sh install                # once: the daemon starts at every login (systemd user service)
./scripts/gnome-shortcut.sh install           # once: Super+Alt+Space toggles dictation
journalctl --user -u jaco -f                  # its log; ./scripts/autostart.sh restart after a rebuild
```

`./scripts/autostart.sh uninstall` and `./scripts/gnome-shortcut.sh uninstall` remove them. To run
the daemon in a terminal instead (`./target/release/jaco daemon`), stop the service first: a
second daemon refuses to start.

The settings file is written with the defaults at the first start: Parakeet v3 at full precision
on the GPU (`./scripts/fetch-models.sh parakeet-v3-fp32` downloads it), language detected on each
sentence. Edit it and restart the daemon to change model; `-m`, `-p`, `-l` override it for one run.
Without an NVIDIA GPU: `provider = "cpu"` and `model = "parakeet-v3"` (the phone's int8 model).

Focus a text field, press `Super+Alt+Space`, speak, press it again. While you speak, the sentence
you are saying appears in the field, underlined (provisional, corrected as you go); each sentence
becomes normal text when you pause after it, the last one at the stop. `live_text = false` in the settings types at the stop only.
Dictations of any length work: sentences are cut at your pauses and transcribed while you speak.
A space is added when the new text would run on from what is before the cursor.
`--save-audio` keeps each dictation's audio in `~/.local/share/jaco/recordings`, to compare models
on your own voice with `./scripts/compare.sh`.
The daemon logs each step and its timings (never the text itself). It plays a short
rising tone at the start, a falling one at the stop, a low one on error (`--no-sounds` to silence).

The top bar button shows the state and toggles on click:

```sh
./scripts/gnome-extension.sh install          # once, then log out and back in (Wayland loads it at login)
./scripts/gnome-extension.sh uninstall
```

White: idle. Orange: listening. Pulsing orange: transcribing. Red for 5 s: nothing was typed, the
reason shows under the icon. Dimmed: the daemon is not running.

Testing without speaking: `JACO_TEST_MIC=file.wav ./target/release/jaco daemon` plays a WAV file
as the microphone. To type a given text into an app (accents...), focus it within 3 seconds:

```sh
sleep 3; gdbus call --session --dest dev.pbou.Jaco --object-path /dev/pbou/Jaco \
  --method dev.pbou.Jaco.TypeText "Ça marche : l'élève a reçu 3 € à Noël."
```

How it works and what was tested: `docs/desktop-integration.md`.

## Settings window

```sh
./scripts/desktop-entry.sh install            # once: "Jaco" in Activities opens it
./target/release/jaco-settings                # or directly
```

One page: the model (measured errors and speed, download for those not on this computer), GPU or
CPU, language, live text, sounds, the shortcut, keeping recordings, and the window's language
(English or French, the system's by default). Changes apply at once: written to the settings file,
then the daemon starts again with them. A right click on the top bar button opens it too (after a
login, once the extension is updated). Building it needs `libxkbcommon-dev libxkbcommon-x11-dev
libfontconfig-dev libfreetype-dev libx11-xcb-dev`.

## Licences

Copyright 2026 Pierre Bouriat. The code of this repository is under the [Apache License 2.0](LICENSE): use,
change and redistribute it freely, keeping the licence and the [NOTICE](NOTICE) file. It also grants the patent
rights needed to use the code.

Third-party files committed here keep their own licences (texts in `third_party/licenses/`):

| Files | Origin | Licence |
|---|---|---|
| `assets/vad/silero_vad.onnx` | Silero VAD, Silero Team (the phone app's file) | MIT (`Silero-VAD-MIT.txt`) |
| `third_party/licenses/` | Licence texts shipped in the package: sherpa-onnx (Apache 2.0), ONNX Runtime (MIT, with its third-party notices) | |
| `assets/fonts/inter_*.ttf` | Inter, Rasmus Andersson (the phone app's files) | SIL Open Font License 1.1 (`Inter-OFL.txt`) |

The package also carries sherpa-onnx's and ONNX Runtime's libraries (their licences in
`/usr/share/doc/jaco/copyright`). Dependencies fetched at build time keep their own licences:
sherpa-onnx (Apache 2.0), ONNX Runtime inside it (MIT), and Rust crates under MIT, Apache 2.0 or ISC
(cpal, zbus, clap, anyhow, ctrlc, libloading, serde, toml, toml_edit, ureq, sha2), and GPUI with
longbridge's gpui-kit for the window (Apache 2.0). `scripts/fetch-gpu-libs.sh` downloads NVIDIA's CUDA and
cuDNN libraries to your own machine; they are under NVIDIA's licence terms and are not redistributed
here. Models are not in this repository; each keeps its own licence (the default, NVIDIA Parakeet v3:
CC-BY-4.0). The FLEURS test clips (Google, CC-BY-4.0) are downloaded, not committed.

The design notes of Canonical's Myna (AGPL-3.0) informed the IBus integration; no Myna code is used
(see `docs/desktop-integration.md`).
