//! "Song": where a new song comes from (a file or a YouTube link), the optional official
//! instrumental and the video. Both Create pages share it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use nsh_core::element::clipboard_text;
use nsh_core::prelude::*;
use vopre_core::job::{JobModel, SourceKind};
use vopre_core::units;
use vopre_protocol::JobMode;

use super::parts::words;
use super::{Create, Field, texts};
use crate::services::work;
use crate::t;
use crate::ui::{
    Button, Choice, Icon, button, col, control_radius_outer, custom_row, danger_color,
    divider_color, group, icon, icon_button, key_hint, label, name_with_path, option_row, rem, row,
    secondary, secondary_color, segments, subtle_color, switch, text_input,
};

/// The height of what is under File / YouTube, so that switching doesn't move the rows below.
const SOURCE: f32 = 7.5;

impl Create {
    /// Enter in the link's box starts a job of `mode`.
    pub(super) fn song_group(self, mode: JobMode) -> View {
        group(
            || t!("create.song.title"),
            [self.source(mode), self.instrumental(), self.video_row()],
        )
    }

    fn is_link(self) -> bool {
        self.job.read(JobModel::source_kind) == SourceKind::Url
    }

    fn source(self, mode: JobMode) -> View {
        let link = computed(move || self.is_link());
        let kinds = segments(
            || t!("create.song.title"),
            move || self.job.read(JobModel::source_kind),
            [
                Choice::new(SourceKind::File, || t!("job.source.file")),
                Choice::new(SourceKind::Url, || t!("job.source.url")),
            ],
            false,
            move |kind| {
                self.job.change(|model| model.choose_source(kind));
                self.source_error.set(None);
            },
        );
        view()
            .p(rem(1.0))
            .gap(rem(0.75))
            .child(row().child(kinds))
            .child(when(link, move || self.link_source(mode)).otherwise(move || self.file_source()))
    }

    // -- a file -------------------------------------------------------------------------

    fn file_source(self) -> View {
        let file = computed(move || self.job.read(|model| model.file.clone()));
        let area = view()
            .min_h(rem(SOURCE))
            .justify_center()
            .px(rem(1.25))
            .py(rem(1.0))
            .rounded(control_radius_outer())
            .border_1()
            .border_color(divider_color)
            .bg(subtle_color)
            .child(dynamic(move || match file.get() {
                Some(path) => self.chosen_file(path),
                None => self.no_file(),
            }));
        col().child(area).child(self.error_line(Field::Song))
    }

    fn no_file(self) -> View {
        view()
            .items_center()
            .gap(rem(0.75))
            .child(label(|| t!("create.song.drop")).text_center())
            .child(
                button(|| t!("create.song.choose"))
                    .icon(Icon::FolderOpen)
                    .element_ref(self.file_button)
                    .on_press(move || self.choose_file()),
            )
    }

