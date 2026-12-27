//! The steps of the running job, over the bar.

use nsh_core::prelude::*;
use vopre_core::job::Run;
use vopre_core::job_steps::StepState;
use vopre_core::units;
use vopre_protocol::Stage;

use super::{Bar, Room, caption, texts};
use crate::shared::stage_text;
use crate::t;
use crate::ui::{
    Icon, accent, icon, label, progress_bar, rem, row, secondary, secondary_color, spinner,
    success_color, tertiary_color, text_color,
};

const ROW: f32 = 2.25;

/// What the icon and the color of a step say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Pending,
    Current,
    Done,
    Skipped,
}

impl Look {
    fn of(state: StepState) -> Self {
        match state {
            StepState::Pending => Self::Pending,
            StepState::Running { .. } => Self::Current,
            StepState::Done { .. } => Self::Done,
            StepState::Skipped => Self::Skipped,
        }
    }
}

impl Bar {
    pub(super) fn steps(self, room: Memo<Room>) -> View {
        let count = computed(move || {
            self.job.read_run(|model| match model.run() {
                Run::Running { steps, .. } => steps.len(),
                _ => 0,
            })
        });
        view().child(dynamic(move || {
            view().children((0..count.get()).map(|ix| self.step(ix, room)))
        }))
    }

    /// How far to scroll so that the current step shows, with the one before it.
    pub(super) fn step_offset(self) -> Points {
        let current = self.job.model.with(|model| match model.run() {
            Run::Running { steps, .. } => steps.current_ix(),
            _ => None,
        });
        rem(ROW * current.unwrap_or(0).saturating_sub(1) as f32)()
    }

    /// Tracked.
    fn step_at(self, ix: usize) -> Option<(Stage, StepState)> {
        self.job.read_run(|model| match model.run() {
            Run::Running { steps, .. } => steps.iter().nth(ix),
            _ => None,
        })
    }

    fn step(self, ix: usize, room: Memo<Room>) -> View {
        let stage = computed(move || self.step_at(ix).map(|(stage, _)| stage));
        let look = computed(move || Some(Look::of(self.step_at(ix)?.1)));
        let current = computed(move || look.get() == Some(Look::Current));
        let fraction = computed(move || match self.step_at(ix)?.1 {
            StepState::Running { fraction, .. } => fraction,
            _ => None,
        });
        let name = move || stage.get().map(stage_text::label).unwrap_or_default();
        let glyph = dynamic(move || match look.get() {
            Some(Look::Done) => icon(Icon::CircleCheck, 1.0).text_color(success_color),
            Some(Look::Current) => spinner(1.0).text_color(accent),
            _ => icon(Icon::Dash, 1.0).text_color(tertiary_color),
        });
        let ink = move || match look.get() {
            Some(Look::Done | Look::Current) => text_color(),
            _ => secondary_color(),
        };
        // The percentage, or the time where none is known.
        let amount = move || match self.step_at(ix).map(|(_, state)| state) {
            Some(StepState::Running {
                fraction: Some(fraction),
                ..
            }) => texts::percent(fraction),
            Some(StepState::Running { started, .. }) => units::elapsed(started.elapsed()),
            Some(StepState::Done { took }) => units::elapsed(took),
            Some(StepState::Skipped) => t!("job.step_skipped"),
            _ => String::new(),
        };
        let bar = move || {
            view()
                .flex_none()
                .w(move || {
                    let width = if room.get() == Room::Tight { 6.0 } else { 10.0 };
                    rem(width)()
                })
                .child(progress_bar(name, move || {
                    fraction.get().map(|fraction| fraction as f32)
                }))
        };
        let line = row()
            .h(rem(ROW))
            .gap(rem(0.75))
            .child(glyph)
            .child(
                label(name)
                    .flex_1()
                    .min_w_0()
                    .number_of_lines(1_u32)
                    .text_color(ink),
            )
            .child(when(current, bar))
            .child(
                secondary(amount)
                    .flex_none()
                    .min_w(rem(2.5))
                    .text_right()
                    .tabular_nums(),
            );
        view().child(line).child(when(current, move || {
            // Under the name.
            view()
                .pl(rem(1.75))
                .pb(rem(0.375))
                .child(caption(move || self.message()))
        }))
    }

    /// The line that changes every few seconds. Tracked.
    fn message(self) -> String {
        self.job.read_run(|_| ());
        let message = self.job.model.with(|model| {
            let Run::Running { stage, .. } = model.run() else {
                return None;
            };
            let stage = (*stage)?;
            stage_text::message(stage, model.rotator.for_stage(stage))
        });
        message.unwrap_or_else(|| t!("job.preparing"))
    }
}
