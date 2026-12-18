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
use crate::{CancelToken, DataDir, Error, Progress};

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
pub fn download_models(
    data: &DataDir,
    catalog: &ModelCatalog,
    ids: &[&str],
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
            if !(file.url.starts_with("https://") || file.url.starts_with("http://")) {
                return Err(Error::Catalog(format!(
                    "model {id:?}: unsupported URL {:?}",
                    file.url
                )));
            }
            if !file_installed(&models, file) {
                files.push((file, dest));
            }
        }
        plan.push((id, files));
    }

    for (id, files) in plan {
        if files.is_empty() {
            continue;
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        progress(Progress::Step(format!("Downloading model {id}")));
        for (file, dest) in files {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            download::fetch(
                &file.url,
                Expect {
                    sha256: file.sha256.as_deref(),
                    size: file.size,
                },
                &dest,
                id,
                cancel,
                progress,
            )?;
        }
    }
    Ok(())
}

/// The size cache in the models folder: `{ "<url>": bytes }`.
const SIZE_CACHE: &str = ".sizes.json";
/// Requests [`model_sizes`] runs at once.
const PROBE_WORKERS: usize = 8;
/// Upper bound for one size request (redirects included), so a stalled server can't hold up
/// cancel for long.
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

fn unique<'a>(ids: &[&'a str]) -> Vec<&'a str> {
    let mut out: Vec<&'a str> = Vec::with_capacity(ids.len());
    for &id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn read_size_cache(path: &Path) -> BTreeMap<String, u64> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Merge `new` into the cache file (re-read now, so a concurrent writer's entries survive)
/// and replace it atomically.
fn write_size_cache(path: &Path, new: &BTreeMap<String, u64>) -> Result<(), Error> {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    if new.is_empty() {
        return Ok(());
    }
    let mut all = read_size_cache(path);
    all.extend(new.iter().map(|(url, size)| (url.clone(), *size)));
    let json = serde_json::to_vec_pretty(&all).map_err(io::Error::other)?;
    let tmp = path.with_file_name(format!(
        "{SIZE_CACHE}.{}-{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// A file's size without the network: the catalog's, the installed file's, or the cached one.
fn offline_size(models: &Path, file: &ModelFile, cache: &BTreeMap<String, u64>) -> Option<u64> {
    file.size
        .or_else(|| {
            let meta = fs::metadata(resolve(models, &file.path).ok()?).ok()?;
            meta.is_file().then_some(meta.len())
        })
        .or_else(|| cache.get(&file.url).copied())
}

/// Download size in bytes of each model in `ids`, as far as it is known without the network:
/// file sizes from the catalog, from installed files on disk, and from the size cache
/// (`<data>/models/.sizes.json`, written by [`model_sizes`]). A model is left out unless the
/// size of every one of its files is known; unknown ids are left out too. Never fails: an
/// unreadable cache counts as empty. Cost: one small file read plus one `stat` per file.
pub fn known_sizes(data: &DataDir, catalog: &ModelCatalog, ids: &[&str]) -> BTreeMap<String, u64> {
    let models = data.models();
    let cache = read_size_cache(&models.join(SIZE_CACHE));
    unique(ids)
        .into_iter()
        .filter_map(|id| {
            let spec = catalog.models.get(id)?;
            let total = spec
                .files
                .iter()
                .map(|f| offline_size(&models, f, &cache))
                .sum::<Option<u64>>()?;
            Some((id.to_owned(), total))
        })
        .collect()
}

/// Ask the server how big `url` is: HEAD (redirects followed), else a one-byte ranged GET.
fn probe_size(url: &str) -> Option<u64> {
    let length = |resp: &ureq::http::Response<ureq::Body>, name: &str| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    if let Ok(resp) = download::agent()
        .head(url)
        // The file's own size, not a compressed transfer size (raw.githubusercontent gzips JSON).
        .header("Accept-Encoding", "identity")
        .config()
        .timeout_global(Some(PROBE_TIMEOUT))
        .build()
        .call()
        && let Some(size) = length(&resp, "content-length")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&n| n > 0)
    {
        return Some(size);
    }
    // HEAD refused or without a length. The body is never read: dropping the response closes
    // the connection, so a server that ignores Range costs only what is already buffered.
    let resp = download::agent()
        .get(url)
        .header("Range", "bytes=0-0")
        .header("Accept-Encoding", "identity")
        .config()
        .timeout_global(Some(PROBE_TIMEOUT))
        .build()
        .call()
        .ok()?;
    let size = match resp.status().as_u16() {
        // "bytes 0-0/12345"
        206 => length(&resp, "content-range")?
            .rsplit_once('/')?
            .1
            .trim()
            .parse::<u64>()
            .ok()?,
        200 => length(&resp, "content-length")?
            .trim()
            .parse::<u64>()
            .ok()?,
        _ => return None,
    };
    (size > 0).then_some(size)
}

/// Find the download size of every model in `ids` that [`known_sizes`] can't answer, by
/// asking the servers (HTTP HEAD, following redirects; up to 8 requests at a time; servers
/// that refuse HEAD or give no length get a one-byte `Range` GET), and remember the answers
/// in `<data>/models/.sizes.json` keyed by URL (merged with what is there, replaced
/// atomically; also when cancelled).
///
/// `on_size(id, bytes)` is called on the calling thread once per model as soon as all its
/// file sizes are known (first the ones that were already known, then the others as answers
/// arrive). Unknown ids and models whose size can't be found (server error, no length, not an
/// http(s) URL) are skipped without an error. Cancel is checked between requests (a request
/// in flight finishes first, at most ~20 s); then [`Error::Cancelled`] is returned. Other
/// errors only for problems with the data folder.
pub fn model_sizes(
    data: &DataDir,
    catalog: &ModelCatalog,
    ids: &[&str],
    cancel: &CancelToken,
    on_size: &mut dyn FnMut(&str, u64),
) -> Result<(), Error> {
    let models = data.models();
    let cache_path = models.join(SIZE_CACHE);
    let cache = read_size_cache(&cache_path);

    // Models still waiting for sizes: (id, bytes known so far, URLs still unknown).
    let mut pending: Vec<(&str, u64, Vec<&str>)> = Vec::new();
    let mut urls: Vec<&str> = Vec::new();
    for id in unique(ids) {
        let Some(spec) = catalog.models.get(id) else {
            continue;
        };
        let mut known = 0u64;
        let mut unknown: Vec<&str> = Vec::new();
        for file in &spec.files {
            match offline_size(&models, file, &cache) {
                Some(size) => known += size,
                None => unknown.push(&file.url),
            }
        }
        if unknown.is_empty() {
            on_size(id, known);
            continue;
        }
        if unknown
            .iter()
            .any(|u| !(u.starts_with("https://") || u.starts_with("http://")))
        {
            continue;
        }
        for &url in &unknown {
            if !urls.contains(&url) {
                urls.push(url);
            }
        }
        pending.push((id, known, unknown));
    }
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }

    let mut found: BTreeMap<String, u64> = BTreeMap::new();
    let next = AtomicUsize::new(0);
    let (tx, rx) = mpsc::channel::<(usize, Option<u64>)>();
    std::thread::scope(|scope| {
        for _ in 0..PROBE_WORKERS.min(urls.len()) {
            let (tx, next, urls) = (tx.clone(), &next, &urls);
            scope.spawn(move || {
                while !cancel.is_cancelled() {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(url) = urls.get(i) else { break };
                    if tx.send((i, probe_size(url))).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        for (i, size) in rx {
            let Some(size) = size else { continue };
            found.insert(urls[i].to_owned(), size);
            pending.retain(|(id, known, unknown)| {
                let rest: Option<u64> = unknown.iter().map(|u| found.get(*u).copied()).sum();
                match rest {
                    Some(rest) => {
                        on_size(id, known + rest);
                        false
                    }
                    None => true,
                }
            });
        }
    });

    let saved = write_size_cache(&cache_path, &found);
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    saved
}

/// Delete an installed model's files. Files another installed model also uses (shared
/// RoFormer/MDXC `.yaml` configs, the `audio-separator:lists` JSON files) are kept, and so
/// is the model folder (folders are never removed). Left-over `.partial` files of the model
/// are deleted too. Deleting a model that isn't (fully) installed is not an error: whatever
/// of it is there goes. Unknown ids and unsafe catalog paths are [`Error::Catalog`] (checked
/// before anything is deleted); nothing outside `<data>/models` is touched.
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

    // Paths of every other installed model; its files stay.
    let mut keep: Vec<PathBuf> = Vec::new();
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
    }

    let remove = |path: &Path| -> Result<(), Error> {
        match fs::symlink_metadata(path) {
            Ok(meta) if !meta.is_dir() => Ok(fs::remove_file(path)?),
            Ok(_) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    };
    for path in &targets {
        remove(&download::partial_path(path))?;
        if !keep.contains(path) {
            remove(path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use sha2::{Digest, Sha256};
    use vopre_protocol::ModelSpec;

    use super::*;

    fn catalog(files: Vec<(&str, Vec<ModelFile>)>) -> ModelCatalog {
        ModelCatalog {
            sep_modes: BTreeMap::new(),
            dereverb_modes: BTreeMap::new(),
            game_sizes: BTreeMap::new(),
            shared: Vec::new(),
            separators: BTreeMap::new(),
            models: files
                .into_iter()
                .map(|(id, files)| {
                    (
                        id.to_owned(),
                        ModelSpec {
                            name: None,
                            size_mb: 10,
                            files,
                        },
                    )
                })
                .collect(),
        }
    }

    fn file(url: &str, path: &str, size: Option<u64>, sha256: Option<String>) -> ModelFile {
        ModelFile {
            url: url.into(),
            path: path.into(),
            size,
            sha256,
        }
    }

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    #[test]
    fn rejects_unsafe_paths() {
        let root = Path::new("models");
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../../x",
            "a//b",
            "./a",
            "a/.",
            "C:/x",
            "C:x",
            "a\\b",
            "\\\\server\\share",
            "a/",
        ] {
            assert!(resolve(root, bad).is_err(), "{bad:?} accepted");
        }
        assert_eq!(
            resolve(root, "game/small/model.pt").unwrap(),
            root.join("game").join("small").join("model.pt")
        );
        assert_eq!(resolve(root, "a..b.onnx").unwrap(), root.join("a..b.onnx"));
    }

    #[test]
    fn missing_models_checks_files_and_sizes() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        fs::write(data.models().join("a.onnx"), b"1234").unwrap();
        fs::create_dir_all(data.models().join("b")).unwrap();
        fs::write(data.models().join("b/one.pt"), b"xx").unwrap();
        let cat = catalog(vec![
            ("a", vec![file("https://x/a", "a.onnx", Some(4), None)]),
            (
                "a-wrong-size",
                vec![file("https://x/a", "a.onnx", Some(5), None)],
            ),
            (
                "b",
                vec![
                    file("https://x/1", "b/one.pt", None, None),
                    file("https://x/2", "b/two.pt", None, None),
                ],
            ),
            ("evil", vec![file("https://x/e", "../a.onnx", None, None)]),
        ]);
        let ids = ["a", "a-wrong-size", "b", "evil", "unknown", "a", "b"];
        assert_eq!(
            missing_models(&data, &cat, &ids),
            ["a-wrong-size", "b", "evil", "unknown"]
        );
        assert_eq!(download_size_mb(&cat, &["a", "b", "b", "unknown"]), 20);
    }

    #[derive(Default)]
    struct ServeOpts {
        /// Send the body in 1 KB chunks with a pause between them.
        slow: bool,
        /// Answer HEAD with 405 (like some CDNs).
        refuse_head: bool,
    }

    /// A one-thread HTTP server that answers every request with `body`, honouring `Range`
    /// (`bytes=a-` and `bytes=a-b`) and HEAD. Paths containing `missing` get a 404.
    /// Returns the base URL and a request counter.
    fn serve(body: Vec<u8>, slow: bool) -> (String, Arc<AtomicUsize>) {
        serve_with(
            body,
            ServeOpts {
                slow,
                ..ServeOpts::default()
            },
        )
    }

    fn serve_with(body: Vec<u8>, opts: ServeOpts) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                counter.fetch_add(1, Ordering::SeqCst);
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                let _ = reader.read_line(&mut request);
                let head_only = request.starts_with("HEAD ");
                let missing = request.contains("missing");
                let mut range: Option<(usize, Option<usize>)> = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        let (a, b) = v.trim().split_once('-').unwrap_or((v.trim(), ""));
                        range = Some((a.parse().unwrap_or(0), b.parse().ok()));
                    }
                }
                let reply = |stream: &mut std::net::TcpStream, status: &str| {
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(head.as_bytes());
                };
                if missing {
                    reply(&mut stream, "404 Not Found");
                    continue;
                }
                if head_only && opts.refuse_head {
                    reply(&mut stream, "405 Method Not Allowed");
                    continue;
                }
                let (status, part, extra) = match range {
                    Some((start, end)) => {
                        let start = start.min(body.len());
                        let end = end.map_or(body.len(), |e| (e + 1).min(body.len()));
                        (
                            "206 Partial Content",
                            &body[start..end.max(start)],
                            format!(
                                "Content-Range: bytes {start}-{}/{}\r\n",
                                end.max(start + 1) - 1,
                                body.len()
                            ),
                        )
                    }
                    None => ("200 OK", &body[..], String::new()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                    part.len()
                );
                let _ = stream.write_all(head.as_bytes());
                if head_only {
                    continue;
                }
                let slow = opts.slow;
                for chunk in part.chunks(if slow { 1024 } else { part.len().max(1) }) {
                    if stream.write_all(chunk).is_err() {
                        break;
                    }
                    if slow {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
            }
        });
        (url, count)
    }

    #[test]
    fn downloads_verifies_and_skips_installed() {
        let body: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let (url, requests) = serve(body.clone(), false);
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let cat = catalog(vec![(
            "m",
            vec![file(
                &format!("{url}/m.bin"),
                "sub/m.bin",
                Some(100_000),
                Some(sha(&body)),
            )],
        )]);
        let mut events = Vec::new();
        download_models(&data, &cat, &["m"], &CancelToken::new(), &mut |p| {
            events.push(p)
        })
        .unwrap();
        assert_eq!(fs::read(data.models().join("sub/m.bin")).unwrap(), body);
        assert!(matches!(&events[0], Progress::Step(s) if s.contains('m')));
        assert!(matches!(
            events.last(),
            Some(Progress::Download {
                done: 100_000,
                total: 100_000,
                ..
            })
        ));
        assert!(missing_models(&data, &cat, &["m"]).is_empty());

        // Installed: no request at all.
        let before = requests.load(Ordering::SeqCst);
        download_models(&data, &cat, &["m"], &CancelToken::new(), &mut |_| {}).unwrap();
        assert_eq!(requests.load(Ordering::SeqCst), before);
    }

    #[test]
    fn resumes_a_partial_file() {
        let body: Vec<u8> = (0..50_000u32).map(|i| (i % 7) as u8).collect();
        let (url, _) = serve(body.clone(), false);
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let dest = data.models().join("r.bin");
        fs::write(download::partial_path(&dest), &body[..20_000]).unwrap();
        let cat = catalog(vec![(
            "r",
            vec![file(
                &format!("{url}/r.bin"),
                "r.bin",
                Some(50_000),
                Some(sha(&body)),
            )],
        )]);
        download_models(&data, &cat, &["r"], &CancelToken::new(), &mut |_| {}).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body);
        assert!(!download::partial_path(&dest).exists());
    }

    #[test]
    fn checksum_and_size_mismatches_fail_and_leave_nothing() {
        let body = vec![42u8; 10_000];
        let (url, _) = serve(body.clone(), false);
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let dest = data.models().join("c.bin");

        let wrong_sha = catalog(vec![(
            "c",
            vec![file(
                &format!("{url}/c"),
                "c.bin",
                None,
                Some(sha(b"other")),
            )],
        )]);
        let err = download_models(&data, &wrong_sha, &["c"], &CancelToken::new(), &mut |_| {});
        assert!(matches!(err, Err(Error::Checksum { .. })), "{err:?}");

        let wrong_size = catalog(vec![(
            "c",
            vec![file(&format!("{url}/c"), "c.bin", Some(9_999), None)],
        )]);
        let err = download_models(&data, &wrong_size, &["c"], &CancelToken::new(), &mut |_| {});
        assert!(matches!(err, Err(Error::Size { .. })), "{err:?}");

        assert!(!dest.exists());
        assert!(!download::partial_path(&dest).exists());
    }

    #[test]
    fn bad_catalog_fails_before_downloading() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let cat = catalog(vec![
            (
                "ok",
                vec![file("http://127.0.0.1:9/never", "ok.bin", None, None)],
            ),
            (
                "evil",
                vec![file("https://x/e", "../../escape", None, None)],
            ),
        ]);
        let err = download_models(
            &data,
            &cat,
            &["ok", "evil"],
            &CancelToken::new(),
            &mut |_| {},
        );
        assert!(matches!(err, Err(Error::Catalog(_))), "{err:?}");
        let err = download_models(&data, &cat, &["nope"], &CancelToken::new(), &mut |_| {});
        assert!(matches!(err, Err(Error::Catalog(_))), "{err:?}");
    }

    #[test]
    fn cancel_stops_and_deletes_the_partial_file() {
        let body = vec![1u8; 2_000_000];
        let (url, _) = serve(body, true);
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let dest = data.models().join("big.bin");
        let cat = catalog(vec![(
            "big",
            vec![file(
                &format!("{url}/big"),
                "big.bin",
                Some(2_000_000),
                None,
            )],
        )]);
        let cancel = CancelToken::new();
        let trigger = cancel.clone();
        let err = download_models(&data, &cat, &["big"], &cancel, &mut |p| {
            if matches!(p, Progress::Download { done, .. } if done > 0) {
                trigger.cancel();
            }
        });
        assert!(matches!(err, Err(Error::Cancelled)), "{err:?}");
        assert!(!dest.exists());
        assert!(!download::partial_path(&dest).exists());

        // Already cancelled: nothing starts.
        let err = download_models(&data, &cat, &["big"], &cancel, &mut |_| {});
        assert!(matches!(err, Err(Error::Cancelled)), "{err:?}");
    }

    fn sizes_of(data: &DataDir, cat: &ModelCatalog, ids: &[&str]) -> Vec<(String, u64)> {
        let mut seen = Vec::new();
        model_sizes(data, cat, ids, &CancelToken::new(), &mut |id, n| {
            seen.push((id.to_owned(), n))
        })
        .unwrap();
        seen.sort();
        seen
    }

    #[test]
    fn known_sizes_come_from_catalog_disk_and_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        fs::write(data.models().join("disk.onnx"), b"123456").unwrap();
        fs::write(
            data.models().join(SIZE_CACHE),
            r#"{"https://x/cached": 1000}"#,
        )
        .unwrap();
        let cat = catalog(vec![
            ("cat", vec![file("https://x/c", "c.onnx", Some(42), None)]),
            ("disk", vec![file("https://x/d", "disk.onnx", None, None)]),
            (
                "cached",
                vec![file("https://x/cached", "e.onnx", None, None)],
            ),
            (
                "mixed",
                vec![
                    file("https://x/c", "c.onnx", Some(42), None),
                    file("https://x/d", "disk.onnx", None, None),
                    file("https://x/cached", "e.onnx", None, None),
                ],
            ),
            (
                "partly",
                vec![
                    file("https://x/c", "c.onnx", Some(42), None),
                    file("https://x/u", "u.onnx", None, None),
                ],
            ),
        ]);
        let sizes = known_sizes(
            &data,
            &cat,
            &["cat", "disk", "cached", "mixed", "partly", "unknown", "cat"],
        );
        let expected: BTreeMap<String, u64> =
            [("cat", 42), ("disk", 6), ("cached", 1000), ("mixed", 1048)]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect();
        assert_eq!(sizes, expected);

        // A broken cache counts as empty.
        fs::write(data.models().join(SIZE_CACHE), b"not json").unwrap();
        let sizes = known_sizes(&data, &cat, &["cached", "cat"]);
        assert_eq!(sizes.keys().collect::<Vec<_>>(), ["cat"]);
    }

    #[test]
    fn probes_sizes_and_caches_them() {
        let (url, requests) = serve(vec![7u8; 5_000], false);
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        fs::write(
            data.models().join(SIZE_CACHE),
            r#"{"https://other/kept": 9}"#,
        )
        .unwrap();
        let cat = catalog(vec![
            ("known", vec![file("https://x/k", "k.onnx", Some(3), None)]),
            (
                "one",
                vec![file(&format!("{url}/one"), "one.onnx", None, None)],
            ),
            (
                "two",
                vec![
                    file(&format!("{url}/one"), "one.onnx", None, None),
                    file(&format!("{url}/two.yaml"), "two.yaml", None, None),
                    file("https://x/k", "k.onnx", Some(3), None),
                ],
            ),
        ]);
        let seen = sizes_of(&data, &cat, &["known", "one", "two", "one"]);
        assert_eq!(
            seen,
            [
                ("known".to_owned(), 3),
                ("one".to_owned(), 5_000),
                ("two".to_owned(), 10_003)
            ]
        );
        // One HEAD per distinct URL.
        assert_eq!(requests.load(Ordering::SeqCst), 2);

        let cache = read_size_cache(&data.models().join(SIZE_CACHE));
        assert_eq!(cache.get("https://other/kept"), Some(&9));
        assert_eq!(cache.get(&format!("{url}/one")), Some(&5_000));
        assert_eq!(cache.get(&format!("{url}/two.yaml")), Some(&5_000));
        assert!(
            fs::read_dir(data.models()).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
        );

        // Now known offline, and asking again makes no request.
        assert_eq!(known_sizes(&data, &cat, &["two"]).get("two"), Some(&10_003));
        let seen = sizes_of(&data, &cat, &["two"]);
        assert_eq!(seen, [("two".to_owned(), 10_003)]);
        assert_eq!(requests.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn falls_back_to_a_range_request_when_head_is_refused() {
        let (url, requests) = serve_with(
            vec![1u8; 12_345],
            ServeOpts {
                refuse_head: true,
                ..ServeOpts::default()
            },
        );
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let cat = catalog(vec![(
            "m",
            vec![file(&format!("{url}/m"), "m.onnx", None, None)],
        )]);
        assert_eq!(sizes_of(&data, &cat, &["m"]), [("m".to_owned(), 12_345)]);
        assert_eq!(requests.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn models_without_a_size_are_skipped() {
        let (url, _) = serve(vec![1u8; 100], false);
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let cat = catalog(vec![
            (
                "ok",
                vec![file(&format!("{url}/ok"), "ok.onnx", None, None)],
            ),
            (
                "gone",
                vec![
                    file(&format!("{url}/ok"), "ok.onnx", None, None),
                    file(&format!("{url}/missing"), "gone.onnx", None, None),
                ],
            ),
            ("ftp", vec![file("ftp://x/f", "f.onnx", None, None)]),
            (
                "down",
                vec![file("http://127.0.0.1:9/never", "d.onnx", None, None)],
            ),
        ]);
        let seen = sizes_of(&data, &cat, &["ok", "gone", "ftp", "down", "unknown"]);
        assert_eq!(seen, [("ok".to_owned(), 100)]);
        let cache = read_size_cache(&data.models().join(SIZE_CACHE));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn size_probing_stops_on_cancel() {
        let (url, requests) = serve(vec![1u8; 100], false);
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let names: Vec<String> = (0..40).map(|i| format!("m{i}")).collect();
        let cat = catalog(
            names
                .iter()
                .map(|n| {
                    (
                        n.as_str(),
                        vec![file(
                            &format!("{url}/{n}"),
                            &format!("{n}.onnx"),
                            None,
                            None,
                        )],
                    )
                })
                .collect(),
        );
        let ids: Vec<&str> = names.iter().map(String::as_str).collect();

        let cancel = CancelToken::new();
        cancel.cancel();
        let err = model_sizes(&data, &cat, &ids, &cancel, &mut |_, _| {});
        assert!(matches!(err, Err(Error::Cancelled)), "{err:?}");
        assert_eq!(requests.load(Ordering::SeqCst), 0);

        let cancel = CancelToken::new();
        let trigger = cancel.clone();
        let mut calls = 0;
        let err = model_sizes(&data, &cat, &ids, &cancel, &mut |_, _| {
            calls += 1;
            trigger.cancel();
        });
        assert!(matches!(err, Err(Error::Cancelled)), "{err:?}");
        assert!(calls >= 1);
        assert!(requests.load(Ordering::SeqCst) < 40);
        // What was found before the cancel is kept.
        assert!(!read_size_cache(&data.models().join(SIZE_CACHE)).is_empty());
    }

    /// Real servers (GitHub release redirects, raw.githubusercontent, JKU):
    /// `cargo test -p vopre-env real_servers -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the network"]
    fn probes_real_servers() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let urls = [
            "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR_MDXNET_KARA_2.onnx",
            "https://github.com/nomadkaraoke/python-audio-separator/releases/download/model-configs/UVR_MDXNET_KARA_2.onnx",
            "https://github.com/nomadkaraoke/python-audio-separator/releases/download/model-configs/model_bs_roformer_ep_317_sdr_12.9755.ckpt",
            "https://github.com/nomadkaraoke/python-audio-separator/releases/download/model-configs/model_bs_roformer_ep_317_sdr_12.9755.yaml",
            "https://raw.githubusercontent.com/TRvlvr/application_data/main/filelists/download_checks.json",
            "https://github.com/openvpi/GAME/releases/download/v1.0.3/GAME-1.0.3-small-onnx.zip",
            "https://cloud.cp.jku.at/public.php/dav/files/7ik4RrBKTS273gp/final0.ckpt",
        ];
        let names: Vec<String> = (0..urls.len()).map(|i| format!("m{i}")).collect();
        let cat = catalog(
            names
                .iter()
                .zip(urls)
                .map(|(n, u)| (n.as_str(), vec![file(u, &format!("{n}.bin"), None, None)]))
                .collect(),
        );
        let ids: Vec<&str> = names.iter().map(String::as_str).collect();
        let started = std::time::Instant::now();
        let seen = sizes_of(&data, &cat, &ids);
        eprintln!("{:?}", started.elapsed());
        for (id, size) in &seen {
            let i: usize = id[1..].parse().unwrap();
            eprintln!("{size:>12}  {}", urls[i]);
        }
        assert!(seen.len() >= 4, "{seen:?}");
    }

    /// Probe every model of a real `models.catalog` result saved as JSON, into an empty
    /// folder: `$env:VOPRE_TEST_CATALOG = "catalog.json"; cargo test -p vopre-env
    /// real_catalog -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the network and VOPRE_TEST_CATALOG"]
    fn probes_a_real_catalog() {
        let Some(path) = std::env::var_os("VOPRE_TEST_CATALOG") else {
            eprintln!("VOPRE_TEST_CATALOG not set; skipping");
            return;
        };
        let cat: ModelCatalog = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let ids: Vec<&str> = cat.models.keys().map(String::as_str).collect();
        let offline = known_sizes(&data, &cat, &ids).len();
        let started = std::time::Instant::now();
        let seen = sizes_of(&data, &cat, &ids);
        let first = started.elapsed();
        let total: u64 = seen.iter().map(|(_, n)| n).sum();
        eprintln!(
            "{} models, {offline} known offline, {} after probing in {first:?}, {:.1} GB in all",
            ids.len(),
            seen.len(),
            total as f64 / 1e9
        );
        for id in ids.iter().filter(|id| !seen.iter().any(|(s, _)| s == *id)) {
            eprintln!(
                "no size: {id} {:?}",
                cat.models[*id]
                    .files
                    .iter()
                    .map(|f| &f.url)
                    .collect::<Vec<_>>()
            );
        }
        let started = std::time::Instant::now();
        let cached = known_sizes(&data, &cat, &ids);
        eprintln!(
            "known_sizes from cache: {} in {:?}",
            cached.len(),
            started.elapsed()
        );
        assert_eq!(cached.len(), seen.len());
    }

    #[test]
    fn delete_keeps_shared_files_and_removes_partials() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let m = data.models();
        fs::create_dir_all(m.join("sub")).unwrap();
        for name in ["sub/a.ckpt", "sub/b.ckpt", "shared.yaml", "lists.json"] {
            fs::write(m.join(name), b"x").unwrap();
        }
        fs::write(m.join("sub/a.ckpt.partial"), b"half").unwrap();
        fs::write(m.join("orphan.yaml.partial"), b"half").unwrap();
        let cat = catalog(vec![
            (
                "a",
                vec![
                    file("https://x/a", "sub/a.ckpt", None, None),
                    file("https://x/s", "shared.yaml", None, None),
                    file("https://x/l", "lists.json", None, None),
                    file("https://x/o", "orphan.yaml", None, None),
                ],
            ),
            (
                "b",
                vec![
                    file("https://x/b", "sub/b.ckpt", None, None),
                    file("https://x/s", "shared.yaml", None, None),
                ],
            ),
            (
                "audio-separator:lists",
                vec![file("https://x/l", "lists.json", None, None)],
            ),
            (
                "not-installed",
                vec![
                    file("https://x/n", "n.onnx", None, None),
                    file("https://x/s", "shared.yaml", None, None),
                ],
            ),
        ]);

        delete_model(&data, &cat, "a").unwrap();
        assert!(!m.join("sub/a.ckpt").exists());
        assert!(!m.join("sub/a.ckpt.partial").exists());
        assert!(!m.join("orphan.yaml.partial").exists());
        assert!(m.join("shared.yaml").exists(), "b still uses it");
        assert!(
            m.join("lists.json").exists(),
            "the lists model is installed"
        );
        assert!(m.join("sub/b.ckpt").exists());

        delete_model(&data, &cat, "b").unwrap();
        assert!(!m.join("sub/b.ckpt").exists());
        assert!(
            !m.join("shared.yaml").exists(),
            "only a not-installed model uses it"
        );
        assert!(m.join("sub").is_dir(), "folders stay");
        assert!(m.join("lists.json").exists());

        // Not installed (any more): fine.
        delete_model(&data, &cat, "a").unwrap();
        delete_model(&data, &cat, "not-installed").unwrap();

        let err = delete_model(&data, &cat, "nope");
        assert!(matches!(err, Err(Error::Catalog(_))), "{err:?}");
    }

    #[test]
    fn delete_never_leaves_the_models_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let outside = data.root().join("keep.txt");
        fs::write(&outside, b"x").unwrap();
        fs::write(data.models().join("a.onnx"), b"x").unwrap();
        let cat = catalog(vec![(
            "evil",
            vec![
                file("https://x/a", "a.onnx", None, None),
                file("https://x/e", "../keep.txt", None, None),
            ],
        )]);
        let err = delete_model(&data, &cat, "evil");
        assert!(matches!(err, Err(Error::Catalog(_))), "{err:?}");
        assert!(outside.exists());
        assert!(data.models().join("a.onnx").exists(), "nothing deleted");
    }
}
