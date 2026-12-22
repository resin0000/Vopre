//! "Delete this song" on the done screen: confirm, then have the sidecar (which knows what it
//! wrote where) remove the song's outputs and cache.

use super::*;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::notification::Notification;
use std::path::Path;
use vopre_protocol::{SongsDelete, SongsDeleteParams, SongsDeleteResult};

impl JobView {
    pub(super) fn confirm_delete_song(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Run::Done { result, .. } = self.job.run() else {
            return;
        };
        if self.deleting {
            return;
        }
        let song = SongsDeleteParams {
            name: result.song.clone(),
            dir: result.song_dir.clone(),
        };
        let cache = self.engine.data().song_cache().join(&song.name);
        let cache_size = units::bytes(crate::cache_prune::dir_size(&cache));
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let this = this.clone();
            let song = song.clone();
            alert
                .title(dialog_title(&song.name, cx))
                .description(dialog_body(&song.dir, &cache_size))
                .confirm()
                .ok_text(t!("job.delete.confirm").into_owned())
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(t!("common.cancel").into_owned())
                .on_ok(move |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.delete_song(song.clone(), window, cx));
                    true
                })
        });
    }

    fn delete_song(
        &mut self,
        song: SongsDeleteParams,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.deleting || self.is_busy() {
            return;
        }
        // Windows can't delete a file that is still open.
        self.player = None;
        self.deleting = true;
        let sidecar = self.engine.sidecar.clone();
        self._job = Some(cx.spawn_in(window, async move |this, cx| {
            let result = match sidecar.request::<SongsDelete>(&song) {
                Ok(pending) => pending.wait_async().await,
                Err(err) => Err(err),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.on_song_deleted(&song.name, result, window, cx)
            });
        }));
        cx.notify();
    }

    fn on_song_deleted(
        &mut self,
        name: &str,
        result: Result<SongsDeleteResult, vopre_sidecar::Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.deleting = false;
        let note = match result {
            Ok(SongsDeleteResult { kept }) => {
                self.job.clear_run();
                self.on_run_changed(cx);
                self.load_songs(window, cx);
                cx.emit(JobEvent::SongDeleted);
                if kept.is_empty() {
                    Notification::success(t!("job.delete.done", name = name).into_owned())
                } else {
                    Notification::info(
                        t!("job.delete.done_kept", name = name, count = kept.len()).into_owned(),
                    )
                }
            }
            Err(err) => {
                self.open_player(cx);
                let error = match err {
                    vopre_sidecar::Error::Rpc { message, .. } => message,
                    other => other.to_string(),
                };
                Notification::error(t!("job.delete.failed", error = error).into_owned())
            }
        };
        window.push_notification(note, cx);
        cx.notify();
    }
}

fn dialog_title(name: &str, cx: &App) -> impl IntoElement + use<> {
    h_flex()
        .gap_2()
        .child(Icon::new(IconName::TriangleAlert).text_color(cx.theme().danger))
        .child(Label::new(t!("job.delete.title", name = name).into_owned()))
}

fn dialog_body(dir: &Path, cache_size: &str) -> impl IntoElement + use<> {
    v_flex()
        .gap_2()
        .child(Label::new(t!("job.delete.body")))
        .child(Label::new(
            t!("job.delete.output", path = dir.display()).into_owned(),
        ))
        .child(Label::new(
            t!("job.delete.cache", size = cache_size).into_owned(),
        ))
        .child(Label::new(t!("job.delete.after")))
}
