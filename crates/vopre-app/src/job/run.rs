//! A job from Start to its end: download the missing models, run, cancel, and what follows.

use std::time::{Duration, Instant};

use nsh_core::prelude::*;
use vopre_core::engine::Engine;
use vopre_core::job::Cancel;
use vopre_protocol::{JobResult, JobRun, JobRunParams};

use super::status::Phase;
use super::{JobEvent, JobHandle, RunChange};
use crate::services::{sound, work};
use crate::t;
use crate::ui::{Confirm, confirm_while, confirming};

impl JobHandle {
    /// Run the job, after downloading the models it needs that are missing.
    pub fn run_with_models(self, params: JobRunParams) {
        let engine = self.engine();
        self.refresh_models();
        let missing = self
            .model
            .with(|model| model.missing_for(&engine.catalog, &params).ids);
        if missing.is_empty() {
            self.run_job(params, false);
        } else {
            self.download_then_run(missing, params);
        }
    }

    fn download_then_run(self, ids: Vec<String>, params: JobRunParams) {
        let cancel = self.model.with(|model| model.begin_download(ids.clone()));
        // Not from the model: it is gone when the screen's cleanups run.
        let stop = cancel.clone();
        self.scope.run(|| cleanup(move || stop.cancel()));
        self.on_run_changed();
        let engine = self.engine();
        let task = work::run_with_progress(
            self.scope,
            move |report| Engine::download(engine.data(), &engine.catalog, &ids, &cancel, report),
            move |batch| {
                self.model.with(|model| model.on_download_progress(batch));
                self.touch_run();
            },
            move |result| {
                self.refresh_models();
                // The library shows what is installed too.
                self.activity.models_changed();
                match result {
                    Ok(()) => self.run_job(params, true),
                    Err(err) => {
                        self.model.with(|model| model.download_failed(err));
                        self.on_job_ended();
                    }
                }
            },
        );
        self.task.replace(Some(task));
    }

    fn run_job(self, params: JobRunParams, after_download: bool) {
        let pending = match self.engine().sidecar.request::<JobRun>(&params) {
            Ok(pending) => pending,
            Err(err) => {
                self.model.with(|model| model.request_failed(&err));
                self.on_job_ended();
                return;
            }
        };
        self.model
            .with(|model| model.begin_run(pending.id(), &params, Instant::now()));
        self.on_run_changed();
        self.show_error_detail.set(false);
        let task = work::spawn_in(self.scope, async move {
            let result = pending.wait_async().await;
            self.on_job_done(result, params, after_download);
        });
        self.task.replace(Some(task));
        self.stop_ticker();
        // Also refreshes the elapsed time.
        let ticker = work::every(self.scope, Duration::from_secs(1), move || {
            if self.model.with(|model| model.tick()) {
                self.touch_run();
            }
        });
        self.ticker.replace(Some(ticker));
    }

    fn on_job_done(
        self,
        result: Result<JobResult, vopre_sidecar::Error>,
        params: JobRunParams,
        after_download: bool,
    ) {
        self.stop_ticker();
        let missing = self
            .model
            .with(|model| model.finish_run(result, after_download, Instant::now()));
        if let Some(missing) = missing {
            self.download_then_run(missing, params);
            return;
        }
        self.on_job_ended();
        if self.phase.get_untracked() == Phase::Done {
            self.refresh_models();
        }
    }

    /// A job ended, however it did: play the cue, tell the shell, and read the songs again. Once
    /// per job.
    pub(super) fn on_job_ended(self) {
        self.on_run_changed();
        let sound = self.model.with(|model| model.options.sound);
        let cue = match self.phase.get_untracked() {
            Phase::Done => Some(sound::Cue::Done),
            Phase::Failed => Some(sound::Cue::Failed),
            _ => None,
        };
        if let Some(cue) = cue {
            if sound {
                sound::play(cue);
            }
            self.send(JobEvent::Ended);
        }
        // Even a cancelled job may have written a song's files.
        self.tell(RunChange::Ended);
    }

    pub(super) fn stop_ticker(self) {
        if let Some(ticker) = self.ticker.replace(None) {
            ticker.cancel();
        }
    }

    /// Escape or the Cancel button. Asks first when a job runs, which has work to lose; a download
    /// goes on from the finished files. The question is about this one job: it goes when the job
    /// ends.
    pub fn request_cancel(self) {
        if untracked(confirming) {
            return;
        }
        let Some(id) = self.model.with(|model| model.running_request()) else {
            self.cancel();
            return;
        };
        let question = move || {
            let runs = self.read_run(|model| model.running_request() == Some(id));
            runs.then(|| Confirm {
                title: t!("job.confirm_cancel.title"),
                body: t!("job.confirm_cancel.body"),
                action: t!("job.confirm_cancel.action"),
                keep: Some(t!("job.confirm_cancel.keep")),
                danger: true,
            })
        };
        confirm_while(self.scope, question, move || self.cancel());
    }

    fn cancel(self) {
        match self.model.with(|model| model.cancel()) {
            Cancel::Nothing => return,
            Cancel::Download => {}
            Cancel::Request(id) => {
                if let Err(err) = self.engine().sidecar.cancel(id) {
                    log::warn!("cancel failed: {err}");
                }
            }
        }
        self.touch_run();
    }

    /// The run, the saved song or a deletion got into a new state: show it, have the player play
    /// the song in view, and tell the shell whether a job is using models now.
    pub fn on_run_changed(self) {
        let (phase, busy, free) = self
            .model
            .with(|model| (Phase::of(model.run()), model.is_busy(), model.is_free()));
        batch(|| {
            self.tell(RunChange::State);
            self.phase.set(phase);
            self.busy.set(busy);
            self.source_locked.set(!free);
            self.touch_run();
            self.activity.set_job_busy(busy);
        });
    }
}
