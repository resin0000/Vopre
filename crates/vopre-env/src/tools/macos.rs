//! macOS pins. uv: official release. FFmpeg: Martin Riedl's signed static release builds
//! (https://ffmpeg.martin-riedl.de), one zip per executable, at versioned URLs; SHA-256 values
//! match the `.sha256` files published next to each zip. The binaries link only system
//! frameworks.

use super::{Pin, Pins, uv_url};

#[cfg(target_arch = "x86_64")]
pub const PINS: Option<Pins> = Some(Pins {
    uv: Pin {
        url: uv_url!("uv-x86_64-apple-darwin.tar.gz"),
        sha256: "eb37547e938896bcaa35fb0d7e52b41cb5f62cf4e41f5ea5cc676216e8ef25ff",
        binaries: &["uv"],
    },
    ffmpeg_version: "9.1",
    ffmpeg: &[
        Pin {
            url: "https://ffmpeg.martin-riedl.de/download/macos/amd64/1795212433_9.1/ffmpeg.zip",
            sha256: "35b3d82cccc2c1d644d49d15f5e57eb913a08ef68f798042c90eecec62c51f1e",
            binaries: &["ffmpeg"],
        },
        Pin {
            url: "https://ffmpeg.martin-riedl.de/download/macos/amd64/1795212433_9.1/ffprobe.zip",
            sha256: "41ca7b7cba7992e33f1da3f1bf54db8ec103a4d387b1bfac3162062e8b1074ad",
            binaries: &["ffprobe"],
        },
    ],
});

#[cfg(target_arch = "aarch64")]
pub const PINS: Option<Pins> = Some(Pins {
    uv: Pin {
        url: uv_url!("uv-aarch64-apple-darwin.tar.gz"),
        sha256: "12d7e5283a4107716389940d8b7b9eff3e5e8152edf3cf51b26d3a7b6736b4ab",
        binaries: &["uv"],
    },
    ffmpeg_version: "9.1",
    ffmpeg: &[
        Pin {
            url: "https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/ffmpeg.zip",
            sha256: "1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1",
            binaries: &["ffmpeg"],
        },
        Pin {
            url: "https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/ffprobe.zip",
            sha256: "6ef2df5f575042923a28537ab37adf936f28bf3e7b85de23a1447ed447ec1dbd",
            binaries: &["ffprobe"],
        },
    ],
});

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub const PINS: Option<Pins> = None;
