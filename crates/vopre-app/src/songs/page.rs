//! The Songs page, and opening a song from it on a page of its own.
//!
//! The open song goes through the "processed song" source of the form until it moves to the
//! model's `OpenSong`: opening one changes that source, and leaving puts back what was there.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::{JobModel, SourceKind};
use vopre_protocol::JobMode;

use super::list::List;
use super::{Songs, SongsEvent};
use crate::t;
use crate::ui::{
    Button, Icon, Tone, alert, card_fill, card_line, card_radius, col, control_radius, divider,
    focus_ring, icon, icon_button, label, rem, row, scroll_from, secondary_color, spinner,
    subtle_color,
};

/// What the form had before a song was opened.
#[derive(Clone)]
pub(super) struct Before {
    kind: SourceKind,
    picked: Option<String>,
}

impl Songs {
    // -- one song's page ----------------------------------------------------------------

    /// A song's page is about to show. Not during a job or a deletion: the rows are off then.
    pub fn open(self, name: String) {
        let kind = self.job.model.with(|model| model.source_kind());
        // Still there if the last page was left during a job.
        if self.before.with(|before| before.is_none()) {
            let picked = self.song.get_untracked();
            self.before.replace(Some(Before { kind, picked }));
        }
        self.is_open.replace(true);
        self.song_scrolled.replace(px(0.0));
        // The tempo buttons are for separated stems, whichever Create page was last.
        self.job.set_mode(JobMode::Separate);
        self.song.set(Some(name));
        self.load_saved(|model, picked| {
            let request = model.set_source_kind(SourceKind::Song, picked);
            request.or_else(|| model.show_saved(picked))
        });
    }

    /// The song's page was left.
    pub fn close(self) {
        self.is_open.replace(false);
        self.restore_form();
    }

    /// Give the form back the source it had. The model ignores that during a job, so it is tried
    /// again when one ends.
    pub(super) fn restore_form(self) {
        let free = self.job.model.with(|model| model.is_free());
        if self.is_open.get() || !free {
            return;
        }
        let Some(Before { kind, picked }) = self.before.replace(None) else {
            return;
        };
        let listed = |name: &String| self.song_names.with_untracked(|names| names.contains(name));
        if let Some(picked) = picked.filter(listed) {
            self.song.set(Some(picked));
        }
        self.load_saved(|model, picked| match kind {
            SourceKind::Song => JobModel::show_saved(model, picked),
            _ => model.set_source_kind(kind, picked),
        });
    }

    // -- the list -----------------------------------------------------------------------

    pub fn refresh_button(self) -> Button {
        icon_button(|| Icon::RefreshCw, || t!("job.songs.refresh"))
            .loading(move || self.songs.get() == List::Loading)
            .disabled(self.job.source_locked)
            .on_press(move || self.load_songs())
    }

    /// The list of processed songs, `width` rems wide at most.
    pub fn list_page(self, width: f32) -> AnyElement {
        let empty = computed(move || self.song_names.with(Vec::is_empty));
        // While the list is read again, the last one stays.
        let state = move || match self.songs.get() {
            List::Loading if empty.get() => Some(
                row()
                    .child(spinner(0.875))
                    .child(label(|| t!("job.songs.loading")))
                    .into_element(),
            ),
            List::Loading => None,
            List::Failed(error) => Some(
                alert(Tone::Danger, move || {
                    t!("job.songs.failed", error = error.as_str())
                })
                .into_element(),
            ),
            List::Loaded if empty.get() => Some(
                label(|| t!("job.songs.empty"))
                    .text_color(|| theme().muted_foreground)
                    .into_element(),
            ),
            List::Loaded => None,
        };
        let locked = computed(move || self.job.source_locked.get() && !empty.get());
        scroll_from(self.list_scrolled)
            .flex_1()
            .min_h_0()
            .child(
                view()
                    .w_full()
                    .items_center()
                    .px(rem(1.5))
                    .pt(rem(0.5))
                    .pb(rem(1.5))
                    .child(
                        col()
                            .w_full()
                            .max_w(rem(width))
                            .gap(rem(0.75))
                            .child(when(locked, || {
                                alert(Tone::Neutral, || t!("nav.songs_locked"))
                            }))
                            .child(dynamic(state))
                            .child(when(move || !empty.get(), move || self.rows())),
                    ),
            )
            .into_element()
    }

    fn rows(self) -> View {
        view()
            .rounded(card_radius())
            .border_1()
            .border_color(card_line)
            .bg(card_fill)
            .child(each(
                self.song_names,
                |name| name.clone(),
                move |name, at| {
                    view()
                        .child(when(move || at.get() > 0, || divider().mx(rem(1.0))))
                        .child(self.song_row(name))
                },
            ))
    }

    fn song_row(self, name: ReadSignal<String>) -> impl IntoElement {
        let off = self.job.source_locked;
        nsh_base::button()
            .on_press(move || self.send(SongsEvent::Open(name.get_untracked())))
            .disabled(off)
            .accessibility_label(move || Some(name.get().into()))
            .flex_row()
            .items_center()
            .gap(rem(0.875))
            .min_h(rem(3.25))
            .px(rem(1.0))
            .py(rem(0.5))
            .rounded(card_radius())
            .hover(move |s| s.style_with(move |s| if off.get() { s } else { s.bg(subtle_color()) }))
            .focus_visible(focus_ring)
            .child(
                view()
                    .size(rem(2.25))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(control_radius())
                    .bg(subtle_color)
                    .child(icon(Icon::Music, 1.125).text_color(secondary_color)),
            )
            .child(
                view().flex_1().min_w_0().child(
                    label(move || name.get())
                        .number_of_lines(1_u32)
                        .text_color(move || {
                            if off.get() {
                                theme().muted_foreground
                            } else {
                                theme().foreground
                            }
                        }),
                ),
            )
            .child(icon(Icon::ChevronRight, 0.875).text_color(secondary_color))
    }
}
