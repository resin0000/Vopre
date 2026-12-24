//! Texts for what the model reports. Call them inside a closure, like `t!`.

use vopre_core::job::{JobError, SourceError, StartBlocker};
use vopre_core::settings::Tier;
use vopre_protocol::{DeviceInfo, DeviceStatus};

use crate::{i18n, t};

pub(super) fn source_error(err: SourceError) -> String {
    match err {
        SourceError::NeedFile => t!("job.source.need_file"),
        SourceError::FileGone => t!("job.source.file_gone"),
        SourceError::NeedUrl => t!("job.source.need_url"),
        SourceError::BadUrl => t!("job.source.bad_url"),
        SourceError::NeedSong => t!("job.source.need_song"),
        SourceError::InstBadUrl => t!("job.source.inst_bad_url"),
        SourceError::Unsupported => t!("job.source.unsupported"),
    }
}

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

pub(super) fn start_blocker(blocker: StartBlocker) -> String {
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

/// What a speed/quality tier trades off.
pub(super) fn tier_hint(tier: Tier) -> String {
    match tier {
        Tier::Fast => t!("job.tier.fast_hint"),
        Tier::Balanced => t!("job.tier.balanced_hint"),
        Tier::Quality => t!("job.tier.quality_hint"),
    }
}

/// One line about the compute device.
pub(super) fn device(device: &DeviceInfo) -> String {
    let name = |fallback: &str| device.gpu_name.clone().unwrap_or(fallback.to_owned());
    match device.status {
        DeviceStatus::Cuda => t!("device.cuda", name = name("NVIDIA")),
        DeviceStatus::Mps => t!("device.mps", name = name("Apple GPU")),
        DeviceStatus::CpuBuild => t!("device.cpu_build"),
        DeviceStatus::NoGpu => t!("device.no_gpu"),
        DeviceStatus::Unknown => t!("device.unknown"),
    }
}
