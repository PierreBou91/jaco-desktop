//! The "Set up" section's actions: what a package cannot do for each user (their GNOME settings,
//! their downloads), each done only when the user presses its button.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, bail};

const UUID: &str = "jaco@pbou.dev";

/// Bytes of NVIDIA's four archives (scripts/fetch-gpu-libs.sh, pinned there).
pub const NVIDIA_BYTES: u64 = 1_487_960 + 838_976_088 + 86_175_028 + 901_892_424;
const NVIDIA_ARCHIVES: [&str; 4] = ["cuda_cudart-", "libcublas-", "libcurand-", "cudnn-"];

/// The login service exists (from the package, or scripts/autostart.sh), read or not yet by systemd.
pub fn service_installed() -> bool {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    [PathBuf::from("/usr/lib/systemd/user/jaco.service"), home.join(".config/systemd/user/jaco.service")]
        .iter()
        .any(|p| p.exists())
}

pub fn start_service() {
    std::thread::spawn(|| {
        // Just after the package is installed, the user's systemd has not read the new unit yet.
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
        let _ = Command::new("systemctl").args(["--user", "start", "jaco.service"]).status();
    });
}

fn enabled_list() -> Result<String> {
    let out = Command::new("gsettings").args(["get", "org.gnome.shell", "enabled-extensions"]).output()?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn extension_enabled() -> bool {
    enabled_list().is_ok_and(|l| l.contains(&format!("'{UUID}'")))
}

/// Enables the top bar extension. GNOME Shell only discovers an extension installed since the
/// login at the next login, so the setting is written directly when the Shell does not know it yet.
pub fn enable_extension() -> Result<()> {
    if Command::new("gnome-extensions").args(["enable", UUID]).output().is_ok_and(|o| o.status.success()) {
        return Ok(());
    }
    let mut uuids = crate::shortcut::parse_list(&enabled_list()?);
    if !uuids.iter().any(|u| u == UUID) {
        uuids.push(UUID.to_string());
    }
    let formatted = format!("[{}]", uuids.iter().map(|u| format!("'{u}'")).collect::<Vec<_>>().join(", "));
    let ok = Command::new("gsettings").args(["set", "org.gnome.shell", "enabled-extensions", &formatted]).status()?.success();
    if !ok {
        bail!("gsettings could not enable the extension");
    }
    Ok(())
}

/// The download script: next to the binary in the package, in the repository's scripts/ for a
/// development build (target/release/../../scripts).
fn fetch_script() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("no folder for the binary")?;
    [dir.join("fetch-gpu-libs.sh"), dir.join("../../scripts/fetch-gpu-libs.sh")]
        .into_iter()
        .find(|p| p.exists())
        .context("fetch-gpu-libs.sh not found next to jaco-settings")
}

/// Downloads NVIDIA's libraries into the user's folder (blocking: run it on a thread).
pub fn fetch_nvidia_libs() -> Result<()> {
    let out = Command::new(fetch_script()?).arg("--nvidia-only").output().context("cannot run fetch-gpu-libs.sh")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("{}", err.lines().last().unwrap_or("fetch-gpu-libs.sh failed"));
    }
    Ok(())
}

/// How much of NVIDIA's archives is on disk, in percent (99 at most: unpacking comes after).
pub fn nvidia_progress_percent() -> u64 {
    let dl = jaco_core::gpu::user_libs_dir().with_file_name("dl");
    let done: u64 = std::fs::read_dir(dl)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter(|e| NVIDIA_ARCHIVES.iter().any(|a| e.file_name().to_string_lossy().starts_with(a)))
                .filter_map(|e| e.metadata().ok())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0);
    (done * 100 / NVIDIA_BYTES).min(99)
}
