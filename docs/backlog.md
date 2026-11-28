# Backlog

Parked ideas and open questions, not scheduled.

- Qwen3-ASR is much less accurate on CUDA than on the CPU (16 % against 7 % WER on 5 clips). Find out why
  before benchmarking a bigger Qwen3-ASR on the GPU.
- Measure the best CPU thread count on the 7950X3D (8 was a guess; the phone found 4 best).
- WER rule: numbers ("1 400" against "1400", "deux mille dix" against "2010") count as errors. Consider
  normalising numbers before scoring, as an extra column so phone numbers stay comparable.
- The microphone path resamples with sherpa-onnx's linear resampler when the device does not offer
  16 kHz directly. Check what PipeWire gives and whether resampling quality matters for WER.
- `fetch-gpu-libs.sh` keeps the 1.75 GB of downloaded archives in `dl/`; delete them after unpacking?
- Cohere on 3.8 s of a quiet room (nobody speaking to it) produced "C'est une très bonne chose.": either
  background sound or an invented sentence. If invented, trim silence with Silero VAD (voice activity
  detection) before transcribing, as the daemon will need anyway.
