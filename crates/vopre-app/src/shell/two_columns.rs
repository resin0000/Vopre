//! The two columns of a Create page as they always were, until the bottom bar and the new form
//! replace them and this file goes: the form on the left, the run or a song processed earlier on
//! the right.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::Saved;
use vopre_protocol::JobMode;

use super::page::Page;
use super::pages::Pages;
use crate::t;
use crate::ui::{
    Icon, Tone, body_text, card, icon, muted, rem, row, scroll_from, small_title, tag,
};

impl Pages {
    /// Both pages show the job, whichever of them started it.
    pub(super) fn two_columns(self, page: Page) -> AnyElement {
        let [form, side] = self.scrolled[usize::from(page == Page::Mmo)];
        let song_list = move || {
            self.songs
                .song_choice(move || self.create.clear_source_error())
        };
        view()
            .flex_1()
            .min_h_0()
            .flex_row()
            .child(self.create.sidebar(song_list, form))
            .child(self.right_side(side))
            .child(self.create.picker_dialog())
            .child(self.create.preset_name_dialog())
            .into_element()
    }

    fn right_side(self, scrolled: Stored<Points>) -> View {
        let saved = self.saved();
        let form = self.form_reader();
        let content = dynamic(move || match saved.get() {
            Saved::None => self
                .run(self.job.phase.get(), &form, true)
                .unwrap_or_else(|| self.idle()),
            saved => self.songs.saved_song(saved, form.clone(), true),
        });
        view().flex_1().min_w_0().child(
            scroll_from(scrolled).flex_1().min_h_0().child(
                view().w_full().flex_grow(1.0).items_center().child(
                    view()
                        .w_full()
                        .max_w(rem(52.0))
                        .flex_grow(1.0)
                        .px(rem(1.5))
                        .pb(rem(1.5))
                        .child(content),
                ),
            ),
        )
    }

    fn idle(self) -> View {
        let mmo = computed(move || self.job.mode() == JobMode::Mmo);
        view()
            .flex_grow(1.0)
            .items_center()
            .justify_center()
            .gap_3()
            .child(icon(Icon::Inbox, 2.5).text_color(|| theme().muted_foreground))
            .child(
                text(move || {
                    if mmo.get() {
                        t!("job.mmo.idle_title")
                    } else {
                        t!("job.idle.title")
                    }
                })
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_center(),
            )
            .child(
                body_text(move || {
                    if mmo.get() {
                        t!("job.mmo.idle_body")
                    } else {
                        t!("job.idle.body")
                    }
                })
                .text_center(),
            )
            .child(
                view()
                    .w_full()
                    .max_w(rem(28.0))
                    .pt_2()
                    .gap_3()
                    .child(when(mmo, flow_mmo).otherwise(move || self.flow_separate())),
            )
    }

    fn flow_separate(self) -> View {
        let main = computed(move || self.job.option(|o| o.effective_main_midi()));
        let backing = computed(move || self.job.option(|o| o.effective_backing_midi()));
        let used = |on: Memo<bool>| {
            move || {
                if on.get() {
                    t!("job.flow.active")
                } else {
                    t!("job.flow.skip")
                }
            }
        };
        flow(move || match (main.get(), backing.get()) {
            (true, true) => t!("job.flow.tag_both"),
            (true, false) => t!("job.flow.tag_main"),
            (false, true) => t!("job.flow.tag_back"),
            (false, false) => t!("job.flow.tag_stems"),
        })
        .child(flow_row(
            || t!("job.flow.sep_1"),
            || t!("job.flow.required"),
            true,
        ))
        .child(flow_row(|| t!("job.flow.sep_2"), used(main), main))
        .child(flow_row(|| t!("job.flow.sep_3"), used(backing), backing))
        .child(flow_row(
            || t!("job.flow.sep_4"),
            || t!("job.flow.output"),
            true,
        ))
    }
}

/// What a job will do, step by step.
fn flow(summary: impl Fn() -> String + 'static) -> View {
    card().gap(px(0.0)).child(
        row()
            .pb_2()
            .flex_wrap()
            .justify_between()
            .child(small_title(|| t!("job.flow.title")))
            .child(muted(summary)),
    )
}

fn flow_row(
    step: fn() -> String,
    state: impl Fn() -> String + 'static,
    on: impl IntoReactive<bool>,
) -> View {
    let on = on.into_reactive();
    row()
        .py(px(6.0))
        .border_t_1()
        .border_color(|| theme().border)
        .child(text(step).text_xs().flex_1().text_color(move || {
            if on.get() {
                theme().foreground
            } else {
                theme().muted_foreground
            }
        }))
        .child(tag(Tone::Neutral, state))
}

fn flow_mmo() -> View {
    flow(|| t!("job.flow.mmo_tag"))
        .child(flow_row(
            || t!("job.flow.mmo_1"),
            || t!("job.flow.active"),
            true,
        ))
        .child(flow_row(
            || t!("job.flow.mmo_2"),
            || t!("job.flow.active"),
            true,
        ))
        .child(flow_row(
            || t!("job.flow.mmo_3"),
            || t!("job.flow.skip"),
            false,
        ))
        .child(flow_row(
            || t!("job.flow.mmo_4"),
            || t!("job.flow.only_file"),
            true,
        ))
}
