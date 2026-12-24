//! The result of a job on the Create pages, and the parts it shares with the page of a song.

use std::path::PathBuf;

use nsh_base::{TextViewPart, TextViewParts, text_view, theme};
use nsh_core::prelude::*;
use vopre_core::job::{JobModel, Run};
use vopre_core::units;
use vopre_protocol::{JobMode, JobResult, Localized, SongsDeleteParams};

use super::Songs;
use crate::i18n;
use crate::services::open;
use crate::t;
use crate::ui::{
    Icon, Tone, button, card, card_title, col, heading, icon, label, muted, rem, row,
    success_color, tag,
};

/// Finds the song that a delete button is for.
pub(super) type ToDelete = fn(&JobModel) -> Option<SongsDeleteParams>;

/// What a song's page tells about it, as far as it is known.
pub(super) struct Facts {
    pub bpm: String,
    pub key: Option<Localized>,
    pub voices: Option<u32>,
    pub lead_in_sec: Option<f64>,
}

impl Songs {
    pub fn done(self) -> View {
        let result = self.job.model.with(|model| match model.run() {
            Run::Done { result, .. } => Some(JobResult::clone(result)),
            _ => None,
        });
        let Some(result) = result else {
            return view();
        };
        let known = (result.mode == JobMode::Separate && !result.bpm.is_empty()).then(|| Facts {
            bpm: result.bpm.clone(),
            key: Some(result.key.clone()),
            voices: Some(result.backing_voices),
            lead_in_sec: Some(result.pad_sec),
        });
        view()
            .gap_5()
            .child(
                col()
                    .gap_1()
                    .children(self.done_line())
                    .child(heading(result.song.clone())),
            )
            .children(known.and_then(facts))
            .child(
                row().child(
                    button(|| t!("songs.open_result"))
                        .icon(Icon::Music)
                        .on_press(move || self.open_result()),
                ),
            )
            .child(self.song_actions(result.song_dir, Some(JobModel::song_to_delete), true))
            .child(self.player_card())
            .child(summary_card(result.summary_md))
    }

    /// "Done", how long the last job took, and whether it reused the stems.
    pub(super) fn done_line(self) -> Option<View> {
        let (elapsed, reused) = self.job.model.with(|model| match model.run() {
            Run::Done { result, elapsed } => Some((*elapsed, result.reused_stems)),
            _ => None,
        })?;
        let quiet = |content: Text| content.text_color(|| theme().muted_foreground);
        let line = row()
            .child(icon(Icon::CircleCheck, 1.0).text_color(success_color))
            .child(quiet(label(|| t!("job.done.title"))))
            .child(quiet(label(move || {
                t!("job.done.took", time = units::elapsed(elapsed))
            })))
            .children(reused.then(|| tag(Tone::Neutral, || t!("job.done.reused"))));
        Some(line)
    }

    /// Open the song's folder `dir`, and delete the song where the engine would do that.
    /// `cached`: the cache goes with it.
    pub(super) fn song_actions(
        self,
        dir: PathBuf,
        to_delete: Option<ToDelete>,
        cached: bool,
    ) -> View {
        row()
            .flex_wrap()
            .justify_between()
            .child(
                button(|| t!("job.done.open_folder"))
                    .primary()
                    .icon(Icon::FolderOpen)
                    .on_press(move || open::path(&dir)),
            )
            .children(to_delete.map(|to_delete| {
                // While a job, a deletion or a cleanup is at work no song can be deleted.
                let off = computed(move || {
                    self.job
                        .read_run(|m| m.work_blocker(false).is_some() || to_delete(m).is_none())
                });
                button(|| t!("job.delete.button"))
                    .danger_outline()
                    .icon(Icon::Trash)
                    .disabled(off)
                    .on_press(move || self.confirm_delete_song(to_delete, cached))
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
