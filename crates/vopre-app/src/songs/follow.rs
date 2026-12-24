//! The player follows what the page plays.

use std::time::Duration;

use vopre_core::job::Run;

use super::Songs;
use crate::player::Player;
use crate::services::work;

/// What the page that shows can play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerOn {
    Nothing,
    /// The open song.
    OpenSong,
    /// What the last job made, on the Create pages.
    Result,
}

impl Songs {
    /// Another page shows. The player of the one before closes, which stops it and frees the
    /// song's files.
    pub fn show_player(self, on: PlayerOn) {
        self.player_on.replace(on);
        self.update_player();
    }

    /// A player for what the page plays, or none. It goes on when the tracks are still the same.
    /// They are empty while a job, a deletion or a cleanup needs the files, so what a job wrote
    /// again is opened again.
    pub(super) fn update_player(self) {
        let on = self.player_on.get();
        let clearing = self.job.is_clearing();
        let (tracks, volume) = self.job.model.with(|model| {
            let tracks = match (on, model.run()) {
                (PlayerOn::OpenSong, _) => model.open_tracks().to_vec(),
                (PlayerOn::Result, Run::Done { result, .. })
                    if !model.is_deleting() && !clearing =>
                {
                    result.preview.clone()
                }
                _ => Vec::new(),
            };
            (tracks, model.options.preview_volume)
        });
        if self.player_tracks.with(|playing| *playing == tracks) {
            return;
        }
        if let Some(old) = self.take_player() {
            work::after(self.job.scope, Duration::ZERO, move || old.close());
        }
        let player = self.job.scope.run(|| {
            Player::open(&tracks, volume, move |pct| {
                self.job.update_options(|o| o.preview_volume = pct);
            })
        });
        if player.is_some() {
            self.player.set(player);
        }
        self.player_tracks.replace(tracks);
    }

    /// Takes the player's view away. Close the player after this update, when the view is gone.
    pub(super) fn take_player(self) -> Option<Player> {
        let old = self.player.get_untracked();
        if old.is_some() {
            self.player.set(None);
        }
        old
    }
}
