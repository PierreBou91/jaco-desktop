//! The daemon's settings file, `~/.config/jaco/config.toml` (or `$XDG_CONFIG_HOME/jaco/config.toml`).
//! Written with the defaults the first time it is missing, so there is something to edit.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// A model id from `jaco models`.
    pub model: String,
    /// "cuda" (NVIDIA GPU) or "cpu".
    pub provider: String,
    /// "auto", or a language code for models that need one (Canary, Cohere).
    pub language: String,
    /// CPU threads (also used for the parts a GPU model runs on the CPU).
    pub threads: i32,
    /// Start, stop and error sounds.
    pub sounds: bool,
    /// Keep each dictation's audio (and the text typed) in ~/.local/share/jaco/recordings.
    pub save_audio: bool,
    /// Show the words in the field while speaking (underlined until the stop).
    pub live_text: bool,
    /// The settings window's language: "auto" (the system's), "en" or "fr".
    pub ui_language: String,
    /// Where models are kept; empty: ~/.local/share/jaco/models. "~/" is the home folder.
    pub models_dir: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model: "parakeet-v3-fp32".into(),
            provider: "cuda".into(),
            language: "auto".into(),
            threads: 8,
            sounds: true,
            save_audio: false,
            live_text: true,
            ui_language: "auto".into(),
            models_dir: String::new(),
        }
    }
}

const TEMPLATE: &str = r#"# Jaco settings. Restart the daemon (jaco daemon) after a change.

# Which model types your dictation. `jaco models` lists them and says which are on disk.
# Chosen on 2026-11-28 after measuring (docs/measurements.md): Parakeet v3 at full precision.
model = "parakeet-v3-fp32"

# Where it runs: "cuda" (NVIDIA GPU) or "cpu". On a computer without an NVIDIA GPU, use "cpu"
# with model = "parakeet-v3" (the smaller int8 version, as on the phone).
provider = "cuda"

# "auto" lets the model detect French or English on each sentence. Canary and Cohere need a code
# instead ("fr", "en", ...).
language = "auto"

# CPU threads.
threads = 8

# Short sounds when dictation starts, stops, or fails.
sounds = true

# Show the words in the field while you speak (underlined until you stop). Turn it off if an app
# handles that badly: the text is then typed at the stop.
live_text = true

# Keep each dictation's audio and the text typed, in ~/.local/share/jaco/recordings (only on this
# computer), to compare models on your own voice with scripts/compare.sh. Delete them when done.
save_audio = false
"#;

/// The models folder this setting names: "~/" expanded, empty meaning the standard place.
pub fn models_dir(setting: &str) -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    match setting.trim() {
        "" => std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("jaco/models"),
        "~" => home,
        s => match s.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(s),
        },
    }
}

pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
    });
    base.join("jaco/config.toml")
}

impl Config {
    /// Reads the file; writes the commented default one first if it does not exist.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        if !path.exists() {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, TEMPLATE).with_context(|| format!("cannot write {}", path.display()))?;
            eprintln!("[jaco] wrote the default settings to {}", path.display());
        }
        let text = std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        let config: Config = toml::from_str(&text).with_context(|| format!("in {}", path.display()))?;
        // A setting this version does not know (a typo, or one a newer version wrote) is reported,
        // not fatal: a daemon that refuses to start over a stray line is worse than one ignoring it.
        for key in unknown_keys(&text) {
            eprintln!("[jaco] warning: {}: unknown setting {key:?}, ignored", path.display());
        }
        if config.provider != "cuda" && config.provider != "cpu" {
            bail!("in {}: provider must be \"cuda\" or \"cpu\", not {:?}", path.display(), config.provider);
        }
        Ok(config)
    }
}

/// Settings in the text that this version does not know.
pub fn unknown_keys(text: &str) -> Vec<String> {
    const KNOWN: &[&str] =
        &["model", "provider", "language", "threads", "sounds", "save_audio", "live_text", "ui_language", "models_dir"];
    let Ok(table) = text.parse::<toml::Table>() else { return Vec::new() };
    table.keys().filter(|k| !KNOWN.contains(&k.as_str())).cloned().collect()
}

/// A value for [`set`].
pub enum Setting<'a> {
    Text(&'a str),
    Flag(bool),
}

/// Changes one setting in the file, keeping everything else in it (comments, order, other values).
/// A setting missing from the file is added at its end.
pub fn set(path: &Path, key: &str, value: Setting) -> Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut doc: toml_edit::DocumentMut = text.parse().with_context(|| format!("in {}", path.display()))?;
    let v = match value {
        Setting::Text(t) => toml_edit::value(t),
        Setting::Flag(b) => toml_edit::value(b),
    };
    match doc.get_mut(key).and_then(|item| item.as_value_mut()) {
        // Keep the comment written after the value on the same line, if any.
        Some(old) => {
            let decor = old.decor().clone();
            *old = v.into_value().expect("a plain value");
            *old.decor_mut() = decor;
        }
        None => doc[key] = v,
    }
    // Check the result still reads as settings before writing it.
    let new = doc.to_string();
    toml::from_str::<Config>(&new).with_context(|| format!("{key} would make the settings unreadable"))?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, new)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_template_reads_as_the_defaults() {
        let c: Config = toml::from_str(TEMPLATE).unwrap();
        let d = Config::default();
        assert_eq!(
            (c.model, c.provider, c.language, c.threads, c.sounds, c.save_audio, c.live_text, c.ui_language, c.models_dir),
            (d.model, d.provider, d.language, d.threads, d.sounds, d.save_audio, d.live_text, d.ui_language, d.models_dir)
        );
    }

    #[test]
    fn set_keeps_comments_and_other_values() {
        let dir = std::env::temp_dir().join(format!("jaco-config-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, TEMPLATE).unwrap();
        set(&path, "model", Setting::Text("whisper-large-v3")).unwrap();
        set(&path, "live_text", Setting::Flag(false)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# Which model types your dictation."));
        let c: Config = toml::from_str(&text).unwrap();
        assert_eq!((c.model.as_str(), c.live_text, c.sounds), ("whisper-large-v3", false, true));
        assert!(set(&path, "sounds", Setting::Text("loud")).is_err()); // would not read as a flag
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_typo_is_reported_not_fatal() {
        let text = "modle = \"x\"\nsounds = false";
        let c: Config = toml::from_str(text).unwrap();
        assert!(!c.sounds);
        assert_eq!(unknown_keys(text), vec!["modle".to_string()]);
        assert!(unknown_keys(TEMPLATE).is_empty(), "the template uses only known settings");
    }
}
