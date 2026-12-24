//! The form of both Create pages, in one column: the source, the panels of the page's mode, what is
//! written, and the models. Start is in the bottom bar.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_protocol::JobMode;

use super::Create;
use crate::ui::{BAR_ROOM, col, rem, scroll_from};

impl Create {
    /// `width` rems wide at most; `scrolled` is where the form was.
    pub fn create_form(self, mode: JobMode, width: f32, scrolled: Stored<Points>) -> View {
        let page = StartPage::Create(mode);
        let form = col()
            .gap(rem(1.0))
            .child(self.source_panel(mode))
            .child(self.separation(mode))
            .children(self.mode_cards(page))
            // Project files also work without MIDI (just the three stems), so the box stays.
            .children((mode == JobMode::Separate).then(|| self.export_box()))
            .child(self.output_box())
            .child(self.job_models(page));
        self.scrolling(form, width, scrolled)
    }

    /// `form` in the middle of the page, with the dialogs it opens.
    pub(super) fn scrolling(self, form: View, width: f32, scrolled: Stored<Points>) -> View {
        let form = form.w_full().max_w(rem(width));
        let page = view()
            .w_full()
            .items_center()
            .px(rem(1.5))
            .pb(rem(BAR_ROOM));
        view()
            .flex_1()
            .min_h_0()
            .child(
                scroll_from(scrolled)
                    .element_ref(&self.form)
                    .flex_1()
                    .min_h_0()
                    .child(page.child(form)),
            )
            .child(self.picker_dialog())
            .child(self.preset_name_dialog())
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
}
