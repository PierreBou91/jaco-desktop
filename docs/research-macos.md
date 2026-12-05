# Research: Jaco desktop on macOS

Status: research only, 2026-12-04 (plan-next step E). Update 2026-12-05: Pierre has a Mac, model unknown (Apple Silicon or Intel?); to ask next session. The Mac known on the Linux desktop is the SSH host `bipmac`, an Intel Mac capped at Xcode 16.2 (Bip iOS bench). No code changed, nothing built on a Mac.
Each claim is marked **checked** (read in this repository, in a crate's source, in a downloaded
binary, or on the page linked) or **guess** (from memory or reasoning, to confirm on a Mac).

## Short answer

Feasible, with no blocker found. The speech part ports almost as is: sherpa-onnx 2.0.3 ships
macOS arm64 libraries, and Parakeet v3 fp32 should run on an M-series CPU at about 2.5 times our
desktop's CPU time, still far faster than speech. The work is the platform layer, which the code
already isolates: how text reaches the focused field, the shortcut, the menu bar icon, start at
login, the daemon's control channel, the settings window's Linux bits, and packaging.

Recommendation: a first version that pastes the text at the stop (clipboard plus Cmd+V, as most
Mac dictation apps do), with live text shown in a small floating window, then later, if wanted,
an Input Method Kit input method for true underlined text in the field (the IBus equivalent).
Estimate: **11 to 15 evenings** for a version Pierre can use on his own Mac, plus **4 to 7** for
the input method. A real Mac is needed for most of it; about one evening can start from Linux.

## 1. Inventory: what is Linux-specific and what replaces it

Checked in the code: `crates/jaco-core` has no platform code except CUDA (`gpu.rs`, which uses
`libloading::os::unix`, also valid on macOS) and XDG paths (`config.rs`, `gpu.rs`). The daemon
loop (`crates/jaco-daemon/src/lib.rs`) only sees the `TextSink` and `LiveText` traits
(`sink/mod.rs`) and an `Event` channel (`control.rs`), so each platform adds a sink and a control.

