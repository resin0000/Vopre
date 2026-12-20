//! Reuse models that Ultimate Vocal Remover (UVR) has already downloaded, instead of
//! downloading the same file again.
//!
//! UVR's folders are only read. A file is copied only when the catalog gives its SHA-256 and the
//! copy hashes to exactly that value (and has the catalog's size, when it gives one); anything
//! else is left to the normal download.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::download::Expect;
use crate::{CancelToken, Error, Progress};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// UVR's `models` folders on this computer: the default install location plus any install
/// location recorded in the Windows uninstall list. Empty on other systems.
pub(crate) fn model_dirs() -> Vec<PathBuf> {
    let mut homes: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            homes.push(
                Path::new(&local)
                    .join("Programs")
                    .join("Ultimate Vocal Remover"),
            );
        }
        homes.extend(registry_install_locations());
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    for home in homes {
        let models = home.join("models");
        if models.is_dir() && !dirs.contains(&models) {
            dirs.push(models);
        }
    }
    dirs
}

#[cfg(windows)]
fn registry_install_locations() -> Vec<PathBuf> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

    const UNINSTALL: [&str; 2] = [
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    let mut out = Vec::new();
    for root in [CURRENT_USER, LOCAL_MACHINE] {
        for path in UNINSTALL {
            let Ok(parent) = root.open(path) else {
                continue;
            };
            let Ok(names) = parent.keys() else { continue };
            for name in names {
                let Ok(app) = parent.open(&name) else {
                    continue;
                };
                let is_uvr = app
                    .get_string("DisplayName")
                    .is_ok_and(|n| n.starts_with("Ultimate Vocal Remover"));
                if let (true, Ok(location)) = (is_uvr, app.get_string("InstallLocation")) {
                    out.push(PathBuf::from(location));
                }
            }
        }
    }
    out
}

/// Every file called `file_name` anywhere under `dir`.
fn find_all(dir: &Path, file_name: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_all(&path, file_name, out);
        } else if entry.file_name() == file_name {
            out.push(path);
        }
    }
}

/// Copy `file_name` from one of `uvr_dirs` to `dest` if a copy there matches `expect`. Returns
/// `Ok(true)` when `dest` now holds the file, `Ok(false)` when it should be downloaded instead.
/// Read errors and mismatches just mean `false`; only cancel is an error.
pub(crate) fn copy_matching(
    uvr_dirs: &[PathBuf],
    file_name: &str,
    expect: Expect<'_>,
    dest: &Path,
    what: &str,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<bool, Error> {
    let Some(sha256) = expect.sha256 else {
        return Ok(false);
    };
    let mut candidates = Vec::new();
    for dir in uvr_dirs {
        find_all(dir, file_name, &mut candidates);
    }
    let mut partial = OsString::from(dest.as_os_str());
    partial.push(".uvr.partial");
    let partial = PathBuf::from(partial);
    for source in candidates {
        let Ok(meta) = fs::metadata(&source) else {
            continue;
        };
        if expect.size.is_some_and(|size| size != meta.len()) {
            continue;
        }
        let copied = copy_hashing(&source, &partial, meta.len(), what, cancel, progress);
        match copied {
            Ok(actual) if actual.eq_ignore_ascii_case(sha256) => {
                fs::rename(&partial, dest)?;
                log::info!("reused {} from {}", file_name, source.display());
                return Ok(true);
            }
            Err(Error::Cancelled) => {
                let _ = fs::remove_file(&partial);
                return Err(Error::Cancelled);
            }
            _ => {
                let _ = fs::remove_file(&partial);
            }
        }
    }
    Ok(false)
}

/// Copy `source` to `target` and return the hex SHA-256 of what was copied.
fn copy_hashing(
    source: &Path,
    target: &Path,
    total: u64,
    what: &str,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<String, Error> {
    let mut input = File::open(source)?;
    let mut output = File::create(target)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    let mut last = Instant::now();
    loop {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        output.write_all(&buf[..n])?;
        done += n as u64;
        if last.elapsed() >= PROGRESS_INTERVAL {
            last = Instant::now();
            progress(Progress::Download {
                what: what.to_owned(),
                done,
                total,
            });
        }
    }
    output.sync_all()?;
    progress(Progress::Download {
        what: what.to_owned(),
        done,
        total,
    });
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    fn run(content: &[u8], expect_bytes: &[u8], size: Option<u64>) -> (bool, Vec<String>) {
        let uvr = tempfile::tempdir().unwrap();
        let ours = tempfile::tempdir().unwrap();
        fs::create_dir_all(uvr.path().join("MDX_Net_Models")).unwrap();
        fs::write(uvr.path().join("MDX_Net_Models").join("m.onnx"), content).unwrap();
        let hash = sha(expect_bytes);
        let copied = copy_matching(
            &[uvr.path().to_path_buf()],
            "m.onnx",
            Expect {
                sha256: Some(&hash),
                size,
            },
            &ours.path().join("m.onnx"),
            "m",
            &CancelToken::default(),
            &mut |_| {},
        )
        .unwrap();
        let mut left: Vec<String> = fs::read_dir(ours.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        (copied, left)
    }

    #[test]
    fn same_content_is_copied() {
        assert_eq!(
            run(b"good", b"good", None),
            (true, vec!["m.onnx".to_owned()])
        );
        assert_eq!(
            run(b"good", b"good", Some(4)),
            (true, vec!["m.onnx".to_owned()])
        );
    }

    #[test]
    fn different_content_or_size_is_left_to_download() {
        assert_eq!(run(b"other", b"good", None), (false, vec![]));
        assert_eq!(run(b"good", b"good", Some(5)), (false, vec![]));
    }

    #[test]
    fn needs_a_checksum_and_a_matching_name() {
        let ours = tempfile::tempdir().unwrap();
        let dest = ours.path().join("m.onnx");
        let none = Expect {
            sha256: None,
            size: None,
        };
        let cancel = CancelToken::default();
        assert!(
            !copy_matching(
                &[ours.path().into()],
                "m.onnx",
                none,
                &dest,
                "m",
                &cancel,
                &mut |_| {}
            )
            .unwrap()
        );
        let hash = sha(b"x");
        let expect = Expect {
            sha256: Some(&hash),
            size: None,
        };
        assert!(!copy_matching(&[], "m.onnx", expect, &dest, "m", &cancel, &mut |_| {}).unwrap());
    }
}
