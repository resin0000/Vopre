//! The player follows what the page plays.

use std::time::Duration;

use super::Songs;
use crate::player::Player;
use crate::services::work;

impl Songs {
    /// Whether the page that shows now has the player. Leaving that page closes it, which stops it
    /// and frees the song's files.
    pub fn show_player(self, shows: bool) {
        self.has_player.replace(shows);
        self.update_player();
    }

    /// A player for the open song if the page has one. It goes on when the tracks are still the
    /// same. They are empty while a job, a deletion or a cleanup needs the files, so what a job wrote
    /// again is opened again.
    pub(super) fn update_player(self) {
        let shows = self.has_player.get();
        let (tracks, volume) = self.job.model.with(|model| {
            let tracks = if shows {
                model.open_tracks().to_vec()
            } else {
                Vec::new()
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
            self.player_tracks.replace(Vec::new());
        }
        old
    }
}
