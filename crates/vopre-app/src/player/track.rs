//! One playable file and where it starts on the shared timeline.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::SharedString;
use rust_i18n::t;
use vopre_protocol::{PreviewKind, PreviewTrack};

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub kind: PreviewKind,
    pub path: PathBuf,
    /// Silence before the file starts.
    pub lead_in: Duration,
}

impl Track {
    pub fn label(&self) -> SharedString {
        match self.kind {
            PreviewKind::Original => t!("player.track.original"),
            PreviewKind::Instrumental => t!("player.track.instrumental"),
            PreviewKind::MainVocal => t!("player.track.main_vocal"),
            PreviewKind::BackingVocal => t!("player.track.backing_vocal"),
            PreviewKind::Mmo => t!("player.track.mmo"),
        }
        .into_owned()
        .into()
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
