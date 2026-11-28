//! One dictation: records, cuts the speech into sentences at the pauses, and transcribes each
//! sentence while the next one is spoken. At the stop only the last sentence is left to do, however
//! long the dictation. Platform-neutral.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use jaco_core::SAMPLE_RATE;
use jaco_core::audio::Recorder;
use jaco_core::engine::Transcriber;
use jaco_core::segmenter::Segmenter;

/// How often new microphone audio goes to the sentence cutter.
const POLL: Duration = Duration::from_millis(100);
/// How often the sentence being spoken is transcribed again for the live text (as on the phone).
const PREVIEW_EVERY: Duration = Duration::from_millis(500);
/// Shorter unfinished audio is not worth a preview.
const PREVIEW_MIN: usize = SAMPLE_RATE as usize * 3 / 10;

/// Where live previews go, set once the field is held (the recording starts before that).
pub type PreviewSlot = Arc<Mutex<Option<Arc<dyn Fn(&str) + Send + Sync>>>>;

/// The model, shared between the loading thread and the sessions.
#[derive(Default)]
pub struct ModelSlot {
    state: Mutex<Slot>,
    ready: Condvar,
}

#[derive(Default)]
enum Slot {
    #[default]
    Loading,
    Ready(Arc<Transcriber>),
    Failed(String),
}

impl ModelSlot {
    pub fn set(&self, result: Result<Transcriber, String>) {
        *self.state.lock().unwrap() = match result {
            Ok(t) => Slot::Ready(Arc::new(t)),
            Err(e) => Slot::Failed(e),
        };
        self.ready.notify_all();
    }

    pub fn is_ready(&self) -> bool {
        matches!(*self.state.lock().unwrap(), Slot::Ready(_))
    }

    fn try_get(&self) -> Option<Arc<Transcriber>> {
        match &*self.state.lock().unwrap() {
            Slot::Ready(t) => Some(t.clone()),
            _ => None,
        }
    }

    fn wait(&self) -> Result<Arc<Transcriber>> {
        let mut s = self.state.lock().unwrap();
        loop {
            match &*s {
                Slot::Ready(t) => return Ok(t.clone()),
                Slot::Failed(e) => return Err(anyhow!("the model did not load: {e}")),
                Slot::Loading => s = self.ready.wait(s).unwrap(),
            }
        }
    }
}

/// What a finished dictation gives.
pub struct Outcome {
    /// The sentences joined with spaces; empty if no speech was heard.
    pub text: String,
    pub sentences: usize,
    /// Speech sent to the model (pauses excluded).
    pub speech: Duration,
    /// Time spent transcribing, in total, and after the stop (what the user waits for).
    pub transcribing: Duration,
    pub after_stop: Duration,
}

pub struct Session {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Result<Outcome>>,
    pub device_name: String,
}

impl Session {
    /// `save_to`: a folder where the whole recording is saved as a WAV once the dictation ends.
    pub fn start(model: Arc<ModelSlot>, save_to: Option<PathBuf>, preview: PreviewSlot) -> Result<Self> {
        let recorder = Recorder::start()?;
        let segmenter = Segmenter::new()?;
        let device_name = recorder.device_name.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("jaco-session".into())
            .spawn(move || run(recorder, segmenter, &model, &flag, save_to, &preview))?;
        Ok(Self { stop, thread, device_name })
    }

    /// Stops recording, waits for the last sentences, and returns the whole text.
    pub fn finish(self) -> Result<Outcome> {
        self.stop.store(true, Ordering::Release);
        self.thread.join().map_err(|_| anyhow!("the dictation thread crashed"))?
    }
}

