//! Texts for the form. Call them inside a closure, like `t!`.

use vopre_core::job::SourceError;
use vopre_core::settings::Tier;
use vopre_core::units;

use crate::shared::{ModelRow, ModelState};
use crate::t;

pub(super) fn source_error(err: SourceError) -> String {
    match err {
        SourceError::NeedFile => t!("job.source.need_file"),
        SourceError::FileGone => t!("job.source.file_gone"),
        SourceError::NeedUrl => t!("job.source.need_url"),
        SourceError::BadUrl => t!("job.source.bad_url"),
        SourceError::NeedSong => t!("job.source.need_song"),
        SourceError::InstBadUrl => t!("job.source.inst_bad_url"),
        SourceError::InstFileGone => t!("create.instrumental.gone"),
        SourceError::Unsupported => t!("job.source.unsupported"),
    }
}

/// What a speed/quality tier trades off; `None`: the models are chosen by hand.
pub(super) fn level_hint(level: Option<Tier>) -> String {
    match level {
        Some(Tier::Fast) => t!("job.tier.fast_hint"),
        Some(Tier::Balanced) => t!("job.tier.balanced_hint"),
        Some(Tier::Quality) => t!("job.tier.quality_hint"),
        None => t!("create.models.custom_hint"),
    }
}

/// How much of `models` has to be downloaded before the job.
pub(super) fn to_download(models: &[ModelRow]) -> String {
    match missing_bytes(models) {
        None => t!("job.models.all_installed"),
        Some(0) => t!("job.models.to_download_unknown"),
        Some(bytes) => t!("job.models.to_download", size = units::bytes(bytes)),
    }
}

/// `None` when all are there, 0 when no size is known.
fn missing_bytes(models: &[ModelRow]) -> Option<u64> {
    let missing = models.iter().filter_map(|model| match model.state {
        ModelState::Download { bytes } => Some(bytes),
        ModelState::Installed => None,
    });
    missing.reduce(|all, bytes| all + bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_models_add_up() {
        let bytes = |states: &[ModelState]| {
            let models = states.iter().map(|state| ModelRow {
                name: "a".into(),
                role: None,
                state: *state,
            });
            missing_bytes(&models.collect::<Vec<_>>())
        };
        let download = |bytes| ModelState::Download { bytes };
        assert_eq!(bytes(&[]), None);
        assert_eq!(bytes(&[ModelState::Installed]), None);
        assert_eq!(bytes(&[ModelState::Installed, download(0)]), Some(0));
        assert_eq!(bytes(&[download(0), download(20), download(4)]), Some(24));
    }
}
