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
use jaco_core::engine::Transcriber;

use control::{ControlService, Event};
use sink::TextSink;

/// A toggle arriving this soon after the previous one is ignored. GNOME repeats a held shortcut's
/// command (after 500 ms, then every 30 ms), and each repeat must not start or stop a dictation.
/// Cost: a stop pressed less than 0.8 s after the start is ignored too.
const REPEAT_GAP: Duration = Duration::from_millis(800);

/// Shorter recordings are dropped as accidental.
const MIN_AUDIO: Duration = Duration::from_millis(300);

pub fn run(transcriber: Transcriber) -> Result<()> {
    let mut sink = sink::ibus::IbusSink::connect()?;
    let (tx, rx) = mpsc::channel();
    let quit = tx.clone();
    ctrlc::set_handler(move || {
        let _ = quit.send(Event::Quit);
    })?;
    let control = ControlService::start(tx)?;
    log(&format!(
        "ready: {} on {}, waiting for Toggle on D-Bus {}",
        transcriber.spec.name,
        transcriber.options.provider.as_str(),
        control::NAME
    ));

    let mut last_toggle: Option<Instant> = None;
    let mut recording: Option<Recorder> = None;

    for event in rx {
        let at = match event {
            Event::Toggle(at) => at,
            Event::Quit => break,
            Event::TypeText(text) => {
                match sink.deliver(&text) {
                    Ok(target) => log(&format!("typed test text into {target:?}")),
                    Err(e) => log(&format!("test text not typed: {e:#}")),
                }
                continue;
            }
        };
        let repeat = last_toggle.is_some_and(|l| at.duration_since(l) < REPEAT_GAP);
        last_toggle = Some(at);
        if repeat {
            continue;
        }

        match recording.take() {
            None => match Recorder::start() {
                Ok(r) => {
                    log(&format!("recording from {:?}", r.device_name));
                    recording = Some(r);
                    control.set_state("recording");
                }
                Err(e) => log(&format!("cannot record: {e:#}")),
            },
            Some(r) => {
                control.set_state("transcribing");
                finish(r, at, &transcriber, &mut sink);
                control.set_state("idle");
            }
        }
    }
    log("quitting");
    drop(control);
    sink.shutdown();
    Ok(())
}

/// Stops the recording, transcribes it and delivers the text. Errors are logged, never fatal.
fn finish(r: Recorder, pressed: Instant, t: &Transcriber, sink: &mut dyn TextSink) {
    let samples = match r.stop() {
        Ok(s) => s,
        Err(e) => return log(&format!("recording failed: {e:#}")),
    };
    let audio = Duration::from_secs_f64(samples.len() as f64 / SAMPLE_RATE as f64);
    if audio < MIN_AUDIO {
        return log(&format!("ignored: only {} ms of audio", audio.as_millis()));
    }
    let started = Instant::now();
    let text = t.transcribe(&samples);
    let transcribed = started.elapsed();
    if text.is_empty() {
        return log(&format!("no speech in {:.1} s of audio", audio.as_secs_f64()));
    }
    let outcome = sink.deliver(&text);
    let total = pressed.elapsed();
    match outcome {
        Ok(target) => log(&format!(
            "typed {} chars into {target:?}: {:.1} s audio, transcribed in {} ms, stop to text {} ms",
            text.chars().count(),
            audio.as_secs_f64(),
            transcribed.as_millis(),
            total.as_millis()
        )),
        Err(e) => log(&format!("not typed: {e:#}")),
    }
}

fn log(msg: &str) {
    eprintln!("[jaco] {msg}");
}
