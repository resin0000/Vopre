//! Source picker (local file, YouTube URL, or already-processed song + optional official
//! instrumental), shared by both the 3-stem separation tab and the MMO tab.

use super::*;

impl JobView {
    pub(super) fn render_inst_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let busy = self.is_busy();
        let inst_name: SharedString = match &self.inst_file {
            Some(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string())
                .into(),
            None => t!("job.source.inst_none").into(),
        };
        h_flex()
            .gap_2()
            .items_center()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .overflow_hidden()
                    .child(
                        crate::theme::full_text_on_hover(
                            div().min_w_0(),
                            "inst-file-hover",
                            self.inst_file
                                .as_ref()
                                .map(|p| SharedString::from(p.display().to_string()))
                                .unwrap_or_else(|| inst_name.clone()),
                        )
                        .child(
                            Label::new(inst_name)
                                .id("inst-file-label")
                                .text_xs()
                                .when(self.inst_file.is_none(), |l| l.text_color(muted_fg)),
                        ),
                    )
                    .when(self.inst_file.is_none(), |el| {
                        el.child(crate::theme::info_hint(
                            "inst-file-hint",
                            t!("job.source.inst_hint"),
                            cx,
                        ))
                    }),
            )
            .when(self.inst_file.is_some(), |el| {
                el.child(
                    Button::new("clear-inst-file")
                        .xsmall()
                        .label(t!("job.source.inst_clear"))
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.inst_file = None;
                            cx.notify();
                        })),
                )
            })
            .child(
                Button::new("choose-inst-file")
                    .xsmall()
                    .icon(IconName::FolderOpen)
                    .label(t!("job.source.inst_choose"))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.choose_inst_file(window, cx))),
            )
            .into_any_element()
    }

    pub(super) fn render_source(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted_fg = cx.theme().muted_foreground;
        let danger_fg = cx.theme().danger;
        let busy = self.is_busy();
        let selected = SourceKind::ALL.iter().position(|k| *k == self.source_kind);
        let body: AnyElement = match self.source_kind {
            SourceKind::File => {
                let name: SharedString = match &self.file {
                    Some(path) => path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string())
                        .into(),
                    None => t!("job.source.no_file").into_owned().into(),
                };
                v_flex()
                    .gap_2()
                    .child(
                        // Same height as the link box and the song list, so switching the
                        // source doesn't nudge everything below it.
                        h_flex()
                            .h_8()
                            .items_center()
                            .gap_2()
                            .child(
                                crate::theme::full_text_on_hover(
                                    div().flex_1().min_w_0().overflow_hidden(),
                                    "source-file-hover",
                                    self.file
                                        .as_ref()
                                        .map(|p| SharedString::from(p.display().to_string()))
                                        .unwrap_or_else(|| name.clone()),
                                )
                                .child(
                                    Label::new(name)
                                        .text_sm()
                                        .when(self.file.is_none(), |l| l.text_color(muted_fg)),
                                ),
                            )
                            .child(
                                Button::new("choose-file")
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .label(t!("job.source.choose"))
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.choose_file(window, cx)
                                    })),
                            ),
                    )
                    .child(self.render_inst_row(cx))
                    .into_any_element()
            }
            SourceKind::Url => v_flex()
                .gap_2()
                .child(
                    // Right-click pastes straight away, as in a terminal, instead of opening
                    // the Cut/Copy/Paste menu. The box holds one link, so the pasted one
                    // replaces whatever is there.
                    div()
                        .capture_any_mouse_down(cx.listener(
                            |this, ev: &MouseDownEvent, window, cx| {
                                if ev.button != MouseButton::Right || this.is_busy() {
                                    return;
                                }
                                cx.stop_propagation();
                                let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
                                else {
                                    return;
                                };
                                let link = text.split_whitespace().collect::<Vec<_>>().join(" ");
                                if link.is_empty() {
                                    return;
                                }
                                this.url.update(cx, |s, cx| {
                                    s.set_value(link, window, cx);
                                    s.focus(window, cx);
                                });
                                this.source_error = None;
                                cx.notify();
                            },
                        ))
                        .child(
                            Input::new(&self.url)
                                .disabled(busy)
                                .aria_label(t!("job.source.url")),
                        ),
                )
                .child(self.render_inst_row(cx))
                .into_any_element(),
            SourceKind::Song => {
                let inner: AnyElement = match &self.songs {
                    Songs::Loading => h_flex()
                        .gap_2()
                        .child(Spinner::new().small())
                        .child(Label::new(t!("job.songs.loading")).text_sm())
                        .into_any_element(),
                    Songs::Failed(err) => {
                        Label::new(t!("job.songs.failed", error = err.to_string()))
                            .text_sm()
                            .text_color(danger_fg)
                            .into_any_element()
                    }
                    Songs::Loaded(songs) if songs.is_empty() => Label::new(t!("job.songs.empty"))
                        .text_sm()
                        .text_color(muted_fg)
                        .into_any_element(),
                    Songs::Loaded(_) => div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            Select::new(&self.song_select)
                                .disabled(busy)
                                .placeholder(t!("job.songs.choose").into_owned()),
                        )
                        .into_any_element(),
                };
                h_flex()
                    .min_h_8()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(inner))
                    .child(
                        Button::new("refresh-songs")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .tooltip(t!("job.songs.refresh"))
                            .disabled(busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.load_songs(window, cx)),
                            ),
                    )
                    .into_any_element()
            }
        };
        let hint = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t!("job.source.file"),
            t!("job.source.file_hint"),
            t!("job.source.url"),
            t!("job.source.url_hint"),
            t!("job.source.song"),
            t!("job.source.song_hint"),
        );
        v_flex()
            .gap_2()
            .child(crate::theme::with_hint(
                section_title(t!("job.source.title")),
                "source-hint",
                hint,
                cx,
            ))
            .child(
                RadioGroup::horizontal("source-kind")
                    .children([
                        t!("job.source.file").into_owned(),
                        t!("job.source.url").into_owned(),
                        t!("job.source.song").into_owned(),
                    ])
                    .selected_index(selected)
                    .disabled(busy)
                    .on_change(cx.listener(|this, ix: &usize, _, cx| {
                        this.source_kind = SourceKind::ALL[*ix];
                        this.source_error = None;
                        cx.notify();
                    })),
            )
            .child(body)
            .when_some(self.source_error.clone(), |el, err| {
                el.child(Label::new(err).text_xs().text_color(danger_fg))
            })
    }
}
