//! What the run is doing and how it ended, but for a finished song. `running` has the largest.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::Run;
use vopre_core::{engine, units};

use super::{JobHandle, texts};
use crate::services::open;
use crate::shared::{download_progress, stage_text};
use crate::t;
use crate::ui::{
    Icon, Tone, alert, body_text, button, code, col, danger_color, heading, icon, kbd, label, rem,
    row,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Downloading,
    Running,
    Done,
    Cancelled,
    Failed,
}

impl Phase {
    pub(super) fn of(run: &Run) -> Self {
        match run {
            Run::Idle => Self::Idle,
            Run::Downloading { .. } => Self::Downloading,
            Run::Running { .. } => Self::Running,
            Run::Done { .. } => Self::Done,
            Run::Cancelled { .. } => Self::Cancelled,
            Run::Failed(_) => Self::Failed,
        }
    }
}

impl JobHandle {
    /// `escape`: that key cancels here.
    pub fn downloading(self, escape: bool) -> View {
        let body = move || {
            let engine = self.engine();
            self.read_run(|model| {
                let Run::Downloading { ids, .. } = model.run() else {
                    return String::new();
                };
                let (bytes, unknown) =
                    engine::download_bytes(&engine.catalog, ids, &model.known_sizes);
                if unknown > 0 {
                    t!("job.downloading.body_unknown", count = ids.len())
                } else {
                    t!(
                        "job.downloading.body",
                        count = ids.len(),
                        size = units::bytes(bytes)
                    )
                }
            })
        };
        let what = move || {
            self.read_run(|model| match model.run() {
                Run::Downloading { what, .. } => what.clone(),
                _ => String::new(),
            })
        };
        let amount = move || {
            self.read_run(|model| match model.run() {
                Run::Downloading { done, total, .. } => (*done, *total),
                _ => (0, 0),
            })
        };
        col()
            .gap_4()
            .child(heading(|| t!("job.downloading.title")))
            .child(label(body).text_color(|| theme().muted_foreground))
            .child(download_progress(what, amount))
            .child(self.cancel_row(escape))
    }

    pub(super) fn cancel_row(self, escape: bool) -> View {
        let cancelling = computed(move || {
            self.read_run(|model| match model.run() {
                Run::Downloading { cancel, .. } => cancel.is_cancelled(),
                Run::Running { cancelling, .. } => *cancelling,
                _ => false,
            })
        });
        row()
            .gap_3()
            .child(
                button(move || {
                    if cancelling.get() {
                        t!("common.cancelling")
                    } else {
                        t!("common.cancel")
                    }
                })
                .disabled(cancelling)
                .on_press(move || self.request_cancel()),
            )
            .child(
                when(cancelling, || {
                    label(|| t!("job.cancelling_note")).text_color(|| theme().muted_foreground)
                })
                .otherwise(move || escape.then(|| kbd("escape"))),
            )
    }

    pub fn cancelled(self) -> View {
        let body = move || {
            self.read_run(|model| match model.run() {
                Run::Cancelled { download: true, .. } => t!("job.cancelled.download"),
                Run::Cancelled {
                    after: Some(stage), ..
                } => t!("job.cancelled.after", step = stage_text::label(*stage)),
                _ => t!("job.cancelled.before"),
            })
        };
        col()
            .gap_3()
            .child(
                row()
                    .child(icon(Icon::CircleX, 1.0).text_color(|| theme().muted_foreground))
                    .child(heading(|| t!("job.cancelled.title"))),
            )
            .child(body_text(body))
    }

    pub fn failed(self) -> View {
        let message = move || {
            self.read_run(|model| match model.run() {
                Run::Failed(error) => texts::job_error(error),
                _ => String::new(),
            })
        };
        let detail = computed(move || {
            self.read_run(|model| match model.run() {
                Run::Failed(error) => error.detail().map(str::to_owned),
                _ => None,
            })
        });
        let has_detail = computed(move || detail.with(Option::is_some));
        let show = self.show_error_detail;
        col()
            .gap_3()
            .child(
                row()
                    .child(icon(Icon::CircleX, 1.0).text_color(danger_color))
                    .child(heading(|| t!("job.failed.title"))),
            )
            .child(alert(Tone::Danger, message))
            .child(
                row()
                    .child(
                        button(|| t!("common.open_log"))
                            .icon(Icon::FileText)
                            .on_press(move || open::path(self.engine().log_path())),
                    )
                    .child(when(has_detail, move || {
                        button(move || {
                            if show.get() {
                                t!("job.failed.hide_detail")
                            } else {
                                t!("job.failed.show_detail")
                            }
                        })
                        .ghost()
                        .on_press(move || show.update(|show| *show = !*show))
                    })),
            )
            .child(when(
                move || has_detail.get() && show.get(),
                move || {
                    scroll()
                        .max_h(rem(20.0))
                        .rounded(|| theme().radius)
                        .border_1()
                        .border_color(|| theme().border)
                        .bg(|| theme().muted)
                        .child(
                            view()
                                .p_2()
                                .child(code(move || detail.get().unwrap_or_default())),
                        )
                },
            ))
    }
}
