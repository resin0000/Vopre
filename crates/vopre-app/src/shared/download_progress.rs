//! A download in progress: what is being fetched, a bar, and "done of total".

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::units;

use crate::t;
use crate::ui::{col, label, progress_bar, row};

/// `amount` is (done, total) in bytes; a total of 0 is unknown.
pub fn download_progress(
    what: impl IntoReactive<SharedString>,
    amount: impl IntoReactive<(u64, u64)>,
) -> View {
    let what = what.into_reactive();
    let amount = amount.into_reactive();
    let amount = computed(move || amount.get());
    col()
        .child(
            row()
                .gap_3()
                .child(
                    label(what.clone())
                        .flex_1()
                        .min_w_0()
                        .number_of_lines(1_u32),
                )
                .child(
                    label(move || {
                        let (done, total) = amount.get();
                        if total == 0 {
                            return units::bytes(done);
                        }
                        t!(
                            "download.amount",
                            done = units::bytes(done),
                            total = units::bytes(total),
                            percent = format!("{:.0}", units::percent(done, total))
                        )
                    })
                    .tabular_nums()
                    .text_color(|| theme().muted_foreground),
                ),
        )
        .child(progress_bar(what, move || {
            let (done, total) = amount.get();
            (total > 0).then(|| units::percent(done, total) / 100.0)
        }))
}
