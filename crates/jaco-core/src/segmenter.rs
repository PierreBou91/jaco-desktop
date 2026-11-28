//! Cuts a recording into sentences at the speaker's pauses, with Silero VAD (voice activity
//! detection), so each sentence can be transcribed while the next one is spoken.
//!
//! The pauses only choose where to cut: every piece runs from the end of the previous one to the
//! end of the next sentence, so no audio is ever dropped (Silero misses quiet or noisy speech, and
//! dropping what it calls silence lost whole sentences in tests). A recording in which Silero hears
//! no speech at all gives no piece: models invent text from silence.

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow};
use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector};

use crate::SAMPLE_RATE;

/// Silero VAD, MIT licence (third_party/licenses/Silero-VAD-MIT.txt), the phone app's file.
const SILERO_VAD: &[u8] = include_bytes!("../../../assets/vad/silero_vad.onnx");

/// A pause this long ends a sentence (shorter ones, a speaker thinking, stay inside it).
pub const PAUSE_SECONDS: f32 = 1.0;
/// Speech with no such pause is closed by the detector here...
const MAX_SPEECH_SECONDS: f32 = 60.0;
/// ...and then cut into pieces of at most this, at the quietest moment. Measured on 3.5 min of
/// FLEURS French: 25 s pieces 11.0 % WER (Parakeet int8 drops words in long input), 15 s 7.3 %
/// (as good as clip by clip), 10 s 10.6 % (too little context).
pub const MAX_SENTENCE_SECONDS: usize = 15;

/// Audio is fed to the detector in pieces of this many samples (0.1 s).
const CHUNK: usize = 1600;
/// Silero ends speech a little early: each piece runs this much past the end it marks.
const MARGIN: usize = SAMPLE_RATE as usize / 2;

pub struct Segmenter {
    vad: VoiceActivityDetector,
    /// The audio fed so far, from `base` (older audio is dropped once a sentence has used it).
    audio: Vec<f32>,
    base: usize,
    /// Where the previous sentence ended, in samples since the start.
    last_end: usize,
    /// Sentence ends found by the detector, waiting for the [`MARGIN`] of audio after them.
    ends: std::collections::VecDeque<usize>,
    /// Audio not yet given to the detector: it always gets whole blocks of [`CHUNK`] samples,
    /// because its handling of long speech depends on how it is called, not only on the audio.
    leftover: Vec<f32>,
}

impl Segmenter {
    pub fn new() -> Result<Self> {
        let model = vad_model_file()?;
        let config = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: Some(model.to_string_lossy().into_owned()),
                threshold: 0.5,
                min_silence_duration: PAUSE_SECONDS,
                min_speech_duration: 0.25,
                window_size: 512,
                max_speech_duration: MAX_SPEECH_SECONDS,
            },
            sample_rate: SAMPLE_RATE as i32,
            num_threads: 1,
            ..Default::default()
        };
        let vad = VoiceActivityDetector::create(&config, 2.0 * MAX_SPEECH_SECONDS).ok_or_else(|| anyhow!("cannot start Silero VAD"))?;
        Ok(Self { vad, audio: Vec::new(), base: 0, last_end: 0, ends: Default::default(), leftover: Vec::new() })
    }

    /// Feeds 16 kHz audio, of any length; returns the sentences that ended in it.
    pub fn push(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        // In small pieces, taking the sentences out after each: the detector's buffer is bounded.
        self.leftover.extend_from_slice(samples);
        let whole = self.leftover.len() / CHUNK * CHUNK;
        let blocks: Vec<f32> = self.leftover.drain(..whole).collect();
        let mut out = Vec::new();
        for block in blocks.chunks(CHUNK) {
            self.feed(block);
            out.extend(self.ready(false));
        }
        out
    }

    fn feed(&mut self, block: &[f32]) {
        self.audio.extend_from_slice(block);
        self.vad.accept_waveform(block);
        self.take_ends();
    }

    /// Ends the input; returns the last sentences, including one cut short by the end.
    pub fn finish(&mut self) -> Vec<Vec<f32>> {
        let rest = std::mem::take(&mut self.leftover);
        if !rest.is_empty() {
            self.feed(&rest);
        }
        self.vad.flush();
        self.take_ends();
        let out = self.ready(true);
        self.vad.reset();
        self.audio.clear();
        self.base = 0;
        self.last_end = 0;
        self.ends.clear();
        out
    }

    /// The audio of the sentence being spoken (since the end of the last piece), for live previews.
    pub fn unfinished(&self) -> Vec<f32> {
        let from = self.last_end.saturating_sub(self.base).min(self.audio.len());
        [&self.audio[from..], &self.leftover[..]].concat()
    }

    /// Whether the detector hears speech right now.
    pub fn speaking(&self) -> bool {
        self.vad.detected()
    }

    /// Cuts a whole recording at once (files, tests).
    pub fn split(samples: &[f32]) -> Result<Vec<Vec<f32>>> {
        let mut s = Self::new()?;
        let mut out = s.push(samples);
        out.extend(s.finish());
        Ok(out)
    }

    /// Moves the sentence ends the detector found into `ends`.
    fn take_ends(&mut self) {
        while let Some(seg) = self.vad.front() {
            self.ends.push_back(seg.start().max(0) as usize + seg.n().max(0) as usize);
            self.vad.pop();
        }
    }

    /// The pieces whose end has its margin of audio after it (all of them at the end of input).
    /// Waiting for that margin, rather than cutting with whatever audio has arrived, makes the
    /// cuts independent of how the audio comes in: the live dictation and a replay of its
    /// recording cut in the same places.
    fn ready(&mut self, all: bool) -> Vec<Vec<f32>> {
        let fed = self.base + self.audio.len();
        let mut out = Vec::new();
        while let Some(&end) = self.ends.front() {
            if !all && fed < end + MARGIN {
                break;
            }
            self.ends.pop_front();
            let sentence = self.piece_until(end);
            out.extend(split_long(&sentence, MAX_SENTENCE_SECONDS * SAMPLE_RATE as usize));
        }
        out
    }

    /// The audio from the end of the previous piece to `end` + [`MARGIN`], from our own copy.
    fn piece_until(&mut self, end: usize) -> Vec<f32> {
        let fed = self.base + self.audio.len();
        let from = self.last_end.max(self.base);
        let to = (end + MARGIN).min(fed).max(from);
        let piece = self.audio[from - self.base..to - self.base].to_vec();
        self.last_end = to;
        self.audio.drain(..to - self.base);
        self.base = to;
        piece
    }
}

