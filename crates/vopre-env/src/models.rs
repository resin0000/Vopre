//! Model downloads. The sidecar describes the models (`models.catalog`, built from
//! audio-separator's own list); this module checks what is in `<data>/models` and downloads
//! the rest. The catalog comes from another process, so its paths are validated before use.
//!
//! A model counts as installed when every one of its files exists and, where the catalog
//! gives a size, has that size. Installed files are not re-hashed (that would read GBs on
//! every start); SHA-256 is checked right after each download.

use std::fs;
use std::path::{Component, Path, PathBuf};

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
            game_sizes: BTreeMap::new(),
            shared: Vec::new(),
            models: files
                .into_iter()
                .map(|(id, files)| (id.to_owned(), ModelSpec { size_mb: 10, files }))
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

    /// A one-thread HTTP server that answers every request with `body`, honouring `Range`.
    /// Returns the base URL and a request counter.
    fn serve(body: Vec<u8>, slow: bool) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                counter.fetch_add(1, Ordering::SeqCst);
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut start = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        start = v.trim().trim_end_matches('-').parse().unwrap_or(0);
                    }
                }
                let part = &body[start.min(body.len())..];
                let status = if start > 0 {
                    "206 Partial Content"
                } else {
                    "200 OK"
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    part.len()
                );
                let _ = stream.write_all(head.as_bytes());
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
}
