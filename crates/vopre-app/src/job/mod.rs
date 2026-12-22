//! The main workspace: choose a source and options on the left, follow the job and see the
//! result on the right.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, IndexPath, Selectable as _, Sizable as _,
    alert::Alert,
    button::{Button, ButtonGroup, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputEvent, InputState, NumberInput, Textarea, TextareaState},
    kbd::Kbd,
    label::Label,
    progress::Progress,
    radio::RadioGroup,
    scroll::ScrollableElement as _,
    select::{Select, SelectEvent, SelectState},
    slider::{Slider, SliderEvent, SliderState},
    spinner::Spinner,
    switch::Switch,
    tag::Tag,
    text::TextView,
    v_flex,
};
use gpui_kit::component::{Disableable as _, StyledExt as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_core::job_steps::{JobSteps, PlanSpec, StepState};
use vopre_core::stages::MessageRotator;
use vopre_env::CancelToken;
use vopre_protocol::{
    DeviceInfo, DeviceStatus, Empty, GameSize, JobMode, JobProgress, JobResult, JobRun,
    JobRunParams, Language, LyricLanguage, LyricSettings, MidiSettings, MmoFormat, ModelsMissing,
    QuantizeGrid, QuantizeMode, SepMode, SepStep, Song, SongsList, Source, Stage, error_code,
};
use vopre_sidecar::RequestId;

use crate::activity::Activity;
use crate::download_progress::DownloadProgress;
use crate::engine::{self, Engine};
use crate::model_list::{ModelList, ModelRow, ModelState, ModelStatus};
use crate::model_picker::{ModelPicker, PickerEvent};
use crate::player::{PlayerEvent, PlayerView};
use crate::settings::{
    DereverbLevel, GameChoice, JobOptions, MAX_BPM, MAX_GPU_LIMIT_PCT, MAX_HARMONY_VOICES,
    MAX_MMO_GAIN_DB, MAX_QUANTIZE, MIN_GPU_LIMIT_PCT, MIN_MMO_GAIN_DB, SepMethod, Tier,
};
use crate::sound;
use crate::stage_text;
use crate::{
    CancelJob, NextTrack, PreviousTrack, SeekBack, SeekForward, StartJob, TogglePlayback, units,
    work,
};

/// Seconds a rotating message stays before the next one.
const MESSAGE_SECONDS: u64 = 4;
const AUDIO_EXTENSIONS: [&str; 3] = ["wav", "flac", "mp3"];

pub enum JobEvent {
    OptionsChanged(Box<JobOptions>),
    ComputeChanged { use_gpu: bool, gpu_limit_pct: u32 },
    SongDeleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    File,
    Url,
    Song,
}

impl SourceKind {
    const ALL: [Self; 3] = [Self::File, Self::Url, Self::Song];
}

/// What the preset name dialog does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PresetDialog {
    Save,
    Rename,
}

/// What a job uses a model for, shown in "Models for this job" and "Models this uses".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModelRole {
    Step(SepStep),
    Transcription,
    HarmonyTranscription,
    BeatDetection,
    SepLists,
    LyricAlign,
    LyricAsr,
    LyricG2p,
    Shared,
}

impl ModelRole {
    fn label(self) -> SharedString {
        match self {
            Self::Step(SepStep::Vocals) => t!("job.models.role.vocals"),
            Self::Step(SepStep::Karaoke) => t!("job.models.role.karaoke"),
            Self::Step(SepStep::Dereverb) => t!("job.models.role.dereverb"),
            Self::Transcription => t!("job.models.role.transcription"),
            Self::HarmonyTranscription => t!("job.models.role.harmony"),
            Self::BeatDetection => t!("job.models.role.beat"),
            Self::SepLists => t!("job.models.role.lists"),
            Self::LyricAlign => t!("job.models.role.lyric_align"),
            Self::LyricAsr => t!("job.models.role.lyric_asr"),
            Self::LyricG2p => t!("job.models.role.lyric_g2p"),
            Self::Shared => t!("job.models.role.shared"),
        }
        .into_owned()
        .into()
    }
}

/// A step's title, worded like the model library's step filter.
fn step_title(step: SepStep) -> SharedString {
    match step {
        SepStep::Vocals => t!("models.step.vocals"),
        SepStep::Karaoke => t!("models.step.karaoke"),
        SepStep::Dereverb => t!("models.step.dereverb"),
    }
    .into_owned()
    .into()
}

enum Songs {
    Loading,
    Loaded(Vec<Song>),
    Failed(SharedString),
}

enum Run {
    Idle,
    Downloading {
        ids: Vec<String>,
        what: SharedString,
        done: u64,
        total: u64,
        cancel: CancelToken,
    },
    Running {
        id: RequestId,
        stage: Option<Stage>,
        fraction: f64,
        steps: JobSteps,
        started: Instant,
        cancelling: bool,
    },
    Done {
        result: Box<JobResult>,
        elapsed: Duration,
    },
    Cancelled {
        after: Option<Stage>,
        /// Stopped while downloading models, before processing.
        download: bool,
    },
    Failed {
        message: SharedString,
        detail: Option<SharedString>,
    },
}

/// Is this a URL we can hand to the downloader?
pub fn is_web_link(text: &str) -> bool {
    let text = text.trim();
    (text.starts_with("https://") || text.starts_with("http://")) && text.len() > "https://".len()
}

