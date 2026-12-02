# Measurements

Machine: desktop, Ryzen 9 7950X3D (processor boost off), RTX 4090 (driver 580.178, CUDA 13.0),
Ubuntu 26.04. sherpa-onnx 2.0.3, ONNX Runtime 1.28.2.

RTF (real-time factor) is processing time divided by audio length: 0.03 means 1 s of work for 33 s of
speech. WER (word error rate) uses the phone app's rule (`Wer.kt`): case and punctuation ignored, but
"1 400" against "1400" or "deux mille dix" against "2010" count as errors.

## 2026-11-28: first smoke test, CPU against GPU

5 FLEURS French clips (`~/models/stt/fleurs/sub/fleurs-00` to `04`, 52.9 s of audio, 143 words), CPU
with 8 threads, `jaco transcribe -m <model> -p <cpu|cuda> [-l fr]`. Times are for the 5 clips, model
already loaded and warmed up. Too few clips for WER to mean much: 1 error is 0.7 %.

| Model | Load CPU / GPU | 5 clips CPU | 5 clips GPU | WER CPU | WER GPU |
|---|---|---|---|---|---|
| Parakeet TDT 0.6B v3 int8 | 1.6 s / 2.0 s | 1.44 s (RTF 0.027) | 1.57 s (0.030) | 2.1 % | 1.4 % |
| Canary 180M int8 (`-l fr`) | 0.8 s / 1.0 s | 3.07 s (0.058) | 2.68 s (0.051) | 9.8 % | 9.8 % |
| Cohere Transcribe 2B int8 (`-l fr`) | 4.4 s / 5.2 s | 6.54 s (0.124) | 3.62 s (0.068) | 2.1 % | 2.1 % |
| Qwen3-ASR 0.6B int8 | 2.7 s / 2.9 s | 8.25 s (0.156) | 10.28 s (0.194) | 7.0 % | 16.1 % |
| Omnilingual 300M int8 | 0.8 s / 1.2 s | 2.20 s (0.042) | 1.49 s (0.028) | 17.5 % | 17.5 % |
| Whisper large-v3 turbo int8 (`-l fr`) | 2.0 s / 2.2 s | 11.64 s (0.220) | 4.38 s (0.083) | 2.8 % | 2.8 % |
| Whisper small int8 (`-l fr`) | 1.3 s / 1.5 s | 13.84 s (0.262) | 3.21 s (0.061) | 7.0 % | 7.0 % |
| Whisper small **fp32** (`-l fr`) | 2.2 s / 1.6 s | 16.17 s (0.306) | **1.57 s (0.030)** | 4.9 % | 4.9 % |

Parakeet int8 on all 30 clips (298.5 s of audio): CPU 8.5 s, RTF 0.028, WER 7.4 % (the phone measured 7 %).

What this says:
- **int8 models barely use the GPU.** ONNX Runtime's CUDA provider lacks most int8 (quantised) operations
  and runs them on the CPU: Parakeet int8 on "cuda" held only 386 MiB of GPU memory for a 650 MB encoder,
  and is no faster. The full-precision Whisper small is 10 times faster on the GPU than on the CPU. Heavy
  GPU models must be fp32 or fp16 exports (step 4).
- On the CPU, Parakeet int8 is already very fast: about 0.3 s for a 12 s sentence.
- **Qwen3-ASR gets much worse on CUDA** (16.1 % against 7.0 %) and slower. Not investigated.
- Canary writes numbers in words ("deux mille dix"), which this WER rule punishes.
- Not measured yet: the best CPU thread count on this processor (8 was a guess), the time from "stop"
  to text with the microphone, and GPU memory per model.

How the GPU was proven to run: `jaco` refuses to continue when ONNX Runtime did not really open its
CUDA provider (see `crates/jaco-core/src/gpu.rs`), `nvidia-smi` lists the `jaco` process with GPU
memory, and full-precision speed rises tenfold.

## 2026-11-28: long dictations, cutting sentences at the pauses

Feeding a whole long recording to a model fails: Parakeet int8 on 3.5 min of French in one go,
51.7 % WER (it drops half the words); Whisper reads 30 s at most. So the daemon cuts the recording
into sentences at the pauses (Silero VAD) and transcribes each while the next is spoken
(`crates/jaco-core/src/segmenter.rs`). Test files: 20 FLEURS clips joined with 0.8 s pauses,
`~/models/stt/fleurs/long-fr.wav` (213 s) and `~/models/stt/fleurs-en/long-en.wav` (206 s), next to
the clips one by one. Parakeet int8, CPU:

| Cutting | 20 fr clips | fr 3.5 min |
|---|---|---|
| none (each clip whole) | 7.7 % | 51.7 % |
| pauses of 0.6 s, keep only what Silero calls speech | 10.8 % | 16.1 % |
| same, 0.3 s margins | 9.6 % | 13.6 % |
| pauses of 1 s, all audio kept, pieces cut at the quietest point, at most 25 s | 8.1 % | 11.0 % |
| same, at most 15 s (chosen) | 8.1 % | **7.3 %** |
| same, at most 10 s | 9.4 % | 10.6 % |

Lessons: Silero misses quiet or noisy speech (whole sentences were dropped), so the pauses only choose
where to cut and no audio is thrown away; 0.6 s pauses cut mid-sentence; Parakeet int8 loses words
in pieces over about 20 s. With the chosen settings, English: 6.6 % on 3.5 min against 7.1 % clip by
clip. Differences under about 1.5 points are noise at this size (500 to 700 words per set; a number
written in words or digits alone moves 2 words).

