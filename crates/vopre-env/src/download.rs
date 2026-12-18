//! Pinned, checksummed downloads and archive extraction.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{Error, Progress};

/// Download `url` to `dest`, checking its SHA-256. Writes to `dest.partial` first, so a
/// half-finished download never looks complete.
pub fn fetch_verified(
    url: &str,
    sha256: &str,
    dest: &Path,
    what: &str,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    let partial = dest.with_extension("partial");
    let response = ureq::get(url).call().map_err(|e| Error::Http {
        url: url.to_owned(),
        message: e.to_string(),
    })?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let mut body = response.into_body().into_reader();
    let mut out = File::create(&partial)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 18];
    let mut done = 0u64;
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        done += n as u64;
        progress(Progress::Download {
            what: what.to_owned(),
            done,
            total,
        });
    }
    out.sync_all()?;
    drop(out);

    let actual = hex::encode(hasher.finalize());
    if !actual.eq_ignore_ascii_case(sha256) {
        let _ = fs::remove_file(&partial);
        return Err(Error::Checksum {
            what: what.to_owned(),
            expected: sha256.to_owned(),
            actual,
        });
    }
    fs::rename(&partial, dest)?;
    Ok(())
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
