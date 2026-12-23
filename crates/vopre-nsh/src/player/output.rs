//! Sound output. An [`Output`] exists only while something plays: pausing drops it (the view
//! remembers the position), so resuming opens whatever device is the default by then.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rodio::mixer::Mixer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player, Source as _};

use super::open_audio;
use super::track::Track;

pub struct Output {
    device: MixerDeviceSink,
    player: Player,
    /// Timeline position where `player` started.
    from: Duration,
    device_lost: Arc<AtomicBool>,
}

impl Output {
    /// Open the default device and play `track` from `from`. `volume` is 0–1.
    pub fn start(track: &Track, from: Duration, volume: f32) -> Result<Self, String> {
        let device_lost = Arc::new(AtomicBool::new(false));
        let lost = device_lost.clone();
        let mut device = DeviceSinkBuilder::from_default_device()
            .map_err(|err| err.to_string())?
            .with_error_callback(move |err| {
                log::warn!("sound output: {err}");
                if matches!(
                    err.kind(),
                    rodio::cpal::ErrorKind::DeviceNotAvailable
                        | rodio::cpal::ErrorKind::StreamInvalidated
                ) {
                    lost.store(true, Ordering::Relaxed);
                }
            })
            .open_stream()
            .map_err(|err| err.to_string())?;
        device.log_on_drop(false);
        let player = play_on(device.mixer(), track, from, volume)?;
        Ok(Self {
            device,
            player,
            from,
            device_lost,
        })
    }

    /// Play `track` from `from` instead, on the same device. On an error nothing changes.
    pub fn switch(&mut self, track: &Track, from: Duration, volume: f32) -> Result<(), String> {
        self.player = play_on(self.device.mixer(), track, from, volume)?;
        self.from = from;
        Ok(())
    }

    pub fn set_volume(&self, volume: f32) {
        self.player.set_volume(gain(volume));
    }

    pub fn position(&self) -> Duration {
        self.from + self.player.get_pos()
    }

    pub fn finished(&self) -> bool {
        self.player.empty()
    }

    /// The device was unplugged or reconfigured; nothing plays any more.
    pub fn device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Relaxed)
    }
}

fn play_on(mixer: &Mixer, track: &Track, from: Duration, volume: f32) -> Result<Player, String> {
    let mut audio = open_audio(&track.path)?;
    let into_file = from.saturating_sub(track.lead_in);
    if !into_file.is_zero() {
        audio
            .try_seek(into_file)
            .map_err(|err| format!("{}: {err}", track.path.display()))?;
    }
    let player = Player::connect_new(mixer);
    player.set_volume(gain(volume));
    player.append(audio.delay(track.lead_in.saturating_sub(from)));
    Ok(player)
}

/// Loudness is heard roughly logarithmically; squaring makes the slider feel even.
fn gain(volume: f32) -> f32 {
    volume * volume
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::write_test_wav;
    use rodio::nz;
    use vopre_protocol::PreviewKind;

    /// Loudness of each tenth of a second of what a mixer without a device would play, for a
    /// 0.4 s track that starts `lead_in` into the song.
    fn tenths(name: &str, lead_in: u64, from: u64, volume: f32) -> Vec<f32> {
        let path =
            std::env::temp_dir().join(format!("vopre-out-{name}-{}.wav", std::process::id()));
        write_test_wav(&path, &[0.1, 0.2, 0.3, 0.4]);
        let track = Track {
            kind: PreviewKind::Original,
            path: path.clone(),
            lead_in: Duration::from_millis(lead_in),
        };
        let (mixer, source) = rodio::mixer::mixer(nz!(2), nz!(44_100));
        let player = play_on(&mixer, &track, Duration::from_millis(from), volume);
        let samples: Vec<f32> = source.take(2 * 44_100 * 6 / 10).collect();
        let _ = std::fs::remove_file(path);
        assert!(player.unwrap().empty());
        samples
            .chunks(2 * 4_410)
            // rodio starts some milliseconds late: leave out the start of each part.
            .map(|part| &part[part.len() / 4..])
            .map(|part| (part.iter().map(|s| s * s).sum::<f32>() / part.len() as f32).sqrt())
            .collect()
    }

    fn close(heard: &[f32], expected: &[f32]) {
        for (at, want) in expected.iter().enumerate() {
            let got = heard.get(at).copied().unwrap_or_default();
            assert!((got - want).abs() < 0.02, "{heard:?} vs {expected:?}");
        }
    }

    #[test]
    fn plays_from_a_position() {
        close(&tenths("start", 0, 0, 1.0), &[0.1, 0.2, 0.3, 0.4, 0.0]);
        close(&tenths("middle", 0, 200, 1.0), &[0.3, 0.4, 0.0]);
    }

    #[test]
    fn a_lead_in_is_silence_before_the_file() {
        close(&tenths("lead", 100, 0, 1.0), &[0.0, 0.1, 0.2, 0.3, 0.4]);
        close(&tenths("lead-into", 100, 200, 1.0), &[0.2, 0.3, 0.4, 0.0]);
    }

    #[test]
    fn a_position_after_the_end_plays_nothing() {
        close(&tenths("after", 0, 400, 1.0), &[0.0; 5]);
        close(&tenths("far-after", 0, 5_000, 1.0), &[0.0; 5]);
    }

    #[test]
    fn volume_is_squared() {
        close(&tenths("half", 0, 300, 0.5), &[0.1, 0.0]);
        close(&tenths("mute", 0, 0, 0.0), &[0.0; 5]);
    }
}
