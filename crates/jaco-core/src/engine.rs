//! A loaded speech-to-text model: any sherpa-onnx offline model, wired from its [`Kind`].

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use sherpa_onnx::{
    OfflineCanaryModelConfig, OfflineCohereTranscribeModelConfig, OfflineModelConfig,
    OfflineOmnilingualAsrCtcModelConfig, OfflineQwen3ASRModelConfig, OfflineRecognizer,
    OfflineRecognizerConfig, OfflineTransducerModelConfig, OfflineWhisperModelConfig,
};

use crate::SAMPLE_RATE;
use crate::models::{Kind, ModelSpec};

/// Where ONNX Runtime runs the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Cpu,
    Cuda,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Cpu => "cpu",
            Provider::Cuda => "cuda",
        }
    }
}

/// Settings that change how a model is loaded; a different value means a reload.
#[derive(Clone, Debug)]
pub struct EngineOptions {
    pub provider: Provider,
    pub threads: i32,
    /// "auto" or an ISO language code.
    pub language: String,
    /// Let sherpa-onnx and ONNX Runtime print their own logs (shows which provider really runs).
    pub debug: bool,
}

pub struct Transcriber {
    pub spec: &'static ModelSpec,
    pub options: EngineOptions,
    /// How long creating the recognizer took (reading files, building ONNX sessions).
    pub load_time: Duration,
    recognizer: OfflineRecognizer,
}

impl Transcriber {
    pub fn load(spec: &'static ModelSpec, models_dir: &Path, options: EngineOptions) -> Result<Self> {
        let dir = models_dir.join(spec.dir);
        if !dir.is_dir() {
            bail!("model folder not found: {}", dir.display());
        }
        let language = spec.effective_language(&options.language)?;
        if options.provider == Provider::Cuda {
            crate::gpu::preload()?;
        }
        let mut config = OfflineRecognizerConfig::default();
        config.feat_config.sample_rate = SAMPLE_RATE as i32;
        config.feat_config.feature_dim = spec.feature_dim;
        config.model_config = model_config(spec, &dir, language, &options)?;

        let start = Instant::now();
        let recognizer = OfflineRecognizer::create(&config)
            .with_context(|| format!("sherpa-onnx could not load {} on {}", spec.id, options.provider.as_str()))?;
        if options.provider == Provider::Cuda && !crate::gpu::cuda_provider_loaded() {
            bail!(
                "CUDA was asked for but ONNX Runtime fell back to the CPU \
                 (run with --debug to see why; is this a GPU build?)"
            );
        }
        Ok(Self { spec, options, load_time: start.elapsed(), recognizer })
    }

    /// Transcribes 16 kHz mono samples in [-1, 1].
    pub fn transcribe(&self, samples: &[f32]) -> String {
        let stream = self.recognizer.create_stream();
        stream.accept_waveform(SAMPLE_RATE as i32, samples);
        self.recognizer.decode(&stream);
        stream.get_result().map(|r| r.text.trim().to_string()).unwrap_or_default()
    }
}

fn model_config(
    spec: &ModelSpec,
    dir: &Path,
    language: Option<String>,
    o: &EngineOptions,
) -> Result<OfflineModelConfig> {
    let file = |name: &str| -> Result<Option<String>> {
        let p = dir.join(name);
        if !p.exists() {
            bail!("missing model file {}", p.display());
        }
        Ok(Some(path_string(p)))
    };
    // Whisper packages prefix their files ("turbo-encoder.int8.onnx"): match on the end of the name.
    let ending = |suffix: &str| -> Result<Option<String>> {
        let found = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(suffix)));
        match found {
            Some(p) => Ok(Some(path_string(p))),
            None => bail!("{}: no file ending with {suffix} in {}", spec.id, dir.display()),
        }
    };

    let w = |stem: &str| format!("{stem}{}", spec.weights);
    let mut c = OfflineModelConfig::default();
    match spec.kind {
        Kind::NemoTransducer => {
            c.transducer = OfflineTransducerModelConfig {
                encoder: file(&w("encoder"))?,
                decoder: file(&w("decoder"))?,
                joiner: file(&w("joiner"))?,
            };
            c.tokens = file("tokens.txt")?;
            c.model_type = Some("nemo_transducer".into());
        }
        Kind::Canary => {
            c.canary = OfflineCanaryModelConfig {
                encoder: file(&w("encoder"))?,
                decoder: file(&w("decoder"))?,
                src_lang: language.clone(),
                tgt_lang: language,
                use_pnc: true,
            };
            c.tokens = file("tokens.txt")?;
        }
        Kind::Whisper => {
            c.whisper = OfflineWhisperModelConfig {
                encoder: ending(&w("-encoder"))?,
                decoder: ending(&w("-decoder"))?,
                language: Some(language.unwrap_or_default()),
                task: Some("transcribe".into()),
                ..Default::default()
            };
            c.tokens = ending("tokens.txt")?;
        }
        Kind::Qwen3Asr => {
            c.qwen3_asr = OfflineQwen3ASRModelConfig {
                conv_frontend: file("conv_frontend.onnx")?,
                encoder: file(&w("encoder"))?,
                decoder: file(&w("decoder"))?,
                tokenizer: file("tokenizer")?,
                ..Default::default()
            };
        }
        Kind::OmnilingualCtc => {
            c.omnilingual = OfflineOmnilingualAsrCtcModelConfig { model: file(&w("model"))? };
            c.tokens = file("tokens.txt")?;
        }
        Kind::CohereTranscribe => {
            c.cohere_transcribe = OfflineCohereTranscribeModelConfig {
                encoder: file(&w("encoder"))?,
                decoder: file(&w("decoder"))?,
                language,
                use_punct: true,
                use_itn: true,
            };
            c.tokens = file("tokens.txt")?;
        }
    }
    c.num_threads = o.threads;
    c.provider = Some(o.provider.as_str().into());
    c.debug = o.debug;
    Ok(c)
}

fn path_string(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}
