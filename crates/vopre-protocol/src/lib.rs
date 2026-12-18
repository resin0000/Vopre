//! Message types for the Vopre sidecar protocol: JSON-RPC 2.0, one JSON object per line,
//! over the sidecar's stdin/stdout. The full description is in `docs/SIDECAR_PROTOCOL.md`;
//! the Python side is `sidecar/src/vopre_sidecar/api.py`. Keep all three in step and bump
//! [`PROTOCOL_VERSION`] on any incompatible change.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PROTOCOL_VERSION: u32 = 2;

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
request!(JobRun, "job.run", JobRunParams, JobResult);
request!(Shutdown, "shutdown", Empty, Option<Value>);

/// Notification the client sends to cancel a running request.
pub const CANCEL_METHOD: &str = "$/cancel";

// ---------------------------------------------------------------------------
// initialize / set_language
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "zhtw")]
    ZhTw,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "ja")]
    Ja,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::ZhTw, Self::En, Self::Ja];

    /// BCP 47 tag, as used by the app's locale files (`zh-TW`, `en`, `ja`).
    pub fn locale(self) -> &'static str {
        match self {
            Self::ZhTw => "zh-TW",
            Self::En => "en",
            Self::Ja => "ja",
        }
    }

    pub fn from_locale(tag: &str) -> Option<Self> {
        let tag = tag.to_ascii_lowercase();
        if tag.starts_with("zh") {
            Some(Self::ZhTw)
        } else if tag.starts_with("ja") {
            Some(Self::Ja)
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
            Self::En => "English",
            Self::Ja => "日本語",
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
    /// The CPU build of torch is installed (a choice, not a fault).
    CpuBuild,
    /// The CUDA build is installed but no usable GPU was found (often an old driver).
    NoGpu,
    #[serde(other)]
    Unknown,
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
    /// Separation quality ("fast", "quality") → the model ids it needs.
    pub sep_modes: BTreeMap<String, Vec<String>>,
    /// Lead-vocal transcription size ("small", "medium", "large") → the model ids it needs.
    pub game_sizes: BTreeMap<String, Vec<String>>,
    /// Model ids that are always needed (de-reverb, beat detection).
    pub shared: Vec<String>,
    /// Model id → its files.
    pub models: BTreeMap<String, ModelSpec>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelSpec {
    /// Approximate download size, for "about 1.2 GB" before the download starts.
    pub size_mb: u32,
    pub files: Vec<ModelFile>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelFile {
    pub url: String,
    /// Where the file goes, relative to the models folder, with `/` separators.
    pub path: String,
    /// Exact size in bytes, when known.
    pub size: Option<u64>,
    /// Lower-case hex SHA-256, when known.
    pub sha256: Option<String>,
}

impl ModelCatalog {
    /// Model ids needed for a separation quality and a transcription size, in download order.
    pub fn required(&self, sep_mode: SepMode, game_size: GameSize) -> Vec<&str> {
        let sep = self.sep_modes.get(sep_mode.as_str()).into_iter().flatten();
        let game = self
            .game_sizes
            .get(game_size.as_str())
            .into_iter()
            .flatten();
        let mut ids: Vec<&str> = Vec::new();
        for id in sep.chain(game).chain(&self.shared) {
            if !ids.contains(&id.as_str()) {
                ids.push(id);
            }
        }
        ids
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

#[derive(Debug, Clone, Deserialize)]
pub struct Song {
    pub name: String,
    pub dir: PathBuf,
}

// ---------------------------------------------------------------------------
// job.run
// ---------------------------------------------------------------------------

/// Where the audio comes from. Serialized as `{"file": ...}`, `{"url": ...}` or `{"song": ...}`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A local WAV / FLAC / MP3 file: separate it, then make MIDI.
    File(PathBuf),
    /// A YouTube link: download, separate, make MIDI.
    Url(String),
    /// A song processed before (its folder name): redo the MIDI only.
    Song(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SepMode {
    #[default]
    Fast,
    Quality,
}

impl SepMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Quality => "quality",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GameSize {
    #[default]
    Small,
    Medium,
    Large,
}

impl GameSize {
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

#[derive(Debug, Clone, Serialize)]
pub struct MidiSettings {
    pub game_model_size: GameSize,
    pub auto_backing_voices: bool,
    pub backing_voices: u32,
    /// 0 = detect the BPM.
    pub manual_bpm: f64,
    pub quantize_strength: f64,
    pub export_formats: Vec<ExportFormat>,
}

impl Default for MidiSettings {
    fn default() -> Self {
        Self {
            game_model_size: GameSize::Small,
            auto_backing_voices: true,
            backing_voices: 2,
            manual_bpm: 0.0,
            quantize_strength: 0.5,
            export_formats: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct JobRunParams {
    pub source: Source,
    pub sep_mode: SepMode,
    /// Reuse cached stems when the same song was separated before with the same quality.
    pub reuse_stem_cache: bool,
    pub midi: MidiSettings,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JobResult {
    pub song: String,
    pub song_dir: PathBuf,
    pub reused_stems: bool,
    /// Short Markdown summary in the session language.
    pub summary_md: String,
    pub zip: PathBuf,
    pub bpm: String,
    pub key: String,
    pub pad_sec: f64,
    pub backing_voices: u32,
    pub stems: Stems,
    pub midi: VocalMidi,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Stems {
    pub instrumental: PathBuf,
    pub main_vocal: PathBuf,
    pub backing_vocal: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VocalMidi {
    pub main_vocal: PathBuf,
    pub backing_vocal: PathBuf,
}

/// Processing stages, in order. The frontend owns their display text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    ProbeSource,
    PrepareAudio,
    SepVocals,
    SepKaraoke,
    Dereverb,
    BeatGrid,
    AnalyzeKey,
    PadStems,
    MainMidi,
    BackingMidi,
    PackZip,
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
    pub fraction: f64,
    pub stage: Stage,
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
            sep_mode: SepMode::Fast,
            reuse_stem_cache: true,
            midi: MidiSettings::default(),
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["source"], json!({"file": "a.flac"}));
        assert_eq!(v["sep_mode"], "fast");
        assert_eq!(v["midi"]["game_model_size"], "small");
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
            catalog.required(SepMode::Fast, GameSize::Small),
            vec!["a", "b", "game:small", "beat_this"]
        );
        assert_eq!(catalog.models["a"].files[0].path, "a.onnx");
    }

    #[test]
    fn language_locales_round_trip() {
        for lang in Language::ALL {
            assert_eq!(Language::from_locale(lang.locale()), Some(lang));
        }
        assert_eq!(Language::from_locale("zh-Hant-TW"), Some(Language::ZhTw));
    }
}
