//! Texts for the form. Call them inside a closure, like `t!`.

use vopre_core::job::SourceError;
use vopre_core::settings::Tier;

use crate::t;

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

/// What a speed/quality tier trades off.
pub(super) fn tier_hint(tier: Tier) -> String {
    match tier {
        Tier::Fast => t!("job.tier.fast_hint"),
        Tier::Balanced => t!("job.tier.balanced_hint"),
        Tier::Quality => t!("job.tier.quality_hint"),
    }
}
