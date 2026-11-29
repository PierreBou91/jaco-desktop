//! `jaco`: try and measure speech-to-text models from the terminal.

use std::io::BufRead;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::Result;
use clap::{Args, Parser, Subcommand, ValueEnum};
use jaco_core::engine::{EngineOptions, Provider, Transcriber};
use jaco_core::{SAMPLE_RATE, audio, models, wer};

#[derive(Parser)]
#[command(name = "jaco", version, about = "Offline speech to text: try models, measure them, run the dictation daemon")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the known models and whether they are on disk.
    Models,
    /// Download a model (pinned by commit, each file checked by size and SHA-256).
    Fetch {
        /// Model id (see `jaco models`); default: the default model.
        #[arg(default_value = "parakeet-v3-fp32")]
        model: String,
        #[arg(long, default_value_os_t = jaco_core::default_models_dir())]
        models_dir: PathBuf,
    },
    /// Transcribe WAV files. A `.txt` next to a WAV is taken as its reference and gives a WER.
    Transcribe {
        #[command(flatten)]
        engine: EngineArgs,
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Record from the microphone until Enter, then transcribe.
    Listen {
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Run the dictation daemon with the settings of ~/.config/jaco/config.toml (written with the
    /// defaults if missing); the options below override them for this run.
    Daemon {
        #[arg(short, long)]
        model: Option<String>,
        #[arg(short, long, value_enum)]
        provider: Option<ProviderArg>,
        #[arg(short, long)]
        lang: Option<String>,
        #[arg(short, long)]
        threads: Option<i32>,
        /// Another settings file.
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        debug: bool,
        #[arg(long, default_value_os_t = jaco_core::default_models_dir())]
        models_dir: PathBuf,
        /// No start, stop and error sounds.
        #[arg(long)]
        no_sounds: bool,
        /// Type the text at the stop only, without showing it while speaking.
        #[arg(long)]
        no_live_text: bool,
        /// Save each dictation's audio as a WAV, in ~/.local/share/jaco/recordings (stays on this
        /// computer; to replay it through other models with `jaco transcribe --vad`).
        #[arg(long)]
        save_audio: bool,
    },
}

#[derive(Args)]
struct EngineArgs {
    /// Model id (see `jaco models`).
    #[arg(short, long, default_value = "parakeet-v3")]
    model: String,
    #[arg(short, long, value_enum, default_value_t = ProviderArg::Cpu)]
    provider: ProviderArg,
    /// CPU threads for ONNX Runtime.
    #[arg(short, long, default_value_t = 8)]
    threads: i32,
    /// "auto" or an ISO code (fr, en...). Canary and Cohere need one.
    #[arg(short, long, default_value = "auto")]
    lang: String,
    /// Show sherpa-onnx and ONNX Runtime logs.
    #[arg(long)]
    debug: bool,
    /// Cut the audio into sentences at the pauses first (Silero VAD), as the daemon does.
    #[arg(long)]
    vad: bool,
    /// Folder holding the model packages.
    #[arg(long, default_value_os_t = jaco_core::default_models_dir())]
    models_dir: PathBuf,
}

#[derive(Clone, Copy, ValueEnum)]
enum ProviderArg {
    Cpu,
    Cuda,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Models => {
            let dir = jaco_core::default_models_dir();
            for m in models::CATALOG {
                let state = if jaco_core::download::on_disk(m, &dir) {
                    "on disk".to_string()
                } else if let Some(src) = &m.source {
                    format!("missing, `jaco fetch {}` ({:.1} GB, {})", m.id, src.size() as f64 / 1e9, src.license)
                } else {
                    "missing".to_string()
                };
                println!("{:<18} {:<34} {state}", m.id, m.name);
            }
            Ok(())
        }
        Command::Fetch { model, models_dir } => {
            let spec = models::find(&model)?;
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let mut last = 0;
            jaco_core::download::fetch(spec, &models_dir, &cancel, &mut |done, total| {
                let pct = done * 100 / total.max(1);
                if pct != last || done == total {
                    last = pct;
                    eprint!("\r{}: {pct:3} % of {:.2} GB", spec.id, total as f64 / 1e9);
                }
            })?;
            eprintln!("\n{} is on disk and checked", spec.id);
            Ok(())
        }
        Command::Transcribe { engine, files } => transcribe(engine, files),
        Command::Listen { engine } => listen(engine),
        Command::Daemon { model, provider, lang, threads, config, debug, models_dir, no_sounds, no_live_text, save_audio } => {
            let path = config.unwrap_or_else(jaco_core::config::default_path);
            let c = jaco_core::config::Config::load_or_create(&path)?;
            eprintln!("[jaco] settings from {}", path.display());
            let engine = EngineArgs {
                model: model.unwrap_or(c.model),
                provider: provider.unwrap_or(if c.provider == "cpu" { ProviderArg::Cpu } else { ProviderArg::Cuda }),
                threads: threads.unwrap_or(c.threads),
                lang: lang.unwrap_or(c.language),
                debug,
                vad: false,
                models_dir,
            };
            let no_sounds = no_sounds || !c.sounds;
            let save_audio = (save_audio || c.save_audio).then(|| {
                let home = std::env::var_os("HOME").unwrap_or_default();
                PathBuf::from(home).join(".local/share/jaco/recordings")
            });
            let live_text = c.live_text && !no_live_text;
            let exit = jaco_daemon::run(move || load(&engine), jaco_daemon::Options { sounds: !no_sounds, save_audio, live_text })?;
            if exit == jaco_daemon::Exit::Reload {
                // The same program again, same options, same process (a service stays the same unit).
                use std::os::unix::process::CommandExt;
                let err = std::process::Command::new(std::env::current_exe()?).args(std::env::args_os().skip(1)).exec();
                return Err(err.into());
            }
            Ok(())
        }
    }
}

fn load(a: &EngineArgs) -> Result<Transcriber> {
    let spec = models::find(&a.model)?;
    let provider = match a.provider {
        ProviderArg::Cpu => Provider::Cpu,
        ProviderArg::Cuda => Provider::Cuda,
    };
    let options = EngineOptions { provider, threads: a.threads, language: a.lang.clone(), debug: a.debug };
    eprintln!("loading {} on {} ({} threads)...", spec.name, provider.as_str(), a.threads);
    let t = Transcriber::load(spec, &a.models_dir, options)?;
    eprintln!("loaded in {:.2} s", t.load_time.as_secs_f64());

    // The first run pays one-off costs (memory arenas, GPU kernel choice): time it apart.
    let start = Instant::now();
    t.transcribe(&vec![0.0; SAMPLE_RATE as usize]);
    eprintln!("warm-up (1 s of silence) in {:.2} s", start.elapsed().as_secs_f64());
    Ok(t)
}

fn transcribe(a: EngineArgs, files: Vec<PathBuf>) -> Result<()> {
    let t = load(&a)?;
    let (mut audio_s, mut work_s, mut total) = (0.0, 0.0, wer::Score::default());
    let mut scored = 0;
    for f in &files {
        let samples = audio::read_wav(f)?;
        let secs = samples.len() as f64 / SAMPLE_RATE as f64;
        let start = Instant::now();
        let text = run_model(&t, &samples, a.vad)?;
        let took = start.elapsed().as_secs_f64();
        audio_s += secs;
        work_s += took;

        let name = f.file_name().unwrap_or_default().to_string_lossy();
        let mut line = format!("{name}: {secs:.1} s audio, {took:.3} s, RTF {:.3}", took / secs);
        if let Ok(reference) = std::fs::read_to_string(f.with_extension("txt")) {
            let s = wer::score(&reference, &text);
            total = total + s;
            scored += 1;
            line += &format!(", WER {:.1} %", s.percent());
        }
        println!("{line}\n  {text}");
    }
    if files.len() > 1 {
        print!("\nTOTAL {} files, {audio_s:.1} s audio, {work_s:.2} s, RTF {:.3}", files.len(), work_s / audio_s);
        if scored > 0 {
            print!(", WER {:.1} % ({} errors / {} words)", total.percent(), total.errors, total.words);
        }
        println!();
    }
    Ok(())
}

fn listen(a: EngineArgs) -> Result<()> {
    let t = load(&a)?;
    let rec = audio::Recorder::start()?;
    eprintln!("recording from {:?}: speak, then press Enter", rec.device_name);
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    let samples = rec.stop();
    let secs = samples.len() as f64 / SAMPLE_RATE as f64;
    if secs < 0.1 {
        anyhow::bail!("nothing was recorded ({secs:.2} s of audio)");
    }
    let start = Instant::now();
    let text = run_model(&t, &samples, a.vad)?;
    let took = start.elapsed().as_secs_f64();
    eprintln!("{secs:.1} s audio, transcribed in {took:.3} s (RTF {:.3})", took / secs);
    println!("{text}");
    Ok(())
}

/// The whole audio in one go, or sentence by sentence (the time includes the cutting).
fn run_model(t: &Transcriber, samples: &[f32], vad: bool) -> Result<String> {
    if !vad {
        return Ok(t.transcribe(samples));
    }
    let sentences = jaco_core::segmenter::Segmenter::split(samples)?;
    let texts: Vec<String> = sentences.iter().map(|s| t.transcribe(s)).filter(|t| !t.is_empty()).collect();
    Ok(jaco_core::text::join_pieces(&texts))
}
