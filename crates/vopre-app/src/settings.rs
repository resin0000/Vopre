//! Small app settings kept in `<data>/settings.toml`: language, theme and the last job options.
//! Anything missing or unreadable falls back to the defaults, so an old or hand-edited file
//! never stops the app from starting.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vopre_protocol::{CustomSep, ExportFormat, GameSize, Language, ModelCatalog, SepMode, SepStep};

pub const FILE_NAME: &str = "settings.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    Light,
    Dark,
}

/// The model for one separation step, as stored in the settings file: a preset's model for
/// that step, or the user's own ([`JobOptions::custom`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SepChoice {
    #[default]
    Fast,
    Quality,
    Custom,
}

impl SepChoice {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Quality, Self::Custom];
}

impl From<SepChoice> for SepMode {
    fn from(c: SepChoice) -> Self {
        match c {
            SepChoice::Fast => SepMode::Fast,
            SepChoice::Quality => SepMode::Quality,
            SepChoice::Custom => SepMode::Custom,
        }
    }
}

/// The user's own models for the steps set to Custom, by model id. Either may be unset.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomModels {
    /// Step 1: song → vocals + instrumental.
    pub vocals: Option<String>,
    /// Step 2: vocals → lead + backing.
    pub karaoke: Option<String>,
    /// Step 3: de-reverb.
    pub dereverb: Option<String>,
}

/// Lead-vocal transcription size as stored in the settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameChoice {
    #[default]
    Small,
    Medium,
    Large,
}

impl GameChoice {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];
}

impl From<GameChoice> for GameSize {
    fn from(c: GameChoice) -> Self {
        match c {
            GameChoice::Small => GameSize::Small,
            GameChoice::Medium => GameSize::Medium,
            GameChoice::Large => GameSize::Large,
        }
    }
}

/// The job options the user picked last time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JobOptions {
    /// Step 1 (song → vocals + instrumental).
    pub sep_vocals: SepChoice,
    /// Step 2 (vocals → lead + backing).
    pub sep_karaoke: SepChoice,
    /// Step 3 (de-reverb the vocal copies MIDI is made from) is on.
    pub dereverb: bool,
    /// Step 3's model; kept while the step is off.
    pub sep_dereverb: SepChoice,
    /// The models of the steps set to Custom; kept when another choice is picked.
    pub custom: CustomModels,
    /// One choice for both steps, as files before per-step choices had it. Read once by
    /// [`Self::sanitized`], never written.
    #[serde(skip_serializing)]
    pub sep: Option<SepChoice>,
    pub game: GameChoice,
    pub auto_harmony: bool,
    pub harmony_voices: u32,
    pub bpm: f64,
    pub quantize: f64,
    pub dawproject: bool,
    pub rpp: bool,
    pub musicxml: bool,
    pub reuse_stems: bool,
}

impl Default for JobOptions {
    fn default() -> Self {
        Self {
            sep_vocals: SepChoice::Fast,
            sep_karaoke: SepChoice::Fast,
            dereverb: true,
            sep_dereverb: SepChoice::Fast,
            custom: CustomModels::default(),
            sep: None,
            game: GameChoice::Small,
            auto_harmony: true,
            harmony_voices: 1,
            bpm: 0.0,
            quantize: 0.0,
            dawproject: true,
            rpp: false,
            musicxml: false,
            reuse_stems: true,
        }
    }
}

pub const MAX_HARMONY_VOICES: u32 = 4;
pub const MAX_BPM: f64 = 400.0;
pub const MAX_QUANTIZE: f64 = 0.8;

impl JobOptions {
    /// Clamp values a hand-edited file could put out of range, and move an old single
    /// separation choice onto both steps.
    pub fn sanitized(mut self) -> Self {
        if let Some(sep) = self.sep.take() {
            self.sep_vocals = sep;
            self.sep_karaoke = sep;
        }
        self.harmony_voices = self.harmony_voices.min(MAX_HARMONY_VOICES);
        self.bpm = if self.bpm.is_finite() {
            self.bpm.clamp(0.0, MAX_BPM)
        } else {
            0.0
        };
        self.quantize = if self.quantize.is_finite() {
            self.quantize.clamp(0.0, MAX_QUANTIZE)
        } else {
            0.0
        };
        self
    }

