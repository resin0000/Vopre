//! Model downloads. The sidecar describes the models (`models.catalog`, built from
//! audio-separator's own list); this module checks what is in `<data>/models` and downloads
//! the rest. The catalog comes from another process, so its paths are validated before use.
//!
//! A model counts as installed when every one of its files exists and, where the catalog
//! gives a size, has that size. Installed files are not re-hashed (that would read GBs on
//! every start); SHA-256 is checked right after each download.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use vopre_protocol::{ModelCatalog, ModelFile};

use crate::download::{self, Expect};
use crate::{CancelToken, DataDir, Error, Progress, uvr};

/// Turn a catalog path (relative, `/`-separated) into a path under `models`. Rejects absolute
/// paths, drive letters, `..`, `.`, empty segments and backslashes.
pub(crate) fn resolve(models: &Path, rel: &str) -> Result<PathBuf, Error> {
    let bad = |why: &str| Error::Catalog(format!("model file path {rel:?} {why}"));
    if rel.is_empty() {
        return Err(bad("is empty"));
    }
    if rel.contains('\\') || rel.contains(':') {
        return Err(bad("must be relative with '/' separators"));
    }
    let mut out = models.to_path_buf();
    for segment in rel.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(bad("must not have empty, '.' or '..' segments"));
        }
        let mut parts = Path::new(segment).components();
        match (parts.next(), parts.next()) {
            (Some(Component::Normal(_)), None) => out.push(segment),
            _ => return Err(bad("is not a plain relative path")),
        }
    }
    Ok(out)
}

fn file_installed(models: &Path, file: &ModelFile) -> bool {
    let Ok(path) = resolve(models, &file.path) else {
        return false;
    };
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && file.size.is_none_or(|size| meta.len() == size),
        Err(_) => false,
    }
}

/// The ids in `ids` (in order, without duplicates) that aren't fully installed. An id the
/// catalog doesn't know counts as missing; [`download_models`] then reports it.
pub fn missing_models<'a>(
    data: &DataDir,
    catalog: &'a ModelCatalog,
    ids: &[&'a str],
) -> Vec<&'a str> {
    let models = data.models();
    let mut missing: Vec<&'a str> = Vec::new();
    for &id in ids {
        if missing.contains(&id) {
            continue;
        }
        let installed = catalog
            .models
            .get(id)
            .is_some_and(|spec| spec.files.iter().all(|f| file_installed(&models, f)));
        if !installed {
            missing.push(id);
        }
    }
    missing
}

/// Approximate download size of `ids` in MB (from the catalog's `size_mb`; unknown ids
/// count 0). Pass the result of [`missing_models`] for "N MB to download".
pub fn download_size_mb(catalog: &ModelCatalog, ids: &[&str]) -> u32 {
    let mut seen: Vec<&str> = Vec::new();
    ids.iter()
        .filter(|id| {
            let new = !seen.contains(id);
            seen.push(id);
            new
        })
        .filter_map(|id| catalog.models.get(*id))
        .map(|spec| spec.size_mb)
        .sum()
}

/// Download every missing file of `ids` into `<data>/models`.
///
/// Progress: one `Progress::Step("Downloading model <id>")` per model that needs files, then
/// `Progress::Download { what: <id>, done, total }` per file (at most ~10 per second, plus one
/// when a file completes; `done`/`total` restart for each file of a multi-file model).
///
/// Each file goes to `<file>.partial` and is renamed after its size and SHA-256 (when the
/// catalog gives them) check out. A `.partial` from an interrupted run is resumed. On cancel
/// the current partial file is deleted and [`Error::Cancelled`] returned; finished files stay.
///
/// A file with a SHA-256 that Ultimate Vocal Remover already has (same name and hash, see
/// `uvr.rs`) is copied from UVR's folder instead of downloaded.
pub fn download_models(
    data: &DataDir,
    catalog: &ModelCatalog,
    ids: &[&str],
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    download_models_from(data, catalog, ids, uvr::model_dirs, cancel, progress)
}

