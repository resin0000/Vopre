use super::*;

impl ModelsView {
    pub(super) fn render_top(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let installed = self.library.installed.len();
        h_flex()
            .flex_none()
            .gap_3()
            .child(
                Button::new("models-back")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowLeft)
                    .label(t!("models.back"))
                    .tooltip("Esc")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ModelsEvent::Back))),
            )
            .child(Label::new(t!("models.title")).text_lg().font_semibold())
            .child(
                Label::new(t!(
                    "models.count",
                    installed = installed,
                    total = self.library.rows.len()
                ))
                .text_sm()
                .text_color(theme.muted_foreground),
            )
    }

    pub(super) fn render_filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let step_ix = StepFilter::ALL
            .iter()
            .position(|s| *s == self.library.filter.step);
        h_flex()
            .flex_none()
            .flex_wrap()
            .gap_4()
            .child(
                div().w(rems(20.)).child(
                    Input::new(&self.search)
                        .small()
                        .prefix(Icon::new(IconName::Search).small())
                        .cleanable(true)
                        .aria_label(t!("models.search_label")),
                ),
            )
            .child(
                RadioGroup::horizontal("models-step")
                    .children([
                        t!("models.step.all").into_owned(),
                        t!("models.step.vocals").into_owned(),
                        t!("models.step.karaoke").into_owned(),
                        t!("models.step.dereverb").into_owned(),
                        t!("models.step.other").into_owned(),
                    ])
                    .selected_index(step_ix)
                    .on_change(cx.listener(|this, ix: &usize, _, cx| {
                        this.set_step(StepFilter::ALL[*ix], cx);
                    })),
            )
            .child(
                Checkbox::new("models-installed-only")
                    .label(t!("models.installed_only").into_owned())
                    .checked(self.library.filter.installed_only)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        this.library.filter.installed_only = *v;
                        this.apply_filter(cx);
                    })),
            )
    }

    pub(super) fn render_header_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let active_fg = theme.foreground;
        let muted_fg = theme.muted_foreground;
        let head = |key: &'static str, text: SharedString, by: SortBy| {
            let active = self.library.sort.is_some_and(|(cur, _)| cur == by);
            let arrow = match self.library.sort {
                Some((cur, true)) if cur == by => " ↓",
                Some((cur, false)) if cur == by => " ↑",
                _ => "",
            };
            div()
                .id(SharedString::from(format!("models-head:{key}")))
                .cursor_pointer()
                .flex()
                .items_center()
                .child(
                    Label::new(SharedString::from(format!("{text}{arrow}")))
                        .text_xs()
                        .font_semibold()
                        .text_color(if active { active_fg } else { muted_fg }),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_sort(by, cx)))
        };
        h_flex()
            .flex_none()
            .h(rems(2.25))
            .px_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .child(div().w(rems(COL_CHECK)).flex_none())
            .child(div().flex_1().min_w_0().child(head(
                "name",
                t!("models.col.name").into_owned().into(),
                SortBy::Name,
            )))
            .child(
                h_flex()
                    .w(rems(COL_ARCH))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .child(head(
                        "arch",
                        t!("models.col.arch").into_owned().into(),
                        SortBy::Arch,
                    )),
            )
            .child(div().w(rems(COL_STEMS)).flex_none().child(head(
                "stems",
                t!("models.col.stems").into_owned().into(),
                SortBy::Stems,
            )))
            .child(div().w(rems(COL_SDR)).flex_none().child(head(
                "sdr",
                t!("models.col.sdr").into_owned().into(),
                SortBy::Sdr,
            )))
            .child(div().w(rems(COL_SIZE)).flex_none().child(head(
                "size",
                t!("models.col.size").into_owned().into(),
                SortBy::Size,
            )))
            .child(div().w(rems(COL_STATUS)).flex_none().child(head(
                "status",
                t!("models.col.status").into_owned().into(),
                SortBy::Status,
            )))
            .child(div().w(rems(COL_ACTION)).flex_none())
    }

    pub(super) fn render_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        range
            .filter_map(|ix| self.library.visible.get(ix).copied())
            .map(|row_ix| self.render_row(row_ix, cx))
            .collect()
    }

    pub(super) fn render_row(&self, row_ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let row = &self.library.rows[row_ix];
        let id = SharedString::from(row.id.clone());
        let name = SharedString::from(row.name.clone());
        let installed = self.library.installed.contains(id.as_ref());
        let selected = self.library.selected.contains(id.as_ref());
        let downloading = self.library.download.as_ref();
        let is_current = downloading.is_some_and(|d| d.current.as_deref() == Some(id.as_ref()));
        let is_queued = downloading.is_some_and(|d| d.queue.iter().any(|q| q == id.as_ref()));
        let can_modify = self.can_modify(cx);
        // Labels take their a11y id from the call site, and every row shares these, so key them.
        let lid = |col: &str| SharedString::from(format!("model-{col}:{id}"));

        let size: AnyElement = match self.library.sizes.get(id.as_ref()) {
            Some(Size::Known(b)) => Label::new(units::bytes(*b))
                .id(lid("size"))
                .text_sm()
                .font_family(theme.mono_font_family.clone())
                .into_any_element(),
            Some(Size::Unknown) => Label::new(t!("models.size.unknown"))
                .id(lid("size"))
                .text_sm()
                .text_color(muted)
                .into_any_element(),
            _ => Skeleton::new()
                .w(rems(3.5))
                .h(rems(0.75))
                .into_any_element(),
        };
        let sdr: AnyElement = match row.sdr {
            Some(v) => Label::new(format!("{v:.2} dB"))
                .id(lid("sdr"))
                .text_sm()
                .font_family(theme.mono_font_family.clone())
                .into_any_element(),
            None => Label::new("—")
                .id(lid("sdr"))
                .text_sm()
                .text_color(muted)
                .into_any_element(),
        };
        let status: AnyElement = if installed {
            h_flex()
                .gap_1()
                .child(
                    Icon::new(IconName::CircleCheck)
                        .small()
                        .text_color(theme.success),
                )
                .child(
                    Label::new(t!("models.status.installed"))
                        .id(lid("status"))
                        .text_sm(),
                )
                .into_any_element()
        } else if is_current {
            h_flex()
                .gap_1()
                .child(Spinner::new().small())
                .child(
                    Label::new(t!("models.status.downloading"))
                        .id(lid("status"))
                        .text_sm(),
                )
                .into_any_element()
        } else if self.library.failed.contains_key(id.as_ref()) {
            h_flex()
                .gap_1()
                .child(
                    Icon::new(IconName::CircleX)
                        .small()
                        .text_color(theme.danger),
                )
                .child(
                    Label::new(t!("models.status.failed"))
                        .id(lid("status"))
                        .text_sm()
                        .text_color(theme.danger),
                )
                .into_any_element()
        } else if is_queued {
            Label::new(t!("models.status.queued"))
                .id(lid("status"))
                .text_sm()
                .text_color(muted)
                .into_any_element()
        } else {
            Label::new(t!("models.status.not_installed"))
                .id(lid("status"))
                .text_sm()
                .text_color(muted)
                .into_any_element()
        };
        let action: AnyElement = if installed {
            let deleting = self.library.deleting.as_deref() == Some(id.as_ref());
            Button::new(SharedString::from(format!("delete-model:{id}")))
                .ghost()
                .xsmall()
                .label(t!("models.delete.button"))
                .when_some(self.blocked_reason(cx), |b, reason| b.tooltip(reason))
                .loading(deleting)
                .disabled(!can_modify)
                .on_click(cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| this.confirm_delete(id.clone(), window, cx)
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        h_flex()
            .id(SharedString::from(format!("model-row:{id}")))
            .w_full()
            .h(rems(2.75))
            .px_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .when(selected, |el| el.bg(theme.accent))
            .child(
                div().w(rems(COL_CHECK)).flex_none().child(
                    Checkbox::new(SharedString::from(format!("select-model:{id}")))
                        .accessibility_label(name.clone())
                        .checked(selected || installed)
                        .disabled(installed || downloading.is_some())
                        .on_change(cx.listener({
                            let id = id.clone();
                            move |this, v: &bool, _, cx| this.toggle(&id, *v, cx)
                        })),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(
                        crate::theme::full_text_on_hover(
                            div().min_w_0().overflow_hidden(),
                            lid("name-hover"),
                            name.clone(),
                        )
                        .child(
                            Label::new(name.clone())
                                .id(lid("name"))
                                .text_sm()
                                .truncate(),
                        ),
                    )
                    .children(row.presets.iter().map(|p| {
                        Tag::secondary()
                            .small()
                            .outline()
                            .flex_none()
                            .child(preset_label(*p))
                    })),
            )
            .child(
                h_flex()
                    .w(rems(COL_ARCH))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .child(
                        Tag::secondary()
                            .small()
                            .outline()
                            .flex_none()
                            .child(row.arch.clone()),
                    ),
            )
            .child({
                let stems: Vec<&str> = row
                    .stems
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                let extra = stems.len().saturating_sub(2);
                let all_stems = stems.join(", ");
                let cell = h_flex()
                    .w(rems(COL_STEMS))
                    .flex_none()
                    .gap_1()
                    .overflow_hidden()
                    .children(stems.into_iter().take(2).map(|stem| {
                        Tag::secondary()
                            .small()
                            .outline()
                            .flex_none()
                            .child(stem.to_string())
                    }))
                    .when(extra > 0, |el| {
                        el.child(
                            Tag::secondary()
                                .small()
                                .outline()
                                .flex_none()
                                .child(format!("+{extra}")),
                        )
                    });
                // Only two stems fit: hovering the cell lists all of them.
                if extra > 0 {
                    crate::theme::full_text_on_hover(cell, lid("stems"), all_stems)
                        .into_any_element()
                } else {
                    cell.into_any_element()
                }
            })
            .child(div().w(rems(COL_SDR)).flex_none().child(sdr))
            .child(div().w(rems(COL_SIZE)).flex_none().child(size))
            .child(div().w(rems(COL_STATUS)).flex_none().child(status))
            .child(div().w(rems(COL_ACTION)).flex_none().child(action))
            .into_any_element()
    }

    pub(super) fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        if self.library.rows.is_empty() || self.library.visible.is_empty() {
            let (title, body) = if self.library.rows.is_empty() {
                (t!("models.empty.title"), t!("models.empty.body"))
            } else {
                (t!("models.no_match.title"), t!("models.no_match.body"))
            };
            return v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .gap_2()
                .child(
                    Icon::new(IconName::HardDrive)
                        .size(rems(2.5))
                        .text_color(theme.muted_foreground),
                )
                .child(Label::new(title).text_lg().font_semibold())
                .child(
                    Label::new(body)
                        .text_sm()
                        .text_color(theme.muted_foreground),
                )
                .when(!self.library.filter.is_default(), |el| {
                    el.child(
                        Button::new("models-clear-filters")
                            .small()
                            .label(t!("models.clear_filters"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.clear_filters(window, cx)),
                            ),
                    )
                })
                .into_any_element();
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                uniform_list(
                    "models-list",
                    self.library.visible.len(),
                    cx.processor(|this, range: Range<usize>, _, cx| this.render_rows(range, cx)),
                )
                .track_scroll(&self.scroll)
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .w(Scrollbar::width())
                    .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
            )
            .into_any_element()
    }

    pub(super) fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let notice = self.notice.as_ref().map(|n| match n {
            Notice::Error { title, detail } => Alert::error("models-notice", detail.clone())
                .title(title.clone())
                .into_any_element(),
            Notice::Info(text) => Alert::info("models-notice", text.clone()).into_any_element(),
        });

        let body: AnyElement = if let Some(d) = &self.library.download {
            let cancelling = d.cancel.is_cancelled();
            let total = d.queue.len();
            let amount = match d.total_bytes {
                Some(bytes) => t!(
                    "models.download.progress_bytes",
                    done = d.processed.min(total),
                    total = total,
                    received = units::bytes(d.tally.done().min(bytes)),
                    size = units::bytes(bytes)
                ),
                None => t!(
                    "models.download.progress",
                    done = d.processed.min(total),
                    total = total
                ),
            };
            let fraction = overall_fraction(&d.tally, d.total_bytes, d.processed, total);
            let (file_done, file_total) = d.tally.file();
            let current = d
                .current
                .as_deref()
                .map(|id| SharedString::from(self.library.display_name(id).to_string()))
                .unwrap_or_default();
            h_flex()
                .gap_4()
                .items_end()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .gap_3()
                                        .child(
                                            Label::new(t!("models.download.title"))
                                                .text_sm()
                                                .font_semibold(),
                                        )
                                        .child(Label::new(amount).text_sm().text_color(muted)),
                                )
                                .child(
                                    Progress::new("models-overall")
                                        .value((fraction * 100.0) as f32),
                                ),
                        )
                        .when(d.current.is_some(), |el| {
                            el.child(DownloadProgress::new(
                                "models-file",
                                current,
                                file_done,
                                file_total,
                            ))
                        }),
                )
                .child(
                    Button::new("models-cancel-download")
                        .label(if cancelling {
                            t!("common.cancelling")
                        } else {
                            t!("common.cancel")
                        })
                        .disabled(cancelling)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_download(cx))),
                )
                .into_any_element()
        } else {
            let total = selection_total(&self.library.selected, &self.library.sizes);
            let summary: SharedString = if total.count == 0 {
                t!("models.selection.none").into_owned().into()
            } else if total.unknown == 0 {
                t!(
                    "models.selection.summary",
                    count = total.count,
                    size = units::bytes(total.bytes)
                )
                .into_owned()
                .into()
            } else if total.unknown == total.count {
                t!("models.selection.summary_unknown", count = total.count)
                    .into_owned()
                    .into()
            } else {
                t!(
                    "models.selection.summary_partial",
                    count = total.count,
                    size = units::bytes(total.bytes),
                    unknown = total.unknown
                )
                .into_owned()
                .into()
            };
            let reason = self.blocked_reason(cx);
            let can = self.can_modify(cx) && total.count > 0;
            h_flex()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            Label::new(summary)
                                .text_sm()
                                .when(total.count == 0, |l| l.text_color(muted)),
                        )
                        .when_some(reason, |el, reason| {
                            el.child(
                                h_flex()
                                    .gap_1()
                                    .child(Icon::new(IconName::Info).small().text_color(muted))
                                    .child(Label::new(reason).text_xs().text_color(muted)),
                            )
                        }),
                )
                .when(total.count > 0, |el| {
                    el.child(
                        Button::new("models-clear-selection")
                            .ghost()
                            .label(t!("models.selection.clear"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library.selected.clear();
                                cx.notify();
                            })),
                    )
                })
                .child(
                    Button::new("models-download")
                        .primary()
                        .icon(IconName::ArrowDown)
                        .label(t!("models.download.button"))
                        .disabled(!can)
                        .on_click(cx.listener(|this, _, _, cx| this.start_download(cx))),
                )
                .into_any_element()
        };

        v_flex()
            .flex_none()
            .gap_3()
            .px_6()
            .py_4()
            .border_t_1()
            .border_color(theme.border)
            .children(notice)
            .child(body)
    }
}