fn run(
    mut recorder: Recorder,
    mut segmenter: Segmenter,
    model: &ModelSlot,
    stop: &AtomicBool,
    save_to: Option<PathBuf>,
    preview: &PreviewSlot,
) -> Result<Outcome> {
    let mut pending: VecDeque<Vec<f32>> = VecDeque::new();
    // The whole recording, kept only when it is to be saved.
    let mut all: Vec<f32> = Vec::new();
    let mut feed = |audio: Vec<f32>, segmenter: &mut Segmenter| {
        if save_to.is_some() {
            all.extend_from_slice(&audio);
        }
        segmenter.push(&audio)
    };
    let mut texts = Vec::new();
    let mut out = Outcome {
        text: String::new(),
        sentences: 0,
        speech: Duration::ZERO,
        transcribing: Duration::ZERO,
        after_stop: Duration::ZERO,
    };

    // While recording: cut sentences as they end, transcribe them as soon as the model is there,
    // and show the finished sentences plus the one being spoken as live text.
    let mut last_preview = Instant::now();
    let mut shown_finished = 0;
    while !stop.load(Ordering::Acquire) {
        pending.extend(feed(recorder.take(), &mut segmenter));
        if let Some(t) = model.try_get() {
            while let Some(s) = pending.pop_front() {
                transcribe(&t, &s, &mut out, &mut texts);
            }
            let show = preview.lock().unwrap().clone();
            if let Some(show) = show {
                let finished = texts.len();
                let due = last_preview.elapsed() >= PREVIEW_EVERY;
                let mut partial = None;
                if due && segmenter.speaking() {
                    let audio = segmenter.unfinished();
                    if audio.len() >= PREVIEW_MIN {
                        partial = Some(t.transcribe(&audio));
                        last_preview = Instant::now();
                    }
                }
                if partial.is_some() || finished != shown_finished {
                    let mut all: Vec<&str> = texts.iter().map(String::as_str).collect();
                    if let Some(p) = &partial {
                        all.push(p);
                    }
                    show(&jaco_core::text::join_pieces(&all));
                    shown_finished = finished;
                }
            }
        }
        std::thread::sleep(POLL);
    }

    // Stopped: the end of the audio, the last sentence (cut short by the stop), and anything left.
    let stopped = Instant::now();
    pending.extend(feed(recorder.stop(), &mut segmenter));
    pending.extend(segmenter.finish());
    let t = model.wait()?;
    for s in pending {
        transcribe(&t, &s, &mut out, &mut texts);
    }
    out.after_stop = stopped.elapsed();
    out.text = jaco_core::text::join_pieces(&texts);
    if let Some(dir) = save_to {
        let t = model.wait()?;
        let about = format!("# typed live by {} on {}", t.spec.id, t.options.provider.as_str());
        if let Err(e) = save(&dir, &all, &about, &out.text) {
            eprintln!("[jaco] could not save the recording: {e:#}");
        }
    }
    Ok(out)
}

/// Transcribes one piece and keeps its text and timings.
fn transcribe(t: &Transcriber, samples: &[f32], out: &mut Outcome, texts: &mut Vec<String>) {
    let started = Instant::now();
    let text = t.transcribe(samples);
    out.transcribing += started.elapsed();
    out.speech += Duration::from_secs_f64(samples.len() as f64 / SAMPLE_RATE as f64);
    out.sentences += 1;
    if !text.is_empty() {
        texts.push(text);
    }
}

/// Saves a recording as `dictation-<unix time>.wav` (float, exact samples) and the text typed live
/// next to it, `.live.txt`, so `scripts/compare.sh` can check that a replay gives the same text.
fn save(dir: &std::path::Path, samples: &[f32], about: &str, text: &str) -> Result<()> {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    std::fs::create_dir_all(dir)?;
    let wav = dir.join(format!("dictation-{secs}.wav"));
    jaco_core::audio::write_wav_f32(&wav, samples)?;
    std::fs::write(dir.join(format!("dictation-{secs}.live.txt")), format!("{about}\n{text}\n"))?;
    eprintln!("[jaco] saved the recording to {}", wav.display());
    Ok(())
}
