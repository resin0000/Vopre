//! Checked downloads and archive extraction.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::{CancelToken, Error, Progress};

/// What a downloaded file must match. `None` skips that check.
#[derive(Debug, Clone, Copy, Default)]
pub struct Expect<'a> {
    /// Hex SHA-256 (either case).
    pub sha256: Option<&'a str>,
    /// Exact size in bytes.
    pub size: Option<u64>,
}

/// `Progress::Download` is sent at most this often (plus once when a file completes), so a
/// GUI can forward every event without flooding its event loop.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

pub(crate) fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            // A stalled connection fails instead of hanging (and ignoring cancel) forever.
            .timeout_per_read(Some(Duration::from_secs(60)))
            .build()
            .into()
    })
}

/// `<dest>.partial`: where a download goes until it is complete and checked.
pub fn partial_path(dest: &Path) -> PathBuf {
    let mut name = OsString::from(dest.as_os_str());
    name.push(".partial");
    PathBuf::from(name)
}

/// Download `url` to `dest` and check it. The bytes go to `<dest>.partial` first and are
/// renamed only once every check passes, so a half-finished file never looks complete.
///
/// - A `.partial` left by an interrupted run is resumed with an HTTP `Range` request when the
///   server supports it; otherwise the download starts over.
/// - Between chunks `cancel` is checked: on cancel the partial file is deleted and
///   [`Error::Cancelled`] is returned.
/// - On a network error the partial file is kept for the next attempt; on a checksum or size
///   mismatch it is deleted.
pub fn fetch(
    url: &str,
    expect: Expect<'_>,
    dest: &Path,
    what: &str,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    let partial = partial_path(dest);
    let result = fetch_inner(url, expect, &partial, what, cancel, progress);
    match &result {
        Ok(()) => fs::rename(&partial, dest)?,
        // Wrong bytes: start over next time. (Cancel already removed it; network and disk
        // errors keep it for resuming.)
        Err(Error::Checksum { .. } | Error::Size { .. }) => {
            let _ = fs::remove_file(&partial);
        }
        Err(_) => {}
    }
    result
}

fn http_error(url: &str, e: impl std::fmt::Display) -> Error {
    Error::Http {
        url: url.to_owned(),
        message: e.to_string(),
    }
}

fn fetch_inner(
    url: &str,
    expect: Expect<'_>,
    partial: &Path,
    what: &str,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let mut have = fs::metadata(partial).map(|m| m.len()).unwrap_or(0);
    if expect.size.is_some_and(|size| have > size) {
        have = 0;
    }

    let mut request = agent().get(url);
    if have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let response = match request.call() {
        // The partial file is already complete (or the server disagrees about its size).
        Err(ureq::Error::StatusCode(416)) if have > 0 => {
            fs::remove_file(partial)?;
            return fetch_inner(url, expect, partial, what, cancel, progress);
        }
        other => other.map_err(|e| http_error(url, e))?,
    };
    let resumed = have > 0 && response.status().as_u16() == 206;
    let length = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());

    let mut hasher = Sha256::new();
    let mut done = 0u64;
    let mut out = if resumed {
        // Hash what is already there, then append.
        let mut existing = File::open(partial)?;
        done = io::copy(&mut existing, &mut HashWriter(&mut hasher))?;
        OpenOptions::new().append(true).open(partial)?
    } else {
        File::create(partial)?
    };
    let total = expect.size.or(length.map(|l| l + done)).unwrap_or(0);

    let mut body = response.into_body().into_reader();
    let mut buf = vec![0u8; 1 << 18];
    let mut last_report: Option<Instant> = None;
    loop {
        if cancel.is_cancelled() {
            drop(out);
            let _ = fs::remove_file(partial);
            return Err(Error::Cancelled);
        }
        let n = body.read(&mut buf).map_err(|e| http_error(url, e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        done += n as u64;
        if last_report.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL) {
            last_report = Some(Instant::now());
            progress(Progress::Download {
                what: what.to_owned(),
                done,
                total,
            });
        }
    }
    out.sync_all()?;
    drop(out);
    progress(Progress::Download {
        what: what.to_owned(),
        done,
        total: total.max(done),
    });

    if let Some(size) = expect.size
        && done != size
    {
        return Err(Error::Size {
            what: what.to_owned(),
            expected: size,
            actual: done,
        });
    }
    if let Some(sha256) = expect.sha256 {
        let actual = hex::encode(hasher.finalize());
        if !actual.eq_ignore_ascii_case(sha256) {
            return Err(Error::Checksum {
                what: what.to_owned(),
                expected: sha256.to_owned(),
                actual,
            });
        }
    }
    Ok(())
}

struct HashWriter<'a>(&'a mut Sha256);

impl Write for HashWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Extract a .zip or .tar.gz into `dir`.
pub fn extract(archive: &Path, dir: &Path) -> Result<(), Error> {
    fs::create_dir_all(dir)?;
    let name = archive.file_name().unwrap_or_default().to_string_lossy();
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(File::open(archive)?).map_err(io::Error::other)?;
        zip.extract(dir).map_err(io::Error::other)?;
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        let gz = flate2::read::GzDecoder::new(File::open(archive)?);
        tar::Archive::new(gz).unpack(dir)?;
    } else {
        return Err(Error::Unsupported(format!("unknown archive type: {name}")));
    }
    Ok(())
}

/// Find a file by name anywhere under `dir`.
pub fn find_file(dir: &Path, file_name: &str) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file(&path, file_name) {
                return Some(found);
            }
        } else if entry.file_name() == file_name {
            return Some(path);
        }
    }
    None
}
