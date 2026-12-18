//! Small app settings kept in `<data>/settings.toml`: language, theme and the last job options.
//! Anything missing or unreadable falls back to the defaults, so an old or hand-edited file
//! never stops the app from starting.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vopre_protocol::{CustomSep, ExportFormat, GameSize, Language, SepMode};

pub const FILE_NAME: &str = "settings.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    Light,
    Dark,
}

/// Separation quality as stored in the settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SepChoice {
    #[default]
    Fast,
    Quality,
    /// The user's own two models ([`JobOptions::custom`]).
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

/// The two models of the Custom separation, by model id. Either may be unset.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomModels {
    /// Step 1: song → vocals + instrumental.
    pub vocals: Option<String>,
    /// Step 2: vocals → lead + backing.
    pub karaoke: Option<String>,
}

impl CustomModels {
    /// Both models, when both are picked.
    pub fn complete(&self) -> Option<CustomSep> {
        Some(CustomSep {
            vocals: self.vocals.clone().filter(|s| !s.is_empty())?,
            karaoke: self.karaoke.clone().filter(|s| !s.is_empty())?,
        })
    }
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
    pub sep: SepChoice,
    /// Used when `sep` is Custom; kept when another choice is picked.
    pub custom: CustomModels,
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
            sep: SepChoice::Fast,
            custom: CustomModels::default(),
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
    /// Clamp values a hand-edited file could put out of range.
    pub fn sanitized(mut self) -> Self {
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
                sep: SepChoice::Custom,
                custom: CustomModels {
                    vocals: Some("model_bs_roformer_ep_317_sdr_12.9755.ckpt".into()),
                    karaoke: Some("UVR_MDXNET_KARA_2.onnx".into()),
                },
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
        assert_eq!(s.job.sep, SepChoice::Fast);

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
        assert_eq!(s.job.sep, SepChoice::Quality);
        assert_eq!(s.job.game, GameChoice::Large);
        assert_eq!(s.job.custom, CustomModels::default());
        assert!(!s.job.reuse_stems);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn custom_choice_with_one_model_round_trips() {
        let dir = temp_dir("custom-partial");
        let mut settings = Settings::default();
        settings.job.sep = SepChoice::Custom;
        settings.job.custom.karaoke = Some("kara.onnx".into());
        settings.save(&dir).unwrap();
        let loaded = Settings::load(&dir);
        assert_eq!(loaded, settings);
        assert_eq!(SepMode::from(loaded.job.sep), SepMode::Custom);
        assert_eq!(loaded.job.custom.complete(), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn custom_models_are_complete_only_with_both() {
        let mut c = CustomModels::default();
        assert_eq!(c.complete(), None);
        c.vocals = Some("v.ckpt".into());
        assert_eq!(c.complete(), None);
        c.karaoke = Some(String::new());
        assert_eq!(c.complete(), None);
        c.karaoke = Some("k.onnx".into());
        assert_eq!(
            c.complete(),
            Some(CustomSep {
                vocals: "v.ckpt".into(),
                karaoke: "k.onnx".into()
            })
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
