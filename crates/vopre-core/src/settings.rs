//! Small app settings kept in `<data>/settings.toml`: language, theme and the last job options.
//! Anything missing or unreadable falls back to the defaults, so an old or hand-edited file
//! never stops the app from starting.

use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use toml::{Table, Value};
use vopre_protocol::{
    CustomSep, DereverbStrength, ExportFormat, GameSize, Language, LyricLanguage, MmoFormat,
    ModelCatalog, QuantizeGrid, QuantizeMode, SepMode, SepStep,
};

pub const FILE_NAME: &str = "settings.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    Light,
    Dark,
}

/// How the separation models are chosen: one tier for everything, or a model per step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SepMethod {
    #[default]
    Auto,
    Manual,
}

/// The automatic mode's tier: picks the models of steps 1 and 2, the de-reverb family and the
/// transcription size together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Fast,
    #[default]
    Balanced,
    Quality,
}

impl Tier {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Balanced, Self::Quality];

    /// The transcription size that goes with the tier.
    pub fn game(self) -> GameChoice {
        match self {
            Self::Fast => GameChoice::Small,
            Self::Balanced => GameChoice::Medium,
            Self::Quality => GameChoice::Large,
        }
    }
}

impl From<Tier> for SepMode {
    fn from(t: Tier) -> Self {
        match t {
            Tier::Fast => SepMode::Fast,
            Tier::Balanced => SepMode::Balanced,
            Tier::Quality => SepMode::Quality,
        }
    }
}

/// The automatic mode's de-reverb: off, or how much reverb to take out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DereverbLevel {
    Off,
    Balanced,
    #[default]
    Heavy,
}

impl DereverbLevel {
    pub const ALL: [Self; 3] = [Self::Off, Self::Balanced, Self::Heavy];

    pub fn strength(self) -> Option<DereverbStrength> {
        match self {
            Self::Off => None,
            Self::Balanced => Some(DereverbStrength::Balanced),
            Self::Heavy => Some(DereverbStrength::Heavy),
        }
    }
}

/// The manual mode's choices, which a saved preset also holds. A model left unset runs the
/// current tier's model for that step, so switching to manual starts from what auto used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ManualSep {
    /// Step 1: song → vocals + instrumental.
    pub vocals: Option<String>,
    /// Step 2: vocals → lead + backing.
    pub karaoke: Option<String>,
    /// Step 3 (de-reverb the vocal copy MIDI is made from) is on.
    pub dereverb: bool,
    /// Step 3's model; kept while the step is off.
    pub dereverb_model: Option<String>,
    pub game: GameChoice,
}

impl Default for ManualSep {
    fn default() -> Self {
        Self {
            vocals: None,
            karaoke: None,
            dereverb: true,
            dereverb_model: None,
            game: Tier::default().game(),
        }
    }
}

impl ManualSep {
    pub fn model(&self, step: SepStep) -> Option<&str> {
        match step {
            SepStep::Vocals => self.vocals.as_deref(),
            SepStep::Karaoke => self.karaoke.as_deref(),
            SepStep::Dereverb => self.dereverb_model.as_deref(),
        }
        .filter(|id| !id.is_empty())
    }

    pub fn set_model(&mut self, step: SepStep, id: Option<String>) {
        match step {
            SepStep::Vocals => self.vocals = id,
            SepStep::Karaoke => self.karaoke = id,
            SepStep::Dereverb => self.dereverb_model = id,
        }
    }
}

/// A named manual setup the user saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SepPreset {
    pub name: String,
    #[serde(flatten)]
    pub sep: ManualSep,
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

/// A separation step's choice in files from before the automatic mode (read, never written).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyChoice {
    Fast,
    Quality,
    Custom,
}

/// The per-step models of [`LegacyChoice::Custom`] in old files.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LegacyCustom {
    pub vocals: Option<String>,
    pub karaoke: Option<String>,
    pub dereverb: Option<String>,
}

