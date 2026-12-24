//! Where a new song comes from (a file or a YouTube link) and the optional official instrumental;
//! both Create pages share it.

use std::path::{Path, PathBuf};

use nsh_base::theme;
use nsh_core::element::clipboard_text;
use nsh_core::prelude::*;
use vopre_core::job::{JobModel, SourceKind};
use vopre_protocol::JobMode;

use super::{Create, texts};
use crate::services::work;
use crate::t;
use crate::ui::{
    Button, Choice, Icon, button, card_title, checkbox, col, danger_color, icon_button, info_hint,
    label, name_with_path, rem, row, secondary, segments, text_input, view_of_width, with_hint,
};

/// Both "choose a file" buttons get this width, fitting the longest label.
const CHOOSE_BUTTON: f32 = 7.5;
const INST_ROW: f32 = 1.5;
const KEEP_VIDEO_ROW: f32 = 1.25;
/// The tallest source body (YouTube: the link, the instrumental, "keep the video", and two gaps).
/// A file reserves it too, so switching the source doesn't move what's below.
const SOURCE_BODY: f32 = 2.0 + 0.5 + INST_ROW + 0.5 + KEEP_VIDEO_ROW;

impl Create {
    /// Enter in the link's box starts a job of `mode`.
    pub(super) fn source_panel(self, mode: JobMode) -> View {
        let kind = computed(move || self.job.read(JobModel::source_kind));
        let hint = || {
            format!(
                "{}: {}\n{}: {}",
                t!("job.source.file"),
                t!("job.source.file_hint"),
                t!("job.source.url"),
                t!("job.source.url_hint"),
            )
        };
        col()
            .child(with_hint(card_title(|| t!("job.source.title")), hint))
            .child(segments(
                || t!("job.source.title"),
                kind,
                [
                    Choice::new(SourceKind::File, || t!("job.source.file")),
                    Choice::new(SourceKind::Url, || t!("job.source.url")),
                ],
                self.job.source_locked,
                move |kind| {
                    self.job.change(|model| model.choose_source(kind));
                    self.source_error.set(None);
                },
            ))
            .child(
                view().min_h(rem(SOURCE_BODY)).child(
                    when(
                        move || kind.get() == SourceKind::File,
                        move || self.file_source(),
                    )
                    .otherwise(move || self.url_source(mode)),
                ),
            )
            .child(when(
                move || self.source_error.with(Option::is_some),
                move || {
                    secondary(move || {
                        let error = self.source_error.get();
                        error.map(texts::source_error).unwrap_or_default()
                    })
                    .text_color(danger_color)
                },
            ))
    }

    fn file_source(self) -> View {
        let file = computed(move || self.job.read(|model| model.file.clone()));
        let name = move || match file.get() {
            Some(path) => file_name(&path),
            None => t!("job.source.no_file"),
        };
        let full = move || match file.get() {
            Some(path) => path.display().to_string(),
            None => t!("job.source.no_file"),
        };
        col()
            .child(
                row()
                    .h(rem(2.0))
                    .child(name_with_path(name, full, move |name| {
                        label(name).text_color(move || {
                            if file.with(Option::is_some) {
                                theme().foreground
                            } else {
                                theme().muted_foreground
                            }
                        })
                    }))
                    .child(when(
                        move || file.with(Option::is_some),
                        move || {
                            self.unpick_button(
                                || t!("job.source.file_unpick"),
                                |model| &mut model.file,
                            )
                        },
                    ))
                    .child(self.choose_button(
                        || t!("job.source.choose"),
                        self.file_button,
                        Self::choose_file,
                    ))
                    // As wide as the hint after the official instrumental's button, so the two
                    // buttons line up.
                    .child(view_of_width(0.875)),
            )
            .child(self.inst_row())
    }

    fn url_source(self, mode: JobMode) -> View {
        col()
            .child(
                self.link_box(|| t!("job.source.url"), self.url, self.url_box)
                    .placeholder("https://www.youtube.com/watch?v=…")
                    .on_submit(move |_: &str| self.submit(mode)),
            )
            .child(self.inst_row())
            // Only a YouTube source has a video to keep.
            .child(
                row()
                    .h(rem(KEEP_VIDEO_ROW))
                    .child(checkbox(
                        move || self.job.option(|o| o.keep_video),
                        || t!("job.source.keep_video"),
                        self.job.source_locked,
                        move |on| self.job.update_options(|o| o.keep_video = on),
                    ))
                    .child(info_hint(|| t!("job.source.keep_video_hint"))),
            )
    }

    /// The optional official instrumental: a YouTube link typed or pasted into the box, or a
    /// local file. A chosen file takes the box's place until it is cleared.
    fn inst_row(self) -> View {
        let file = computed(move || self.job.read(|model| model.inst_file.clone()));
        // Fixed height, so picking or clearing a file doesn't nudge the panels below.
        row()
            .h(rem(INST_ROW))
            .child(
                when(
                    move || file.with(Option::is_some),
                    move || {
                        let path = move || file.get().unwrap_or_default();
                        row()
                            .flex_1()
                            .min_w_0()
                            .child(name_with_path(
                                move || file_name(&path()),
                                move || path().display().to_string(),
                                |name| text(name).text_xs(),
                            ))
                            .child(self.unpick_button(
                                || t!("job.source.inst_unpick"),
                                |model| &mut model.inst_file,
                            ))
                    },
                )
                .otherwise(move || {
                    let name = || t!("job.source.inst_url");
                    let field = self.link_box(name, self.inst_url, self.inst_url_box);
                    view().flex_1().min_w_0().child(
                        field
                            .h(rem(INST_ROW))
                            .text_xs()
                            .placeholder(|| t!("job.source.inst_url_placeholder")),
                    )
                }),
            )
            .child(self.choose_button(
                || t!("job.source.inst_choose"),
                element_ref(),
                Self::choose_inst_file,
            ))
            .child(info_hint(|| t!("job.source.inst_hint")))
    }

    fn choose_button(self, name: fn() -> String, button_ref: ElementRef, choose: fn(Self)) -> View {
        view_of_width(CHOOSE_BUTTON).flex_row().child(
            button(name)
                .small()
                .grow()
                .icon(Icon::FolderOpen)
                .element_ref(button_ref)
                .disabled(self.job.source_locked)
                .on_press(move || choose(self)),
        )
    }

    /// Takes a picked file back.
    fn unpick_button(
        self,
        name: fn() -> String,
        file: fn(&mut JobModel) -> &mut Option<PathBuf>,
    ) -> Button {
        icon_button(|| Icon::Close, name)
            .xsmall()
            .disabled(self.job.source_locked)
            .on_press(move || {
                self.job.change(|model| {
                    model.form_changed();
                    file(model).take().is_some()
                });
                self.source_error.set(None);
                // The button goes and would take the focus with it.
                self.focus();
            })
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
        .disabled(self.job.source_locked)
        .on_context_menu(move |_: &ContextMenuEvent| {
            if self.job.source_locked.get_untracked() {
                return;
            }
            work::spawn_in(self.job.scope, async move {
                let pasted = clipboard_text().await;
                let link = pasted.split_whitespace().collect::<Vec<_>>().join(" ");
                if link.is_empty() || self.job.source_locked.get_untracked() {
                    return;
                }
                self.typed();
                value.set(link);
                field.focus();
                self.source_error.set(None);
            });
        })
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}
