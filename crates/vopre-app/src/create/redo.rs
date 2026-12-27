//! The form of the Redo pages: what can be made again from the stems of the open song. No source,
//! no separation and no output folder.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_protocol::JobMode;

use super::Create;
use crate::t;
use crate::ui::{col, group, rem};

impl Create {
    /// `width` rems wide at most; `scrolled` is where it was.
    pub fn redo_form(self, mode: JobMode, width: f32, scrolled: Stored<Points>) -> View {
        let page = StartPage::Redo(mode);
        let form = col().gap(rem(1.5));
        let form = match mode {
            JobMode::Separate => form
                .child(group(
                    || t!("create.extras"),
                    [
                        self.tempo_row(page),
                        self.midi_rows(page),
                        self.lyric_rows(page),
                    ],
                ))
                .child(self.job_models(page))
                .child(self.files_group(false)),
            JobMode::Mmo => form
                .child(group(|| t!("create.mix.title"), [self.level_row()]))
                .child(self.job_models(page))
                .child(group(|| t!("create.file.title"), [self.format_row()])),
        };
        self.scrolling(form, width, scrolled)
    }
}
