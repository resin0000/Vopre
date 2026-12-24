//! The form, on the left of both Create pages: the source, the panels of the page's mode, the
//! models, and Start.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::{StartBlocker, StartPage};
use vopre_protocol::JobMode;

use super::Create;
use crate::job::texts;
use crate::t;
use crate::ui::{Icon, button, col, divider_color, icon, kbd, muted, rem, row, scale, scroll_from};

/// Below this height (at 100% UI scale) the options over the Start button scroll with the form,
/// which would have no room left.
const LOW: f32 = 560.0;

impl Create {
    /// `scrolled` is where the form was.
    pub(crate) fn sidebar(self, mode: JobMode, scrolled: Stored<Points>) -> View {
        let page = StartPage::Create(mode);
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
                        .child(self.source_panel(mode))
                        .child(self.separation(mode))
                        .children(self.mode_cards(page))
                        .child(when(low, move || self.output_options(mode))),
                ),
            )
            .child(self.start_area(mode, low))
    }

    /// What only the kind of job of `page` has: the tempo, MIDI and lyrics, or the mix.
    pub(super) fn mode_cards(self, page: StartPage) -> Vec<View> {
        match page {
            StartPage::Create(JobMode::Separate) | StartPage::Redo(JobMode::Separate) => {
                vec![self.bpm_card(page), self.midi_card(), self.lyric_card(page)]
            }
            StartPage::Create(JobMode::Mmo) | StartPage::Redo(JobMode::Mmo) => {
                vec![self.mmo_panel()]
            }
        }
    }

    fn output_options(self, mode: JobMode) -> View {
        col()
            // Project files also work without MIDI (just the three stems), so the box stays.
            .children((mode == JobMode::Separate).then(|| self.export_box()))
            .child(self.output_box())
            .child(self.job_models(StartPage::Create(mode)))
    }

    fn start_area(self, mode: JobMode, low: Memo<bool>) -> View {
        let name = move || match mode {
            JobMode::Separate => t!("job.start"),
            JobMode::Mmo => t!("job.mmo.start"),
        };
        view()
            .flex_none()
            .pl(rem(1.5))
            .pr(rem(1.0))
            .py(rem(1.0))
            .border_t_1()
            .border_color(|| theme().border)
            .child(
                col()
                    .child(when(move || !low.get(), move || self.output_options(mode)))
                    .child(
                        self.start_button(StartPage::Create(mode), name, move || self.start(mode)),
                    ),
            )
    }

    /// Start, under what keeps it off.
    pub(super) fn start_button(
        self,
        page: StartPage,
        name: impl Fn() -> String + 'static,
        start: impl Fn() + 'static,
    ) -> View {
        // The Create pages show the job at work beside the button.
        let beside = matches!(page, StartPage::Create(_));
        let blocker = computed(move || {
            let blocker = self.start_blocker(page);
            blocker.filter(|blocker| !(beside && *blocker == StartBlocker::JobRunning))
        });
        let blocked = computed(move || blocker.with(Option::is_some));
        col()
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
                    button(name)
                        .primary()
                        .grow()
                        .icon(Icon::Play)
                        .loading(self.job.busy)
                        .disabled(blocked)
                        .on_press(start),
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
