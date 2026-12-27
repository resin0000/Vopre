//! The parts of the page of a song.

use nsh_base::{TextViewPart, TextViewParts, text_view};
use nsh_core::prelude::*;
use vopre_protocol::Localized;

use super::Songs;
use crate::i18n;
use crate::t;
use crate::ui::{
    Icon, body_text, card, card_fill, card_line, card_radius, divider, expander, icon, muted, rem,
    row, secondary_color, spinner, tertiary_color, tooltip,
};

/// What a song's page tells about it. What isn't known is empty or `None`.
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

/// A tile with a fact about the song. Without a `value` it has a dash, and `found` says on hover
/// what makes it known.
fn fact(name: fn() -> String, value: Option<Text>, found: fn() -> String) -> View {
    let known = value.is_some();
    let value = value.unwrap_or_else(|| {
        text("–")
            .text_color(tertiary_color)
            .label(move || format!("{}. {}", t!("songs.unknown.value"), found()))
    });
    let tile = view()
        .flex_1()
        .min_w(rem(TILE))
        .gap(rem(0.125))
        .px(rem(1.0))
        .py(rem(0.75))
        .rounded(card_radius())
        .border_1()
        .border_color(card_line)
        .bg(card_fill)
        .child(muted(name))
        .child(value.text_xl().font_weight(FontWeight::SEMIBOLD));
    if known {
        tile
    } else {
        tile.tooltip(tooltip(found))
    }
}

/// The least width of a tile and the room between two, in rems.
const TILE: f32 = 12.0;
const TILE_GAP: f32 = 0.75;

/// Always four tiles: side by side, or two by two where that is too narrow.
pub(super) fn facts(known: Facts) -> View {
    let Facts {
        bpm,
        key,
        voices,
        lead_in_sec,
    } = known;
    let bpm = (!bpm.is_empty()).then(|| text(format!("{bpm} BPM")));
    // The engine sends these in every language.
    let key = key.map(|key| text(move || key.get(i18n::language()).to_owned()));
    let voices = voices.map(|voices| {
        text(move || match voices {
            0 => t!("job.done.no_harmony"),
            n => n.to_string(),
        })
    });
    let lead_in = lead_in_sec.map(|sec| text(format!("{sec:.2} s")));
    let with_midi = || t!("songs.unknown.with_midi");
    let pair = |tiles: [View; 2]| {
        row()
            .flex_grow(1.0)
            .flex_shrink(1.0)
            .basis(rem(2.0 * TILE + TILE_GAP))
            .items_stretch()
            .gap(rem(TILE_GAP))
            .flex_wrap()
            .children(tiles)
    };
    row()
        .items_stretch()
        .gap(rem(TILE_GAP))
        .flex_wrap()
        .child(pair([
            fact(|| t!("create.tempo.title"), bpm, with_midi),
            fact(|| t!("job.done.key"), key, with_midi),
        ]))
        .child(pair([
            fact(
                || t!("job.done.harmony"),
                voices,
                || t!("songs.unknown.with_backing_midi"),
            ),
            fact(
                || t!("job.done.lead_in"),
                lead_in,
                || t!("songs.unknown.with_stems"),
            ),
        ]))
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
