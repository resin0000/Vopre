//! Above the list: the search box in the title bar, the filters, the order, and why the buttons of the
//! rows are off.

use nsh_core::prelude::*;
use vopre_core::library::SortBy;
use vopre_core::model_query::StepFilter;

use super::controls::search_box;
use super::{DeleteFailed, Models};
use crate::t;
use crate::ui::{
    Choice, Icon, Tone, alert, icon_button, label, rem, row, secondary, segments, select, switch,
    view_of_width,
};

const ORDERS: [SortBy; 6] = [
    SortBy::Sdr,
    SortBy::Name,
    SortBy::Arch,
    SortBy::Stems,
    SortBy::Size,
    SortBy::Status,
];

impl Models {
    /// For the title bar. It takes the focus when it is made.
    pub fn search(self) -> View {
        view_of_width(15.0).child(search_box(
            || t!("models.search_label"),
            || t!("models.search_label"),
            move || self.read(|l| l.filter.query.clone()),
            move |query| self.set_query(query),
            || {},
        ))
    }

    /// Scrolls with the list.
    pub(super) fn top(self) -> View {
        let blocked = computed(move || self.activity.is_job_busy());
        view()
            .gap(rem(0.75))
            .pt(rem(0.5))
            .pb(rem(1.0))
            .child(self.filters())
            .child(when(blocked, || {
                alert(Tone::Info, || t!("models.blocked_by_job"))
            }))
            .child(dynamic(move || {
                let failed = self.delete_failed.get();
                failed.map(|failed| self.delete_failed_bar(failed))
            }))
    }

    /// In a narrow window the second half goes below the first.
    fn filters(self) -> View {
        row()
            .flex_wrap()
            .justify_between()
            .gap(rem(0.75))
            .child(
                segments(
                    || t!("models.filter.label"),
                    move || self.read(|l| l.filter.step),
                    StepFilter::ALL.map(|step| Choice::new(step, step_text(step))),
                    false,
                    move |step| self.set_step(step),
                )
                .flex_none(),
            )
            .child(
                row()
                    .flex_none()
                    .gap(rem(1.0))
                    .child(self.order())
                    .child(self.installed_only().flex_none()),
            )
    }

    fn order(self) -> View {
        let descending = move || self.read(|l| super::actions::order(l).1);
        row()
            .child(secondary(|| t!("models.sort.label")))
            .child(view_of_width(9.0).child(select(
                || t!("models.sort.label"),
                move || Some(self.read(|l| super::actions::order(l).0)),
                || ORDERS.map(|by| (by, order_text(by))).into(),
                false,
                move |by| self.sort_by(by),
            )))
            .child(
                icon_button(
                    move || {
                        if descending() {
                            Icon::ArrowDown
                        } else {
                            Icon::ArrowUp
                        }
                    },
                    || t!("models.sort.reverse"),
                )
                .on_press(move || self.reverse_order()),
            )
    }

    fn installed_only(self) -> impl IntoElement + Styled {
        switch(
            move || self.read(|l| l.filter.installed_only),
            || t!("models.installed_only"),
            false,
            move |only| self.set_installed_only(only),
        )
    }

    fn delete_failed_bar(self, failed: DeleteFailed) -> View {
        let DeleteFailed { name, detail } = failed;
        let what = move || t!("models.delete.failed", name = name);
        alert(Tone::Danger, what)
            .flex_wrap()
            .child(label(detail).flex_shrink(1.0))
            .child(
                icon_button(|| Icon::Close, || t!("bar.dismiss"))
                    .small()
                    .on_press(move || self.delete_failed.set(None)),
            )
    }
}

fn step_text(step: StepFilter) -> fn() -> String {
    match step {
        StepFilter::All => || t!("models.step.all"),
        StepFilter::Vocals => || t!("models.filter.vocals"),
        StepFilter::Karaoke => || t!("models.filter.karaoke"),
        StepFilter::Dereverb => || t!("models.filter.dereverb"),
        StepFilter::Other => || t!("models.step.other"),
    }
}

fn order_text(by: SortBy) -> String {
    match by {
        SortBy::Name => t!("models.col.name"),
        SortBy::Arch => t!("models.col.arch"),
        SortBy::Stems => t!("models.col.stems"),
        SortBy::Sdr => t!("models.col.sdr"),
        SortBy::Size => t!("models.col.size"),
        SortBy::Status => t!("models.col.status"),
    }
}
