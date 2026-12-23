use super::*;
use crate::icons::Lucide;

impl JobView {
    pub(super) fn render_status(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.job.run() {
            Run::Idle => self.render_idle(cx),
            Run::Downloading {
                ids,
                what,
                done,
                total,
                cancel,
            } => {
                let cancelling = cancel.is_cancelled();
                v_flex()
                    .gap_4()
                    .child(
                        Label::new(t!("job.downloading.title"))
                            .text_xl()
                            .font_semibold(),
                    )
                    .child(
                        Label::new({
                            let (bytes, unknown) = engine::download_bytes(
                                &self.engine.catalog,
                                ids,
                                &self.job.known_sizes,
                            );
                            if unknown > 0 {
                                t!("job.downloading.body_unknown", count = ids.len())
                            } else {
                                t!(
                                    "job.downloading.body",
                                    count = ids.len(),
                                    size = units::bytes(bytes)
                                )
                            }
                        })
                        .text_color(cx.theme().muted_foreground),
                    )
                    .child(DownloadProgress::new(
                        "job-download",
                        SharedString::from(what.clone()),
                        *done,
                        *total,
                    ))
                    .child(self.render_cancel(cancelling, cx))
                    .into_any_element()
            }
            Run::Running {
                stage,
                fraction,
                steps,
                started,
                cancelling,
                ..
            } => {
                let (stage, fraction, steps, started, cancelling) =
                    (*stage, *fraction, steps.clone(), *started, *cancelling);
                self.render_running(stage, fraction, &steps, started, cancelling, cx)
            }
            Run::Done { result, elapsed } => self.render_done(result, *elapsed, cx),
            Run::Cancelled { after, download } => {
                let body = match (after, download) {
                    (_, true) => t!("job.cancelled.download"),
                    (Some(stage), false) => {
                        t!("job.cancelled.after", step = stage_text::label(*stage))
                    }
                    (None, false) => t!("job.cancelled.before"),
                };
                v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Icon::new(IconName::CircleX)
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                Label::new(t!("job.cancelled.title"))
                                    .text_xl()
                                    .font_semibold(),
                            ),
                    )
                    .child(Label::new(body).text_color(crate::theme::secondary_text(cx)))
                    .into_any_element()
            }
            Run::Failed(error) => {
                let log = self.engine.log_path();
                let detail = error.detail().map(|d| SharedString::from(d.to_string()));
                v_flex()
                    .gap_3()
                    .child(
                        Alert::error("job-error", self.failure.clone())
                            .title(t!("job.failed.title").into_owned()),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("open-sidecar-log")
                                    .icon(IconName::FileText)
                                    .label(t!("common.open_log"))
                                    .on_click(move |_, _, _| {
                                        let _ = open::that_detached(&log);
                                    }),
                            )
                            .when(detail.is_some(), |el| {
                                el.child(
                                    Button::new("toggle-error-detail")
                                        .ghost()
                                        .label(if self.show_detail {
                                            t!("job.failed.hide_detail")
                                        } else {
                                            t!("job.failed.show_detail")
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.show_detail = !this.show_detail;
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
                    .when_some(detail.filter(|_| self.show_detail), |el, detail| {
                        let theme = cx.theme();
                        el.child(
                            div()
                                .id("error-detail")
                                .max_h(rems(20.))
                                .overflow_y_scrollbar()
                                .p_2()
                                .rounded(theme.radius)
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.muted)
                                .font_family(theme.mono_font_family.clone())
                                .text_xs()
                                .child(Label::new(detail)),
                        )
                    })
                    .into_any_element()
            }
        }
    }

    pub(super) fn render_idle(&self, cx: &mut Context<Self>) -> AnyElement {
        let flow = self.render_idle_flow(cx);
        let compute = self.render_compute_card(cx);
        let is_mmo = self.job.mode == JobMode::Mmo;
        let title = if is_mmo {
            t!("job.mmo.idle_title")
        } else {
            t!("job.idle.title")
        };
        let body = if is_mmo {
            t!("job.mmo.idle_body")
        } else {
            t!("job.idle.body")
        };
        let theme = cx.theme();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                Icon::new(IconName::Inbox)
                    .size(rems(2.5))
                    .text_color(theme.muted_foreground),
            )
            .child(Label::new(title).text_lg().font_semibold())
            .child(
                Label::new(body)
                    .text_sm()
                    .text_color(crate::theme::secondary_text(cx)),
            )
            .child(div().pt_2().w_full().max_w(rems(28.)).child(flow))
            .child(compute)
            .into_any_element()
    }

    fn render_idle_flow(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let row = |label: SharedString, badge: SharedString, active: bool| {
            h_flex()
                .justify_between()
                .gap_2()
                .py_1p5()
                .border_t_1()
                .border_color(theme.border)
                .child(
                    Label::new(label)
                        .text_xs()
                        .when(!active, |l| l.text_color(theme.muted_foreground)),
                )
                .child(Tag::secondary().xsmall().child(badge))
        };
        let mut card = v_flex()
            .p_3()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box);
        if self.job.mode == JobMode::Mmo {
            card = card
                .child(
                    h_flex()
                        .justify_between()
                        .pb_2()
                        .child(Label::new(t!("job.flow.title")).text_xs().font_semibold())
                        .child(
                            Label::new(t!("job.flow.mmo_tag"))
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        ),
                )
                .child(row(
                    t!("job.flow.mmo_1").into_owned().into(),
                    t!("job.flow.active").into_owned().into(),
                    true,
                ))
                .child(row(
                    t!("job.flow.mmo_2").into_owned().into(),
                    t!("job.flow.active").into_owned().into(),
                    true,
                ))
                .child(row(
                    t!("job.flow.mmo_3").into_owned().into(),
                    t!("job.flow.only_file").into_owned().into(),
                    true,
                ))
                .child(row(
                    t!("job.flow.mmo_4").into_owned().into(),
                    t!("job.flow.skip").into_owned().into(),
                    false,
                ));
        } else {
            let main_on = self.job.options.effective_main_midi();
            let back_on = self.job.options.effective_backing_midi();
            let tag = match (main_on, back_on) {
                (true, true) => t!("job.flow.tag_both"),
                (true, false) => t!("job.flow.tag_main"),
                (false, true) => t!("job.flow.tag_back"),
                (false, false) => t!("job.flow.tag_stems"),
            };
            card = card
                .child(
                    h_flex()
                        .justify_between()
                        .pb_2()
                        .child(Label::new(t!("job.flow.title")).text_xs().font_semibold())
                        .child(Label::new(tag).text_xs().text_color(theme.muted_foreground)),
                )
                .child(row(
                    t!("job.flow.sep_1").into_owned().into(),
                    t!("job.flow.required").into_owned().into(),
                    true,
                ))
                .child(row(
                    t!("job.flow.sep_2").into_owned().into(),
                    if main_on {
                        t!("job.flow.active")
                    } else {
                        t!("job.flow.skip")
                    }
                    .into_owned()
                    .into(),
                    main_on,
                ))
                .child(row(
                    t!("job.flow.sep_3").into_owned().into(),
                    if back_on {
                        t!("job.flow.active")
                    } else {
                        t!("job.flow.skip")
                    }
                    .into_owned()
                    .into(),
                    back_on,
                ))
                .child(row(
                    t!("job.flow.sep_4").into_owned().into(),
                    t!("job.flow.output").into_owned().into(),
                    true,
                ));
        }
        card.into_any_element()
    }

