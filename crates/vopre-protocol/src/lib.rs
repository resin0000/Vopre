//! Message types for the Vopre sidecar protocol: JSON-RPC 2.0, one JSON object per line,
//! over the sidecar's stdin/stdout. The full description is in `docs/SIDECAR_PROTOCOL.md`;
//! the Python side is `sidecar/src/vopre_sidecar/api.py`. Keep all three in step and bump
//! [`PROTOCOL_VERSION`] on any incompatible change.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

pub const PROTOCOL_VERSION: u32 = 5;

/// JSON-RPC error codes the sidecar uses.
pub mod error_code {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
    /// Another exclusive job (processing or downloading) is already running.
    pub const BUSY: i64 = -32001;
    /// A method other than `ping`, `initialize`, `set_language` or `shutdown` was called first.
    pub const NOT_INITIALIZED: i64 = -32002;
    /// `job.run` needs models that aren't in the models folder; `data` is [`super::ModelsMissing`].
    pub const MODELS_MISSING: i64 = -32003;
    /// The request stopped because of `$/cancel`.
    pub const REQUEST_CANCELLED: i64 = -32800;
}

/// A request: its method name, what it sends and what it gets back.
pub trait Request {
    const METHOD: &'static str;
    type Params: Serialize;
    type Result: DeserializeOwned;
}

macro_rules! request {
    ($name:ident, $method:literal, $params:ty, $result:ty) => {
        pub enum $name {}
        impl Request for $name {
            const METHOD: &'static str = $method;
            type Params = $params;
            type Result = $result;
        }
    };
}

/// Params for methods that take none.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Empty {}

request!(Ping, "ping", Empty, String);
request!(Initialize, "initialize", InitializeParams, InitializeResult);
request!(SetLanguage, "set_language", LanguageParams, Option<Value>);
request!(ModelsCatalog, "models.catalog", Empty, ModelCatalog);
request!(SongsList, "songs.list", Empty, SongsListResult);
request!(SongsInfo, "songs.info", SongsInfoParams, SongsInfoResult);
request!(
    SongsDelete,
    "songs.delete",
    SongsDeleteParams,
    SongsDeleteResult
);
request!(JobRun, "job.run", JobRunParams, JobResult);
request!(Shutdown, "shutdown", Empty, Option<Value>);

/// Notification the client sends to cancel a running request.
pub const CANCEL_METHOD: &str = "$/cancel";

// ---------------------------------------------------------------------------
// initialize / set_language
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "zhtw")]
    ZhTw,
    #[serde(rename = "zhcn")]
    ZhCn,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "ko")]
    Ko,
}

impl Language {
    pub const ALL: [Self; 5] = [Self::En, Self::ZhTw, Self::ZhCn, Self::Ja, Self::Ko];

