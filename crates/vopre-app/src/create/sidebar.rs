//! The form, on the left of both Create pages: the source, the panels of the page's mode, the
//! models, and Start.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::SourceKind;
use vopre_protocol::JobMode;

use super::Create;
use crate::job::texts;
use crate::t;
use crate::ui::{Icon, button, col, divider_color, icon, kbd, muted, rem, row, scale, scroll_from};

/// Below this height (at 100% UI scale) the options over the Start button scroll with the form,
/// which would have no room left.
const LOW: f32 = 560.0;

impl Create {
    /// `song_list` makes the choice of a processed song; `scrolled` is where the form was.
    pub(crate) fn sidebar(
        self,
        song_list: impl Fn() -> View + 'static,
        scrolled: Stored<Points>,
    ) -> View {
        let mmo = computed(move || self.job.mode() == JobMode::Mmo);
        let from_song = computed(move || self.source_is_song());
        let low = computed(|| nsh_core::element::window().height.0 / scale() < LOW);
        view()
            .element_ref(&self.options_area)
            .w(rem(27.5))
            // Leaves the player some room at a large UI scale in a small window.
            .max_w(relative(0.6))
            .flex_none()
            .min_h_0()
            .border_r_1()
            .border_color(divider_color)
            .child(
                scroll_from(scrolled).flex_1().min_h_0().child(
                    view()
                        // The page's margin, then that to the other column.
                        .pl(rem(1.5))
                        .pr(rem(1.0))
                        .pb(rem(1.0))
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
                        }))
                        .child(when(low, move || self.output_options(mmo, from_song))),
                ),
            )
            .child(self.start_area(mmo, from_song, low))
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

    fn output_options(self, mmo: Memo<bool>, from_song: Memo<bool>) -> View {
        col()
            // Project files also work without MIDI (just the three stems), so the box stays.
            .child(when(move || !mmo.get(), move || self.export_box()))
            .child(when(move || !from_song.get(), move || self.output_box()))
            .child(self.job_models())
    }

    fn start_area(self, mmo: Memo<bool>, from_song: Memo<bool>, low: Memo<bool>) -> View {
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
            .pl(rem(1.5))
            .pr(rem(1.0))
            .py(rem(1.0))
            .border_t_1()
            .border_color(|| theme().border)
            .child(when(
                move || !low.get(),
                move || self.output_options(mmo, from_song),
            ))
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
