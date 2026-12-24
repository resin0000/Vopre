//! Texts for what the model reports. Call them inside a closure, like `t!`.

use vopre_core::job::{JobError, StartBlocker};

use crate::{i18n, t};

pub(super) fn job_error(err: &JobError) -> String {
    match err {
        JobError::Download { .. } => t!("job.download_failed"),
        JobError::ModelsMissing => t!("job.models_missing"),
        JobError::Busy => t!("job.busy"),
        JobError::EngineExited => t!("job.engine_exited"),
        JobError::Explained { messages, .. } => messages.get(i18n::language()).to_owned(),
        JobError::Engine { message, .. } => message.clone(),
    }
}

pub fn start_blocker(blocker: StartBlocker) -> String {
    match blocker {
        StartBlocker::LibraryBusy => t!("job.blocked_by_library"),
        StartBlocker::NeedModel => t!("job.need_model"),
        // Only `JobModel::page_blocker` gives these, which no screen asks yet.
        StartBlocker::EngineStopped
        | StartBlocker::JobRunning
        | StartBlocker::Deleting
        | StartBlocker::CleaningCache
        | StartBlocker::SongNotRead
        | StartBlocker::StemsGone
        | StartBlocker::MidiOff
        | StartBlocker::NothingToRedo => String::new(),
    }
}
