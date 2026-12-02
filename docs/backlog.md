# Backlog

Parked ideas and open questions, not scheduled. The next steps themselves are planned separately.

## Open issues

- **Capitals after a pause** stay ("Même avec" when the model starts the next piece with a capital):
  only a lowercase continuation is joined (step A). Live text (step B) may give a better signal.
- **Live equals replay, to confirm live**: fixed and tested on files (step A); the next dictation
  saved with `--save-audio` and checked with `scripts/compare.sh` will confirm it on the microphone.
- **Silence trimming only partly checked.** A recording where Silero hears no speech gives no text,
  but pauses stay inside the pieces (no audio is dropped), and whether a model invents text from
  near silence inside a piece was not measured. Earlier: Cohere turned 3.8 s of a quiet room into "C'est une très
  bonne chose." (2026-11-28).
- **Password refusal in a real app** (a Firefox login form): deferred by Pierre on 2026-11-28; so far
  tested only with a private IBus field set to purpose PASSWORD.

## Measurements to make

- The best CPU thread count on other processors (on the 7950X3D, 8 is best: 16 gains nothing).
- GPU memory per model (CPU speed of Parakeet fp32: measured 2026-12-02, see measurements).
- WER rule: numbers ("1 400" against "1400", "deux mille dix" against "2010") count as errors.
  Consider normalising numbers before scoring, as an extra column so phone numbers stay comparable.
- The microphone path resamples with sherpa-onnx's linear resampler when the device does not offer
  16 kHz directly. Check what PipeWire gives and whether resampling quality matters for WER.

## Ideas

- Qwen3-ASR 0.6B was much less accurate on CUDA than on the CPU (16 % against 7 % WER on 5 clips);
  a 1.7B version exists (community int8 export). Not pursued after Parakeet fp32 was chosen.
- Canary 1B v2 was flawless in French on Pierre's voice when told the language; with a fast spoken
  language detection, it could be worth another look.
- `fetch-gpu-libs.sh` keeps the 1.75 GB of downloaded archives in `dl/`; delete them after unpacking?
- zbus 6 (no blocking API): upgrade when there is a reason.
