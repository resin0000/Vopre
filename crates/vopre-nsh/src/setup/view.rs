//! What setup shows in each phase, and the log below it.

use nsh_base::theme;
use nsh_core::element::{KeyOptions, on_key_with};
use nsh_core::keymap::OverFocused;
use nsh_core::prelude::*;
use vopre_core::setup::{FailedAt, Phase};
use vopre_env::DataDir;

use super::{Setup, SetupEvent};
use crate::services::open;
use crate::shared::download_progress;
use crate::t;
use crate::ui::{
    Icon, Tone, body_text, button, card, code, col, heading, icon, label, muted, page,
    progress_bar, rem, row, spinner,
};

/// What of [`Phase`] decides which controls there are.
#[derive(Clone, PartialEq)]
enum Shown {
    Environment,
    Starting,
    Tiers,
    Downloading,
    Failed(FailedAt, String),
    Cancelled,
}

impl Setup {
    pub fn view(self) -> AnyElement {
        // Enter also after a click on a tier, which leaves the focus there; a button reached with
        // Tab keeps its Enter.
        let options = KeyOptions {
            over_focused: OverFocused::Pointer,
            ..KeyOptions::default()
        };
        on_key_with("enter", options, move |_| self.confirm());
        page(
            42.0,
            col()
                .gap_4()
                .child(muted(move || {
                    let folder = self.data_root.get().display().to_string();
                    t!("setup.title", folder = folder)
                }))
                .child(self.body())
                .child(self.log()),
        )
        .into_element()
    }

    fn body(self) -> View {
        let shown = computed(move || {
            Some(self.read(|model| match &model.phase {
                Phase::Environment => Shown::Environment,
                Phase::Starting => Shown::Starting,
                Phase::NeedModels { .. } => Shown::Tiers,
                Phase::Downloading { .. } => Shown::Downloading,
                Phase::Failed { at, message } => Shown::Failed(*at, message.clone()),
                Phase::Cancelled { .. } => Shown::Cancelled,
            }))
        });
        card().p_6().child(dynamic(move || {
            shown.get().map(|shown| match shown {
                Shown::Environment => col()
                    .gap_3()
                    .child(heading(|| t!("setup.environment.title")))
                    .child(body_text(|| t!("setup.environment.body")))
                    .child(self.activity(|| t!("setup.environment.title")))
                    .child(self.cancel_button()),
                Shown::Starting => col()
                    .gap_3()
                    .child(
                        row()
                            .gap_3()
                            .child(spinner(1.0))
                            .child(heading(|| t!("setup.starting.title"))),
                    )
                    .child(body_text(|| t!("setup.starting.body"))),
                Shown::Tiers => self.tiers(),
                Shown::Downloading => col()
                    .gap_3()
                    .child(heading(|| t!("setup.downloading.title")))
                    .child(body_text(move || {
                        let count = self.read(|model| match &model.phase {
                            Phase::Downloading { ids } => ids.len(),
                            _ => 0,
                        });
                        t!("setup.downloading.body", count = count)
                    }))
                    .child(self.activity(|| t!("setup.downloading.title")))
                    .child(self.cancel_button()),
                Shown::Failed(at, message) => col()
                    .gap_3()
                    .child(failure(at, message))
                    .child(self.recovery()),
                Shown::Cancelled => col()
                    .gap_3()
                    .child(heading(|| t!("setup.cancelled.title")))
                    .child(body_text(|| t!("setup.cancelled.body")))
                    .child(self.recovery()),
            })
        }))
    }

    /// The step's text, with the bar of its download or one without an amount. `name` is what
    /// screen readers call the latter.
    fn activity(self, name: impl Fn() -> String + Copy + 'static) -> View {
        let step = computed(move || self.read(|model| model.step.clone()));
        let has_step = computed(move || step.with(Option::is_some));
        let download = computed(move || self.read(|model| model.download.clone()));
        let downloading = computed(move || download.with(Option::is_some));
        col()
            .child(when(has_step, move || {
                label(move || step.get().unwrap_or_default())
            }))
            .child(
                when(downloading, move || {
                    download_progress(
                        move || {
                            let what = download.get().map(|(what, ..)| what);
                            SharedString::from(what.unwrap_or_default())
                        },
                        move || {
                            download
                                .get()
                                .map_or((0, 0), |(_, done, total)| (done, total))
                        },
                    )
                })
                .otherwise(move || progress_bar(name, None::<f32>)),
            )
    }

    fn cancel_button(self) -> View {
        let cancelling = computed(move || self.read(|model| model.cancel.is_cancelled()));
        row().justify_end().child(
            button(move || {
                if cancelling.get() {
                    t!("common.cancelling")
                } else {
                    t!("common.cancel")
                }
            })
            .disabled(cancelling)
            .on_press(move || self.cancel()),
        )
    }

    fn recovery(self) -> View {
        let log = DataDir::open(self.data_root.get())
            .map(|data| data.logs().join("sidecar.log"))
            .ok()
            .filter(|log| log.is_file());
        row()
            .flex_wrap()
            .justify_end()
            .child(
                button(|| t!("setup.change_folder"))
                    .ghost()
                    .on_press(move || self.emit(SetupEvent::ChangeFolder)),
            )
            .children(
                log.map(|log| button(|| t!("common.open_log")).on_press(move || open::path(&log))),
            )
            .child(
                button(|| t!("common.retry"))
                    .primary()
                    .icon(Icon::RefreshCw)
                    .on_press(move || self.retry()),
            )
    }

    fn log(self) -> View {
        let open = self.show_log;
        // Its own icon and text for each state, so two buttons rather than one that changes.
        let toggle = move |glyph: Icon, text: fn() -> String| {
            button(text)
                .ghost()
                .small()
                .icon(glyph)
                .on_press(move || open.update(|open| *open = !*open))
        };
        col()
            .child(
                row().child(
                    when(open, move || {
                        toggle(Icon::ChevronDown, || t!("setup.hide_details"))
                    })
                    .otherwise(move || toggle(Icon::ChevronRight, || t!("setup.show_details"))),
                ),
            )
            .child(when(open, move || self.log_lines()))
    }

    fn log_lines(self) -> impl IntoElement {
        let lines = computed(move || self.read(|model| model.log.join("\n")));
        let empty = computed(move || lines.with(String::is_empty));
        scroll()
            .h(rem(16.0))
            .rounded(|| theme().radius)
            .border_1()
            .border_color(|| theme().border)
            .bg(|| theme().muted)
            .child(
                view().p_2().child(
                    when(empty, || muted(|| t!("setup.log_empty")))
                        .otherwise(move || code(move || lines.get())),
                ),
            )
    }
}

/// `ui::alert` with a title above the message.
fn failure(at: FailedAt, message: String) -> View {
    let title = move || match at {
        FailedAt::Environment => t!("setup.failed.environment"),
        FailedAt::Engine => t!("setup.failed.engine"),
        FailedAt::Models => t!("setup.failed.models"),
    };
    let spoken = message.clone();
    let color = || Tone::Danger.color();
    row()
        .role(AccessibilityRole::Alert)
        .label(move || format!("{}: {spoken}", title()))
        .items_start()
        .gap_3()
        .px_3()
        .py_2()
        .rounded(|| theme().radius)
        .border_1()
        .border_color(move || color().opacity(0.6))
        .bg(move || color().opacity(0.12))
        .child(icon(Icon::CircleX, 1.0).text_color(color))
        .child(
            col()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(crate::ui::card_title(title))
                .child(label(message)),
        )
}
