//! Above the list: the title with the way back, and the filters.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::model_query::StepFilter;

use super::controls::{radio_row, search_box};
use super::{Models, ModelsEvent};
use crate::t;
use crate::ui::{Icon, button, checkbox, heading, label, row, view_of_width};

impl Models {
    pub(super) fn top(self) -> View {
        view()
            .flex_none()
            .gap_4()
            .px_6()
            .pt_4()
            .pb_3()
            .child(self.title())
            .child(self.filters())
    }

    fn title(self) -> View {
        let count = computed(move || self.read(|l| (l.installed.len(), l.rows.len())));
        row()
            .gap_3()
            .child(
                button(|| t!("models.back"))
                    .ghost()
                    .small()
                    .icon(Icon::ArrowLeft)
                    .tooltip("Esc")
                    .on_press(move || self.emit(ModelsEvent::Back)),
            )
            .child(heading(|| t!("models.title")))
            .child(
                label(move || {
                    let (installed, total) = count.get();
                    t!("models.count", installed = installed, total = total)
                })
                .text_color(|| theme().muted_foreground),
            )
    }

    fn filters(self) -> View {
        let installed_only = computed(move || self.read(|l| l.filter.installed_only));
        row()
            .flex_wrap()
            .gap_4()
            .child(view_of_width(20.0).child(search_box(
                || t!("models.search_label"),
                || t!("models.search"),
                move || self.read(|l| l.filter.query.clone()),
                move |query| self.set_query(query),
                || {},
            )))
            .child(radio_row(
                || t!("models.title"),
                move || self.read(|l| l.filter.step),
                StepFilter::ALL.map(|step| (step, step_text(step))),
                move |step| self.set_step(step),
            ))
            .child(checkbox(
                installed_only,
                || t!("models.installed_only"),
                false,
                move |only| self.set_installed_only(only),
            ))
    }
}

fn step_text(step: StepFilter) -> fn() -> String {
    match step {
        StepFilter::All => || t!("models.step.all"),
        StepFilter::Vocals => || t!("models.step.vocals"),
        StepFilter::Karaoke => || t!("models.step.karaoke"),
        StepFilter::Dereverb => || t!("models.step.dereverb"),
        StepFilter::Other => || t!("models.step.other"),
    }
}
