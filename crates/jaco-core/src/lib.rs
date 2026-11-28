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

/// Where the sherpa-onnx model packages live: `$JACO_MODELS_DIR`, else `~/models/stt`.
pub fn default_models_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("JACO_MODELS_DIR") {
        return d.into();
    }
    let home = std::env::var_os("HOME").unwrap_or_default();
    std::path::PathBuf::from(home).join("models/stt")
}
