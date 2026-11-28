# Jaco desktop

The desktop sibling of [Jaco](https://github.com/PierreBou91/jaco), the offline speech-to-text app for
Android: speak, and the text appears in the focused field of any app. Fully offline. Rust, sherpa-onnx.

Phase 1 (now): prove dictation on Linux (GNOME on Wayland, through an IBus input method).
See `docs/plan-phase1.md`.

## Layout

| Path | What |
|---|---|
| `crates/jaco-core` | Audio in, model catalog, transcription, WER. No platform-specific code. |
| `crates/jaco-daemon` | The dictation daemon: D-Bus `Toggle`, records, transcribes, types (IBus). |
| `crates/jaco-cli` | The `jaco` command, to try and measure models, and run the daemon. |
| `scripts/fetch-gpu-libs.sh` | Fetches the CUDA build and NVIDIA libraries for the GPU. |
| `scripts/gnome-shortcut.sh` | Adds or removes the GNOME keyboard shortcut. |
| `gnome-extension/` | The top bar microphone button (GNOME Shell extension). |
| `scripts/gnome-extension.sh` | Installs or removes that extension. |
| `scripts/nested-shell.sh` | Tries the extension in a nested GNOME window (needs `mutter-dev-bin`). |
| `docs/` | Plan, decisions, measurements. |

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

Models are sherpa-onnx packages in `~/models/stt` (or `$JACO_MODELS_DIR`).

```sh
./target/release/jaco models                                  # what is known and on disk
./target/release/jaco listen                                  # speak, press Enter, read the text
./target/release/jaco listen -m cohere-2b -l fr -p cuda       # another model, on the GPU
./target/release/jaco transcribe ~/models/stt/fleurs/sub/fleurs-0*.wav   # files; a .txt beside gives a WER
```

`-p cuda` stops with an error if the GPU is not really used. `--debug` shows ONNX Runtime's own logs.

## Dictate into any app (Linux, GNOME)

```sh
./target/release/jaco daemon                  # keep it running; same -m/-p/-l options as above
./scripts/gnome-shortcut.sh install           # once: Super+Alt+Space toggles dictation
./scripts/gnome-shortcut.sh uninstall         # to remove it
```

Focus a text field, press `Super+Alt+Space`, speak, press it again: the text appears in the field.
The daemon's terminal logs each step and its timings (never the text itself). It plays a short
rising tone at the start, a falling one at the stop, a low one on error (`--no-sounds` to silence).

The top bar button shows the state and toggles on click:

```sh
./scripts/gnome-extension.sh install          # once, then log out and back in (Wayland loads it at login)
./scripts/gnome-extension.sh uninstall
```

White: idle. Orange: listening. Pulsing orange: transcribing. Red for 5 s: nothing was typed, the
reason shows under the icon. Dimmed: the daemon is not running.

To test typing without speaking (accents, a given app), focus the app within 3 seconds:

```sh
sleep 3; gdbus call --session --dest dev.pbou.Jaco --object-path /dev/pbou/Jaco \
  --method dev.pbou.Jaco.TypeText "Ça marche : l'élève a reçu 3 € à Noël."
```

How it works and what was tested: `docs/desktop-integration.md`.

## Licences

Copyright 2026 Pierre Bouriat. The code of this repository is under the [Apache License 2.0](LICENSE): use,
change and redistribute it freely, keeping the licence and the [NOTICE](NOTICE) file. It also grants the patent
rights needed to use the code.

No third-party files are committed here. Dependencies fetched at build time keep their own licences:
sherpa-onnx (Apache 2.0), ONNX Runtime inside it (MIT), and Rust crates under MIT, Apache 2.0 or ISC
(cpal, zbus, clap, anyhow, ctrlc, libloading). `scripts/fetch-gpu-libs.sh` downloads NVIDIA's CUDA and
cuDNN libraries to your own machine; they are under NVIDIA's licence terms and are not redistributed
here. Models are not in this repository; each keeps its own licence (CC-BY-4.0, MIT or Apache 2.0).

The design notes of Canonical's Myna (AGPL-3.0) informed the IBus integration; no Myna code is used
(see `docs/desktop-integration.md`).
