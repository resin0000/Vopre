//! "Delete this song" on the done screen: confirm, then have the sidecar (which knows what it
//! wrote where) remove the song's outputs and cache.

use std::time::Duration;

use vopre_core::{cache_prune, units};
use vopre_protocol::{SongsDelete, SongsDeleteParams, SongsDeleteResult};

use super::{JobEvent, Screen};
use crate::services::work;
use crate::t;
use crate::ui::{Confirm, ToastKind, confirm, toast};

impl Screen {
    pub(super) fn confirm_delete_song(self) {
        let Some(song) = self.model.with(|model| model.song_to_delete()) else {
            return;
        };
        let cache = self.engine().data().song_cache().join(&song.name);
        let cache_size = units::bytes(cache_prune::dir_size(&cache));
        let question = Confirm {
            title: t!("job.delete.title", name = song.name.as_str()),
            body: [
                t!("job.delete.body"),
                t!("job.delete.output", path = song.dir.display()),
                t!("job.delete.cache", size = cache_size),
                t!("job.delete.after"),
            ]
            .join("\n"),
            action: t!("job.delete.confirm"),
            danger: true,
        };
        self.asking.set(true);
        confirm(self.scope, question, move || {
            self.asking.set(false);
            self.delete_song(song);
        });
    }

    fn delete_song(self, song: SongsDeleteParams) {
        if !self.model.with(|model| model.begin_delete()) {
            return;
        }
        self.touch_run();
        let player = self.take_player();
        // After this update, when the player's view is gone. Closing it comes first: Windows
        // can't delete a file that is still open.
        work::after(self.scope, Duration::ZERO, move || {
            if let Some(player) = player {
                player.close();
            }
            let engine = self.engine();
            let task = work::spawn_in(self.scope, async move {
                let result = match engine.sidecar.request::<SongsDelete>(&song) {
                    Ok(pending) => pending.wait_async().await,
                    Err(err) => Err(err),
                };
                self.on_song_deleted(&song.name, result);
            });
            self.task.replace(Some(task));
        });
    }

    fn on_song_deleted(self, name: &str, result: Result<SongsDeleteResult, vopre_sidecar::Error>) {
        match self.model.with(|model| model.finish_delete(result)) {
            Ok(kept) => {
                self.on_run_changed();
                self.load_songs();
                self.send(JobEvent::SongDeleted);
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
            Err(error) => {
                self.touch_run();
                self.open_player();
                toast(ToastKind::Error, t!("job.delete.failed", error = error));
            }
        }
    }
}
