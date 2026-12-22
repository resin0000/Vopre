//! The part of Vopre's `stage_text.rs` the job screen needs. That file uses rust-i18n's `t!`,
//! which reads another store than nsh's, so it can't be shared as it is.

use nsh_core::t;
use vopre_protocol::Stage;

/// Used by `job_steps.rs`.
pub const STAGES: [Stage; 11] = [
    Stage::ProbeSource,
    Stage::PrepareAudio,
    Stage::SepVocals,
    Stage::SepKaraoke,
    Stage::Dereverb,
    Stage::BeatGrid,
    Stage::AnalyzeKey,
    Stage::PadStems,
    Stage::MainMidi,
    Stage::BackingMidi,
    Stage::Export,
];

pub fn label(stage: Stage) -> String {
    let key = match stage {
        Stage::ProbeSource => "probe_source",
        Stage::PrepareAudio => "prepare_audio",
        Stage::SepVocals => "sep_vocals",
        Stage::SepKaraoke => "sep_karaoke",
        Stage::Dereverb => "dereverb",
        Stage::BeatGrid => "beat_grid",
        Stage::AnalyzeKey => "analyze_key",
        Stage::PadStems => "pad_stems",
        Stage::MainMidi => "main_midi",
        Stage::BackingMidi => "backing_midi",
        Stage::MixMmo => "mix_mmo",
        Stage::Export => "export",
        Stage::Unknown => "unknown",
    };
    t!(&format!("stage.{key}"))
}
