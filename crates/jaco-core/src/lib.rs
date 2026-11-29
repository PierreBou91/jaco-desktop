//! Jaco's platform-independent core: audio in, models, transcription, measurements.

pub mod audio;
pub mod config;
pub mod cues;
pub mod download;
pub mod engine;
pub mod gpu;
pub mod models;
pub mod segmenter;
pub mod text;
pub mod wer;

/// Audio everywhere in Jaco is 16 kHz mono f32 in [-1, 1].
pub const SAMPLE_RATE: u32 = 16_000;

/// Where the model packages live: `$JACO_MODELS_DIR`, else the settings file's `models_dir`, else
/// `~/.local/share/jaco/models`.
pub fn default_models_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("JACO_MODELS_DIR") {
        return d.into();
    }
    let setting = std::fs::read_to_string(config::default_path())
        .ok()
        .and_then(|t| toml::from_str::<config::Config>(&t).ok())
        .map(|c| c.models_dir)
        .unwrap_or_default();
    config::models_dir(&setting)
}