/// [`download_models`] with the UVR folders to look in (looked up only if something is missing).
fn download_models_from(
    data: &DataDir,
    catalog: &ModelCatalog,
    ids: &[&str],
    uvr_dirs: impl FnOnce() -> Vec<PathBuf>,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    let models = data.models();
    // Validate everything first, so a bad catalog fails before any download starts.
    let mut plan: Vec<(&str, Vec<(&ModelFile, PathBuf)>)> = Vec::new();
    for &id in ids {
        if plan.iter().any(|(seen, _)| *seen == id) {
            continue;
        }
        let spec = catalog
            .models
            .get(id)
            .ok_or_else(|| Error::Catalog(format!("unknown model {id:?}")))?;
        let mut files = Vec::new();
        for file in &spec.files {
            let dest = resolve(&models, &file.path)?;
            if let Some(bad) = file
                .sources()
                .find(|u| !(u.starts_with("https://") || u.starts_with("http://")))
            {
                return Err(Error::Catalog(format!(
                    "model {id:?}: unsupported URL {bad:?}"
                )));
            }
            if !file_installed(&models, file) {
                files.push((file, dest));
            }
        }
        plan.push((id, files));
    }

    let mut uvr_dirs = Some(uvr_dirs);
    let mut uvr: Vec<PathBuf> = Vec::new();
    for (id, files) in plan {
        if files.is_empty() {
            continue;
        }
        if let Some(lookup) = uvr_dirs.take() {
            uvr = lookup();
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        progress(Progress::Step(format!("Downloading model {id}")));
        for (file, dest) in files {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            let expect = Expect {
                sha256: file.sha256.as_deref(),
                size: file.size,
            };
            let name = file.path.rsplit('/').next().unwrap_or(&file.path);
            if uvr::copy_matching(&uvr, name, expect, &dest, id, cancel, progress)? {
                continue;
            }
            fetch_from_any(file, expect, &dest, id, cancel, progress)?;
        }
    }
    Ok(())
}

/// Download `file` from its URL, or from the next mirror when one fails (server error, gone,
/// wrong bytes). Returns the first source's error when none works; cancel stops at once.
fn fetch_from_any(
    file: &ModelFile,
    expect: Expect<'_>,
    dest: &Path,
    id: &str,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    let mut first_err = None;
    for url in file.sources() {
        match download::fetch(url, expect, dest, id, cancel, progress) {
            Ok(()) => return Ok(()),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(err) => {
                progress(Progress::Log(format!("{id}: {url} failed: {err}")));
                first_err.get_or_insert(err);
            }
        }
    }
    Err(first_err.expect("a model file has at least one source"))
}

/// The size cache in the models folder: `{ "<url>": bytes }`.
mod sizes;
use sizes::*;
pub use sizes::{known_sizes, model_sizes};

/// One download source of one model file, and whether it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCheck {
    pub id: String,
    /// The file's path in the models folder.
    pub path: String,
    pub url: String,
    /// The server gave the file's size (HEAD, or a one-byte ranged GET).
    pub ok: bool,
}