    /// BCP 47 tag, as used by the app's locale files (`zh-TW`, `zh-CN`, `en`, `ja`, `ko`).
    pub fn locale(self) -> &'static str {
        match self {
            Self::ZhTw => "zh-TW",
            Self::ZhCn => "zh-CN",
            Self::En => "en",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    pub fn from_locale(tag: &str) -> Option<Self> {
        let tag = tag.to_ascii_lowercase().replace('_', "-");
        if tag.starts_with("zh-cn")
            || tag.starts_with("zh-hans")
            || tag.starts_with("zh-sg")
            || tag == "zhcn"
        {
            Some(Self::ZhCn)
        } else if tag.starts_with("zh") || tag == "zhtw" {
            Some(Self::ZhTw)
        } else if tag.starts_with("ja") {
            Some(Self::Ja)
        } else if tag.starts_with("ko") {
            Some(Self::Ko)
        } else if tag.starts_with("en") {
            Some(Self::En)
        } else {
            None
        }
    }

    /// The language's own name, for a language picker.
    pub fn native_name(self) -> &'static str {
        match self {
            Self::ZhTw => "繁體中文",
            Self::ZhCn => "简体中文",
            Self::En => "English",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct InitializeParams {
    pub protocol: u32,
    /// Language for text the sidecar writes (Song Info, summaries, error messages).
    pub language: Option<Language>,
}

impl InitializeParams {
    pub fn new(language: Option<Language>) -> Self {
        Self {
            protocol: PROTOCOL_VERSION,
            language,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LanguageParams {
    pub language: Language,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InitializeResult {
    pub protocol: u32,
    /// The interpreter's pid (on Windows the venv launcher that was spawned has another one).
    pub pid: u32,
    pub sidecar_version: String,
    pub python: String,
    pub torch: Option<String>,
    pub onnxruntime: String,
    pub device: DeviceInfo,
    pub cpu_threads: u32,
    pub paths: EnginePaths,
    /// How long importing torch and the model libraries took.
    pub load_seconds: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceInfo {
    pub status: DeviceStatus,
    pub use_gpu: bool,
    pub gpu_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceStatus {
    /// NVIDIA GPU in use.
    Cuda,
    /// Apple Silicon GPU (Metal Performance Shaders) in use.
    Mps,
    /// The CPU build of torch is installed (a choice, not a fault).
    CpuBuild,
    /// The CUDA build is installed but no usable GPU was found (often an old driver).
    NoGpu,
    #[serde(other)]
    Unknown,
}

impl DeviceStatus {
    /// A GPU the engine can run on (NVIDIA or Apple Silicon).
    pub fn has_gpu(self) -> bool {
        matches!(self, Self::Cuda | Self::Mps)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct EnginePaths {
    pub data: PathBuf,
    pub models: PathBuf,
    pub songs: PathBuf,
}

// ---------------------------------------------------------------------------
// models
// ---------------------------------------------------------------------------

/// Every model file the engine can use and where it comes from. The sidecar builds this from
/// audio-separator's own model list (plus the GAME and beat_this checkpoints); the frontend
/// downloads the files. The sidecar itself never downloads models.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelCatalog {
    /// Separation tier ("fast", "balanced", "quality") → the model ids it needs.
    pub sep_modes: BTreeMap<String, Vec<String>>,
    /// De-reverb model by tier (the keys of [`Self::sep_modes`]) and strength ("balanced",
    /// "heavy"). De-reverb is optional, so these models aren't in [`Self::shared`].
    #[serde(default)]
    pub dereverb_tiers: BTreeMap<String, BTreeMap<String, String>>,
    /// Lead-vocal transcription size ("small", "medium", "large") → the model ids it needs.
    pub game_sizes: BTreeMap<String, Vec<String>>,
    /// Opt-in lyric alignment models by language ("zh", "ja") → the model ids it needs.
    #[serde(default)]
    pub lyric_models: BTreeMap<String, Vec<String>>,
    /// Opt-in duet separation by mode ([`DuetMode::as_str`]) → the model ids it needs.
    #[serde(default)]
    pub duet_models: BTreeMap<String, Vec<String>>,
    /// Model ids that are always needed (beat detection, audio-separator's lists).
    pub shared: Vec<String>,
    /// Model id → its files. Has every id used anywhere in the catalog, including every
    /// key of [`Self::separators`].
    pub models: BTreeMap<String, ModelSpec>,
    /// Every model the installed audio-separator can load (about 170), by model id (its
    /// filename, e.g. `UVR_MDXNET_KARA_2.onnx`), for the model browser and the Custom
    /// separation mode. Includes the ones the presets use.
    #[serde(default)]
    pub separators: BTreeMap<String, SeparatorInfo>,
}

/// What a model is used for, as reported by the sidecar in `models.catalog`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogRole {
    Vocals,
    Karaoke,
    Dereverb,
    Transcription,
    HarmonyTranscription,
    BeatDetection,
    SepLists,
    LyricAlign,
    LyricAsr,
    LyricG2p,
    Duet,
    #[serde(other)]
    Shared,
}

impl From<SepStep> for CatalogRole {
    fn from(step: SepStep) -> Self {
        match step {
            SepStep::Vocals => Self::Vocals,
            SepStep::Karaoke => Self::Karaoke,
            SepStep::Dereverb => Self::Dereverb,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelSpec {
    /// Display name, e.g. `Kim Vocal 2` or `GAME small`. Missing from older sidecars; use
    /// [`ModelCatalog::display_name`], which falls back to the id.
    #[serde(default)]
    pub name: Option<String>,
    /// Architecture or runtime label (e.g. `MDXC`, `ONNX`, `PyTorch`). Missing from older
    /// sidecars; use [`ModelCatalog::model_arch`].
    #[serde(default)]
    pub arch: Option<String>,
    /// What this model is used for. Missing from older sidecars; use [`ModelCatalog::model_role`].
    #[serde(default)]
    pub role: Option<CatalogRole>,
    /// Approximate download size, for "about 1.2 GB" before the download starts.
    /// 0 when unknown (most audio-separator models); see `vopre_env::model_sizes`.
    pub size_mb: u32,
    pub files: Vec<ModelFile>,
    /// Folders under `<data>/models` that the sidecar unpacks from zipped `files` at run time
    /// (e.g. `tifa-1.0-onnx`). Removed together with `files` when the model is deleted.
    #[serde(default)]
    pub unpacked_dirs: Vec<String>,
}

/// What audio-separator says about one of its models.
#[derive(Debug, Clone, Deserialize)]
pub struct SeparatorInfo {
    /// Display name without the architecture prefix, e.g. `UVR-MDX-NET Karaoke 2`.
    pub name: String,
    /// audio-separator's architecture group: `VR`, `MDX`, `MDXC` (includes RoFormer) or `Demucs`.
    pub arch: String,
    /// Output stems, lower case (`vocals`, `instrumental`, `drums`, ...). Empty when
    /// audio-separator's list doesn't say.
    pub stems: Vec<String>,
    /// Benchmark SDR (dB, higher is better) per stem, when audio-separator has scores.
    pub sdr: BTreeMap<String, f64>,
    /// The Custom-mode steps this model fits. Empty: download only, not for jobs.
    pub steps: Vec<SepStep>,
}

/// A step of the vocal processing: two separation steps, then optional de-reverb.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SepStep {
    /// Step 1: song → vocals + instrumental.
    Vocals,
    /// Step 2: vocals → lead vocal + backing vocals (karaoke / BVE models).
    Karaoke,
    /// Step 3 (optional): lead and backing vocal → dry copies, used only for MIDI.
    Dereverb,
}

impl SepStep {
    pub const ALL: [Self; 3] = [Self::Vocals, Self::Karaoke, Self::Dereverb];

    /// The protocol's name for the step (`vocals`, `karaoke`, `dereverb`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vocals => "vocals",
            Self::Karaoke => "karaoke",
            Self::Dereverb => "dereverb",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelFile {
    /// Where to download it from first.
    pub url: String,
    /// Other places that serve the same file, tried in order when `url` fails.
    #[serde(default)]
    pub mirrors: Vec<String>,
    /// Where the file goes, relative to the models folder, with `/` separators.
    pub path: String,
    /// Exact size in bytes, when known.
    pub size: Option<u64>,
    /// Lower-case hex SHA-256, when known.
    pub sha256: Option<String>,
}

impl ModelFile {
    /// `url`, then the mirrors.
    pub fn sources(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.url.as_str()).chain(self.mirrors.iter().map(String::as_str))
    }
}

/// Optional MIDI transcription targets passed to [`ModelCatalog::required_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiModelPlan<'a> {
    pub run_main: bool,
    pub run_backing: bool,
    pub dereverb: Option<&'a str>,
    pub game_size: GameSize,
}

impl ModelCatalog {
    /// Model ids a job needs, in download order. `custom` is only read for
    /// [`SepMode::Custom`]; Custom without it needs no separation models. `dereverb` is the
    /// de-reverb model ([`JobRunParams::dereverb`]); `None` when it is off.
    pub fn required<'a>(
        &'a self,
        sep_mode: SepMode,
        custom: Option<&'a CustomSep>,
        dereverb: Option<&'a str>,
        game_size: GameSize,
    ) -> Vec<&'a str> {
        self.required_for(
            JobMode::Separate,
            sep_mode,
            custom,
            Some(MidiModelPlan {
                run_main: true,
                run_backing: true,
                dereverb,
                game_size,
            }),
        )
    }

    /// Model ids a job needs for a specific mode and MIDI targets, in download order.
    pub fn required_for<'a>(
        &'a self,
        mode: JobMode,
        sep_mode: SepMode,
        custom: Option<&'a CustomSep>,
        midi: Option<MidiModelPlan<'a>>,
    ) -> Vec<&'a str> {
        let sep: Vec<&str> = match (sep_mode, custom) {
            (SepMode::Custom, Some(c)) => vec![c.vocals.as_str(), c.karaoke.as_str()],
            (SepMode::Custom, None) => Vec::new(),
            _ => self
                .sep_modes
                .get(sep_mode.as_str())
                .into_iter()
                .flatten()
                .map(String::as_str)
                .collect(),
        };
        let active_midi = midi.filter(|_| mode == JobMode::Separate);
        let run_main = active_midi.is_some_and(|m| m.run_main);
        let run_backing = active_midi.is_some_and(|m| m.run_backing);
        let derev = active_midi.filter(|m| m.run_main).and_then(|m| m.dereverb);
        let game = active_midi
            .filter(|m| m.run_main)
            .and_then(|m| self.game_sizes.get(m.game_size.as_str()))
            .into_iter()
            .flatten()
            .map(String::as_str);
        let any_midi = run_main || run_backing;
        let shared = self
            .shared
            .iter()
            .map(String::as_str)
            .filter(|&id| self.shared_needed(id, mode, any_midi, run_backing));
        let mut ids: Vec<&str> = Vec::new();
        for id in sep.into_iter().chain(derev).chain(game).chain(shared) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    /// Every model a `job.run` request needs, with its role, in download order (matching
    /// `sidecar/api.py`: separation, de-reverb, transcription, shared, then opt-in lyrics).
    pub fn required_for_job<'a>(&'a self, params: &'a JobRunParams) -> Vec<(&'a str, CatalogRole)> {
        let mut out: Vec<(&'a str, CatalogRole)> = Vec::new();
        let mut push = |id: &'a str, role: CatalogRole| {
            if !out.iter().any(|(seen, _)| *seen == id) {
                out.push((id, role));
            }
        };
        if !matches!(params.source, Source::Song { .. }) {
            for step in [SepStep::Vocals, SepStep::Karaoke] {
                let id = match (&params.custom_sep, step) {
                    (Some(custom), SepStep::Vocals) => Some(custom.vocals.as_str()),
                    (Some(custom), _) => Some(custom.karaoke.as_str()),
                    (None, step) => self.preset_model(params.sep_mode, step),
                };
                if let Some(id) = id {
                    push(id, step.into());
                }
            }
        }
        let separate = params.mode == JobMode::Separate;
        if separate
            && !matches!(params.source, Source::Song { .. })
            && let Some(duet) = params.duet
        {
            for id in self.duet_models.get(duet.as_str()).into_iter().flatten() {
                push(id.as_str(), CatalogRole::Duet);
            }
        }
        let run_main = separate && params.run_main_midi;
        let run_backing = separate && params.run_backing_midi;
        if run_main && let Some(id) = params.dereverb.as_deref() {
            push(id, CatalogRole::Dereverb);
        }
        if run_main {
            let game = params.midi.game_model_size.as_str();
            for id in self.game_sizes.get(game).into_iter().flatten() {
                push(id.as_str(), CatalogRole::Transcription);
            }
        }
        let any_midi = run_main || run_backing;
        for id in &self.shared {
            let id = id.as_str();
            if self.shared_needed(id, params.mode, any_midi, run_backing) {
                push(id, self.model_role(id).unwrap_or(CatalogRole::Shared));
            }
        }
        if separate
            && let Some(lyric) = &params.lyric
            && lyric.enabled
        {
            // Without the main MIDI the lyrics are only saved as text: no alignment models,
            // just the Japanese reading model when romaji is asked for and lyrics are pasted.
            let has_text = !lyric.reference_lyrics.trim().is_empty();
            let text_only_ja_romaji = !run_main
                && lyric.include_romanization
                && lyric.language == LyricLanguage::Ja
                && has_text;
            for id in self.lyric_required(lyric.language) {
                let role = self.model_role(id).unwrap_or(CatalogRole::LyricAlign);
                if run_main || (text_only_ja_romaji && role == CatalogRole::LyricG2p) {
                    push(id, role);
                }
            }
        }
        out
    }

    fn shared_needed(&self, id: &str, mode: JobMode, any_midi: bool, run_backing: bool) -> bool {
        match self.model_role(id) {
            Some(CatalogRole::SepLists) => true,
            Some(CatalogRole::HarmonyTranscription) => mode == JobMode::Separate && run_backing,
            Some(CatalogRole::BeatDetection) => mode == JobMode::Separate,
            _ => mode == JobMode::Separate && any_midi,
        }
    }

    /// What a model is used for: from `models[id].role`, else `separators[id].steps`, else a
    /// legacy fallback for sidecars that don't send `role`. `None` for download-only separators.
    pub fn model_role(&self, id: &str) -> Option<CatalogRole> {
        if let Some(role) = self.models.get(id).and_then(|m| m.role) {
            return Some(role);
        }
        if self
            .duet_models
            .values()
            .any(|ids| ids.iter().any(|x| x == id))
        {
            return Some(CatalogRole::Duet);
        }
        if let Some(sep) = self.separators.get(id) {
            return sep.steps.first().copied().map(CatalogRole::from);
        }
        if self
            .game_sizes
            .values()
            .any(|ids| ids.iter().any(|x| x == id))
            || id.starts_with("game:")
        {
            return Some(CatalogRole::Transcription);
        }
        Some(match id {
            "audio-separator:lists" => CatalogRole::SepLists,
            "beat_this" => CatalogRole::BeatDetection,
            "dettato" => CatalogRole::HarmonyTranscription,
            "lyric:tifa" => CatalogRole::LyricAlign,
            "lyric:pinyin_asr" | "lyric:romaji_asr" => CatalogRole::LyricAsr,
            "lyric:kashi_g2p" => CatalogRole::LyricG2p,
            _ => CatalogRole::Shared,
        })
    }

    /// Architecture or runtime label for a model (`MDXC`, `ONNX`, `PyTorch`, …), falling back to
    /// its role or `"AI"` when an older sidecar doesn't send `arch`.
    pub fn model_arch<'a>(&'a self, id: &'a str) -> &'a str {
        if let Some(arch) = self
            .separators
            .get(id)
            .map(|s| s.arch.trim())
            .filter(|a| !a.is_empty())
        {
            return arch;
        }
        if let Some(arch) = self
            .models
            .get(id)
            .and_then(|m| m.arch.as_deref())
            .map(str::trim)
            .filter(|a| !a.is_empty())
        {
            return arch;
        }
        match self.model_role(id) {
            Some(CatalogRole::Transcription | CatalogRole::LyricAsr | CatalogRole::LyricG2p) => {
                "ONNX"
            }
            Some(CatalogRole::BeatDetection | CatalogRole::HarmonyTranscription) => "PyTorch",
            Some(CatalogRole::LyricAlign) => "PyTorch / ONNX",
            Some(CatalogRole::SepLists) => "Catalog",
            _ => "AI",
        }
    }

    /// Separator model ids that fit `step`, best benchmark first (models without a score last,
    /// then by name).
    pub fn separators_for(&self, step: SepStep) -> Vec<&str> {
        let mut ids: Vec<(&str, &SeparatorInfo)> = self
            .separators
            .iter()
            .filter(|(_, info)| info.steps.contains(&step))
            .map(|(id, info)| (id.as_str(), info))
            .collect();
        let score = |info: &SeparatorInfo| info.sdr.get("vocals").copied();
        ids.sort_by(|a, b| {
            score(b.1)
                .partial_cmp(&score(a.1))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.1.name.cmp(&b.1.name))
        });
        ids.into_iter().map(|(id, _)| id).collect()
    }

    /// The model a tier ([`SepMode::Fast`], [`SepMode::Balanced`], [`SepMode::Quality`]) uses
    /// for one step; for de-reverb, its balanced strength. `None` for [`SepMode::Custom`] or a
    /// tier the catalog doesn't list.
    pub fn preset_model(&self, mode: SepMode, step: SepStep) -> Option<&str> {
        let ix = match step {
            SepStep::Vocals => 0,
            SepStep::Karaoke => 1,
            SepStep::Dereverb => {
                return self.dereverb_model(mode, DereverbStrength::Balanced);
            }
        };
        self.sep_modes
            .get(mode.as_str())
            .and_then(|ids| ids.get(ix))
            .map(String::as_str)
    }

    /// The de-reverb model of a tier at one strength.
    pub fn dereverb_model(&self, mode: SepMode, strength: DereverbStrength) -> Option<&str> {
        self.dereverb_tiers
            .get(mode.as_str())
            .and_then(|tier| tier.get(strength.as_str()))
            .map(String::as_str)
    }

    /// A model's display name: the catalog's name, else the separator's, else the id.
    pub fn display_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.models
            .get(id)
            .and_then(|m| m.name.as_deref())
            .or_else(|| self.separators.get(id).map(|s| s.name.as_str()))
            .unwrap_or(id)
    }

    /// Opt-in lyric alignment model ids for `lang` ("zh" / "ja").
    pub fn lyric_required(&self, lang: LyricLanguage) -> Vec<&str> {
        self.lyric_models
            .get(lang.as_str())
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect()
    }
}

/// `data` of a [`error_code::MODELS_MISSING`] error.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelsMissing {
    pub missing: Vec<String>,
}

// ---------------------------------------------------------------------------
// songs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct SongsListResult {
    pub songs: Vec<Song>,
}

/// A song Vopre made: one with cached stems, or one whose finished files are still there.
/// `name` alone doesn't tell songs apart, as two of them in different folders can share it;
/// `(name, dir)` does.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Song {
    pub name: String,
    pub dir: PathBuf,
    /// When its newest finished file was written (Unix seconds); without any, its cache.
    #[serde(default)]
    pub modified: i64,
    /// At least one of the separated tracks is in `dir`.
    #[serde(default)]
    pub has_stems: bool,
    /// Lead or backing vocal MIDI.
    #[serde(default)]
    pub has_midi: bool,
    /// `08_Lyrics.txt`
    #[serde(default)]
    pub has_lyrics: bool,
    /// A backing track (Music Minus One) in any format.
    #[serde(default)]
    pub has_mmo: bool,
    /// Whether a job with [`Source::Song`] can run: its raw stems are cached and `dir` can be
    /// written to.
    #[serde(default)]
    pub can_redo: bool,
}

/// Describe a processed song without running anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SongsInfoParams {
    /// [`Song::name`]
    pub name: String,
    /// [`Song::dir`]. `None`: the song of this name that has the cache, else the newest one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SongsInfoResult {
    pub dir: PathBuf,
    /// The tempo of the song's MIDI files, written as in [`JobResult::bpm`]; empty without any.
    pub bpm: String,
    /// Whether `songs.delete` would accept the song.
    pub can_delete: bool,
    /// As [`Song::can_redo`].
    #[serde(default)]
    pub can_redo: bool,
    /// Lead or backing vocal MIDI.
    #[serde(default)]
    pub has_midi: bool,
    #[serde(default)]
    pub has_main_midi: bool,
    #[serde(default)]
    pub has_backing_midi: bool,
    /// Silence at the start of the separated tracks and the MIDI, in seconds. `None` when it
    /// isn't known: then [`Self::preview`] leaves out what it would put out of step.
    #[serde(default)]
    pub lead_in_sec: Option<f64>,
    /// As [`JobResult::key`]; `None` when it isn't known.
    #[serde(default)]
    pub key: Option<Localized>,
    /// Harmony parts found by the last job that made backing MIDI (0: none); `None` when it
    /// isn't known.
    #[serde(default)]
    pub backing_voices: Option<u32>,
    /// As [`JobResult::preview`], from the files that are still there.
    pub preview: Vec<PreviewTrack>,
}

