//! The preview player on the done screen: listen to the original and each stem, switching
//! between them at the same moment of the song.
//!
//! STUB: the contract below is final, the content isn't there yet. See CONTRACT.md.
#![allow(dead_code, reason = "stub: remove when the screen is ported")]

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use nsh_core::element::create_root;
use nsh_core::prelude::*;
use vopre_protocol::PreviewTrack;

use crate::ui::{body_text, card};

/// Made by the job screen for a finished job and closed when the result goes. Playing goes on
/// while its view is away (another tab); [`Player::close`] stops it.
#[derive(Clone, Copy)]
pub struct Player {
    /// Its own, under the owner that called [`Player::open`]; everything it starts belongs here.
    scope: Owner,
    tracks: Signal<Vec<PreviewTrack>>,
    volume_pct: Signal<u32>,
    on_volume: Stored<Box<dyn Fn(u32)>>,
}

impl Player {
    /// `None` when there is nothing to play. `on_volume` gets the volume (0 to 100) whenever the
    /// user moves the slider: the job screen saves it in its options. Call it under the job
    /// screen's scope (`scope.run(|| Player::open(..))`).
    pub fn open(
        tracks: &[PreviewTrack],
        volume_pct: u32,
        on_volume: impl Fn(u32) + 'static,
    ) -> Option<Self> {
        if tracks.is_empty() {
            return None;
        }
        let (scope, mut player) = create_root(|| Self {
            scope: Owner::current(),
            tracks: signal(tracks.to_vec()),
            volume_pct: signal(volume_pct),
            on_volume: stored(Box::new(on_volume)),
        });
        player.scope = scope;
        // A root outlives its maker, so end it with the job screen by hand.
        cleanup(move || player.close());
        Some(player)
    }

    /// The card with the tracks, the waveform and the controls.
    pub fn view(self) -> AnyElement {
        card()
            .child(body_text(move || {
                format!("Stub: player/, {} tracks", self.tracks.with(Vec::len))
            }))
            .into_element()
    }

    /// Play or pause. The job screen's Space.
    pub fn toggle(self) {}

    /// The previous (-1) or next (1) track, at the same moment. Q and E.
    pub fn step_track(self, by: isize) {
        let _ = by;
    }

    /// Five seconds back or forward. A / D and the arrow keys.
    pub fn skip(self, forward: bool) {
        let _ = forward;
    }

    /// Stop playing and free the sound device and everything else. Take the view away first.
    pub fn close(self) {
        if self.scope.is_live() {
            self.scope.dispose();
        }
    }
}

type FileDecoder = rodio::Decoder<BufReader<File>>;

fn open_audio(path: &Path) -> Result<FileDecoder, String> {
    let file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
    rodio::Decoder::try_from(file).map_err(|err| format!("{}: {err}", path.display()))
}
