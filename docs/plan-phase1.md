# Jaco desktop, phase 1 plan: prove dictation on Linux

Status: approved on 2026-11-28 with the recommended answers to Q1 to Q4. Steps 1 to 4 done the same
day (step 3 detailed in `plan-step3.md`; step 4 adapted to Pierre's answers: no recordings of his,
one language per dictation, the most accurate model that fits, any dictation length, see `decisions.md`).

## Shape of the code

One Cargo workspace (a set of Rust packages built together):

| Package | Role |
|---|---|
| `crates/jaco-core` | Audio capture (`cpal`), resampling to 16 kHz mono, model catalog and config, a `Transcriber` wrapper over sherpa-onnx, WER and timing helpers. No Linux-specific code. |
| `crates/jaco-cli` | The `jaco` command for trying and measuring: `jaco transcribe`, `jaco listen`, `jaco bench`. |
| `crates/jaco-daemon` | The background service: owns the loaded model (kept warm in memory), exposes D-Bus `Toggle`, records, transcribes, hands text to a `TextSink`. |
| `crates/jaco-daemon/src/sink/` | The thin "type into the focused field" layer. `TextSink` trait, one Linux version (`ibus.rs`) now. Windows and macOS versions slot in later without touching the rest. |
| `gnome-extension/` | The top bar microphone button (JavaScript), step 3 only. |

Models stay where they are (`~/models/stt`). A config file (`~/.config/jaco/config.toml`) names the active model and the provider (`cpu` or `cuda`).

## Step 1: command line prototype (one evening)

Deliverable you can try by hand:

```
jaco transcribe clip.wav --model parakeet-v3 --provider cpu
jaco listen --model parakeet-v3 --provider cuda   # speak, press Enter, see text and timings
```

Each run prints: model load time, audio length, transcription time, real-time factor (RTF: processing time divided by audio length, lower is better).

Order of work:
1. CPU first with the crate's default build, Parakeet v3 int8, on 2 or 3 FLEURS clips. Smoke test only.
2. Microphone capture with `cpal` (it goes through PipeWire's ALSA layer). Resample if the mic does not give 16 kHz.
3. GPU: download upstream's CUDA build of sherpa-onnx, point `SHERPA_ONNX_LIB_DIR` at it, get the CUDA runtime and cuDNN libraries (see question Q2). Prove it really runs on the GPU three ways: ONNX Runtime's provider log, the process showing in `nvidia-smi`, and a clear speed difference. Silent CPU fallback is the trap here.
4. Check which of your models the Rust API actually exposes (Parakeet, Canary, Whisper are certain; Cohere, Qwen3-ASR, Omnilingual are unverified in the Rust bindings).
5. Short CPU vs GPU table on 3 models, written to `docs/measurements.md`. The full FLEURS benchmark waits until you ask for it.

## Step 2: IBus engine and shortcut (one or two evenings)

1. Read Myna's two design notes first (learn, do not copy: AGPL). Write what we take from them, in our own words, in `docs/desktop-integration.md`.
2. Small spike: can our daemon register an IBus engine at runtime over D-Bus, with no component file in `/usr/share/ibus/component/`? If not, the fallback is a file in a user-writable component path or, last, a system file (I would ask first).
3. Daemon flow on `Toggle`: remember the current engine, `SetGlobalEngine` to ours, record; on the second `Toggle`: stop, transcribe, `CommitText` into the focused field, restore the previous engine. Refuse when the field is a password field.
4. GNOME custom shortcut running `gdbus call ... Toggle` (or a tiny `jaco toggle`). I give you the exact `gsettings` commands and the undo commands; you choose the key (Q4).
5. Test matrix, with French accents, written to `docs/desktop-integration.md`: GNOME Text Editor, Firefox, VS Code, a terminal, a Qt app, a Flatpak app, a password field (must refuse). Clipboard plus paste stays a documented last resort, not built unless an app needs it.

## Step 3: top bar button (one evening)

A minimal GNOME Shell extension: a microphone icon that calls the same `Toggle` and shows recording or idle. Main question to answer: does a click steal focus from the text field? Installing an extension is a desktop change: I ask before, and `gnome-extensions disable` undoes it.

## Step 4: several models and the heavy GPU comparison (one or two evenings)

1. Config file with several models, switch without recompiling (restart of the daemon is fine).
2. Catalog rule from the phone app: every model pinned by size and SHA-256, Hugging Face commit URLs, never a mutable release asset.
3. Research and licence check for heavier models (non-quantised Parakeet and Cohere, Whisper large-v3, Canary 1B, bigger Qwen3-ASR, Voxtral, Granite Speech). A short table with licence, size, sherpa-onnx support. You pick which to download.
4. Benchmark: speed and WER on FLEURS French (the 30 clips already here) and an English set (needs a download, I ask first), plus a few mixed French and English sentences you record yourself.

## Docs written along the way

- `README.md`: what it is, how to build, how to run.
- `docs/measurements.md`: every number, with date, model, provider, clip set.
- `docs/decisions.md`: short dated entries, one per decision, with the reason.
- `docs/desktop-integration.md`: the IBus findings and the app test matrix.
- `docs/backlog.md`: things parked for later.

## Not in phase 1

Live or underlined text, settings window, Library, phone sync, Windows and macOS, packaging, GPUI.

## Risks I see now

- CUDA libraries: the CUDA build of ONNX Runtime needs a matching CUDA runtime and cuDNN. Version mismatches are the usual pain. Not verified yet.
- IBus engine registration without a system file: unverified.
- GNOME Shell may switch the input source back while we dictate (Myna notes cover this).
- Some apps (terminals, some Electron or Flatpak builds) may ignore IBus commits.

## Questions for Pierre

- Q1. Start with `git init` here now (no commit until you say so)? Recommended: yes.
- Q2. Where to put the CUDA and cuDNN libraries? Recommended: a local folder outside the system (`~/.local/share/jaco/gpu-libs/`), filled from NVIDIA's official redistributable archives, deleted to undo. The alternative is installing apt packages system-wide (needs sudo, touches the system).
- Q3. Package and D-Bus names: `dev.pbou.Jaco` like the phone app's `dev.pbou.stt`? Recommended: `dev.pbou.Jaco`.
- Q4. Shortcut key, needed only at step 2. Suggestion: `Super+Alt+Space` (`Super+Space` is GNOME's input source switch, which you use for your three layouts).
