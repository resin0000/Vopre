//! The model library: search, download, delete. Opened over the job screen.
//!
//! STUB: the contract below is final, the content isn't there yet. See CONTRACT.md.
#![allow(dead_code, reason = "stub: remove when the screen is ported")]

pub mod picker;

use std::sync::Arc;

use nsh_core::prelude::*;
use vopre_core::engine::Engine;
use vopre_protocol::SepStep;

use crate::activity::Activity;
use crate::t;
use crate::ui::{Icon, body_text, button, card, heading, page, row};

pub struct ModelsProps {
    pub engine: Arc<Engine>,
    pub activity: Activity,
}

pub enum ModelsEvent {
    /// Back to the job screen (the button or Escape).
    Back,
}

/// Made the first time it is opened and kept while the engine runs, so a download goes on after
/// going back. This screen also: keeps `activity.set_library_busy` true while it downloads or
/// deletes, calls `activity.models_changed()` after installing or deleting, follows
/// `activity.models_revision()`, and cancels its work in a `cleanup`.
#[derive(Clone, Copy)]
pub struct Models {
    scope: Owner,
    step: Signal<Option<SepStep>>,
    emit: Stored<Box<dyn Fn(ModelsEvent)>>,
}

impl Models {
    pub fn new(props: ModelsProps, on_event: impl Fn(ModelsEvent) + 'static) -> Self {
        let _ = props;
        Self {
            scope: Owner::current(),
            step: signal(None),
            emit: stored(Box::new(on_event)),
        }
    }

    /// The library is about to show: read what is installed, look up sizes, focus the search box.
    /// `step` first filters the list to the models of that step.
    pub fn show(self, step: Option<SepStep>) {
        self.step.set(step);
    }

    /// The library was closed: stop looking up sizes. A download keeps going.
    pub fn hide(self) {}

    fn emit(self, event: ModelsEvent) {
        self.emit.with(|emit| emit(event));
    }

    pub fn view(self) -> AnyElement {
        on_key("escape", move |_| self.emit(ModelsEvent::Back));
        page(
            88.0,
            card()
                .child(
                    row()
                        .child(
                            button(|| t!("models.back"))
                                .ghost()
                                .icon(Icon::ArrowLeft)
                                .on_press(move || self.emit(ModelsEvent::Back)),
                        )
                        .child(heading(|| t!("models.title"))),
                )
                .child(body_text("Stub: models/")),
        )
        .into_element()
    }
}
