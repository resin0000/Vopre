//! Display text for processing stages: a fixed label plus a playful line that changes every
//! few seconds (`locales/progress.yml`, 50 lines per stage and language).

use rust_i18n::t;
use vopre_core::stages::key;
use vopre_protocol::Stage;

/// Short label, e.g. "Separating vocals".
pub fn label(stage: Stage) -> String {
    t!(format!("stage.{}", key(stage))).into_owned()
}

/// Line `n` (1-based) of the stage's rotating messages.
pub fn message(stage: Stage, n: u32) -> Option<String> {
    if stage == Stage::Unknown {
        return None;
    }
    let progress_key = match stage {
        Stage::MixMmo | Stage::Video => "export",
        _ => key(stage),
    };
    Some(t!(format!("progress.{progress_key}.{n}")).into_owned())
}
