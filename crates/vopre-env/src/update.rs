//! Check GitHub Releases for a newer Vopre, and (on Windows) update in place: download the
//! new executable next to the running one, check it against the published SHA-256, swap the
//! files, and let the app restart.
//!
//! A release carries `vopre.exe` and `vopre.exe.sha256` (`<hex>  vopre.exe`). Windows can't
//! overwrite a running executable but can rename it, so the running one becomes
//! `vopre.old.exe` and is deleted by [`cleanup_after_update`] on the next start.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::download::{self, Expect};
use crate::{CancelToken, Error, Progress};

/// Release asset holding the app for this platform; `None` where in-place updates aren't
/// supported (the update then only links to the release page).
const APP_ASSET: Option<&str> = if cfg!(windows) {
    Some("vopre.exe")
} else {
    None
};

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/resin0000/Vopre/releases/latest";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// A published release newer than the running app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseUpdate {
    /// Cleaned version string (without a leading `v`), e.g. `"0.2.0"`.
    pub version: String,
    /// Browser URL of the release page.
    pub url: String,
    /// Set when the release has this platform's app and its checksum: it can be installed
    /// with [`download_update`] and [`apply_update`].
    pub installer: Option<UpdateAsset>,
}

/// The new executable and its published checksum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAsset {
    pub url: String,
    pub size: u64,
    pub sha256_url: String,
}

