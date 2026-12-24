//! The list of processed songs, the choice of one, and reading the picked one.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::{InfoRequest, JobModel, SourceKind};
use vopre_protocol::{Empty, SongsInfo, SongsList};

use super::{Songs, SongsEvent};
use crate::services::work;
use crate::t;
use crate::ui::{
    Icon, danger_color, icon_button, label, muted, rem, row, select, spinner, with_placeholder,
};

/// How far reading the list got.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum List {
    Loading,
    /// The songs are in `song_names`.
    Loaded,
    Failed(String),
}

impl Songs {
    /// Read the list again (also when the cache was cleared).
    pub fn load_songs(self) {
        self.songs.set(List::Loading);
        self.request_songs();
    }

    /// Read the songs again after a job or a deletion. Not from an engine that is gone: the list
    /// would only turn into an error, and the one that replaces it reads its own.
    pub(super) fn reload_songs(self) {
        if self.job.engine().sidecar.is_alive() {
            self.load_songs();
        }
    }

    pub(super) fn request_songs(self) {
        let engine = self.job.engine();
        let task = work::spawn_in(self.job.scope, async move {
            let result = match engine.sidecar.request::<SongsList>(&Empty {}) {
                Ok(pending) => pending.wait_async().await,
                Err(err) => Err(err),
            };
            match result {
                Ok(list) => {
                    // The list is for redoing songs; those without cached stems can't be.
                    let songs = list.songs.into_iter().filter(|song| song.can_redo);
                    let names: Vec<String> = songs.map(|song| song.name).collect();
                    let open = self.is_open.get();
                    if open
                        && !self
                            .song
                            .with_untracked(|song| song.iter().any(|s| names.contains(s)))
                    {
                        self.send(SongsEvent::Gone);
                    }
                    let kept = self
                        .song
                        .get_untracked()
                        .filter(|picked| names.contains(picked));
                    self.song.set(kept.or_else(|| names.first().cloned()));
                    self.song_names.set(names);
                    self.songs.set(List::Loaded);
                    self.load_saved(JobModel::songs_read);
                }
                Err(err) => self.songs.set(List::Failed(err.to_string())),
            }
        });
        // Only the newest answer counts.
        if let Some(old) = self.songs_task.replace(Some(task)) {
            old.cancel();
        }
    }

    /// Refresh, by the list: also the way back from how a job ended to the picked song.
    pub(super) fn refresh_songs(self) {
        self.load_songs();
        self.load_saved(JobModel::show_saved);
    }

    /// Run a transition of `vopre_core::job::saved` with the picked song, show what it changed,
    /// and ask the engine about the song when it says so.
    pub(super) fn load_saved(
        self,
        transition: impl FnOnce(&mut JobModel, Option<&str>) -> Option<InfoRequest>,
    ) {
        let picked = self.song.get_untracked();
        let mut request = None;
        batch(|| {
            self.job.change(|model| {
                request = transition(model, picked.as_deref());
                true
            });
            self.job.on_run_changed();
        });
        let Some(request) = request else {
            return;
        };
        let engine = self.job.engine();
        // Not cancelled by a newer one: the model ignores late answers.
        work::spawn_in(self.job.scope, async move {
            let result = match engine.sidecar.request::<SongsInfo>(&request.params) {
                Ok(pending) => pending.wait_async().await,
                Err(err) => Err(err),
            };
            if self
                .job
                .model
                .with(|model| model.finish_info(request, result))
            {
                self.job.on_run_changed();
            }
        });
    }

    /// Another kind of source was chosen: show or hide the picked song.
    pub fn set_source_kind(self, kind: SourceKind) {
        self.load_saved(|model, picked| model.set_source_kind(kind, picked));
    }

    /// The choice of a processed song; `on_pick` runs when the user picks one.
    pub fn song_choice(self, on_pick: impl Fn() + Copy + 'static) -> View {
        row()
            .min_h(rem(2.0))
            .child(view().flex_1().min_w_0().child(dynamic(move || {
                match self.songs.get() {
                    List::Loading => row()
                        .child(spinner(0.875))
                        .child(label(|| t!("job.songs.loading")))
                        .into_element(),
                    List::Failed(error) => {
                        label(move || t!("job.songs.failed", error = error.as_str()))
                            .text_color(danger_color)
                            .into_element()
                    }
                    List::Loaded if self.song_names.with(Vec::is_empty) => {
                        label(|| t!("job.songs.empty"))
                            .text_color(|| theme().muted_foreground)
                            .into_element()
                    }
                    List::Loaded => with_placeholder(
                        select(
                            || t!("job.source.song"),
                            self.song,
                            move || {
                                let all = self.song_names.get().into_iter();
                                all.map(|name| (name.clone(), name)).collect()
                            },
                            self.job.source_locked,
                            move |song| {
                                self.song.set(Some(song));
                                on_pick();
                                self.load_saved(JobModel::show_saved);
                            },
                        ),
                        move || self.song.with(Option::is_none),
                        || muted(|| t!("job.songs.choose")),
                    )
                    .into_element(),
                }
            })))
            .child(
                icon_button(|| Icon::RefreshCw, || t!("job.songs.refresh"))
                    .small()
                    .disabled(self.job.source_locked)
                    .on_press(move || self.refresh_songs()),
            )
    }
}
