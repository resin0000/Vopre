//! The right side: what the run is doing, how it ended, or a song processed earlier. `running`,
//! `done` and `saved_song` have the larger ones.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::{Run, Saved};
use vopre_core::{engine, units};
use vopre_protocol::JobMode;

use super::parts::small_title;
use super::{Screen, texts};
use crate::services::open;
use crate::shared::{download_progress, stage_text};
use crate::t;
use crate::ui::{
    Icon, Tone, alert, body_text, button, card, code, col, danger_color, heading, icon, kbd, label,
    muted, rem, row, tag,
};
use crate::window::work_area_color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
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

impl Screen {
    pub(super) fn status(self) -> View {
        // A memo, so that reading the same song again leaves its page alone.
        let saved = computed(move || self.read_run(|model| model.saved_in_view().clone()));
        let content = dynamic(move || match saved.get() {
            Saved::None => match self.phase.get() {
                Phase::Idle => self.idle(),
                Phase::Downloading => self.downloading(),
                Phase::Running => self.running(),
                Phase::Done => self.done(),
                Phase::Cancelled => self.cancelled(),
                Phase::Failed => self.failed(),
            },
            saved => self.saved_song(saved),
        });
        view().flex_1().min_w_0().bg(work_area_color()).child(
            scroll().flex_1().min_h_0().child(
                view().w_full().flex_grow(1.0).items_center().child(
                    view()
                        .w_full()
                        .max_w(rem(52.0))
                        .flex_grow(1.0)
                        .p_6()
                        .child(content),
                ),
            ),
        )
    }

    fn idle(self) -> View {
        let mmo = computed(move || self.mode() == JobMode::Mmo);
        view()
            .flex_grow(1.0)
            .items_center()
            .justify_center()
            .gap_3()
            .child(icon(Icon::Inbox, 2.5).text_color(|| theme().muted_foreground))
            .child(
                text(move || {
                    if mmo.get() {
                        t!("job.mmo.idle_title")
                    } else {
                        t!("job.idle.title")
                    }
                })
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_center(),
            )
            .child(
                body_text(move || {
                    if mmo.get() {
                        t!("job.mmo.idle_body")
                    } else {
                        t!("job.idle.body")
                    }
                })
                .text_center(),
            )
            .child(
                view()
                    .w_full()
                    .max_w(rem(28.0))
                    .pt_2()
                    .gap_3()
                    .child(when(mmo, flow_mmo).otherwise(move || self.flow_separate()))
                    .child(self.compute_card()),
            )
    }

    fn flow_separate(self) -> View {
        let main = computed(move || self.option(|o| o.effective_main_midi()));
        let backing = computed(move || self.option(|o| o.effective_backing_midi()));
        let used = |on: Memo<bool>| {
            move || {
                if on.get() {
                    t!("job.flow.active")
                } else {
                    t!("job.flow.skip")
                }
            }
        };
        flow(move || match (main.get(), backing.get()) {
            (true, true) => t!("job.flow.tag_both"),
            (true, false) => t!("job.flow.tag_main"),
            (false, true) => t!("job.flow.tag_back"),
            (false, false) => t!("job.flow.tag_stems"),
        })
        .child(flow_row(
            || t!("job.flow.sep_1"),
            || t!("job.flow.required"),
            true,
        ))
        .child(flow_row(|| t!("job.flow.sep_2"), used(main), main))
        .child(flow_row(|| t!("job.flow.sep_3"), used(backing), backing))
        .child(flow_row(
            || t!("job.flow.sep_4"),
            || t!("job.flow.output"),
            true,
        ))
    }

    fn downloading(self) -> View {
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
            .child(self.cancel_row())
    }

    pub(super) fn cancel_row(self) -> View {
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
                .otherwise(|| kbd("escape")),
            )
    }

    fn cancelled(self) -> View {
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

    fn failed(self) -> View {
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

/// What a job will do, step by step.
fn flow(summary: impl Fn() -> String + 'static) -> View {
    card().gap(px(0.0)).child(
        row()
            .pb_2()
            .flex_wrap()
            .justify_between()
            .child(small_title(|| t!("job.flow.title")))
            .child(muted(summary)),
    )
}

fn flow_row(
    step: fn() -> String,
    state: impl Fn() -> String + 'static,
    on: impl IntoReactive<bool>,
) -> View {
    let on = on.into_reactive();
    row()
        .py(px(6.0))
        .border_t_1()
        .border_color(|| theme().border)
        .child(text(step).text_xs().flex_1().text_color(move || {
            if on.get() {
                theme().foreground
            } else {
                theme().muted_foreground
            }
        }))
        .child(tag(Tone::Neutral, state))
}

fn flow_mmo() -> View {
    flow(|| t!("job.flow.mmo_tag"))
        .child(flow_row(
            || t!("job.flow.mmo_1"),
            || t!("job.flow.active"),
            true,
        ))
        .child(flow_row(
            || t!("job.flow.mmo_2"),
            || t!("job.flow.active"),
            true,
        ))
        .child(flow_row(
            || t!("job.flow.mmo_3"),
            || t!("job.flow.skip"),
            false,
        ))
        .child(flow_row(
            || t!("job.flow.mmo_4"),
            || t!("job.flow.only_file"),
            true,
        ))
}
