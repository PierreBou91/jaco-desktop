# Decisions

Short, dated, with the reason. Newest last.

## 2026-11-28: phase 1 plan

Approved as written in `docs/plan-phase1.md`, with: D-Bus name `dev.pbou.Jaco`, shortcut
`Super+Alt+Space` (`Super+Space` already switches keyboard layouts), GPU libraries in a local folder.

## 2026-11-28: sherpa-onnx linked as a shared library, CPU or CUDA chosen at build time

The `sherpa-onnx` crate either links a static CPU build or a shared build. We always take the shared
one: without settings the crate downloads the CPU version; with `SHERPA_ONNX_LIB_DIR` (set in the local,
uncommitted `.cargo/config.toml`) it uses upstream's CUDA 13 build. The provider (`cpu` or `cuda`) is
then a runtime choice, so one GPU build runs both and the benchmark compares them from the same binary.
A laptop without an NVIDIA card builds with no settings and gets the CPU version.

## 2026-11-28: CUDA libraries from NVIDIA's redistributable archives, in `~/.local/share/jaco/gpu-libs`

`scripts/fetch-gpu-libs.sh` downloads the CUDA 13.0 runtime, cuBLAS, cuRAND and cuDNN 9, each pinned by
SHA-256, and keeps only their shared libraries. Nothing is installed system-wide; deleting the folder
undoes it. About 1.2 GB unpacked (plus 1.75 GB of archives in `dl/`, which can be deleted).

Two traps met, both fixed in the script: NVIDIA's archives contain "stub" libraries (empty
placeholders for compiling) with the same names as the real ones, and flattening them into one folder
let a stub cuBLAS replace the real one (CUDA then failed inside ONNX Runtime with a crash, not an error).

## 2026-11-28: Jaco preloads the CUDA libraries, and refuses a silent CPU fallback

ONNX Runtime opens its CUDA provider only when asked, and that library cannot find cuBLAS and cuDNN
next to our binary (it has no search path of its own). sherpa-onnx then falls back to the CPU with one
log line. So `jaco-core` loads the CUDA libraries itself before creating a CUDA model, and after
loading checks that the provider is really in the process; otherwise it stops with an error.

## 2026-11-28: the IBus engine is switched in only around the commit

Jaco makes its engine global after transcribing, commits, and gives the user's engine back (about
60 ms). Myna switches at the start of a dictation. Ours is simpler and never replaces the user's layout
while they speak. Costs: password fields are refused at the stop rather than the start, and if focus
moves mid-dictation the text goes to the newly focused field. Revisit with live (preedit) text, which
needs the engine during the whole dictation.

## 2026-11-28: zbus 5, not 6

zbus 6 (2026) removed the blocking API and merged zvariant. 5.19 is maintained and is what Myna's notes
describe. Upgrade when there is a reason.

## 2026-11-28: the daemon is a `jaco daemon` subcommand

`crates/jaco-daemon` is a library; the `jaco` binary runs it. One binary, one set of model options,
one place where the GPU libraries are found.

## 2026-11-28: long dictations are cut into sentences at the pauses, and transcribed while you speak

A dictation of any length: each sentence (ended by a 1 s pause, cut at the quietest point past 15 s)
is transcribed in the background during the dictation, so at the stop only the last one is left;
the sentences are typed as one insertion. Silero VAD only chooses where to cut: no audio is dropped,
except a recording where it hears no speech at all (models invent text from silence). Measured in
`docs/measurements.md`. Also the base for live text later.

## 2026-11-28: default model Parakeet v3 fp32 on the GPU; a settings file

