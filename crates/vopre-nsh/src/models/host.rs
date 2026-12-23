//! Debug builds with `VOPRE_MODELS_HOST` set: a bar below the library that opens the picker and
//! plays the job screen. For working on `src/models/` alone.

use nsh_core::prelude::*;
use vopre_protocol::SepStep;

use super::Models;
use super::picker::{self, ModelPicker, PickerEvent, PickerProps};
use crate::ui::{button, dialog, label, row};

impl Models {
    pub(super) fn host_bar(self) -> Option<View> {
        std::env::var_os("VOPRE_MODELS_HOST")?;
        let step = signal(None::<SepStep>);
        let set_step = move |to: Option<SepStep>| {
            step.set(to);
            self.covered.set(to.is_some());
        };
        let last = signal(String::from("nothing chosen"));
        let open = move |to| {
            button(format!("Host {to:?}"))
                .small()
                .on_press(move || set_step(Some(to)))
        };
        let bar = row()
            .flex_none()
            .px_6()
            .py_1()
            .child(open(SepStep::Vocals))
            .child(open(SepStep::Karaoke))
            .child(open(SepStep::Dereverb))
            .child(button("Host job busy").small().on_press(move || {
                let busy = untracked(|| self.activity.is_job_busy());
                self.activity.set_job_busy(!busy);
            }))
            .child(
                button("Host models changed")
                    .small()
                    .on_press(move || self.activity.models_changed()),
            )
            .child(label(move || {
                let revision = self.activity.models_revision();
                let busy = self.activity.is_library_busy();
                format!("{} | revision {revision} | library busy {busy}", last.get())
            }))
            .child(dialog(
                move || step.get().is_some(),
                move || step.get().map(picker::title).unwrap_or_default(),
                picker::WIDTH,
                move || set_step(None),
                move || {
                    let engine = self.engine.get();
                    let step_now = step.get_untracked().unwrap_or(SepStep::Vocals);
                    let ids = engine.catalog.separators_for(step_now);
                    let props = PickerProps {
                        step: step_now,
                        current: ids.get(2).map(|id| (*id).to_owned()),
                        missing: engine.missing(&ids).into_iter().collect(),
                        known_sizes: vopre_env::known_sizes(engine.data(), &engine.catalog, &ids),
                        engine: engine.clone(),
                    };
                    ModelPicker::new(props, move |event| {
                        last.set(match event {
                            PickerEvent::Chosen(step, id) => format!("chosen {step:?} {id}"),
                            PickerEvent::Cancelled => "cancelled".to_owned(),
                        });
                        set_step(None);
                    })
                    .view()
                },
            ));
        Some(bar)
    }
}
