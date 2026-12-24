//! The lyrics card: off by default, with a part that opens for the language, romanization and the
//! pasted lyrics. Works without MIDI too (then the lyrics are only saved as text).

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_protocol::LyricLanguage;

use super::Create;
use crate::t;
use crate::ui::{
    Choice, card, checkbox, collapsible, disclosure_button, rem, row, ruled, secondary, segments,
    text_area, with_hint,
};

/// The box grows with the lyrics between these.
const LINES: (f32, f32) = (4.0, 8.0);

impl Create {
    pub(super) fn lyric_card(self, page: StartPage) -> View {
        card()
            .child(
                row()
                    .child(with_hint(
                        checkbox(
                            move || self.job.option(|o| o.lyric_enabled),
                            || t!("job.lyric.enable"),
                            self.job.busy,
                            move |on| {
                                if on {
                                    self.show_lyrics.set(true);
                                }
                                self.job.update_options(|o| o.lyric_enabled = on);
                            },
                        ),
                        || t!("job.lyric.hint"),
                    ))
                    .child(view().flex_1())
                    .child(disclosure_button(self.show_lyrics, || {
                        t!("job.lyric.drawer_tooltip")
                    })),
            )
            .child(collapsible(self.show_lyrics, move || {
                self.lyric_details(page)
            }))
    }

    fn lyric_details(self, page: StartPage) -> View {
        let lyrics = computed(move || self.lyrics(page));
        let text_only = computed(move || {
            self.job
                .option(|o| o.lyric_enabled && !o.effective_main_midi())
        });
        let off = computed(move || self.job.busy.get() || !self.job.option(|o| o.lyric_enabled));
        let lines = move || {
            let lines = lyrics.with(|text| text.split('\n').count());
            (lines as f32).clamp(LINES.0, LINES.1)
        };
        ruled(view().gap_3())
            .child(when(text_only, || secondary(|| t!("job.lyric.text_only"))))
            .child(segments(
                || t!("job.lyric.title"),
                move || self.job.option(|o| o.lyric_language),
                LyricLanguage::ALL.map(|language| {
                    Choice::new(language, move || match language {
                        LyricLanguage::Ja => t!("job.lyric.ja"),
                        LyricLanguage::Zh => t!("job.lyric.zh"),
                    })
                }),
                off,
                move |language| self.job.update_options(|o| o.lyric_language = language),
            ))
            .child(row().child(checkbox(
                move || self.job.option(|o| o.lyric_romanization),
                || t!("job.lyric.romanization"),
                off,
                move |on| self.job.update_options(|o| o.lyric_romanization = on),
            )))
            .child(
                text_area(
                    || t!("job.lyric.title"),
                    LINES.0,
                    lyrics,
                    move |text| self.set_lyrics(page, text),
                )
                .h(move || rem(lines() * 1.25 + 1.0)())
                .placeholder(|| t!("job.lyric.placeholder"))
                .disabled(off),
            )
    }
}