/// The job options the user picked last time, plus the saved presets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JobOptions {
    pub method: SepMethod,
    pub tier: Tier,
    pub dereverb_level: DereverbLevel,
    pub manual: ManualSep,
    /// The saved preset the manual setup was loaded from or saved as.
    pub preset: Option<String>,
    pub presets: Vec<SepPreset>,
    /// MIDI and project exports start unchecked: a first run only separates the stems.
    pub midi_enabled: bool,
    pub run_main_midi: bool,
    pub run_backing_midi: bool,
    #[serde(default)]
    pub mmo_backing_gain_db: f64,
    #[serde(default)]
    pub mmo_format: MmoFormat,
    pub auto_harmony: bool,
    pub harmony_voices: u32,
    pub bpm: f64,
    pub quantize: f64,
    pub quantize_mode: QuantizeMode,
    pub quantize_grid: QuantizeGrid,
    pub dawproject: bool,
    pub rpp: bool,
    pub musicxml: bool,
    /// Custom default base folder for outputs (`<output_dir>/<song>`). `None` uses `<data>/songs`.
    #[serde(default)]
    pub output_dir: Option<PathBuf>,
    /// Opt-in lyric alignment and `08_Lyrics.txt` export.
    #[serde(default)]
    pub lyric_enabled: bool,
    #[serde(default)]
    pub lyric_language: LyricLanguage,
    #[serde(default)]
    pub lyric_romanization: bool,
    /// Play a sound when a job finishes (a different one when it fails).
    pub sound: bool,
    /// Volume of the preview player, 0–100.
    pub preview_volume: u32,
    /// Keep the video of a YouTube source, muted and aligned with the stems.
    #[serde(default)]
    pub keep_video: bool,
    /// The tier hasn't been picked for this computer yet (a fresh install): setup starts on
    /// Fast where there is no GPU. Settings files from before this have already picked.
    #[serde(default)]
    pub tier_pending: bool,
    // Fields of older files, moved onto the ones above by [`Self::sanitized`]; never written.
    #[serde(skip_serializing)]
    pub sep: Option<LegacyChoice>,
    #[serde(skip_serializing)]
    pub sep_vocals: Option<LegacyChoice>,
    #[serde(skip_serializing)]
    pub sep_karaoke: Option<LegacyChoice>,
    #[serde(skip_serializing)]
    pub dereverb: Option<bool>,
    #[serde(skip_serializing)]
    pub sep_dereverb: Option<LegacyChoice>,
    #[serde(skip_serializing)]
    pub custom: Option<LegacyCustom>,
    #[serde(skip_serializing)]
    pub game: Option<GameChoice>,
}

impl Default for JobOptions {
    fn default() -> Self {
        Self {
            method: SepMethod::Auto,
            tier: Tier::Balanced,
            dereverb_level: DereverbLevel::Heavy,
            manual: ManualSep::default(),
            preset: None,
            presets: Vec::new(),
            midi_enabled: false,
            run_main_midi: false,
            run_backing_midi: false,
            mmo_backing_gain_db: 0.0,
            mmo_format: MmoFormat::Wav,
            auto_harmony: true,
            harmony_voices: 1,
            bpm: 0.0,
            quantize: 0.0,
            quantize_mode: QuantizeMode::Smart,
            quantize_grid: QuantizeGrid::Sixteenth,
            dawproject: false,
            rpp: false,
            musicxml: false,
            output_dir: None,
            lyric_enabled: false,
            lyric_language: LyricLanguage::Ja,
            lyric_romanization: false,
            sound: true,
            preview_volume: 80,
            keep_video: false,
            tier_pending: true,
            sep: None,
            sep_vocals: None,
            sep_karaoke: None,
            dereverb: None,
            sep_dereverb: None,
            custom: None,
            game: None,
        }
    }
}

pub const MAX_HARMONY_VOICES: u32 = 4;
/// The slowest tempo a song can be set to: the sidecar ignores less, as if it were 0.
pub const MIN_BPM: f64 = 20.0;
pub const MAX_BPM: f64 = 400.0;
pub const MAX_QUANTIZE: f64 = 0.8;
pub const MIN_MMO_GAIN_DB: f64 = -6.0;
pub const MAX_MMO_GAIN_DB: f64 = 6.0;
pub const MIN_GPU_LIMIT_PCT: u32 = 25;
pub const MAX_GPU_LIMIT_PCT: u32 = 100;
pub const MIN_UI_SCALE_PCT: u32 = 80;
pub const MAX_UI_SCALE_PCT: u32 = 150;
pub const DEFAULT_UI_SCALE_PCT: u32 = 100;
pub const UI_SCALE_STEP_PCT: u32 = 5;

fn default_true() -> bool {
    true
}

fn default_100() -> u32 {
    100
}

