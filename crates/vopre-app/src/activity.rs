//! What the job screen and the model library are doing right now, so each can stop the other
//! from touching models in use: no job starts while the library downloads, and the library
//! doesn't download or delete while a job runs. Owned by the shell, one per running engine;
//! both views observe it.

use gpui_kit::Context;

#[derive(Debug, Default)]
pub struct Activity {
    job_busy: bool,
    library_busy: bool,
    /// Bumped whenever models were installed or deleted, so views re-check what is installed.
    models_revision: u64,
}

impl Activity {
    /// A job is downloading its models or processing.
    pub fn is_job_busy(&self) -> bool {
        self.job_busy
    }

    /// The model library is downloading or deleting models.
    pub fn is_library_busy(&self) -> bool {
        self.library_busy
    }

    pub fn models_revision(&self) -> u64 {
        self.models_revision
    }

    pub fn set_job_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        if self.job_busy != busy {
            self.job_busy = busy;
            cx.notify();
        }
    }

    pub fn set_library_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        if self.library_busy != busy {
            self.library_busy = busy;
            cx.notify();
        }
    }

    pub fn models_changed(&mut self, cx: &mut Context<Self>) {
        self.models_revision += 1;
        cx.notify();
    }
}
