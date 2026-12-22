//! Sound output. An [`Output`] exists only while something plays: pausing drops it (the view
//! remembers the position), so resuming opens whatever device is the default by then.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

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
        let player = play_on(&device, track, from, volume)?;
        Ok(Self {
            device,
            player,
            from,
            device_lost,
        })
    }

    /// Play `track` from `from` instead, on the same device. On an error nothing changes.
    pub fn switch(&mut self, track: &Track, from: Duration, volume: f32) -> Result<(), String> {
        self.player = play_on(&self.device, track, from, volume)?;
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

fn play_on(
    device: &MixerDeviceSink,
    track: &Track,
    from: Duration,
    volume: f32,
) -> Result<Player, String> {
    let mut audio = open_audio(&track.path)?;
    let into_file = from.saturating_sub(track.lead_in);
    if !into_file.is_zero() {
        audio
            .try_seek(into_file)
            .map_err(|err| format!("{}: {err}", track.path.display()))?;
    }
    let player = Player::connect_new(device.mixer());
    player.set_volume(gain(volume));
    player.append(audio.delay(track.lead_in.saturating_sub(from)));
    Ok(player)
}

/// Loudness is heard roughly logarithmically; squaring makes the slider feel even.
fn gain(volume: f32) -> f32 {
    volume * volume
}