impl JobOptions {
    /// Clamp values a hand-edited file could put out of range, and move the choices of older
    /// files onto the automatic / manual mode.
    pub fn sanitized(mut self) -> Self {
        self.migrate_legacy();
        self.harmony_voices = self.harmony_voices.min(MAX_HARMONY_VOICES);
        self.mmo_backing_gain_db = if self.mmo_backing_gain_db.is_finite() {
            self.mmo_backing_gain_db
                .clamp(MIN_MMO_GAIN_DB, MAX_MMO_GAIN_DB)
        } else {
            0.0
        };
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
        if let Some(name) = &self.preset
            && !self.presets.iter().any(|p| &p.name == name)
        {
            self.preset = None;
        }
        self
    }

    /// Old files had Fast / Quality / Custom per step. The same preset on both steps becomes
    /// that tier; anything else becomes the manual mode with the custom models kept (a preset
    /// step falls back to the tier's model, as an unset manual step does).
    fn migrate_legacy(&mut self) {
        let single = self.sep.take();
        let vocals = self.sep_vocals.take().or(single);
        let karaoke = self.sep_karaoke.take().or(single);
        let dereverb_on = self.dereverb.take();
        let dereverb_choice = self.sep_dereverb.take();
        let custom = self.custom.take().unwrap_or_default();
        let game = self.game.take();
        if vocals.is_none() && karaoke.is_none() && dereverb_on.is_none() && game.is_none() {
            return;
        }
        let tier_of = |c: LegacyChoice| match c {
            LegacyChoice::Quality => Tier::Quality,
            _ => Tier::Fast,
        };
        match (vocals, karaoke) {
            (Some(v), Some(k)) if v == k && v != LegacyChoice::Custom => {
                self.method = SepMethod::Auto;
                self.tier = tier_of(v);
            }
            (None, None) => {}
            (v, k) => {
                self.method = SepMethod::Manual;
                if let Some(c) = v.or(k).filter(|c| *c != LegacyChoice::Custom) {
                    self.tier = tier_of(c);
                }
                if v == Some(LegacyChoice::Custom) {
                    self.manual.vocals = custom.vocals.clone();
                }
                if k == Some(LegacyChoice::Custom) {
                    self.manual.karaoke = custom.karaoke.clone();
                }
            }
        }
        if dereverb_on == Some(false) {
            self.dereverb_level = DereverbLevel::Off;
            self.manual.dereverb = false;
        }
        if dereverb_choice == Some(LegacyChoice::Custom) {
            self.manual.dereverb_model = custom.dereverb;
        }
        self.manual.game = game.unwrap_or(self.tier.game());
    }

    /// Without what no job depends on.
    pub(crate) fn for_jobs(&self) -> Self {
        let unrelated = Self::default();
        Self {
            sound: unrelated.sound,
            preview_volume: unrelated.preview_volume,
            preset: unrelated.preset,
            presets: unrelated.presets,
            tier_pending: unrelated.tier_pending,
            ..self.clone()
        }
    }

    pub fn is_manual(&self) -> bool {
        self.method == SepMethod::Manual
    }

    /// Whose models run: a tier's, or `None` for those chosen by hand.
    pub fn level(&self) -> Option<Tier> {
        (!self.is_manual()).then_some(self.tier)
    }

    /// The models chosen by hand are kept while a tier's run. A step that has none uses the last
    /// tier's.
    pub fn set_level(&mut self, level: Option<Tier>) {
        match level {
            Some(tier) => (self.method, self.tier) = (SepMethod::Auto, tier),
            None => self.method = SepMethod::Manual,
        }
    }

    /// The model a step runs (de-reverb: whether or not it is on). Auto: the tier's model,
    /// de-reverb at the chosen strength (balanced while off). Manual: the chosen model, else the
    /// tier's. `None` only when the catalog lacks the tier.
    pub fn sep_model<'a>(&'a self, catalog: &'a ModelCatalog, step: SepStep) -> Option<&'a str> {
        let tier: SepMode = self.tier.into();
        if self.is_manual()
            && let Some(id) = self.manual.model(step)
        {
            return Some(id);
        }
        match step {
            SepStep::Dereverb if !self.is_manual() => {
                let strength = self
                    .dereverb_level
                    .strength()
                    .unwrap_or(DereverbStrength::Balanced);
                catalog.dereverb_model(tier, strength)
            }
            _ => catalog.preset_model(tier, step),
        }
    }

    pub fn effective_main_midi(&self) -> bool {
        self.midi_enabled && self.run_main_midi
    }

