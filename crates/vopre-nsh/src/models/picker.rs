//! Pick the model for one separation step, in a dialog of the job screen.
//!
//! STUB: the contract below is final, the content isn't there yet. See CONTRACT.md.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use nsh_core::prelude::*;
use vopre_core::engine::Engine;
use vopre_protocol::SepStep;

use crate::shared::step_label;
use crate::t;
use crate::ui::{body_text, button, col, dialog_actions};

/// How wide the job screen makes the dialog, in rems.
pub const WIDTH: f32 = 56.0;

pub struct PickerProps {
    pub engine: Arc<Engine>,
    pub step: SepStep,
    /// The model the step uses now; the highlight starts on it.
    pub current: Option<String>,
    /// Models that aren't installed.
    pub missing: HashSet<String>,
    /// Download sizes known already; the picker looks up the others of this step.
    pub known_sizes: BTreeMap<String, u64>,
}

pub enum PickerEvent {
    /// Use this model for the step. The job screen closes the dialog.
    Chosen(SepStep, String),
    /// The Cancel button. (Escape and a press outside close the dialog itself.)
    Cancelled,
}

/// Made by the job screen inside the dialog's content, so all of it, the size lookup too
/// (`cleanup`), ends when the dialog closes:
///
/// ```ignore
/// dialog(
///     move || step.get().is_some(),
///     move || step.get().map(picker::title).unwrap_or_default(),
///     picker::WIDTH,
///     move || step.set(None),
///     move || ModelPicker::new(props(), move |event| ..).view(),
/// )
/// ```
#[derive(Clone, Copy)]
pub struct ModelPicker {
    emit: Stored<Box<dyn Fn(PickerEvent)>>,
}

/// The dialog's title. Reads the language, like `t!`.
pub fn title(step: SepStep) -> String {
    t!("picker.title", step = step_label(step))
}

impl ModelPicker {
    pub fn new(props: PickerProps, on_event: impl Fn(PickerEvent) + 'static) -> Self {
        let _ = props;
        Self {
            emit: stored(Box::new(on_event)),
        }
    }

    /// Everything below the title, with the buttons.
    pub fn view(self) -> AnyElement {
        col()
            .child(body_text("Stub: models/picker.rs"))
            .child(
                dialog_actions().child(button(|| t!("picker.cancel")).on_press(move || {
                    self.emit.with(|emit| emit(PickerEvent::Cancelled));
                })),
            )
            .into_element()
    }
}