/// Delete what Vopre made for a song: its outputs in `dir`, and its cache if that isn't
/// another song's of this name. Only a song of `songs.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SongsDeleteParams {
    /// [`Song::name`] or [`JobResult::song`]
    pub name: String,
    /// [`Song::dir`] or [`JobResult::song_dir`]
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SongsDeleteResult {
    /// Files left in the folder because Vopre didn't make them.
    pub kept: Vec<String>,
}

// ---------------------------------------------------------------------------
// job.run
// ---------------------------------------------------------------------------

/// Where the audio comes from. Serialized as `{"file": ...}`, `{"url": ...}` or
/// `{"song": ..., "dir": ...}` (`dir` only when given).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A local WAV / FLAC / MP3 file: separate it, then make MIDI.
    File(PathBuf),
    /// A YouTube link: download, separate, make MIDI.
    Url(String),
    /// A song processed before: redo the MIDI or make a backing track from its cached stems.
    Song {
        /// [`Song::name`]
        name: String,
        /// [`Song::dir`], the folder of the song that was opened. The job writes there, or
        /// fails before it writes anything. `None`: the folder the song's cache remembers.
        dir: Option<PathBuf>,
    },
}

impl Serialize for Source {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::File(path) => map.serialize_entry("file", path)?,
            Self::Url(url) => map.serialize_entry("url", url)?,
            Self::Song { name, dir } => {
                map.serialize_entry("song", name)?;
                if let Some(dir) = dir {
                    map.serialize_entry("dir", dir)?;
                }
            }
        }
        map.end()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SepMode {
    #[default]
    Fast,
    Balanced,
    Quality,
    /// The user's own two models; [`JobRunParams::custom_sep`] says which.
    Custom,
}

