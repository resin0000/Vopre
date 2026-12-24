//! The page "Choose models": a model for every step by hand, or a look at those of the quality. It
//! belongs to a [`StartPage`], whose job decides which steps there are.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_core::settings::{GameChoice, SepMethod};
use vopre_protocol::{GameSize, JobMode, SepStep};

use super::Create;
use super::parts::{more_rows, words};
use crate::models::picker::{self, ModelPicker, PickerEvent, PickerProps};
use crate::shared::{ModelState, model_notes, model_status, step_label, tier_label};
use crate::t;
use crate::ui::{
    Choice, Tone, button, col, custom_row, dialog, divider, group, label, rem, row, secondary,
    secondary_color, segments, switch, tag,
};

impl Create {
    /// `width` rems wide at most.
    pub fn models_page(self, page: StartPage, width: f32) -> View {
        let manual = computed(move || self.job.option(|o| o.is_manual()));
        let has_steps = computed(move || !self.manual_steps(page).is_empty());
        let form = col()
            .gap(rem(1.5))
            .child(group(
                || t!("create.separation"),
                [view()
                    .child(self.manual_row(manual))
                    .child(more_rows(manual, move || vec![self.preset_row()]))],
            ))
            .child(when(has_steps, move || {
                group(|| t!("create.models.steps"), [self.steps(page, manual)])
            }))
            .child(self.job_models(page));
        self.scrolling(form, width, self.models_scrolled)
    }

    fn manual_row(self, manual: Memo<bool>) -> View {
        let caption = move || {
            if manual.get() {
                t!("create.models.by_step")
            } else {
                let quality = tier_label(self.job.option(|o| o.tier));
                t!("create.models.by_quality", quality = quality)
            }
        };
        custom_row(
            words(label(|| t!("create.models.yourself")), secondary(caption)),
            switch(manual, "", false, move |on| {
                let method = if on {
                    SepMethod::Manual
                } else {
                    SepMethod::Auto
                };
                self.job.update_options(|o| o.method = method);
            })
            .accessibility_label(|| Some(t!("create.models.yourself").into()))
            .element_ref(&self.manual_switch),
        )
    }

    // -- the steps ----------------------------------------------------------------------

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

    fn steps(self, page: StartPage, manual: Memo<bool>) -> View {
        let steps = each(
            move || self.manual_steps(page).to_vec(),
            |step| *step,
            move |step, at| {
                let step = self.step_row(step.get_untracked(), manual);
                view()
                    .child(when(move || at.get() > 0, || divider().mx(rem(1.0))))
                    .child(step)
            },
        );
        view().child(steps).child(more_rows(
            move || self.transcribes(page),
            move || vec![self.transcription_row(manual)],
        ))
    }

    /// One step: its name, the model with its architecture, state and note, and "Change…".
    fn step_row(self, step: SepStep, manual: Memo<bool>) -> View {
        // The job of this page makes MIDI if de-reverb is among its steps.
        let enabled =
            computed(move || step != SepStep::Dereverb || self.job.option(|o| o.dereverb_on()));
        let id = computed(move || {
            let engine = self.job.engine();
            self.job
                .option(|o| o.sep_model(&engine.catalog, step).map(str::to_owned))
        });
        let name = move || match id.get() {
            Some(id) => self.job.engine().catalog.display_name(&id).to_string(),
            None => t!("create.models.none"),
        };
        let arch = computed(move || {
            let engine = self.job.engine();
            let info = engine.catalog.separators.get(&id.get()?);
            info.map(|info| info.arch.clone())
        });
        let note = move || {
            let engine = self.job.engine();
            id.get()
                .map(|id| model_notes::note(&id, engine.catalog.separators.get(&id)))
                .unwrap_or_default()
        };
        let state = move || match id.get() {
            Some(id) => self.job.models_state([&id]),
            None => ModelState::Installed,
        };
        let model = move || {
            view()
                .gap(rem(0.125))
                .child(
                    // Long names wrap, and what is known of the model moves under them.
                    row()
                        .flex_wrap()
                        .child(label(name).flex_shrink(1.0))
                        .child(when(
                            move || arch.with(Option::is_some),
                            move || tag(Tone::Neutral, move || arch.get().unwrap_or_default()),
                        ))
                        .child(when(
                            move || id.with(Option::is_some),
                            move || model_status(state),
                        )),
                )
                .child(secondary(note))
        };
        let off = move || {
            view().child(
                when(manual, || secondary(|| t!("job.sep.dereverb_off_hint")))
                    .otherwise(|| secondary(|| t!("job.dereverb.off"))),
            )
        };
        let change = move || {
            button(|| t!("job.sep.change"))
                .element_ref(self.step_button(step))
                .on_press(move || self.picking.set(Some(step)))
        };
        let toggle = move || {
            switch(enabled, "", false, move |on| {
                self.job.update_options(|o| o.manual.dereverb = on);
            })
            .accessibility_label(|| Some(t!("job.sep.dereverb_toggle").into()))
        };
        custom_row(
            words(
                secondary(move || step_label(step)),
                when(enabled, model).otherwise(off),
            ),
            row()
                .gap(rem(0.75))
                .child(when(move || manual.get() && enabled.get(), change))
                .child(when(
                    move || manual.get() && step == SepStep::Dereverb,
                    toggle,
                )),
        )
    }

    fn transcription_row(self, manual: Memo<bool>) -> View {
        let state = move || {
            let engine = self.job.engine();
            let size: GameSize = self.job.option(|o| o.game()).into();
            let ids = engine.catalog.game_sizes.get(size.as_str());
            self.job.models_state(ids.into_iter().flatten())
        };
        let sizes = move || {
            segments(
                || t!("job.game.title"),
                move || self.job.option(|o| o.manual.game),
                GameChoice::ALL.map(|size| {
                    Choice::new(size, move || game_label(size)).tooltip(move || game_hint(size))
                }),
                false,
                move |size| self.job.update_options(|o| o.manual.game = size),
            )
        };
        let size = move || {
            label(move || game_label(self.job.option(|o| o.game()))).text_color(secondary_color)
        };
        custom_row(
            words(
                secondary(|| t!("job.game.title")),
                row()
                    .flex_wrap()
                    .child(tag(Tone::Neutral, "GAME"))
                    .child(model_status(state)),
            ),
            when(manual, sizes).otherwise(size),
        )
    }

    // -- the picker ---------------------------------------------------------------------

    /// The model picker's dialog, for the step in `picking`.
    pub(super) fn picker_dialog(self) -> impl IntoElement {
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

fn game_label(size: GameChoice) -> String {
    match size {
        GameChoice::Small => t!("job.game.small"),
        GameChoice::Medium => t!("job.game.medium"),
        GameChoice::Large => t!("job.game.large"),
    }
}

fn game_hint(size: GameChoice) -> String {
    match size {
        GameChoice::Small => t!("job.game.small_hint"),
        GameChoice::Medium => t!("job.game.medium_hint"),
        GameChoice::Large => t!("job.game.large_hint"),
    }
}
