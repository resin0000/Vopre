//! The old layout, until the new shell replaces it and this file goes: the form on the left, the
//! run or a song processed earlier on the right. It puts `job`, `create` and `songs` together,
//! which don't know each other.

use std::rc::Rc;
use std::time::Duration;

use nsh_base::theme;
use nsh_core::element::{KeyOptions, on_key_with};
use nsh_core::keymap::{OverFocused, When};
use nsh_core::prelude::*;
use vopre_core::job::Saved;
use vopre_protocol::JobMode;

use crate::create::{Create, CreateProps};
use crate::job::{JobEvent, JobHandle, JobProps, Phase};
use crate::services::work;
use crate::songs::{FormReader, Songs, SongsEvent};
use crate::t;
use crate::ui::{
    Icon, Tone, body_text, card, confirming, icon, muted, rem, row, select_open, small_title, tag,
};
use crate::window::work_area_color;

/// Lives as long as the engine; its view comes and goes with the tabs.
#[derive(Clone, Copy)]
pub struct TwoColumns(Stored<Columns>);

/// Apart from [`TwoColumns`] because it is large to pass around.
#[derive(Clone, Copy)]
struct Columns {
    job: JobHandle,
    create: Create,
    songs: Songs,
    root: ElementRef,
}

impl TwoColumns {
    pub fn new(
        props: JobProps,
        on_job: impl Fn(JobEvent) + 'static,
        on_songs: impl Fn(SongsEvent) + 'static,
    ) -> Self {
        let root = element_ref();
        let job = JobHandle::new(props, on_job);
        let songs = Songs::new(job, root, on_songs);
        let props = CreateProps {
            job,
            root,
            picked_song: songs.picked(),
        };
        let create = Create::new(props, move |kind| songs.set_source_kind(kind));
        Self(stored(Columns {
            job,
            create,
            songs,
            root,
        }))
    }

    pub fn job(self) -> JobHandle {
        self.0.get().job
    }

    pub fn songs(self) -> Songs {
        self.0.get().songs
    }

    /// The columns show again after the model library was closed over them: take the keyboard
    /// focus back so the player's keys work.
    pub fn focus(self) {
        self.0.get().focus();
    }

    pub fn view(self) -> AnyElement {
        self.0.get().view()
    }
}

impl Columns {
    fn focus(self) {
        // Later: the view may only be made in this update.
        work::after(self.job.scope, Duration::ZERO, move || self.root.focus());
    }

    fn view(self) -> AnyElement {
        self.bind_keys();
        self.focus();
        let song_list = move || {
            self.songs
                .song_choice(move || self.create.clear_source_error())
        };
        let root = view()
            .element_ref(&self.root)
            .focusable(true)
            .flex_1()
            .min_h_0()
            .flex_row()
            .child(self.create.sidebar(song_list))
            .child(self.right_side())
            .child(self.create.picker_dialog())
            .child(self.create.preset_name_dialog());
        self.create.accept_files(root).into_element()
    }

    /// The screen's shortcuts, which live as long as the view that calls this. nsh fires a
    /// window's shortcuts under an open dialog or drop-down too, so they are only bound while none
    /// is open.
    fn bind_keys(self) {
        // A closed question gives the focus back to the delete button, which Space would press
        // again: take it from there.
        let asked = stored(false);
        effect(move || {
            if confirming() {
                asked.replace(true);
            }
        });
        self.root.on_focus_in(move || {
            if !untracked(confirming) && asked.replace(false) {
                self.focus();
            }
        });
        let free = computed(move || !self.create.has_dialog() && !confirming() && !select_open());
        // Also from a text box, as in the lyrics, and with a button focused.
        let anywhere = KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        };
        effect(move || {
            if free.get() {
                on_key_with("ctrl+enter", anywhere, move |_| self.create.start());
            }
        });
        effect(move || {
            if free.get() && self.job.busy.get() {
                on_key_with("escape", anywhere, move |_| self.job.request_cancel());
            }
        });

        let in_options = signal(false);
        self.create
            .options_area
            .on_focus_in(move || in_options.set(true));
        self.create
            .options_area
            .on_focus_out(move || in_options.set(false));
        self.songs.bind_player_keys(free, in_options);
    }

    fn right_side(self) -> View {
        // A memo, so that reading the same song again leaves its page alone.
        let saved = computed(move || self.job.read_run(|model| model.saved_in_view().clone()));
        let form: FormReader = Rc::new(move || self.create.form());
        let content = dynamic(move || match saved.get() {
            Saved::None => match self.job.phase.get() {
                Phase::Idle => self.idle(),
                Phase::Downloading => self.job.downloading(),
                Phase::Running => self.job.running(),
                Phase::Done => self.songs.done(form.clone()),
                Phase::Cancelled => self.job.cancelled(),
                Phase::Failed => self.job.failed(),
            },
            saved => {
                let song = self.songs.saved_song(saved, form.clone());
                song.child(self.create.compute_card())
            }
        });
        view().flex_1().min_w_0().bg(work_area_color()).child(
            scroll().flex_1().min_h_0().child(
                view().w_full().flex_grow(1.0).items_center().child(
                    view()
                        .w_full()
                        .max_w(rem(52.0))
                        .flex_grow(1.0)
                        .p_6()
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
                    .child(when(mmo, flow_mmo).otherwise(move || self.flow_separate()))
                    .child(self.create.compute_card()),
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
