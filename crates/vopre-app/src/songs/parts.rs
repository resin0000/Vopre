//! The parts of the page of a song.

use nsh_base::{TextViewPart, TextViewParts, text_view};
use nsh_core::prelude::*;
use vopre_protocol::Localized;

use super::Songs;
use crate::i18n;
use crate::t;
use crate::ui::{
    Icon, body_text, card, card_fill, card_line, card_radius, divider, expander, icon, muted, rem,
    row, secondary_color, spinner,
};

/// What a song's page tells about it, as far as it is known.
pub(super) struct Facts {
    pub bpm: String,
    pub key: Option<Localized>,
    pub voices: Option<u32>,
    pub lead_in_sec: Option<f64>,
}

impl Songs {
    /// The player, if the page has something to play.
    pub(super) fn player_card(self) -> impl IntoElement {
        dynamic(move || self.player.get().map(|player| player.view()))
    }

    /// The summary of the last job of this session on the open song, if there was one.
    pub(super) fn summary(self) -> impl IntoElement {
        dynamic(move || {
            let summary = self.job.read_run(|model| {
                let song = model.open_song()?;
                model.summary(song).cloned()
            })?;
            let opened = move || {
                view()
                    .child(divider().mx(rem(1.0)))
                    .child(view().p(rem(1.0)).child(summary_text(summary.clone())))
            };
            let card = view()
                .rounded(card_radius())
                .border_1()
                .border_color(card_line)
                .bg(card_fill)
                .child(expander(|| t!("job.done.summary"), self.show_summary, 1.0))
                .child(when(self.show_summary, opened));
            Some(card)
        })
    }
}

/// A tile with a fact about the song.
fn fact(name: fn() -> String, value: Text) -> View {
    view()
        .flex_1()
        .min_w(rem(12.0))
        .gap(rem(0.125))
        .px(rem(1.0))
        .py(rem(0.75))
        .rounded(card_radius())
        .border_1()
        .border_color(card_line)
        .bg(card_fill)
        .child(muted(name))
        .child(value.text_xl().font_weight(FontWeight::SEMIBOLD))
}

/// `None` when nothing is known.
pub(super) fn facts(known: Facts) -> Option<View> {
    let Facts {
        bpm,
        key,
        voices,
        lead_in_sec,
    } = known;
    let all: Vec<View> = [
        (!bpm.is_empty()).then(|| fact(|| t!("create.tempo.title"), text(format!("{bpm} BPM")))),
        // The engine sends these in every language.
        key.map(|key| {
            let key = text(move || key.get(i18n::language()).to_owned());
            fact(|| t!("job.done.key"), key)
        }),
        voices.map(|voices| {
            let voices = text(move || match voices {
                0 => t!("job.done.no_harmony"),
                n => n.to_string(),
            });
            fact(|| t!("job.done.harmony"), voices)
        }),
        lead_in_sec.map(|sec| fact(|| t!("job.done.lead_in"), text(format!("{sec:.2} s")))),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!all.is_empty()).then(|| {
        row()
            .items_stretch()
            .gap(rem(0.75))
            .flex_wrap()
            .children(all)
    })
}

/// In place of the player.
pub(super) fn no_audio() -> View {
    card()
        .items_center()
        .py(rem(2.0))
        .child(icon(Icon::Headphones, 1.5).text_color(secondary_color))
        .child(body_text(|| t!("job.saved.no_audio")).text_center())
}

/// In place of what isn't there yet.
pub(super) fn waiting(what: fn() -> String) -> View {
    view()
        .items_center()
        .gap(rem(0.75))
        .py(rem(4.0))
        .child(spinner(1.5).text_color(secondary_color))
        .child(body_text(what).text_center())
}

fn summary_text(summary: Localized) -> impl IntoElement {
    provide_context(
        TextViewParts::new()
            .part(TextViewPart::Heading1, |s| s.text_base())
            .part(TextViewPart::Heading2, |s| s.text_base())
            .part(TextViewPart::Heading3, |s| s.text_base()),
    );
    text_view()
        .markdown(move || {
            let text = summary.get(i18n::language());
            Some(SharedString::from(text.to_owned()))
        })
        .selectable(true)
        .text_sm()
}
