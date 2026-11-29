//! Jaco's GNOME keyboard shortcut, read and written as `scripts/gnome-shortcut.sh` does: one custom
//! keybinding entry, `/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/jaco/`.

use std::process::Command;

use anyhow::{Context, Result, bail};

const SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const ENTRY: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/jaco/";
const COMMAND: &str = "gdbus call --session --dest dev.pbou.Jaco --object-path /dev/pbou/Jaco --method dev.pbou.Jaco.Toggle";

fn gsettings(args: &[&str]) -> Result<String> {
    let out = Command::new("gsettings").args(args).output().context("cannot run gsettings")?;
    if !out.status.success() {
        bail!("gsettings {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn entry_schema() -> String {
    format!("{SCHEMA}.custom-keybinding:{ENTRY}")
}

/// The accelerator in GNOME's spelling (`<Super><Alt>space`), or None if no shortcut is set.
pub fn current() -> Option<String> {
    let list = gsettings(&["get", SCHEMA, "custom-keybindings"]).ok()?;
    if !list.contains(ENTRY) {
        return None;
    }
    let binding = gsettings(&["get", &entry_schema(), "binding"]).ok()?;
    let b = binding.trim_matches('\'').to_string();
    (!b.is_empty()).then_some(b)
}

/// Sets the shortcut, adding Jaco's entry to GNOME's list if it is not there yet.
pub fn set(accelerator: &str) -> Result<()> {
    let schema = entry_schema();
    gsettings(&["set", &schema, "name", "Jaco dictation"])?;
    gsettings(&["set", &schema, "command", COMMAND])?;
    gsettings(&["set", &schema, "binding", accelerator])?;
    let list = gsettings(&["get", SCHEMA, "custom-keybindings"])?;
    if !list.contains(ENTRY) {
        let mut paths = parse_list(&list);
        paths.push(ENTRY.to_string());
        let formatted = format!("[{}]", paths.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", "));
        gsettings(&["set", SCHEMA, "custom-keybindings", &formatted])?;
    }
    Ok(())
}

/// GSettings' printed string list (`@as []` or `['/a/', '/b/']`) as paths.
pub(crate) fn parse_list(s: &str) -> Vec<String> {
    s.trim_start_matches("@as").trim().trim_start_matches('[').trim_end_matches(']')
        .split(',')
        .map(|p| p.trim().trim_matches('\'').to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// `<Super><Alt>space` as `Super+Alt+Space`, for display.
pub fn pretty(accelerator: &str) -> String {
    let mut parts = Vec::new();
    let mut rest = accelerator;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else { break };
        let m = &rest[start + 1..start + end];
        parts.push(match m {
            "Primary" | "Control" | "Ctrl" => "Ctrl".to_string(),
            other => other.to_string(),
        });
        rest = &rest[start + end + 1..];
    }
    let mut key = rest.to_string();
    if let Some(first) = key.get(..1) {
        key = first.to_uppercase() + &key[1..];
    }
    parts.push(key);
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_names() {
        assert!(parse_list("@as []").is_empty());
        assert_eq!(parse_list("['/a/', '/b/']"), vec!["/a/", "/b/"]);
        assert_eq!(pretty("<Super><Alt>space"), "Super+Alt+Space");
        assert_eq!(pretty("<Primary><Shift>d"), "Ctrl+Shift+D");
    }
}