/// Cuts speech longer than `max` samples into pieces, each cut at the quietest 100 ms found in the
/// second half of the allowed span (pieces stay long enough to give the model context). Ported from
/// the phone app's `SentenceSplitter.kt`.
fn split_long(samples: &[f32], max: usize) -> Vec<Vec<f32>> {
    const WINDOW: usize = SAMPLE_RATE as usize / 10;
    let mut pieces = Vec::new();
    let mut pos = 0;
    while samples.len() - pos > max {
        let mut best = pos + max - WINDOW;
        let mut best_energy = f64::MAX;
        let mut i = pos + max / 2;
        while i + WINDOW <= pos + max {
            let e: f64 = samples[i..i + WINDOW].iter().map(|&x| (x * x) as f64).sum();
            if e < best_energy {
                best_energy = e;
                best = i;
            }
            i += WINDOW / 2;
        }
        let cut = best + WINDOW / 2;
        pieces.push(samples[pos..cut].to_vec());
        pos = cut;
    }
    pieces.push(samples[pos..].to_vec());
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live audio comes in pieces of any size; the cuts must not depend on it. Needs real speech
    /// (Silero ignores synthetic tones): the 3.5-minute FLEURS file of docs/measurements.md.
    /// Run with `cargo test -p jaco-core -- --ignored`.
    #[test]
    #[ignore = "needs ~/models/stt/fleurs/long-fr.wav"]
    fn cuts_do_not_depend_on_how_audio_arrives() {
        let path = crate::default_models_dir().join("fleurs/long-fr.wav");
        let audio = crate::audio::read_wav(&path).expect("the FLEURS long file");
        let whole = Segmenter::split(&audio).unwrap();
        assert!(whole.len() > 5, "only {} pieces: the detector heard little", whole.len());
        for size in [160, 1234, 1600, 4801] {
            let mut s = Segmenter::new().unwrap();
            let mut live = Vec::new();
            for piece in audio.chunks(size) {
                live.extend(s.push(piece));
            }
            live.extend(s.finish());
            assert!(whole == live, "pieces of {size} samples cut differently");
        }
    }

    #[test]
    fn short_speech_stays_whole() {
        assert_eq!(split_long(&[0.5; 100], 1000).len(), 1);
    }

    #[test]
    fn long_speech_is_cut_at_the_quiet_moment() {
        let rate = SAMPLE_RATE as usize;
        // 30 s of loud audio with a quiet tenth of a second at 18 s; at most 25 s per piece.
        let mut s = vec![0.5f32; 30 * rate];
        s[18 * rate..18 * rate + rate / 10].fill(0.0);
        let pieces = split_long(&s, 25 * rate);
        assert_eq!(pieces.len(), 2);
        let first = pieces[0].len() as f32 / rate as f32;
        assert!((18.0..=18.1).contains(&first), "cut at {first} s");
        assert_eq!(pieces.iter().map(Vec::len).sum::<usize>(), s.len());
    }
}

/// sherpa-onnx loads the VAD from a file: write the built-in copy to the cache folder once.
fn vad_model_file() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .context("no cache folder (neither XDG_CACHE_HOME nor HOME)")?;
    let dir = base.join("jaco");
    let file = dir.join("silero_vad.onnx");
    let current = std::fs::metadata(&file).is_ok_and(|m| m.len() == SILERO_VAD.len() as u64)
        && std::fs::read(&file).is_ok_and(|b| b == SILERO_VAD);
    if !current {
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join("silero_vad.onnx.tmp");
        std::fs::write(&tmp, SILERO_VAD)?;
        std::fs::rename(&tmp, &file)?;
    }
    Ok(file)
}
