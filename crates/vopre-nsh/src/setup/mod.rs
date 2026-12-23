//! Setup: install the Python environment, start the engine, download the first models.
//!
//! STUB: the contract below is final, the content isn't there yet. See CONTRACT.md.
#![allow(dead_code, reason = "stub: remove when the screen is ported")]

use std::path::PathBuf;
use std::sync::Arc;

use nsh_core::prelude::*;
use vopre_core::engine::Engine;
use vopre_core::settings::Tier;
use vopre_env::SourceMode;
use vopre_sidecar::Event;

use crate::t;
use crate::ui::{body_text, button, card, heading, page, row};

pub struct SetupProps {
    pub data_root: PathBuf,
    pub source: SourceMode,
    /// The tier the settings have, and whether the user still has to choose one
    /// (`SetupModel::new` takes both).
    pub tier: Tier,
    pub tier_pending: bool,
}

pub enum SetupEvent {
    /// The engine runs and has what it needs. The shell owns it from here and replaces this
    /// screen with the job screen. The last event of this screen.
    Ready {
        engine: Arc<Engine>,
        events: flume::Receiver<Event>,
    },
    /// The user downloaded this tier's models; the job screen should start on it. Comes before
    /// `Ready`.
    TierChosen(Tier),
    /// Back to choosing the data folder.
    ChangeFolder,
}

/// Work starts in [`Setup::new`] and is cancelled (`SetupModel::cancel`, in a `cleanup`) when
/// the shell drops the screen. An engine that was started but not handed over with `Ready` must be
/// killed there too. The engine starts in the language of that moment:
/// `untracked(crate::i18n::language)`.
#[derive(Clone, Copy)]
pub struct Setup {
    scope: Owner,
    data_root: Stored<PathBuf>,
    emit: Stored<Box<dyn Fn(SetupEvent)>>,
}

impl Setup {
    pub fn new(props: SetupProps, on_event: impl Fn(SetupEvent) + 'static) -> Self {
        Self {
            scope: Owner::current(),
            data_root: stored(props.data_root),
            emit: stored(Box::new(on_event)),
        }
    }

    fn emit(self, event: SetupEvent) {
        self.emit.with(|emit| emit(event));
    }

    pub fn view(self) -> AnyElement {
        page(
            44.0,
            card()
                .child(heading(move || {
                    let folder = self.data_root.get().display().to_string();
                    t!("setup.title", folder = folder)
                }))
                .child(body_text("Stub: setup/"))
                .child(
                    row().child(
                        button(|| t!("setup.change_folder"))
                            .on_press(move || self.emit(SetupEvent::ChangeFolder)),
                    ),
                ),
        )
        .into_element()
    }
}
