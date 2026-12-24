//! The Songs page: reading the list, and its rows.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::OpenSong;
use vopre_protocol::{Empty, Song, SongsList};

use super::Songs;
use crate::services::work;
use crate::t;
use crate::ui::{
    BAR_ROOM, Button, Icon, Tone, alert, card_fill, card_line, card_radius, col, control_radius,
    divider, focus_ring, icon, icon_button, label, rem, row, scroll_from, secondary,
    secondary_color, spinner, subtle_color,
};

/// How far reading the list got.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum List {
    Loading,
    /// The songs are in `Songs::songs`.
    Loaded,
    Failed(String),
}

impl Songs {
    // -- reading ------------------------------------------------------------------------

    /// Read the list again (also when the cache was cleared).
    pub fn load_songs(self) {
        self.list.set(List::Loading);
        self.request_songs();
    }

    /// Read the songs again after a job or a deletion. Not from an engine that is gone: the list
    /// would only turn into an error, and the one that replaces it reads its own.
    pub(super) fn reload_songs(self) {
        if self.job.engine().sidecar.is_alive() {
            self.load_songs();
        }
    }

    pub(super) fn request_songs(self) {
        let engine = self.job.engine();
        let task = work::spawn_in(self.job.scope, async move {
            let result = match engine.sidecar.request::<SongsList>(&Empty {}) {
                Ok(pending) => pending.wait_async().await,
                Err(err) => Err(err),
            };
            match result {
                Ok(list) => {
                    self.songs.set(list.songs);
                    self.list.set(List::Loaded);
                }
                Err(err) => self.list.set(List::Failed(err.to_string())),
            }
        });
        // Only the newest answer counts.
        if let Some(old) = self.list_task.replace(Some(task)) {
            old.cancel();
        }
    }

    // -- the page -----------------------------------------------------------------------

    pub fn refresh_button(self) -> Button {
        icon_button(|| Icon::RefreshCw, || t!("job.songs.refresh"))
            .loading(move || self.list.get() == List::Loading)
            .on_press(move || self.load_songs())
    }

    /// The list of songs, `width` rems wide at most.
    pub fn list_page(self, width: f32) -> AnyElement {
        let empty = computed(move || self.songs.with(Vec::is_empty));
        // While the list is read again, the last one stays.
        let state = move || match self.list.get() {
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
        scroll_from(self.list_scrolled)
            .flex_1()
            .min_h_0()
            .child(
                view()
                    .w_full()
                    .items_center()
                    .px(rem(1.5))
                    .pt(rem(0.5))
                    .pb(rem(BAR_ROOM))
                    .child(
                        col()
                            .w_full()
                            .max_w(rem(width))
                            .gap(rem(0.75))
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
                self.songs,
                // Two songs can have one name.
                |song| (song.name.clone(), song.dir.clone()),
                move |song, at| {
                    view()
                        .child(when(move || at.get() > 0, || divider().mx(rem(1.0))))
                        .child(self.song_row(song))
                },
            ))
    }

    fn song_row(self, song: ReadSignal<Song>) -> impl IntoElement {
        let name = move || song.with(|song| song.name.clone());
        let place = computed(move || song.with(|song| self.place(song)));
        nsh_base::button()
            .on_press(move || self.open(OpenSong::from(&song.get_untracked())))
            .accessibility_label(move || {
                let name = name();
                Some(match place.get() {
                    Some(place) => format!("{name}, {place}").into(),
                    None => name.into(),
                })
            })
            .flex_row()
            .items_center()
            .gap(rem(0.875))
            .min_h(rem(3.25))
            .px(rem(1.0))
            .py(rem(0.5))
            .rounded(card_radius())
            .hover(|s| s.bg(subtle_color))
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
                view()
                    .flex_1()
                    .min_w_0()
                    .child(label(name).number_of_lines(1_u32))
                    .child(when(
                        move || place.with(Option::is_some),
                        // The end of the folder is what differs, so it isn't cut off.
                        move || secondary(move || place.get().unwrap_or_default()),
                    )),
            )
            .child(icon(Icon::ChevronRight, 0.875).text_color(secondary_color))
    }

    /// The folder `song` is in, when another in the list has its name. Tracked.
    fn place(self, song: &Song) -> Option<String> {
        let named = |all: &Vec<Song>| all.iter().filter(|other| other.name == song.name).count();
        let shared = self.songs.with(named) > 1;
        let parent = song.dir.parent().filter(|_| shared)?;
        Some(parent.display().to_string())
    }
}
