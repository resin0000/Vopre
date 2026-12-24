//! The running job: its progress and steps.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::Run;
use vopre_core::job_steps::StepState;
use vopre_core::units;
use vopre_protocol::Stage;

use super::JobHandle;
use crate::shared::stage_text;
use crate::t;
use crate::ui::{
    Icon, MONO, col, heading, icon, label, muted, progress_bar, rem, row, success_color,
};

/// A step as its row shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shown {
    Pending,
    Running(Option<f64>),
    Done,
    Skipped,
}

impl JobHandle {
    /// `escape`: that key cancels here.
    pub fn running(self, escape: bool) -> View {
        let count = self.model.with(|model| match model.run() {
            Run::Running { steps, .. } => steps.iter().count(),
            _ => 0,
        });
        let percent = move || {
            self.read_run(|model| match model.run() {
                Run::Running { fraction, .. } => format!("{:.0}%", fraction * 100.0),
                _ => String::new(),
            })
        };
        let elapsed = move || {
            let elapsed = self.read_run(|model| match model.run() {
                Run::Running { started, .. } => started.elapsed(),
                _ => Default::default(),
            });
            t!("job.elapsed", time = units::elapsed(elapsed))
        };
        view()
            .gap_5()
            .child(
                col()
                    .gap_1()
                    .child(
                        row()
                            .child(heading(|| t!("job.running_title")).flex_1())
                            .child(text(percent).text_xl().font_family(MONO)),
                    )
                    .child(label(elapsed).text_color(|| theme().muted_foreground)),
            )
            .child(view().children((0..count).map(|ix| self.step(ix, ix + 1 == count))))
            .child(self.cancel_row(escape))
    }

    /// The step's stage and state. Tracked.
    fn step_at(self, ix: usize) -> Option<(Stage, StepState)> {
        self.read_run(|model| match model.run() {
            Run::Running { steps, .. } => steps.iter().nth(ix),
            _ => None,
        })
    }

    /// The line that changes every few seconds. Tracked.
    fn message(self) -> String {
        self.run_changed.get();
        self.model
            .with(|model| {
                let Run::Running { stage, .. } = model.run() else {
                    return None;
                };
                let stage = (*stage)?;
                stage_text::message(stage, model.rotator.for_stage(stage))
            })
            .unwrap_or_else(|| t!("job.preparing"))
    }

    fn step(self, ix: usize, last: bool) -> View {
        let name = move || {
            let step = self.step_at(ix);
            step.map(|(stage, _)| stage_text::label(stage))
                .unwrap_or_default()
        };
        let shown = computed(move || match self.step_at(ix)?.1 {
            StepState::Pending => Some(Shown::Pending),
            StepState::Running { fraction, .. } => Some(Shown::Running(fraction)),
            StepState::Done { .. } => Some(Shown::Done),
            StepState::Skipped => Some(Shown::Skipped),
        });
        let current = computed(move || matches!(shown.get(), Some(Shown::Running(_))));
        let done = computed(move || shown.get() == Some(Shown::Done));
        let skipped = computed(move || shown.get() == Some(Shown::Skipped));
        let fraction = computed(move || match shown.get() {
            Some(Shown::Running(fraction)) => fraction,
            _ => None,
        });
        let time = move || match self.step_at(ix).map(|(_, state)| state) {
            Some(StepState::Running { started, .. }) => units::elapsed(started.elapsed()),
            Some(StepState::Done { took }) => units::elapsed(took),
            Some(StepState::Skipped) => t!("job.step_skipped"),
            _ => String::new(),
        };
        let number = move || {
            let ink = move || {
                if current.get() {
                    theme().primary_foreground
                } else if skipped.get() {
                    theme().muted_foreground
                } else {
                    theme().secondary_foreground
                }
            };
            view()
                .size(rem(1.5))
                .rounded_full()
                .items_center()
                .justify_center()
                .bg(move || {
                    if current.get() {
                        theme().primary
                    } else {
                        theme().secondary
                    }
                })
                .child(
                    when(skipped, move || icon(Icon::Dash, 0.875).text_color(ink))
                        .otherwise(move || text((ix + 1).to_string()).text_xs().text_color(ink)),
                )
        };
        let marker = view()
            .flex_none()
            .items_center()
            .child(
                when(done, || {
                    icon(Icon::CircleCheck, 1.5).text_color(success_color)
                })
                .otherwise(number),
            )
            .children((!last).then(|| {
                view().flex_1().w(px(2.0)).my_1().bg(move || {
                    if done.get() {
                        success_color()
                    } else {
                        theme().border
                    }
                })
            }));
        let title = move || {
            label(name).number_of_lines(1_u32).text_color(move || {
                if current.get() || done.get() {
                    theme().foreground
                } else {
                    theme().muted_foreground
                }
            })
        };
        let line = row()
            .h(rem(1.5))
            .gap_3()
            .child(view().flex_1().min_w_0().child(
                when(current, move || title().font_weight(FontWeight::SEMIBOLD)).otherwise(title),
            ))
            .child(muted(time).tabular_nums());
        let progress = move || {
            col()
                .child(
                    row()
                        .gap_3()
                        .child(view().flex_1().min_w_0().child(progress_bar(name, move || {
                            fraction.get().map(|fraction| fraction as f32)
                        })))
                        .child(when(
                            move || fraction.get().is_some(),
                            move || {
                                text(move || {
                                    format!("{:.0}%", fraction.get().unwrap_or(0.0) * 100.0)
                                })
                                .text_xs()
                                .font_family(MONO)
                            },
                        )),
                )
                .child(label(move || self.message()).text_color(|| theme().muted_foreground))
        };
        view().flex_row().gap_3().child(marker).child(
            view()
                .flex_1()
                .min_w_0()
                .gap_2()
                .pb(px(if last { 0.0 } else { 20.0 }))
                .child(line)
                .child(when(current, progress)),
        )
    }
}
