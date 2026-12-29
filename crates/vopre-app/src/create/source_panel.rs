//! "Song": where a new song comes from (a YouTube link or a file), the optional official
//! instrumental and the video. Both Create pages share it.

use std::path::{Path, PathBuf};

use nsh_core::element::clipboard_text;
use nsh_core::prelude::*;
use vopre_protocol::JobMode;

use super::parts::words;
use super::{Create, Field, texts};
use crate::services::work;
use crate::t;
use crate::ui::{
    Button, Icon, Tone, accent, accent_text, button, col, control_radius_outer, danger_color,
    divider, divider_color, group, icon, icon_button, key_hint, label, muted, name_with_path,
    option_row, outline_color, rem, row, secondary, secondary_color, subtle_color, switch, tag,
    text_input,
};

/// The least width of a box for a link, in rems: with less, what is beside it goes below.
const LINK: f32 = 16.0;

impl Create {
    /// Enter in the link's box starts a job of `mode`.
    pub(super) fn song_group(self, mode: JobMode) -> View {
        group(
            || t!("create.song.title"),
            [
                self.song(mode),
                self.instrumental(),
                self.title_row(),
                self.video_row(),
            ],
        )
    }

    // -- the song -----------------------------------------------------------------------

    fn song(self, mode: JobMode) -> View {
        let has_file = self.has_file(Field::Song);
        let source = dynamic(move || {
            if has_file.get() {
                self.song_frame(false)
                    .px(rem(0.75))
                    .py(rem(0.625))
                    .child(self.file_line(Field::Song))
            } else {
                self.link_or_drop(mode)
            }
        });
        col()
            .p(rem(1.0))
            .child(source)
            .child(self.error_line(Field::Song))
    }

    /// Both ways to give a song, in one box.
    fn link_or_drop(self, mode: JobMode) -> View {
        let link = self
            .link_box(Field::Song)
            .on_submit(move |_: &str| self.submit(mode));
        let paste = key_hint(
            Icon::MouseRight,
            || t!("create.song.paste_hint.key"),
            || t!("create.song.paste_hint.action"),
            || t!("create.song.paste_hint.spoken"),
        );
        let over = self.is_over(Field::Song);
        let drop = label(move || {
            if over.get() {
                t!("create.song.release")
            } else {
                t!("create.song.drop")
            }
        })
        .text_color(move || {
            if over.get() {
                accent_text()
            } else {
                secondary_color()
            }
        });
        let formats = ["WAV", "FLAC", "MP3"].map(|name| tag(Tone::Neutral, name));
        self.song_frame(true)
            .p(rem(1.0))
            .gap(rem(0.875))
            .child(with_link(link, paste))
            .child(or_line())
            .child(
                row()
                    .flex_wrap()
                    .justify_center()
                    .gap(rem(0.625))
                    .py(rem(0.5))
                    .child(icon(Icon::Music, 1.25).text_color(secondary_color))
                    .child(drop.flex_shrink(1.0))
                    .child(self.choose_button(Field::Song)),
            )
            .child(row().justify_center().gap(rem(0.25)).children(formats))
    }

    /// The frame around the song: `dashed` while there is room for a file, and in the accent color
    /// while one is over the window.
    fn song_frame(self, dashed: bool) -> View {
        let over = self.is_over(Field::Song);
        let frame = view()
            .rounded(control_radius_outer())
            .border_1()
            .border_color(move || match (over.get(), dashed) {
                (true, _) => accent(),
                (false, true) => outline_color(),
                (false, false) => divider_color(),
            })
            .bg(move || {
                if over.get() {
                    accent().opacity(0.10)
                } else {
                    subtle_color().opacity(0.5)
                }
            });
        if dashed { frame.border_dashed() } else { frame }
    }

    // -- the official instrumental ------------------------------------------------------

    /// No job uses it while neither a link nor a file is given.
    fn instrumental(self) -> View {
        let has_file = self.has_file(Field::Instrumental);
        let source = dynamic(move || {
            if has_file.get() {
                return self.file_line(Field::Instrumental);
            }
            let choose = self.choose_button(Field::Instrumental);
            with_link(
                self.link_box(Field::Instrumental),
                row().gap(rem(0.75)).child(or()).child(choose),
            )
        });
        let rows = col()
            .px(rem(1.0))
            .pt(rem(0.625))
            .pb(rem(1.0))
            .gap(rem(0.625))
            .child(words(
                label(|| t!("create.instrumental.title")),
                secondary(|| t!("create.instrumental.caption")),
            ))
            .child(source)
            .child(self.error_line(Field::Instrumental));
        self.accept_instrumental(rows)
    }

    // -- a link or a file ---------------------------------------------------------------

