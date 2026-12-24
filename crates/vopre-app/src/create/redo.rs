//! The form of the Redo pages: what can be made again from the stems of the open song. No source,
//! no separation and no output folder.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_protocol::JobMode;

use super::Create;
use crate::t;
use crate::ui::{col, rem, scroll_from};

impl Create {
    /// `width` rems wide at most; `scrolled` is where it was. `start` starts the job of
    /// [`Self::redo_params`].
    pub fn redo_form(
        self,
        mode: JobMode,
        width: f32,
        scrolled: Stored<Points>,
        start: impl Fn() + 'static,
    ) -> View {
        let page = StartPage::Redo(mode);
        let name = move || match mode {
            JobMode::Separate => t!("songs.start_redo"),
            JobMode::Mmo => t!("songs.start_mmo"),
        };
        // By hand, some models still run. The Create pages have the choice of a quality.
        let has_steps =
            computed(move || self.job.option(|o| o.is_manual()) && self.transcribes(page));
        let form = col()
            .w_full()
            .max_w(rem(width))
            .gap(rem(1.0))
            .child(when(has_steps, move || self.manual(page)))
            .children(self.mode_cards(page))
            .children((mode == JobMode::Separate).then(|| self.export_box()))
            .child(self.job_models(page))
            .child(self.start_button(page, name, start));
        view()
            .element_ref(&self.options_area)
            .flex_1()
            .min_h_0()
            .child(
                scroll_from(scrolled).flex_1().min_h_0().child(
                    view()
                        .w_full()
                        .items_center()
                        .px(rem(1.5))
                        .pb(rem(1.5))
                        .child(form),
                ),
            )
            .child(self.picker_dialog())
            .child(self.preset_name_dialog())
    }
}