impl SepMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Balanced => "balanced",
            Self::Quality => "quality",
            Self::Custom => "custom",
        }
    }
}

/// How much reverb a tier's de-reverb model takes out ([`ModelCatalog::dereverb_tiers`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DereverbStrength {
    /// Keeps a little room.
    Balanced,
    /// Takes out the most.
    Heavy,
}

impl DereverbStrength {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::Heavy => "heavy",
        }
    }
}

/// The two models of [`SepMode::Custom`], by model id (keys of [`ModelCatalog::separators`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomSep {
    /// Step 1 model: song → vocals + instrumental.
    pub vocals: String,
    /// Step 2 model: vocals → lead + backing.
    pub karaoke: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameSize {
    #[default]
    Small,
    Medium,
    Large,
}

impl GameSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Dawproject,
    Rpp,
    Musicxml,
}

/// How notes are pulled onto the beat grid (when `quantize_strength` > 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuantizeMode {
    /// Re-notate each phrase as a readable score (dynamic programming over note values).
    #[default]
    Smart,
    /// Move each onset part of the way toward the nearest grid line.
    Soft,
}

impl QuantizeMode {
    pub const ALL: [Self; 2] = [Self::Smart, Self::Soft];
}

/// The finest grid notes snap to, as subdivisions of a beat (a quarter note).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(into = "u32", try_from = "u32")]
pub enum QuantizeGrid {
    /// 1/16 notes.
    #[default]
    Sixteenth,
    /// 1/32 notes.
    ThirtySecond,
    /// 1/64 notes.
    SixtyFourth,
}

