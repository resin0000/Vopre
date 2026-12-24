//! The form of the Redo pages: what can be made again from the stems of the open song. No source,
//! no separation and no output folder.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_protocol::JobMode;

use super::Create;
use super::parts::more_rows;
use crate::t;
use crate::ui::{col, group, rem};

impl Create {
    /// `width` rems wide at most; `scrolled` is where it was.
    pub fn redo_form(self, mode: JobMode, width: f32, scrolled: Stored<Points>) -> View {
        let page = StartPage::Redo(mode);
        let form = col().gap(rem(1.5));
        let form = match mode {
            JobMode::Separate => {
                // By hand, some models still run: those that make the MIDI. The choice of a quality is
                // on the Create pages.
                let has_steps =
                    move || self.job.option(|o| o.is_manual()) && self.transcribes(page);
                let midi = view()
                    .child(self.midi_rows())
                    .child(more_rows(has_steps, move || vec![self.models_row(page)]));
                form.child(group(
                    || t!("create.extras"),
                    [self.tempo_row(page), midi, self.lyric_rows(page)],
                ))
                .child(self.files_group(false))
            }
            JobMode::Mmo => form
                .child(group(|| t!("create.mix.title"), [self.level_row()]))
                .child(group(|| t!("create.file.title"), [self.format_row()])),
        };
        self.scrolling(form, width, scrolled)
    }
}
