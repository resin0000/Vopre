//! The job screen: source and options on the left, the job's state and result on the right.
//!
//! STUB: the contract below is final, the content isn't there yet. See CONTRACT.md.
#![allow(dead_code, reason = "stub: remove when the screen is ported")]

use std::path::PathBuf;
use std::sync::Arc;

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::engine::Engine;
use vopre_core::settings::JobOptions;
use vopre_protocol::{JobMode, JobProgress};

use crate::activity::Activity;
use crate::t;
use crate::ui::{body_text, card, card_title, heading, rem};
use crate::window::{sidebar_color, work_area_color};

pub struct JobProps {
    pub engine: Arc<Engine>,
    pub options: JobOptions,
    pub use_gpu: bool,
    pub gpu_limit_pct: u32,
    pub activity: Activity,
}

pub enum JobEvent {
    /// The user changed an option: all of them, to save.
    OptionsChanged(Box<JobOptions>),
    ComputeChanged {
        use_gpu: bool,
        gpu_limit_pct: u32,
    },
    /// A song's files are gone: the shell has Settings measure the cache again.
    SongDeleted,
}

/// Lives as long as the engine; its view comes and goes with the tabs. `JobModel` (vopre-core)
/// has the logic. This screen also: loads the songs in `new`, keeps `activity.set_job_busy` and
/// `is_busy` true while it downloads or runs, follows `activity.models_revision()`, cancels its
/// download in a `cleanup`, plays the sounds, and owns the [`Player`](crate::player::Player) and
/// the model picker's dialog.
#[derive(Clone, Copy)]
pub struct Job {
    scope: Owner,
    mode: Signal<JobMode>,
    busy: Signal<bool>,
    fraction: Signal<f64>,
    emit: Stored<Box<dyn Fn(JobEvent)>>,
}

impl Job {
    pub fn new(props: JobProps, on_event: impl Fn(JobEvent) + 'static) -> Self {
        let _ = props;
        Self {
            scope: Owner::current(),
            mode: signal(JobMode::Separate),
            busy: signal(false),
            fraction: signal(0.0),
            emit: stored(Box::new(on_event)),
        }
    }

    /// The screen shows again after the model library was closed over it: take the keyboard focus
    /// back so the player's keys work.
    pub fn focus(self) {}

    /// Downloading models or processing. Tracked: the shell blocks the other mode's tab with it.
    pub fn is_busy(self) -> bool {
        self.busy.get()
    }

    /// Which of the two tabs this screen shows. Tracked.
    pub fn mode(self) -> JobMode {
        self.mode.get()
    }

    /// The other tab was picked. The shell doesn't call it while a job runs. Emits
    /// `OptionsChanged` only if an option changes with it (as `JobModel::set_mode` says).
    pub fn set_mode(self, mode: JobMode) {
        self.mode.set(mode);
    }

    /// Settings changed one of these: take it over without emitting `OptionsChanged` or
    /// `ComputeChanged`, the shell saves it.
    pub fn set_sound(self, sound: bool) {
        let _ = sound;
    }

    pub fn set_gpu_limit(self, pct: u32) {
        let _ = pct;
    }

    pub fn set_default_output_dir(self, dir: Option<PathBuf>) {
        let _ = dir;
    }

    /// Read the list of processed songs again (the cache was cleared).
    pub fn load_songs(self) {}

    /// The engine's `job.progress`, in order. Ignore those of another request
    /// (`JobModel::on_progress` does).
    pub fn on_progress(self, progress: &JobProgress) {
        self.fraction.set(progress.fraction);
    }

    /// The engine process ended by itself. The shell shows the banner; a running job failed.
    pub fn on_engine_exited(self) {
        self.busy.set(false);
    }

    pub fn view(self) -> AnyElement {
        view()
            .flex_1()
            .min_h_0()
            .flex_row()
            .child(
                view()
                    .w(rem(27.0))
                    .bg(sidebar_color())
                    .border_r_1()
                    .border_color(|| theme().sidebar_border.opacity(0.7))
                    .child(
                        scroll().flex_1().min_h_0().child(
                            view().p_4().gap_3().child(
                                card()
                                    .child(card_title(|| t!("job.source.title")))
                                    .child(body_text("Stub: job/ options")),
                            ),
                        ),
                    ),
            )
            .child(
                view().flex_1().min_w_0().bg(work_area_color()).child(
                    view()
                        .p_6()
                        .gap_3()
                        .child(heading(|| t!("job.idle.title")))
                        .child(body_text(|| t!("job.idle.body"))),
                ),
            )
            .into_element()
    }
}
