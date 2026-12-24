//! What the controls do, starting a job, and choosing files and folders.

use std::path::PathBuf;
use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::job::{JobForm, JobModel, SourceError, StartBlocker, StartPage};
use vopre_core::settings::MAX_BPM;
use vopre_protocol::{JobMode, JobRunParams, SepStep};

use super::{Create, Field};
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
            ..JobForm::default()
        }
    }

    /// Something is being typed that counts for the next job. Call it before the signal is set:
    /// whoever reads that reads the model too.
    pub(super) fn typed(self) {
        self.job.model.with(JobModel::form_changed);
    }

    /// Why Start on `page` can't be pressed right now. Tracked.
    fn start_blocker(self, page: StartPage) -> Option<StartBlocker> {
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

    /// Start a new song. `false` when it can't start; a problem with the source shows then.
    pub fn start(self, mode: JobMode) -> bool {
        match self.params(StartPage::Create(mode)) {
            None => false,
            Some(Err(err)) => {
                self.show_source_error(err);
                false
            }
            Some(Ok(params)) => self.job.start(params),
        }
    }

    /// [`Self::start`] from the keyboard, wherever the focus is.
    pub fn submit(self, mode: JobMode) {
        if self.start(mode) {
            // What had the focus may be off now.
            self.focus();
        }
    }

    /// Scroll to what is wrong with the source, and have it take the focus.
    fn show_source_error(self, err: SourceError) {
        let (field, control) = match err {
            SourceError::NeedUrl | SourceError::BadUrl => (Field::Song, self.url_box),
            SourceError::InstBadUrl => (Field::Instrumental, self.inst_url_box),
            SourceError::InstFileGone => (Field::Instrumental, self.inst_button),
            _ => (Field::Song, self.file_button),
        };
        self.source_error.set(Some((field, err)));
        // The source comes first in the form.
        self.form.scroll_to_offset(px(0.0), false);
        work::after(self.job.scope, Duration::ZERO, move || control.focus());
    }

    /// On the page "Choose models" of `page`, which may only be made in this update: go to the
    /// first step without a model, or to the switch that lets one be chosen.
    pub fn show_missing_model(self, page: StartPage) {
        let engine = self.job.engine();
        let missing = untracked(|| {
            let steps = self.manual_steps(page).iter();
            self.job.option(|o| {
                steps
                    .filter(|step| **step != SepStep::Dereverb || o.dereverb_on())
                    .find(|step| o.sep_model(&engine.catalog, **step).is_none())
                    .copied()
                    .filter(|_| o.is_manual())
            })
        });
        let control = missing.map_or(self.manual_switch, |step| self.step_button(step));
        // Not `work::after`: its timers run before the page is there, the bar's among them, which gives
        // the focus of its link to the window.
        let scope = self.job.scope;
        scope.run(|| after_answer(move || control.focus()));
    }

    /// The "Change…" button of a step.
    pub(super) fn step_button(self, step: SepStep) -> ElementRef {
        let at = SepStep::ALL.iter().position(|each| *each == step);
        self.step_buttons[at.unwrap_or_default()]
    }

    /// The job that Start on the Redo page makes of the open song. `None` while it can't start.
    pub fn redo_params(self, mode: JobMode) -> Option<JobRunParams> {
        self.params(StartPage::Redo(mode))?.ok()
    }

    // -- the tempo and the lyrics -------------------------------------------------------

    // The options are the same on all pages, but for these two: on the Redo pages they belong to
    // the open song.

    /// `None` while it is 0: automatic. Tracked.
    pub(super) fn bpm(self, page: StartPage) -> Option<f64> {
        let bpm = self.job.read(|model| match page {
            StartPage::Create(_) => Some(model.options.bpm),
            StartPage::Redo(_) => model.redo_form().map(|redo| redo.bpm),
        });
        bpm.filter(|bpm| *bpm > 0.0)
    }

    pub(super) fn set_bpm(self, page: StartPage, typed: Option<f64>) {
        let bpm = typed.unwrap_or(0.0).clamp(0.0, MAX_BPM);
        match page {
            StartPage::Create(_) => self.job.update_options(|o| o.bpm = bpm),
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
                self.typed();
                self.lyrics.set(text.to_owned());
            }
            StartPage::Redo(_) => {
                self.job
                    .change(|model| model.edit_redo(|redo| redo.lyrics = text.to_owned()));
            }
        }
    }

    // -- source -------------------------------------------------------------------------

    pub(super) fn choose_file(self) {
        let prompt = t!("job.source.choose_prompt");
        self.choose_audio(Field::Song, prompt, JobModel::pick_file);
    }

    pub(super) fn choose_inst_file(self) {
        let prompt = t!("job.source.inst_prompt");
        self.choose_audio(Field::Instrumental, prompt, JobModel::pick_inst_file);
    }

    fn choose_audio(
        self,
        field: Field,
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
                self.source_error.set(error.map(|error| (field, error)));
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
