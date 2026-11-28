# Backlog

Parked ideas and open questions, not scheduled. The next steps themselves are planned separately.

## Open issues

- **Live and replay differ.** In Pierre's 63 s test, Whisper large-v3 live dropped "dis" ("ce que je
  même avec"); the replay of the saved audio through the same model kept it. Live and replay should
  cut the audio identically (2026-11-28).
- **Capitals and full stops at pauses.** Each piece is transcribed as its own sentence, so a pause
  over 1 s mid-sentence gives "ce que je dis. même avec" (Parakeet) or a capital after a pause.
- **No space between two dictations** typed one after the other into the same field (needs the text
  before the cursor from IBus, "surrounding text"; Myna does it).
- **Silence trimming only partly checked.** A recording where Silero hears no speech gives no text, and
  pauses are cut out of long dictations, but whether a model still invents text from near silence
  inside a piece was not measured. Earlier: Cohere turned 3.8 s of a quiet room into "C'est une très
  bonne chose." (2026-11-28).
- **Password refusal in a real app** (a Firefox login form): deferred by Pierre on 2026-11-28; so far
  tested only with a private IBus field set to purpose PASSWORD.

## Measurements to make

- The best CPU thread count on the 7950X3D (8 was a guess; the phone found 4 best).
- GPU memory per model; CPU speed of Parakeet fp32 (the laptop question).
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