| Linux piece (file) | macOS replacement | Evidence |
|---|---|---|
| Text into the field with live underlined text: IBus engine (`jaco-daemon/src/sink/ibus.rs`) | v1: pasteboard plus a synthesized Cmd+V (or Unicode key events), live text in a floating window. v2: an Input Method Kit (IMK) input method using `setMarkedText` (underlined provisional text) and `insertText` | Section 2 |
| Shortcut: GNOME custom keybinding calling `gdbus` (`scripts/gnome-shortcut.sh`, `jaco-settings/src/shortcut.rs`) | A global hotkey registered by the daemon: Carbon `RegisterEventHotKey`, through the `global-hotkey` crate 0.11 (Apache-2.0 or MIT). Needs no permission; reports press and release, so hold-to-talk becomes possible | Checked in its source (`platform_impl/macos/mod.rs`: `RegisterEventHotKey`, `kEventHotKeyReleased`); its docs say the manager must live on the main thread with an event loop |
| Top bar button (`gnome-extension/`) | A menu bar icon (`NSStatusItem`) owned by the daemon: `tray-icon` crate 0.28 (MIT or Apache-2.0) or `objc2-app-kit` directly. States as colours, last error in its menu, "Settings..." item | Crates checked on crates.io; behaviour guess |
| Start at login: systemd user service (`scripts/autostart.sh`, package unit) | `SMAppService` (macOS 13 or later; `objc2-service-management` 0.3.2), or a plain LaunchAgent plist in `~/Library/LaunchAgents` | Crate checked; the [Apple page](https://developer.apple.com/documentation/servicemanagement/smappservice) did not render, macOS 13 is from memory |
| D-Bus control `dev.pbou.Jaco` (`control.rs`), settings `Reload` and state watcher (`jaco-settings/src/daemon.rs`) | A Unix domain socket in `~/Library/Application Support/Jaco/`, a small line protocol (toggle, reload, type text, state updates). zbus compiles on macOS but there is no session bus there | Guess (design); keep D-Bus on Linux for the GNOME extension |
| Single instance: D-Bus name without replacement (daemon), `dev.pbou.Jaco.Settings` (window) | Whoever binds the socket owns it (connect first to detect a stale file); a second settings launch asks the first to come forward over its own socket | Guess (design) |
| Microphone: no permission on Linux (`jaco-core/src/audio.rs`, cpal over ALSA/PipeWire) | cpal 0.16 uses Core Audio (`coreaudio-rs`, `objc2-core-audio`, already in `Cargo.lock`, no bindgen). macOS asks once per app; needs `NSMicrophoneUsageDescription` in an Info.plist, and the `com.apple.security.device.audio-input` entitlement under the hardened runtime. Mac microphones are usually 48 kHz: the existing resampling path applies | Crates checked in `Cargo.lock`; permission details from memory. A refused microphone may give silence rather than an error (guess): check the authorisation explicitly |
| Password fields: IBus content type PASSWORD or HIDDEN_TEXT (`ibus.rs`) | `IsSecureEventInputEnabled()` (Carbon), plus the focused element's subrole `AXSecureTextField` through the accessibility API. An input method gets no keys in secure fields by design | Seen in web search results describing open source projects that gate typing this way (not read in detail); guess for our use |
| Permissions: none on Linux | Microphone; "Accessibility" (posting keystrokes, reading the focused element) for v1; none extra for an IMK input method, but the user enables it once in System Settings, Keyboard, Input Sources | See section 2 |
| GPU: CUDA libraries (`gpu.rs`, `scripts/fetch-gpu-libs.sh`) | None. CPU, or the Core ML provider (section 3). Hide CUDA, default `provider = "cpu"` | Checked |
| Paths: `~/.config/jaco`, `~/.local/share/jaco` (`config.rs`) | Work as is; `~/Library/Application Support/Jaco` is the Mac convention. Small change either way | Checked |
| Library search path: `-rpath,$ORIGIN` (`crates/jaco-cli/build.rs`, `crates/jaco-settings/build.rs`) | `@executable_path` (and `@executable_path/../Frameworks` inside an app bundle). sherpa-onnx-sys already uses `@loader_path` for itself | Checked in `sherpa-onnx-sys-2.0.3/build.rs` (`emit_relative_rpath`) |
| Packaging: `.deb` (`scripts/build-deb.sh`) | `Jaco.app` (daemon and settings in `Contents/MacOS`, the two dylibs in `Contents/Frameworks`, `LSUIElement` so no Dock icon) in a DMG; the IMK input method is a second small `.app` in `~/Library/Input Methods` | Layout is standard Apple practice (memory) |
| Signing: none | Ad hoc (automatic on arm64) for a build made on the Mac itself; Developer ID plus notarization (Apple Developer Program, 99 USD a year) to hand it to others | [AppleInsider](https://appleinsider.com/articles/24/08/06/apple-removes-control-click-option-for-skipping-gatekeeper-in-macos-sequoia): since macOS 15 an unsigned download needs System Settings, "Open Anyway", and an admin password |

One structural change (guess, from the crates' docs): on macOS the hotkey, the menu bar icon and
any window need the main thread running a Cocoa event loop. Today `jaco_daemon::run` blocks the
main thread on its channel. On macOS the main thread runs an `NSApplication` (accessory policy)
and the existing loop moves to a thread; hotkey and menu clicks become `Event`s on the same channel.

## 2. Typing text: the four ways

| | IMK input method | Accessibility API (`AXUIElement`, set selected text) | Synthesized key events (`CGEvent` with a Unicode string) | Pasteboard plus Cmd+V |
|---|---|---|---|---|
| Live underlined text in the field | **Yes** (`setMarkedText`), like IBus | No (could insert and replace, fragile) | No (would need erasing with Backspace) | No |
| Apps | Any app that supports input methods: Cocoa, WebKit, Chrome, Electron, most terminals (CJK users need them) | Good in native Cocoa fields; often fails in Chrome, Electron, terminals (guess, widely reported) | Most apps; some drop or reorder fast synthetic keys; at most about 20 UTF-16 units per event ([enigo issue 68](https://github.com/enigo-rs/enigo/issues/68), undocumented) | Almost all apps, the whole text at once, independent of keyboard layout |
| Password fields | Refused by the system (no input method in secure input) | Detectable (`AXSecureTextField`) | Must check `IsSecureEventInputEnabled()` first | Same check |
| Side effects | Becomes the current input source during a dictation (switched in and out, like IBus) | None | Keys may combine with held modifiers | Replaces the clipboard (restore it afterwards; mark it transient so clipboard managers skip it) |
| Permission | None beyond enabling it once in System Settings | Accessibility | Accessibility (post events) | Accessibility (post events) |
| Cost | A separate `.app` bundle with an Objective-C class subclassing `IMKInputController`: Rust through `objc2-input-method-kit` 0.3.2 (Zlib, Apache-2.0 or MIT), or about 300 lines of Swift; IPC with the daemon; registration and switching with the Text Input Sources API | `objc2-application-services`, a day | `objc2-core-graphics`, or `enigo` (MIT), a day | A day |

Checked: the IMK calls are those of Apple's [NumberInput sample](https://developer.apple.com/library/archive/samplecode/NumberInput_IMKit_Sample/Listings/trunk_NumberInput_4_NumberInputController_m.html)
and a modern Swift sample ([ensan-hcl/macOS_IMKitSample_2021](https://github.com/ensan-hcl/macOS_IMKitSample_2021)).
Every open source Mac dictation app found pastes or uses the accessibility API; none uses IMK for
live text ([Handy](https://github.com/cjpais/Handy), MIT, Rust, Parakeet v3, pastes; OpenWhisp, MIT,
shows live text in its own window; MacParakeet and VoiceInk are GPL-3.0: not to be read for code).
The only IMK dictation idea found is a proposal, [parakit issue 24](https://github.com/pszemraj/parakit/issues/24).

Risks found for each route:
- **IMK.** Switching to an input method from a background process with `TISSelectInputSource` is
  a known, long-standing macOS bug for complex input sources (the menu bar changes, the app keeps
  the old one), with workarounds such as briefly taking focus or messaging the app's input port
  ([macism PR 35](https://github.com/laishulu/macism/pull/35)). Whether it hits a simple input
  method like ours is unknown. There are also unconfirmed macOS 27 reports of a freshly installed
  input method getting no keys until a new login ([qingjian issue 279](https://github.com/qingjian-team/qingjian/issues/279)).
- **Key events and paste.** A macOS 27.3 beta report says posting keystrokes to other apps now
  needs a per-app grant beyond Accessibility, and that `CGPreflightPostEventAccess()` can lie
  ([TypeWhisper issue 2054](https://github.com/TypeWhisper/typewhisper-mac/issues/2054), observed
  in a beta, not in Apple's docs). If it holds, every paste-based dictation app gets harder to set
  up, and IMK (which posts no keys) gains value.

**Recommendation.** Version 1: paste at the stop (the whole dictation as one insertion, clipboard
restored), refuse when secure input is on, and show the live text in a small floating window near
the bottom of the screen, which the settings already allow (`live_text`); Unicode key events as a
setting for apps where paste misbehaves. It is the proven route and small. Version 2, once v1 is
used daily: the IMK input method, for underlined text in the field and sentences typed as they end,
as on Linux; it also removes the Accessibility permission. Start v2 with a one-evening spike
(an input method that shows a fixed word as marked text when the daemon asks) before committing.

## 3. Speech engine on Apple Silicon

- **Libraries: checked.** `sherpa-onnx-sys-2.0.3/build.rs` maps macOS aarch64 to
  `sherpa-onnx-v2.0.3-osx-arm64-shared-lib.tar.bz2` (shared, what we use) and
  `...-osx-arm64-static-lib.tar.bz2` (static); both exist on the v2.0.3 release (HTTP 200). The
  shared archive (9 MB) was downloaded and inspected here: `libonnxruntime.dylib` (ONNX Runtime
  1.28.2, 28.8 MB) and `libsherpa-onnx-c-api.dylib` (5.0 MB), both Mach-O arm64. No CUDA.
- **Core ML: compiled in, probably not useful.** The ONNX Runtime dylib contains the Core ML
  provider (symbols and messages such as `MLComputeUnits`, `COREML_FLAG_*`), and the C API dylib
  calls `OrtSessionOptionsAppendExecutionProvider_CoreML`. sherpa-onnx accepts `provider = "coreml"`
  ([provider.cc](https://github.com/k2-fsa/sherpa-onnx/blob/v2.0.3/sherpa-onnx/csrc/provider.cc)) but
  always passes flags 0 ([session.cc](https://github.com/k2-fsa/sherpa-onnx/blob/v2.0.3/sherpa-onnx/csrc/session.cc)):
  no choice of the newer model format or of the Neural Engine. One measurement of this exact model
  found the Core ML provider slower than the CPU
  ([chemcoder-2020/parakeet-tdt-onnx](https://github.com/chemcoder-2020/parakeet-tdt-onnx), Apache-2.0,
  plain ONNX Runtime). Worth one try (our config only accepts `cpu` and `cuda`: a one-line change),
  not worth planning around.
- **CPU speed (from others' measurements, not ours).** Parakeet v3 on an M1 CPU: int8 about 28 times
  faster than speech (RTF 0.035), fp32 about 14 times (RTF 0.07); 4 threads beat 8 on the M1 (same
  source). Our 7950X3D: fp32 RTF 0.028 with 8 threads (`docs/measurements.md`). So an M1 is about
  2.5 times slower; newer M3 or M4 chips should be faster (guess: 1.5 to 2 times an M1).
- **Fast enough?** Yes for the final text: at RTF 0.07 a 15 s sentence takes about 1 s, and only
  the last sentence is left at the stop. Live previews re-transcribe the sentence every 0.5 s: on
  an M1 a 10 s sentence takes about 0.7 s, so previews would come about every 0.7 s instead of
  0.5 s (acceptable, guess). int8 halves that but makes about 40 % more errors (our measurement).
  The fp32 files need about 2.5 GB of memory: fine on 16 GB, tight on an 8 GB Mac.
- **Later, a faster engine.** [FluidAudio](https://github.com/FluidInference/FluidAudio) (Swift,
  Apache-2.0) runs Parakeet v3 converted to Core ML on the Neural Engine, claimed 110 to 190 times
  faster than speech on an M4 Pro. A second engine path through a Swift bridge: not for v1.

## 4. The GPUI settings window on macOS

Checked: `gpui-pre-platform` 0.3.14 pulls `gpui-pre-macos` on macOS (Metal renderer, its own
pasteboard and keyboard code); GPUI and Zed started on macOS. What in `crates/jaco-settings` is
Linux-specific (27 call sites in `main.rs` into the three modules below):

| What | File | macOS |
|---|---|---|
| Daemon state watcher, `Reload`, single instance over D-Bus | `src/daemon.rs` | The socket of section 1 |
| Shortcut read and written with `gsettings` | `src/shortcut.rs` | A `shortcut` setting in `config.toml` that the daemon registers; a key recorder in the window |
| Set up: systemd service, GNOME extension, NVIDIA download | `src/setup.rs` | A checklist: microphone, Accessibility, start at login (and the input method in v2) |
| Own title bar and border, because GNOME Wayland draws no frame (`WindowDecorations::Client`, `window_border`, corner radii) | `src/main.rs` (lines 625 to 693) | gpui-kit's `TitleBar` should give the native traffic lights on a transparent title bar (guess); the border and radii code becomes Linux-only |
| `app_id` | `src/main.rs` | Ignored on macOS (guess) |
| GPU or CPU choice, NVIDIA text | `src/main.rs`, `src/strings.rs` | Hidden, or CPU and an experimental Core ML |
| Inter font | `include_bytes!` in `main.rs` | Portable as is |

Estimated at 1.5 to 2 evenings. Option considered: putting the window in the daemon's process
(one Cocoa app, no IPC). Rejected for now: two processes keep parity with Linux, and a window
crash never stops a dictation.

## 5. What needs a real Mac

| Task | From this Linux machine? |
|---|---|
| `cargo check --target aarch64-apple-darwin` | Probably (guess, not tried: it needs `rustup target add`, which installs). The objc2 crates are plain Rust, `gpui-pre-apple`'s build script compiles Metal shaders only when the build host is a Mac (checked), sherpa-onnx-sys downloads the macOS archive. Linking fails without Apple's SDK |
| A full build from Linux (osxcross, cargo-zigbuild) | Needs the macOS SDK taken from Xcode, whose licence restricts it to Apple computers (memory). Not recommended |
| Build, unit tests, and a CPU benchmark of Parakeet fp32 and int8 | **Yes, through GitHub Actions**: `macos-15` and `macos-latest` runners are Apple Silicon M1, 3 cores, 7 GB, free and unlimited for public repositories, billed minutes for private ones ([GitHub docs](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)). A virtual machine with 3 cores gives pessimistic speeds |
| Microphone, permissions, hotkey, menu bar, typing into real apps, the input method, notarized install | **A real Mac** (any Apple Silicon Mac, 16 GB recommended for fp32) |
| Apple Developer account | Not needed to build and use Jaco on one's own Mac (a locally built app is not quarantined). Needed (99 USD a year) only to give a signed, notarized DMG to others |

Development trap (guess, commonly reported): macOS ties granted permissions to the code signature;
an ad hoc signature changes with each build, so Accessibility may have to be granted again after
each rebuild. A self-signed code-signing certificate, or a free Apple ID "Apple Development"
certificate in Xcode, keeps the identity stable.

## 6. Effort, risks, order of work

An evening is about 3 hours of agent-assisted work. Riskiest unknowns first:

1. **Typing permissions on the Mac's macOS version** (the 27.3 report above): could add setup
   steps for v1. Answered in the first Mac evening with a 50-line paste test.
2. **Parakeet fp32 speed on the target Mac** for live previews: answered from Linux on a CI runner.
3. **IMK in practice** (switching bug, registration, Rust or Swift): answered by a one-evening spike.
4. **Microphone permission for a background (menu bar only) app**, and silence when refused.
5. **Permissions reset by rebuilds** during development.

| Piece | Evenings | Mac needed |
|---|---|---|
| A. Portability fixes (rpath, CUDA and D-Bus behind `cfg`, CPU default, paths) and a macOS CI job with the CPU benchmark | 1 to 1.5 | No |
| B. Daemon shell: Cocoa main loop, menu bar icon with states, global hotkey, socket control and single instance, `jaco toggle` | 2.5 to 3 | Yes |
| C. Microphone permission and audio check | 0.5 | Yes |
| D. Text sink v1: paste (clipboard restored), Unicode key events as an option, secure field refusal, Accessibility prompt | 1.5 to 2 | Yes |
| E. Live text in a floating window (can wait: `live_text = false` meanwhile) | 1 to 2 | Yes |
| F. Settings window port | 1.5 to 2 | Yes |
| G. `Jaco.app`, DMG, start at login | 1.5 | Yes |
| H. Developer ID signing and notarization (only to share it) | 0.5 to 1 | Yes, plus 99 USD a year |
| I. App test matrix (TextEdit, Safari, Chrome, VS Code, Terminal, Slack, a password field) | 1 | Yes |
| **v1 total** | **11 to 15** | |
| J. IMK input method: spike, then live underlined text in the field (optional v2) | 4 to 7 | Yes |

Recommended order: A now from Linux (it also answers risk 2); then on a Mac, a first evening that
builds the CLI, transcribes a FLEURS clip, and tries paste into TextEdit (risks 1 and 4); then B,
C, D (dictation works from the hotkey), F, G, I; E when daily use asks for it; H only to share;
J last, after its spike, if in-field live text matters as much as on Linux.

Not checked here (and now relevant, see the status line): Intel Macs (sherpa-onnx ships `osx-x64` too, but slower CPUs), the minimum
macOS version to support (macOS 14 suggested, guess), and Windows (a separate note).
