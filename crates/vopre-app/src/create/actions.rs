//! What the controls do: Start, and choosing files and folders.

use std::path::PathBuf;

use nsh_core::prelude::*;
use vopre_core::job::{JobForm, JobModel, SourceError, StartBlocker};

use super::Create;
use crate::services::{files, work};
use crate::t;

impl Create {
    // -- start --------------------------------------------------------------------------

    /// What the user typed, for the logic in `vopre_core::job`. Tracked.
    pub fn form(self) -> JobForm {
        JobForm {
            url: self.url.get(),
            inst_url: self.inst_url.get(),
            lyrics: self.lyrics.get(),
            song: self.picked_song.get(),
        }
    }

    /// Why Start can't be pressed right now. Tracked.
    pub(super) fn start_blocker(self) -> Option<StartBlocker> {
        let library_busy = self.job.activity.is_library_busy();
        let engine = self.job.engine();
        self.job
            .read(|model| model.start_blocker(&engine.catalog, library_busy))
    }

    pub fn start(self) {
        untracked(|| {
            let blocked = self
                .job
                .model
                .with(|model| model.is_busy() || model.is_deleting());
            if blocked || self.start_blocker().is_some() {
                return;
            }
            let (engine, form) = (self.job.engine(), self.form());
            let params = self
                .job
                .model
                .with(|model| model.checked_params(&engine.catalog, &form));
            let params = match params {
                Ok(params) => params,
                Err(err) => {
                    self.source_error.set(Some(err));
                    return;
                }
            };
            self.job.run_with_models(params);
            // The button is off now and would take the focus with it.
            self.focus();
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
        work::spawn_in(self.job.scope, async move {
            if let Some(path) = files::pick_audio(prompt).await {
                let mut error = None;
                self.job.change(|model| {
                    error = pick(model, path).err();
                    true
                });
                self.source_error.set(error);
            }
        });
    }

    pub(super) fn choose_output_dir(self) {
        work::spawn_in(self.job.scope, async move {
            let prompt = t!("job.output_dir.pick_once_prompt");
            if let Some(dir) = files::pick_folder(prompt, None).await {
                self.set_output_dir_once(Some(dir));
            }
        });
    }

    pub(super) fn set_output_dir_once(self, dir: Option<PathBuf>) {
        self.job.change(|model| {
            model.output_dir_override = dir;
            true
        });
    }
}
