//! The player follows the song in view.

use std::time::Duration;

use super::Songs;
use crate::player::Player;
use crate::services::work;

impl Songs {
    /// A player for the song in view, or none (which stops one that was playing). It goes on when
    /// the tracks are still the same. A job in between empties them, so files that it wrote again
    /// are opened again.
    pub(super) fn update_player(self) {
        let (tracks, volume) = self.job.model.with(|model| {
            let tracks = model.tracks_in_view().to_vec();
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
