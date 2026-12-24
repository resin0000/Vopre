//! The player's shortcuts.

use nsh_core::element::{KeyOptions, on_key_with};
use nsh_core::keymap::OverFocused;
use nsh_core::prelude::*;

use super::Songs;
use crate::player::Player;

impl Songs {
    /// They live as long as the view that calls this, and only work while `free`; the arrows not
    /// while `in_options`.
    pub fn bind_player_keys(self, free: Memo<bool>, in_options: Signal<bool>) {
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
        let on_slider = move || matches!(self.player.get(), Some(player) if player.uses_arrows());
        effect(move || {
            if playing.get() && !in_options.get() && !on_slider() {
                play("left", held, |player| player.skip(false));
                play("right", held, |player| player.skip(true));
            }
        });
    }
}
