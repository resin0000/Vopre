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
        StartBlocker::EngineStopped => t!("job.blocked.engine_stopped"),
        StartBlocker::JobRunning => t!("job.blocked.job_running"),
        StartBlocker::Deleting => t!("job.blocked.deleting"),
        StartBlocker::CleaningCache => t!("job.blocked.cleaning"),
        StartBlocker::SongNotRead => t!("job.blocked.song_not_read"),
        StartBlocker::StemsGone => t!("job.blocked.stems_gone"),
        StartBlocker::MidiOff => t!("job.blocked.midi_off"),
        StartBlocker::NothingToRedo => t!("job.blocked.nothing_to_redo"),
    }
}
