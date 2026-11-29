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
use session::{ModelSlot, PreviewSlot, Session};
use sink::{LiveText, Refused, TextSink};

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
    /// Show the words in the field while the user speaks (provisional, underlined).
    pub live_text: bool,
}

/// A dictation in progress: its session, its hold on the field when live text is on, and where its
/// previews go.
type Dictation = (Session, Option<Arc<dyn LiveText>>, PreviewSlot);

/// Runs the daemon. `load` builds the model; it runs in the background while the daemon already
/// answers, so a dictation started during the load is recorded and typed once the model is ready.
/// How the daemon ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Exit {
    Quit,
    /// Asked to start again with the settings as they are now.
    Reload,
}

pub fn run<F>(load: F, options: Options) -> Result<Exit>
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
    let mut session: Option<Dictation> = None;
    let mut exit = Exit::Quit;
    let mut reload_after = false;
    // While Some, the state is "error" until that moment.
    let mut error_until: Option<Instant> = None;

    let fail = |message: String, error_until: &mut Option<Instant>| {
        log(&message);
        cue(Cue::Error);
        control.set_state("error", &message);
        *error_until = Some(Instant::now() + ERROR_SHOWN);
    };
    // Set when the model could not load (none downloaded yet, files missing): the daemon stays up
    // and says so, rather than failing in a loop under systemd.
    let mut model_problem: Option<String> = None;
    let rest = |problem: &Option<String>| match (model.is_ready(), problem) {
        (true, _) => "idle",
        (false, Some(_)) => "nomodel",
        (false, None) => "loading",
    };

    loop {
        let event = match error_until {
            Some(until) => match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(e) => e,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    error_until = None;
                    if session.is_none() {
                        control.set_state(rest(&model_problem), model_problem.as_deref().unwrap_or(""));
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
            Event::Reload => {
                if session.is_some() {
                    log("reload asked during a dictation: after it");
                    reload_after = true;
                    continue;
                }
                exit = Exit::Reload;
                break;
            }
            Event::Loaded(Ok(what)) => {
                log(&format!("ready: {what}"));
                if session.is_none() && error_until.is_none() {
                    control.set_state("idle", "");
                }
                continue;
            }
            Event::Loaded(Err(e)) => {
                let message = format!("no model ready, open Jaco's settings to download one ({e})");
                log(&message);
                if session.is_none() && error_until.is_none() {
                    control.set_state("nomodel", &message);
                }
                model_problem = Some(message);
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
        if repeat {
            continue;
        }

        match session.take() {
            None if model_problem.is_some() => {
                fail(model_problem.clone().unwrap_or_default(), &mut error_until);
            }
            None => {
                error_until = None;
                cue(Cue::Start);
                let slot = PreviewSlot::default();
                // Recording first, so no word is lost while the field is being found.
                let s = match Session::start(model.clone(), options.save_audio.clone(), slot.clone()) {
                    Ok(s) => s,
                    Err(e) => {
                        fail(format!("cannot record: {e:#}"), &mut error_until);
                        continue;
                    }
                };
                log(&format!("recording from {:?}", s.device_name));
                let live = if options.live_text {
                    match sink.begin() {
                        Ok(live) => {
                            *slot.lock().unwrap() = Some(live.clone());
                            Some(live)
                        }
                        Err(e) if matches!(e.downcast_ref::<Refused>(), Some(Refused::SecureField)) => {
                            let _ = s.finish(); // nothing of it is typed
                            fail(format!("not dictating: {e}"), &mut error_until);
                            continue;
                        }
                        Err(e) => {
                            log(&format!("no live text ({e:#}): the text is typed at the stop"));
                            None
                        }
                    }
                } else {
                    None
                };
                session = Some((s, live, slot));
                control.set_state("recording", "");
            }
            Some((s, live, slot)) => {
                cue(Cue::Stop);
                control.set_state("transcribing", "");
                match finish(s, live, &slot, at, &mut sink) {
                    Ok(()) => control.set_state(rest(&model_problem), ""),
                    Err(message) => fail(message, &mut error_until),
                }
                if reload_after {
                    exit = Exit::Reload;
                    break;
                }
            }
        }
    }
    if let Some((s, live, slot)) = session.take() {
        slot.lock().unwrap().take();
        if let Some(live) = live {
            live.cancel();
        }
        let _ = s.finish();
    }
    log(if exit == Exit::Reload { "starting again with the new settings" } else { "quitting" });
    drop(control);
    sink.shutdown();
    Ok(exit)
}

fn describe(t: &Transcriber) -> String {
    format!("{} on {}, loaded in {:.1} s", t.spec.name, t.options.provider.as_str(), t.load_time.as_secs_f64())
}

/// Ends a dictation and delivers its text. `Err` carries a message for the user when no text was
/// typed for a reason they should know about. No speech is not an error.
fn finish(
    s: Session,
    live: Option<Arc<dyn LiveText>>,
    slot: &PreviewSlot,
    pressed: Instant,
    sink: &mut dyn TextSink,
) -> Result<(), String> {
    let outcome = s.finish();
    slot.lock().unwrap().take(); // the session has ended: no more previews
    let o = match outcome {
        Ok(o) => o,
        Err(e) => {
            if let Some(l) = &live {
                l.cancel();
            }
            return Err(format!("{e:#}"));
        }
    };
    if o.text.is_empty() {
        if let Some(l) = &live {
            l.cancel();
        }
        log(&format!("no speech ({} sentences heard)", o.sentences));
        return Ok(());
    }
    // The sentences were typed live as they ended; what is left (a held full stop, or everything
    // if no field was held or it stopped taking text) goes now.
    let typed = match &live {
        Some(l) if o.live => match l.finish(&o.remaining) {
            // Another input method took over at the very end: type the rest the one-shot way.
            Err(e) if matches!(e.downcast_ref::<Refused>(), Some(Refused::Taken)) => sink.deliver(&o.remaining),
            other => other,
        },
        Some(l) => {
            l.cancel();
            sink.deliver(&o.remaining)
        }
        None => sink.deliver(&o.remaining),
    };
    let target = typed.map_err(|e| format!("not typed: {e:#}"))?;
    log(&format!(
        "typed {} chars into {target:?}: {} sentences, {:.1} s of speech, transcribed in {} ms \
         ({} ms after the stop), stop to text {} ms{}",
        o.text.chars().count(),
        o.sentences,
        o.speech.as_secs_f64(),
        o.transcribing.as_millis(),
        o.after_stop.as_millis(),
        pressed.elapsed().as_millis(),
        if live.is_some() { ", with live text" } else { "" }
    ));
    Ok(())
}

fn log(msg: &str) {
    eprintln!("[jaco] {msg}");
}