/// Ask the server behind every source (URL and mirrors) of every file of `ids` whether it still
/// serves the file, up to 8 at a time. Nothing is downloaded. `on_check` is called on the
/// calling thread as answers arrive (in no particular order); a URL several models share is
/// asked once and reported for each. Cancel is checked between requests.
pub fn check_sources(
    catalog: &ModelCatalog,
    ids: &[&str],
    cancel: &CancelToken,
    on_check: &mut dyn FnMut(SourceCheck),
) -> Result<(), Error> {
    // (id, path, url) for every source, and the distinct URLs to ask.
    let mut sources: Vec<(&str, &str, &str)> = Vec::new();
    let mut urls: Vec<&str> = Vec::new();
    for id in unique(ids) {
        let Some(spec) = catalog.models.get(id) else {
            continue;
        };
        for file in &spec.files {
            for url in file.sources() {
                sources.push((id, &file.path, url));
                if !urls.contains(&url) {
                    urls.push(url);
                }
            }
        }
    }
    let next = AtomicUsize::new(0);
    let (tx, rx) = mpsc::channel::<(usize, bool)>();
    std::thread::scope(|scope| {
        for _ in 0..PROBE_WORKERS.min(urls.len()) {
            let (tx, next, urls) = (tx.clone(), &next, &urls);
            scope.spawn(move || {
                while !cancel.is_cancelled() {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(url) = urls.get(i) else { break };
                    let ok = (url.starts_with("https://") || url.starts_with("http://"))
                        && probe_size(url).is_some();
                    if tx.send((i, ok)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        for (i, ok) in rx {
            let url = urls[i];
            for &(id, path, _) in sources.iter().filter(|(_, _, u)| *u == url) {
                on_check(SourceCheck {
                    id: id.to_owned(),
                    path: path.to_owned(),
                    url: url.to_owned(),
                    ok,
                });
            }
        }
    });
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    Ok(())
}

/// Delete an installed model's files and any unpacked directories declared by the catalog.
/// Files and directories another installed model also uses (shared RoFormer/MDXC `.yaml` configs,
/// the `audio-separator:lists` JSON files) are kept, and parent folders of plain files stay.
/// Left-over `.partial` files of the model are deleted too. Deleting a model that isn't (fully)
/// installed is not an error: whatever of it is there goes. Unknown ids and unsafe catalog paths
/// are [`Error::Catalog`] (checked before anything is deleted); nothing outside `<data>/models`
/// is touched.
pub fn delete_model(data: &DataDir, catalog: &ModelCatalog, id: &str) -> Result<(), Error> {
    let models = data.models();
    let spec = catalog
        .models
        .get(id)
        .ok_or_else(|| Error::Catalog(format!("unknown model {id:?}")))?;
    let targets = spec
        .files
        .iter()
        .map(|f| resolve(&models, &f.path))
        .collect::<Result<Vec<_>, _>>()?;
    let target_dirs = spec
        .unpacked_dirs
        .iter()
        .map(|d| resolve(&models, d))
        .collect::<Result<Vec<_>, _>>()?;

    // Paths of every other installed model; its files and unpacked directories stay.
    let mut keep: Vec<PathBuf> = Vec::new();
    let mut keep_dirs: Vec<PathBuf> = Vec::new();
    for (other, other_spec) in &catalog.models {
        if other == id || !other_spec.files.iter().all(|f| file_installed(&models, f)) {
            continue;
        }
        keep.extend(
            other_spec
                .files
                .iter()
                .filter_map(|f| resolve(&models, &f.path).ok()),
        );
        keep_dirs.extend(
            other_spec
                .unpacked_dirs
                .iter()
                .filter_map(|d| resolve(&models, d).ok()),
        );
    }

    let remove_file = |path: &Path| -> Result<(), Error> {
        match fs::symlink_metadata(path) {
            Ok(meta) if !meta.is_dir() => Ok(fs::remove_file(path)?),
            Ok(_) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    };
    let remove_dir = |path: &Path| -> Result<(), Error> {
        match fs::symlink_metadata(path) {
            // Never follow symlinks: remove_dir_all only on real directories inside models/.
            Ok(meta) if meta.file_type().is_dir() => Ok(fs::remove_dir_all(path)?),
            Ok(meta) if meta.file_type().is_symlink() => Ok(fs::remove_file(path)?),
            Ok(_) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    };
    for path in &targets {
        remove_file(&download::partial_path(path))?;
        if !keep.contains(path) {
            remove_file(path)?;
        }
    }
    for dir in &target_dirs {
        if !keep_dirs.contains(dir) {
            remove_dir(dir)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
