//! Names of things several screens mention. Call them inside a closure, like `t!`.

use vopre_core::job::ModelRole;
use vopre_core::settings::Tier;
use vopre_protocol::{Language, SepMode, SepStep};

use crate::t;

/// Each language in its own words, so it can be found from any other.
pub fn language_name(language: Language) -> &'static str {
    match language {
        Language::ZhTw => "繁體中文",
        Language::ZhCn => "简体中文",
        Language::En => "English",
        Language::Ja => "日本語",
        Language::Ko => "한국어",
    }
}

/// What a job uses a model for, as "Models for this job" and Settings call it.
pub fn role_label(role: ModelRole) -> String {
    match role {
        ModelRole::Step(SepStep::Vocals) => t!("job.models.role.vocals"),
        ModelRole::Step(SepStep::Karaoke) => t!("job.models.role.karaoke"),
        ModelRole::Step(SepStep::Dereverb) => t!("job.models.role.dereverb"),
        ModelRole::Transcription => t!("job.models.role.transcription"),
        ModelRole::HarmonyTranscription => t!("job.models.role.harmony"),
        ModelRole::BeatDetection => t!("job.models.role.beat"),
        ModelRole::SepLists => t!("job.models.role.lists"),
        ModelRole::LyricAlign => t!("job.models.role.lyric_align"),
        ModelRole::LyricAsr => t!("job.models.role.lyric_asr"),
        ModelRole::LyricG2p => t!("job.models.role.lyric_g2p"),
        ModelRole::Duet => t!("job.models.role.duet"),
        ModelRole::Shared => t!("job.models.role.shared"),
    }
}

/// A separation step, worded like the model library's step filter.
pub fn step_label(step: SepStep) -> String {
    match step {
        SepStep::Vocals => t!("models.step.vocals"),
        SepStep::Karaoke => t!("models.step.karaoke"),
        SepStep::Dereverb => t!("models.step.dereverb"),
    }
}

/// The separation preset a model belongs to, in the model library and Settings.
pub fn preset_label(mode: SepMode) -> String {
    match mode {
        SepMode::Quality => t!("models.preset.quality"),
        SepMode::Balanced => t!("models.preset.balanced"),
        _ => t!("models.preset.fast"),
    }
}

pub fn tier_label(tier: Tier) -> String {
    match tier {
        Tier::Fast => t!("job.tier.fast"),
        Tier::Balanced => t!("job.tier.balanced"),
        Tier::Quality => t!("job.tier.quality"),
    }
}