## 2026-11-28: heavier models on the GPU

RTX 4090, `scripts/bench.sh cuda`, every model with the same cutting as the daemon. The test sets:
French, the phone benchmark's 30 clips (`~/models/stt/fleurs/sub`); English, the first 30 distinct
sentences of FLEURS `en_us` dev (`~/models/stt/fleurs-en/sub`, from Hugging Face `google/fleurs` at
commit 70bb2e84b976b7e960aa89f1c648e09c59f894dd). FLEURS dev:
30 French clips (731 words), 30 English clips (598 words), and the two 3.5-minute files. Language set
per test set, except Parakeet (detects it). WER, then speed as RTF (processing time / audio length).

| Model | fr clips | en clips | fr 3.5 min | en 3.5 min | Mean WER | RTF | Load |
|---|---|---|---|---|---|---|---|
| Parakeet v3 int8 (today's) | 7.5 % | 7.0 % | 7.5 % | 6.6 % | 7.2 % | 0.031 | 2 s |
| **Parakeet v3 fp32** | 4.9 % | 5.9 % | 5.9 % | 6.6 % | 5.8 % | **0.011** | 1 s |
| **Canary 1B v2 fp16** | 6.0 % | 3.7 % | 5.3 % | 5.0 % | 5.0 % | 0.031 | 5 s |
| Cohere Transcribe 2B int8 | 7.3 % | 5.5 % | 4.3 % | 6.6 % | 5.9 % | 0.062 | 5 s |
| **Whisper large-v3 fp32** | 5.7 % | 4.2 % | 4.5 % | 4.7 % | **4.8 %** | 0.067 | 4 s |
| Whisper large-v3 turbo int8 | 7.3 % | 5.5 % | 7.7 % | 6.4 % | 6.7 % | 0.080 | 2 s |

Whisper large-v3 detecting the language itself (`-l auto`): the same 5.7 % and 4.2 % on the clips,
RTF 0.07 to 0.08.

What this says:
- Every model is far faster than speech: the slowest, RTF 0.08, needs 1.2 s for a 15 s sentence. With
  sentences transcribed during the dictation, the wait after the stop is that of the last sentence.
- Most accurate: Whisper large-v3 and Canary 1B v2, within noise of each other; Canary is twice as fast
  but must be told the language. Parakeet fp32 is close behind, detects the language, and is 6 times
  faster than Whisper: the one that leaves room for live text.
- Full precision is what the GPU wants: Parakeet fp32 is both more accurate and 3 times faster than
  int8 on the same card.
- Canary 1B v2 is a community export (Hugging Face `Sarphix/canary-1b-v2-sherpa-onnx-int8`, pinned
  commit): it loads and scores well, but its export was not checked against NVIDIA's model.
- Not measured: GPU memory per model, Qwen3-ASR 1.7B, CPU speed of the heavy models.

## 2026-11-28: Pierre's own voice

Pierre read a 150-word text, English then French (63 s), into the daemon with `--save-audio`; the
recording was then replayed through each model with `scripts/compare.sh` (GPU, cut at the pauses).

| Model | WER | Time for 63 s | Notes |
|---|---|---|---|
| Whisper large-v3 fp32 | 1.9 % | 4.4 s | no punctuation or capitals in the first French sentences; "20/26" |
| Parakeet v3 fp32 | 3.2 % | 0.6 s | clean punctuation in both languages; numbers in words |
| Whisper large-v3 turbo int8 | 3.2 % | 4.7 s | "2026", "15%", "20h"; "hunging face" |
| Parakeet v3 int8 | 5.8 % | 2.0 s | "Hugg" for "Hugging Face" |
| Canary 1B v2 fp16, told French | 47.7 % | 2.0 s | translated the English half into French; French half flawless |
| Cohere 2B int8, told French | 27.1 % | 3.9 s | mixed the languages up |

Live, Whisper large-v3 dropped one word ("dis") that the replay of the same audio kept: live and
replay should cut the same way; to investigate.

## 2026-12-02: Parakeet v3 full precision on the CPU

The question for a machine without a GPU (a laptop, a server). Ryzen 9 7950X3D (16 cores, boost
off), `jaco transcribe -p cpu --vad`, the 30 French clips and the 3.5-minute French file:

| Model | Threads | WER clips | RTF clips | 3.5 min file |
|---|---|---|---|---|
| Parakeet v3 fp32 | 4 | 4.9 % | 0.045 | 10.4 s, 5.9 % |
| Parakeet v3 fp32 | 8 | 4.9 % | 0.028 | 6.4 s, 5.9 % |
| Parakeet v3 fp32 | 16 | 4.9 % | 0.028 | 6.5 s, 5.9 % |
| Parakeet v3 int8 | 8 | 7.8 % | 0.027 | 6.1 s, 7.3 % |

On this processor full precision costs nothing in speed on the CPU (about 0.28 s for 10 s of speech)
and makes about 40 % fewer errors than int8; past 8 threads nothing is gained. The GPU stays 2.5
times faster (RTF 0.011). Not measured: other processors (older ones without AVX-512 may be
slower), several dictations at once, memory (the fp32 files are 2.5 GB).
