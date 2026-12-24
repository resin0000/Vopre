//! The screen's shortcuts. nsh fires a window's shortcuts under an open dialog or drop-down too, so
//! they are only bound while none is open.

use nsh_core::element::{KeyOptions, on_key_with};
use nsh_core::keymap::{OverFocused, When};
use nsh_core::prelude::*;

use crate::job::Screen;
use crate::player::Player;
use crate::ui::{confirming, select_open};

impl Screen {
    /// The shortcuts live as long as the view that calls this.
    pub(crate) fn bind_keys(self) {
        // A closed question gives the focus back to the delete button, which Space would press
        // again: take it from there.
        let asked = stored(false);
        effect(move || {
            if confirming() {
                asked.replace(true);
            }
        });
        self.root.on_focus_in(move || {
            if !untracked(confirming) && asked.replace(false) {
                self.focus();
            }
        });
        let free = computed(move || {
            self.picking.with(Option::is_none)
                && self.preset_dialog.with(Option::is_none)
                && !confirming()
                && !select_open()
        });
        // Also from a text box, as in the lyrics, and with a button focused.
        let anywhere = KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        };
        effect(move || {
            if free.get() {
                on_key_with("ctrl+enter", anywhere, move |_| self.start());
            }
        });
        effect(move || {
            if free.get() && self.busy.get() {
                on_key_with("escape", anywhere, move |_| self.request_cancel());
            }
        });

        let playing = computed(move || free.get() && self.player.with(Option::is_some));
        let play = move |key: &str, options: KeyOptions, run: fn(Player)| {
            on_key_with(key, options, move |_| {
                if let Some(player) = self.player.get_untracked() {
                    run(player);
                }
            });
        };
        let held = KeyOptions {
            repeat: true,
            ..KeyOptions::default()
        };
        effect(move || {
            if playing.get() {
                // Also after a click on a button, which has the focus then.
                let space = KeyOptions {
                    over_focused: OverFocused::Pointer,
                    ..KeyOptions::default()
                };
                play("space", space, |player| player.toggle());
                play("q", held, |player| player.step_track(-1));
                play("e", held, |player| player.step_track(1));
                play("a", held, |player| player.skip(false));
                play("d", held, |player| player.skip(true));
            }
        });

        // Sliders and lists of choices use the arrows themselves, but a shortcut comes first.
        let in_options = signal(false);
        self.options_area.on_focus_in(move || in_options.set(true));
        self.options_area
            .on_focus_out(move || in_options.set(false));
        let on_slider = move || matches!(self.player.get(), Some(player) if player.uses_arrows());
        effect(move || {
            if playing.get() && !in_options.get() && !on_slider() {
                play("left", held, |player| player.skip(false));
                play("right", held, |player| player.skip(true));
            }
        });
    }
}
