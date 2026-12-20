use super::*;

pub(super) const SIZE_CACHE: &str = ".sizes.json";
/// Requests [`model_sizes`] runs at once.
pub(super) const PROBE_WORKERS: usize = 8;
/// Upper bound for one size request (redirects included), so a stalled server can't hold up
/// cancel for long.
pub(super) const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

pub(super) fn unique<'a>(ids: &[&'a str]) -> Vec<&'a str> {
    let mut out: Vec<&'a str> = Vec::with_capacity(ids.len());
    for &id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

pub(super) fn read_size_cache(path: &Path) -> BTreeMap<String, u64> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Merge `new` into the cache file (re-read now, so a concurrent writer's entries survive)
/// and replace it atomically.
pub(super) fn write_size_cache(path: &Path, new: &BTreeMap<String, u64>) -> Result<(), Error> {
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
pub(super) fn offline_size(
    models: &Path,
    file: &ModelFile,
    cache: &BTreeMap<String, u64>,
) -> Option<u64> {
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
pub(super) fn probe_size(url: &str) -> Option<u64> {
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
    // Each unknown file once: its URL (the cache key) and its mirrors.
    let mut urls: Vec<(&str, &[String])> = Vec::new();
    for id in unique(ids) {
        let Some(spec) = catalog.models.get(id) else {
            continue;
        };
        let mut known = 0u64;
        let mut unknown: Vec<&ModelFile> = Vec::new();
        for file in &spec.files {
            match offline_size(&models, file, &cache) {
                Some(size) => known += size,
                None => unknown.push(file),
            }
        }
        if unknown.is_empty() {
            on_size(id, known);
            continue;
        }
        if unknown
            .iter()
            .flat_map(|f| f.sources())
            .any(|u| !(u.starts_with("https://") || u.starts_with("http://")))
        {
            continue;
        }
        for file in &unknown {
            if !urls.iter().any(|(u, _)| *u == file.url) {
                urls.push((&file.url, &file.mirrors));
            }
        }
        pending.push((id, known, unknown.iter().map(|f| f.url.as_str()).collect()));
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
                    let Some((url, mirrors)) = urls.get(i) else {
                        break;
                    };
                    let size =
                        probe_size(url).or_else(|| mirrors.iter().find_map(|m| probe_size(m)));
                    if tx.send((i, size)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        for (i, size) in rx {
            let Some(size) = size else { continue };
            found.insert(urls[i].0.to_owned(), size);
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
