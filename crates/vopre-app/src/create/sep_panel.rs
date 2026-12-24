//! How the vocals are separated, for both tabs: a tier, or a model per step by hand. The MMO tab
//! has only the two separation steps (de-reverb and transcription only serve MIDI).

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_core::settings::{GameChoice, SepMethod, Tier};
use vopre_protocol::{GameSize, JobMode, SepStep};

use super::{Create, texts};
use crate::models::picker::{self, ModelPicker, PickerEvent, PickerProps};
use crate::shared::{ModelState, model_notes, model_status, step_label, tier_label};
use crate::t;
use crate::ui::{
    Choice, Tone, button, card_title, col, dialog, full_text_on_hover, label, rem, row, secondary,
    segments, switch, tag, with_hint,
};

impl Create {
    pub(super) fn separation(self, mode: JobMode) -> View {
        let mmo = mode == JobMode::Mmo;
        let manual = computed(move || self.job.option(|o| o.is_manual()));
        let title = move || {
            if mmo {
                t!("job.mmo.tier_title")
            } else {
                t!("job.sep.title")
            }
        };
        col()
            .gap_3()
            .child(if mmo {
                card_title(title).into_element()
            } else {
                with_hint(card_title(title), || t!("job.sep.three_stems_hint")).into_element()
            })
            .child(segments(
                title,
                move || self.job.option(|o| o.method),
                [
                    Choice::new(SepMethod::Auto, || t!("job.sep.auto")),
                    Choice::new(SepMethod::Manual, || t!("job.sep.manual")),
                ],
                self.job.busy,
                move |method| self.job.update_options(|o| o.method = method),
            ))
            .child(
                when(manual, move || self.manual(StartPage::Create(mode)))
                    .otherwise(move || self.tiers()),
            )
    }

    fn tiers(self) -> impl IntoElement {
        segments(
            || t!("job.mmo.tier_title"),
            move || self.job.option(|o| o.tier),
            Tier::ALL.map(|tier| {
                Choice::new(tier, move || tier_label(tier)).tooltip(move || texts::tier_hint(tier))
            }),
            self.job.busy,
            move |tier| self.job.update_options(|o| o.tier = tier),
        )
    }

    /// Whether a job of `page` makes MIDI of the main vocal, which takes the de-reverb and
    /// transcription models. Tracked.
    pub(super) fn transcribes(self, page: StartPage) -> bool {
        let (StartPage::Create(mode) | StartPage::Redo(mode)) = page;
        mode == JobMode::Separate && self.job.option(|o| o.effective_main_midi())
    }

