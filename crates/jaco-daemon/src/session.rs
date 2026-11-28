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

use crate::sink::LiveText;

/// How often new microphone audio goes to the sentence cutter.
const POLL: Duration = Duration::from_millis(100);
/// How often the sentence being spoken is transcribed again for the live text (as on the phone).
const PREVIEW_EVERY: Duration = Duration::from_millis(500);
/// Shorter unfinished audio is not worth a preview.
const PREVIEW_MIN: usize = SAMPLE_RATE as usize * 3 / 10;

/// The field the dictation types into live, set once it is held (the recording starts before).
pub type PreviewSlot = Arc<Mutex<Option<Arc<dyn LiveText>>>>;

/// Types finished sentences into the field as they come, so only the sentence being spoken stays
/// provisional (underlined). A sentence's final full stop is held back (shown, not typed) until
/// the next sentence starts: a lowercase start means the speaker only paused, and the full stop
/// goes. Nothing typed ever has to be erased, so this works in fields that do not report the text
/// around the cursor. The result is the same text as `join_pieces`.
#[derive(Default)]
struct Typist {
    live: Option<Arc<dyn LiveText>>,
    /// The field stopped taking text (another input method took over): the rest is typed at the
    /// stop the one-shot way.
    failed: bool,
    typed_any: bool,
    held_stop: bool,
    /// Finished sentences not typed yet (no field held yet, or it failed).
    queued: Vec<String>,
}

impl Typist {
    fn attach(&mut self, live: Arc<dyn LiveText>) {
        if self.live.is_none() && !self.failed {
            self.live = Some(live);
            for text in std::mem::take(&mut self.queued) {
                self.sentence(&text);
            }
        }
    }

    /// A finished sentence's text.
    fn sentence(&mut self, text: &str) {
        let Some(live) = self.live.clone().filter(|_| !self.failed) else {
            self.queued.push(text.to_string());
            return;
        };
        let continues = starts_lowercase(text);
        let mut part = String::new();
        if self.held_stop && !continues {
            part.push('.');
        }
        if (self.typed_any || self.held_stop) && !starts_closing(text) {
            part.push(' ');
        }
        part.push_str(text);
        let hold = part.ends_with('.') && !part.ends_with("..");
        if hold {
            part.pop();
        }
        match live.commit(&part) {
            Ok(()) => {
                self.typed_any = true;
                self.held_stop = hold;
            }
            Err(e) => {
                eprintln!("[jaco] live typing stopped ({e:#}): the rest is typed at the stop");
                self.failed = true;
                self.queued.push(text.to_string());
            }
        }
    }

    /// The provisional text: a held full stop, then the sentence being spoken.
    fn preview(&self, partial: &str) -> String {
        let mut s = String::new();
        if self.held_stop && !starts_lowercase(partial) {
            s.push('.');
        }
        if (self.typed_any || self.held_stop) && !partial.is_empty() && !starts_closing(partial) {
            s.push(' ');
        }
        s.push_str(partial);
        s
    }

    fn show(&self, partial: &str) {
        if let Some(live) = self.live.as_ref().filter(|_| !self.failed) {
            live.show(&self.preview(partial));
        }
    }

    /// What is left to type at the stop: through the field if it still takes text (`true`),
    /// else the one-shot way.
    fn remaining(&self) -> (String, bool) {
        if self.live.is_some() && !self.failed {
            (if self.held_stop { ".".into() } else { String::new() }, true)
        } else {
            (jaco_core::text::join_pieces(&self.queued), false)
        }
    }
}

fn starts_lowercase(text: &str) -> bool {
    text.chars().next().is_some_and(char::is_lowercase)
}

