//! A download in progress: what is being fetched, a bar, and "done of total".

use gpui_kit::component::{ActiveTheme as _, h_flex, label::Label, progress::Progress, v_flex};
use gpui_kit::*;
use rust_i18n::t;

use crate::units;

#[derive(IntoElement)]
pub struct DownloadProgress {
    id: ElementId,
    what: SharedString,
    done: u64,
    total: u64,
}

impl DownloadProgress {
    pub fn new(
        id: impl Into<ElementId>,
        what: impl Into<SharedString>,
        done: u64,
        total: u64,
    ) -> Self {
        Self {
            id: id.into(),
            what: what.into(),
            done,
            total,
        }
    }
}

impl RenderOnce for DownloadProgress {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let amount = if self.total > 0 {
            t!(
                "download.amount",
                done = units::bytes(self.done),
                total = units::bytes(self.total),
                percent = format!("{:.0}", units::percent(self.done, self.total))
            )
            .into_owned()
        } else {
            units::bytes(self.done)
        };
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_3()
                    .justify_between()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .overflow_hidden()
                            .child(Label::new(self.what).text_sm()),
                    )
                    .child(
                        Label::new(amount)
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                    ),
            )
            .child(
                Progress::new(self.id)
                    .value(units::percent(self.done, self.total))
                    .loading(self.total == 0),
            )
    }
}
