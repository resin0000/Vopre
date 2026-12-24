//! What the controls do: Start, and choosing files and folders.

use std::path::PathBuf;

use nsh_core::prelude::*;
use vopre_core::job::{JobForm, JobModel, SourceError, StartBlocker, StartPage};
use vopre_core::settings::MAX_BPM;
use vopre_protocol::{JobMode, JobRunParams};

use super::Create;
use crate::services::{files, work};
use crate::t;

impl Create {
    // -- start --------------------------------------------------------------------------

    /// What the user typed, for the logic in `vopre_core::job`. Tracked.
    pub(super) fn form(self) -> JobForm {
        JobForm {
            url: self.url.get(),
            inst_url: self.inst_url.get(),
            lyrics: self.lyrics.get(),
            ..JobForm::default()
        }
    }

    /// Something was typed that counts for the next job.
    pub(super) fn typed(self) {
        self.job.model.with(JobModel::form_changed);
    }

    /// Why Start on `page` can't be pressed right now. Tracked.
    pub(super) fn start_blocker(self, page: StartPage) -> Option<StartBlocker> {
        let library_busy = self.job.activity.is_library_busy();
        let engine = self.job.engine();
        // A redo also depends on the open song.
        self.job
            .read_all(|model| model.page_blocker(page, &engine.catalog, library_busy))
    }

    /// The parameters of the job of `page`, or what is wrong with its source. `None` while it
    /// can't start.
    fn params(self, page: StartPage) -> Option<Result<JobRunParams, SourceError>> {
        untracked(|| {
            if self.start_blocker(page).is_some() {
                return None;
            }
            let (engine, form) = (self.job.engine(), self.form());
            let params = self
                .job
                .model
                .with(|model| model.page_params(page, &engine.catalog, &form));
            Some(params)
        })
    }

    /// Start a new song.
    pub fn start(self, mode: JobMode) {
        match self.params(StartPage::Create(mode)) {
            None => {}
            Some(Err(err)) => self.source_error.set(Some(err)),
            Some(Ok(params)) => {
                self.job.start(params);
                // The button is off now and would take the focus with it.
                self.focus();
            }
        }
    }

    /// The job that Start on the Redo page makes of the open song. `None` while it can't start.
    pub fn redo_params(self, mode: JobMode) -> Option<JobRunParams> {
        self.params(StartPage::Redo(mode))?.ok()
    }

    // -- the tempo and the lyrics -------------------------------------------------------

    // The options are the same on all pages, but for these two: on the Redo pages they belong to
    // the open song.

    /// `None` while the box is empty, which counts as 0: automatic. Tracked.
    pub(super) fn bpm(self, page: StartPage) -> Option<f64> {
        match page {
            StartPage::Create(_) => self.bpm.get(),
            StartPage::Redo(_) => {
                let bpm = self
                    .job
                    .read(|model| model.redo_form().map(|redo| redo.bpm));
                bpm.filter(|bpm| *bpm > 0.0)
            }
        }
    }

    pub(super) fn set_bpm(self, page: StartPage, typed: Option<f64>) {
        let bpm = typed.unwrap_or(0.0).clamp(0.0, MAX_BPM);
        match page {
            StartPage::Create(_) => {
                self.bpm.set(typed);
                self.job.update_options(|o| o.bpm = bpm);
            }
            StartPage::Redo(_) => {
                self.job
                    .change(|model| model.edit_redo(|redo| redo.bpm = bpm));
            }
        }
    }

    /// Tracked.
    pub(super) fn lyrics(self, page: StartPage) -> String {
        match page {
            StartPage::Create(_) => self.lyrics.get(),
            StartPage::Redo(_) => {
                let lyrics = |model: &JobModel| Some(model.redo_form()?.lyrics.clone());
                self.job.read(lyrics).unwrap_or_default()
            }
        }
    }

    pub(super) fn set_lyrics(self, page: StartPage, text: &str) {
        match page {
            StartPage::Create(_) => {
                self.lyrics.set(text.to_owned());
                self.typed();
            }
            StartPage::Redo(_) => {
                self.job
                    .change(|model| model.edit_redo(|redo| redo.lyrics = text.to_owned()));
            }
        }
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
            model.form_changed();
            true
        });
    }
}
