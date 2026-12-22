//! Collapsible "Vocal to MIDI" card (master checkbox, Main/Backing sub-toggles and a drawer with
//! de-reverb / harmony / quantize), the BPM card (also used for project files without MIDI), the
//! collapsible lyrics card (also works without MIDI), and the export box.

use super::*;

impl JobView {
    pub(super) fn render_midi_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (radius, border, group_box, muted_fg) = {
            let theme = cx.theme();
            (
                theme.radius,
                theme.border,
                theme.group_box,
                theme.muted_foreground,
            )
        };
        let busy = self.is_busy();
        let o = &self.job.options;
        let master_on = o.midi_enabled;
        let main_on = o.effective_main_midi();
        let back_on = o.effective_backing_midi();
        let any_midi = o.any_midi();
        let open = self.show_midi_drawer;

        v_flex()
            .gap_2p5()
            .p_3()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(group_box)
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(
                        Checkbox::new("midi-master-enabled")
                            .label(t!("job.midi.master").into_owned())
                            .checked(master_on)
                            .disabled(busy)
                            .on_change(cx.listener(|this, v: &bool, _, cx| {
                                let v = *v;
                                this.update_options(cx, |o| {
                                    o.midi_enabled = v;
                                    if v && !o.run_main_midi && !o.run_backing_midi {
                                        o.run_main_midi = true;
                                        o.run_backing_midi = true;
                                    }
                                });
                            })),
                    )
                    .child(
                        Button::new("toggle-midi-drawer")
                            .ghost()
                            .xsmall()
                            .icon(if open {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .tooltip(t!("job.midi.drawer_tooltip"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_midi_drawer = !this.show_midi_drawer;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                v_flex()
                    .ml_2()
                    .pl_3()
                    .gap_2()
                    .border_l_1()
                    .border_color(border)
                    .child(crate::theme::with_hint(
                        Checkbox::new("midi-main-enabled")
                            .label(t!("job.midi.main_sub").into_owned())
                            .checked(o.run_main_midi)
                            .disabled(busy || !master_on)
                            .on_change(cx.listener(|this, v: &bool, _, cx| {
                                let v = *v;
                                this.update_options(cx, |o| o.run_main_midi = v);
                            })),
                        "midi-main-hint",
                        t!("job.midi.main_sub_hint"),
                        cx,
                    ))
                    .child(
                        Checkbox::new("midi-backing-enabled")
                            .label(t!("job.midi.backing_sub").into_owned())
                            .checked(o.run_backing_midi)
                            .disabled(busy || !master_on)
                            .on_change(cx.listener(|this, v: &bool, _, cx| {
                                let v = *v;
                                this.update_options(cx, |o| o.run_backing_midi = v);
                            })),
                    ),
            )
            .when(open, |el| {
                let show_dereverb = !o.is_manual() && main_on;
                let harmony_divider = show_dereverb;
                let quantize_divider = show_dereverb || back_on;
                el.child(
                    v_flex()
                        .pt_2p5()
                        .gap_3()
                        .border_t_1()
                        .border_color(border)
                        .when(show_dereverb, |drawer| {
                            drawer.child(self.render_auto_dereverb(cx))
                        })
                        .when(any_midi, |drawer| {
                            drawer
                                .when(back_on, |d| {
                                    d.child(self.render_harmony_controls(harmony_divider, cx))
                                })
                                .child(self.render_quantize(quantize_divider, cx))
                        })
                        .when(!any_midi, |drawer| {
                            drawer.child(
                                Label::new(t!("job.midi.disabled_hint"))
                                    .text_xs()
                                    .text_color(muted_fg),
                            )
                        }),
                )
            })
    }

    /// BPM on its own: project files use it even when no MIDI is made.
    pub(super) fn render_bpm_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (radius, border, group_box) = {
            let theme = cx.theme();
            (theme.radius, theme.border, theme.group_box)
        };
        let busy = self.is_busy();
        h_flex()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(group_box)
            .child(
                crate::theme::with_hint(
                    Label::new(t!("job.bpm.label")).text_sm(),
                    "bpm-hint",
                    t!("job.bpm.tooltip"),
                    cx,
                )
                .flex_none(),
            )
            .child(
                div()
                    .w(rems(8.5))
                    .child(NumberInput::new(&self.bpm).small().disabled(busy)),
            )
            .child(
                Label::new(t!("job.bpm.hint"))
                    .text_xs()
                    .text_color(crate::theme::secondary_text(cx)),
            )
    }

    /// Lyrics card: a checkbox (off by default) and a drawer with the language, romanization and
    /// the pasted lyrics. Works without MIDI too (then the lyrics are only saved as text).
    pub(super) fn render_lyric_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (radius, border, group_box) = {
            let theme = cx.theme();
            (theme.radius, theme.border, theme.group_box)
        };
        let busy = self.is_busy();
        let o = &self.job.options;
        let on = o.lyric_enabled;
        let open = self.show_lyric_drawer;
        let text_only = on && !o.effective_main_midi();
        let lang_group = ButtonGroup::new("lyric-lang")
            .small()
            .w_full()
            .disabled(busy || !on)
            .children(LyricLanguage::ALL.into_iter().map(|lang| {
                let (id, label) = match lang {
                    LyricLanguage::Ja => ("lyric-ja", t!("job.lyric.ja")),
                    LyricLanguage::Zh => ("lyric-zh", t!("job.lyric.zh")),
                };
                segment(id, label, lang == o.lyric_language)
            }))
            .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                if let Some(lang) = picked.first().and_then(|ix| LyricLanguage::ALL.get(*ix)) {
                    let lang = *lang;
                    this.update_options(cx, |o| o.lyric_language = lang);
                }
            }));

        v_flex()
            .gap_2p5()
            .p_3()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(group_box)
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(crate::theme::with_hint(
                        Checkbox::new("lyric-enabled")
                            .label(t!("job.lyric.enable").into_owned())
                            .checked(on)
                            .disabled(busy)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                let checked = *checked;
                                if checked {
                                    this.show_lyric_drawer = true;
                                }
                                this.update_options(cx, |o| o.lyric_enabled = checked);
                            })),
                        "lyric-hint",
                        t!("job.lyric.hint"),
                        cx,
                    ))
                    .child(
                        Button::new("toggle-lyric-drawer")
                            .ghost()
                            .xsmall()
                            .icon(if open {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .tooltip(t!("job.lyric.drawer_tooltip"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_lyric_drawer = !this.show_lyric_drawer;
                                cx.notify();
                            })),
                    ),
            )
            .when(open, |el| {
                el.child(
                    v_flex()
                        .pt_2p5()
                        .gap_2p5()
                        .border_t_1()
                        .border_color(border)
                        .when(text_only, |d| {
                            d.child(
                                Label::new(t!("job.lyric.text_only"))
                                    .text_xs()
                                    .text_color(crate::theme::secondary_text(cx)),
                            )
                        })
                        .child(lang_group)
                        .child(
                            Checkbox::new("lyric-romanization")
                                .label(t!("job.lyric.romanization").into_owned())
                                .checked(o.lyric_romanization)
                                .disabled(busy || !on)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    let checked = *checked;
                                    this.update_options(cx, |o| o.lyric_romanization = checked);
                                })),
                        )
                        .child(
                            Textarea::new(&self.lyric_text)
                                .small()
                                .disabled(busy || !on)
                                .aria_label(t!("job.lyric.title")),
                        ),
                )
            })
    }

    pub(super) fn render_storage_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let (radius, border, group_box) = {
            let theme = cx.theme();
            (theme.radius, theme.border, theme.group_box)
        };
        div()
            .px_3()
            .py_2()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(group_box)
            .child(self.render_output_dir_picker(cx))
            .into_any_element()
    }

    fn render_auto_dereverb(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.is_busy();
        let level = self.job.options.dereverb_level;
        let muted = crate::theme::secondary_text(cx);
        v_flex()
            .gap_1p5()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Label::new(t!("job.dereverb.title"))
                            .text_xs()
                            .font_semibold(),
                    )
                    .child(
                        Label::new(t!("job.dereverb.only_midi"))
                            .text_xs()
                            .text_color(muted),
                    ),
            )
            .child(
                ButtonGroup::new("dereverb-level")
                    .small()
                    .w_full()
                    .disabled(busy)
                    .children(DereverbLevel::ALL.into_iter().map(|l| {
                        let (id, label, hint) = match l {
                            DereverbLevel::Off => (
                                "dereverb-off",
                                t!("job.dereverb.off"),
                                t!("job.sep.dereverb_off_hint"),
                            ),
                            DereverbLevel::Balanced => (
                                "dereverb-balanced",
                                t!("job.dereverb.balanced"),
                                t!("job.dereverb.balanced_hint"),
                            ),
                            DereverbLevel::Heavy => (
                                "dereverb-heavy",
                                t!("job.dereverb.heavy"),
                                t!("job.dereverb.heavy_hint"),
                            ),
                        };
                        segment(id, label, l == level).tooltip(hint)
                    }))
                    .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        if let Some(level) =
                            picked.first().and_then(|ix| DereverbLevel::ALL.get(*ix))
                        {
                            let level = *level;
                            this.update_options(cx, |o| o.dereverb_level = level);
                        }
                    })),
            )
    }

    fn render_harmony_controls(
        &self,
        show_divider: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let o = &self.job.options;
        let voices_text: SharedString = if o.auto_harmony {
            t!("job.harmony.auto_value").into_owned().into()
        } else {
            o.harmony_voices.to_string().into()
        };
        v_flex()
            .gap_2()
            .when(show_divider, |el| {
                el.pt_2().border_t_1().border_color(theme.border)
            })
            .child(
                Switch::new("auto-harmony")
                    .label(t!("job.harmony.auto").into_owned())
                    .checked(o.auto_harmony)
                    .disabled(busy)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.update_options(cx, |o| o.auto_harmony = checked);
                    })),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(Label::new(t!("job.harmony.voices")).text_sm().flex_none())
                    .child(
                        div().flex_1().min_w_0().child(
                            Slider::new(&self.voices)
                                .disabled(busy || o.auto_harmony)
                                .accessibility_label(t!("job.harmony.voices").into_owned()),
                        ),
                    )
                    .child(
                        div().w(rems(3.5)).flex_none().child(
                            Label::new(voices_text)
                                .id("job-voices-value")
                                .text_sm()
                                .text_color(theme.muted_foreground),
                        ),
                    ),
            )
    }

    fn render_quantize(&self, show_divider: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let o = &self.job.options;
        let quantize_text: SharedString = if o.quantize <= 0.0 {
            t!("job.quantize.off").into_owned().into()
        } else {
            format!("{:.1}", o.quantize).into()
        };
        let q_disabled = busy || o.quantize <= 0.0;
        // The mode buttons are disabled while quantizing is off, and disabled buttons show no
        // tooltip, so every mode is described next to the strength label instead.
        let quantize_hint = format!(
            "{}\n\n{}: {}\n{}: {}",
            t!("job.quantize.default_hint"),
            t!("job.quantize.smart"),
            t!("job.quantize.smart_hint"),
            t!("job.quantize.soft"),
            t!("job.quantize.soft_hint"),
        );
        let row = |label: SharedString, control: ButtonGroup| {
            h_flex()
                .gap_3()
                .child(
                    div()
                        .w(rems(4.5))
                        .flex_none()
                        .child(Label::new(label).text_sm()),
                )
                .child(div().flex_1().min_w_0().child(control))
        };

        v_flex()
            .gap_2p5()
            .when(show_divider, |el| {
                el.pt_2().border_t_1().border_color(theme.border)
            })
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        crate::theme::with_hint(
                            Label::new(t!("job.quantize.label")).text_sm(),
                            "quantize-hint",
                            quantize_hint,
                            cx,
                        )
                        .flex_none(),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Slider::new(&self.quantize)
                                .disabled(busy)
                                .accessibility_label(t!("job.quantize.label").into_owned()),
                        ),
                    )
                    .child(
                        div().w(rems(3.5)).flex_none().child(
                            Label::new(quantize_text)
                                .id("job-quantize-value")
                                .text_sm()
                                .text_color(theme.muted_foreground),
                        ),
                    ),
            )
            .child(row(
                t!("job.quantize.mode").into_owned().into(),
                ButtonGroup::new("quantize-mode")
                    .small()
                    .w_full()
                    .disabled(q_disabled)
                    .children(QuantizeMode::ALL.into_iter().map(|m| {
                        let (id, label) = match m {
                            QuantizeMode::Smart => ("smart", t!("job.quantize.smart")),
                            QuantizeMode::Soft => ("soft", t!("job.quantize.soft")),
                        };
                        segment(format!("quantize-mode-{id}"), label, m == o.quantize_mode)
                    }))
                    .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        if let Some(m) = picked.first().and_then(|ix| QuantizeMode::ALL.get(*ix)) {
                            let m = *m;
                            this.update_options(cx, |o| o.quantize_mode = m);
                        }
                    })),
            ))
            .child(row(
                t!("job.quantize.grid").into_owned().into(),
                ButtonGroup::new("quantize-grid")
                    .small()
                    .w_full()
                    .disabled(q_disabled)
                    .children(QuantizeGrid::ALL.into_iter().map(|g| {
                        let label = format!("1/{}", g.per_beat() * 4);
                        segment(
                            format!("quantize-grid-{}", g.per_beat()),
                            label,
                            g == o.quantize_grid,
                        )
                    }))
                    .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        if let Some(g) = picked.first().and_then(|ix| QuantizeGrid::ALL.get(*ix)) {
                            let g = *g;
                            this.update_options(cx, |o| o.quantize_grid = g);
                        }
                    })),
            ))
    }

    pub(super) fn render_export_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let (radius, border, group_box) = {
            let theme = cx.theme();
            (theme.radius, theme.border, theme.group_box)
        };
        let busy = self.is_busy();
        let o = &self.job.options;
        v_flex()
            .gap_1p5()
            .p_3()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(group_box)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(crate::theme::with_hint(
                        Label::new(t!("job.export.title")).text_xs().font_semibold(),
                        "export-hint",
                        t!("job.export.hint"),
                        cx,
                    ))
                    .child(
                        Tag::secondary()
                            .xsmall()
                            .child(t!("job.export.optional_tag").into_owned()),
                    ),
            )
            .child(crate::theme::with_hint(
                Checkbox::new("export-dawproject")
                    .label(t!("job.export.dawproject").into_owned())
                    .checked(o.dawproject)
                    .disabled(busy)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        let v = *v;
                        this.update_options(cx, |o| o.dawproject = v);
                    })),
                "export-dawproject-hint",
                t!("job.export.dawproject_hosts"),
                cx,
            ))
            .child(
                Checkbox::new("export-rpp")
                    .label(t!("job.export.rpp").into_owned())
                    .checked(o.rpp)
                    .disabled(busy)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        let v = *v;
                        this.update_options(cx, |o| o.rpp = v);
                    })),
            )
            .child(
                // The score is written from the main-vocal MIDI.
                Checkbox::new("export-musicxml")
                    .label(t!("job.export.musicxml").into_owned())
                    .checked(o.musicxml && o.effective_main_midi())
                    .disabled(busy || !o.effective_main_midi())
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        let v = *v;
                        this.update_options(cx, |o| o.musicxml = v);
                    })),
            )
            .into_any_element()
    }

    pub(super) fn render_output_dir_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.is_busy();
        let active_dir = self
            .job
            .effective_output_dir()
            .unwrap_or_else(|| self.engine.info.paths.songs.clone());
        let path_text: SharedString = if self.job.output_dir_override.is_some() {
            t!(
                "job.output_dir.current_once",
                path = active_dir.display().to_string()
            )
            .into_owned()
            .into()
        } else {
            t!(
                "job.output_dir.current_default",
                path = active_dir.display().to_string()
            )
            .into_owned()
            .into()
        };

        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap_0p5()
                    .child(
                        Label::new(t!("job.output_dir.title"))
                            .text_xs()
                            .font_semibold(),
                    )
                    .child(
                        crate::theme::full_text_on_hover(
                            div(),
                            "output-dir-path-hover",
                            active_dir.display().to_string(),
                        )
                        .child(
                            Label::new(path_text)
                                .id("output-dir-path")
                                .text_xs()
                                .text_color(crate::theme::secondary_text(cx)),
                        ),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .items_center()
                    .when(self.job.output_dir_override.is_some(), |row| {
                        row.child(
                            Button::new("clear-output-once")
                                .xsmall()
                                .ghost()
                                .label(t!("job.output_dir.clear_once"))
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.job.output_dir_override = None;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::new("choose-output-once")
                            .xsmall()
                            .outline()
                            .icon(IconName::FolderOpen)
                            .label(t!("job.output_dir.choose_once"))
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose_output_dir(window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }
}
