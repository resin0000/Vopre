//! Downloads, one after the other, and deletes. How far a download is and how it ended is in the
//! bottom bar.

use nsh_core::prelude::*;
use vopre_core::library::{self, DownloadEvent, DownloadQueue, Enqueued, Library};
use vopre_core::model_query::Size;
use vopre_core::units;
use vopre_env::CancelToken;

use super::{DeleteFailed, Models};
use crate::services::work;
use crate::shared::preset_label;
use crate::t;
use crate::ui::{Confirm, confirm};

impl Models {
    // -- download -----------------------------------------------------------------------

    /// Tracked.
    pub(super) fn can_enqueue(self) -> bool {
        let job_busy = self.activity.is_job_busy();
        self.read(|library| library.can_enqueue(job_busy))
    }

    /// Download `id` now, or after those before it.
    pub(super) fn download(self, id: &str) {
        let job_busy = untracked(|| self.activity.is_job_busy());
        let started = self.change(|library| library.enqueue(id, job_busy));
        if let Enqueued::Start(queue, cancel) = started {
            self.delete_failed.set(None);
            self.run_download(queue, cancel);
        }
    }

    pub(super) fn remove_waiting(self, id: &str) {
        self.change(|library| library.remove_waiting(id));
    }

    fn run_download(self, queue: DownloadQueue, cancel: CancelToken) {
        self.activity.set_library_busy(true);
        self.running
            .with(|r| r.borrow_mut().download = Some(cancel.clone()));
        let engine = self.engine.get();
        work::run_with_progress(
            self.scope,
            move |report: &mut dyn FnMut(DownloadEvent)| {
                library::download_queue(engine.data(), &engine.catalog, &queue, &cancel, report)
            },
            move |batch| {
                if self.change(|library| library.on_download_events(batch)) {
                    self.activity.models_changed();
                }
            },
            move |result| self.on_download_done(result),
        );
    }

    fn on_download_done(self, result: Result<(), vopre_env::Error>) {
        self.running.with(|r| r.borrow_mut().download = None);
        self.on_download_end.with(|ended| ended());
        self.change(|library| library.finish_download(result));
        self.refresh_installed();
        // Those added as it ended. No job can start in between: the library stays busy.
        match self.change(Library::next_download) {
            Some((queue, cancel)) => self.run_download(queue, cancel),
            None => self.finish_modifying(),
        }
    }

    /// The models are free again. Everyone, this screen too, checks what is installed now.
    fn finish_modifying(self) {
        self.activity.set_library_busy(false);
        self.activity.models_changed();
    }

    /// Stops the current model and forgets those that wait.
    pub fn cancel_download(self) {
        self.change(Library::cancel_download);
    }

    /// Put away how the last download ended.
    pub fn dismiss_outcome(self) {
        self.change(Library::dismiss_outcome);
    }

    // -- delete -------------------------------------------------------------------------

    /// Tracked.
    pub(super) fn can_delete(self) -> bool {
        let job_busy = self.activity.is_job_busy();
        self.read(|library| library.can_modify(job_busy))
    }

    pub(super) fn confirm_delete(self, id: String) {
        if !untracked(|| self.can_delete()) {
            return;
        }
        let engine = self.engine.get();
        let bytes = self
            .installed
            .with_untracked(|all| all.iter().find(|one| one.id == id).map(|one| one.bytes));
        let (known, preset) = untracked(|| {
            self.read(|library| {
                let preset = library.row(&id).and_then(|r| r.presets.first().copied());
                (library.sizes.get(&id).copied(), preset)
            })
        });
        let bytes = match known {
            Some(Size::Known(bytes)) => Some(bytes),
            _ => bytes,
        };
        let size = bytes.map_or_else(|| t!("models.size.unknown"), units::bytes);
        let mut body = if engine.catalog.separators.contains_key(&id) {
            t!("models.delete.body", size = size)
        } else {
            t!("models.delete.body_used", size = size)
        };
        if let Some(preset) = preset {
            body.push('\n');
            body.push_str(&t!(
                "models.delete.preset_note",
                preset = preset_label(preset)
            ));
        }
        confirm(
            self.scope,
            Confirm {
                title: t!(
                    "models.delete.title",
                    name = engine.catalog.display_name(&id)
                ),
                body,
                action: t!("models.delete.confirm"),
                keep: None,
                danger: true,
            },
            move || self.delete(id),
        );
    }

    fn delete(self, id: String) {
        let job_busy = untracked(|| self.activity.is_job_busy());
        if !self.change(|library| library.begin_delete(&id, job_busy)) {
            return;
        }
        self.delete_failed.set(None);
        self.activity.set_library_busy(true);
        let engine = self.engine.get();
        let name = engine.catalog.display_name(&id).to_owned();
        work::run(
            self.scope,
            move || vopre_env::delete_model(engine.data(), &engine.catalog, &id),
            move |result| {
                self.change(|library| library.deleting = None);
                if let Err(err) = result {
                    log::warn!("deleting a model failed: {err}");
                    self.delete_failed.set(Some(DeleteFailed {
                        name,
                        detail: err.to_string(),
                    }));
                }
                self.finish_modifying();
            },
        );
    }
}
