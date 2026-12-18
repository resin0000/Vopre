//! Windows pins. uv: official release (SHA-256 from its `.sha256` files). FFmpeg: Gyan Doshi's
//! "essentials" build from his official GitHub mirror (gyan.dev itself often answers 503);
//! one zip holds both executables. No FFmpeg pin for ARM64 Windows: Gyan builds x64 only,
//! and x64 ffmpeg runs under emulation there, so both arches use it.

use super::{Pin, Pins, uv_url};

const FFMPEG: &[Pin] = &[Pin {
    url: "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip",
    sha256: "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
    binaries: &["ffmpeg", "ffprobe"],
}];

#[cfg(target_arch = "x86_64")]
pub const PINS: Option<Pins> = Some(Pins {
    uv: Pin {
        url: uv_url!("uv-x86_64-pc-windows-msvc.zip"),
        sha256: "36f0b1614657755db8782842a627bc56f293a6275cfc5d14fa2d62b215646a55",
        binaries: &["uv"],
    },
    ffmpeg_version: "9.1",
    ffmpeg: FFMPEG,
});

#[cfg(target_arch = "aarch64")]
pub const PINS: Option<Pins> = Some(Pins {
    uv: Pin {
        url: uv_url!("uv-aarch64-pc-windows-msvc.zip"),
        sha256: "7f95115162af9e345304e9b4e3c7a24e0d0e1601220103b4fbffb7c1dd6adfe9",
        binaries: &["uv"],
    },
    ffmpeg_version: "9.1",
    ffmpeg: FFMPEG,
});

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub const PINS: Option<Pins> = None;
