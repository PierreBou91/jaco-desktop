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
    /// Where to download it from, pinned; None for models only used from an existing folder.
    pub source: Option<Source>,
    /// What was measured (docs/measurements.md), shown when choosing a model.
    pub measured: Option<Measured>,
}

/// A model's files on Hugging Face, pinned by commit, each by size and SHA-256 (the phone app's
/// rule: never a mutable URL without hashes).
#[derive(Debug)]
pub struct Source {
    pub repo: &'static str,
    pub commit: &'static str,
    pub files: &'static [ModelFile],
    /// The model's licence, as its publisher gives it.
    pub license: &'static str,
}

#[derive(Debug)]
pub struct ModelFile {
    pub path: &'static str,
    pub size: u64,
    /// None for small text files Hugging Face gives no hash for: the commit pins them.
    pub sha256: Option<&'static str>,
}

impl Source {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Measured on 2026-11-28 (docs/measurements.md): mean WER over French and English clips and
/// 3.5-minute files, and seconds of work for 10 s of speech, on the provider it is meant for.
#[derive(Debug, Clone, Copy)]
pub struct Measured {
    pub wer_percent: f32,
    pub seconds_per_10s: f32,
    pub gpu: bool,
}

const fn file(path: &'static str, size: u64, sha256: &'static str) -> ModelFile {
    ModelFile { path, size, sha256: Some(sha256) }
}

const fn text_file(path: &'static str, size: u64) -> ModelFile {
    ModelFile { path, size, sha256: None }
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
        source: Some(Source {
            repo: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
            commit: "2bda32ec70b097a55adaa07d9a7173915b43cc78",
            files: &[
                file("encoder.int8.onnx", 652_184_281, "acfc2b4456377e15d04f0243af540b7fe7c992f8d898d751cf134c3a55fd2247"),
                file("decoder.int8.onnx", 11_845_275, "179e50c43d1a9de79c8a24149a2f9bac6eb5981823f2a2ed88d655b24248db4e"),
                file("joiner.int8.onnx", 6_355_277, "3164c13fc2821009440d20fcb5fdc78bff28b4db2f8d0f0b329101719c0948b3"),
                file("tokens.txt", 93_939, "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
            ],
            license: "CC-BY-4.0",
        }),
        measured: Some(Measured { wer_percent: 7.2, seconds_per_10s: 0.3, gpu: false }),
    },
    ModelSpec {
        id: "canary-180m",
        name: "Canary 180M Flash (int8)",
        dir: "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
        kind: Kind::Canary,
        languages: Languages::Choose(&["en", "es", "de", "fr"]),
        feature_dim: 128,
        weights: INT8,
        source: None,
        measured: None,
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
        source: None,
        measured: None,
    },
    ModelSpec {
        id: "qwen3-0.6b",
        name: "Qwen3-ASR 0.6B (int8)",
        dir: "sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25",
        kind: Kind::Qwen3Asr,
        languages: Languages::Auto,
        feature_dim: 128,
        weights: INT8,
        source: None,
        measured: None,
    },
    ModelSpec {
        id: "omnilingual-300m",
        name: "Omnilingual ASR 300M CTC (int8)",
        dir: "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-v2-int8-2026-02-05",
        kind: Kind::OmnilingualCtc,
        languages: Languages::Auto,
        feature_dim: 80,
        weights: INT8,
        source: None,
        measured: None,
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
        source: None,
        measured: None,
    },
    ModelSpec {
        id: "whisper-small",
        name: "Whisper small (int8)",
        dir: "sherpa-onnx-whisper-small",
        kind: Kind::Whisper,
        languages: Languages::ChooseOrAuto,
        feature_dim: 80,
        weights: INT8,
        source: None,
        measured: None,
    },
    ModelSpec {
        id: "whisper-small-fp32",
        name: "Whisper small (fp32)",
        dir: "sherpa-onnx-whisper-small",
        kind: Kind::Whisper,
        languages: Languages::ChooseOrAuto,
        feature_dim: 80,
        weights: FP32,
        source: None,
        measured: None,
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
        source: Some(Source {
            repo: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3",
            commit: "5fcc0122fe87e8365e339e467af90c67b746218f",
            files: &[
                file("encoder.onnx", 41_838_346, "36b758364dfddce472b9a9f75bf6049bbd35c886d7927e3eda80d4ceb3348512"),
                file("encoder.weights", 2_435_420_160, "3af3f51af5f2d01dbbf5af47d42c7962a2c205f11004254bb4f2b979862f39a8"),
                file("decoder.onnx", 47_233_744, "caed31af1bb08edcc09a01a1c3cbb4d4eb5bfdb9c4e5f307012f84bbf5dbfdbc"),
                file("joiner.onnx", 25_286_331, "0f294e5ba9021a3d80e492de94abe4c116f0afce78452c7debb5dd07690d0340"),
                text_file("tokens.txt", 93_939),
            ],
            license: "CC-BY-4.0",
        }),
        measured: Some(Measured { wer_percent: 5.8, seconds_per_10s: 0.1, gpu: true }),
    },
    ModelSpec {
        id: "whisper-large-v3",
        name: "Whisper large-v3 (fp32)",
        dir: "sherpa-onnx-whisper-large-v3",
        kind: Kind::Whisper,
        languages: Languages::ChooseOrAuto,
        feature_dim: 80,
        weights: FP32,
        source: Some(Source {
            repo: "csukuangfj/sherpa-onnx-whisper-large-v3",
            commit: "2a6507094dd6020d939d78e3f1834a1d06267fca",
            files: &[
                file("large-v3-encoder.onnx", 762_135, "a55051fb0570a1a1c1d05b57988b949bf029fee2bd218245250720353076b756"),
                file("large-v3-encoder.weights", 2_967_470_080, "23ed0376b33fd0e2b9de5043ca2830ce5cdb0219ef18f79ced25987fe38e1cb4"),
                file("large-v3-decoder.onnx", 2_835_288, "fc6e718cd7863e5d7330fb581347cb397dee756a0ed2063990f37ca20a4ad666"),
                file("large-v3-decoder.weights", 3_206_492_160, "b66bdf300b57c68ef7b31b2e4038fcd1377a105928af1ef621afd4dce7aa6b49"),
                text_file("large-v3-tokens.txt", 816_730),
            ],
            license: "MIT",
        }),
        measured: Some(Measured { wer_percent: 4.8, seconds_per_10s: 0.7, gpu: true }),
    },
    ModelSpec {
        id: "canary-1b-v2",
        name: "Canary 1B v2 (fp16)",
        dir: "sherpa-onnx-nemo-canary-1b-v2-fp16",
        kind: Kind::Canary,
        languages: Languages::Choose(EU25),
        feature_dim: 128,
        weights: FP16,
        source: Some(Source {
            repo: "Sarphix/canary-1b-v2-sherpa-onnx-int8",
            commit: "7d513cd4f39f6c7dc75c13a284b5e345b37f6198",
            files: &[
                file("encoder.fp16.onnx", 1_644_472_275, "8505ac066a56480a63cad2ef9fc2f67022e43f202998bbb5819c956bdec0db72"),
                file("decoder.fp16.onnx", 338_252_012, "4edc4237dee4822e7f42b4ea81f5e46b706ca9869d16c37f1581d6c4e5d2ead9"),
                text_file("tokens.txt", 224_406),
            ],
            license: "CC-BY-4.0",
        }),
        measured: Some(Measured { wer_percent: 5.0, seconds_per_10s: 0.3, gpu: true }),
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
