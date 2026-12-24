//! The form of both Create pages: groups of options in one column. Start is in the bottom bar.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_protocol::JobMode;

use super::Create;
use crate::t;
use crate::ui::{BAR_ROOM, col, group, rem, scroll_from};

impl Create {
    /// `width` rems wide at most; `scrolled` is where the form was.
    pub fn create_form(self, mode: JobMode, width: f32, scrolled: Stored<Points>) -> View {
        let page = StartPage::Create(mode);
        let form = col().gap(rem(1.5)).child(self.song_group(mode));
        let form = match mode {
            JobMode::Separate => form
                .child(self.separation_group())
                .child(group(
                    || t!("create.extras"),
                    [self.midi_rows(), self.lyric_rows(page)],
                ))
                .child(self.files_group(true)),
            JobMode::Mmo => form
                .child(group(
                    || t!("create.mix.title"),
                    [
                        self.level_row(),
                        self.quality_row(page),
                        self.models_row(page),
                    ],
                ))
                .child(group(
                    || t!("create.file.title"),
                    [self.format_row(), self.save_to_row()],
                )),
        };
        self.scrolling(form, width, scrolled)
    }

    /// `form` in the middle of the page, with the dialogs it opens.
    pub(super) fn scrolling(self, form: View, width: f32, scrolled: Stored<Points>) -> View {
        let form = form.w_full().max_w(rem(width));
        let page = view()
            .w_full()
            .items_center()
            .px(rem(1.5))
            .pt(rem(0.5))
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
}
