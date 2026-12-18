//! Linux pins (glibc). uv: official release. FFmpeg: Martin Riedl's release builds
//! (https://ffmpeg.martin-riedl.de), one zip per executable, at versioned URLs; SHA-256 values
//! match the `.sha256` files published next to each zip. All FFmpeg libraries are linked in;
//! the binaries need only the system's glibc (2.35 or newer: Ubuntu 22.04, Debian 12,
//! Fedora 36), libstdc++ and libgcc_s.

use super::{Pin, Pins, uv_url};

#[cfg(target_arch = "x86_64")]
pub const PINS: Option<Pins> = Some(Pins {
    uv: Pin {
        url: uv_url!("uv-x86_64-unknown-linux-gnu.tar.gz"),
        sha256: "aed32e5d7f83da8d91dc5cd266791282eb2c4d0393ae825d26786d1cf72ac55c",
        binaries: &["uv"],
    },
    ffmpeg_version: "9.1",
    ffmpeg: &[
        Pin {
            url: "https://ffmpeg.martin-riedl.de/download/linux/amd64/1795205506_9.1/ffmpeg.zip",
            sha256: "707d4fa675932cc310e39e1506ac9224049786119689e345fed1c453a8a0896e",
            binaries: &["ffmpeg"],
        },
        Pin {
            url: "https://ffmpeg.martin-riedl.de/download/linux/amd64/1795205506_9.1/ffprobe.zip",
            sha256: "5e4c53c9c86d6371027efa83d62c2cea00e02ded0234d8cc952d06c9259e4b33",
            binaries: &["ffprobe"],
        },
    ],
});

#[cfg(target_arch = "aarch64")]
pub const PINS: Option<Pins> = Some(Pins {
    uv: Pin {
        url: uv_url!("uv-aarch64-unknown-linux-gnu.tar.gz"),
        sha256: "2eefc2d3869caf3d37b709ac7c06b5edf41fedae286a0c0d98f62ee20f8980b4",
        binaries: &["uv"],
    },
    ffmpeg_version: "9.1",
    ffmpeg: &[
        Pin {
            url: "https://ffmpeg.martin-riedl.de/download/linux/arm64/1795204341_9.1/ffmpeg.zip",
            sha256: "e42242dd20b01cf9fe6cff1902b6e5e72be07c2b551d95abc8f332cdb0ff7d86",
            binaries: &["ffmpeg"],
        },
        Pin {
            url: "https://ffmpeg.martin-riedl.de/download/linux/arm64/1795204341_9.1/ffprobe.zip",
            sha256: "a1561aa2136bce9f51dac9b13be4480466a3031f82907d551619dcdc3b867ccc",
            binaries: &["ffprobe"],
        },
    ],
});

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub const PINS: Option<Pins> = None;
