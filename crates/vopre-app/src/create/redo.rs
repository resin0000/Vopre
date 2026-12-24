//! The form of the Redo pages: what can be made again from the stems of the open song. No source,
//! no separation and no output folder.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_protocol::JobMode;

use super::Create;
use crate::ui::{col, rem};

impl Create {
    /// `width` rems wide at most; `scrolled` is where it was.
    pub fn redo_form(self, mode: JobMode, width: f32, scrolled: Stored<Points>) -> View {
        let page = StartPage::Redo(mode);
        // By hand, some models still run. The Create pages have the choice of a quality.
        let has_steps =
            computed(move || self.job.option(|o| o.is_manual()) && self.transcribes(page));
        let form = col()
            .gap(rem(1.0))
            .child(when(has_steps, move || self.manual(page)))
            .children(self.mode_cards(page))
            .children((mode == JobMode::Separate).then(|| self.export_box()))
            .child(self.job_models(page));
        self.scrolling(form, width, scrolled)
    }
}
