//! How a job or a download ended, and what to do next.

use nsh_core::prelude::*;
use vopre_core::bar::BarState;
use vopre_core::library::DownloadOutcome;

use super::{Bar, BarEvent, Room, texts, title, words};
use crate::job::texts::{job_error, start_blocker};
use crate::services::open;
use crate::t;
use crate::ui::{
    Button, Icon, button, code, control_radius, danger_color, icon, icon_button, label, rem,
    secondary, secondary_color, subtle_color, success_color, tooltip,
};

impl Bar {
    pub(super) fn ended_row(self, state: BarState, room: Memo<Room>) -> View {
        let good = matches!(
            state,
            BarState::Done { .. } | BarState::LibraryEnded(DownloadOutcome::Installed)
        );
        let stopped = matches!(
            state,
            BarState::Cancelled { .. } | BarState::LibraryEnded(DownloadOutcome::Cancelled)
        );
        let glyph = match (good, stopped) {
            (true, _) => icon(Icon::CircleCheck, 1.25).text_color(success_color),
            (_, true) => icon(Icon::CircleX, 1.25).text_color(secondary_color),
            _ => icon(Icon::CircleX, 1.25).text_color(danger_color),
        };
        let library = matches!(state, BarState::LibraryEnded(_));
        let can_retry = matches!(
            state,
            BarState::Failed {
                can_retry: true,
                ..
            } | BarState::Cancelled {
                can_retry: true,
                ..
            }
        );
        let has_details = self.shape.with_untracked(super::Shape::has_details);
        let can_open = matches!(state, BarState::Done { can_open: true, .. });
        let has_note = note(&state).is_some();
        let said = state.clone();
        self.row()
            .child(glyph)
            .child(
                words()
                    .child(title(move || what(&said)))
                    .children(has_note.then(|| {
                        secondary(move || note(&state).unwrap_or_default()).number_of_lines(2_u32)
                    })),
            )
            .children(has_details.then(|| self.details_button()))
            .child(self.dismiss_button(library, room))
            .children(can_retry.then(|| self.try_again_button()))
            .children(can_open.then(|| {
                button(|| t!("bar.open_song"))
                    .primary()
                    .on_press(move || self.send(BarEvent::OpenSong))
            }))
    }

    fn details_button(self) -> Button {
        button(move || {
            if self.is_open() {
                t!("bar.hide_details")
            } else {
                t!("bar.details")
            }
        })
        .on_press(move || self.toggle())
    }

    fn dismiss_button(self, library: bool, room: Memo<Room>) -> impl IntoElement {
        let dismiss = move || {
            self.send(if library {
                BarEvent::DismissDownload
            } else {
                BarEvent::Dismiss
            });
        };
        let tight = computed(move || room.get() == Room::Tight);
        when(tight, move || {
            icon_button(|| Icon::Close, || t!("bar.dismiss")).on_press(dismiss)
        })
        .otherwise(move || button(|| t!("bar.dismiss")).on_press(dismiss))
    }

    /// Off while no job can start, such as during the cleanup of the cache after every job. That
    /// isn't in [`BarState`]: a new shape would close the details and move the focus.
    fn try_again_button(self) -> View {
        let blocker = computed(move || {
            let library_busy = self.job.activity.is_library_busy();
            self.job.read_run(|model| model.work_blocker(library_busy))
        });
        let blocked = computed(move || blocker.get().is_some());
        let reason = move || blocker.get().map(start_blocker).unwrap_or_default();
        // Takes the presses of the button while that is off, which would open the details.
        view()
            .accessible(false)
            .focusable(false)
            .on_press(|| {})
            .tooltip(tooltip(reason).disabled(move || !blocked.get()))
            .child(
                button(|| t!("bar.try_again"))
                    .primary()
                    .disabled(blocked)
                    .on_press(move || self.send(BarEvent::TryAgain)),
            )
    }

    /// All of what went wrong, over the bar.
    pub(super) fn details(self, state: BarState) -> View {
        let detail = match &state {
            BarState::Failed { error, .. } => error.detail().map(str::to_owned),
            BarState::LibraryEnded(DownloadOutcome::SomeFailed { detail, .. }) => {
                Some(detail.clone())
            }
            _ => None,
        };
        let has_log = matches!(state, BarState::Failed { .. });
        view()
            .gap(rem(0.625))
            .pb(rem(0.25))
            .child(label(move || note(&state).unwrap_or_default()).selectable(true))
            .children(detail.map(|detail| {
                view()
                    .p(rem(0.625))
                    .rounded(control_radius())
                    .bg(subtle_color)
                    .child(code(detail).selectable(true))
            }))
            .children(has_log.then(|| {
                view().flex_row().child(
                    button(|| t!("common.open_log"))
                        .small()
                        .icon(Icon::FileText)
                        .on_press(move || open::path(self.job.engine().log_path())),
                )
            }))
    }
}

fn what(state: &BarState) -> String {
    match state {
        BarState::Done { job, .. } => texts::done(job.as_ref()),
        BarState::Failed { job, .. } => texts::failed(job.as_ref()),
        BarState::Cancelled { job, .. } => texts::cancelled(job.as_ref()),
        BarState::LibraryEnded(outcome) => texts::library_ended(outcome).0,
        _ => String::new(),
    }
}

fn note(state: &BarState) -> Option<String> {
    match state {
        BarState::Done {
            took, reused_stems, ..
        } => Some(texts::took(*took, *reused_stems)),
        BarState::Failed { error, .. } => Some(job_error(error)),
        BarState::Cancelled {
            after, download, ..
        } => Some(texts::cancelled_note(*after, *download)),
        BarState::LibraryEnded(outcome) => texts::library_ended(outcome).1,
        _ => None,
    }
}
