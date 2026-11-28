#!/usr/bin/env bash
# Downloads models into the models folder (~/models/stt by default),
# each from a pinned Hugging Face commit, every file checked by size and, for the large ones, SHA-256
# (Hugging Face's LFS hash). Small text files (tokens) are checked by size; the commit pins them.
#   ./scripts/fetch-models.sh [MODEL...]
# Models: parakeet-v3-fp32 (the default, GPU), parakeet-v3-int8 (the phone's, for the CPU), and the
# other candidates measured on 2026-11-28: whisper-large-v3 canary-1b-v2-fp16. Default: parakeet-v3-fp32.
# Re-running skips files already downloaded and verified.
set -euo pipefail

DEST="${JACO_MODELS_DIR:-$HOME/models/stt}"
HF=https://huggingface.co

# One line per file: path size sha256 ("-" when Hugging Face gives none).
manifest() {
  case "$1" in
    parakeet-v3-fp32)
      # NVIDIA Parakeet TDT 0.6B v3, full precision. CC-BY-4.0.
      echo "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3 5fcc0122fe87e8365e339e467af90c67b746218f sherpa-onnx-nemo-parakeet-tdt-0.6b-v3"
      cat <<'EOF'
encoder.onnx 41838346 36b758364dfddce472b9a9f75bf6049bbd35c886d7927e3eda80d4ceb3348512
encoder.weights 2435420160 3af3f51af5f2d01dbbf5af47d42c7962a2c205f11004254bb4f2b979862f39a8
decoder.onnx 47233744 caed31af1bb08edcc09a01a1c3cbb4d4eb5bfdb9c4e5f307012f84bbf5dbfdbc
joiner.onnx 25286331 0f294e5ba9021a3d80e492de94abe4c116f0afce78452c7debb5dd07690d0340
tokens.txt 93939 -
EOF
      ;;
    parakeet-v3-int8)
      # The phone app's model, same commit and hashes as its ModelCatalog.kt. CC-BY-4.0.
      echo "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8 2bda32ec70b097a55adaa07d9a7173915b43cc78 sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8"
      cat <<'EOF2'
encoder.int8.onnx 652184281 acfc2b4456377e15d04f0243af540b7fe7c992f8d898d751cf134c3a55fd2247
decoder.int8.onnx 11845275 179e50c43d1a9de79c8a24149a2f9bac6eb5981823f2a2ed88d655b24248db4e
joiner.int8.onnx 6355277 3164c13fc2821009440d20fcb5fdc78bff28b4db2f8d0f0b329101719c0948b3
tokens.txt 93939 d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d
EOF2
      ;;
    whisper-large-v3)
      # OpenAI Whisper large-v3, full precision. MIT.
      echo "csukuangfj/sherpa-onnx-whisper-large-v3 2a6507094dd6020d939d78e3f1834a1d06267fca sherpa-onnx-whisper-large-v3"
      cat <<'EOF'
large-v3-encoder.onnx 762135 a55051fb0570a1a1c1d05b57988b949bf029fee2bd218245250720353076b756
large-v3-encoder.weights 2967470080 23ed0376b33fd0e2b9de5043ca2830ce5cdb0219ef18f79ced25987fe38e1cb4
large-v3-decoder.onnx 2835288 fc6e718cd7863e5d7330fb581347cb397dee756a0ed2063990f37ca20a4ad666
large-v3-decoder.weights 3206492160 b66bdf300b57c68ef7b31b2e4038fcd1377a105928af1ef621afd4dce7aa6b49
large-v3-tokens.txt 816730 -
EOF
      ;;
    canary-1b-v2-fp16)
      # NVIDIA Canary 1B v2, half precision (community export by Sarphix). CC-BY-4.0.
      echo "Sarphix/canary-1b-v2-sherpa-onnx-int8 7d513cd4f39f6c7dc75c13a284b5e345b37f6198 sherpa-onnx-nemo-canary-1b-v2-fp16"
      cat <<'EOF'
encoder.fp16.onnx 1644472275 8505ac066a56480a63cad2ef9fc2f67022e43f202998bbb5819c956bdec0db72
decoder.fp16.onnx 338252012 4edc4237dee4822e7f42b4ea81f5e46b706ca9869d16c37f1581d6c4e5d2ead9
tokens.txt 224406 -
EOF
      ;;
    *) echo "unknown model $1" >&2; return 1 ;;
  esac
}

fetch() {
  local header repo commit dir path size sha file
  { read -r header; read -r repo commit dir <<<"$header"
    mkdir -p "$DEST/$dir"
    while read -r path size sha; do
      file="$DEST/$dir/$path"
      if [ -f "$file" ] && [ "$(stat -c %s "$file")" = "$size" ] &&
         { [ "$sha" = - ] || echo "$sha  $file" | sha256sum -c --quiet; }; then
        echo "ok $dir/$path"
        continue
      fi
      echo "downloading $dir/$path ($((size / 1000000)) MB)"
      curl -fL --retry 3 -o "$file" "$HF/$repo/resolve/$commit/$path"
      [ "$(stat -c %s "$file")" = "$size" ] || { echo "size mismatch: $file" >&2; exit 1; }
      [ "$sha" = - ] || echo "$sha  $file" | sha256sum -c --quiet
    done
  } < <(manifest "$1")
}

models=("$@")
[ ${#models[@]} -gt 0 ] || models=(parakeet-v3-fp32)
for m in "${models[@]}"; do fetch "$m"; done
echo "done"
