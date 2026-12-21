//! Separation controls for the 3-stem tab (`Main + Backing + Inst`): Auto/Manual selector,
//! tier picker, manual model rail & presets, and the model picker / preset dialogs.

use super::*;

impl JobView {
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
            .child(
                h_flex()
                    .gap_1p5()
                    .items_baseline()
                    .child(section_title(t!("job.sep.title")))
                    .child(
                        Label::new(t!("job.sep.three_stems_hint"))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    ),
            )
            .child(selector)
            .child(body)
    }

    pub(super) fn render_auto(&self, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.is_busy();
        let tier = self.options.tier;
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
        v_flex()
            .gap_2()
            .child(tiers)
            .child(
                Label::new(tier_hint)
                    .id("tier-hint")
                    .text_xs()
                    .text_color(crate::theme::secondary_text(cx)),
            )
            .into_any_element()
    }

    pub(super) fn render_manual(&self, cx: &mut Context<Self>) -> AnyElement {
        let steps: &[SepStep] = if self.source_kind == SourceKind::Song {
            &[SepStep::Dereverb]
        } else if self.options.effective_main_midi() {
            &SepStep::ALL
        } else {
            &[SepStep::Vocals, SepStep::Karaoke]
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
            .when(self.options.effective_main_midi(), |el| {
                el.child(self.render_transcription(cx))
            })
            .into_any_element()
    }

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
                crate::theme::full_text_on_hover(
                    div().flex_1().min_w_0().overflow_hidden(),
                    SharedString::from(format!("manual-{key}-name-hover")),
                    name.clone(),
                )
                .child(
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
                .centered()
                .w(rems(56.).to_pixels(window.rem_size()))
                .child(picker.clone())
        });
    }

    pub(super) fn open_preset_dialog(
        &mut self,
        kind: PresetDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                .centered()
                .w(rems(32.).to_pixels(window.rem_size()))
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
}