    pub(super) fn render_cancel(
        &self,
        cancelling: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .gap_3()
            .child(
                Button::new("cancel-job")
                    .label(if cancelling {
                        t!("common.cancelling")
                    } else {
                        t!("common.cancel")
                    })
                    .disabled(cancelling)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            )
            .child(if cancelling {
                Label::new(t!("job.cancelling_note"))
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .into_any_element()
            } else {
                Kbd::label("Esc").into_any_element()
            })
    }

    pub(super) fn render_running(
        &mut self,
        stage: Option<Stage>,
        fraction: f64,
        steps: &JobSteps,
        started: Instant,
        cancelling: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = stage.map(|s| self.job.rotator.for_stage(s));
        let message: SharedString = stage
            .zip(current)
            .and_then(|(s, n)| stage_text::message(s, n))
            .unwrap_or_else(|| t!("job.preparing").into_owned())
            .into();
        let theme = cx.theme();
        let total = steps.len();

        let items = steps.iter().enumerate().map(|(ix, (stage, state))| {
            let label = stage_text::label(stage);
            let muted = theme.muted_foreground;
            let mono = theme.mono_font_family.clone();
            // The first line is as tall as the step's circle, so the text sits beside it.
            let mut line = h_flex().h_6().gap_3().justify_between().text_sm().child(
                div().flex_1().min_w_0().child(match state {
                    StepState::Running { .. } => Label::new(label.clone())
                        .id(("step-label", ix))
                        .font_semibold(),
                    StepState::Done { .. } => Label::new(label.clone()).id(("step-label", ix)),
                    StepState::Pending | StepState::Skipped => Label::new(label.clone())
                        .id(("step-label", ix))
                        .text_color(muted),
                }),
            );
            line = match state {
                StepState::Running { started, .. } => line.child(
                    Label::new(units::elapsed(started.elapsed()))
                        .id(("step-time", ix))
                        .text_xs()
                        .font_family(mono.clone())
                        .text_color(muted),
                ),
                StepState::Done { took } => line.child(
                    Label::new(units::elapsed(took))
                        .id(("step-time", ix))
                        .text_xs()
                        .font_family(mono.clone())
                        .text_color(muted),
                ),
                StepState::Skipped => line.child(
                    Label::new(t!("job.step_skipped"))
                        .id(("step-time", ix))
                        .text_xs()
                        .text_color(muted),
                ),
                StepState::Pending => line,
            };
            let mut body = v_flex().flex_1().min_w_0().gap_2().child(line);
            if let StepState::Running { fraction, .. } = state {
                let bar = Progress::new("job-step-progress")
                    .accessibility_label(label)
                    .value(fraction.map_or(0.0, |f| (f * 100.0) as f32))
                    .loading(fraction.is_none());
                body = body
                    .child(
                        h_flex()
                            .gap_3()
                            .child(div().flex_1().min_w_0().child(bar))
                            .when_some(fraction, |el, f| {
                                el.child(
                                    Label::new(format!("{:.0}%", f * 100.0))
                                        .id(("step-pct", ix))
                                        .text_xs()
                                        .font_family(mono.clone())
                                        .flex_none(),
                                )
                            }),
                    )
                    .child(
                        Label::new(message.clone())
                            .id(("step-msg", ix))
                            .text_sm()
                            .text_color(muted),
                    );
            }
            // gpui-kit's Stepper paints every circle up to the current step in the primary
            // color; finished steps here use the app's green check like everywhere else.
            let is_last = ix + 1 == total;
            let circle = || {
                div()
                    .size_6()
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
            };
            let number = (ix + 1).to_string();
            let indicator = match state {
                StepState::Done { .. } => Icon::new(IconName::CircleCheck)
                    .size(rems(1.5))
                    .text_color(theme.success)
                    .into_any_element(),
                StepState::Running { .. } => circle()
                    .bg(theme.primary)
                    .text_color(theme.primary_foreground)
                    .child(number)
                    .into_any_element(),
                StepState::Pending => circle()
                    .bg(theme.secondary)
                    .text_color(theme.secondary_foreground)
                    .child(number)
                    .into_any_element(),
                StepState::Skipped => circle()
                    .bg(theme.secondary)
                    .text_color(muted)
                    .child(Icon::new(IconName::Dash).small())
                    .into_any_element(),
            };
            let connector = match state {
                StepState::Done { .. } => theme.success,
                _ => theme.border,
            };
            h_flex()
                .items_stretch()
                .gap_3()
                .child(
                    v_flex()
                        .flex_none()
                        .items_center()
                        .child(indicator)
                        .when(!is_last, |col| {
                            col.child(div().w_0p5().flex_1().my_1().bg(connector))
                        }),
                )
                .child(body.when(!is_last, |body| body.pb_5()))
        });

        v_flex()
            .gap_5()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_4()
                            .child(
                                Label::new(t!("job.running_title"))
                                    .text_xl()
                                    .font_semibold(),
                            )
                            .child(
                                Label::new(format!("{:.0}%", fraction * 100.0))
                                    .text_xl()
                                    .font_family(theme.mono_font_family.clone()),
                            ),
                    )
                    .child(
                        Label::new(t!("job.elapsed", time = units::elapsed(started.elapsed())))
                            .text_sm()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(v_flex().id("job-steps").children(items))
            .child(self.render_cancel(cancelling, cx))
            .into_any_element()
    }

