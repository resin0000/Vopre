//! A track's loudness over time, for the waveform. Decoding a whole song takes a moment, so
//! this runs in the background.

use std::time::Duration;

use rodio::Source as _;
use vopre_env::CancelToken;

use super::open_audio;
use super::track::Track;

/// Blocks per second: fine enough for any bar width, tiny to keep.
const BLOCKS_PER_SEC: u32 = 20;
/// Below this loudness (-60 dB) a track counts as silent and isn't scaled up.
const SILENCE: f32 = 0.001;

#[derive(Debug, Clone)]
pub struct Envelope {
    /// Mean square of the samples in each block.
    blocks: Vec<f32>,
    lead_in: Duration,
    /// Where the track ends on the timeline.
    pub end: Duration,
}

impl Envelope {
    /// Blocking: decode the whole file. `None` when `cancel` was set meanwhile.
    pub fn read(track: &Track, cancel: &CancelToken) -> Result<Option<Self>, String> {
        let audio = open_audio(&track.path)?;
        let per_sec = audio.sample_rate().get() as usize * usize::from(audio.channels().get());
        let per_block = per_sec / BLOCKS_PER_SEC as usize;
        let (mut blocks, mut sum, mut count, mut total) = (Vec::new(), 0f32, 0usize, 0usize);
        for sample in audio {
            sum += sample * sample;
            count += 1;
            total += 1;
            if count == per_block {
                if cancel.is_cancelled() {
                    return Ok(None);
                }
                blocks.push(sum / count as f32);
                (sum, count) = (0.0, 0);
            }
        }
        if count > 0 {
            blocks.push(sum / count as f32);
        }
        Ok(Some(Self {
            blocks,
            lead_in: track.lead_in,
            end: track
                .lead_in
                .saturating_add(Duration::from_secs_f64(total as f64 / per_sec as f64)),
        }))
    }

    /// Bar heights (0–1, the loudest bar is 1) for `count` bars spanning a `timeline` long song.
    pub fn bars(&self, timeline: Duration, count: usize) -> Vec<f32> {
        let bar_blocks = timeline.as_secs_f64() * f64::from(BLOCKS_PER_SEC) / count.max(1) as f64;
        let lead_in = self.lead_in.as_secs_f64() * f64::from(BLOCKS_PER_SEC);
        let block_at = |bar: usize| (bar as f64 * bar_blocks - lead_in).round();
        let mut bars: Vec<f32> = (0..count)
            .map(|bar| {
                let end = block_at(bar + 1);
                if end <= 0.0 {
                    return 0.0;
                }
                let start = block_at(bar).max(0.0) as usize;
                let end = (end as usize).max(start + 1).min(self.blocks.len());
                let blocks = self.blocks.get(start..end).unwrap_or_default();
                let mean = blocks.iter().sum::<f32>() / blocks.len().max(1) as f32;
                mean.sqrt()
            })
            .collect();
        let loudest = bars.iter().copied().fold(0.0, f32::max);
        if loudest > SILENCE {
            bars.iter_mut().for_each(|bar| *bar /= loudest);
        } else {
            bars.fill(0.0);
        }
        bars
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::write_test_wav;
    use vopre_protocol::PreviewKind;

    fn read(name: &str, tenths: &[f32], lead_in: Duration) -> Envelope {
        let path = std::env::temp_dir().join(format!("vopre-{name}-{}.wav", std::process::id()));
        write_test_wav(&path, tenths);
        let track = Track {
            kind: PreviewKind::Original,
            path: path.clone(),
            lead_in,
        };
        let envelope = Envelope::read(&track, &CancelToken::new());
        let _ = std::fs::remove_file(path);
        envelope.unwrap().unwrap()
    }

    fn close(bars: &[f32], expected: &[f32]) {
        assert_eq!(bars.len(), expected.len());
        for (bar, want) in bars.iter().zip(expected) {
            assert!((bar - want).abs() < 0.01, "{bars:?} vs {expected:?}");
        }
    }

    #[test]
    fn bars_follow_loudness_relative_to_the_loudest() {
        let env = read("bars", &[0.0, 0.4, 0.2, 0.0], Duration::ZERO);
        assert_eq!(env.end, Duration::from_millis(400));
        close(&env.bars(env.end, 4), &[0.0, 1.0, 0.5, 0.0]);
    }

    #[test]
    fn lead_in_shifts_the_track_and_a_shorter_track_ends_in_silence() {
        let env = read("lead-in", &[0.4, 0.4], Duration::from_millis(100));
        assert_eq!(env.end, Duration::from_millis(300));
        let timeline = Duration::from_millis(500);
        close(&env.bars(timeline, 5), &[0.0, 1.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn near_silence_stays_flat() {
        let env = read("silent", &[0.0005, 0.0005], Duration::ZERO);
        close(&env.bars(env.end, 2), &[0.0, 0.0]);
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let track = Track {
            kind: PreviewKind::Mmo,
            path: "Z:/no/such/file.wav".into(),
            lead_in: Duration::ZERO,
        };
        assert!(Envelope::read(&track, &CancelToken::new()).is_err());
    }

    #[test]
    fn a_cancelled_read_gives_nothing() {
        let path = std::env::temp_dir().join(format!("vopre-cancel-{}.wav", std::process::id()));
        write_test_wav(&path, &[0.4; 4]);
        let track = Track {
            kind: PreviewKind::Original,
            path: path.clone(),
            lead_in: Duration::ZERO,
        };
        let cancel = CancelToken::new();
        cancel.cancel();
        let envelope = Envelope::read(&track, &cancel);
        let _ = std::fs::remove_file(path);
        assert!(envelope.unwrap().is_none());
    }
}
