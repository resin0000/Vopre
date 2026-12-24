//! Above the list: the filters.

use nsh_core::prelude::*;
use vopre_core::model_query::StepFilter;

use super::Models;
use super::controls::{radio_row, search_box};
use crate::t;
use crate::ui::{checkbox, rem, row, view_of_width};

impl Models {
    pub(super) fn filters(self) -> View {
        let installed_only = computed(move || self.read(|l| l.filter.installed_only));
        row()
            .flex_none()
            .flex_wrap()
            .gap(rem(1.0))
            .px(rem(1.5))
            .pb(rem(0.75))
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