    pub fn sep_choice(&self, step: SepStep) -> SepChoice {
        match step {
            SepStep::Vocals => self.sep_vocals,
            SepStep::Karaoke => self.sep_karaoke,
            SepStep::Dereverb => self.sep_dereverb,
        }
    }

    pub fn set_sep_choice(&mut self, step: SepStep, choice: SepChoice) {
        match step {
            SepStep::Vocals => self.sep_vocals = choice,
            SepStep::Karaoke => self.sep_karaoke = choice,
            SepStep::Dereverb => self.sep_dereverb = choice,
        }
    }

    pub fn custom_model(&self, step: SepStep) -> Option<&str> {
        match step {
            SepStep::Vocals => self.custom.vocals.as_deref(),
            SepStep::Karaoke => self.custom.karaoke.as_deref(),
            SepStep::Dereverb => self.custom.dereverb.as_deref(),
        }
    }

    pub fn set_custom_model(&mut self, step: SepStep, id: Option<String>) {
        match step {
            SepStep::Vocals => self.custom.vocals = id,
            SepStep::Karaoke => self.custom.karaoke = id,
            SepStep::Dereverb => self.custom.dereverb = id,
        }
    }

    /// The model id a step runs: the preset's model for that step, or the custom pick.
    /// `None` when the step is Custom with nothing picked. Ignores whether de-reverb is on.
    pub fn sep_model<'a>(&'a self, catalog: &'a ModelCatalog, step: SepStep) -> Option<&'a str> {
        match self.sep_choice(step) {
            SepChoice::Custom => self.custom_model(step).filter(|id| !id.is_empty()),
            preset => catalog.preset_model(preset.into(), step),
        }
    }

    /// What `job.run` gets for de-reverb: `Some(None)` when it's off, `Some(Some(id))` when
    /// on, and `None` while it's on and set to Custom with no model.
    pub fn dereverb_request(&self, catalog: &ModelCatalog) -> Option<Option<String>> {
        if !self.dereverb {
            return Some(None);
        }
        self.sep_model(catalog, SepStep::Dereverb)
            .map(|id| Some(id.to_string()))
    }

    /// What `job.run` gets for separation: a preset when both steps use the same one,
    /// otherwise the two models as a custom pair. `None` while a Custom step has no model.
    pub fn sep_request(&self, catalog: &ModelCatalog) -> Option<(SepMode, Option<CustomSep>)> {
        if self.sep_vocals == self.sep_karaoke && self.sep_vocals != SepChoice::Custom {
            return Some((self.sep_vocals.into(), None));
        }
        let pair = CustomSep {
            vocals: self.sep_model(catalog, SepStep::Vocals)?.to_string(),
            karaoke: self.sep_model(catalog, SepStep::Karaoke)?.to_string(),
        };
        Some((SepMode::Custom, Some(pair)))
    }

