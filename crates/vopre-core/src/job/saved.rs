//! What `songs.info` says about a song, and the request that asks for it.

use std::path::PathBuf;

use vopre_protocol::{Localized, PreviewTrack, SongsInfoParams, SongsInfoResult};

#[derive(Debug, Clone, PartialEq)]
pub struct SavedSong {
    pub name: String,
    pub dir: PathBuf,
    /// The tempo of its MIDI files, as text; empty when there is none.
    pub bpm: String,
    /// Whether `songs.delete` would take it.
    pub can_delete: bool,
    /// Whether its separated tracks are still there for another job.
    pub can_redo: bool,
    /// Lead or backing vocal MIDI.
    pub has_midi: bool,
    pub has_main_midi: bool,
    pub has_backing_midi: bool,
    /// `None` in these three: not known.
    pub lead_in_sec: Option<f64>,
    pub key: Option<Localized>,
    pub backing_voices: Option<u32>,
    pub preview: Vec<PreviewTrack>,
}

impl SavedSong {
    pub(super) fn new(name: String, info: SongsInfoResult) -> Self {
        Self {
            name,
            dir: info.dir,
            bpm: info.bpm,
            can_delete: info.can_delete,
            can_redo: info.can_redo,
            has_midi: info.has_midi,
            has_main_midi: info.has_main_midi,
            has_backing_midi: info.has_backing_midi,
            lead_in_sec: info.lead_in_sec,
            key: info.key,
            backing_voices: info.backing_voices,
            preview: info.preview,
        }
    }
}

/// What is known of the open song. Other than with `None`, the name is always that one's.
#[derive(Debug, Clone, PartialEq)]
pub enum Saved {
    None,
    Loading(String),
    Ready(SavedSong),
    Failed { name: String, error: String },
}

/// A `songs.info` for the caller to send.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "the song stays on Loading until its answer comes"]
pub struct InfoRequest {
    pub(super) id: u64,
    pub params: SongsInfoParams,
}
