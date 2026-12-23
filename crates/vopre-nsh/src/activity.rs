//! What the job screen and the model library are doing right now, so each can stop the other
//! from touching models in use: no job starts while the library downloads, and the library
//! doesn't download or delete while a job runs. The shell makes one per running engine and gives
//! it to the screens; reading it in a binding or an effect follows it.

use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub struct Activity {
    job_busy: Signal<bool>,
    library_busy: Signal<bool>,
    models_revision: Signal<u64>,
}

impl Activity {
    pub fn new() -> Self {
        Self {
            job_busy: signal(false),
            library_busy: signal(false),
            models_revision: signal(0),
        }
    }

    /// A job is downloading its models or processing.
    pub fn is_job_busy(self) -> bool {
        self.job_busy.get()
    }

    /// The model library is downloading or deleting models.
    pub fn is_library_busy(self) -> bool {
        self.library_busy.get()
    }

    /// Goes up whenever models were installed or deleted: re-check what is installed.
    pub fn models_revision(self) -> u64 {
        self.models_revision.get()
    }

    pub fn set_job_busy(self, busy: bool) {
        self.job_busy.set(busy);
    }

    pub fn set_library_busy(self, busy: bool) {
        self.library_busy.set(busy);
    }

    pub fn models_changed(self) {
        self.models_revision.update(|n| *n += 1);
    }
}
