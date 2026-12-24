//! What a job is made of: the `job.run` parameters a mode and the options become, the models they
//! need, and whether a step lacks one. The mode and the options are arguments, as the pages don't
//! all use the ones of the form.

use vopre_protocol::{
    JobMode, JobRunParams, LyricLanguage, LyricSettings, MidiSettings, ModelCatalog, SepMode,
    SepStep, Source,
};

use super::{JobModel, MissingModels, ModelRole};
use crate::settings::JobOptions;

/// The models a job with `params` uses, in download order (as `ModelCatalog::required_for`).
pub fn models_of(catalog: &ModelCatalog, params: &JobRunParams) -> Vec<(String, ModelRole)> {
    let mut out: Vec<(String, ModelRole)> = Vec::new();
    let mut push = |id: &str, role: ModelRole| {
        if !out.iter().any(|(x, _)| x == id) {
            out.push((id.to_string(), role));
        }
    };
    if !matches!(params.source, Source::Song { .. }) {
        for step in [SepStep::Vocals, SepStep::Karaoke] {
            let id = match (&params.custom_sep, step) {
                (Some(custom), SepStep::Vocals) => Some(custom.vocals.as_str()),
                (Some(custom), _) => Some(custom.karaoke.as_str()),
                (None, step) => catalog.preset_model(params.sep_mode, step),
            };
            if let Some(id) = id {
                push(id, ModelRole::Step(step));
            }
        }
    }
    let (run_main, run_backing) = (params.run_main_midi, params.run_backing_midi);
    if let Some(id) = &params.dereverb {
        push(id, ModelRole::Step(SepStep::Dereverb));
    }
    if run_main {
        let game = params.midi.game_model_size.as_str();
        for id in catalog.game_sizes.get(game).into_iter().flatten() {
            push(id, ModelRole::Transcription);
        }
    }
    if let Some(lyric) = &params.lyric {
        // Without the main MIDI the lyrics are only saved as text: no alignment models,
        // just the Japanese reading model when romaji is asked for and lyrics are pasted.
        let has_text = !lyric.reference_lyrics.trim().is_empty();
        let text_only_ja_romaji = !run_main
            && lyric.include_romanization
            && lyric.language == LyricLanguage::Ja
            && has_text;
        for id in catalog.lyric_required(lyric.language) {
            let role = match id {
                "lyric:tifa" => ModelRole::LyricAlign,
                "lyric:pinyin_asr" | "lyric:romaji_asr" => ModelRole::LyricAsr,
                "lyric:kashi_g2p" => ModelRole::LyricG2p,
                _ => ModelRole::LyricAlign,
            };
            if run_main || (text_only_ja_romaji && role == ModelRole::LyricG2p) {
                push(id, role);
            }
        }
    }
    for id in &catalog.shared {
        let include = match id.as_str() {
            "audio-separator:lists" => true,
            "dettato" => run_backing,
            _ => run_main || run_backing,
        };
        if !include {
            continue;
        }
        let role = match id.as_str() {
            "audio-separator:lists" => ModelRole::SepLists,
            "beat_this" => ModelRole::BeatDetection,
            "dettato" => ModelRole::HarmonyTranscription,
            _ => ModelRole::Shared,
        };
        push(id, role);
    }
    out
}

/// Whether a step is on but has no model. A processed song isn't separated again.
pub(super) fn lacks_model(
    catalog: &ModelCatalog,
    mode: JobMode,
    options: &JobOptions,
    from_song: bool,
) -> bool {
    let sep_unset = !from_song && options.sep_request(catalog).is_none();
    let derev_unset = mode == JobMode::Separate
        && options.effective_main_midi()
        && options.dereverb_request(catalog).is_none();
    sep_unset || derev_unset
}

impl JobModel {
    /// The parameters for `source`, without what only a new song takes: the official
    /// instrumental and the output folder.
    pub(super) fn params_for(
        &self,
        catalog: &ModelCatalog,
        mode: JobMode,
        options: &JobOptions,
        lyrics: &str,
        source: Source,
    ) -> JobRunParams {
        let o = options;
        // Start is blocked while a Custom step has no model, except when redoing MIDI,
        // which doesn't separate at all.
        let (sep_mode, custom_sep) = o.sep_request(catalog).unwrap_or((SepMode::Fast, None));
        let is_mmo = mode == JobMode::Mmo;
        let run_main = !is_mmo && o.effective_main_midi();
        let run_backing = !is_mmo && o.effective_backing_midi();
        // Lyrics also go without MIDI (then only 08_Lyrics.txt is written).
        let lyric = (!is_mmo && o.lyric_enabled).then(|| LyricSettings {
            enabled: true,
            language: o.lyric_language,
            include_romanization: o.lyric_romanization,
            reference_lyrics: lyrics.to_string(),
        });
        JobRunParams {
            mode,
            // Matching cached stems are always reused (the sidecar checks source and models).
            reuse_stem_cache: true,
            // Only a YouTube source has a video.
            keep_video: o.keep_video && matches!(source, Source::Url(_)),
            sep_mode,
            custom_sep,
            // Start is blocked while de-reverb is on with no model.
            dereverb: if run_main {
                o.dereverb_request(catalog).flatten()
            } else {
                None
            },
            run_main_midi: run_main,
            run_backing_midi: run_backing,
            mmo_backing_gain_db: o.mmo_backing_gain_db,
            mmo_format: o.mmo_format,
            use_gpu: self.use_gpu,
            gpu_limit_pct: self.gpu_limit_pct,
            inst_file: None,
            inst_url: None,
            output_dir: None,
            lyric,
            midi: MidiSettings {
                game_model_size: o.game().into(),
                auto_backing_voices: o.auto_harmony,
                backing_voices: o.harmony_voices,
                manual_bpm: o.bpm,
                remember_bpm: false,
                quantize_strength: o.quantize,
                quantize_mode: o.quantize_mode,
                quantize_grid: o.quantize_grid,
                export_formats: o.export_formats(),
            },
            source,
        }
    }

    /// The models a job with `params` needs that aren't downloaded, as of the last
    /// [`Self::refresh_models`].
    pub fn missing_for(&self, catalog: &ModelCatalog, params: &JobRunParams) -> MissingModels {
        let models = models_of(catalog, params);
        self.missing_among(catalog, models.iter().map(|(id, _)| id))
    }
}