impl QuantizeGrid {
    pub const ALL: [Self; 3] = [Self::Sixteenth, Self::ThirtySecond, Self::SixtyFourth];

    pub fn per_beat(self) -> u32 {
        match self {
            Self::Sixteenth => 4,
            Self::ThirtySecond => 8,
            Self::SixtyFourth => 16,
        }
    }
}

impl From<QuantizeGrid> for u32 {
    fn from(grid: QuantizeGrid) -> u32 {
        grid.per_beat()
    }
}

impl TryFrom<u32> for QuantizeGrid {
    type Error = String;
    fn try_from(v: u32) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|g| g.per_beat() == v)
            .ok_or_else(|| format!("quantize grid must be 4, 8 or 16, not {v}"))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MidiSettings {
    pub game_model_size: GameSize,
    pub auto_backing_voices: bool,
    pub backing_voices: u32,
    /// 0 = the song's remembered tempo, else detect the BPM.
    pub manual_bpm: f64,
    /// Remember `manual_bpm` for the song once the job is done.
    pub remember_bpm: bool,
    /// 0 = no quantizing.
    pub quantize_strength: f64,
    pub quantize_mode: QuantizeMode,
    #[serde(rename = "quantize_grid_div")]
    pub quantize_grid: QuantizeGrid,
    pub export_formats: Vec<ExportFormat>,
}