    pub fn effective_backing_midi(&self) -> bool {
        self.midi_enabled && self.run_backing_midi
    }

    pub fn any_midi(&self) -> bool {
        self.effective_main_midi() || self.effective_backing_midi()
    }

    pub fn dereverb_on(&self) -> bool {
        if !self.effective_main_midi() {
            return false;
        }
        if self.is_manual() {
            self.manual.dereverb
        } else {
            self.dereverb_level != DereverbLevel::Off
        }
    }

    /// What `job.run` gets for de-reverb: `Some(None)` when it's off, `Some(Some(id))` when
    /// on, and `None` while it's on with no model.
    pub fn dereverb_request(&self, catalog: &ModelCatalog) -> Option<Option<String>> {
        if !self.dereverb_on() {
            return Some(None);
        }
        self.sep_model(catalog, SepStep::Dereverb)
            .map(|id| Some(id.to_string()))
    }

    /// What `job.run` gets for separation: the tier in auto mode, the two models as a custom
    /// pair in manual mode. `None` while a step has no model.
    pub fn sep_request(&self, catalog: &ModelCatalog) -> Option<(SepMode, Option<CustomSep>)> {
        if !self.is_manual() {
            return Some((self.tier.into(), None));
        }
        let pair = CustomSep {
            vocals: self.sep_model(catalog, SepStep::Vocals)?.to_string(),
            karaoke: self.sep_model(catalog, SepStep::Karaoke)?.to_string(),
        };
        Some((SepMode::Custom, Some(pair)))
    }

    /// The transcription size: the tier's in auto mode, the chosen one in manual mode.
    pub fn game(&self) -> GameChoice {
        if self.is_manual() {
            self.manual.game
        } else {
            self.tier.game()
        }
    }

    /// The saved preset the manual setup came from, when it still matches it.
    pub fn current_preset(&self) -> Option<&SepPreset> {
        let name = self.preset.as_ref()?;
        self.presets.iter().find(|p| &p.name == name)
    }

    /// The manual setup differs from the preset it was loaded from.
    pub fn preset_modified(&self) -> bool {
        self.current_preset().is_some_and(|p| p.sep != self.manual)
    }

    /// Load a saved preset into the manual setup.
    pub fn load_preset(&mut self, name: &str) {
        if let Some(p) = self.presets.iter().find(|p| p.name == name) {
            self.manual = p.sep.clone();
            self.preset = Some(p.name.clone());
        }
    }

    /// Save the manual setup as `name`, replacing a preset of that name.
    pub fn save_preset(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let preset = SepPreset {
            name: name.to_owned(),
            sep: self.manual.clone(),
        };
        match self.presets.iter_mut().find(|p| p.name == name) {
            Some(p) => *p = preset,
            None => self.presets.push(preset),
        }
        self.preset = Some(name.to_owned());
    }

    pub fn rename_preset(&mut self, from: &str, to: &str) {
        let to = to.trim();
        if to.is_empty() || to == from || self.presets.iter().any(|p| p.name == to) {
            return;
        }
        if let Some(p) = self.presets.iter_mut().find(|p| p.name == from) {
            p.name = to.to_owned();
        }
        if self.preset.as_deref() == Some(from) {
            self.preset = Some(to.to_owned());
        }
    }

    pub fn delete_preset(&mut self, name: &str) {
        self.presets.retain(|p| p.name != name);
        if self.preset.as_deref() == Some(name) {
            self.preset = None;
        }
    }

    pub fn export_formats(&self) -> Vec<ExportFormat> {
        let mut out = Vec::new();
        if self.dawproject {
            out.push(ExportFormat::Dawproject);
        }
        if self.rpp {
            out.push(ExportFormat::Rpp);
        }
        if self.musicxml && self.effective_main_midi() {
            out.push(ExportFormat::Musicxml);
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// BCP 47 tag (`zh-TW`, `en`, `ja`); `None` follows the system language.
    pub language: Option<String>,
    pub theme: ThemeChoice,
    /// Follow the system's light or dark mode instead of `theme`. Not a third `ThemeChoice`: an
    /// older Vopre would reject the whole file. Files from before this keep their theme.
    #[serde(default)]
    pub follow_system: bool,
    #[serde(default = "default_true")]
    pub use_gpu: bool,
    #[serde(default = "default_100")]
    pub gpu_limit_pct: u32,
    #[serde(default = "default_100")]
    pub ui_scale_pct: u32,
    /// Song cache size limit in MB; the least recently used songs go first. 0 = no limit.
    pub cache_limit_mb: u32,
    pub job: JobOptions,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            theme: ThemeChoice::default(),
            follow_system: true,
            use_gpu: true,
            gpu_limit_pct: MAX_GPU_LIMIT_PCT,
            ui_scale_pct: DEFAULT_UI_SCALE_PCT,
            cache_limit_mb: crate::cache_prune::DEFAULT_CACHE_LIMIT_MB,
            job: JobOptions::default(),
        }
    }
}

