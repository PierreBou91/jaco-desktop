//! The models Jaco knows how to load, and how each one deals with the spoken language.
//!
//! For now every model is a sherpa-onnx package already unpacked under the models folder
//! (`~/models/stt` by default). Download URLs pinned by size and SHA-256 come with step 4.

use anyhow::{Result, bail};

/// Which sherpa-onnx model family a package belongs to: it decides how the files are wired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    NemoTransducer,
    Canary,
    Whisper,
    Qwen3Asr,
    OmnilingualCtc,
    CohereTranscribe,
}

/// How a model deals with the spoken language.
#[derive(Clone, Copy, Debug)]
pub enum Languages {
    /// Detects the language by itself and takes no setting.
    Auto,
    /// Must be told the language, among these codes.
    Choose(&'static [&'static str]),
    /// Can be told the language, or detect it.
    ChooseOrAuto,
}

#[derive(Debug)]
pub struct ModelSpec {
    pub id: &'static str,
    pub name: &'static str,
    /// Folder name under the models folder.
    pub dir: &'static str,
    pub kind: Kind,
    pub languages: Languages,
    pub feature_dim: i32,
    /// Ending of the weight files: ".int8.onnx" for quantised builds, ".onnx" for full precision.
    pub weights: &'static str,
}

const INT8: &str = ".int8.onnx";
const FP16: &str = ".fp16.onnx";
const FP32: &str = ".onnx";

/// The 25 European languages of NVIDIA's Parakeet v3 and Canary 1B v2.
const EU25: &[&str] = &[
    "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt",
    "pl", "pt", "ro", "sk", "sl", "es", "sv", "ru", "uk",
];

pub const CATALOG: &[ModelSpec] = &[
    ModelSpec {
        id: "parakeet-v3",
        name: "Parakeet TDT 0.6B v3 (int8)",
        dir: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
        kind: Kind::NemoTransducer,
        languages: Languages::Auto,
        feature_dim: 80,
        weights: INT8,
    },
    ModelSpec {
        id: "canary-180m",
        name: "Canary 180M Flash (int8)",
        dir: "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
        kind: Kind::Canary,
        languages: Languages::Choose(&["en", "es", "de", "fr"]),
        feature_dim: 128,
        weights: INT8,
    },
    ModelSpec {
        id: "cohere-2b",
        name: "Cohere Transcribe 2B (int8)",
        dir: "sherpa-onnx-cohere-transcribe-14-lang-int8-2026-04-01",
        kind: Kind::CohereTranscribe,
        languages: Languages::Choose(&[
            "en", "fr", "de", "it", "es", "pt", "el", "nl", "pl", "zh", "ja", "ko", "vi", "ar",
        ]),
        feature_dim: 128,
        weights: INT8,
    },
    ModelSpec {
        id: "qwen3-0.6b",
        name: "Qwen3-ASR 0.6B (int8)",
        dir: "sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25",
        kind: Kind::Qwen3Asr,
        languages: Languages::Auto,
        feature_dim: 128,
        weights: INT8,
    },
    ModelSpec {
        id: "omnilingual-300m",
        name: "Omnilingual ASR 300M CTC (int8)",
        dir: "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-v2-int8-2026-02-05",
        kind: Kind::OmnilingualCtc,
        languages: Languages::Auto,
        feature_dim: 80,
        weights: INT8,
    },
    ModelSpec {
        id: "whisper-turbo",
        name: "Whisper large-v3 turbo (int8)",
        dir: "sherpa-onnx-whisper-turbo",
        kind: Kind::Whisper,
        languages: Languages::ChooseOrAuto,
        // sherpa-onnx reads Whisper's mel size from the model itself; 80 is what the phone app passes.
        feature_dim: 80,
        weights: INT8,
    },
    ModelSpec {
        id: "whisper-small",
        name: "Whisper small (int8)",
        dir: "sherpa-onnx-whisper-small",
        kind: Kind::Whisper,
        languages: Languages::ChooseOrAuto,
        feature_dim: 80,
        weights: INT8,
    },
    ModelSpec {
        id: "whisper-small-fp32",
        name: "Whisper small (fp32)",
        dir: "sherpa-onnx-whisper-small",
        kind: Kind::Whisper,
        languages: Languages::ChooseOrAuto,
        feature_dim: 80,
        weights: FP32,
    },
    // Heavier, full or half precision: for the GPU (scripts/fetch-models.sh).
    ModelSpec {
        id: "parakeet-v3-fp32",
        name: "Parakeet TDT 0.6B v3 (fp32)",
        dir: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3",
        kind: Kind::NemoTransducer,
        languages: Languages::Auto,
        feature_dim: 80,
        weights: FP32,
    },
    ModelSpec {
        id: "whisper-large-v3",
        name: "Whisper large-v3 (fp32)",
        dir: "sherpa-onnx-whisper-large-v3",
        kind: Kind::Whisper,
        languages: Languages::ChooseOrAuto,
        feature_dim: 80,
        weights: FP32,
    },
    ModelSpec {
        id: "canary-1b-v2",
        name: "Canary 1B v2 (fp16)",
        dir: "sherpa-onnx-nemo-canary-1b-v2-fp16",
        kind: Kind::Canary,
        languages: Languages::Choose(EU25),
        feature_dim: 128,
        weights: FP16,
    },
];

pub fn find(id: &str) -> Result<&'static ModelSpec> {
    match CATALOG.iter().find(|m| m.id == id) {
        Some(m) => Ok(m),
        None => {
            let ids: Vec<_> = CATALOG.iter().map(|m| m.id).collect();
            bail!("unknown model {id:?}, known: {}", ids.join(", "))
        }
    }
}

impl ModelSpec {
    /// The language code to pass to the model, or None to let it detect the language.
    /// `wanted` is "auto" or an ISO code.
    pub fn effective_language(&self, wanted: &str) -> Result<Option<String>> {
        let auto = wanted == "auto";
        match self.languages {
            Languages::Auto => Ok(None),
            Languages::ChooseOrAuto => Ok((!auto).then(|| wanted.to_string())),
            Languages::Choose(codes) => {
                if auto {
                    bail!("{} cannot detect the language: pass --lang (one of {})", self.id, codes.join(", "))
                }
                if !codes.contains(&wanted) {
                    bail!("{} does not support {wanted:?} (one of {})", self.id, codes.join(", "))
                }
                Ok(Some(wanted.to_string()))
            }
        }
    }
}
