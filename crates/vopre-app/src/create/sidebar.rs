//! The left side: the source, the panels of the active tab, the models, and Start.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::SourceKind;
use vopre_protocol::JobMode;

use super::Create;
use crate::job::texts;
use crate::t;
use crate::ui::{Icon, button, col, icon, kbd, muted, rem, row};
use crate::window::sidebar_color;

impl Create {
    /// `song_list` makes the choice of a processed song.
    pub(crate) fn sidebar(self, song_list: impl Fn() -> View + 'static) -> View {
        let mmo = computed(move || self.job.mode() == JobMode::Mmo);
        let from_song = computed(move || self.source_is_song());
        view()
            .element_ref(&self.options_area)
            .w(rem(27.0))
            // Leaves the player some room at a large UI scale in a small window.
            .max_w(relative(0.6))
            .flex_none()
            .min_h_0()
            .bg(sidebar_color())
            .border_r_1()
            .border_color(|| theme().sidebar_border.opacity(0.7))
            .child(
                scroll().flex_1().min_h_0().child(
                    view()
                        .p_4()
                        .gap_4()
                        .child(self.source_panel(song_list))
                        // A processed song reuses its stems, so there is nothing to separate.
                        .child(when(move || !from_song.get(), move || self.separation()))
                        .child(when(mmo, move || self.mmo_panel()).otherwise(move || {
                            col()
                                .gap_4()
                                .child(when(
                                    move || from_song.get() && self.redo_has_steps(),
                                    move || self.manual(),
                                ))
                                .child(self.bpm_card())
                                .child(self.midi_card())
                                .child(self.lyric_card())
                        })),
                ),
            )
            .child(self.start_area(mmo, from_song))
    }

    /// The source is a processed song. Tracked.
    fn source_is_song(self) -> bool {
        self.job
            .read(|model| model.source_kind() == SourceKind::Song)
    }

    /// Redoing MIDI still runs the de-reverb and transcription models chosen by hand. Tracked.
    fn redo_has_steps(self) -> bool {
        self.job
            .option(|o| o.is_manual() && o.effective_main_midi())
    }

    fn start_area(self, mmo: Memo<bool>, from_song: Memo<bool>) -> View {
        let blocker = computed(move || {
            if self.job.busy.get() {
                None
            } else {
                self.start_blocker()
            }
        });
        let blocked = computed(move || blocker.with(Option::is_some));
        col()
            .flex_none()
            .p_4()
            .border_t_1()
            .border_color(|| theme().border)
            // Project files also work without MIDI (just the three stems), so the box stays.
            .child(when(move || !mmo.get(), move || self.export_box()))
            .child(when(move || !from_song.get(), move || self.output_box()))
            .child(self.job_models())
            .child(when(blocked, move || {
                row()
                    .gap_1()
                    .child(icon(Icon::Info, 0.875).text_color(|| theme().muted_foreground))
                    .child(
                        muted(move || blocker.get().map(texts::start_blocker).unwrap_or_default())
                            .flex_1(),
                    )
            }))
            .child(
                row().child(
                    button(move || {
                        if mmo.get() {
                            t!("job.mmo.start")
                        } else if from_song.get() {
                            t!("job.start_redo")
                        } else {
                            t!("job.start")
                        }
                    })
                    .primary()
                    .grow()
                    .icon(Icon::Play)
                    .loading(self.job.busy)
                    .disabled(blocked)
                    .on_press(move || self.start()),
                ),
            )
            .child(
                row()
                    .gap_1()
                    .justify_center()
                    .child(kbd("ctrl+enter"))
                    .child(muted(|| t!("job.start_shortcut"))),
            )
    }
}
