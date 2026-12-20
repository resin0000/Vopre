use super::*;

impl JobView {
    fn render_inst_row(&self, cx: &mut Context<Self>) -> AnyElement {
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
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        Label::new(inst_name)
                            .id("inst-file-label")
                            .text_xs()
                            .when(self.inst_file.is_none(), |l| l.text_color(muted_fg)),
                    )
                    // What the file is for, on its own line under "none chosen".
                    .when(self.inst_file.is_none(), |el| {
                        el.child(
                            Label::new(t!("job.source.inst_hint"))
                                .id("inst-file-hint")
                                .text_xs()
                                .text_color(crate::theme::secondary_text(cx)),
                        )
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
                        h_flex()
                            .gap_2()
                            .child(
                                div().flex_1().min_w_0().overflow_hidden().child(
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
                    Input::new(&self.url)
                        .disabled(busy)
                        .aria_label(t!("job.source.url")),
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
        let hint = match self.source_kind {
            SourceKind::File => t!("job.source.file_hint"),
            SourceKind::Url => t!("job.source.url_hint"),
            SourceKind::Song => t!("job.source.song_hint"),
        };
        v_flex()
            .gap_2()
            .child(section_title(t!("job.source.title")))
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
            .child(match &self.source_error {
                Some(err) => Label::new(err.clone()).text_xs().text_color(danger_fg),
                None => Label::new(hint)
                    .text_xs()
                    .text_color(crate::theme::secondary_text(cx)),
            })
    }

    /// Separation as two steps plus optional de-reverb, worded like the model library's step
    /// filter. Redoing MIDI keeps the stems, so it shows only de-reverb.
    pub(super) fn render_separation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.is_busy();
        let method = self.options.method;
        let selector = ButtonGroup::new("sep-method")
            .small()
            .w_full()
            .disabled(busy)
            .child(segment(
                "sep-method-auto",
                t!("job.sep.auto"),
                method == SepMethod::Auto,
            ))
            .child(segment(
                "sep-method-manual",
                t!("job.sep.manual"),
                method == SepMethod::Manual,
            ))
            .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                let method = match picked.first() {
                    Some(1) => SepMethod::Manual,
                    _ => SepMethod::Auto,
                };
                this.update_options(cx, |o| o.method = method);
            }));
        let body = match method {
            SepMethod::Auto => self.render_auto(cx),
            SepMethod::Manual => self.render_manual(cx),
        };
        v_flex()
            .gap_3()
            .child(section_title(t!("job.sep.title")))
            .child(selector)
            .child(body)
    }

    /// Automatic mode: one tier for the models and transcription size, and a de-reverb level.
    pub(super) fn render_auto(&self, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.is_busy();
        let tier = self.options.tier;
        let level = self.options.dereverb_level;
        let tiers = ButtonGroup::new("sep-tier")
            .small()
            .w_full()
            .disabled(busy)
            .children(Tier::ALL.into_iter().map(|t| {
                let (id, label) = match t {
                    Tier::Fast => ("tier-fast", t!("job.tier.fast")),
                    Tier::Balanced => ("tier-balanced", t!("job.tier.balanced")),
                    Tier::Quality => ("tier-quality", t!("job.tier.quality")),
                };
                segment(id, label, t == tier)
            }))
            .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                if let Some(tier) = picked.first().and_then(|ix| Tier::ALL.get(*ix)) {
                    let tier = *tier;
                    this.update_options(cx, |o| o.tier = tier);
                }
            }));
        let tier_hint = match tier {
            Tier::Fast => t!("job.tier.fast_hint"),
            Tier::Balanced => t!("job.tier.balanced_hint"),
            Tier::Quality => t!("job.tier.quality_hint"),
        };
        let levels = ButtonGroup::new("dereverb-level")
            .small()
            .w_full()
            .disabled(busy)
            .children(DereverbLevel::ALL.into_iter().map(|l| {
                let (id, label) = match l {
                    DereverbLevel::Off => ("dereverb-off", t!("job.dereverb.off")),
                    DereverbLevel::Balanced => ("dereverb-balanced", t!("job.dereverb.balanced")),
                    DereverbLevel::Heavy => ("dereverb-heavy", t!("job.dereverb.heavy")),
                };
                segment(id, label, l == level)
            }))
            .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                if let Some(level) = picked.first().and_then(|ix| DereverbLevel::ALL.get(*ix)) {
                    let level = *level;
                    this.update_options(cx, |o| o.dereverb_level = level);
                }
            }));
        let level_hint = match level {
            DereverbLevel::Off => t!("job.sep.dereverb_off_hint"),
            DereverbLevel::Balanced => t!("job.dereverb.balanced_hint"),
            DereverbLevel::Heavy => t!("job.dereverb.heavy_hint"),
        };
        let used = self.render_used_models(cx);
        let muted = crate::theme::secondary_text(cx);
        v_flex()
            .gap_2()
            .child(tiers)
            .child(
                Label::new(tier_hint)
                    .id("tier-hint")
                    .text_xs()
                    .text_color(muted),
            )
            .child(
                h_flex()
                    .gap_1()
                    .mt_2()
                    .child(
                        Label::new(t!("job.dereverb.title"))
                            .id("dereverb-title")
                            .text_sm()
                            .font_medium(),
                    )
                    .child(
                        Label::new(t!("job.dereverb.only_midi"))
                            .id("dereverb-only-midi")
                            .text_xs()
                            .text_color(muted),
                    ),
            )
            .child(levels)
            .child(
                Label::new(level_hint)
                    .id("dereverb-hint")
                    .text_xs()
                    .text_color(muted),
            )
            .child(used)
            .into_any_element()
    }

    /// What the automatic mode runs, one line per step: role and model name.
    pub(super) fn render_used_models(&self, cx: &mut Context<Self>) -> AnyElement {
        let catalog = &self.engine.catalog;
        let mut lines: Vec<(SharedString, SharedString)> = Vec::new();
        if self.source_kind != SourceKind::Song {
            for step in [SepStep::Vocals, SepStep::Karaoke] {
                if let Some(id) = self.options.sep_model(catalog, step) {
                    lines.push((
                        ModelRole::Step(step).label(),
                        catalog.display_name(id).to_string().into(),
                    ));
                }
            }
        }
        if let Some(Some(id)) = self.options.dereverb_request(catalog) {
            lines.push((
                ModelRole::Step(SepStep::Dereverb).label(),
                catalog.display_name(&id).to_string().into(),
            ));
        }
        let game = match self.options.game() {
            GameChoice::Small => t!("job.game.small"),
            GameChoice::Medium => t!("job.game.medium"),
            GameChoice::Large => t!("job.game.large"),
        };
        lines.push((
            ModelRole::Transcription.label(),
            format!("GAME {game}").into(),
        ));
        let theme = cx.theme();
        v_flex()
            .mt_2()
            .gap_1()
            .p_3()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .child(
                Label::new(t!("job.tier.used"))
                    .id("used-models-title")
                    .text_xs()
                    .text_color(theme.muted_foreground),
            )
            .children(lines.into_iter().enumerate().map(|(ix, (role, name))| {
                h_flex()
                    .gap_2()
                    .text_xs()
                    .child(
                        div()
                            .w(rems(9.))
                            .flex_none()
                            .text_color(theme.muted_foreground)
                            .child(Label::new(role).id(("used-role", ix)).text_xs()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(Label::new(name).id(("used-name", ix)).text_xs()),
                    )
            }))
            .into_any_element()
    }

    /// Manual mode: the preset row, a model per step (picked in a dialog) and the
    /// transcription size. Redoing MIDI keeps the stems, so it shows only de-reverb.
    pub(super) fn render_manual(&self, cx: &mut Context<Self>) -> AnyElement {
        let steps: &[SepStep] = if self.source_kind == SourceKind::Song {
            &[SepStep::Dereverb]
        } else {
            &SepStep::ALL
        };
        let rows: Vec<AnyElement> = steps
            .iter()
            .enumerate()
            .map(|(ix, step)| self.render_manual_step(*step, ix + 1 == steps.len(), cx))
            .collect();
        v_flex()
            .gap_3()
            .child(self.render_presets(cx))
            .child(v_flex().children(rows))
            .child(self.render_transcription(cx))
            .into_any_element()
    }

    /// The saved presets: pick one, save the current setup, rename or delete.
    pub(super) fn render_presets(&self, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.is_busy();
        let has_preset = self.options.current_preset().is_some();
        let modified = self.options.preset_modified();
        let no_presets = self.options.presets.is_empty();
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Select::new(&self.preset_select)
                                .small()
                                .disabled(busy || no_presets)
                                .placeholder(t!("job.preset.unsaved").into_owned())
                                .accessibility_label(t!("job.preset.label").into_owned()),
                        ),
                    )
                    .child(
                        Button::new("preset-save")
                            .small()
                            .outline()
                            .label(t!("job.preset.save"))
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_preset_dialog(PresetDialog::Save, window, cx)
                            })),
                    ),
            )
            .when(has_preset, |el| {
                el.child(
                    h_flex()
                        .gap_1()
                        .when(modified, |el| {
                            el.child(
                                Tag::warning()
                                    .small()
                                    .outline()
                                    .child(t!("job.preset.modified")),
                            )
                        })
                        .child(div().flex_1())
                        .child(
                            Button::new("preset-rename")
                                .ghost()
                                .xsmall()
                                .label(t!("job.preset.rename"))
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_preset_dialog(PresetDialog::Rename, window, cx)
                                })),
                        )
                        .child(
                            Button::new("preset-delete")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Delete)
                                .label(t!("job.preset.delete"))
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(name) = this.options.preset.clone() {
                                        this.update_options(cx, |o| o.delete_preset(&name));
                                        this.sync_preset_select(window, cx);
                                    }
                                })),
                        ),
                )
            })
            .into_any_element()
    }

    /// One manual step on the workflow rail: the model it runs, its note and install state,
    /// "Change…" to open the picker. De-reverb has an on/off switch.
    pub(super) fn render_manual_step(
        &self,
        step: SepStep,
        last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.is_busy();
        let key = step.as_str();
        let enabled = step != SepStep::Dereverb || self.options.manual.dereverb;
        let catalog = &self.engine.catalog;
        let id = self.options.sep_model(catalog, step).map(str::to_owned);
        let info = id.as_deref().and_then(|id| catalog.separators.get(id));
        let toggle = (step == SepStep::Dereverb).then(|| {
            Switch::new("dereverb-on")
                .small()
                .checked(enabled)
                .disabled(busy)
                .accessibility_label(t!("job.sep.dereverb_toggle").into_owned())
                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                    let checked = *checked;
                    this.update_options(cx, |o| o.manual.dereverb = checked);
                }))
        });
        let theme = cx.theme();
        let name: SharedString = id
            .as_deref()
            .map(|id| catalog.display_name(id).to_string())
            .unwrap_or_else(|| t!("job.need_model").into_owned())
            .into();
        let picker_row = h_flex()
            .gap_2()
            .pl_3()
            .pr_1()
            .py_1()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.input)
            .bg(theme.background)
            .child(
                div().flex_1().min_w_0().overflow_hidden().child(
                    Label::new(name)
                        .id(SharedString::from(format!("manual-{key}-name")))
                        .text_sm()
                        .font_medium(),
                ),
            )
            .children(info.map(|info| Tag::secondary().small().outline().child(info.arch.clone())))
            .child(
                Button::new(SharedString::from(format!("manual-{key}-change")))
                    .ghost()
                    .xsmall()
                    .label(t!("job.sep.change"))
                    .disabled(busy)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open_picker(step, window, cx)),
                    ),
            );
        let note: SharedString = if enabled {
            id.as_deref()
                .map(|id| crate::model_notes::note(id, info))
                .unwrap_or_default()
                .into()
        } else {
            t!("job.sep.dereverb_off_hint").into_owned().into()
        };
        let status = id
            .as_deref()
            .filter(|_| enabled)
            .map(|id| ModelStatus(self.model_state(id)));
        let dot = div()
            .flex_none()
            .mt(rems(0.375))
            .size(rems(0.5))
            .rounded_full()
            .map(|d| {
                if enabled {
                    d.bg(theme.primary)
                } else {
                    d.border_1().border_color(theme.muted_foreground)
                }
            });
        h_flex()
            .items_stretch()
            .gap_3()
            .child(
                v_flex()
                    .flex_none()
                    .w(rems(0.75))
                    .items_center()
                    .child(dot)
                    .when(!last, |el| {
                        el.child(div().flex_1().w_px().mt_1().bg(theme.border))
                    }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .when(!last, |el| el.pb_4())
                    .child(
                        h_flex()
                            .gap_2()
                            .justify_between()
                            .child(
                                Label::new(step_title(step))
                                    .id(SharedString::from(format!("manual-{key}-title")))
                                    .text_sm()
                                    .font_medium()
                                    .when(!enabled, |l| l.text_color(theme.muted_foreground)),
                            )
                            .children(toggle),
                    )
                    .when(enabled, |el| el.child(picker_row))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_start()
                            .child(
                                div().flex_1().min_w_0().child(
                                    Label::new(note)
                                        .id(SharedString::from(format!("manual-{key}-note")))
                                        .text_xs()
                                        .text_color(crate::theme::secondary_text(cx)),
                                ),
                            )
                            .children(status),
                    ),
            )
            .into_any_element()
    }

    /// Open the model picker for a manual step.
    pub(super) fn open_picker(
        &mut self,
        step: SepStep,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .options
            .sep_model(&self.engine.catalog, step)
            .map(str::to_owned);
        let engine = self.engine.clone();
        let (missing, known) = (self.missing.clone(), self.known_sizes.clone());
        let picker =
            cx.new(|cx| ModelPicker::new(engine, step, current, missing, known, window, cx));
        self._picker = Some(cx.subscribe_in(
            &picker,
            window,
            |this, _, event: &PickerEvent, window, cx| {
                if let PickerEvent::Chosen(step, id) = event {
                    let (step, id) = (*step, id.clone());
                    this.update_options(cx, |o| o.manual.set_model(step, Some(id)));
                }
                window.close_dialog(cx);
                this.focus(window, cx);
            },
        ));
        let title = ModelPicker::title(step);
        let focus_search = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if focus_search.replace(false) {
                let search = picker.read(cx).search().clone();
                search.focus_handle(cx).focus(window, cx);
            }
            dialog
                .title(title.clone())
                .w(px(780.))
                .child(picker.clone())
        });
    }

    /// Ask for a preset name: save the manual setup under it, or rename the current preset.
    pub(super) fn open_preset_dialog(
        &mut self,
        kind: PresetDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Both start from the current preset's name: saving under it updates that preset.
        let initial = self.options.preset.clone().unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("job.preset.name_placeholder").into_owned())
                .default_value(initial)
        });
        let view = cx.entity().downgrade();
        let submit = {
            let input = input.clone();
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                let name = input.read(cx).value().trim().to_string();
                if name.is_empty() {
                    return;
                }
                if let Some(view) = view.upgrade() {
                    view.update(cx, |this, cx| {
                        if kind == PresetDialog::Rename
                            && this.options.presets.iter().any(|p| p.name == name)
                            && this.options.preset.as_deref() != Some(name.as_str())
                        {
                            return;
                        }
                        let from = this.options.preset.clone();
                        this.update_options(cx, |o| match (kind, from) {
                            (PresetDialog::Rename, Some(from)) => o.rename_preset(&from, &name),
                            _ => o.save_preset(&name),
                        });
                    });
                    view.update(cx, |this, cx| this.sync_preset_select(window, cx));
                }
                window.close_dialog(cx);
            }
        };
        let submit = std::rc::Rc::new(submit);
        let title = match kind {
            PresetDialog::Save => t!("job.preset.save_title"),
            PresetDialog::Rename => t!("job.preset.rename_title"),
        };
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let save = submit.clone();
            let cancel_view = view.clone();
            dialog
                .title(title.to_string())
                .w(px(420.))
                .child(v_flex().gap_2().child(Input::new(&input)).when(
                    kind == PresetDialog::Save,
                    |el| {
                        el.child(
                            Label::new(t!("job.preset.save_hint"))
                                .text_xs()
                                .text_color(crate::theme::secondary_text(cx)),
                        )
                    },
                ))
                .footer(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .justify_end()
                        .child(
                            Button::new("preset-dialog-cancel")
                                .outline()
                                .label(t!("job.preset.cancel"))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    if let Some(view) = cancel_view.upgrade() {
                                        view.update(cx, |this, cx| this.focus(window, cx));
                                    }
                                }),
                        )
                        .child(
                            Button::new("preset-dialog-save")
                                .primary()
                                .label(t!("job.preset.confirm"))
                                .on_click(move |_, window, cx| save(window, cx)),
                        ),
                )
        });
    }

    /// Lead-vocal transcription size (manual mode; the automatic mode takes the tier's).
    pub(super) fn render_transcription(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.is_busy();
        let game = self.options.manual.game;
        let hint = match game {
            GameChoice::Small => t!("job.game.small_hint"),
            GameChoice::Medium => t!("job.game.medium_hint"),
            GameChoice::Large => t!("job.game.large_hint"),
        };
        let size: GameSize = game.into();
        let state = self.models_state(
            self.engine
                .catalog
                .game_sizes
                .get(size.as_str())
                .into_iter()
                .flatten(),
        );
        let selector = ButtonGroup::new("game-size")
            .small()
            .w_full()
            .disabled(busy)
            .children(GameChoice::ALL.into_iter().map(|g| {
                let (id, label) = match g {
                    GameChoice::Small => ("game-small", t!("job.game.small")),
                    GameChoice::Medium => ("game-medium", t!("job.game.medium")),
                    GameChoice::Large => ("game-large", t!("job.game.large")),
                };
                segment(id, label, g == game)
            }))
            .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                if let Some(game) = picked.first().and_then(|ix| GameChoice::ALL.get(*ix)) {
                    let game = *game;
                    this.update_options(cx, |o| o.manual.game = game);
                }
            }));
        let muted = crate::theme::secondary_text(cx);
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Label::new(t!("job.game.title"))
                            .id("game-title")
                            .text_sm()
                            .font_medium(),
                    )
                    // Every size is the same model (GAME by openvpi).
                    .child(Tag::secondary().small().outline().child("GAME")),
            )
            .child(selector)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(hint).id("game-hint").text_xs().text_color(muted)),
                    )
                    .child(ModelStatus(state)),
            )
    }

    /// "Models for this job": every model the current options use, folded by default.
    pub(super) fn render_job_models(&self, cx: &mut Context<Self>) -> AnyElement {
        let models = self.job_models();
        let (_, bytes, unknown) = self.required_missing();
        let state = self.models_state(models.iter().map(|(id, _)| id));
        let summary: SharedString = match state {
            ModelState::Installed => t!("job.models.all_installed").into_owned().into(),
            ModelState::Download { .. } if unknown > 0 && bytes == 0 => {
                t!("job.models.to_download_unknown").into_owned().into()
            }
            ModelState::Download { .. } => t!("job.models.to_download", size = units::bytes(bytes))
                .into_owned()
                .into(),
        };
        let rows: Vec<ModelRow> = models
            .iter()
            .map(|(id, role)| ModelRow {
                name: self.engine.catalog.display_name(id).to_string().into(),
                role: Some(role.label()),
                state: self.model_state(id),
            })
            .collect();
        let open = self.show_job_models;
        let theme = cx.theme();
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .justify_between()
                    .child(
                        Button::new("toggle-job-models")
                            .ghost()
                            .xsmall()
                            .icon(if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .label(t!("job.models.title", count = rows.len()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_job_models = !this.show_job_models;
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(summary)
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .when(open, |el| {
                el.child(div().px_1().child(ModelList::new(rows)))
            })
            .into_any_element()
    }

    pub(super) fn render_midi(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let o = &self.options;
        let voices_text: SharedString = if o.auto_harmony {
            t!("job.harmony.auto_value").into_owned().into()
        } else {
            o.harmony_voices.to_string().into()
        };
        let quantize_text: SharedString = if o.quantize <= 0.0 {
            t!("job.quantize.off").into_owned().into()
        } else {
            format!("{:.1}", o.quantize).into()
        };
        // Monospace only for numbers, so digits don't jump while dragging.
        let value_label = |id: &'static str, text: SharedString| {
            let numeric = text.chars().all(|c| c.is_ascii_digit() || c == '.');
            Label::new(text)
                .id(id)
                .text_sm()
                .when(numeric, |l| l.font_family(theme.mono_font_family.clone()))
                .text_color(theme.muted_foreground)
        };

        v_flex()
            .gap_4()
            .child(section_title(t!("job.midi.title")))
            .child(
                v_flex()
                    .gap_2()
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
                                div()
                                    .w(rems(3.5))
                                    .flex_none()
                                    .child(value_label("job-voices-value", voices_text)),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(Label::new(t!("job.bpm.label")).text_sm().flex_none())
                    .child(
                        div()
                            .w(rems(9.))
                            .child(NumberInput::new(&self.bpm).small().disabled(busy)),
                    )
                    .child(
                        Label::new(t!("job.bpm.hint"))
                            .text_xs()
                            .text_color(crate::theme::secondary_text(cx)),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(Label::new(t!("job.quantize.label")).text_sm().flex_none())
                    .child(
                        div().flex_1().min_w_0().child(
                            Slider::new(&self.quantize)
                                .disabled(busy)
                                .accessibility_label(t!("job.quantize.label").into_owned()),
                        ),
                    )
                    .child(
                        div()
                            .w(rems(3.5))
                            .flex_none()
                            .child(value_label("job-quantize-value", quantize_text)),
                    ),
            )
            .child(
                Label::new(t!("job.quantize.default_hint"))
                    .text_xs()
                    .text_color(crate::theme::secondary_text(cx)),
            )
            .child(self.render_quantize_options(cx))
    }

    /// How to quantize and to which grid; only matters (and is enabled) when strength > 0.
    pub(super) fn render_quantize_options(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let o = &self.options;
        let disabled = self.is_busy() || o.quantize <= 0.0;
        let mode = ButtonGroup::new("quantize-mode")
            .small()
            .w_full()
            .disabled(disabled)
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
            }));
        let grid = ButtonGroup::new("quantize-grid")
            .small()
            .w_full()
            .disabled(disabled)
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
            }));
        let hint = match o.quantize_mode {
            QuantizeMode::Smart => t!("job.quantize.smart_hint"),
            QuantizeMode::Soft => t!("job.quantize.soft_hint"),
        };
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
            .gap_2()
            .child(row(t!("job.quantize.mode").into_owned().into(), mode))
            .child(row(t!("job.quantize.grid").into_owned().into(), grid))
            .child(
                Label::new(hint)
                    .text_xs()
                    .text_color(crate::theme::secondary_text(cx)),
            )
    }

    pub(super) fn render_lyrics(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.is_busy();
        let o = &self.options;
        let lang_group = ButtonGroup::new("lyric-lang")
            .small()
            .w_full()
            .disabled(busy)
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
            .gap_3()
            .child(section_title(t!("job.lyric.title")))
            .child(
                Switch::new("lyric-enabled")
                    .label(t!("job.lyric.enable").into_owned())
                    .checked(o.lyric_enabled)
                    .disabled(busy)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.update_options(cx, |o| o.lyric_enabled = checked);
                    })),
            )
            .when(o.lyric_enabled, |el| {
                el.child(lang_group)
                    .child(
                        Checkbox::new("lyric-romanization")
                            .label(t!("job.lyric.romanization").into_owned())
                            .checked(o.lyric_romanization)
                            .disabled(busy)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                let checked = *checked;
                                this.update_options(cx, |o| o.lyric_romanization = checked);
                            })),
                    )
                    .child(
                        Textarea::new(&self.lyric_text)
                            .small()
                            .disabled(busy)
                            .aria_label(t!("job.lyric.title")),
                    )
                    .child(
                        Label::new(t!("job.lyric.hint"))
                            .text_xs()
                            .text_color(crate::theme::secondary_text(cx)),
                    )
            })
    }

    pub(super) fn render_export(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.is_busy();
        let o = &self.options;
        v_flex()
            .gap_2()
            .child(section_title(t!("job.export.title")))
            .child(
                Checkbox::new("export-dawproject")
                    .label(t!("job.export.dawproject").into_owned())
                    .checked(o.dawproject)
                    .disabled(busy)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        let v = *v;
                        this.update_options(cx, |o| o.dawproject = v);
                    })),
            )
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
                Checkbox::new("export-musicxml")
                    .label(t!("job.export.musicxml").into_owned())
                    .checked(o.musicxml)
                    .disabled(busy)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        let v = *v;
                        this.update_options(cx, |o| o.musicxml = v);
                    })),
            )
            .child(
                Label::new(t!("job.export.hint"))
                    .text_xs()
                    .text_color(crate::theme::secondary_text(cx)),
            )
            .child(
                Label::new(t!("job.export.other_daws"))
                    .text_xs()
                    .text_color(crate::theme::secondary_text(cx)),
            )
            .child(
                div().pt_2().child(
                    Checkbox::new("job-sound")
                        .label(t!("job.sound").into_owned())
                        .checked(o.sound)
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            let v = *v;
                            this.update_options(cx, |o| o.sound = v);
                        })),
                ),
            )
            .when(self.source_kind != SourceKind::Song, |el| {
                let active_dir = self
                    .effective_output_dir()
                    .unwrap_or_else(|| self.engine.info.paths.songs.clone());
                let path_text: SharedString = if self.output_dir_override.is_some() {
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
                el.child(
                    v_flex()
                        .pt_2()
                        .gap_1()
                        .child(
                            Label::new(t!("job.output_dir.title"))
                                .text_xs()
                                .font_semibold(),
                        )
                        .child(
                            Label::new(path_text)
                                .id("output-dir-path")
                                .text_xs()
                                .text_color(crate::theme::secondary_text(cx)),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .flex_wrap()
                                .child(
                                    Button::new("choose-output-once")
                                        .xsmall()
                                        .outline()
                                        .icon(IconName::FolderOpen)
                                        .label(t!("job.output_dir.choose_once"))
                                        .disabled(busy)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.choose_output_dir(false, window, cx)
                                        })),
                                )
                                .child(
                                    Button::new("choose-output-default")
                                        .xsmall()
                                        .outline()
                                        .label(t!("job.output_dir.set_default"))
                                        .disabled(busy)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.choose_output_dir(true, window, cx)
                                        })),
                                )
                                .when(self.output_dir_override.is_some(), |row| {
                                    row.child(
                                        Button::new("clear-output-once")
                                            .xsmall()
                                            .ghost()
                                            .label(t!("job.output_dir.clear_once"))
                                            .disabled(busy)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.output_dir_override = None;
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(
                                    self.output_dir_override.is_none() && o.output_dir.is_some(),
                                    |row| {
                                        row.child(
                                            Button::new("reset-output-default")
                                                .xsmall()
                                                .ghost()
                                                .label(t!("job.output_dir.reset_default"))
                                                .disabled(busy)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.update_options(cx, |o| {
                                                        o.output_dir = None
                                                    });
                                                })),
                                        )
                                    },
                                ),
                        ),
                )
                .child(
                    div().pt_2().child(
                        Checkbox::new("reuse-stems")
                            .label(t!("job.reuse_stems").into_owned())
                            .checked(o.reuse_stems)
                            .disabled(busy)
                            .on_change(cx.listener(|this, v: &bool, _, cx| {
                                let v = *v;
                                this.update_options(cx, |o| o.reuse_stems = v);
                            })),
                    ),
                )
            })
    }

    pub(super) fn render_start(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.is_busy();
        let blocker = if busy { None } else { self.start_blocker(cx) };
        let label = if self.source_kind == SourceKind::Song {
            t!("job.start_redo")
        } else {
            t!("job.start")
        };
        let job_models = self.render_job_models(cx);
        let theme = cx.theme();
        v_flex()
            .flex_none()
            .gap_2()
            .p_4()
            .border_t_1()
            .border_color(theme.border)
            .child(job_models)
            .when_some(blocker.clone(), |el, text| {
                el.child(
                    h_flex()
                        .gap_1()
                        .child(
                            Icon::new(IconName::Info)
                                .small()
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            Label::new(text)
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        ),
                )
            })
            .child(
                Button::new("start-job")
                    .primary()
                    .large()
                    .w_full()
                    .icon(IconName::Play)
                    .label(label)
                    .loading(busy)
                    .disabled(busy || blocker.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
            )
            .child(
                h_flex()
                    .gap_1()
                    .justify_center()
                    .child(Kbd::label("Ctrl+Enter"))
                    .child(
                        Label::new(t!("job.start_shortcut"))
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    ),
            )
    }

    pub(super) fn render_options(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .w(rems(27.))
            .flex_none()
            .h_full()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .id("job-options")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .p_4()
                    .gap_6()
                    .child(self.render_source(cx))
                    .child(self.render_separation(cx))
                    .child(self.render_midi(cx))
                    .child(self.render_lyrics(cx))
                    .child(self.render_export(cx)),
            )
            .child(self.render_start(cx))
    }

    // -- right side ---------------------------------------------------------------------
}