fn starts_closing(text: &str) -> bool {
    text.chars().next().is_some_and(|c| ".,;:!?)]}»…".contains(c))
}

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
    /// What is left to type at the stop, and whether through the field held live (else the
    /// one-shot way: no field was held, or it stopped taking text).
    pub remaining: String,
    pub live: bool,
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
        remaining: String::new(),
        live: false,
    };
    let mut typist = Typist::default();

    // While recording: cut sentences as they end, transcribe them as soon as the model is there,
    // type each finished one, and show the one being spoken as provisional text.
    let mut last_preview = Instant::now();
    while !stop.load(Ordering::Acquire) {
        if let Some(live) = preview.lock().unwrap().clone() {
            typist.attach(live);
        }
        pending.extend(feed(recorder.take(), &mut segmenter));
        if let Some(t) = model.try_get() {
            let finished = !pending.is_empty();
            while let Some(s) = pending.pop_front() {
                if let Some(text) = transcribe(&t, &s, &mut out, &mut texts) {
                    typist.sentence(&text);
                }
            }
            let mut partial = None;
            if last_preview.elapsed() >= PREVIEW_EVERY && segmenter.speaking() {
                let audio = segmenter.unfinished();
                if audio.len() >= PREVIEW_MIN {
                    partial = Some(t.transcribe(&audio));
                    last_preview = Instant::now();
                }
            }
            if let Some(p) = &partial {
                typist.show(p);
            } else if finished {
                typist.show("");
            }
        }
        std::thread::sleep(POLL);
    }

    // Stopped: the end of the audio, the last sentence (cut short by the stop), and anything left.
    let stopped = Instant::now();
    if let Some(live) = preview.lock().unwrap().clone() {
        typist.attach(live);
    }
    pending.extend(feed(recorder.stop(), &mut segmenter));
    pending.extend(segmenter.finish());
    let t = model.wait()?;
    for s in pending {
        if let Some(text) = transcribe(&t, &s, &mut out, &mut texts) {
            typist.sentence(&text);
        }
    }
    (out.remaining, out.live) = typist.remaining();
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

/// Transcribes one piece, keeps its text and timings, and returns the text if there is one.
fn transcribe(t: &Transcriber, samples: &[f32], out: &mut Outcome, texts: &mut Vec<String>) -> Option<String> {
    let started = Instant::now();
    let text = t.transcribe(samples);
    out.transcribing += started.elapsed();
    out.speech += Duration::from_secs_f64(samples.len() as f64 / SAMPLE_RATE as f64);
    out.sentences += 1;
    if text.is_empty() {
        return None;
    }
    texts.push(text.clone());
    Some(text)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A field that records what it is given.
    #[derive(Default)]
    struct Field {
        typed: Mutex<String>,
        shown: Mutex<String>,
    }

    impl LiveText for Field {
        fn show(&self, text: &str) {
            *self.shown.lock().unwrap() = text.to_string();
        }
        fn commit(&self, text: &str) -> Result<()> {
            self.typed.lock().unwrap().push_str(text);
            Ok(())
        }
        fn finish(&self, rest: &str) -> Result<String> {
            self.typed.lock().unwrap().push_str(rest);
            Ok("test".into())
        }
        fn cancel(&self) {}
    }

    #[test]
    fn typed_live_is_the_same_text_as_joined_at_once() {
        let sentences = ["ce que je dis.", "même avec un accent.", "Puis la fin.", "Et puis...", "rien ?"];
        let field = Arc::new(Field::default());
        let mut typist = Typist::default();
        typist.sentence(sentences[0]); // before the field is held: queued
        typist.attach(field.clone());
        assert_eq!(*field.typed.lock().unwrap(), "ce que je dis");
        typist.show("même av");
        assert_eq!(*field.shown.lock().unwrap(), " même av"); // the held full stop goes
        typist.show("Autre");
        assert_eq!(*field.shown.lock().unwrap(), ". Autre"); // the held full stop shows
        for s in &sentences[1..] {
            typist.sentence(s);
        }
        let (rest, live) = typist.remaining();
        assert!(live);
        field.finish(&rest).unwrap();
        assert_eq!(*field.typed.lock().unwrap(), jaco_core::text::join_pieces(&sentences));
    }
}
