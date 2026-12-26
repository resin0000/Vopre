//! Asks before closing the app cuts work short.

use nsh_core::element::desktop::quit;
use nsh_core::prelude::*;
use vopre_core::closing::Work;
use vopre_core::update::UpdateState;

use super::{Screen, Shell};
use crate::t;
use crate::ui::{Confirm, confirm_while, is_asking};

impl Shell {
    /// What closing the app now would cut short. Tracked.
    fn unfinished(self) -> Option<Work> {
        let of_screen = match self.screen.get() {
            Screen::Blank | Screen::FirstRun(_) => None,
            Screen::Setup(setup) => setup.unfinished(),
            Screen::Job(pages) => pages.get().unfinished(),
        };
        of_screen.or_else(|| self.update.with(UpdateState::unfinished))
    }

    /// Every way the user closes the app ends up here. (The system shutting down doesn't, and
    /// isn't held up.) The question follows the work: its text changes with it, and when the work
    /// ends the question goes and the app stays open.
    pub(super) fn request_quit(self) {
        if untracked(|| self.unfinished()).is_none() {
            quit();
            return;
        }
        // Closed from the taskbar or the Dock: the question would be out of sight.
        if let Some(window) = self.window.get() {
            window.focus();
        }
        if self.is_asking_to_close() {
            return;
        }
        let asked = confirm_while(self.root, move || self.unfinished().map(question), quit);
        self.closing.replace(Some(asked));
    }

    /// The question about closing the app is open.
    pub(super) fn is_asking_to_close(self) -> bool {
        matches!(self.closing.get(), Some(asked) if untracked(|| is_asking(asked)))
    }
}

fn question(work: Work) -> Confirm {
    Confirm {
        title: t!("app.close.title"),
        body: match work {
            Work::Job => t!("app.close.job"),
            Work::Models => t!("app.close.models"),
            Work::Setup => t!("app.close.setup"),
            Work::Update => t!("app.close.update"),
        },
        action: t!("app.close.action"),
        keep: Some(t!("app.close.keep")),
        danger: true,
    }
}
