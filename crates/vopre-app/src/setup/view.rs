//! What setup shows in each phase: one card with the step, the log and the buttons.

use std::time::Duration;

use nsh_core::element::announce_for_accessibility;
use nsh_core::prelude::*;
use vopre_core::setup::{FailedAt, Phase};
use vopre_env::DataDir;

use super::{Setup, SetupEvent};
use crate::services::{open, work};
use crate::shared::{download_progress, on_enter, start_actions, start_card, start_page};
use crate::t;
use crate::ui::{
    Icon, Tone, body_text, button, code, col, control_radius, focus_ring, full_text_on_hover,
    heading, label, muted, progress_bar, rem, row, subtle_color, titled_alert,
};

/// The width of the card in rems.
const WIDTH: f32 = 42.0;
/// The height of the log in rems.
const LOG: f32 = 12.0;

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

impl Shown {
    fn of(phase: &Phase) -> Self {
        match phase {
            Phase::Environment => Self::Environment,
            Phase::Starting => Self::Starting,
            Phase::NeedModels { .. } => Self::Tiers,
            Phase::Downloading { .. } => Self::Downloading,
            Phase::Failed { at, message } => Self::Failed(*at, message.clone()),
            Phase::Cancelled { .. } => Self::Cancelled,
        }
    }

    fn title(&self) -> String {
        match self {
            Self::Environment => t!("setup.environment.title"),
            Self::Starting => t!("setup.starting.title"),
            Self::Tiers => t!("setup.models.title"),
            Self::Downloading => t!("setup.downloading.title"),
            Self::Failed(FailedAt::Environment, _) => t!("setup.failed.environment"),
            Self::Failed(FailedAt::Engine, _) => t!("setup.failed.engine"),
            Self::Failed(FailedAt::Models, _) => t!("setup.failed.models"),
            Self::Cancelled => t!("setup.cancelled.title"),
        }
    }
}

impl Setup {
    pub fn view(self) -> AnyElement {
        on_enter(move || self.confirm());
        let shown = computed(move || Some(self.read(|model| Shown::of(&model.phase))));
        let title = move || shown.with(|shown| shown.as_ref().map(Shown::title));
        let card = element_ref();
        self.keep_focus(card, shown);
        announce(shown);
        let folder = move || {
            let folder = self.data_root.get().display().to_string();
            t!("setup.title", folder = folder)
        };
        start_page(
            WIDTH,
            col()
                .gap(rem(1.0))
                .child(
                    start_card(&card, move || title().unwrap_or_default())
                        .child(dynamic(move || shown.get().map(|shown| self.step(shown))))
                        .child(self.log())
                        .child(dynamic(move || {
                            shown.get().and_then(|shown| self.buttons(&shown))
                        })),
                )
                .child(
                    view()
                        .items_center()
                        .px(rem(1.5))
                        .child(full_text_on_hover(folder, muted).max_w_full()),
                ),
        )
        .into_element()
    }

    /// The button that had the focus may go with a new step: the card takes it then, so that Tab
    /// goes on from there. Not the next button, which a second Enter would press.
    fn keep_focus(self, card: ElementRef, shown: Memo<Option<Shown>>) {
        let has_focus = stored(false);
        card.on_focus_in(move || {
            has_focus.replace(true);
        });
        card.on_focus_out(move || {
            has_focus.replace(false);
        });
        let cancelling = self.cancelling();
        let before = stored(None);
        effect(move || {
            let now = Some((shown.get(), cancelling.get()));
            let was = before.replace(now.clone());
            if was.is_some() && was != now && has_focus.get() {
                work::after(self.scope, Duration::ZERO, move || card.focus());
            }
        });
    }

    fn step(self, shown: Shown) -> View {
        let title = {
            let shown = shown.clone();
            move || shown.title()
        };
        let about =
            |body: fn() -> String| col().child(heading(title.clone())).child(body_text(body));
        match shown {
            Shown::Environment => col()
                .gap(rem(1.0))
                .child(about(|| t!("setup.environment.body")))
                .child(self.activity(title)),
            Shown::Starting => col()
                .gap(rem(1.0))
                .child(about(|| t!("setup.starting.body")))
                .child(progress_bar(title, None::<f32>)),
            Shown::Tiers => self.tiers(),
            Shown::Downloading => {
                let count = move || {
                    self.read(|model| match &model.phase {
                        Phase::Downloading { ids } => ids.len(),
                        _ => 0,
                    })
                };
                col()
                    .gap(rem(1.0))
                    .child(
                        col()
                            .child(heading(title.clone()))
                            .child(body_text(move || {
                                t!("setup.downloading.body", count = count())
                            })),
                    )
                    .child(self.activity(title))
            }
            Shown::Failed(_, message) => titled_alert(Tone::Danger, title, message),
            Shown::Cancelled => titled_alert(Tone::Neutral, title, || t!("setup.cancelled.body")),
        }
    }