    /// The file that takes the link's place. Tracked.
    pub(super) fn file(self, field: Field) -> Option<PathBuf> {
        self.job.read(|model| match field {
            Field::Song => model.file.clone(),
            Field::Instrumental => model.inst_file.clone(),
        })
    }

    fn has_file(self, field: Field) -> Memo<bool> {
        computed(move || self.file(field).is_some())
    }

    /// A box for a link. A right click pastes straight away, as in a terminal, in place of the
    /// Cut/Copy/Paste menu. Each box holds one link, so the pasted one replaces what is there.
    fn link_box(self, field: Field) -> Input {
        let (name, value, element): (fn() -> String, _, _) = match field {
            Field::Song => (|| t!("job.source.url"), self.url, self.url_box),
            Field::Instrumental => (
                || t!("job.source.inst_url"),
                self.inst_url,
                self.inst_url_box,
            ),
        };
        text_input(name, value, move |link| {
            self.typed();
            value.set(link.to_owned());
            self.source_error.set(None);
        })
        .placeholder(|| t!("create.song.paste_link"))
        .element_ref(&element)
        .on_context_menu(move |_: &ContextMenuEvent| {
            work::spawn_in(self.job.scope, async move {
                let pasted = clipboard_text().await;
                let link = pasted.split_whitespace().collect::<Vec<_>>().join(" ");
                if link.is_empty() {
                    return;
                }
                self.typed();
                value.set(link);
                element.focus();
                self.source_error.set(None);
            });
        })
    }

    fn choose_button(self, field: Field) -> Button {
        self.file_dialog_button(field, || t!("create.song.choose"))
            .icon(Icon::FolderOpen)
    }

    fn file_dialog_button(self, field: Field, text: fn() -> String) -> Button {
        button(text)
            .element_ref(match field {
                Field::Song => self.file_button,
                Field::Instrumental => self.inst_button,
            })
            .on_press(move || self.choose_file(field))
    }

    /// The chosen file: its name, with the whole path on hover, a button for another one and one
    /// that brings the link back.
    fn file_line(self, field: Field) -> View {
        // Another file changes only the texts: the button that chose it stays, and with it the focus.
        let path = computed(move || self.file(field).unwrap_or_default());
        row()
            .min_h(rem(2.0))
            .child(icon(Icon::Music, 1.0).text_color(secondary_color))
            .child(name_with_path(
                move || path.with(|path| file_name(path)),
                move || path.with(|path| path.display().to_string()),
                label,
            ))
            .child(self.file_dialog_button(field, || t!("create.song.change")))
            .child(
                icon_button(|| Icon::Close, || t!("job.source.file_unpick"))
                    .on_press(move || self.clear_file(field)),
            )
    }

    // -- the video ----------------------------------------------------------------------

    fn video_row(self) -> View {
        // Only a YouTube source has a video to keep.
        let has_file = self.has_file(Field::Song);
        option_row(
            || t!("create.video.title"),
            Some((|| t!("create.video.caption")).into_reactive()),
            switch(
                move || !has_file.get() && self.job.option(|o| o.keep_video),
                "",
                has_file,
                move |on| self.job.update_options(|o| o.keep_video = on),
            )
            .accessibility_label(|| Some(t!("create.video.title").into())),
        )
    }

    fn title_row(self) -> View {
        // A file keeps its own name.
        let has_file = self.has_file(Field::Song);
        option_row(
            || t!("create.title.title"),
            Some((|| t!("create.title.caption")).into_reactive()),
            switch(
                move || !has_file.get() && self.job.option(|o| o.simplify_title),
                "",
                has_file,
                move |on| self.job.update_options(|o| o.simplify_title = on),
            )
            .accessibility_label(|| Some(t!("create.title.title").into())),
        )
    }

    // -- what is wrong ------------------------------------------------------------------

    /// What is wrong with `field`, under it.
    fn error_line(self, field: Field) -> AnyElement {
        dynamic(move || {
            let (at, error) = self.source_error.get()?;
            let text = move || texts::source_error(error);
            (at == field).then(|| secondary(text).text_color(danger_color))
        })
        .into_element()
    }
}

/// A box for a link with `beside` next to it, or below it where there is no room.
fn with_link(link: Input, beside: View) -> View {
    row()
        .flex_wrap()
        .gap(rem(0.75))
        .child(view().flex_1().min_w(rem(LINK)).child(link))
        .child(beside.flex_none())
}

/// Between two ways to do the same.
fn or() -> Text {
    muted(|| t!("create.song.or"))
}

/// [`or`] in the middle of a line.
fn or_line() -> View {
    row()
        .gap(rem(0.75))
        .child(divider().flex_1())
        .child(or())
        .child(divider().flex_1())
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}