#[derive(Deserialize)]
struct LatestRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn installer(assets: &[Asset]) -> Option<UpdateAsset> {
    let name = APP_ASSET?;
    let exe = assets.iter().find(|a| a.name == name)?;
    let sum = assets.iter().find(|a| a.name == format!("{name}.sha256"))?;
    Some(UpdateAsset {
        url: exe.browser_download_url.clone(),
        size: exe.size,
        sha256_url: sum.browser_download_url.clone(),
    })
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` when `candidate` is strictly newer than `current` (semver major.minor.patch).
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    match (parse_semver(candidate), parse_semver(current)) {
        (Some(cand), Some(curr)) => cand > curr,
        _ => false,
    }
}

/// Query GitHub Releases for a version newer than this binary (`CARGO_PKG_VERSION`).
/// Any network, HTTP, or parse error quietly yields `None`.
pub fn check_latest_release() -> Option<ReleaseUpdate> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .build();
    let agent: ureq::Agent = config.into();
    let mut resp = agent
        .get(LATEST_RELEASE_URL)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", concat!("Vopre/", env!("CARGO_PKG_VERSION")))
        .call()
        .ok()?;
    let body = resp.body_mut().read_to_string().ok()?;
    let rel: LatestRelease = serde_json::from_str(&body).ok()?;
    if rel.draft || rel.prerelease {
        return None;
    }
    if !is_newer_version(&rel.tag_name, env!("CARGO_PKG_VERSION")) {
        return None;
    }
    let clean = rel
        .tag_name
        .trim()
        .strip_prefix('v')
        .unwrap_or(rel.tag_name.trim())
        .to_string();
    Some(ReleaseUpdate {
        version: clean,
        url: rel.html_url,
        installer: installer(&rel.assets),
    })
}

/// First 64-hex-digit word of a `.sha256` file (`<hex>  <name>` or just `<hex>`).
fn parse_sha256(text: &str) -> Option<String> {
    let word = text.split_whitespace().next()?;
    (word.len() == 64 && word.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| word.to_ascii_lowercase())
}

/// `<dir>/<stem>.<tag>.exe` next to the running executable.
fn sibling(exe: &Path, tag: &str) -> PathBuf {
    let stem = exe
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "vopre".into());
    let ext = exe
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    exe.with_file_name(format!("{stem}.{tag}{ext}"))
}

/// Download the new executable next to the running one and check its size and SHA-256.
/// Fails (and the caller should fall back to the release page) when that folder isn't
/// writable, e.g. under Program Files.
pub fn download_update(
    asset: &UpdateAsset,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<PathBuf, Error> {
    let exe = std::env::current_exe()?;
    let sum_text = download::agent()
        .get(&asset.sha256_url)
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| Error::Http {
            url: asset.sha256_url.clone(),
            message: e.to_string(),
        })?;
    let sha256 = parse_sha256(&sum_text)
        .ok_or_else(|| Error::Unsupported("the release's checksum file is not valid".into()))?;
    let dest = sibling(&exe, "update");
    let _ = fs::remove_file(&dest);
    download::fetch(
        &asset.url,
        Expect {
            sha256: Some(&sha256),
            size: (asset.size > 0).then_some(asset.size),
        },
        &dest,
        "Vopre",
        cancel,
        progress,
    )?;
    Ok(dest)
}

/// Put the downloaded executable in place of the running one; returns the path to start.
/// If the second rename fails the original is put back.
pub fn apply_update(new_exe: &Path) -> io::Result<PathBuf> {
    swap_in(new_exe, &std::env::current_exe()?)
}

fn swap_in(new_exe: &Path, exe: &Path) -> io::Result<PathBuf> {
    let old = sibling(exe, "old");
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old)?;
    if let Err(err) = fs::rename(new_exe, exe) {
        let _ = fs::rename(&old, exe);
        return Err(err);
    }
    Ok(exe.to_path_buf())
}

/// Delete what an earlier update left (the replaced executable, an unfinished download).
/// The replaced one may still be closing right after a restart, so this retries for a few
/// seconds on a background thread.
pub fn cleanup_after_update() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let leftovers = [
        sibling(&exe, "old"),
        sibling(&exe, "update"),
        download::partial_path(&sibling(&exe, "update")),
    ];
    if !leftovers.iter().any(|p| p.exists()) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("vopre-update-cleanup".into())
        .spawn(move || {
            for _ in 0..20 {
                leftovers.iter().for_each(|p| {
                    let _ = fs::remove_file(p);
                });
                if !leftovers.iter().any(|p| p.exists()) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_file_parsing() {
        let hex = "AB".repeat(32);
        assert_eq!(
            parse_sha256(&format!("{hex}  vopre.exe\n")),
            Some(hex.to_lowercase())
        );
        assert_eq!(parse_sha256(&hex), Some(hex.to_lowercase()));
        assert_eq!(parse_sha256("nope vopre.exe"), None);
        assert_eq!(parse_sha256(""), None);
    }

    #[test]
    fn installer_needs_both_assets() {
        let asset = |name: &str| Asset {
            name: name.into(),
            browser_download_url: format!("https://example.invalid/{name}"),
            size: 7,
        };
        let both = [asset("vopre.exe"), asset("vopre.exe.sha256")];
        let only_exe = [asset("vopre.exe")];
        if cfg!(windows) {
            let found = installer(&both).unwrap();
            assert_eq!(found.url, "https://example.invalid/vopre.exe");
            assert_eq!(found.sha256_url, "https://example.invalid/vopre.exe.sha256");
            assert_eq!(found.size, 7);
            assert_eq!(installer(&only_exe), None);
        } else {
            assert_eq!(installer(&both), None);
        }
    }

    #[test]
    fn swap_replaces_the_executable_and_keeps_the_old_one_aside() {
        let dir = std::env::temp_dir().join(format!("vopre-swap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("vopre.exe");
        let new = sibling(&exe, "update");
        assert_eq!(new, dir.join("vopre.update.exe"));
        fs::write(&exe, b"old").unwrap();
        fs::write(&new, b"new").unwrap();

        assert_eq!(swap_in(&new, &exe).unwrap(), exe);
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(dir.join("vopre.old.exe")).unwrap(), b"old");
        assert!(!new.exists());

        // A missing download leaves the current executable where it was.
        assert!(swap_in(&new, &exe).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"new");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn semver_comparison() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("0.1.1", "0.1.0"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.0.9", "0.1.0"));
        assert!(!is_newer_version("not-a-version", "0.1.0"));
    }
}
