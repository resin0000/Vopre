//! The shortcuts of the pages.

use nsh_core::element::{KeyOptions, on_key_with};
use nsh_core::keymap::{OverFocused, When};
use nsh_core::prelude::*;

use super::Shell;
use super::page::Page;
use super::pages::Pages;
use crate::songs::PlayerOn;
use crate::ui::{confirming, select_open};

impl Shell {
    /// They live as long as the view that calls this, that of `page`. nsh fires a window's
    /// shortcuts under an open dialog or drop-down too, so they are only bound while none is open.
    pub(super) fn bind_keys(self, pages: Pages, page: Page) {
        let Pages {
            job, create, songs, ..
        } = pages;
        let free = computed(move || !create.has_dialog() && !confirming() && !select_open());
        // Also from a text box, as in the lyrics, and with a button focused.
        let anywhere = KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        };
        if let Some(parent) = page.parent() {
            effect(move || {
                if free.get() {
                    on_key_with("escape", anywhere, move |_| self.go(parent));
                }
            });
        }
        let in_options = signal(false);
        let start = move || match (page, page.mode()) {
            (Page::Redo(mode), _) => pages.start_redo(mode),
            (_, Some(mode)) => create.start(mode),
            _ => {}
        };
        if page.mode().is_some() || matches!(page, Page::Redo(_)) {
            effect(move || {
                if free.get() {
                    on_key_with("ctrl+enter", anywhere, move |_| start());
                }
            });
        }
        if page.mode().is_some() {
            effect(move || {
                if free.get() && job.busy.get() {
                    on_key_with("escape", anywhere, move |_| job.request_cancel());
                }
            });
            create
                .options_area
                .on_focus_in(move || in_options.set(true));
            create
                .options_area
                .on_focus_out(move || in_options.set(false));
        }
        if page.player_on() != PlayerOn::Nothing {
            // A closed question gives the focus back to the delete button, which Space would press
            // again: take it from there.
            let asked = stored(false);
            effect(move || {
                if confirming() {
                    asked.replace(true);
                }
            });
            pages.root.on_focus_in(move || {
                if !untracked(confirming) && asked.replace(false) {
                    pages.focus();
                }
            });
            songs.bind_player_keys(free, in_options);
        }
    }
}
