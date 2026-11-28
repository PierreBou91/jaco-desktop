//! Audio in: the microphone (through cpal, which reaches PipeWire through its ALSA layer) and WAV files.
//! Everything leaves this module as 16 kHz mono f32 in [-1, 1].

use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use anyhow::{Context, Result, anyhow, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SampleRate, StreamConfig};
use sherpa_onnx::{LinearResampler, Wave};

use crate::SAMPLE_RATE;

/// Reads a WAV file and returns 16 kHz mono samples.
pub fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let name = path.to_str().ok_or_else(|| anyhow!("non UTF-8 path"))?;
    let wave = Wave::read(name).with_context(|| format!("cannot read {}", path.display()))?;
    to_16k(wave.samples(), wave.sample_rate() as u32)
}

/// Writes 16 kHz mono samples as a 32-bit float WAV: exactly the samples, so a replay of a saved
/// dictation sees what the live one saw (16-bit integers would round them).
pub fn write_wav_f32(path: &Path, samples: &[f32]) -> Result<()> {
    let data_len = (samples.len() * 4) as u32;
    let mut b = Vec::with_capacity(44 + samples.len() * 4);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    b.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    b.extend_from_slice(&(SAMPLE_RATE * 4).to_le_bytes()); // bytes per second
    b.extend_from_slice(&4u16.to_le_bytes()); // bytes per frame
    b.extend_from_slice(&32u16.to_le_bytes()); // bits per sample
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, b).with_context(|| format!("cannot write {}", path.display()))
}

fn to_16k(samples: &[f32], rate: u32) -> Result<Vec<f32>> {
    if rate == SAMPLE_RATE {
        return Ok(samples.to_vec());
    }
    let r = LinearResampler::create(rate as i32, SAMPLE_RATE as i32)
        .ok_or_else(|| anyhow!("cannot resample from {rate} Hz"))?;
    Ok(r.resample(samples, true))
}

/// A microphone recording in progress. The cpal stream lives on its own thread (it cannot move
/// between threads), so a `Recorder` can be held anywhere.
pub struct Recorder {
    samples: Arc<Mutex<Vec<f32>>>,
    rate: u32,
    /// Keeps its state between calls, so audio taken in pieces resamples as one stream.
    resampler: Option<LinearResampler>,
    stop: mpsc::Sender<()>,
    thread: JoinHandle<()>,
    pub device_name: String,
}