Pierre chose Parakeet v3 at full precision after hearing it against Whisper large-v3 on his own
voice (63 s, French and English: Whisper 1.9 % WER, Parakeet 3.2 %, a 2-word gap; Parakeet 7 times
faster, with better punctuation and capitals, and the base for live text). It is the phone's model
(the phone runs its int8 export). The other candidates were deleted from this computer; Parakeet int8
(the phone's file, the CPU fallback) and the test clips stay. Settings live in
`~/.config/jaco/config.toml`, written with these defaults at the first start.

## 2026-11-28: plan-next step A, everyday comfort

- The daemon runs as a systemd user service (`scripts/autostart.sh`), approved by Pierre (Q2).
- Live and replay cut identically: recordings are saved as float WAV (16-bit integers changed the
  samples enough for Whisper to change a word), the detector always gets 0.1 s blocks (its handling
  of long speech depended on how it was called), and a piece ends only once its 0.5 s margin of
  audio has arrived. Checked by a test on the FLEURS long file with four arrival sizes.
- Pieces are joined without the full stop the model puts at a pause when the next piece starts with
  a lowercase letter (the model's own sign of a continuation).
- A space is added between two dictations, from the character before the cursor.

## 2026-11-28: plan-next step B, live text

The words appear in the field while the user speaks, as provisional text, and are committed at the
stop (`live_text = true` by default, `--no-live-text` or `live_text = false` to type at the stop
only). This reverses the phase 1 choice of switching the IBus engine only around the commit, as
approved (Q3). Password fields are now refused at the start. Ported from the phone's
`LiveTranscriber.kt` (previews every 0.5 s of the sentence being spoken).

## 2026-11-28: live text types each sentence as it ends

Pierre's choice (option A) after Herdr showed a long provisional text running off the line: only
the sentence being spoken stays provisional, finished sentences are typed at once, their final
full stop held until the next sentence shows whether it continues. Rejected: live text off in
terminals only (Herdr does not identify as one), and keeping the whole dictation provisional.

## 2026-11-28: step C groundwork (before the window)

- The model catalog carries each downloadable model's pinned source (Hugging Face repo, commit,
  files with size and SHA-256) and its measured accuracy and speed; `jaco fetch` downloads into
  `.part` files, hashed as they arrive, renamed only once size and hash match.
  `scripts/fetch-models.sh` wraps it: the pins live in one place.
- D-Bus `Reload()`: the daemon ends cleanly (input method kept) and starts again in the same
  process with the settings file as it is (after a dictation in progress, if any).
- Settings are changed with `toml_edit`, keeping comments; a change that would not read back as
  settings is refused before writing.

## 2026-11-28: step C, the settings window

- `crates/jaco-settings`, GPUI through longbridge's gpui-kit 0.11 (on `gpui-pre` 0.3.14): one page
  as in `plan-step-c.md`, Jaco's colours and Inter. Choices of two or four options are segmented
  buttons (the dropdown component is heavy for that); gpui-kit's `Settings` component was not used
  because it always has a sidebar of pages.
- GNOME draws no frame around Wayland windows: the window draws its own title bar and border
  (`TitleBar`, `window_border`), for moving, resizing and the window buttons (Pierre noticed the
  first version could be neither moved nor resized).
- Changes apply at once: `config.toml` edited keeping its comments, then D-Bus `Reload`, asked
  again for up to 10 s if the daemon is restarting from a previous change (otherwise a quick second
  change could be missed).
- One window at a time (`dev.pbou.Jaco.Settings` on the session bus; a second launch raises it).
- Opened from Activities (`scripts/desktop-entry.sh`) and by a right click on the top bar button:
  directly, rather than through a menu as planned, which would have taken focus for one item.

## 2026-11-29: an unknown setting is a warning, not a stop

After a reboot the daemon would not start: the settings window (rebuilt alone) had added
`ui_language`, which the older daemon binary rejected, and systemd retried it every 5 s. Unknown
settings are now logged and ignored. Lesson: rebuild the whole workspace (`cargo build --release`)
before `scripts/autostart.sh restart`.

## 2026-11-29: step D, the .deb package

Built by `scripts/build-deb.sh` (no debug information, `dpkg-deb`, xz): 228 MB, 349 MB installed,
more than the 130 MB estimated in the plan, because ONNX Runtime's CUDA part (267 MB) barely
compresses. It carries sherpa-onnx and ONNX Runtime with its CUDA part; NVIDIA's own libraries stay
a per-user download (not redistributed). Dependencies are computed from the binaries, except the
CUDA part's (the NVIDIA driver), so a machine without an NVIDIA card can install it. The login
service is enabled for all users; the per-user steps are the settings window's "Set up" section.
The daemon stays up without a model ("nomodel"), and models go to `~/.local/share/jaco/models`
(`models_dir` setting). ONNX Runtime's licence texts come from its 1.28.0 PyPI package: the 1.28.2
sherpa-onnx ships is its own build, and Microsoft's repository was not found at its GitHub address.
Checked in a clean Ubuntu 26.04 container: installs with its dependencies, no missing library,
transcribes a FLEURS clip on the CPU (same 5.7 % WER as here), service enabled.

## 2026-11-29: updating the installed package

Every build is versioned `<Cargo version>+git<commit count>.<commit>` (`.dirty` with uncommitted
changes), checked with `dpkg --compare-versions` to increase from one commit to the next, so
installing a newer build upgrades. `scripts/install-deb.sh` builds, installs (`sudo apt install`),
reloads systemd and restarts the daemon; it says when the top bar button changed (next login).
Later, an apt repository would let `apt upgrade` find new versions by itself.

Installed on Pierre's machine on 2026-11-29 (`0.1.0+git17.5b9b773`) in place of the development
setup: the settings window's "Set up" offered Start and the top bar button; the packaged daemon
(`/usr/lib/jaco/jaco`) runs Parakeet fp32 on the GPU with NVIDIA's libraries from
`~/.local/share/jaco/gpu-libs`, live text on, text typed 85 ms after the stop.
