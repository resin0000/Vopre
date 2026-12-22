//! The preview player on the done screen: listen to the original and each stem of the song just
//! processed, switching between them at the same moment of the song.
//!
//! ```text
//! view      PlayerView: the card, its state and controls
//!   ├─ track      what can be played, from the sidecar's `preview` list
//!   ├─ output     the sound device: play a track from a position
//!   ├─ envelope   loudness over time, decoded once per track in the background
//!   └─ waveform   draws an envelope as bars with a playhead
//! ```
//!
//! All tracks share one timeline, that of the files in the song folder. A track that starts
//! later on it (the original has no lead-in silence) carries its `lead_in`.

mod envelope;
mod output;
mod track;
mod view;
mod waveform;

pub use view::{PlayerEvent, PlayerView};

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

type FileDecoder = rodio::Decoder<BufReader<File>>;

fn open_audio(path: &Path) -> Result<FileDecoder, String> {
    let file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
    rodio::Decoder::try_from(file).map_err(|err| format!("{}: {err}", path.display()))
}

/// A stereo 44.1 kHz WAV for tests: one loudness per tenth of a second.
#[cfg(test)]
fn write_test_wav(path: &Path, tenths: &[f32]) {
    const RATE: u32 = 44_100;
    let samples: Vec<i16> = tenths
        .iter()
        .flat_map(|level| {
            let level = (level * f32::from(i16::MAX)) as i16;
            // A square wave, so its loudness is exactly `level`.
            (0..RATE / 10).flat_map(move |i| [if i % 100 < 50 { level } else { -level }; 2])
        })
        .collect();
    let data = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + data).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(2u16.to_le_bytes()); // stereo
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 4).to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data.to_le_bytes());
    wav.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    std::fs::write(path, wav).unwrap();
}
