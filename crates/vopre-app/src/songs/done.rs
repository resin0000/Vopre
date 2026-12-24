//! The finished job: facts, the song's folder, the player and the summary.

use std::path::PathBuf;

use nsh_base::{TextViewPart, TextViewParts, text_view, theme};
use nsh_core::prelude::*;
use vopre_core::job::Run;
use vopre_core::units;
use vopre_protocol::{JobMode, JobResult};

use super::{FormReader, Songs};
use crate::i18n;
use crate::services::open;
use crate::t;
use crate::ui::{
    Icon, Tone, button, card, card_title, col, heading, icon, label, muted, rem, row,
    success_color, tag,
};

impl Songs {
    /// `titled`: with the song's name on top.
    pub fn done(self, form: FormReader, titled: bool) -> View {
        let finished = self.job.model.with(|model| match model.run() {
            Run::Done { result, elapsed } => Some((JobResult::clone(result), *elapsed)),
            _ => None,
        });
        let Some((result, elapsed)) = finished else {
            return view();
        };
        let has_facts = result.mode == JobMode::Separate && !result.bpm.is_empty();
        let dir = result.song_dir.clone();
        let quiet = |content: Text| content.text_color(|| theme().muted_foreground);
        view()
            .gap_5()
            .child(
                col()
                    .gap_1()
                    .child(
                        row()
                            .child(icon(Icon::CircleCheck, 1.0).text_color(success_color))
                            .child(quiet(label(|| t!("job.done.title"))))
                            .child(quiet(label(move || {
                                t!("job.done.took", time = units::elapsed(elapsed))
                            })))
                            .children(
                                result
                                    .reused_stems
                                    .then(|| tag(Tone::Neutral, || t!("job.done.reused"))),
                            ),
                    )
                    .children(titled.then(|| heading(result.song.clone()))),
            )
            .children(has_facts.then(|| {
                col().gap_3().child(facts(&result)).child(self.tempo_redo(
                    &result.song,
                    &result.song_dir,
                    &result.bpm,
                    form,
                ))
            }))
            .child(self.song_actions(dir, true))
            .child(self.player_card())
            .child(
                col()
                    .child(card_title(|| t!("job.done.summary")))
                    .child(card().p_4().child(summary(result))),
            )
    }

    /// Open the song's folder `dir`, and delete the song where the engine would do that.
    pub(super) fn song_actions(self, dir: PathBuf, can_delete: bool) -> View {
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
                button(|| t!("job.delete.button"))
                    .danger_outline()
                    .icon(Icon::Trash)
                    .loading(move || self.job.read_run(|model| model.is_deleting()))
                    .on_press(move || self.confirm_delete_song())
            }))
    }

    /// The player of the song in view, if it has one.
    pub(super) fn player_card(self) -> impl IntoElement {
        dynamic(move || self.player.get().map(|player| player.view()))
    }
}

/// A fact about the song, under its name.
pub(super) fn fact(name: fn() -> String, value: Text) -> View {
    col()
        .gap(px(2.0))
        .min_w(rem(7.0))
        .child(muted(name))
        .child(value.text_lg().font_weight(FontWeight::SEMIBOLD))
}

fn facts(result: &JobResult) -> View {
    let (key, voices) = (result.key.clone(), result.backing_voices);
    row()
        .items_start()
        .gap_8()
        .flex_wrap()
        .child(fact(|| t!("job.done.bpm"), text(result.bpm.clone())))
        // The engine sends these in every language.
        .child(fact(
            || t!("job.done.key"),
            text(move || key.get(i18n::language()).to_owned()),
        ))
        .child(fact(
            || t!("job.done.harmony"),
            text(move || match voices {
                0 => t!("job.done.no_harmony"),
                n => n.to_string(),
            }),
        ))
        .child(fact(
            || t!("job.done.lead_in"),
            text(format!("{:.2} s", result.pad_sec)),
        ))
}

fn summary(result: JobResult) -> impl IntoElement {
    provide_context(
        TextViewParts::new()
            .part(TextViewPart::Heading1, |s| s.text_base())
            .part(TextViewPart::Heading2, |s| s.text_base())
            .part(TextViewPart::Heading3, |s| s.text_base()),
    );
    text_view()
        .markdown(move || {
            let text = result.summary_md.get(i18n::language());
            Some(SharedString::from(text.to_owned()))
        })
        .selectable(true)
        .text_sm()
}
