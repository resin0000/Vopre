//! First run: pick a language (only the very first time) and the data folder.
//!
//! STUB: the contract below is final, the content isn't there yet. See CONTRACT.md.
#![allow(dead_code, reason = "stub: remove when the screen is ported")]

use std::path::PathBuf;

use nsh_core::prelude::*;
use vopre_protocol::Language;

use crate::t;
use crate::ui::{body_text, card, code, heading, page};

pub struct FirstRunProps {
    /// The folder to suggest.
    pub initial: PathBuf,
    /// Start with the language step (the very first launch). Changing the data folder later goes
    /// straight to the folder step.
    pub ask_language: bool,
}

pub enum FirstRunEvent {
    /// A language was picked: the shell switches the UI at once.
    Language(Language),
    /// The folder was created and saved as the choice (`vopre_env::location::save_data_dir`, by
    /// this screen). The shell loads its settings and replaces this screen with setup.
    Chosen(PathBuf),
}

#[derive(Clone, Copy)]
pub struct FirstRun {
    scope: Owner,
    path: Signal<String>,
    ask_language: bool,
    emit: Stored<Box<dyn Fn(FirstRunEvent)>>,
}

impl FirstRun {
    pub fn new(props: FirstRunProps, on_event: impl Fn(FirstRunEvent) + 'static) -> Self {
        Self {
            scope: Owner::current(),
            path: signal(props.initial.display().to_string()),
            ask_language: props.ask_language,
            emit: stored(Box::new(on_event)),
        }
    }

    pub fn view(self) -> AnyElement {
        page(
            40.0,
            card()
                .child(heading(|| t!("first_run.title")))
                .child(body_text("Stub: first_run/"))
                .child(code(move || self.path.get())),
        )
        .into_element()
    }
}
