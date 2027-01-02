//! What a job is made of: the `job.run` parameters a mode and the options become, the models they
//! need, and whether a step lacks one. The mode and the options are arguments, as the pages don't
//! all use the ones of the form.

use vopre_protocol::{
    JobMode, JobRunParams, LyricSettings, MidiSettings, ModelCatalog, SepMode, Source,
};

use super::{JobModel, MissingModels, ModelRole};
use crate::settings::JobOptions;

/// The models a job with `params` uses, in download order (as `ModelCatalog::required_for_job`).
pub(super) fn models_of(catalog: &ModelCatalog, params: &JobRunParams) -> Vec<(String, ModelRole)> {
    catalog
        .required_for_job(params)
        .into_iter()
        .map(|(id, role)| (id.to_string(), role.into()))
        .collect()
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
            // A processed song isn't separated again, and a backing track has no singers.
            duet: o
                .duet
                .filter(|_| !is_mmo && !matches!(source, Source::Song { .. })),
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
                game_model_size: o.game(),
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

#[cfg(test)]
mod tests {
    use vopre_protocol::{DuetMode, LyricLanguage};

    use super::super::open::tests::{opened, song};
    use super::super::tests::{catalog, model, url_form};
    use super::super::{JobForm, StartPage};
    use super::*;

    /// What a page lists is what its job needs, and nothing else is found missing at Start.
    #[test]
    fn the_parameters_need_the_models_the_page_shows() {
        let mut catalog = catalog();
        catalog.lyric_models = serde_json::from_value(serde_json::json!({
            "ja": ["lyric:tifa", "lyric:romaji_asr", "lyric:kashi_g2p"],
            "zh": ["lyric:tifa", "lyric:pinyin_asr"]
        }))
        .unwrap();
        let every_model = [
            "kim.onnx",
            "kara2.onnx",
            "ft.onnx",
            "mbr-light.ckpt",
            "mbr.ckpt",
            "game:medium",
            "audio-separator:lists",
            "beat_this",
            "dettato",
            "lyric:tifa",
            "lyric:romaji_asr",
            "lyric:kashi_g2p",
            "lyric:pinyin_asr",
        ];
        // A file that is there and is named like audio.
        let file = std::env::temp_dir().join(format!("vopre-plan-{}.wav", std::process::id()));
        std::fs::write(&file, "").unwrap();
        let mut seen = std::collections::BTreeSet::new();
        let pages = [JobMode::Separate, JobMode::Mmo]
            .map(|mode| [StartPage::Create(mode), StartPage::Redo(mode)])
            .concat();
        // From a link, and from a file in its place.
        let sources = [None, Some(file.clone())];
        let cases = pages
            .iter()
            .flat_map(|page| sources.each_ref().map(|source| (*page, source)))
            .flat_map(|(page, source)| LyricLanguage::ALL.map(|lang| (page, source, lang)));
        for (page, source, language) in cases {
            for bits in 0..32_u32 {
                let on = |bit: u32| bits & (1 << bit) != 0;
                let mut job = opened(model(), song("Demo", "songs/Demo"));
                job.file = source.clone();
                job.missing = every_model.iter().map(|id| id.to_string()).collect();
                job.edit_options(|o| {
                    (o.midi_enabled, o.run_main_midi, o.run_backing_midi) = (on(0), on(1), on(2));
                    (o.lyric_enabled, o.lyric_language) = (on(3), language);
                });
                let lyrics = if on(4) { "la la" } else { "" };
                job.edit_redo(|redo| redo.lyrics = lyrics.into());
                let form = JobForm {
                    lyrics: lyrics.into(),
                    ..url_form()
                };
                let shown = job.page_models(page, &catalog, &form);
                let shown: Vec<String> = shown.into_iter().map(|(id, _)| id).collect();
                let params = job.page_params(page, &catalog, &form).unwrap();
                let needed = job.missing_for(&catalog, &params).ids;
                assert_eq!(needed, shown, "{page:?} {source:?} {language:?} {bits:05b}");
                seen.extend(needed);
            }
        }
        let _ = std::fs::remove_file(file);
        // The cases did reach the models that only some jobs need.
        for id in [
            "ft.onnx",
            "mbr.ckpt",
            "game:medium",
            "dettato",
            "lyric:kashi_g2p",
        ] {
            assert!(seen.contains(id), "{id} in {seen:?}");
        }
    }

    #[test]
    fn a_duet_needs_its_model_only_for_a_new_separation() {
        let mut catalog = catalog();
        catalog.duet_models =
            serde_json::from_value(serde_json::json!({ "singers": ["duet.ckpt"] })).unwrap();
        let job = model();
        let mut options = JobOptions {
            duet: Some(DuetMode::Singers),
            ..JobOptions::default()
        };
        let needs = |options: &JobOptions, mode, source| {
            let params = job.params_for(&catalog, mode, options, "", source);
            models_of(&catalog, &params)
                .iter()
                .any(|(id, role)| id == "duet.ckpt" && *role == ModelRole::Duet)
        };
        let url = || Source::Url("https://youtu.be/x".into());
        let song = Source::Song {
            name: "a".into(),
            dir: None,
        };
        assert!(needs(&options, JobMode::Separate, url()));
        assert!(!needs(&options, JobMode::Mmo, url()));
        assert!(!needs(&options, JobMode::Separate, song));
        options.duet = None;
        assert!(!needs(&options, JobMode::Separate, url()));
    }
}