    /// The step's text, with the bar of its download or one without an amount. `name` is what
    /// screen readers call the latter. As high with an amount as without, so that the card keeps
    /// its size.
    fn activity(self, name: impl Fn() -> String + Clone + 'static) -> View {
        let step = computed(move || self.read(|model| model.step.clone()));
        let has_step = computed(move || step.with(Option::is_some));
        let download = computed(move || self.read(|model| model.download.clone()));
        let downloading = computed(move || download.with(Option::is_some));
        col()
            .min_h(rem(3.75))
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
                .otherwise(move || progress_bar(name.clone(), None::<f32>)),
            )
    }

    // -- the buttons --------------------------------------------------------------------

    fn buttons(self, shown: &Shown) -> Option<View> {
        match shown {
            Shown::Environment | Shown::Downloading => Some(self.cancel_button()),
            Shown::Starting => None,
            Shown::Tiers => Some(self.tier_buttons()),
            Shown::Failed(..) | Shown::Cancelled => Some(self.recovery()),
        }
    }

    fn cancelling(self) -> Memo<bool> {
        computed(move || self.read(|model| model.cancel.is_cancelled()))
    }

    fn cancel_button(self) -> View {
        let cancelling = self.cancelling();
        start_actions().child(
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
        start_actions()
            .child(
                button(|| t!("setup.change_folder"))
                    .on_press(move || self.emit(SetupEvent::ChangeFolder)),
            )
            .children(
                log.map(|log| button(|| t!("common.open_log")).on_press(move || open::path(&log))),
            )
            .child(
                button(|| t!("common.retry"))
                    .primary()
                    .on_press(move || self.retry()),
            )
    }

    // -- the log ------------------------------------------------------------------------

    fn log(self) -> View {
        let open = self.show_log;
        let toggle = button(move || {
            if open.get() {
                t!("setup.hide_details")
            } else {
                t!("setup.show_details")
            }
        })
        .ghost()
        .small()
        .icon_from(move || {
            if open.get() {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            }
        })
        .on_press(move || open.update(|open| *open = !*open));
        col()
            // The icon of the button in line with the texts above it.
            .child(row().ml(rem(-0.75)).child(toggle))
            .child(when(open, move || self.log_lines()))
    }

    /// Stays at the last line while it grows, unless the user scrolled up.
    fn log_lines(self) -> View {
        let lines = computed(move || self.read(|model| model.log.join("\n")));
        let empty = computed(move || lines.with(String::is_empty));
        let log = element_ref();
        let last = stored(ScrollEvent::default());
        let follows = stored(true);
        scroll_with_keys(log, last);
        view()
            .rounded(control_radius())
            .bg(subtle_color)
            .overflow_hidden()
            .child(
                scroll()
                    .element_ref(&log)
                    .focusable(true)
                    .label(|| t!("setup.log"))
                    .focus_visible(focus_ring)
                    .h(rem(LOG))
                    .on_scroll(move |event: &ScrollEvent| {
                        follows.replace(is_at_end(event));
                        last.replace(*event);
                    })
                    .child(
                        view()
                            .p(rem(0.75))
                            .on_layout(move |_: &Bounds<Points>| {
                                if follows.get() {
                                    log.scroll_to_end(false);
                                }
                            })
                            .child(
                                when(empty, || muted(|| t!("setup.log_empty")))
                                    .otherwise(move || code(move || lines.get()).selectable(true)),
                            ),
                    ),
            )
    }
}

/// Have screen readers say which step this is, but no progress. They read an alert by themselves.
fn announce(shown: Memo<Option<Shown>>) {
    effect(move || {
        let title = shown.with(|shown| match shown {
            Some(Shown::Failed(..) | Shown::Cancelled) | None => None,
            Some(shown) => Some(shown.title()),
        });
        if let Some(title) = title {
            announce_for_accessibility(title);
        }
    });
}

fn is_at_end(event: &ScrollEvent) -> bool {
    event.offset.y + event.size.height >= event.content_size.height - px(4.0)
}

/// The arrow and page keys scroll `area` while it has the focus; nsh has no keys for that. `last` is
/// where it is.
fn scroll_with_keys(area: ElementRef, last: Stored<ScrollEvent>) {
    let focused = signal(false);
    area.on_focus_in(move || focused.set(true));
    area.on_focus_out(move || focused.set(false));
    effect(move || {
        if !focused.get() {
            return;
        }
        let options = KeyOptions {
            for_focus: true,
            repeat: true,
            ..KeyOptions::default()
        };
        // In parts of its height.
        for (key, part) in [
            ("up", -0.2),
            ("down", 0.2),
            ("pageup", -0.9),
            ("pagedown", 0.9),
        ] {
            on_key_with(key, options, move |_| {
                let now = last.get();
                let end = (now.content_size.height - now.size.height).0.max(0.0);
                let y = now.offset.y.0 + part * now.size.height.0;
                let to = Point {
                    x: px(0.0),
                    y: px(y.clamp(0.0, end)),
                };
                area.scroll_to(to, false);
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use nsh_core::geometry::size;

    use super::*;

    #[test]
    fn the_log_follows_only_from_its_end() {
        let at = |y: f32| ScrollEvent {
            offset: Point {
                x: px(0.0),
                y: px(y),
            },
            content_size: size(px(100.0), px(500.0)),
            size: size(px(100.0), px(200.0)),
            ..ScrollEvent::default()
        };
        assert!(is_at_end(&at(300.0)));
        assert!(is_at_end(&at(299.5)));
        assert!(!is_at_end(&at(250.0)));
    }
}
