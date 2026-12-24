//! The Songs page: reading the list, what it is searched and sorted by, and its rows.

use nsh_core::EllipsizeMode;
use nsh_core::prelude::*;
use vopre_core::songs::{DateGroup, SongFilter, SongQuery, SongSort};
use vopre_protocol::{Empty, SongsList};

use super::lines::{Line, Made, SongLine, lines};
use super::parts::waiting;
use super::{Songs, SongsEvent, date};
use crate::models::controls::search_box;
use crate::services::{clock, work};
use crate::t;
use crate::ui::{
    BAR_ROOM, Button, Choice, Icon, Tone, alert, button, card_fill, card_line, card_radius,
    card_title, control_radius, divider, focus_ring, full_text_on_hover, icon, icon_button, label,
    muted, rem, row, secondary, secondary_color, segments, select, subtle_color, tag, tooltip,
    view_of_width, virtual_list,
};

/// The height of a row, in rems. The title of a group takes as much, most of it above the text.
const ROW: f32 = 3.25;
/// Beside the content of the page, in rems.
const MARGIN: f32 = 1.5;
/// The least width of the list, in rems, that has room for the tags beside the names.
const WIDE_FROM: f32 = 42.0;

/// How far reading the list got.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum List {
    Loading,
    /// The songs are in `Songs::songs`.
    Loaded,
    Failed(String),
}

