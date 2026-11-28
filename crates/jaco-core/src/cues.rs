//! Short sounds that say a dictation started, stopped, or failed. Synthesised here (no sound files),
//! played on the default output through cpal, one at a time on a thread of their own.

use std::f32::consts::TAU;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};

#[derive(Clone, Copy, Debug)]
pub enum Cue {
    /// Rising two notes.
    Start,
    /// Falling two notes.
    Stop,
    /// Two low notes.
    Error,
}

impl Cue {
    /// (frequency in Hz, length in ms) per note; frequency 0 is a pause.
    fn notes(self) -> &'static [(f32, u32)] {
        match self {
            Cue::Start => &[(660.0, 70), (990.0, 90)],
            Cue::Stop => &[(990.0, 70), (660.0, 90)],
            Cue::Error => &[(330.0, 110), (0.0, 60), (330.0, 110)],
        }
    }
}

const VOLUME: f32 = 0.18;
/// Fade at each note's start and end, so the sound never jumps (a jump clicks).
const FADE_MS: f32 = 8.0;

fn render(cue: Cue, rate: u32) -> Vec<f32> {
    let mut out = Vec::new();
    for &(freq, ms) in cue.notes() {
        let n = (rate as f32 * ms as f32 / 1000.0) as usize;
        let fade = (rate as f32 * FADE_MS / 1000.0) as usize;
        for i in 0..n {
            let env = (i.min(n - 1 - i) as f32 / fade as f32).min(1.0);
            let s = if freq == 0.0 { 0.0 } else { (TAU * freq * i as f32 / rate as f32).sin() };
            out.push(VOLUME * env * s);
        }
    }
    out
}

/// Plays cues without blocking the caller. Cheap to clone.
#[derive(Clone)]
pub struct Player {
    tx: Sender<Cue>,
}

impl Player {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<Cue>();
        std::thread::Builder::new()
            .name("jaco-cues".into())
            .spawn(move || {
                for cue in rx {
                    if let Err(e) = play(cue) {
                        eprintln!("[jaco] cannot play sound: {e:#}");
                    }
                }
            })
            .expect("spawn sound thread");
        Self { tx }
    }

    pub fn play(&self, cue: Cue) {
        let _ = self.tx.send(cue);
    }
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

fn play(cue: Cue) -> anyhow::Result<()> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| anyhow::anyhow!("no default output device"))?;
    let default = device.default_output_config()?;
    if default.sample_format() != SampleFormat::F32 {
        anyhow::bail!("output format {:?} not supported", default.sample_format());
    }
    let config: StreamConfig = default.config();
    let channels = config.channels as usize;
    let samples = render(cue, config.sample_rate.0);
    let length = Duration::from_secs_f64(samples.len() as f64 / config.sample_rate.0 as f64);
    let mut pos = 0;
    let stream = device.build_output_stream(
        &config,
        move |out: &mut [f32], _| {
            for frame in out.chunks_mut(channels) {
                let s = samples.get(pos).copied().unwrap_or(0.0);
                pos += 1;
                frame.fill(s);
            }
        },
        |e| eprintln!("[jaco] sound output error: {e}"),
        None,
    )?;
    stream.play()?;
    // A little margin so the end is not cut by the output's buffering.
    std::thread::sleep(length + Duration::from_millis(80));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cue_starts_and_ends_silent() {
        for cue in [Cue::Start, Cue::Stop, Cue::Error] {
            let s = render(cue, 48_000);
            assert!(s.first().unwrap().abs() < 1e-3 && s.last().unwrap().abs() < 1e-3, "{cue:?}");
            assert!(s.iter().all(|x| x.abs() <= VOLUME));
        }
    }
}
