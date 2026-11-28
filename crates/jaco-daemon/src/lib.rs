//! The dictation daemon: keeps a model loaded, listens for `Toggle`, records, transcribes, and hands
//! the text to a [`sink::TextSink`].
//!
//! Platform-specific parts are `control` (how toggles arrive: D-Bus) and `sink` (how text reaches the
//! focused field: IBus). The loop below names neither.

pub mod control;
pub mod session;
pub mod sink;

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use anyhow::Result;
use jaco_core::cues::{Cue, Player};
use jaco_core::engine::Transcriber;

use control::{ControlService, Event};
use session::{ModelSlot, Session};
use sink::TextSink;

/// A toggle arriving this soon after the previous one is ignored. GNOME repeats a held shortcut's
/// command (after 500 ms, then every 30 ms), and each repeat must not start or stop a dictation.
/// Cost: a stop pressed less than 0.8 s after the start is ignored too.
const REPEAT_GAP: Duration = Duration::from_millis(800);

/// How long the "error" state shows before going back to "idle".
const ERROR_SHOWN: Duration = Duration::from_secs(5);

pub struct Options {
    /// Start, stop and error sounds.
    pub sounds: bool,
    /// Save every dictation's audio as a WAV in this folder (to compare models on real speech).
    pub save_audio: Option<std::path::PathBuf>,
}

/// Runs the daemon. `load` builds the model; it runs in the background while the daemon already
/// answers, so a dictation started during the load is recorded and typed once the model is ready.
pub fn run<F>(load: F, options: Options) -> Result<()>
where
    F: FnOnce() -> Result<Transcriber> + Send + 'static,
{
    // The D-Bus name first: a second daemon must stop before touching IBus, where registering and
    // leaving would change the user's input method.
    let (tx, rx) = mpsc::channel();
    let quit = tx.clone();
    let loaded = tx.clone();
    let control = ControlService::start(tx)?;
    ctrlc::set_handler(move || {
        let _ = quit.send(Event::Quit);
    })?;
    let mut sink = sink::ibus::IbusSink::connect()?;
    control.set_state("loading", "");
    let model = Arc::new(ModelSlot::default());
    let slot = model.clone();
    std::thread::Builder::new().name("jaco-load".into()).spawn(move || {
        let result = load().map_err(|e| format!("{e:#}"));
        let report = result.as_ref().map(describe).map_err(String::clone);
        slot.set(result);
        let _ = loaded.send(Event::Loaded(report));
    })?;
    let cues = options.sounds.then(Player::new);
    let cue = |c: Cue| {
        if let Some(p) = &cues {
            p.play(c);
        }
    };
    log(&format!(
        "listening on D-Bus {} (sounds {}{}), loading the model",
        control::NAME,
        if options.sounds { "on" } else { "off" },
        match &options.save_audio {
            Some(d) => format!(", saving recordings in {}", d.display()),
            None => String::new(),
        }
    ));

    let mut last_toggle: Option<Instant> = None;
    let mut session: Option<Session> = None;
    // While Some, the state is "error" until that moment.
    let mut error_until: Option<Instant> = None;

    let fail = |message: String, error_until: &mut Option<Instant>| {
        log(&message);
        cue(Cue::Error);
        control.set_state("error", &message);
        *error_until = Some(Instant::now() + ERROR_SHOWN);
    };
    let rest = || if model.is_ready() { "idle" } else { "loading" };

    loop {
        let event = match error_until {
            Some(until) => match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(e) => e,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    error_until = None;
                    if session.is_none() {
                        control.set_state(rest(), "");
                    }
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
            Event::Loaded(Ok(what)) => {
                log(&format!("ready: {what}"));
                if session.is_none() && error_until.is_none() {
                    control.set_state("idle", "");
                }
                continue;
            }
            // A model that does not load ends the daemon, with its error.
            Event::Loaded(Err(e)) => return Err(anyhow::anyhow!("the model did not load: {e}")),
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
        if repeat {
            continue;
        }

        match session.take() {
            None => {
                error_until = None;
                cue(Cue::Start);
                match Session::start(model.clone(), options.save_audio.clone()) {
                    Ok(s) => {
                        log(&format!("recording from {:?}", s.device_name));
                        session = Some(s);
                        control.set_state("recording", "");
                    }
                    Err(e) => fail(format!("cannot record: {e:#}"), &mut error_until),
                }
            }
            Some(s) => {
                cue(Cue::Stop);
                control.set_state("transcribing", "");
                match finish(s, at, &mut sink) {
                    Ok(()) => control.set_state(rest(), ""),
                    Err(message) => fail(message, &mut error_until),
                }
            }
        }
    }
    log("quitting");
    drop(control);
    sink.shutdown();
    Ok(())
}

fn describe(t: &Transcriber) -> String {
    format!("{} on {}, loaded in {:.1} s", t.spec.name, t.options.provider.as_str(), t.load_time.as_secs_f64())
}

/// Ends a dictation and delivers its text. `Err` carries a message for the user when no text was
/// typed for a reason they should know about. No speech is not an error.
fn finish(s: Session, pressed: Instant, sink: &mut dyn TextSink) -> Result<(), String> {
    let o = s.finish().map_err(|e| format!("{e:#}"))?;
    if o.text.is_empty() {
        log(&format!("no speech ({} sentences heard)", o.sentences));
        return Ok(());
    }
    let target = sink.deliver(&o.text).map_err(|e| format!("not typed: {e:#}"))?;
    log(&format!(
        "typed {} chars into {target:?}: {} sentences, {:.1} s of speech, transcribed in {} ms \
         ({} ms after the stop), stop to text {} ms",
        o.text.chars().count(),
        o.sentences,
        o.speech.as_secs_f64(),
        o.transcribing.as_millis(),
        o.after_stop.as_millis(),
        pressed.elapsed().as_millis()
    ));
    Ok(())
}

fn log(msg: &str) {
    eprintln!("[jaco] {msg}");
}
