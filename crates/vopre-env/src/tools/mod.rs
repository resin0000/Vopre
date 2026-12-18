//! Pinned uv and FFmpeg builds, one file per OS, picked at compile time.
//!
//! Each OS module exports `PINS: Option<Pins>`, chosen by `target_arch` inside the module.
//! A target without pins (another OS or CPU) still compiles and gets `None`: setup then fails
//! with [`crate::Error::Unsupported`] for uv and falls back to an `ffmpeg` on PATH. That keeps
//! the workspace (protocol, sidecar client, tests) buildable anywhere, which a
//! `compile_error!` would not, and the message names the target the user is on.

use std::fs;
use std::path::Path;

use crate::{CancelToken, DataDir, Error, Progress, download};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as platform;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as platform;

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod platform {
    pub const PINS: Option<super::Pins> = None;
}

/// The uv version. Written as a macro so the URLs can `concat!` it.
macro_rules! uv_version {
    () => {
        "0.13.17"
    };
}
// Unused on targets without pins.
#[allow(unused_imports)]
pub(crate) use uv_version;

/// The release URL of a uv archive.
#[allow(unused_macros)]
macro_rules! uv_url {
    ($archive:literal) => {
        concat!(
            "https://github.com/astral-sh/uv/releases/download/",
            $crate::tools::uv_version!(),
            "/",
            $archive
        )
    };
}
#[allow(unused_imports)]
pub(crate) use uv_url;

pub const UV_VERSION: &str = uv_version!();

/// One archive to download, and the executables to take out of it.
#[derive(Debug, Clone, Copy)]
pub struct Pin {
    pub url: &'static str,
    /// Lower-case hex SHA-256 of the archive.
    pub sha256: &'static str,
    /// File names of the executables inside (without the `.exe` suffix).
    pub binaries: &'static [&'static str],
}

/// Everything pinned for one target.
#[derive(Debug, Clone, Copy)]
pub struct Pins {
    pub uv: Pin,
    /// FFmpeg may come from a different builder per OS; the version is per target.
    pub ffmpeg_version: &'static str,
    /// Archives that together hold `ffmpeg` and `ffprobe`.
    pub ffmpeg: &'static [Pin],
}

/// Pins for the target this binary was built for.
pub const PINS: Option<Pins> = platform::PINS;

/// `<os>/<arch>` of this build, for error messages.
pub fn target() -> String {
    format!("{}/{}", std::env::consts::OS, std::env::consts::ARCH)
}

const EXE: &str = std::env::consts::EXE_SUFFIX;

/// Download the archives into `scratch`, verify them, and leave only the executables there.
pub(crate) fn install_pins(
    scratch: &Path,
    what: &str,
    pins: &[Pin],
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    for (i, pin) in pins.iter().enumerate() {
        let name = pin.url.rsplit('/').next().unwrap_or("archive");
        let archive = scratch.join(format!("{i}-{name}"));
        download::fetch(
            pin.url,
            download::Expect {
                sha256: Some(pin.sha256),
                size: None,
            },
            &archive,
            what,
            cancel,
            progress,
        )?;
        let unpacked = scratch.join(format!("unpacked-{i}"));
        download::extract(&archive, &unpacked)?;
        for bin in pin.binaries {
            let file = format!("{bin}{EXE}");
            let found = download::find_file(&unpacked, &file)
                .ok_or_else(|| Error::Unsupported(format!("{what} archive has no {file}")))?;
            let dest = scratch.join(&file);
            fs::rename(found, &dest)?;
            make_executable(&dest)?;
        }
        fs::remove_dir_all(unpacked)?;
        fs::remove_file(archive)?;
    }
    Ok(())
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

impl DataDir {
    /// Install something into `tools/<name>` atomically: build it in a scratch folder, then rename.
    pub(crate) fn install_tool(
        &self,
        name: &str,
        build: impl FnOnce(&Path) -> Result<(), Error>,
    ) -> Result<std::path::PathBuf, Error> {
        let dest = self.tools().join(name);
        if dest.is_dir() {
            return Ok(dest);
        }
        let scratch = self.tmp().join(format!("install-{name}"));
        let _ = fs::remove_dir_all(&scratch);
        fs::create_dir_all(&scratch)?;
        if let Err(err) = build(&scratch) {
            let _ = fs::remove_dir_all(&scratch);
            return Err(err);
        }
        fs::rename(&scratch, &dest)?;
        Ok(dest)
    }
}

#[cfg(all(
    test,
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod tests {
    use super::*;

    #[test]
    fn this_target_is_pinned_with_well_formed_values() {
        // The dev machines (Windows, macOS, Linux on x86_64/aarch64) all have pins.
        let pins = PINS.expect("pins for this target");
        for pin in std::iter::once(&pins.uv).chain(pins.ffmpeg) {
            assert!(pin.url.starts_with("https://"), "{}", pin.url);
            assert_eq!(pin.sha256.len(), 64);
            assert!(
                pin.sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            );
            assert!(!pin.binaries.is_empty());
        }
        assert!(pins.uv.url.contains(UV_VERSION));
        assert_eq!(pins.uv.binaries, ["uv"]);
        let mut bins: Vec<&str> = pins
            .ffmpeg
            .iter()
            .flat_map(|p| p.binaries.iter().copied())
            .collect();
        bins.sort();
        assert_eq!(bins, ["ffmpeg", "ffprobe"]);
    }
}
