#!/usr/bin/env bash
# Compares models on FLEURS French and English (30 clips each) and on two 3.5-minute files (20 clips
# joined with 0.8 s pauses), cutting sentences at the pauses as the daemon does (--vad).
#   ./scripts/bench.sh [PROVIDER] [MODEL...]     PROVIDER: cuda (default) or cpu
# Prints one line per model and test set: WER and speed (RTF: processing time / audio length).
set -euo pipefail
cd "$(dirname "$0")/.."

PROVIDER="${1:-cuda}"
shift || true
MODELS=("$@")
[ ${#MODELS[@]} -gt 0 ] || MODELS=(parakeet-v3 parakeet-v3-fp32 canary-1b-v2 cohere-2b whisper-large-v3 whisper-turbo)
M="${JACO_MODELS_DIR:-$HOME/models/stt}"
JACO=./target/release/jaco

# Models that cannot detect the language get it from the test set; the others detect it.
lang_for() {
  case "$1" in
    parakeet-*) echo auto ;;
    *) echo "$2" ;;
  esac
}

run() { # model lang label files...
  local model="$1" lang="$2" label="$3"
  shift 3
  local out
  out="$("$JACO" transcribe -m "$model" -p "$PROVIDER" -l "$lang" --vad "$@" 2>&1)" || {
    echo "$model | $label | FAILED: $(echo "$out" | grep -m1 -i error)"
    return
  }
  local load total
  load="$(echo "$out" | grep -o 'loaded in [0-9.]* s' | head -1)"
  if [ $# -gt 1 ]; then total="$(echo "$out" | grep TOTAL | sed 's/^TOTAL //')"; else total="$(echo "$out" | grep -o 'wav: .*' | sed 's/^wav: //')"; fi
  echo "$model | $label | $load | $total"
}

for model in "${MODELS[@]}"; do
  run "$model" "$(lang_for "$model" fr)" "fr 30 clips" "$M"/fleurs/sub/fleurs-*.wav
  run "$model" "$(lang_for "$model" en)" "en 30 clips" "$M"/fleurs-en/sub/fleurs-*.wav
  run "$model" "$(lang_for "$model" fr)" "fr 3.5 min" "$M"/fleurs/long-fr.wav
  run "$model" "$(lang_for "$model" en)" "en 3.5 min" "$M"/fleurs-en/long-en.wav
done
