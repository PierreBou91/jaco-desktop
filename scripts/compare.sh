#!/usr/bin/env bash
# Replays one recording through several models (on the GPU, cut at the pauses like the daemon) and
# prints each transcript with its timing. With a .txt next to the WAV (what was really said), also
# the WER.
#   ./scripts/compare.sh FILE.wav [MODEL...]
# Default file: the newest dictation saved by `jaco daemon --save-audio`.
set -euo pipefail
cd "$(dirname "$0")/.."

FILE="${1:-$(ls -t "$HOME"/.local/share/jaco/recordings/*.wav 2>/dev/null | head -1)}"
[ -f "$FILE" ] || { echo "no recording found; run the daemon with --save-audio and dictate" >&2; exit 1; }
shift || true
MODELS=("$@")
[ ${#MODELS[@]} -gt 0 ] || MODELS=(whisper-large-v3 canary-1b-v2 parakeet-v3-fp32 cohere-2b parakeet-v3)
LANG_FOR_FIXED="${JACO_LANG:-fr}" # Canary and Cohere must be told; set JACO_LANG=en for English

echo "recording: $FILE"
for m in "${MODELS[@]}"; do
  lang=auto
  case "$m" in canary-*|cohere-*) lang="$LANG_FOR_FIXED" ;; esac
  out="$(./target/release/jaco transcribe -m "$m" -p cuda -l "$lang" --vad "$FILE" 2>&1)" || { echo "== $m: FAILED"; continue; }
  echo
  echo "== $m (language $lang): $(echo "$out" | grep -o 'wav: .*' | sed 's/^wav: //')"
  echo "$out" | tail -1
done
