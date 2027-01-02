//! Shared hashing for the sidecar's embedded source and Python environment (`DEPS_HASH`).
//! Included by both `build.rs` and `src/lib.rs` so `--dev` and embedded builds always agree.

use std::path::Path;
use std::{fs, io};

use sha2::{Digest, Sha256};

pub const DEPS_FILES: &[&str] = &["pyproject.toml", "uv.lock"];

/// Strip `\r` so a Windows checkout (autocrlf) hashes identically to a Unix checkout,
/// then feed `name\0bytes\0` into `hasher`.
pub fn feed_normalized(hasher: &mut Sha256, name: &str, bytes: &[u8]) {
    let normalized: Vec<u8> = bytes.iter().copied().filter(|&b| b != b'\r').collect();
    hasher.update(name.as_bytes());
    hasher.update([0]);
    hasher.update(&normalized);
    hasher.update([0]);
}

pub fn finish_short_hex(hasher: Sha256) -> String {
    hex::encode(&hasher.finalize()[..8])
}

#[allow(dead_code)]
pub fn hash_deps_dir(dir: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    for name in DEPS_FILES {
        let bytes = fs::read(dir.join(name))?;
        feed_normalized(&mut hasher, name, &bytes);
    }
    Ok(finish_short_hex(hasher))
}
