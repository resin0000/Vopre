//! Changes of the options and the compute device, and which models are installed.

use nsh_core::prelude::*;
use vopre_core::settings::JobOptions;

use super::{JobEvent, JobHandle};
use crate::shared::ModelState;

impl JobHandle {
    // -- options ------------------------------------------------------------------------

    pub fn update_options(self, edit: impl FnOnce(&mut JobOptions)) {
        if self.change(|model| model.edit_options(edit)) {
            let options = self.model.with(|model| model.options.clone());
            self.send(JobEvent::OptionsChanged(Box::new(options)));
        }
    }

    pub fn set_compute(self, use_gpu: bool, gpu_limit_pct: u32) {
        if self.change(|model| model.set_compute(use_gpu, gpu_limit_pct)) {
            let gpu_limit_pct = self.model.with(|model| model.gpu_limit_pct);
            self.send(JobEvent::ComputeChanged {
                use_gpu,
                gpu_limit_pct,
            });
        }
    }

    // -- models -------------------------------------------------------------------------

    pub fn refresh_models(self) {
        let engine = self.engine();
        self.change(|model| {
            model.refresh_models(engine.data(), &engine.catalog);
            true
        });
    }

    /// Check again whenever the library (or a download of ours) installed or deleted models.
    pub(super) fn follow_installed_models(self) {
        let seen = stored(untracked(|| self.activity.models_revision()));
        effect(move || {
            let revision = self.activity.models_revision();
            if seen.replace(revision) != revision {
                untracked(|| self.refresh_models());
            }
        });
    }

    /// Installed when all of `ids` are, else what downloading the missing ones costs. Tracked.
    pub fn models_state<'a>(self, ids: impl IntoIterator<Item = &'a String>) -> ModelState {
        let engine = self.engine();
        let missing = self.read(|model| model.missing_among(&engine.catalog, ids));
        if missing.ids.is_empty() {
            ModelState::Installed
        } else {
            ModelState::Download {
                bytes: missing.bytes,
            }
        }
    }
}
