//! Making ONNX Runtime's CUDA provider loadable, and failing loudly when it is not.
//!
//! ONNX Runtime opens `libonnxruntime_providers_cuda.so` only when a session asks for CUDA. That
//! library has no search path of its own, so it cannot find cuBLAS, cuDNN and the CUDA runtime that
//! sit next to our binary, and sherpa-onnx then silently falls back to the CPU. We load those
//! libraries first, globally: once a library is loaded, the dynamic linker reuses it by name.
//! (ONNX Runtime's Python package does the same with `preload_dlls`.)

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result, anyhow};
use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_NOW};

/// In dependency order: each one only needs the ones before it (and the driver's libcuda.so.1).
const LIBS: &[&str] = &[
    "libcudart.so.13",
    "libcublasLt.so.13",
    "libcublas.so.13",
    "libcurand.so.10",
    "libcudnn.so.9",
    // Not the provider itself: it needs a bridge that ONNX Runtime sets up when it opens it, and
    // loading it ourselves first crashes the process.
];

/// Loads the CUDA libraries from the binary's folder. Safe to call many times.
pub fn preload() -> Result<()> {
    static DONE: OnceLock<std::result::Result<(), String>> = OnceLock::new();
    DONE.get_or_init(|| load_all().map_err(|e| format!("{e:#}")))
        .clone()
        .map_err(|e| anyhow!(e))
}

fn load_all() -> Result<()> {
    let dir = lib_dir()?;
    for name in LIBS {
        let path = dir.join(name);
        // SAFETY: these are NVIDIA's and ONNX Runtime's own libraries; loading them runs their
        // initialisers, which is what ONNX Runtime would do itself.
        let lib = unsafe { Library::open(Some(&path), RTLD_NOW | RTLD_GLOBAL) }.with_context(|| {
            format!(
                "CUDA was asked for but {} does not load. Is this a GPU build \
                 (SHERPA_ONNX_LIB_DIR, see scripts/fetch-gpu-libs.sh)?",
                path.display()
            )
        })?;
        std::mem::forget(lib); // keep it loaded for the life of the process
    }
    Ok(())
}

fn lib_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("cannot find our own binary")?;
    Ok(exe.parent().map(Path::to_path_buf).unwrap_or_default())
}

/// Whether ONNX Runtime really opened its CUDA provider in this process. sherpa-onnx falls back to
/// the CPU with only a log line when it cannot (CPU-only build, missing library), so check the
/// process's own memory map after loading a model on CUDA.
pub fn cuda_provider_loaded() -> bool {
    std::fs::read_to_string("/proc/self/maps")
        .is_ok_and(|maps| maps.contains("libonnxruntime_providers_cuda.so"))
}