    pub(super) fn render_done(
        &self,
        result: &JobResult,
        elapsed: Duration,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let song_dir = result.song_dir.clone();
        // The sidecar sends the summary in every language, so it follows a language switch.
        let language = Language::from_locale(&rust_i18n::locale()).unwrap_or(Language::En);
        let fact = |key: &'static str, label: SharedString, value: SharedString| {
            v_flex()
                .gap_0p5()
                .min_w(rems(7.))
                .child(
                    Label::new(label)
                        .id((key, 0usize))
                        .text_xs()
                        .text_color(theme.muted_foreground),
                )
                .child(
                    Label::new(value)
                        .id((key, 1usize))
                        .text_lg()
                        .font_semibold(),
                )
        };
        let harmony: SharedString = if result.backing_voices == 0 {
            t!("job.done.no_harmony").into_owned().into()
        } else {
            result.backing_voices.to_string().into()
        };
        let has_facts = result.mode == JobMode::Separate && !result.bpm.is_empty();
        v_flex()
            .gap_5()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::new(IconName::CircleCheck).text_color(theme.success))
                            .child(
                                Label::new(t!("job.done.title"))
                                    .text_sm()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                Label::new(t!("job.done.took", time = units::elapsed(elapsed)))
                                    .text_sm()
                                    .text_color(theme.muted_foreground),
                            )
                            .when(result.reused_stems, |el| {
                                el.child(
                                    Tag::secondary()
                                        .small()
                                        .child(t!("job.done.reused").into_owned()),
                                )
                            }),
                    )
                    .child(Label::new(result.song.clone()).text_xl().font_semibold()),
            )
            .when(has_facts, |el| {
                el.child(
                    h_flex()
                        .gap_8()
                        .flex_wrap()
                        .child(fact(
                            "fact-bpm",
                            t!("job.done.bpm").into_owned().into(),
                            result.bpm.clone().into(),
                        ))
                        .child(fact(
                            "fact-key",
                            t!("job.done.key").into_owned().into(),
                            result.key.get(language).to_owned().into(),
                        ))
                        .child(fact(
                            "fact-harmony",
                            t!("job.done.harmony").into_owned().into(),
                            harmony,
                        ))
                        .child(fact(
                            "fact-lead-in",
                            t!("job.done.lead_in").into_owned().into(),
                            format!("{:.2} s", result.pad_sec).into(),
                        )),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .justify_between()
                    .child(
                        Button::new("open-song-folder")
                            .primary()
                            .icon(IconName::FolderOpen)
                            .label(t!("job.done.open_folder"))
                            .on_click(move |_, _, _| {
                                let _ = open::that_detached(&song_dir);
                            }),
                    )
                    .child(
                        Button::new("delete-song")
                            .ghost()
                            .text_color(theme.danger)
                            .icon(Icon::new(Lucide::Trash))
                            .label(t!("job.delete.button"))
                            .loading(self.job.is_deleting())
                            .disabled(self.job.is_deleting())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm_delete_song(window, cx)
                            })),
                    ),
            )
            .children(self.player.clone())
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(t!("job.done.summary")))
                    .child(
                        div()
                            .p_4()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .child(TextView::markdown(
                                // Keyed by language: the parsed Markdown is cached per id.
                                ("job-summary", language as usize),
                                result.summary_md.get(language).to_owned(),
                            )),
                    ),
            )
            .into_any_element()
    }
}