impl Settings {
    pub fn path(data_root: &Path) -> PathBuf {
        data_root.join(FILE_NAME)
    }

    /// Read the settings; a missing or broken file gives the defaults.
    pub fn load(data_root: &Path) -> Self {
        Self::read_old(data_root).unwrap_or_default()
    }

    /// The settings a version up to 1.0.2 left in its data folder, if it did.
    pub fn read_old(data_root: &Path) -> Option<Self> {
        let path = Self::path(data_root);
        let text = std::fs::read_to_string(&path).ok()?;
        match text.parse::<Table>() {
            Ok(table) => Some(Self::from_table(table).0),
            Err(err) => {
                log::warn!("ignoring {}: {err}", path.display());
                None
            }
        }
    }

    /// What can be read of `table`, and whether that is all of it. What can't be read counts as
    /// missing: one bad value, say of a newer Vopre, doesn't cost the others.
    pub fn from_table(mut table: Table) -> (Self, bool) {
        let mut is_complete = true;
        if let Some(Value::Table(job)) = table.get_mut("job") {
            if let Some(Value::Table(manual)) = job.get_mut("manual") {
                is_complete &= keep_readable::<ManualSep>(manual);
            }
            if let Some(Value::Array(presets)) = job.get_mut("presets") {
                let count = presets.len();
                presets.retain(|preset| is_readable::<SepPreset>("presets", preset.clone()));
                is_complete &= presets.len() == count;
            }
            is_complete &= keep_readable::<JobOptions>(job);
        }
        is_complete &= keep_readable::<Self>(&mut table);
        match table.try_into::<Self>() {
            Ok(settings) => (settings.sanitized(), is_complete),
            Err(err) => {
                log::warn!("ignoring all settings: {err}");
                (Self::default(), false)
            }
        }
    }

