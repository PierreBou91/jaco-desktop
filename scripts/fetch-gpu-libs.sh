#!/usr/bin/env bash
# Fetches everything Jaco needs to run models on an NVIDIA GPU, into one folder outside the system:
#   ~/.local/share/jaco/gpu-libs/   (delete it to undo; nothing else is touched)
#
# - sherpa-onnx v2.0.3 CUDA 13 build (with ONNX Runtime 1.28.2 and its CUDA provider)
# - NVIDIA's CUDA 13.0 runtime, cuBLAS, cuRAND, and cuDNN 9 (cuda13 variant), official redistributables
#
# Every archive is pinned by SHA-256 (from GitHub's release digests and NVIDIA's redistrib manifests).
# Needs an NVIDIA driver that supports CUDA 13.0 (580 or newer).
set -euo pipefail

DEST="${JACO_GPU_LIBS:-$HOME/.local/share/jaco/gpu-libs}"
# --nvidia-only: only NVIDIA's libraries (an installed package already carries the CUDA build of
# sherpa-onnx and ONNX Runtime).
NVIDIA_ONLY=false
[ "${1:-}" = "--nvidia-only" ] && NVIDIA_ONLY=true
NV=https://developer.download.nvidia.com/compute
SHERPA=sherpa-onnx-v2.0.3-cuda-13.x-cudnn-9.x-onnxruntime1.28.2-linux-x64-gpu

# url sha256
ARCHIVES=(
  "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/$SHERPA.tar.bz2 2518e9d013436fcde8468c2e05f6d6e87e489b2d81de86bb57c6b2de7798bd55"
  "$NV/cuda/redist/cuda_cudart/linux-x86_64/cuda_cudart-linux-x86_64-13.0.96-archive.tar.xz 25b8071951baba827be1580b841d363464f6ee6c39f48d33a81646f90cc95ed1"
  "$NV/cuda/redist/libcublas/linux-x86_64/libcublas-linux-x86_64-13.1.1.3-archive.tar.xz 980cbd746a63566602d1699e2ade005c49408bd95618a57d0888f475e5c721a4"
  "$NV/cuda/redist/libcurand/linux-x86_64/libcurand-linux-x86_64-10.4.0.35-archive.tar.xz ee0dbf473998050bda876cb945634bec87d44b90b05a5550e9c2499ab7c1a5c3"
  "$NV/cudnn/redist/cudnn/linux-x86_64/cudnn-linux-x86_64-9.28.1.4_cuda13-archive.tar.xz 324d85cd0f3415c28cf5b193584ea5a2903feb92ac77fb8995017fd3ecbb4283"
)

mkdir -p "$DEST/dl" "$DEST/lib"
for entry in "${ARCHIVES[@]}"; do
  read -r url sha <<<"$entry"
  if $NVIDIA_ONLY && [[ "$url" == *sherpa-onnx* ]]; then continue; fi
  file="$DEST/dl/$(basename "$url")"
  if ! { [ -f "$file" ] && echo "$sha  $file" | sha256sum -c --quiet; }; then
    echo "downloading $(basename "$url")"
    curl -fL --retry 3 -o "$file" "$url"
    echo "$sha  $file" | sha256sum -c --quiet
  fi
  echo "unpacking $(basename "$url")"
  tmp="$(mktemp -d "$DEST/unpack.XXXXXX")"
  tar xf "$file" -C "$tmp"
  # Keep only shared libraries (and their version symlinks), flattened into one lib folder.
  find "$tmp" -path '*/lib/*' -not -path '*/stubs/*' -name '*.so*' \( -type f -o -type l \) -exec cp -P {} "$DEST/lib/" \;
  rm -rf "$tmp"
done

echo
echo "done: $DEST/lib"
echo "build with: SHERPA_ONNX_LIB_DIR=$DEST/lib cargo build --release"
