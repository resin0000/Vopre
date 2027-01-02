//! The processing stages by name, and which of a stage's rotating lines to show. The texts
//! themselves belong to the app.

use std::time::{SystemTime, UNIX_EPOCH};

use vopre_protocol::Stage;

/// How many rotating lines each stage has in the app's `progress.yml`.
pub const MESSAGES_PER_STAGE: u32 = 50;

/// The stages of a standard separation job, in processing order.
pub const STAGES: [Stage; 11] = [
    Stage::ProbeSource,
    Stage::PrepareAudio,
    Stage::SepVocals,
    Stage::SepKaraoke,
    Stage::Dereverb,
    Stage::BeatGrid,
    Stage::AnalyzeKey,
    Stage::PadStems,
    Stage::MainMidi,
    Stage::BackingMidi,
    Stage::Export,
];

/// Every known processing stage, including duet, MMO and video stages, in processing order.
pub const ALL_STAGES: [Stage; 14] = [
    Stage::ProbeSource,
    Stage::PrepareAudio,
    Stage::SepVocals,
    Stage::SepKaraoke,
    Stage::Duet,
    Stage::Dereverb,
    Stage::BeatGrid,
    Stage::AnalyzeKey,
    Stage::PadStems,
    Stage::MainMidi,
    Stage::BackingMidi,
    Stage::MixMmo,
    Stage::Video,
    Stage::Export,
];

/// The key in `progress.yml` whose rotating messages `stage` uses (`None` for [`Stage::Unknown`]).
pub fn progress_key(stage: Stage) -> Option<&'static str> {
    match stage {
        Stage::Unknown => None,
        Stage::Duet => Some("sep_karaoke"),
        Stage::MixMmo | Stage::Video => Some("export"),
        _ => Some(key(stage)),
    }
}

/// The protocol's name for a stage; also the key in the app's locale files.
pub fn key(stage: Stage) -> &'static str {
    match stage {
        Stage::ProbeSource => "probe_source",
        Stage::PrepareAudio => "prepare_audio",
        Stage::SepVocals => "sep_vocals",
        Stage::SepKaraoke => "sep_karaoke",
        Stage::Duet => "duet",
        Stage::Dereverb => "dereverb",
        Stage::BeatGrid => "beat_grid",
        Stage::AnalyzeKey => "analyze_key",
        Stage::PadStems => "pad_stems",
        Stage::MainMidi => "main_midi",
        Stage::BackingMidi => "backing_midi",
        Stage::MixMmo => "mix_mmo",
        Stage::Video => "video",
        Stage::Export => "export",
        Stage::Unknown => "unknown",
    }
}

/// Picks message numbers at random without showing the same one twice in a row.
#[derive(Debug, Clone)]
pub struct MessageRotator {
    state: u64,
    current: Option<(Stage, u32)>,
}

impl Default for MessageRotator {
    fn default() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self::with_seed(seed)
    }
}

impl MessageRotator {
    pub fn with_seed(seed: u64) -> Self {
        Self {
            state: seed | 1,
            current: None,
        }
    }

    fn next_random(&mut self) -> u64 {
        // xorshift64*: plenty for picking a funny line.
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// The message number currently shown for `stage`, picking one when the stage changed.
    pub fn for_stage(&mut self, stage: Stage) -> u32 {
        match self.current {
            Some((s, n)) if s == stage => n,
            _ => self.advance(stage),
        }
    }

    /// Move to another line of `stage` (different from the current one).
    pub fn advance(&mut self, stage: Stage) -> u32 {
        let previous = self.current.filter(|(s, _)| *s == stage).map(|(_, n)| n);
        let mut n = (self.next_random() % u64::from(MESSAGES_PER_STAGE)) as u32 + 1;
        if Some(n) == previous {
            n = n % MESSAGES_PER_STAGE + 1;
        }
        self.current = Some((stage, n));
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_stage_has_a_unique_key_and_progress_key() {
        let mut keys = std::collections::BTreeSet::new();
        for stage in ALL_STAGES {
            assert!(keys.insert(key(stage)), "duplicate key for {stage:?}");
            assert!(progress_key(stage).is_some(), "{stage:?}");
        }
        assert_eq!(progress_key(Stage::Unknown), None);
    }

    #[test]
    fn rotator_stays_in_range_and_never_repeats() {
        let mut r = MessageRotator::with_seed(42);
        let mut last = r.for_stage(Stage::SepVocals);
        assert_eq!(r.for_stage(Stage::SepVocals), last);
        for _ in 0..500 {
            let n = r.advance(Stage::SepVocals);
            assert!((1..=MESSAGES_PER_STAGE).contains(&n));
            assert_ne!(n, last);
            last = n;
        }
    }
}