impl Default for MidiSettings {
    fn default() -> Self {
        Self {
            game_model_size: GameSize::Small,
            auto_backing_voices: true,
            backing_voices: 2,
            manual_bpm: 0.0,
            remember_bpm: false,
            quantize_strength: 0.5,
            quantize_mode: QuantizeMode::Smart,
            quantize_grid: QuantizeGrid::Sixteenth,
            export_formats: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricLanguage {
    Zh,
    #[default]
    Ja,
}

impl LyricLanguage {
    pub const ALL: [Self; 2] = [Self::Ja, Self::Zh];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::Ja => "ja",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LyricSettings {
    pub enabled: bool,
    pub language: LyricLanguage,
    pub include_romanization: bool,
    pub reference_lyrics: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobMode {
    /// Separate into instrumental, lead vocal and backing vocals (+ optional MIDI).
    #[default]
    Separate,
    /// Music Minus One: mix instrumental + backing vocals into one file without saving Main.
    Mmo,
}

/// How `job.run` splits the vocals into two singers ([`JobRunParams::duet`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuetMode {
    MaleFemale,
    /// Any two singers.
    Singers,
}

impl DuetMode {
    pub const ALL: [Self; 2] = [Self::MaleFemale, Self::Singers];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MaleFemale => "male_female",
            Self::Singers => "singers",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MmoFormat {
    #[default]
    Wav,
    Flac,
    Mp3,
}

impl MmoFormat {
    pub const ALL: [Self; 3] = [Self::Wav, Self::Flac, Self::Mp3];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Mp3 => "mp3",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct JobRunParams {
    pub source: Source,
    pub mode: JobMode,
    pub sep_mode: SepMode,
    /// Required when `sep_mode` is Custom, otherwise left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_sep: Option<CustomSep>,
    /// De-reverb model id (a key of [`ModelCatalog::separators`] that fits
    /// [`SepStep::Dereverb`]); `None` turns de-reverb off. Always sent: `null` means off.
    /// It only changes the copies MIDI is made from, never the stems in the pack.
    pub dereverb: Option<String>,
    pub run_main_midi: bool,
    pub run_backing_midi: bool,
    pub mmo_backing_gain_db: f64,
    pub mmo_format: MmoFormat,
    pub use_gpu: bool,
    pub gpu_limit_pct: u32,
    /// Optional path to an official high-quality instrumental file to align and use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inst_file: Option<PathBuf>,
    /// The official instrumental as a YouTube link instead of a file (at most one of the two).
    /// It is only downloaded when the song has to be separated again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inst_url: Option<String>,
    /// Optional base folder for outputs (`<output_dir>/<song_name>`). Defaults to `<data>/songs`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_dir: Option<PathBuf>,
    /// Optional opt-in lyric alignment and `.txt` export settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyric: Option<LyricSettings>,
    /// Reuse cached stems when the same song was separated before with the same models.
    pub reuse_stem_cache: bool,
    /// For a YouTube source: also keep its video, muted and aligned with the stems.
    pub keep_video: bool,
    /// Also split the vocals into two singers, each into lead and harmony; `None` is off.
    pub duet: Option<DuetMode>,
    pub midi: MidiSettings,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JobResult {
    pub song: String,
    pub song_dir: PathBuf,
    #[serde(default)]
    pub mode: JobMode,
    pub reused_stems: bool,
    /// Short Markdown summary.
    pub summary_md: Localized,
    #[serde(default)]
    pub bpm: String,
    pub key: Localized,
    #[serde(default)]
    pub pad_sec: f64,
    #[serde(default)]
    pub backing_voices: u32,
    pub stems: Stems,
    pub midi: VocalMidi,
    /// What the done screen can play, in display order.
    #[serde(default)]
    pub preview: Vec<PreviewTrack>,
}

/// An audio file to listen to. All of a job's tracks share the timeline of its output files.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PreviewTrack {
    pub kind: PreviewKind,
    pub path: PathBuf,
    /// Seconds on the timeline before the file starts.
    #[serde(default)]
    pub lead_in_sec: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewKind {
    /// The song as it was before separation.
    Original,
    Instrumental,
    MainVocal,
    BackingVocal,
    Mmo,
    MaleLead,
    MaleHarmony,
    FemaleLead,
    FemaleHarmony,
    #[serde(rename = "singer1_lead")]
    Singer1Lead,
    #[serde(rename = "singer1_harmony")]
    Singer1Harmony,
    #[serde(rename = "singer2_lead")]
    Singer2Lead,
    #[serde(rename = "singer2_harmony")]
    Singer2Harmony,
}

impl PreviewKind {
    /// One of the four stems of a duet separation.
    pub fn is_duet(self) -> bool {
        !matches!(
            self,
            Self::Original
                | Self::Instrumental
                | Self::MainVocal
                | Self::BackingVocal
                | Self::Mmo
        )
    }
}

/// Text the sidecar writes once per language (`{"zhtw": ..., "en": ..., "ja": ...}`), so a
/// finished or failed job follows a later language switch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Localized(std::collections::HashMap<Language, String>);

impl Localized {
    /// The text in `language`, else in any language the sidecar sent.
    pub fn get(&self, language: Language) -> &str {
        self.0
            .get(&language)
            .or_else(|| Language::ALL.iter().find_map(|l| self.0.get(l)))
            .map_or("", String::as_str)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Stems {
    #[serde(default)]
    pub instrumental: Option<PathBuf>,
    #[serde(default)]
    pub main_vocal: Option<PathBuf>,
    #[serde(default)]
    pub backing_vocal: Option<PathBuf>,
    #[serde(default)]
    pub mmo: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct VocalMidi {
    #[serde(default)]
    pub main_vocal: Option<PathBuf>,
    #[serde(default)]
    pub backing_vocal: Option<PathBuf>,
}

/// Processing stages, in order. The frontend owns their display text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    ProbeSource,
    PrepareAudio,
    SepVocals,
    SepKaraoke,
    Duet,
    Dereverb,
    BeatGrid,
    AnalyzeKey,
    PadStems,
    MainMidi,
    BackingMidi,
    MixMmo,
    Video,
    Export,
    #[serde(other)]
    Unknown,
}

// ---------------------------------------------------------------------------
// Notifications (sidecar → client)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct JobProgress {
    /// The id of the `job.run` request.
    pub request: Value,
    /// Progress of the whole job, 0 to 1.
    pub fraction: f64,
    pub stage: Stage,
    /// Progress inside `stage`, 0 to 1; `None` when the stage can't measure it.
    #[serde(default)]
    pub step_fraction: Option<f64>,
    /// The song's name ([`JobResult::song`]) and folder, from the message on that is sent before
    /// the job writes any file of the song. Close the song's files then.
    #[serde(default)]
    pub song: Option<String>,
    #[serde(default)]
    pub song_dir: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub enum Notification {
    JobProgress(JobProgress),
    /// A notification this client doesn't know (newer sidecar); safe to ignore.
    Other {
        method: String,
        params: Value,
    },
}

impl Notification {
    pub fn parse(method: &str, params: Value) -> Self {
        let typed = match method {
            "job.progress" => serde_json::from_value(params.clone()).map(Self::JobProgress),
            _ => {
                return Self::Other {
                    method: method.to_owned(),
                    params,
                };
            }
        };
        typed.unwrap_or_else(|_| Self::Other {
            method: method.to_owned(),
            params,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn source_is_externally_tagged() {
        let p = JobRunParams {
            source: Source::File("a.flac".into()),
            mode: JobMode::Separate,
            sep_mode: SepMode::Fast,
            custom_sep: None,
            dereverb: None,
            run_main_midi: true,
            run_backing_midi: true,
            mmo_backing_gain_db: 0.0,
            mmo_format: MmoFormat::Wav,
            use_gpu: true,
            gpu_limit_pct: 100,
            inst_file: None,
            inst_url: None,
            output_dir: None,
            lyric: None,
            reuse_stem_cache: true,
            keep_video: false,
            duet: None,
            midi: MidiSettings::default(),
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["source"], json!({"file": "a.flac"}));
        assert_eq!(v["sep_mode"], "fast");
        assert!(v.get("custom_sep").is_none());
        // Off is sent as null: a missing key means the sidecar's default.
        assert_eq!(v.get("dereverb"), Some(&Value::Null));
        assert_eq!(v["midi"]["game_model_size"], "small");
        assert_eq!(v["midi"]["remember_bpm"], false);

        let custom = JobRunParams {
            sep_mode: SepMode::Custom,
            custom_sep: Some(CustomSep {
                vocals: "v.onnx".into(),
                karaoke: "k.ckpt".into(),
            }),
            ..p
        };
        let v = serde_json::to_value(&custom).unwrap();
        assert_eq!(v["sep_mode"], "custom");
        assert_eq!(
            v["custom_sep"],
            json!({"vocals": "v.onnx", "karaoke": "k.ckpt"})
        );
    }

    #[test]
    fn songs_info_reads_what_the_sidecar_sends() {
        let info: SongsInfoResult = serde_json::from_value(json!({
            "dir": "songs/Demo", "bpm": "140", "can_delete": true,
            "preview": [{"kind": "original", "path": "a.wav", "lead_in_sec": 0.71}]
        }))
        .unwrap();
        assert_eq!((info.bpm.as_str(), info.can_delete), ("140", true));
        assert_eq!(info.preview[0].kind, PreviewKind::Original);
        assert_eq!(info.preview[0].lead_in_sec, 0.71);
        // Not known, or from an older sidecar
        assert!(!info.can_redo && !info.has_midi);
        assert!(info.lead_in_sec.is_none() && info.key.is_none() && info.backing_voices.is_none());

        let info: SongsInfoResult = serde_json::from_value(json!({
            "dir": "songs/Demo", "bpm": "140", "can_delete": true, "can_redo": true,
            "has_midi": true, "has_main_midi": false, "has_backing_midi": true,
            "lead_in_sec": 1.5, "key": {"en": "A Minor"}, "backing_voices": 2, "preview": []
        }))
        .unwrap();
        assert!(info.can_redo && info.has_midi && !info.has_main_midi && info.has_backing_midi);
        assert_eq!(
            (info.lead_in_sec, info.backing_voices),
            (Some(1.5), Some(2))
        );
        assert_eq!(info.key.unwrap().get(Language::En), "A Minor");
    }

    #[test]
    fn songs_list_reads_old_and_new_entries() {
        let list: SongsListResult = serde_json::from_value(json!({"songs": [
            {"name": "New", "dir": "songs/New", "modified": 1_766_534_400, "has_stems": true,
             "has_midi": true, "has_lyrics": true, "has_mmo": true, "can_redo": true},
            {"name": "Old", "dir": "songs/Old"}
        ]}))
        .unwrap();
        let [new, old] = &list.songs[..] else {
            panic!("expected two songs");
        };
        assert_eq!(new.modified, 1_766_534_400);
        assert!(new.has_stems && new.has_midi && new.has_lyrics && new.has_mmo && new.can_redo);
        assert_eq!(
            (old.modified, old.has_stems, old.can_redo),
            (0, false, false)
        );
    }

    #[test]
    fn the_folder_of_a_song_is_sent_only_when_known() {
        let info = |dir: Option<&str>| SongsInfoParams {
            name: "Demo".into(),
            dir: dir.map(PathBuf::from),
        };
        let source = |dir: Option<&str>| Source::Song {
            name: "Demo".into(),
            dir: dir.map(PathBuf::from),
        };
        let json = |value| serde_json::to_value(value).unwrap();
        assert_eq!(json(info(None)), json!({"name": "Demo"}));
        assert_eq!(json(info(Some("d"))), json!({"name": "Demo", "dir": "d"}));
        let json = |value| serde_json::to_value(value).unwrap();
        assert_eq!(json(source(None)), json!({"song": "Demo"}));
        assert_eq!(json(source(Some("d"))), json!({"song": "Demo", "dir": "d"}));
        assert_eq!(json(Source::Url("u".into())), json!({"url": "u"}));
    }

    #[test]
    fn progress_names_the_song_once_it_is_known() {
        let parse = |params| match Notification::parse("job.progress", params) {
            Notification::JobProgress(p) => (p.song, p.song_dir),
            other => panic!("not progress: {other:?}"),
        };
        let mut params = json!({"request": 1, "fraction": 0.02, "stage": "probe_source"});
        assert_eq!(parse(params.clone()), (None, None));
        params["song"] = json!("Demo");
        params["song_dir"] = json!("songs/Demo");
        assert_eq!(
            parse(params),
            (Some("Demo".into()), Some("songs/Demo".into()))
        );
    }

    #[test]
    fn unknown_stage_and_notification_are_tolerated() {
        let n = Notification::parse(
            "job.progress",
            json!({"request": 3, "fraction": 0.5, "stage": "new_thing"}),
        );
        assert!(matches!(
            n,
            Notification::JobProgress(JobProgress {
                stage: Stage::Unknown,
                ..
            })
        ));
        assert!(matches!(
            Notification::parse("log", json!({})),
            Notification::Other { .. }
        ));
    }

    #[test]
    fn step_fraction_is_optional() {
        let parse = |params| match Notification::parse("job.progress", params) {
            Notification::JobProgress(p) => p.step_fraction,
            other => panic!("not progress: {other:?}"),
        };
        let base = json!({"request": 1, "fraction": 0.2, "stage": "sep_vocals"});
        assert_eq!(parse(base.clone()), None);
        let mut null = base.clone();
        null["step_fraction"] = json!(null);
        assert_eq!(parse(null), None);
        let mut half = base;
        half["step_fraction"] = json!(0.5);
        assert_eq!(parse(half), Some(0.5));
    }

    #[test]
    fn required_models_are_deduplicated_in_order() {
        let catalog: ModelCatalog = serde_json::from_value(json!({
            "sep_modes": {"fast": ["a", "b"]},
            "game_sizes": {"small": ["game:small"]},
            "shared": ["b", "beat_this"],
            "models": {
                "a": {"size_mb": 1, "files": [{"url": "https://x/a", "path": "a.onnx", "size": null, "sha256": null}]}
            }
        }))
        .unwrap();
        assert_eq!(
            catalog.required(SepMode::Fast, None, None, GameSize::Small),
            vec!["a", "b", "game:small", "beat_this"]
        );
        assert_eq!(catalog.models["a"].files[0].path, "a.onnx");
        assert!(catalog.separators.is_empty());
        assert!(catalog.dereverb_tiers.is_empty());

        let custom = CustomSep {
            vocals: "v".into(),
            karaoke: "b".into(),
        };
        assert_eq!(
            catalog.required(SepMode::Custom, Some(&custom), None, GameSize::Small),
            vec!["v", "b", "game:small", "beat_this"]
        );
        assert_eq!(
            catalog.required(SepMode::Custom, None, None, GameSize::Small),
            vec!["game:small", "b", "beat_this"]
        );
        // De-reverb comes right after separation (step 3).
        assert_eq!(
            catalog.required(SepMode::Fast, None, Some("dry.pth"), GameSize::Small),
            vec!["a", "b", "dry.pth", "game:small", "beat_this"]
        );
    }

    #[test]
    fn separators_for_a_step_are_sorted_by_score() {
        let catalog: ModelCatalog = serde_json::from_value(json!({
            "sep_modes": {}, "game_sizes": {}, "shared": [], "models": {},
            "separators": {
                "low.onnx": {"name": "Low", "arch": "MDX", "stems": ["vocals", "instrumental"],
                             "sdr": {"vocals": 8.0}, "steps": ["vocals"]},
                "high.ckpt": {"name": "High", "arch": "MDXC", "stems": ["vocals", "instrumental"],
                              "sdr": {"vocals": 11.5}, "steps": ["vocals"]},
                "none.ckpt": {"name": "A unscored", "arch": "MDXC", "stems": [],
                              "sdr": {}, "steps": ["vocals"]},
                "kara.onnx": {"name": "Kara", "arch": "MDX", "stems": ["vocals", "instrumental"],
                              "sdr": {}, "steps": ["karaoke"]},
                "drums.th": {"name": "Drums", "arch": "Demucs", "stems": ["drums"],
                             "sdr": {}, "steps": []}
            }
        }))
        .unwrap();
        assert_eq!(
            catalog.separators_for(SepStep::Vocals),
            ["high.ckpt", "low.onnx", "none.ckpt"]
        );
        assert_eq!(catalog.separators_for(SepStep::Karaoke), ["kara.onnx"]);
    }

    #[test]
    fn preset_models_and_display_names() {
        let catalog: ModelCatalog = serde_json::from_value(json!({
            "sep_modes": {"fast": ["v.onnx", "k.onnx"]},
            "dereverb_tiers": {"fast": {"balanced": "d.pth", "heavy": "h.pth"}},
            "game_sizes": {}, "shared": [],
            "models": {
                "game:small": {"name": "GAME small", "size_mb": 44, "files": []},
                "v.onnx": {"size_mb": 0, "files": []}
            },
            "separators": {
                "v.onnx": {"name": "Vocal V", "arch": "MDX", "stems": [], "sdr": {},
                           "steps": ["vocals"]}
            }
        }))
        .unwrap();
        assert_eq!(
            catalog.preset_model(SepMode::Fast, SepStep::Vocals),
            Some("v.onnx")
        );
        assert_eq!(
            catalog.preset_model(SepMode::Fast, SepStep::Karaoke),
            Some("k.onnx")
        );
        assert_eq!(
            catalog.preset_model(SepMode::Quality, SepStep::Vocals),
            None
        );
        assert_eq!(catalog.preset_model(SepMode::Custom, SepStep::Vocals), None);
        assert_eq!(
            catalog.preset_model(SepMode::Fast, SepStep::Dereverb),
            Some("d.pth")
        );
        assert_eq!(
            catalog.preset_model(SepMode::Quality, SepStep::Dereverb),
            None
        );
        assert_eq!(
            catalog.dereverb_model(SepMode::Fast, DereverbStrength::Heavy),
            Some("h.pth")
        );
        assert_eq!(
            serde_json::to_value(SepStep::Dereverb).unwrap(),
            json!("dereverb")
        );
        // Catalog name, then separator name, then the id (older sidecars send no names).
        assert_eq!(catalog.display_name("game:small"), "GAME small");
        assert_eq!(catalog.display_name("v.onnx"), "Vocal V");
        assert_eq!(catalog.display_name("beat_this"), "beat_this");
    }

    #[test]
    fn quantize_settings_serialize_as_the_sidecar_reads_them() {
        let midi = MidiSettings {
            quantize_mode: QuantizeMode::Soft,
            quantize_grid: QuantizeGrid::ThirtySecond,
            ..MidiSettings::default()
        };
        let v = serde_json::to_value(&midi).unwrap();
        assert_eq!(v["quantize_mode"], "soft");
        assert_eq!(v["quantize_grid_div"], 8);
        assert_eq!(
            serde_json::from_value::<QuantizeGrid>(json!(16)).unwrap(),
            QuantizeGrid::SixtyFourth
        );
        assert!(serde_json::from_value::<QuantizeGrid>(json!(3)).is_err());
    }

    #[test]
    fn device_status_reads_apple_gpu() {
        let mps: DeviceStatus = serde_json::from_value(json!("mps")).unwrap();
        assert_eq!(mps, DeviceStatus::Mps);
        assert!(mps.has_gpu() && DeviceStatus::Cuda.has_gpu());
        assert!(!DeviceStatus::CpuBuild.has_gpu());
        let later: DeviceStatus = serde_json::from_value(json!("rocm")).unwrap();
        assert_eq!(later, DeviceStatus::Unknown);
    }

    #[test]
    fn language_locales_round_trip() {
        for lang in Language::ALL {
            assert_eq!(Language::from_locale(lang.locale()), Some(lang));
        }
        assert_eq!(Language::from_locale("zh-Hant-TW"), Some(Language::ZhTw));
        assert_eq!(Language::from_locale("zh_CN"), Some(Language::ZhCn));
        assert_eq!(Language::from_locale("zh-Hans-SG"), Some(Language::ZhCn));
        assert_eq!(Language::from_locale("ko-KR"), Some(Language::Ko));
    }

    #[test]
    fn localized_text_falls_back_to_any_language() {
        let text: Localized = serde_json::from_str(r#"{"zhtw": "完成", "en": "Done"}"#).unwrap();
        assert_eq!(text.get(Language::En), "Done");
        assert_eq!(text.get(Language::Ja), "Done");
        assert_eq!(Localized::default().get(Language::Ja), "");
    }

    #[test]
    fn required_for_respects_mmo_and_midi_targets() {
        let catalog: ModelCatalog = serde_json::from_value(json!({
            "sep_modes": {"balanced": ["v.ckpt", "k.ckpt"]},
            "game_sizes": {"large": ["game:large"]},
            "shared": [
                "audio-separator:lists",
                "beat_this",
                "tifa",
                "dettato",
                "basic_pitch"
            ],
            "models": {}
        }))
        .unwrap();
        let midi = |run_main: bool, run_backing: bool| {
            Some(MidiModelPlan {
                run_main,
                run_backing,
                dereverb: Some("derev.ckpt"),
                game_size: GameSize::Large,
            })
        };

        assert_eq!(
            catalog.required_for(JobMode::Mmo, SepMode::Balanced, None, midi(true, true)),
            vec!["v.ckpt", "k.ckpt", "audio-separator:lists"]
        );
        assert_eq!(
            catalog.required_for(
                JobMode::Separate,
                SepMode::Balanced,
                None,
                midi(false, false)
            ),
            vec!["v.ckpt", "k.ckpt", "audio-separator:lists", "beat_this"]
        );
        assert_eq!(
            catalog.required_for(
                JobMode::Separate,
                SepMode::Balanced,
                None,
                midi(true, false)
            ),
            vec![
                "v.ckpt",
                "k.ckpt",
                "derev.ckpt",
                "game:large",
                "audio-separator:lists",
                "beat_this",
                "tifa",
                "basic_pitch"
            ]
        );
        assert_eq!(
            catalog.required_for(
                JobMode::Separate,
                SepMode::Balanced,
                None,
                midi(false, true)
            ),
            vec![
                "v.ckpt",
                "k.ckpt",
                "audio-separator:lists",
                "beat_this",
                "tifa",
                "dettato",
                "basic_pitch"
            ]
        );
    }
}
