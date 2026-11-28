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
