//! What the controls do: options, songs, files.

use std::path::PathBuf;

use nsh_core::prelude::*;
use vopre_core::job::{InfoRequest, JobModel, SourceError, StartBlocker};
use vopre_core::settings::JobOptions;
use vopre_protocol::{Empty, SongsInfo, SongsList};

use super::{JobEvent, Screen};
use crate::services::{files, work};
use crate::shared::ModelState;
use crate::t;

/// The processed songs to choose from.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Songs {
    Loading,
    /// They are in `song_names`.
    Loaded,
    Failed(String),
}

impl Screen {
    // -- options ------------------------------------------------------------------------

    pub(super) fn update_options(self, edit: impl FnOnce(&mut JobOptions)) {
        if self.change(|model| model.edit_options(edit)) {
            let options = self.model.with(|model| model.options.clone());
            self.send(JobEvent::OptionsChanged(Box::new(options)));
        }
    }

    pub(super) fn set_compute(self, use_gpu: bool, gpu_limit_pct: u32) {
        if self.change(|model| model.set_compute(use_gpu, gpu_limit_pct)) {
            let gpu_limit_pct = self.model.with(|model| model.gpu_limit_pct);
            self.send(JobEvent::ComputeChanged {
                use_gpu,
                gpu_limit_pct,
            });
        }
    }

    // -- models -------------------------------------------------------------------------

    pub(super) fn refresh_models(self) {
        let engine = self.engine();
        self.change(|model| {
            model.refresh_models(engine.data(), &engine.catalog);
            true
        });
    }

    /// Check again whenever the library (or a download of ours) installed or deleted models.
    pub(super) fn follow_installed_models(self) {
        let seen = stored(untracked(|| self.activity.models_revision()));
        effect(move || {
            let revision = self.activity.models_revision();
            if seen.replace(revision) != revision {
                untracked(|| self.refresh_models());
            }
        });
    }

    /// Installed when all of `ids` are, else what downloading the missing ones costs. Tracked.
    pub(super) fn models_state<'a>(self, ids: impl IntoIterator<Item = &'a String>) -> ModelState {
        let engine = self.engine();
        let missing = self.read(|model| model.missing_among(&engine.catalog, ids));
        if missing.ids.is_empty() {
            ModelState::Installed
        } else {
            ModelState::Download {
                bytes: missing.bytes,
            }
        }
    }

    /// Why Start can't be pressed right now. Tracked.
    pub(super) fn start_blocker(self) -> Option<StartBlocker> {
        let library_busy = self.activity.is_library_busy();
        let engine = self.engine();
        self.read(|model| model.start_blocker(&engine.catalog, library_busy))
    }

    // -- songs --------------------------------------------------------------------------

    pub(super) fn request_songs(self) {
        let engine = self.engine();
        let task = work::spawn_in(self.scope, async move {
            let result = match engine.sidecar.request::<SongsList>(&Empty {}) {
                Ok(pending) => pending.wait_async().await,
                Err(err) => Err(err),
            };
            match result {
                Ok(list) => {
                    // The list is for redoing songs; those without cached stems can't be.
                    let songs = list.songs.into_iter().filter(|song| song.can_redo);
                    let names: Vec<String> = songs.map(|song| song.name).collect();
                    let kept = self
                        .song
                        .get_untracked()
                        .filter(|picked| names.contains(picked));
                    self.song.set(kept.or_else(|| names.first().cloned()));
                    self.song_names.set(names);
                    self.songs.set(Songs::Loaded);
                    self.load_saved(JobModel::songs_read);
                }
                Err(err) => self.songs.set(Songs::Failed(err.to_string())),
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
            self.change(|model| {
                request = transition(model, picked.as_deref());
                true
            });
            self.on_run_changed();
        });
        let Some(request) = request else {
            return;
        };
        let engine = self.engine();
        // Not cancelled by a newer one: the model ignores late answers.
        work::spawn_in(self.scope, async move {
            let result = match engine.sidecar.request::<SongsInfo>(&request.params) {
                Ok(pending) => pending.wait_async().await,
                Err(err) => Err(err),
            };
            if self.model.with(|model| model.finish_info(request, result)) {
                self.on_run_changed();
            }
        });
    }

    // -- source -------------------------------------------------------------------------

    pub(super) fn choose_file(self) {
        self.choose_audio(t!("job.source.choose_prompt"), JobModel::pick_file);
    }

    pub(super) fn choose_inst_file(self) {
        self.choose_audio(t!("job.source.inst_prompt"), JobModel::pick_inst_file);
    }

    fn choose_audio(
        self,
        prompt: String,
        pick: fn(&mut JobModel, PathBuf) -> Result<(), SourceError>,
    ) {
        work::spawn_in(self.scope, async move {
            if let Some(path) = files::pick_audio(prompt).await {
                let mut error = None;
                self.change(|model| {
                    error = pick(model, path).err();
                    true
                });
                self.source_error.set(error);
            }
        });
    }

    pub(super) fn choose_output_dir(self) {
        work::spawn_in(self.scope, async move {
            let prompt = t!("job.output_dir.pick_once_prompt");
            if let Some(dir) = files::pick_folder(prompt, None).await {
                self.set_output_dir_once(Some(dir));
            }
        });
    }

    pub(super) fn set_output_dir_once(self, dir: Option<PathBuf>) {
        self.change(|model| {
            model.output_dir_override = dir;
            true
        });
    }
}
