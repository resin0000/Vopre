//! A job or a download at work. One view for all of it, whose texts and line follow the state.

use nsh_core::prelude::*;
use vopre_core::bar::BarState;
use vopre_core::units;

use super::{Bar, BarEvent, Room, caption, takes_presses, texts, title, words};
use crate::t;
use crate::ui::{Icon, accent, button, icon_button, progress_bar, rem, row, secondary, spinner};

impl Bar {
    pub(super) fn work_row(self, room: Memo<Room>) -> View {
        let opens = computed(move || self.can_open());
        self.row()
            .child(spinner(1.25).text_color(accent))
            .child(self.progress(room))
            .child(when(opens, move || {
                // The chevron stands in its button as if it had none.
                view().mx(rem(-0.5)).child(
                    icon_button(
                        move || {
                            if self.is_open() {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronUp
                            }
                        },
                        move || {
                            if self.is_open() {
                                t!("bar.hide_steps")
                            } else {
                                t!("bar.show_steps")
                            }
                        },
                    )
                    .on_press(move || self.toggle()),
                )
            }))
            .child(takes_presses(
                button(|| t!("common.cancel"))
                    .disabled(self.cancelling)
                    .on_press(move || self.cancel()),
            ))
            .child(self.start_button_during_download())
    }

    fn cancel(self) {
        let library = |state: &BarState| matches!(state, BarState::LibraryDownload(_));
        if self.state.with_untracked(library) {
            self.send(BarEvent::CancelDownload);
        } else {
            self.cancel_pressed.replace(true);
            self.send(BarEvent::Cancel);
        }
    }

    /// The library's download shows in the place of Start, which is off until it is done.
    fn start_button_during_download(self) -> impl IntoElement {
        let shows = move || {
            let library = |state: &BarState| matches!(state, BarState::LibraryDownload(_));
            self.page.get().is_some() && self.state.with(library)
        };
        when(shows, move || {
            self.start_button()
                .disabled(true)
                .tooltip(|| t!("bar.models_downloading"))
        })
    }

    fn progress(self, room: Memo<Room>) -> View {
        let what = move || {
            if self.cancelling.get() {
                return t!("common.cancelling");
            }
            self.state.with(|state| match state {
                BarState::Downloading { .. } => t!("job.downloading.title"),
                BarState::Running(running) => texts::about(running.job.as_ref()),
                BarState::LibraryDownload(download) => t!(
                    "bar.library.title",
                    number = download.number,
                    total = download.total
                ),
                _ => String::new(),
            })
        };
        let fraction = computed(move || {
            self.state.with(|state| match state {
                BarState::Downloading { done, total, .. } if *total > 0 => {
                    Some(f64::from(units::percent(*done, *total)) / 100.0)
                }
                BarState::Running(running) => Some(running.fraction),
                BarState::LibraryDownload(download) => Some(download.fraction),
                _ => None,
            })
        });
        let percent = move || fraction.get().map(texts::percent).unwrap_or_default();
        let note = move || {
            self.state.with(|state| match state {
                BarState::Cancelling { download: true, .. } => t!("bar.cancelling.download"),
                BarState::Cancelling { .. } => t!("bar.cancelling.step"),
                BarState::LibraryDownload(download) if download.cancelling => {
                    t!("bar.cancelling.download")
                }
                BarState::LibraryDownload(download) => texts::library_download(download),
                BarState::Downloading {
                    what, done, total, ..
                } => texts::download(what, *done, *total),
                BarState::Running(running) => {
                    let step = running.step.filter(|_| room.get() > Room::Tight);
                    texts::step(step, running.stage)
                }
                _ => String::new(),
            })
        };
        let started = computed(move || {
            self.state.with(|state| match state {
                BarState::Running(running) => Some(running.started),
                _ => None,
            })
        });
        let shows_elapsed = computed(move || started.get().is_some() && room.get() == Room::All);
        let elapsed = move || {
            // Goes up every second, also while nothing else changes.
            self.job.read_run(|_| ());
            let started = started.get();
            started.map_or_else(String::new, |at| units::elapsed(at.elapsed()))
        };
        let goes_on = computed(move || !self.cancelling.get());
        words()
            .gap(rem(0.375))
            .child(
                row()
                    .gap(rem(0.75))
                    .child(title(what).flex_1().min_w_0())
                    .child(when(goes_on, move || title(percent).tabular_nums())),
            )
            .child(when(goes_on, move || {
                progress_bar(what, move || fraction.get().map(|fraction| fraction as f32))
            }))
            .child(
                row()
                    .gap(rem(0.75))
                    .child(caption(note).flex_1().min_w_0())
                    .child(when(shows_elapsed, move || {
                        secondary(elapsed).tabular_nums()
                    })),
            )
    }
}
