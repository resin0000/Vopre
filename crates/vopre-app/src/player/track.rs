//! One playable file and where it starts on the shared timeline.

use std::path::PathBuf;
use std::time::Duration;

use vopre_protocol::{PreviewKind, PreviewTrack};

use crate::t;

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub kind: PreviewKind,
    pub path: PathBuf,
    /// Silence before the file starts.
    pub lead_in: Duration,
}

impl Track {
    pub fn label(&self) -> String {
        match self.kind {
            PreviewKind::Original => t!("player.track.original"),
            PreviewKind::Instrumental => t!("player.track.instrumental"),
            PreviewKind::MainVocal => t!("player.track.main_vocal"),
            PreviewKind::BackingVocal => t!("player.track.backing_vocal"),
            PreviewKind::Mmo => t!("player.track.mmo"),
            PreviewKind::MaleLead => t!("player.track.male_lead"),
            PreviewKind::MaleHarmony => t!("player.track.male_harmony"),
            PreviewKind::FemaleLead => t!("player.track.female_lead"),
            PreviewKind::FemaleHarmony => t!("player.track.female_harmony"),
            PreviewKind::Singer1Lead => t!("player.track.singer1_lead"),
            PreviewKind::Singer1Harmony => t!("player.track.singer1_harmony"),
            PreviewKind::Singer2Lead => t!("player.track.singer2_lead"),
            PreviewKind::Singer2Harmony => t!("player.track.singer2_harmony"),
        }
    }
}

impl From<&PreviewTrack> for Track {
    fn from(track: &PreviewTrack) -> Self {
        Self {
            kind: track.kind,
            path: track.path.clone(),
            lead_in: Duration::try_from_secs_f64(track.lead_in_sec).unwrap_or_default(),
        }
    }
}

/// The track selected at first: a result, not the original it is compared with.
pub fn first_result(tracks: &[Track]) -> usize {
    tracks
        .iter()
        .position(|t| t.kind != PreviewKind::Original)
        .unwrap_or(0)
}
