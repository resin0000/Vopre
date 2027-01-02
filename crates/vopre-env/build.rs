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

#[path = "src/source_hash.rs"]
mod source_hash;

const TOP_LEVEL: &[&str] = &["pyproject.toml", "uv.lock", ".python-version"];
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
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        source_hash::feed_normalized(&mut source, rel, &bytes);
        if source_hash::DEPS_FILES.contains(&rel.as_str()) {
            source_hash::feed_normalized(&mut deps, rel, &bytes);
        }
        entries.push_str(&format!(
            "    ({rel:?}, include_bytes!({:?})),\n",
            path.display().to_string()
        ));
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let out =
        PathBuf::from(env::var("OUT_DIR").expect("cargo sets it")).join("embedded_sidecar.rs");
    let code = format!(
        "/// (relative path, contents) of every embedded sidecar file.\n\
         pub static FILES: &[(&str, &[u8])] = &[\n{entries}];\n\
         /// Hash of all embedded files.\n\
         pub const SOURCE_HASH: &str = {:?};\n\
         /// Hash of pyproject.toml + uv.lock.\n\
         pub const DEPS_HASH: &str = {:?};\n",
        source_hash::finish_short_hex(source),
        source_hash::finish_short_hex(deps),
    );
    fs::write(out, code).expect("OUT_DIR can be written");
}

fn collect_src(root: &Path, dir: &Path, out: &mut Vec<String>) {
    // Watch every visited directory so adding or removing a file in any nested package
    // (not just sidecar/src itself) always retriggers this build script.
    println!("cargo:rerun-if-changed={}", dir.display());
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