/// Why there are no rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nothing {
    Loading,
    NoSongs,
    NotFound,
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
                Err(err) => {
                    log::warn!("could not read the songs: {err}");
                    self.list.set(List::Failed(err.user_text()));
                }
            }
        });
        // Only the newest answer counts.
        if let Some(old) = self.list_task.replace(Some(task)) {
            old.cancel();
        }
    }

    // -- searching ----------------------------------------------------------------------

    fn change_query(self, change: impl FnOnce(&mut SongQuery)) {
        self.list_scrolled.replace(px(0.0));
        self.list_view.scroll_to_offset(px(0.0), false);
        self.query.update(change);
    }

    fn show_all(self) {
        self.change_query(|query| {
            query.text.clear();
            query.filter = SongFilter::All;
        });
        // The button goes.
        self.focus();
    }

    // -- the page -----------------------------------------------------------------------

    /// The search box, which takes the focus when it is made, and the button that reads the list
    /// again, for the title bar.
    pub fn list_actions(self) -> View {
        let search = search_box(
            || t!("songs.search"),
            || t!("songs.search"),
            move || self.query.with(|query| query.text.clone()),
            move |text| self.change_query(|query| query.text = text.to_owned()),
            || {},
        );
        row()
            .child(view_of_width(15.0).child(search))
            .child(self.refresh_button())
    }

    fn refresh_button(self) -> Button {
        icon_button(|| Icon::RefreshCw, || t!("job.songs.refresh"))
            .loading(move || self.list.get() == List::Loading)
            .on_press(move || self.load_songs())
    }

    /// The list of songs, `width` rems wide at most.
    pub fn list_page(self, width: f32) -> AnyElement {
        // Made each time the page shows, so that "today" is right.
        let lines = computed(move || {
            let query = self.query.get();
            let now = clock::now();
            self.songs
                .with(|songs| lines(songs, &query, now, clock::utc_offset))
        });
        let nothing = computed(move || match self.list.get() {
            _ if self.has_songs() => Some(Nothing::NotFound),
            List::Loading => Some(Nothing::Loading),
            List::Loaded => Some(Nothing::NoSongs),
            List::Failed(_) => None,
        });
        let nothing = dynamic(move || nothing.get().map(|why| self.nothing(why)));
        let list = virtual_list(
            move || lines.with(Vec::len),
            ROW,
            move |at| centered(width, self.line(lines, at)).h_full(),
        )
        .key_at(move |ix| lines.with(|lines| lines.get(ix).map(Line::key)))
        .header(centered(width, self.top()))
        .empty(centered(width, view().child(nothing)))
        .footer(view().h(rem(BAR_ROOM)))
        .element_ref(&self.list_view)
        .content_offset(Point {
            x: px(0.0),
            y: self.list_scrolled.get(),
        })
        .on_scroll(move |event: &ScrollEvent| {
            self.list_scrolled.replace(event.offset.y);
        });
        view()
            .flex_1()
            .min_h_0()
            .on_layout(move |frame: &Bounds<Points>| {
                let list = frame.size.width - rem(2.0 * MARGIN)();
                self.wide.set(list >= rem(WIDE_FROM)());
            })
            .child(list)
            .into_element()
    }

    /// There are songs, found or not. Tracked.
    fn has_songs(self) -> bool {
        self.songs.with(|songs| !songs.is_empty())
    }

    /// Scrolls with the list: why it couldn't be read, the filter and the order.
    fn top(self) -> View {
        let has_songs = computed(move || self.has_songs());
        let failed = move || match self.list.get() {
            List::Failed(error) => Some(
                alert(Tone::Danger, move || {
                    t!("job.songs.failed", error = error.as_str())
                })
                .child(button(|| t!("common.retry")).on_press(move || {
                    self.load_songs();
                    // The button goes.
                    self.focus();
                })),
            ),
            _ => None,
        };
        // The title of a group has room above it.
        let below = move || {
            let by_name = self.query.with(|query| query.sort == SongSort::Name);
            rem(if by_name { 1.0 } else { 0.0 })()
        };
        view()
            .gap(rem(0.75))
            .pt(rem(0.5))
            .pb(below)
            .child(dynamic(failed))
            .child(when(has_songs, move || self.filters()))
    }

    /// In a narrow window the order goes below the filter.
    fn filters(self) -> View {
        let filter = segments(
            || t!("songs.filter.label"),
            move || self.query.with(|query| query.filter),
            SongFilter::ALL.map(|filter| Choice::new(filter, filter_text(filter))),
            false,
            move |filter| self.change_query(|query| query.filter = filter),
        );
        let order = select(
            || t!("songs.sort.label"),
            move || Some(self.query.with(|query| query.sort)),
            || SongSort::ALL.map(|sort| (sort, sort_text(sort))).into(),
            false,
            move |sort| self.change_query(|query| query.sort = sort),
        );
        row()
            .flex_wrap()
            .justify_between()
            .gap(rem(0.75))
            .child(filter.flex_none())
            .child(view_of_width(9.0).child(order))
    }

    fn nothing(self, why: Nothing) -> View {
        match why {
            Nothing::Loading => waiting(|| t!("job.songs.loading")),
            Nothing::NoSongs => empty(
                Icon::Music,
                || t!("songs.empty.title"),
                || t!("songs.empty.body"),
                button(|| t!("nav.stems"))
                    .primary()
                    .on_press(move || self.send(SongsEvent::Separate)),
            ),
            Nothing::NotFound => empty(
                Icon::Search,
                || t!("songs.no_match.title"),
                || t!("songs.no_match.body"),
                button(|| t!("songs.no_match.clear")).on_press(move || self.show_all()),
            ),
        }
    }

    // -- the rows -----------------------------------------------------------------------

    /// A cell of the list. It shows other lines as the list scrolls or changes, so everything in it
    /// follows `at`.
    fn line(self, lines: Memo<Vec<Line>>, at: Position) -> View {
        let title = computed(move || {
            lines.with(|lines| match lines.get(at.index())? {
                Line::Title(group) => Some(*group),
                Line::Song(_) => None,
            })
        });
        let song = computed(move || {
            lines.with(|lines| match lines.get(at.index())? {
                Line::Song(line) => Some(line.clone()),
                Line::Title(_) => None,
            })
        });
        view()
            .h_full()
            .child(dynamic(move || title.get().map(group_title)))
            .child(when(
                move || song.with(Option::is_some),
                move || self.song_row(song),
            ))
    }

    /// It draws its piece of the card that the rows of a group make.
    fn song_row(self, line: Memo<Option<SongLine>>) -> View {
        let is = |f: fn(&SongLine) -> bool| {
            computed(move || line.with(|line| line.as_ref().is_some_and(f)))
        };
        let (first, last) = (is(|line| line.first), is(|line| line.last));
        let border = |here: Memo<bool>| move || px(if here.get() { 1.0 } else { 0.0 });
        let corner = |here: Memo<bool>| {
            move || {
                if here.get() { card_radius()() } else { px(0.0) }
            }
        };
        view()
            .h_full()
            .bg(card_fill)
            .border_color(card_line)
            .border_l_1()
            .border_r_1()
            .border_t(border(first))
            .border_b(border(last))
            .rounded_t(corner(first))
            .rounded_b(corner(last))
            .child(when(move || !first.get(), || divider().mx(rem(1.0))))
            .child(self.song_button(line))
    }

    fn song_button(self, line: Memo<Option<SongLine>>) -> impl IntoElement {
        let date = move || {
            text_of(line, |line| {
                date::text(line.modified, clock::now(), clock::utc_offset)
            })
        };
        // The name, the folder if there is one, what was made and when.
        let spoken = move || {
            let words = line.with(|line| {
                let line = line.as_ref()?;
                let mut words = vec![line.song.name.clone()];
                words.extend(line.place.clone());
                words.extend(line.made.iter().copied().map(made_text));
                Some(words)
            });
            let words = words.into_iter().flatten().chain([date()]);
            Some(words.collect::<Vec<_>>().join(", ").into())
        };
        nsh_base::button()
            .on_press(move || {
                if let Some(line) = line.get_untracked() {
                    self.open(line.song);
                }
            })
            .accessibility_label(spoken)
            .flex_1()
            .min_h_0()
            .flex_row()
            .items_center()
            .gap(rem(0.875))
            .px(rem(1.0))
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
            .child(self.about(line))
            .child(when(self.wide, move || tags(line)))
            .child(
                view()
                    // Room for a year, so that the tags line up.
                    .min_w(rem(5.5))
                    .flex_none()
                    .items_end()
                    .child(muted(date).tabular_nums().number_of_lines(1_u32)),
            )
            .child(icon(Icon::ChevronRight, 0.875).text_color(secondary_color))
    }

    /// The name; under it the tags in a narrow window, and the folder when the name isn't enough.
    fn about(self, line: Memo<Option<SongLine>>) -> View {
        let narrow = computed(move || !self.wide.get());
        let place = computed(move || line.with(|line| line.as_ref()?.place.clone()));
        let has_place = computed(move || place.with(Option::is_some));
        let folder = move || place.get().unwrap_or_default();
        // The end of the folder is what differs, so the start is cut off.
        let folder = move || {
            let text = secondary(folder).number_of_lines(1_u32);
            view()
                .flex_1()
                .min_w_0()
                .tooltip(tooltip(folder))
                .child(text.text_overflow(EllipsizeMode::Head))
        };
        let below = move || {
            row()
                .min_w_0()
                .child(when(narrow, move || tags(line)))
                .child(when(has_place, folder))
        };
        view()
            .flex_1()
            .min_w_0()
            .gap(rem(0.125))
            .child(full_text_on_hover(
                move || text_of(line, |line| line.song.name.clone()),
                label,
            ))
            .child(when(move || narrow.get() || has_place.get(), below))
    }
}

