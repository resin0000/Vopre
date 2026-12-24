//! "Lyrics" in the extras, with a part that opens for the language, romanization and the pasted
//! lyrics. Works without MIDI too (then the lyrics are only saved as text).

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_protocol::LyricLanguage;

use super::Create;
use super::parts::{SUB, SUB_SUB, below, more_rows, words};
use crate::t;
use crate::ui::{
    Choice, custom_row, expander, label, option_row, rem, secondary, segments, switch, text_area,
};

/// The box grows with the lyrics between these.
const LINES: (f32, f32) = (4.0, 8.0);

impl Create {
    pub(super) fn lyric_rows(self, page: StartPage) -> View {
        let on = computed(move || self.job.option(|o| o.lyric_enabled));
        let caption = move || {
            if on.get() && self.lyrics_are_only_text() {
                t!("job.lyric.text_only")
            } else {
                t!("create.lyrics.caption")
            }
        };
        let master = custom_row(
            words(label(|| t!("create.lyrics.title")), secondary(caption)),
            switch(on, "", false, move |on| {
                if on {
                    self.show_lyrics.set(true);
                }
                self.job.update_options(|o| o.lyric_enabled = on);
            })
            .accessibility_label(|| Some(t!("create.lyrics.title").into())),
        );
        view().child(master).child(when(on, move || {
            below(expander(
                || t!("create.lyrics.details"),
                self.show_lyrics,
                SUB,
            ))
            .child(more_rows(self.show_lyrics, move || {
                vec![
                    self.language_row(),
                    self.romanization_row(),
                    self.lyric_text(page),
                ]
            }))
        }))
    }

    /// There are no notes to align them to, nor are they recognized. Tracked.
    fn lyrics_are_only_text(self) -> bool {
        !self.job.option(|o| o.effective_main_midi())
    }

    fn language_row(self) -> View {
        option_row(
            || t!("create.lyrics.language"),
            None,
            segments(
                || t!("create.lyrics.language"),
                move || self.job.option(|o| o.lyric_language),
                LyricLanguage::ALL.map(|language| {
                    Choice::new(language, move || match language {
                        LyricLanguage::Ja => t!("job.lyric.ja"),
                        LyricLanguage::Zh => t!("job.lyric.zh"),
                    })
                }),
                false,
                move |language| self.job.update_options(|o| o.lyric_language = language),
            ),
        )
        .pl(rem(SUB_SUB))
    }

    fn romanization_row(self) -> View {
        option_row(
            || t!("job.lyric.romanization"),
            None,
            switch(
                move || self.job.option(|o| o.lyric_romanization),
                "",
                false,
                move |on| self.job.update_options(|o| o.lyric_romanization = on),
            )
            .accessibility_label(|| Some(t!("job.lyric.romanization").into())),
        )
        .pl(rem(SUB_SUB))
    }

    fn lyric_text(self, page: StartPage) -> View {
        let lyrics = computed(move || self.lyrics(page));
        let lines = move || {
            let lines = lyrics.with(|text| text.split('\n').count());
            (lines as f32).clamp(LINES.0, LINES.1)
        };
        view().pl(rem(SUB_SUB)).pr(rem(1.0)).py(rem(0.75)).child(
            text_area(
                || t!("create.lyrics.title"),
                LINES.0,
                lyrics,
                move |text| self.set_lyrics(page, text),
            )
            .h(move || rem(lines() * 1.25 + 1.0)())
            .placeholder(move || {
                if self.lyrics_are_only_text() {
                    t!("job.lyric.placeholder_text_only")
                } else {
                    t!("job.lyric.placeholder")
                }
            }),
        )
    }
}
