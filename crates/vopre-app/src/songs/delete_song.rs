//! "Delete this song", the open one or the last result: confirm, then have the sidecar
//! (which knows what it wrote where) remove the song's outputs and cache.

use std::time::Duration;

use vopre_core::{cache_prune, units};
use vopre_protocol::{SongsDelete, SongsDeleteParams, SongsDeleteResult};

use super::done::ToDelete;
use super::{Songs, SongsEvent};
use crate::services::work;
use crate::t;
use crate::ui::{Confirm, ToastKind, confirm, toast};

impl Songs {
    /// `cached`: the cache of this name is this song's, so it is deleted too.
    pub(super) fn confirm_delete_song(self, to_delete: ToDelete, cached: bool) {
        let Some(song) = self.job.model.with(|model| to_delete(model)) else {
            return;
        };
        let cache = cached.then(|| {
            let cache = self.job.engine().data().song_cache().join(&song.name);
            let size = units::bytes(cache_prune::dir_size(&cache));
            t!("job.delete.cache", size = size)
        });
        let body = [
            Some(t!("job.delete.body")),
            Some(t!("job.delete.output", path = song.dir.display())),
            cache,
            Some(t!("job.delete.after")),
        ];
        let question = Confirm {
            title: t!("job.delete.title", name = song.name.as_str()),
            body: body.into_iter().flatten().collect::<Vec<_>>().join("\n"),
            action: t!("job.delete.confirm"),
            keep: None,
            danger: true,
        };
        confirm(self.job.scope, question, move || self.delete_song(song));
    }

    fn delete_song(self, song: SongsDeleteParams) {
        if !self.job.model.with(|model| model.begin_delete_song(&song)) {
            return;
        }
        let player = self.take_player();
        self.job.on_run_changed();
        // After this update, when the player's view is gone. Closing it comes first: Windows
        // can't delete a file that is still open.
        work::after(self.job.scope, Duration::ZERO, move || {
            if let Some(player) = player {
                player.close();
            }
            let engine = self.job.engine();
            work::spawn_in(self.job.scope, async move {
                let result = match engine.sidecar.request::<SongsDelete>(&song) {
                    Ok(pending) => pending.wait_async().await,
                    Err(err) => Err(err),
                };
                self.on_song_deleted(&song.name, result);
            });
        });
    }

    fn on_song_deleted(self, name: &str, result: Result<SongsDeleteResult, vopre_sidecar::Error>) {
        let result = self.job.model.with(|model| model.finish_delete(result));
        // After a failure the player opens again.
        self.job.on_run_changed();
        self.reload_songs();
        self.reread_open();
        match result {
            Ok(kept) => {
                self.send(SongsEvent::Deleted);
                if kept == 0 {
                    toast(ToastKind::Success, t!("job.delete.done", name = name));
                } else {
                    toast(
                        ToastKind::Info,
                        t!("job.delete.done_kept", name = name, count = kept),
                    );
                }
                self.focus();
            }
            Err(error) => toast(ToastKind::Error, t!("job.delete.failed", error = error)),
        }
    }
}
