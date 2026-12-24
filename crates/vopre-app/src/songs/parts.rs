//! The parts of the page of a song.

use std::path::PathBuf;

use nsh_base::{TextViewPart, TextViewParts, text_view};
use nsh_core::prelude::*;
use vopre_protocol::Localized;

use super::Songs;
use crate::i18n;
use crate::services::open;
use crate::t;
use crate::ui::{Icon, button, card, card_title, col, muted, rem, row};

/// What a song's page tells about it, as far as it is known.
pub(super) struct Facts {
    pub bpm: String,
    pub key: Option<Localized>,
    pub voices: Option<u32>,
    pub lead_in_sec: Option<f64>,
}

impl Songs {
    /// Open the open song's folder `dir`, and delete the song if the engine would do that.
    /// `cached`: the cache goes with it.
    pub(super) fn song_actions(self, dir: PathBuf, can_delete: bool, cached: bool) -> View {
        row()
            .flex_wrap()
            .justify_between()
            .child(
                button(|| t!("job.done.open_folder"))
                    .primary()
                    .icon(Icon::FolderOpen)
                    .on_press(move || open::path(&dir)),
            )
            .children(can_delete.then(|| {
                // While a job, a deletion or a cleanup is at work no song can be deleted.
                let off = computed(move || {
                    self.job.read_run(|model| {
                        model.work_blocker(false).is_some() || model.open_to_delete().is_none()
                    })
                });
                button(|| t!("job.delete.button"))
                    .danger_outline()
                    .icon(Icon::Trash)
                    .disabled(off)
                    .on_press(move || self.confirm_delete_song(cached))
            }))
    }

    /// The player, if the page has something to play.
    pub(super) fn player_card(self) -> impl IntoElement {
        dynamic(move || self.player.get().map(|player| player.view()))
    }
}

/// A fact about the song, under its name.
fn fact(name: fn() -> String, value: Text) -> View {
    col()
        .gap(px(2.0))
        .min_w(rem(7.0))
        .child(muted(name))
        .child(value.text_lg().font_weight(FontWeight::SEMIBOLD))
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
        (!bpm.is_empty()).then(|| fact(|| t!("job.done.bpm"), text(bpm))),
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
    (!all.is_empty()).then(|| row().items_start().gap_8().flex_wrap().children(all))
}

pub(super) fn summary_card(summary: Localized) -> View {
    col()
        .child(card_title(|| t!("job.done.summary")))
        .child(card().p_4().child(summary_text(summary)))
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