/// Something of the row's song; empty while the cell has none.
fn text_of(line: Memo<Option<SongLine>>, f: impl FnOnce(&SongLine) -> String) -> String {
    line.with(|line| line.as_ref().map(f).unwrap_or_default())
}

/// `content` in the middle of the page and `width` rems wide at most. The list itself takes all of
/// the page, so that the wheel works beside its rows too.
fn centered(width: f32, content: View) -> View {
    view()
        .w_full()
        .items_center()
        .px(rem(MARGIN))
        .child(content.w_full().max_w(rem(width)))
}

fn group_title(group: DateGroup) -> View {
    let title = move || match group {
        DateGroup::Today => t!("songs.group.today"),
        DateGroup::ThisWeek => t!("songs.group.this_week"),
        DateGroup::Earlier => t!("songs.group.earlier"),
    };
    view()
        .h_full()
        .justify_end()
        .pb(rem(0.5))
        .child(card_title(title))
}

fn tags(line: Memo<Option<SongLine>>) -> View {
    let made = move || line.with(|line| line.as_ref().map(|line| line.made.clone()));
    row().flex_none().gap(rem(0.375)).child(each(
        move || made().unwrap_or_default(),
        |made| *made,
        |made, _at| tag(Tone::Neutral, move || made_text(made.get())),
    ))
}

fn made_text(made: Made) -> String {
    match made {
        Made::Stems => t!("songs.made.stems"),
        Made::Midi => t!("songs.made.midi"),
        Made::Lyrics => t!("songs.made.lyrics"),
        Made::BackingTrack => t!("songs.made.mmo"),
    }
}

fn filter_text(filter: SongFilter) -> fn() -> String {
    match filter {
        SongFilter::All => || t!("songs.filter.all"),
        SongFilter::Midi => || t!("songs.filter.midi"),
        SongFilter::Lyrics => || t!("songs.filter.lyrics"),
        SongFilter::BackingTracks => || t!("songs.filter.mmo"),
    }
}

fn sort_text(sort: SongSort) -> String {
    match sort {
        SongSort::Newest => t!("songs.sort.newest"),
        SongSort::Name => t!("songs.sort.name"),
    }
}

/// In place of the rows: why there are none, and what helps.
fn empty(glyph: Icon, title: fn() -> String, body: fn() -> String, way_out: Button) -> View {
    view()
        .items_center()
        .gap(rem(0.5))
        .py(rem(4.0))
        .child(icon(glyph, 2.5).text_color(secondary_color))
        .child(card_title(title))
        .child(secondary(body).text_center())
        .child(view().pt(rem(0.5)).child(way_out))
}
