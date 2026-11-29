# Step D plan: a .deb package

Status: approved on 2026-11-29 with the recommended answers to Q1 to Q4. Done the same day:
installed on Pierre's machine, daemon and top bar button back after a login (see `decisions.md`). Format chosen: `.deb` (Q4 of
`plan-next.md`).

Goal: install Jaco on an Ubuntu machine (a laptop included) with `sudo apt install ./jaco_*.deb`,
no Rust or Cargo, and remove it cleanly with `sudo apt remove jaco`.

## What the package contains

| Path | What |
|---|---|
| `/usr/lib/jaco/` | `jaco`, `jaco-settings` (stripped of debug information) and the sherpa-onnx and ONNX Runtime libraries next to them |
| `/usr/bin/jaco`, `/usr/bin/jaco-settings` | links to them |
| `/usr/lib/systemd/user/jaco.service` | the daemon at every user's login (enabled for all users by the package) |
| `/usr/share/gnome-shell/extensions/jaco@pbou.dev/` | the top bar button |
| `/usr/share/applications/dev.pbou.Jaco.Settings.desktop` | "Jaco" in Activities |
| `/usr/share/doc/jaco/` | licences (Apache 2.0, ONNX Runtime MIT, Silero MIT, Inter OFL) |

No model inside: downloaded on first use (2.5 GB or 640 MB, pinned as now). Expected size: about
30 MB without GPU support, about 130 MB with it (compressed; see Q1).

## What the package cannot do by itself

A package installs as root, for every user; the shortcut and enabling the extension are each
user's own GNOME settings, and GNOME only sees a new extension after a login. So the settings
window gets a first-start section, shown until done:

```
  SET UP
  Model          Parakeet v3 (2.5 GB)                     [ Download ]
  Shortcut       none                                      [ Set Super+Alt+Space ]
  Top bar button not enabled                               [ Enable ] (after the next login)
```

The daemon must also cope with no model yet: it starts, shows "No model" (dimmed button, a
message on Toggle), instead of failing in a loop as it did this morning after the reboot.

## How it is built and tested

- `scripts/build-deb.sh`: a release build without debug information, then `dpkg-deb` (no extra
  tool needed); the version from `Cargo.toml`.
- Checked in a clean Ubuntu 26.04 container (files in place, `jaco models` runs, no missing
  library), then installed on this machine (Q4).

## Questions for Pierre

- Q1. GPU support. Recommended: **one package that can use the GPU**: it carries ONNX Runtime's CUDA
  part (267 MB, about 100 MB compressed), and NVIDIA's own libraries (1.6 GB) are a pinned download
  offered in the settings window only when an NVIDIA card is present ("Use the graphics card:
  download 1.6 GB"). Other options: a small CPU-only package with GPU as a separate add-on package
  (two packages to build and keep in step), or CPU only for now.
- Q2. First-start setup through the window (above), each step a button you press? Recommended: yes,
  rather than Jaco changing GNOME settings silently on its first start.
- Q3. Models folder: `~/.local/share/jaco/models` (the standard place for an app's data) for new
  installs, with a `models_dir` setting; yours stays `~/models/stt` through that setting.
  Recommended: yes.
- Q4. Testing the install here replaces today's development setup (the service in
  `~/.config/systemd/user` would hide the package's; the extension link too). Recommended: build
  and check in a container first, then on this machine remove the development service and
  extension link (scripts exist for both), install the package, check, and keep whichever you
  prefer afterwards (the scripts put the development setup back).