    /// Clamp values a hand-edited file could put out of range.
    fn sanitized(mut self) -> Self {
        self.gpu_limit_pct = self
            .gpu_limit_pct
            .clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
        self.ui_scale_pct = self.ui_scale_pct.clamp(MIN_UI_SCALE_PCT, MAX_UI_SCALE_PCT);
        self.job = self.job.sanitized();
        self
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

/// Remove the keys that a `T` can't have like that; whether there were none. Every key of `T` must
/// be optional.
fn keep_readable<T: DeserializeOwned>(table: &mut Table) -> bool {
    let count = table.len();
    table.retain(|key, value| {
        let alone = Table::from_iter([(key.to_owned(), value.clone())]);
        is_readable::<T>(key, Value::Table(alone))
    });
    table.len() == count
}

fn is_readable<T: DeserializeOwned>(key: &str, value: Value) -> bool {
    value
        .try_into::<T>()
        .inspect_err(|err| log::warn!("ignoring the setting {key}: {err}"))
        .is_ok()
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

    fn load_text(name: &str, text: &str) -> Settings {
        let dir = temp_dir(name);
        std::fs::write(Settings::path(&dir), text).unwrap();
        let s = Settings::load(&dir);
        let _ = std::fs::remove_dir_all(dir);
        s
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = temp_dir("missing");
        let s = Settings::load(&dir);
        assert_eq!(s, Settings::default());
        assert_eq!(s.job.method, SepMethod::Auto);
        assert_eq!(s.job.tier, Tier::Balanced);
        assert_eq!(s.job.dereverb_level, DereverbLevel::Heavy);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn round_trip_keeps_manual_mode_and_presets() {
        let dir = temp_dir("roundtrip");
        let mut job = JobOptions {
            method: SepMethod::Manual,
            tier: Tier::Quality,
            dereverb_level: DereverbLevel::Heavy,
            manual: ManualSep {
                vocals: Some("model_bs_roformer_ep_317_sdr_12.9755.ckpt".into()),
                karaoke: Some("UVR_MDXNET_KARA_2.onnx".into()),
                dereverb: false,
                dereverb_model: Some("MDX23C-De-Reverb-aufr33-jarredou.ckpt".into()),
                game: GameChoice::Large,
            },
            auto_harmony: false,
            harmony_voices: 3,
            bpm: 128.5,
            quantize: 0.3,
            quantize_mode: QuantizeMode::Soft,
            quantize_grid: QuantizeGrid::SixtyFourth,
            dawproject: false,
            rpp: true,
            musicxml: true,
            ..JobOptions::default()
        };
        job.save_preset("J-pop");
        let settings = Settings {
            language: Some("ja".into()),
            theme: ThemeChoice::Dark,
            follow_system: false,
            use_gpu: false,
            gpu_limit_pct: 75,
            ui_scale_pct: 115,
            cache_limit_mb: 2048,
            job,
        };
        settings.save(&dir).unwrap();
        let loaded = Settings::load(&dir);
        assert_eq!(loaded, settings);
        assert_eq!(loaded.language(), Some(Language::Ja));
        assert_eq!(loaded.job.current_preset().unwrap().name, "J-pop");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_fresh_installs_have_the_tier_pending() {
        let fresh = JobOptions::default();
        assert!(fresh.tier_pending);
        let upgraded: JobOptions = toml::from_str("tier = \"quality\"").unwrap();
        assert!(!upgraded.tier_pending);
    }

    #[test]
    fn only_new_installs_follow_the_system_theme() {
        assert!(Settings::default().follow_system);
        for theme in ["light", "dark"] {
            let old = load_text(theme, &format!("theme = \"{theme}\"\n"));
            assert!(!old.follow_system, "{theme}");
        }
        assert!(!load_text("no-theme", "ui_scale_pct = 100\n").follow_system);
        assert!(load_text("follows", "theme = \"dark\"\nfollow_system = true\n").follow_system);
    }

    #[test]
    fn an_older_vopre_reads_a_new_file() {
        /// The theme as versions without `follow_system` read it.
        #[derive(Deserialize)]
        #[serde(default)]
        struct Older {
            theme: ThemeChoice,
            ui_scale_pct: u32,
        }
        impl Default for Older {
            fn default() -> Self {
                Self {
                    theme: ThemeChoice::Light,
                    ui_scale_pct: 100,
                }
            }
        }
        let new = Settings {
            theme: ThemeChoice::Dark,
            ui_scale_pct: 120,
            ..Settings::default()
        };
        assert!(new.follow_system);
        let text = toml::to_string_pretty(&new).unwrap();
        let old: Older = toml::from_str(&text).unwrap();
        assert_eq!((old.theme, old.ui_scale_pct), (ThemeChoice::Dark, 120));
    }

    #[test]
    fn older_settings_get_the_default_cache_limit() {
        let loaded = load_text("cache-limit-default", "ui_scale_pct = 100\n");
        assert_eq!(
            loaded.cache_limit_mb,
            crate::cache_prune::DEFAULT_CACHE_LIMIT_MB
        );
    }

    #[test]
    fn broken_or_partial_files_are_tolerated() {
        let s = load_text("partial", "theme = \"dark\"\n[job]\nbpm = 9999\n");
        assert_eq!(s.theme, ThemeChoice::Dark);
        assert_eq!(s.job.bpm, MAX_BPM);
        assert_eq!(s.job.method, SepMethod::Auto);
        assert_eq!(s.job.tier, Tier::Balanced);

        let s = load_text("broken", "this is = = not toml");
        assert_eq!(s, Settings::default());
        // A preset name that no longer exists is dropped.
        let s = load_text("gone", "[job]\nmethod = \"manual\"\npreset = \"gone\"\n");
        assert_eq!(s.job.preset, None);
        assert!(s.job.is_manual());
    }

    #[test]
    fn same_preset_on_both_steps_becomes_that_tier() {
        // What the version with per-step presets wrote.
        let s = load_text(
            "old-steps",
            "[job]\nsep_vocals = \"quality\"\nsep_karaoke = \"quality\"\ndereverb = true\n\
             sep_dereverb = \"quality\"\ngame = \"large\"\nreuse_stems = false\n",
        );
        assert_eq!(s.job.method, SepMethod::Auto);
        assert_eq!(s.job.tier, Tier::Quality);
        assert_eq!(s.job.game(), GameChoice::Large);
        assert_eq!(s.job.dereverb_level, DereverbLevel::Heavy);
        // `reuse_stems` (a removed option) is ignored: cached stems are always reused.
        assert_eq!(s.job.sep_vocals, None);
    }

    #[test]
    fn custom_steps_become_manual_and_are_not_written_back() {
        let dir = temp_dir("old-custom");
        std::fs::write(
            Settings::path(&dir),
            "[job]\nsep = \"custom\"\ndereverb = false\ngame = \"medium\"\n\
             [job.custom]\nkaraoke = \"kara.onnx\"\n",
        )
        .unwrap();
        let s = Settings::load(&dir);
        assert!(s.job.is_manual());
        assert_eq!(s.job.manual.karaoke.as_deref(), Some("kara.onnx"));
        assert_eq!(s.job.manual.vocals, None);
        assert!(!s.job.manual.dereverb);
        assert_eq!(s.job.dereverb_level, DereverbLevel::Off);
        assert_eq!(s.job.manual.game, GameChoice::Medium);
        s.save(&dir).unwrap();
        let text = std::fs::read_to_string(Settings::path(&dir)).unwrap();
        assert!(!text.contains("sep ="), "{text}");
        assert!(!text.contains("[job.custom]"), "{text}");
        assert_eq!(Settings::load(&dir), s);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn catalog() -> ModelCatalog {
        serde_json::from_value(serde_json::json!({
            "sep_modes": {
                "fast": ["kim.onnx", "kara2.onnx"],
                "balanced": ["ft.onnx", "kara2.onnx"],
                "quality": ["bs.ckpt", "mel.ckpt"]
            },
            "dereverb_tiers": {
                "fast": {"balanced": "vr-light.pth", "heavy": "vr.pth"},
                "balanced": {"balanced": "mbr-light.ckpt", "heavy": "mbr.ckpt"},
                "quality": {"balanced": "mbr-light.ckpt", "heavy": "mbr.ckpt"}
            },
            "game_sizes": {}, "shared": [], "models": {}
        }))
        .unwrap()
    }

    /// The defaults with both MIDI tracks turned on (they start off).
    fn with_midi() -> JobOptions {
        JobOptions {
            midi_enabled: true,
            run_main_midi: true,
            run_backing_midi: true,
            ..JobOptions::default()
        }
    }

    #[test]
    fn a_first_run_only_separates_the_stems() {
        let job = JobOptions::default();
        assert!(!job.any_midi());
        assert!(job.export_formats().is_empty());
    }

    #[test]
    fn auto_mode_takes_everything_from_the_tier() {
        let catalog = catalog();
        let mut job = with_midi();
        assert_eq!(job.sep_request(&catalog), Some((SepMode::Balanced, None)));
        assert_eq!(job.sep_model(&catalog, SepStep::Vocals), Some("ft.onnx"));
        assert_eq!(
            job.dereverb_request(&catalog),
            Some(Some("mbr.ckpt".into()))
        );
        assert_eq!(job.game(), GameChoice::Medium);
        job.tier = Tier::Fast;
        job.dereverb_level = DereverbLevel::Heavy;
        assert_eq!(job.dereverb_request(&catalog), Some(Some("vr.pth".into())));
        assert_eq!(job.game(), GameChoice::Small);
        job.dereverb_level = DereverbLevel::Off;
        assert_eq!(job.dereverb_request(&catalog), Some(None));
        // Manual picks are kept but unused in auto mode.
        job.manual.vocals = Some("mine.ckpt".into());
        assert_eq!(job.sep_model(&catalog, SepStep::Vocals), Some("kim.onnx"));
    }

    #[test]
    fn manual_mode_starts_from_the_tier_and_sends_a_custom_pair() {
        let catalog = catalog();
        let mut job = JobOptions {
            method: SepMethod::Manual,
            tier: Tier::Quality,
            ..with_midi()
        };
        assert_eq!(
            job.sep_request(&catalog),
            Some((
                SepMode::Custom,
                Some(CustomSep {
                    vocals: "bs.ckpt".into(),
                    karaoke: "mel.ckpt".into()
                })
            ))
        );
        assert_eq!(
            job.dereverb_request(&catalog),
            Some(Some("mbr-light.ckpt".into()))
        );
        job.manual
            .set_model(SepStep::Karaoke, Some("k.onnx".into()));
        job.manual.dereverb_model = Some("d.ckpt".into());
        assert_eq!(job.sep_model(&catalog, SepStep::Karaoke), Some("k.onnx"));
        assert_eq!(job.dereverb_request(&catalog), Some(Some("d.ckpt".into())));
        job.manual.dereverb = false;
        assert_eq!(job.dereverb_request(&catalog), Some(None));
        job.manual.game = GameChoice::Small;
        assert_eq!(job.game(), GameChoice::Small);
    }

    #[test]
    fn a_level_keeps_the_models_chosen_by_hand() {
        let catalog = catalog();
        let mut job = JobOptions {
            method: SepMethod::Manual,
            ..with_midi()
        };
        job.manual.vocals = Some("mine.ckpt".into());
        job.save_preset("Mine");
        let chosen = job.manual.clone();
        // The tier that is stored already, and another one.
        for tier in [job.tier, Tier::Quality] {
            job.set_level(None);
            assert_eq!(job.level(), None);
            job.set_level(Some(tier));
            assert_eq!(job.level(), Some(tier));
            assert_eq!(job.sep_request(&catalog), Some((tier.into(), None)));
        }
        job.set_level(None);
        assert_eq!(job.manual, chosen);
        assert_eq!(job.preset.as_deref(), Some("Mine"));
        let vocals = job.sep_model(&catalog, SepStep::Vocals);
        assert_eq!(vocals, Some("mine.ckpt"));
    }

    #[test]
    fn presets_save_load_rename_and_delete() {
        let mut job = JobOptions::default();
        job.manual.vocals = Some("a.ckpt".into());
        job.save_preset("  One ");
        assert_eq!(job.preset.as_deref(), Some("One"));
        assert!(!job.preset_modified());
        job.manual.vocals = Some("b.ckpt".into());
        assert!(job.preset_modified());
        job.save_preset("Two");
        job.load_preset("One");
        assert_eq!(job.manual.vocals.as_deref(), Some("a.ckpt"));
        job.rename_preset("One", "Two");
        assert_eq!(
            job.preset.as_deref(),
            Some("One"),
            "a taken name is refused"
        );
        job.rename_preset("One", "Uno");
        assert_eq!(job.preset.as_deref(), Some("Uno"));
        job.save_preset("");
        assert_eq!(job.presets.len(), 2);
        job.delete_preset("Uno");
        assert_eq!(job.preset, None);
        assert_eq!(job.presets.len(), 1);
    }

    #[test]
    fn export_formats_follow_the_checkboxes() {
        let job = JobOptions {
            dawproject: true,
            rpp: false,
            musicxml: true,
            ..with_midi()
        };
        assert_eq!(
            job.export_formats(),
            vec![ExportFormat::Dawproject, ExportFormat::Musicxml]
        );
    }

    #[test]
    fn midi_and_mmo_options_round_trip_and_gate_dereverb() {
        let dir =
            std::env::temp_dir().join(format!("vopre-settings-mmo-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut s = Settings {
            use_gpu: false,
            gpu_limit_pct: 85,
            ui_scale_pct: 120,
            ..Settings::default()
        };
        s.job.midi_enabled = false;
        s.job.run_main_midi = true;
        s.job.run_backing_midi = false;
        s.job.mmo_backing_gain_db = -2.5;
        s.job.mmo_format = vopre_protocol::MmoFormat::Flac;

        assert!(!s.job.effective_main_midi());
        assert!(!s.job.effective_backing_midi());
        assert!(!s.job.any_midi());
        assert!(!s.job.dereverb_on());

        s.save(&dir).unwrap();
        let loaded = Settings::load(&dir);
        assert!(!loaded.use_gpu);
        assert_eq!(loaded.gpu_limit_pct, 85);
        assert_eq!(loaded.ui_scale_pct, 120);

        let clamped = load_text("ui-scale-clamp", "ui_scale_pct = 999\n");
        assert_eq!(clamped.ui_scale_pct, MAX_UI_SCALE_PCT);
        let clamped_low = load_text("ui-scale-clamp-low", "ui_scale_pct = 10\n");
        assert_eq!(clamped_low.ui_scale_pct, MIN_UI_SCALE_PCT);
        assert!(!loaded.job.midi_enabled);
        assert!(loaded.job.run_main_midi);
        assert!(!loaded.job.run_backing_midi);
        assert_eq!(loaded.job.mmo_backing_gain_db, -2.5);
        assert_eq!(loaded.job.mmo_format, vopre_protocol::MmoFormat::Flac);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