pub fn is_supported_audio(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub struct JobView {
    engine: Arc<Engine>,
    mode: JobMode,
    options: JobOptions,
    use_gpu: bool,
    gpu_limit_pct: u32,
    source_kind: SourceKind,
    file: Option<PathBuf>,
    inst_file: Option<PathBuf>,
    /// One-off output base folder chosen for this job; overrides `options.output_dir`.
    output_dir_override: Option<PathBuf>,
    url: Entity<InputState>,
    /// The official instrumental as a YouTube link (used when no `inst_file` is picked).
    inst_url: Entity<InputState>,
    songs: Songs,
    song_select: Entity<SelectState<Vec<SharedString>>>,
    bpm: Entity<InputState>,
    lyric_text: Entity<TextareaState>,
    voices: Entity<SliderState>,
    quantize: Entity<SliderState>,
    mmo_gain: Entity<SliderState>,
    gpu_limit: Entity<SliderState>,
    /// Shown under the source when Start was pressed without a usable one.
    source_error: Option<SharedString>,
    /// Model ids not downloaded yet (checked on start and after each download).
    missing: HashSet<String>,
    /// Exact download sizes where known without the network (`vopre_env::known_sizes`).
    known_sizes: BTreeMap<String, u64>,
    /// The saved presets of the manual mode.
    preset_select: Entity<SelectState<Vec<SharedString>>>,
    /// The open model picker's events.
    _picker: Option<Subscription>,
    activity: Entity<Activity>,
    models_revision: u64,
    run: Run,
    /// Plays the finished song; only there with `Run::Done`.
    player: Option<Entity<PlayerView>>,
    _player_events: Option<Subscription>,
    /// The finished song is being deleted.
    deleting: bool,
    rotator: MessageRotator,
    ticks: u64,
    show_detail: bool,
    /// "Vocal to MIDI" detail drawer is expanded.
    show_midi_drawer: bool,
    show_lyric_drawer: bool,
    /// "Models for this job" is expanded.
    show_job_models: bool,
    focus: FocusHandle,
    window: AnyWindowHandle,
    _job: Option<Task<()>>,
    _ticker: Option<Task<()>>,
    _songs_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<JobEvent> for JobView {}

impl Drop for JobView {
    fn drop(&mut self) {
        if let Run::Downloading { cancel, .. } = &self.run {
            cancel.cancel();
        }
    }
}

mod actions;
mod compute_card;
mod delete_song;
mod midi_panel;
mod mmo_panel;
mod models_panel;
mod sep_panel;
mod sidebar;
mod source_panel;
mod status;

fn format_bpm(bpm: f64) -> String {
    if bpm.fract() == 0.0 {
        format!("{bpm:.0}")
    } else {
        format!("{bpm}")
    }
}

// ---------------------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------------------

#[track_caller]
fn section_title(text: impl Into<SharedString>) -> Label {
    Label::new(text).text_sm().font_semibold()
}

/// One option of a segmented choice (a `ButtonGroup`): the picked one is filled, the rest
/// outlined, so the choice reads at a glance. `selected` also sets the pressed state for
/// assistive technology.
fn segment(id: impl Into<SharedString>, label: impl Into<SharedString>, selected: bool) -> Button {
    Button::new(id.into())
        .flex_1()
        .label(label.into())
        .selected(selected)
        .when(selected, |b| b.primary())
        .when(!selected, |b| b.outline())
}

/// What a speed/quality tier trades off, shown when hovering its button.
fn tier_hint(tier: Tier) -> SharedString {
    match tier {
        Tier::Fast => t!("job.tier.fast_hint"),
        Tier::Balanced => t!("job.tier.balanced_hint"),
        Tier::Quality => t!("job.tier.quality_hint"),
    }
    .into_owned()
    .into()
}

impl Render for JobView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.render_status(cx);
        h_flex()
            .id("job-view")
            .key_context("JobView")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_start_action))
            .on_action(cx.listener(Self::on_cancel_action))
            .on_action(cx.listener(Self::on_toggle_playback))
            .on_action(cx.listener(Self::on_previous_track))
            .on_action(cx.listener(Self::on_next_track))
            .on_action(cx.listener(Self::on_seek_back))
            .on_action(cx.listener(Self::on_seek_forward))
            .size_full()
            .items_stretch()
            .child(self.render_options(cx))
            .child(
                div()
                    .id("job-status")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .justify_center()
                            .child(div().size_full().p_6().max_w(rems(52.)).child(status)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{format_bpm, is_supported_audio, is_web_link};

    #[test]
    fn links_and_audio_files() {
        assert!(is_web_link("https://youtu.be/abc"));
        assert!(is_web_link("  http://example.com/x "));
        assert!(!is_web_link("youtube.com/watch?v=1"));
        assert!(!is_web_link("https://"));
        assert!(is_supported_audio(std::path::Path::new("C:/a/b.FLAC")));
        assert!(is_supported_audio(std::path::Path::new("song.mp3")));
        assert!(!is_supported_audio(std::path::Path::new("song.ogg")));
        assert!(!is_supported_audio(std::path::Path::new("song")));
    }

    #[test]
    fn bpm_text() {
        assert_eq!(format_bpm(0.0), "0");
        assert_eq!(format_bpm(128.0), "128");
        assert_eq!(format_bpm(127.5), "127.5");
    }
}
