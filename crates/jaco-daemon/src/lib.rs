//! The dictation daemon: keeps a model loaded, listens for `Toggle`, records, transcribes, and hands
//! the text to a [`sink::TextSink`].
//!
//! Platform-specific parts are `control` (how toggles arrive: D-Bus) and `sink` (how text reaches the
//! focused field: IBus). The loop below names neither.

pub mod control;
pub mod sink;

use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::Result;
use jaco_core::SAMPLE_RATE;
use jaco_core::audio::Recorder;
use jaco_core::cues::{Cue, Player};
use jaco_core::engine::Transcriber;

use control::{ControlService, Event};
use sink::TextSink;

/// A toggle arriving this soon after the previous one is ignored. GNOME repeats a held shortcut's
/// command (after 500 ms, then every 30 ms), and each repeat must not start or stop a dictation.
/// Cost: a stop pressed less than 0.8 s after the start is ignored too.
const REPEAT_GAP: Duration = Duration::from_millis(800);

/// Shorter recordings are dropped as accidental.
const MIN_AUDIO: Duration = Duration::from_millis(300);

/// How long the "error" state shows before going back to "idle".
const ERROR_SHOWN: Duration = Duration::from_secs(5);

pub struct Options {
    /// Start, stop and error sounds.
    pub sounds: bool,
}

/// Runs the daemon. `load` builds the model; it runs in the background while the daemon already
/// answers, so a dictation started during the load is recorded and typed once the model is ready.
pub fn run<F>(load: F, options: Options) -> Result<()>
where
    F: FnOnce() -> Result<Transcriber> + Send + 'static,
{
    let mut sink = sink::ibus::IbusSink::connect()?;
    let (tx, rx) = mpsc::channel();
    let quit = tx.clone();
    ctrlc::set_handler(move || {
        let _ = quit.send(Event::Quit);
    })?;
    let loaded = tx.clone();
    let control = ControlService::start(tx)?;
    control.set_state("loading", "");
    std::thread::Builder::new().name("jaco-load".into()).spawn(move || {
        let _ = loaded.send(Event::Loaded(Box::new(load())));
    })?;
    let cues = options.sounds.then(Player::new);
    let cue = |c: Cue| {
        if let Some(p) = &cues {
            p.play(c);
        }
    };
    log(&format!(
        "listening on D-Bus {} (sounds {}), loading the model",
        control::NAME,
        if options.sounds { "on" } else { "off" }
    ));

    let mut transcriber: Option<Transcriber> = None;
    let mut last_toggle: Option<Instant> = None;
    let mut recording: Option<Recorder> = None;
    // A finished recording waiting for the model: (samples, when stop was pressed).
    let mut waiting: Option<(Vec<f32>, Instant)> = None;
    // While Some, the state is "error" until that moment.
    let mut error_until: Option<Instant> = None;

    let fail = |message: String, error_until: &mut Option<Instant>| {
        log(&message);
        cue(Cue::Error);
        control.set_state("error", &message);
        *error_until = Some(Instant::now() + ERROR_SHOWN);
    };
    // The state to show when nothing is going on.
    let rest = |transcriber: &Option<Transcriber>| if transcriber.is_some() { "idle" } else { "loading" };

    loop {
        let event = match error_until {
            Some(until) => match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(e) => e,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    error_until = None;
                    control.set_state(rest(&transcriber), "");
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(e) => e,
                Err(_) => break,
            },
        };
        let at = match event {
            Event::Toggle(at) => at,
            Event::Quit => break,
            Event::Loaded(result) => {
                let t = (*result)?; // a model that does not load ends the daemon, with its error
                log(&format!(
                    "ready: {} on {}, loaded in {:.1} s",
                    t.spec.name,
                    t.options.provider.as_str(),
                    t.load_time.as_secs_f64()
                ));
                if let Some((samples, pressed)) = waiting.take() {
                    match deliver(&samples, pressed, &t, &mut sink) {
                        Ok(()) => control.set_state("idle", ""),
                        Err(message) => fail(message, &mut error_until),
                    }
                } else if recording.is_none() && error_until.is_none() {
                    control.set_state("idle", "");
                }
                transcriber = Some(t);
                continue;
            }
            Event::TypeText(text) => {
                // A test hook: delivered and reported like a dictation's text.
                match sink.deliver(&text) {
                    Ok(target) => log(&format!("typed test text into {target:?}")),
                    Err(e) => fail(format!("not typed: {e:#}"), &mut error_until),
                }
                continue;
            }
        };
        let repeat = last_toggle.is_some_and(|l| at.duration_since(l) < REPEAT_GAP);
        last_toggle = Some(at);
        if repeat || waiting.is_some() {
            continue; // a held key's repeat, or a dictation still waiting for the model
        }

        match recording.take() {
            None => {
                error_until = None;
                cue(Cue::Start);
                match Recorder::start() {
                    Ok(r) => {
                        log(&format!("recording from {:?}", r.device_name));
                        recording = Some(r);
                        control.set_state("recording", "");
                    }
                    Err(e) => fail(format!("cannot record: {e:#}"), &mut error_until),
                }
            }
            Some(r) => {
                cue(Cue::Stop);
                control.set_state("transcribing", "");
                let samples = match r.stop() {
                    Ok(s) => s,
                    Err(e) => {
                        fail(format!("recording failed: {e:#}"), &mut error_until);
                        continue;
                    }
                };
                match &transcriber {
                    Some(t) => match deliver(&samples, at, t, &mut sink) {
                        Ok(()) => control.set_state("idle", ""),
                        Err(message) => fail(message, &mut error_until),
                    },
                    None => {
                        log("stopped before the model is ready: typing once it is loaded");
                        waiting = Some((samples, at));
                    }
                }
            }
        }
    }
    log("quitting");
    drop(control);
    sink.shutdown();
    Ok(())
}

/// Transcribes a recording and delivers the text. `Err` carries a message for the user when no
/// text was typed for a reason they should know about. No speech is not an error.
fn deliver(samples: &[f32], pressed: Instant, t: &Transcriber, sink: &mut dyn TextSink) -> Result<(), String> {
    let audio = Duration::from_secs_f64(samples.len() as f64 / SAMPLE_RATE as f64);
    if audio < MIN_AUDIO {
        log(&format!("ignored: only {} ms of audio", audio.as_millis()));
        return Ok(());
    }
    let started = Instant::now();
    let text = t.transcribe(samples);
    let transcribed = started.elapsed();
    if text.is_empty() {
        log(&format!("no speech in {:.1} s of audio", audio.as_secs_f64()));
        return Ok(());
    }
    let target = sink.deliver(&text).map_err(|e| format!("not typed: {e:#}"))?;
    log(&format!(
        "typed {} chars into {target:?}: {:.1} s audio, transcribed in {} ms, stop to text {} ms",
        text.chars().count(),
        audio.as_secs_f64(),
        transcribed.as_millis(),
        pressed.elapsed().as_millis()
    ));
    Ok(())
}

fn log(msg: &str) {
    eprintln!("[jaco] {msg}");
}