impl Recorder {
    /// Starts recording from the default input device.
    pub fn start() -> Result<Self> {
        let samples = Arc::new(Mutex::new(Vec::with_capacity(SAMPLE_RATE as usize * 30)));
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(u32, String)>>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let sink = samples.clone();
        // Test hook: `JACO_TEST_MIC=file.wav` plays that file in real time instead of the microphone.
        let test_file = std::env::var_os("JACO_TEST_MIC").map(std::path::PathBuf::from);
        let thread = std::thread::Builder::new().name("jaco-mic".into()).spawn(move || {
            if let Some(file) = test_file {
                return play_file_as_mic(&file, sink, ready_tx, stop_rx);
            }
            match open_stream(sink) {
                Ok((stream, rate, name)) => {
                    let _ = ready_tx.send(Ok((rate, name)));
                    let _ = stop_rx.recv(); // keeps the stream alive until stop (or the Recorder drops)
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        })?;
        let (rate, device_name) = ready_rx.recv().map_err(|_| anyhow!("microphone thread died"))??;
        let resampler = if rate == SAMPLE_RATE {
            None
        } else {
            Some(
                LinearResampler::create(rate as i32, SAMPLE_RATE as i32)
                    .ok_or_else(|| anyhow!("cannot resample from {rate} Hz"))?,
            )
        };
        Ok(Self { samples, rate, resampler, stop: stop_tx, thread, device_name })
    }

    /// Returns the audio captured since the last call, as 16 kHz mono; recording goes on.
    pub fn take(&mut self) -> Vec<f32> {
        self.drain(false)
    }

    /// Stops recording and returns what was captured since the last [`Recorder::take`].
    pub fn stop(self) -> Vec<f32> {
        let Recorder { samples, resampler, stop, thread, .. } = self;
        let _ = stop.send(());
        let _ = thread.join();
        drain(&samples, resampler.as_ref(), true)
    }

    pub fn device_rate(&self) -> u32 {
        self.rate
    }

    fn drain(&mut self, flush: bool) -> Vec<f32> {
        drain(&self.samples, self.resampler.as_ref(), flush)
    }
}

fn drain(samples: &Mutex<Vec<f32>>, resampler: Option<&LinearResampler>, flush: bool) -> Vec<f32> {
    let raw = std::mem::take(&mut *samples.lock().unwrap());
    match resampler {
        None => raw,
        Some(r) => r.resample(&raw, flush),
    }
}

/// The `JACO_TEST_MIC` hook: feeds a WAV file into the recording at the speed of speech, 10 ms at a
/// time, until the end of the file or the stop.
fn play_file_as_mic(
    file: &Path,
    sink: Arc<Mutex<Vec<f32>>>,
    ready: mpsc::Sender<Result<(u32, String)>>,
    stop: mpsc::Receiver<()>,
) {
    let audio = match read_wav(file) {
        Ok(a) => a,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let _ = ready.send(Ok((SAMPLE_RATE, format!("test file {}", file.display()))));
    let step = SAMPLE_RATE as usize / 100;
    let started = std::time::Instant::now();
    for (i, chunk) in audio.chunks(step).enumerate() {
        let due = started + std::time::Duration::from_millis(10 * (i as u64 + 1));
        if stop.recv_timeout(due.saturating_duration_since(std::time::Instant::now())).is_ok() {
            return;
        }
        sink.lock().unwrap().extend_from_slice(chunk);
    }
    let _ = stop.recv();
}

/// Opens the default input. Asks for 16 kHz mono when the device offers it (PipeWire resamples
/// well); otherwise takes the device's default format and downmixes here.
fn open_stream(sink: Arc<Mutex<Vec<f32>>>) -> Result<(cpal::Stream, u32, String)> {
    let host = cpal::default_host();
    let device = host.default_input_device().context("no microphone (no default input device)")?;
    let name = device.name().unwrap_or_else(|_| "unknown".into());

    let wanted = device.supported_input_configs()?.find(|c| {
        c.channels() == 1
            && c.sample_format() == SampleFormat::F32
            && c.min_sample_rate().0 <= SAMPLE_RATE
            && c.max_sample_rate().0 >= SAMPLE_RATE
    });
    let (config, format): (StreamConfig, SampleFormat) = match wanted {
        Some(c) => (c.with_sample_rate(SampleRate(SAMPLE_RATE)).config(), SampleFormat::F32),
        None => {
            let d = device.default_input_config()?;
            (d.config(), d.sample_format())
        }
    };
    let channels = config.channels as usize;
    let rate = config.sample_rate.0;
    let err = |e| eprintln!("microphone error: {e}");

    let stream = match format {
        SampleFormat::F32 => device.build_input_stream(
            &config,
            move |data: &[f32], _| push_mono(&sink, data, channels, |s| s),
            err,
            None,
        )?,
        SampleFormat::I16 => device.build_input_stream(
            &config,
            move |data: &[i16], _| push_mono(&sink, data, channels, |s| s as f32 / 32768.0),
            err,
            None,
        )?,
        other => bail!("unsupported microphone sample format {other:?}"),
    };
    stream.play()?;
    Ok((stream, rate, name))
}

fn push_mono<T: Copy>(sink: &Mutex<Vec<f32>>, data: &[T], channels: usize, to_f32: impl Fn(T) -> f32) {
    let mut out = sink.lock().unwrap();
    for frame in data.chunks(channels) {
        out.push(frame.iter().map(|&s| to_f32(s)).sum::<f32>() / channels as f32);
    }
}
