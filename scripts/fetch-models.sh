#!/usr/bin/env bash
# Downloads models into ~/models/stt (or $JACO_MODELS_DIR), pinned by commit, each file checked by
# size and SHA-256. The pinned list lives in crates/jaco-core/src/models.rs; `jaco models` shows it.
#   ./scripts/fetch-models.sh [MODEL...]      default: parakeet-v3-fp32 (the default model)
set -euo pipefail
cd "$(dirname "$0")/.."
JACO=./target/release/jaco
[ -x "$JACO" ] || { echo "build first: cargo build --release" >&2; exit 1; }
models=("$@")
[ ${#models[@]} -gt 0 ] || models=(parakeet-v3-fp32)
args=()
[ -n "${JACO_MODELS_DIR:-}" ] && args=(--models-dir "$JACO_MODELS_DIR")
for m in "${models[@]}"; do "$JACO" fetch "$m" "${args[@]}"; done