    /// The steps to choose a model for: an open song is separated already. Tracked.
    pub(super) fn manual_steps(self, page: StartPage) -> &'static [SepStep] {
        match (page, self.transcribes(page)) {
            (StartPage::Create(_), true) => &SepStep::ALL,
            (StartPage::Create(_), false) => &[SepStep::Vocals, SepStep::Karaoke],
            (StartPage::Redo(_), true) => &[SepStep::Dereverb],
            (StartPage::Redo(_), false) => &[],
        }
    }

    pub(super) fn manual(self, page: StartPage) -> View {
        let transcribes = computed(move || self.transcribes(page));
        col()
            .gap_3()
            .child(self.presets())
            .child(view().child(each(
                move || self.manual_steps(page).to_vec(),
                |step| *step,
                move |step, _| self.manual_step(step.get_untracked(), page),
            )))
            .child(when(transcribes, move || self.transcription()))
    }

    /// One step on the rail: its title, the model with "Change…", a note and the install state.
    fn manual_step(self, step: SepStep, page: StartPage) -> View {
        let last = computed(move || self.manual_steps(page).last() == Some(&step));
        let enabled =
            computed(move || step != SepStep::Dereverb || self.job.option(|o| o.manual.dereverb));
        let id = computed(move || {
            let engine = self.job.engine();
            self.job
                .option(|o| o.sep_model(&engine.catalog, step).map(str::to_owned))
        });
        let name = move || match id.get() {
            Some(id) => self.job.engine().catalog.display_name(&id).to_string(),
            None => t!("job.need_model"),
        };
        let arch = computed(move || {
            let id = id.get()?;
            let engine = self.job.engine();
            let info = engine.catalog.separators.get(&id);
            info.map(|info| info.arch.clone())
        });
        let note = move || {
            if !enabled.get() {
                return t!("job.sep.dereverb_off_hint");
            }
            let engine = self.job.engine();
            id.get()
                .map(|id| model_notes::note(&id, engine.catalog.separators.get(&id)))
                .unwrap_or_default()
        };
        let rail = view()
            .flex_none()
            .w(rem(0.75))
            .items_center()
            .child(
                view()
                    .flex_none()
                    .mt(rem(0.375))
                    .size(rem(0.5))
                    .rounded_full()
                    .border_1()
                    .border_color(move || {
                        if enabled.get() {
                            theme().primary
                        } else {
                            theme().muted_foreground
                        }
                    })
                    .bg(move || {
                        theme()
                            .primary
                            .opacity(if enabled.get() { 1.0 } else { 0.0 })
                    }),
            )
            .child(when(
                move || !last.get(),
                || view().flex_1().w(px(1.0)).mt_1().bg(|| theme().border),
            ));
        let title = label(move || step_label(step))
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || {
                if enabled.get() {
                    theme().foreground
                } else {
                    theme().muted_foreground
                }
            });
        let toggle = (step == SepStep::Dereverb).then(|| {
            // The step's title is beside it.
            switch(enabled, "", self.job.busy, move |on| {
                self.job.update_options(|o| o.manual.dereverb = on);
            })
            .accessibility_label(|| Some(t!("job.sep.dereverb_toggle").into()))
        });
        let model = move || {
            row()
                .pl_3()
                .pr_1()
                .py_1()
                .rounded(|| theme().radius)
                .border_1()
                .border_color(|| theme().input)
                .bg(|| theme().card.opacity(0.6))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .child(full_text_on_hover(name, |name| {
                            label(name).font_weight(FontWeight::MEDIUM)
                        })),
                )
                .child(when(
                    move || arch.with(Option::is_some),
                    move || tag(Tone::Neutral, move || arch.get().unwrap_or_default()),
                ))
                .child(
                    button(|| t!("job.sep.change"))
                        .ghost()
                        .xsmall()
                        .element_ref(self.step_button(step))
                        .disabled(self.job.busy)
                        .on_press(move || self.picking.set(Some(step))),
                )
        };
        view().flex_row().gap_3().child(rail).child(
            view()
                .flex_1()
                .min_w_0()
                .gap(px(6.0))
                .pb(move || px(if last.get() { 0.0 } else { 16.0 }))
                .child(row().child(title.flex_1()).children(toggle))
                .child(when(enabled, model))
                .child(
                    row()
                        .items_start()
                        .child(secondary(note).flex_1().min_w_0())
                        .child(when(
                            move || enabled.get() && id.with(Option::is_some),
                            move || {
                                model_status(move || match id.get() {
                                    Some(id) => self.job.models_state([&id]),
                                    None => ModelState::Installed,
                                })
                            },
                        )),
                ),
        )
    }

    fn transcription(self) -> View {
        let state = move || {
            let engine = self.job.engine();
            let size: GameSize = self.job.option(|o| o.manual.game).into();
            let ids = engine.catalog.game_sizes.get(size.as_str());
            self.job.models_state(ids.into_iter().flatten())
        };
        col()
            .child(
                row()
                    .child(label(|| t!("job.game.title")).font_weight(FontWeight::MEDIUM))
                    .child(tag(Tone::Neutral, "GAME"))
                    .child(view().flex_1())
                    .child(model_status(state)),
            )
            .child(segments(
                || t!("job.game.title"),
                move || self.job.option(|o| o.manual.game),
                GameChoice::ALL.map(|size| {
                    Choice::new(size, move || match size {
                        GameChoice::Small => t!("job.game.small"),
                        GameChoice::Medium => t!("job.game.medium"),
                        GameChoice::Large => t!("job.game.large"),
                    })
                    .tooltip(move || match size {
                        GameChoice::Small => t!("job.game.small_hint"),
                        GameChoice::Medium => t!("job.game.medium_hint"),
                        GameChoice::Large => t!("job.game.large_hint"),
                    })
                }),
                self.job.busy,
                move |size| self.job.update_options(|o| o.manual.game = size),
            ))
    }

    /// The model picker's dialog, for the step in `picking`.
    pub(crate) fn picker_dialog(self) -> impl IntoElement {
        let close = move || {
            self.picking.set(None);
            self.focus();
        };
        dialog(
            move || self.picking.with(Option::is_some),
            move || self.picking.get().map(picker::title).unwrap_or_default(),
            picker::WIDTH,
            close,
            move || {
                let step = self.picking.get_untracked().unwrap_or(SepStep::Vocals);
                let engine = self.job.engine();
                let props = self.job.model.with(|model| PickerProps {
                    engine: engine.clone(),
                    step,
                    current: model
                        .options
                        .sep_model(&engine.catalog, step)
                        .map(str::to_owned),
                    missing: model.missing.clone(),
                    known_sizes: model.known_sizes.clone(),
                });
                let picker = ModelPicker::new(props, move |event| {
                    if let PickerEvent::Chosen(step, id) = event {
                        self.job
                            .update_options(|o| o.manual.set_model(step, Some(id)));
                    }
                    close();
                });
                picker.view()
            },
        )
    }
}