    pub fn export_formats(&self) -> Vec<ExportFormat> {
        let mut out = Vec::new();
        if self.dawproject {
            out.push(ExportFormat::Dawproject);
        }
        if self.rpp {
            out.push(ExportFormat::Rpp);
        }
        if self.musicxml {
            out.push(ExportFormat::Musicxml);
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// BCP 47 tag (`zh-TW`, `en`, `ja`); `None` follows the system language.
    pub language: Option<String>,
    pub theme: ThemeChoice,
    pub job: JobOptions,
}

impl Settings {
    pub fn path(data_root: &Path) -> PathBuf {
        data_root.join(FILE_NAME)
    }

    /// Read the settings; a missing or broken file gives the defaults.
    pub fn load(data_root: &Path) -> Self {
        let path = Self::path(data_root);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        match toml::from_str::<Self>(&text) {
            Ok(mut settings) => {
                settings.job = settings.job.sanitized();
                settings
            }
            Err(err) => {
                log::warn!("ignoring {}: {err}", path.display());
                Self::default()
            }
        }
    }

    /// Write atomically (temp file + rename) so a crash never leaves half a file.
    pub fn save(&self, data_root: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        std::fs::create_dir_all(data_root)?;
        let path = Self::path(data_root);
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)
    }

    pub fn language(&self) -> Option<Language> {
        self.language.as_deref().and_then(Language::from_locale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vopre-app-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = temp_dir("missing");
        assert_eq!(Settings::load(&dir), Settings::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn round_trip() {
        let dir = temp_dir("roundtrip");
        let settings = Settings {
            language: Some("ja".into()),
            theme: ThemeChoice::Dark,
            job: JobOptions {
                sep_vocals: SepChoice::Custom,
                sep_karaoke: SepChoice::Quality,
                dereverb: false,
                sep_dereverb: SepChoice::Custom,
                custom: CustomModels {
                    vocals: Some("model_bs_roformer_ep_317_sdr_12.9755.ckpt".into()),
                    karaoke: Some("UVR_MDXNET_KARA_2.onnx".into()),
                    dereverb: Some("MDX23C-De-Reverb-aufr33-jarredou.ckpt".into()),
                },
                sep: None,
                game: GameChoice::Large,
                auto_harmony: false,
                harmony_voices: 3,
                bpm: 128.5,
                quantize: 0.3,
                dawproject: false,
                rpp: true,
                musicxml: true,
                reuse_stems: false,
            },
        };
        settings.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir), settings);
        assert_eq!(Settings::load(&dir).language(), Some(Language::Ja));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn broken_or_partial_files_are_tolerated() {
        let dir = temp_dir("partial");
        std::fs::write(
            Settings::path(&dir),
            "theme = \"dark\"\n[job]\nbpm = 9999\n",
        )
        .unwrap();
        let s = Settings::load(&dir);
        assert_eq!(s.theme, ThemeChoice::Dark);
        assert_eq!(s.job.bpm, MAX_BPM);
        assert_eq!(s.job.sep_vocals, SepChoice::Fast);
        assert_eq!(s.job.sep_karaoke, SepChoice::Fast);

        std::fs::write(Settings::path(&dir), "this is = = not toml").unwrap();
        assert_eq!(Settings::load(&dir), Settings::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn files_from_before_custom_mode_still_load() {
        let dir = temp_dir("old");
        // Exactly what an earlier version wrote.
        std::fs::write(
            Settings::path(&dir),
            "language = \"zh-TW\"\ntheme = \"dark\"\n\n[job]\nsep = \"quality\"\ngame = \"large\"\n\
             auto_harmony = true\nharmony_voices = 1\nbpm = 0.0\nquantize = 0.0\n\
             dawproject = true\nrpp = false\nmusicxml = false\nreuse_stems = false\n",
        )
        .unwrap();
        let s = Settings::load(&dir);
        assert_eq!(s.language(), Some(Language::ZhTw));
        assert_eq!(s.job.sep_vocals, SepChoice::Quality);
        assert_eq!(s.job.sep_karaoke, SepChoice::Quality);
        assert_eq!(s.job.sep, None);
        assert_eq!(s.job.game, GameChoice::Large);
        assert_eq!(s.job.custom, CustomModels::default());
        assert!(!s.job.reuse_stems);
        // Every job used to de-reverb with the model the Fast preset has now.
        assert!(s.job.dereverb);
        assert_eq!(s.job.sep_dereverb, SepChoice::Fast);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn single_custom_choice_moves_to_both_steps_and_is_not_written_back() {
        let dir = temp_dir("old-custom");
        std::fs::write(
            Settings::path(&dir),
            "[job]\nsep = \"custom\"\n[job.custom]\nkaraoke = \"kara.onnx\"\n",
        )
        .unwrap();
        let s = Settings::load(&dir);
        assert_eq!(
            (s.job.sep_vocals, s.job.sep_karaoke),
            (SepChoice::Custom, SepChoice::Custom)
        );
        assert_eq!(s.job.custom.karaoke.as_deref(), Some("kara.onnx"));
        s.save(&dir).unwrap();
        let text = std::fs::read_to_string(Settings::path(&dir)).unwrap();
        assert!(!text.contains("sep ="), "{text}");
        assert_eq!(Settings::load(&dir), s);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn catalog() -> ModelCatalog {
        serde_json::from_value(serde_json::json!({
            "sep_modes": {"fast": ["kim.onnx", "kara2.onnx"], "quality": ["bs.ckpt", "mel.ckpt"]},
            "dereverb_modes": {"fast": "vr.pth", "quality": "mbr.ckpt"},
            "game_sizes": {}, "shared": [], "models": {}
        }))
        .unwrap()
    }

    #[test]
    fn dereverb_is_off_on_a_preset_or_a_custom_model() {
        let catalog = catalog();
        let mut job = JobOptions::default();
        assert_eq!(job.dereverb_request(&catalog), Some(Some("vr.pth".into())));
        job.sep_dereverb = SepChoice::Quality;
        assert_eq!(
            job.dereverb_request(&catalog),
            Some(Some("mbr.ckpt".into()))
        );
        job.sep_dereverb = SepChoice::Custom;
        assert_eq!(job.dereverb_request(&catalog), None, "no model picked yet");
        // Off needs no model, even a Custom one that isn't picked.
        job.dereverb = false;
        assert_eq!(job.dereverb_request(&catalog), Some(None));
        job.dereverb = true;
        job.set_custom_model(SepStep::Dereverb, Some("mine.ckpt".into()));
        assert_eq!(
            job.dereverb_request(&catalog),
            Some(Some("mine.ckpt".into()))
        );
        // De-reverb never changes what separation sends.
        assert_eq!(job.sep_request(&catalog), Some((SepMode::Fast, None)));
    }

    #[test]
    fn each_step_resolves_to_a_model() {
        let catalog = catalog();
        let mut job = JobOptions {
            sep_vocals: SepChoice::Quality,
            sep_karaoke: SepChoice::Custom,
            ..JobOptions::default()
        };
        assert_eq!(job.sep_model(&catalog, SepStep::Vocals), Some("bs.ckpt"));
        assert_eq!(job.sep_model(&catalog, SepStep::Karaoke), None);
        job.custom.karaoke = Some(String::new());
        assert_eq!(job.sep_model(&catalog, SepStep::Karaoke), None);
        job.custom.karaoke = Some("mine.onnx".into());
        assert_eq!(job.sep_model(&catalog, SepStep::Karaoke), Some("mine.onnx"));
        // The custom pick is kept but unused while the step is on a preset.
        job.set_sep_choice(SepStep::Karaoke, SepChoice::Fast);
        assert_eq!(
            job.sep_model(&catalog, SepStep::Karaoke),
            Some("kara2.onnx")
        );
    }

    #[test]
    fn same_preset_on_both_steps_is_sent_as_that_preset() {
        let catalog = catalog();
        let mut job = JobOptions::default();
        assert_eq!(job.sep_request(&catalog), Some((SepMode::Fast, None)));
        job.sep_vocals = SepChoice::Quality;
        job.sep_karaoke = SepChoice::Quality;
        assert_eq!(job.sep_request(&catalog), Some((SepMode::Quality, None)));
    }

    #[test]
    fn mixed_or_custom_steps_are_sent_as_a_custom_pair() {
        let catalog = catalog();
        let mut job = JobOptions {
            sep_vocals: SepChoice::Fast,
            sep_karaoke: SepChoice::Quality,
            ..JobOptions::default()
        };
        assert_eq!(
            job.sep_request(&catalog),
            Some((
                SepMode::Custom,
                Some(CustomSep {
                    vocals: "kim.onnx".into(),
                    karaoke: "mel.ckpt".into()
                })
            ))
        );
        job.sep_vocals = SepChoice::Custom;
        job.sep_karaoke = SepChoice::Custom;
        job.custom.vocals = Some("v.ckpt".into());
        assert_eq!(job.sep_request(&catalog), None, "step 2 has no model yet");
        job.custom.karaoke = Some("k.onnx".into());
        assert_eq!(
            job.sep_request(&catalog),
            Some((
                SepMode::Custom,
                Some(CustomSep {
                    vocals: "v.ckpt".into(),
                    karaoke: "k.onnx".into()
                })
            ))
        );
    }

    #[test]
    fn export_formats_follow_the_checkboxes() {
        let job = JobOptions {
            dawproject: true,
            rpp: false,
            musicxml: true,
            ..JobOptions::default()
        };
        assert_eq!(
            job.export_formats(),
            vec![ExportFormat::Dawproject, ExportFormat::Musicxml]
        );
    }
}
