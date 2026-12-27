//! Embeds the sidecar's Python source into the binary.
//!
//! Only a whitelist is embedded (pyproject.toml, uv.lock, .python-version, and the .py,
//! .yml/.yaml and .txt files under src/, e.g. the sidecar's locales and the lyric aligners'
//! pinyin / kana dictionaries), so a local .venv or __pycache__
//! never ends up in the exe. Files are sorted by their /-separated relative path and line
//! endings are normalised, so the hashes are the same on every machine. Two hashes are
//! generated:
//! - SOURCE_HASH: everything, names the extracted source folder
//! - DEPS_HASH:   pyproject.toml + uv.lock only, names the Python environment, so a code-only
//!   change reuses the (multi-GB) environment

use std::path::{Path, PathBuf};
use std::{env, fs};

use sha2::{Digest, Sha256};

const TOP_LEVEL: &[&str] = &["pyproject.toml", "uv.lock", ".python-version"];
const DEPS: &[&str] = &["pyproject.toml", "uv.lock"];
/// File types embedded from src/.
const SRC_EXTENSIONS: &[&str] = &[".py", ".yml", ".yaml", ".txt"];

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let sidecar = manifest
        .join("../../sidecar")
        .canonicalize()
        .expect("sidecar/ folder next to crates/");

    let mut files: Vec<String> = TOP_LEVEL.iter().map(|s| s.to_string()).collect();
    collect_src(&sidecar, &sidecar.join("src"), &mut files);
    files.sort();

    let mut source = Sha256::new();
    let mut deps = Sha256::new();
    let mut entries = String::new();
    for rel in &files {
        let path = sidecar.join(rel);
        // Normalise line endings so a Windows checkout (autocrlf) hashes like a Unix one.
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let normalized = strip_cr(&bytes);
        feed(&mut source, rel, &normalized);
        if DEPS.contains(&rel.as_str()) {
            feed(&mut deps, rel, &normalized);
        }
        entries.push_str(&format!(
            "    ({rel:?}, include_bytes!({:?})),\n",
            path.display().to_string()
        ));
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rerun-if-changed={}", sidecar.join("src").display());

    let out =
        PathBuf::from(env::var("OUT_DIR").expect("cargo sets it")).join("embedded_sidecar.rs");
    let code = format!(
        "/// (relative path, contents) of every embedded sidecar file.\n\
         pub static FILES: &[(&str, &[u8])] = &[\n{entries}];\n\
         /// Hash of all embedded files.\n\
         pub const SOURCE_HASH: &str = {:?};\n\
         /// Hash of pyproject.toml + uv.lock.\n\
         pub const DEPS_HASH: &str = {:?};\n",
        hex::encode(&source.finalize()[..8]),
        hex::encode(&deps.finalize()[..8]),
    );
    fs::write(out, code).expect("OUT_DIR can be written");
}

fn collect_src(root: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir)
        .expect("sidecar/src can be read")
        .flatten()
    {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "__pycache__" && !name.starts_with('.') {
                collect_src(root, &path, out);
            }
        } else if SRC_EXTENSIONS.iter().any(|ext| name.ends_with(ext)) {
            let rel = path
                .strip_prefix(root)
                .expect("found under root")
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel);
        }
    }
}

fn feed(hasher: &mut Sha256, name: &str, contents: &[u8]) {
    hasher.update(name.as_bytes());
    hasher.update([0]);
    hasher.update(contents);
    hasher.update([0]);
}

fn strip_cr(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().copied().filter(|&b| b != b'\r').collect()
}
