//! Start, on the pages that have it: the song and what would be made of it, or what stands in the
//! way.

use nsh_core::prelude::*;
use vopre_core::bar::BarState;
use vopre_core::job::StartBlocker;

use super::{Bar, BarEvent, caption, texts, title, words};
use crate::job::texts::start_blocker;
use crate::t;
use crate::ui::{
    Button, Icon, accent_text, button, card_title, control_radius, focus_ring, icon, label,
    secondary_color,
};

impl Bar {
    /// The texts follow the state, but the button stays: it may have the focus.
    pub(super) fn start_row(self) -> View {
        let blocker = computed(move || {
            self.state.with(|state| match state {
                BarState::Blocked(blocker) => Some(*blocker),
                _ => None,
            })
        });
        let ready = computed(move || self.state.with(|s| matches!(s, BarState::Ready(_))));
        let blocked = computed(move || blocker.get().is_some());
        let glyph = dynamic(move || {
            let glyph = if blocked.get() {
                Icon::Info
            } else {
                Icon::Music
            };
            icon(glyph, 1.25).text_color(secondary_color)
        });
        let song = move || {
            self.state.with(|state| match state {
                BarState::Ready(ready) => texts::song(&ready.title),
                _ => t!("bar.no_song"),
            })
        };
        let makes = move || {
            self.state.with(|state| match state {
                BarState::Ready(ready) => texts::ready(ready),
                _ => String::new(),
            })
        };
        let reason = move || blocker.get().map(start_blocker).unwrap_or_default();
        self.row()
            .child(glyph)
            .child(
                words().child(
                    when(blocked, move || {
                        view()
                            .child(label(reason).number_of_lines(2_u32))
                            .child(dynamic(move || self.way_out(blocker.get()?)))
                    })
                    .otherwise(move || {
                        view()
                            .child(title(song))
                            .child(when(ready, move || caption(makes)))
                    }),
                ),
            )
            .child(self.start_button().disabled(move || !ready.get()))
    }

    pub(super) fn start_button(self) -> Button {
        button(move || texts::start(self.page.get()))
            .primary()
            .big()
            .icon(Icon::PlayFill)
            .on_press(move || self.send(BarEvent::Start))
    }

    /// A link to what solves it, where a page can.
    fn way_out(self, blocker: StartBlocker) -> Option<View> {
        let link = |name: fn() -> String, event: fn() -> BarEvent| {
            let link = nsh_base::button()
                .on_press(move || self.send(event()))
                .accessibility_label(move || Some(name().into()))
                .rounded(control_radius())
                .focus_visible(focus_ring)
                .cursor_pointer()
                .child(card_title(name).text_color(accent_text));
            // As wide as its text.
            view().flex_row().child(link)
        };
        match blocker {
            StartBlocker::EngineStopped => Some(link(
                || t!("app.restart_engine"),
                || BarEvent::RestartEngine,
            )),
            StartBlocker::LibraryBusy => {
                Some(link(|| t!("bar.show_models"), || BarEvent::ShowModels))
            }
            StartBlocker::NeedModel => {
                Some(link(|| t!("bar.choose_model"), || BarEvent::ChooseModel))
            }
            _ => None,
        }
    }
}
