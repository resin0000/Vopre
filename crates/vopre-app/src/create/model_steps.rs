//! The models chosen by hand: a row for each step, beside the options the step belongs to, and the
//! picker they open.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_core::settings::GameChoice;
use vopre_protocol::{GameSize, JobMode, SepStep};

use super::Create;
use super::parts::words;
use crate::models::picker::{self, ModelPicker, PickerEvent, PickerProps};
use crate::shared::{ModelState, model_notes, model_status, step_label};
use crate::t;
use crate::ui::{
    Choice, Tone, button, custom_row, dialog, label, rem, row, secondary, segments, switch, tag,
};

impl Create {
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

    /// One step: its name, the model with its architecture, state and note, and "Change…".
    pub(super) fn step_row(self, step: SepStep) -> View {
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
        let off = || secondary(|| t!("job.sep.dereverb_off_hint"));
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
                .child(when(enabled, change))
                .children((step == SepStep::Dereverb).then(toggle)),
        )
    }

    pub(super) fn transcription_row(self) -> View {
        let state = move || {
            let engine = self.job.engine();
            let size: GameSize = self.job.option(|o| o.game()).into();
            let ids = engine.catalog.game_sizes.get(size.as_str());
            self.job.models_state(ids.into_iter().flatten())
        };
        let sizes = segments(
            || t!("job.game.title"),
            move || self.job.option(|o| o.manual.game),
            GameChoice::ALL.map(|size| {
                Choice::new(size, move || game_label(size)).tooltip(move || game_hint(size))
            }),
            false,
            move |size| self.job.update_options(|o| o.manual.game = size),
        );
        custom_row(
            words(
                secondary(|| t!("job.game.title")),
                row()
                    .flex_wrap()
                    .child(tag(Tone::Neutral, "GAME"))
                    .child(model_status(state)),
            ),
            sizes,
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