    fn chosen_file(self, path: PathBuf) -> View {
        let size = signal(None);
        let (name, full) = (file_name(&path), path.display().to_string());
        // A file on a sleeping disk or in a network folder can take a while.
        work::run(
            Owner::current(),
            move || std::fs::metadata(path).map(|data| data.len()).ok(),
            move |bytes| size.set(bytes),
        );
        row()
            .gap(rem(1.0))
            .child(icon(Icon::Music, 1.5).text_color(secondary_color))
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap(rem(0.125))
                    .child(row().child(name_with_path(name, full, label)))
                    .child(when(
                        move || size.get().is_some(),
                        move || secondary(move || size.get().map(units::bytes).unwrap_or_default()),
                    )),
            )
            .child(
                row()
                    .flex_none()
                    .child(
                        button(|| t!("create.song.change"))
                            .element_ref(self.file_button)
                            .on_press(move || self.choose_file()),
                    )
                    .child(
                        icon_button(|| Icon::Close, || t!("job.source.file_unpick")).on_press(
                            move || {
                                self.job.change(|model| {
                                    model.form_changed();
                                    model.file.take().is_some()
                                });
                                self.source_error.set(None);
                                // The button goes and would take the focus with it.
                                self.focus();
                            },
                        ),
                    ),
            )
    }

    // -- a link -------------------------------------------------------------------------

    fn link_source(self, mode: JobMode) -> View {
        let wrong = computed(move || self.error_text(Field::Song).is_some());
        col()
            .min_h(rem(SOURCE))
            .justify_center()
            .child(
                self.link_box(|| t!("job.source.url"), self.url, self.url_box)
                    .placeholder("https://www.youtube.com/watch?v=…")
                    .on_submit(move |_: &str| self.submit(mode)),
            )
            .child(
                when(wrong, move || self.error_line(Field::Song)).otherwise(|| {
                    key_hint(
                        Icon::MouseRight,
                        || t!("create.song.paste_hint.key"),
                        || t!("create.song.paste_hint.action"),
                        || t!("create.song.paste_hint.spoken"),
                    )
                }),
            )
    }

    /// A box for a link. A right click pastes straight away, as in a terminal, in place of the
    /// Cut/Copy/Paste menu. Each box holds one link, so the pasted one replaces what is there.
    fn link_box(self, name: fn() -> String, value: Signal<String>, field: ElementRef) -> Input {
        text_input(name, value, move |link| {
            self.typed();
            value.set(link.to_owned());
            self.source_error.set(None);
        })
        .element_ref(&field)
        .on_context_menu(move |_: &ContextMenuEvent| {
            work::spawn_in(self.job.scope, async move {
                let pasted = clipboard_text().await;
                let link = pasted.split_whitespace().collect::<Vec<_>>().join(" ");
                if link.is_empty() {
                    return;
                }
                self.typed();
                value.set(link);
                field.focus();
                self.source_error.set(None);
            });
        })
    }

    // -- the official instrumental ------------------------------------------------------

    /// A YouTube link or a local file. A chosen file takes the link's place until it is cleared.
    fn instrumental(self) -> View {
        let file = computed(move || self.job.read(|model| model.inst_file.clone()));
        let open = computed(move || {
            self.show_inst.get()
                || file.with(Option::is_some)
                || !self.inst_url.with(String::is_empty)
        });
        let add = move || {
            button(|| t!("create.instrumental.add")).on_press(move || {
                self.show_inst.set(true);
                // Later: the box is made in this update.
                work::after(self.job.scope, Duration::ZERO, move || {
                    self.inst_url_box.focus();
                });
            })
        };
        let head = custom_row(
            words(
                label(|| t!("create.instrumental.title")),
                secondary(|| t!("create.instrumental.caption")),
            ),
            when(open, move || self.remove_instrumental()).otherwise(add),
        );
        let choose = move |name: fn() -> String| {
            button(name)
                .icon(Icon::FolderOpen)
                .element_ref(self.inst_button)
                .on_press(move || self.choose_inst_file())
        };
        let chosen = move |path: PathBuf| {
            let (name, full) = (file_name(&path), path.display().to_string());
            row()
                .child(icon(Icon::Music, 1.0).text_color(secondary_color))
                .child(name_with_path(name, full, label))
                .child(choose(|| t!("create.song.change")))
        };
        let link = move || {
            row()
                .child(
                    self.link_box(
                        || t!("job.source.inst_url"),
                        self.inst_url,
                        self.inst_url_box,
                    )
                    .placeholder(|| t!("create.instrumental.placeholder"))
                    .flex_1()
                    .min_w_0(),
                )
                .child(choose(|| t!("job.source.inst_choose")))
        };
        view().child(head).child(when(open, move || {
            col()
                .px(rem(1.0))
                .pb(rem(0.75))
                .child(dynamic(move || match file.get() {
                    Some(path) => chosen(path),
                    None => link(),
                }))
                .child(self.error_line(Field::Instrumental))
        }))
    }

    fn remove_instrumental(self) -> Button {
        icon_button(|| Icon::Close, || t!("create.instrumental.remove")).on_press(move || {
            self.typed();
            batch(|| {
                self.job.change(|model| model.inst_file.take().is_some());
                self.inst_url.set(String::new());
                self.show_inst.set(false);
                self.source_error.set(None);
            });
            self.focus();
        })
    }

    // -- the video ----------------------------------------------------------------------

    fn video_row(self) -> View {
        // Only a YouTube source has a video to keep.
        let link = computed(move || self.is_link());
        option_row(
            || t!("create.video.title"),
            Some((|| t!("create.video.caption")).into_reactive()),
            switch(
                move || link.get() && self.job.option(|o| o.keep_video),
                "",
                move || !link.get(),
                move |on| self.job.update_options(|o| o.keep_video = on),
            )
            .accessibility_label(|| Some(t!("create.video.title").into())),
        )
    }

    // -- what is wrong ------------------------------------------------------------------

    /// Tracked.
    fn error_text(self, field: Field) -> Option<String> {
        let (at, error) = self.source_error.get()?;
        (at == field).then(|| texts::source_error(error))
    }

    /// What is wrong with `field`, under it.
    fn error_line(self, field: Field) -> AnyElement {
        dynamic(move || {
            let error = self.error_text(field)?;
            Some(secondary(error).text_color(danger_color))
        })
        .into_element()
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}
