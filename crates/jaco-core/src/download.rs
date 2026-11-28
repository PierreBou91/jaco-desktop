//! Downloads a model from its pinned [`Source`]: file by file into `<file>.part`, hashed as it
//! arrives, renamed only once its size and SHA-256 match. A file already there with the right size
//! is checked again (hash) rather than downloaded twice.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use crate::models::{ModelFile, ModelSpec};

/// Progress: bytes done and total, for the whole model.
pub type Progress<'a> = &'a mut dyn FnMut(u64, u64);

/// Whether the model's files are all in `models_dir` with the right sizes (fast: no hashing).
pub fn on_disk(spec: &ModelSpec, models_dir: &Path) -> bool {
    let dir = models_dir.join(spec.dir);
    match &spec.source {
        Some(src) => src.files.iter().all(|f| std::fs::metadata(dir.join(f.path)).is_ok_and(|m| m.len() == f.size)),
        None => dir.is_dir(),
    }
}

/// Downloads what is missing. `cancel` stops between two reads (the `.part` file stays, and is
/// started again next time).
pub fn fetch(spec: &ModelSpec, models_dir: &Path, cancel: &AtomicBool, progress: Progress) -> Result<()> {
    let src = spec.source.as_ref().with_context(|| format!("{} has no download source", spec.id))?;
    let dir = models_dir.join(spec.dir);
    std::fs::create_dir_all(&dir)?;
    let total = src.size();
    let mut done = 0;
    for f in src.files {
        let path = dir.join(f.path);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() == f.size) && hash_matches(&path, f)? {
            done += f.size;
            progress(done, total);
            continue;
        }
        let url = format!("https://huggingface.co/{}/resolve/{}/{}", src.repo, src.commit, f.path);
        download(&url, &path, f, cancel, &mut |n| progress(done + n, total))?;
        done += f.size;
    }
    Ok(())
}

fn hash_matches(path: &Path, f: &ModelFile) -> Result<bool> {
    let Some(want) = f.sha256 else { return Ok(true) };
    let mut hasher = Sha256::new();
    let mut file = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()) == want)
}

fn download(url: &str, path: &Path, f: &ModelFile, cancel: &AtomicBool, progress: &mut dyn FnMut(u64)) -> Result<()> {
    let part = path.with_file_name(format!("{}.part", f.path.rsplit('/').next().unwrap_or(f.path)));
    let response = ureq::get(url).call().with_context(|| format!("cannot download {url}"))?;
    let mut body = response.into_body().into_reader();
    let mut out = std::fs::File::create(&part).with_context(|| format!("cannot write {}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut n_total = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            bail!("download cancelled");
        }
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        n_total += n as u64;
        progress(n_total);
    }
    out.flush()?;
    if n_total != f.size {
        bail!("{}: got {n_total} bytes, expected {}", f.path, f.size);
    }
    if let Some(want) = f.sha256 {
        let got = hex(&hasher.finalize());
        if got != want {
            bail!("{}: SHA-256 {got}, expected {want}", f.path);
        }
    }
    std::fs::rename(&part, path)?;
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
