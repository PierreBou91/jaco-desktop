# Jaco desktop: notes for coding agents

Read this first, then `README.md` (what it is, how to build, run and install) and `docs/`.

## What it is

Offline dictation for the desktop, sibling of Pierre's Android app Jaco (`~/Perso/stt_app`,
github.com/PierreBou91/jaco). Rust workspace: `jaco-core` (audio, Silero VAD cutting, models,
sherpa-onnx), `jaco-daemon` (D-Bus control, IBus input method that types into any app),
`jaco-cli` (`jaco` command), `jaco-settings` (GPUI window). Public repo
github.com/PierreBou91/jaco-desktop, Apache 2.0.

## Current state (2026-12-05)

- Phase 1 and steps A to D of `docs/plan-next.md` are done: daemon at login, live text sentence by
  sentence, settings window, `.deb` package. Pierre uses the installed package daily
  (`./scripts/install-deb.sh` rebuilds and upgrades it, then restarts the daemon).
- Step E (Windows, then macOS) is approved in `plan-next.md` but not started. The macOS research
  note is `docs/research-macos.md` (feasible; paste first, input method later; 11 to 15 evenings).
  Windows has no research note yet.
- Default model: Parakeet v3 fp32 on the GPU. Measurements in `docs/measurements.md`, decisions in
  `docs/decisions.md`, parked ideas in `docs/backlog.md`.

## Next steps (Pierre decides which)

1. Pierre was asked whether to start step E now or use Jaco day to day first (recommended: use it
   first and note what bothers him). No answer yet: do not start step E without his go.
2. Pierre has a Mac (answered 2026-12-05). Open question for the next session: which model, Apple
   Silicon or Intel? Not recorded. The only Mac known on this machine is the SSH host `bipmac`, an
   Intel MacBook Pro used as the Bip iOS bench, capped at Xcode 16.2 (see
   `~/ai-memory/lessons/bip/bip-ios-bench.md`); it may or may not be the one meant. The answer
   decides the plan: `research-macos.md` assumes Apple Silicon and did not check Intel.
3. A Windows research note like the macOS one, when step E starts.

## Working with Pierre

- Talk English, explain jargon briefly, never use em or en dashes in anything he reads.
- Product questions are his: propose options with a recommendation. Measure before choosing, and
  say what was not verified.
- Ask before changing his desktop (GNOME settings, IBus, extensions, packages); keep changes easy
  to undo. `sudo` needs his password: give him the command to run.
- On this repo, commit and push whenever a coherent piece is done (build, clippy, tests pass, docs
  updated), without asking. Plans under his review stay uncommitted until approved; open them with
  `herdr-plan <file>`.
- Models are pinned by commit, size and SHA-256; never a mutable URL without a hash. Canonical's
  Myna (AGPL) may inform design, its code is never copied.

## Traps on this machine (`pierrebuntu`)

- Processor boost must read 0 (`cat /sys/devices/system/cpu/cpufreq/boost`) before builds or
  benchmarks; see the global agent instructions.
- Never run `ibus restart`: it restarts Pierre's real IBus through systemd. Only touch IBus address
  files your own process wrote (`scripts/nested-shell.sh` records its own).
- Rebuild the whole workspace before restarting the daemon (an old binary once rejected a new
  config key and crash-looped).
- The local `.cargo/config.toml` (not committed) points `SHERPA_ONNX_LIB_DIR` at the CUDA build in
  `~/.local/share/jaco/gpu-libs`; run `cargo clean -p sherpa-onnx-sys --release` when switching
  between CPU and GPU builds.
- Pierre's settings use `models_dir = "~/models/stt"` (models and the FLEURS test sets live there).
- A second daemon refuses to start: stop the service (`systemctl --user stop jaco`) before running
  `jaco daemon` in a terminal.
