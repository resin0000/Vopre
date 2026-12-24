//! "Models for this job": every model the page and its options need.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;

use super::{Create, texts};
use crate::shared::{ModelRow, model_list, role_label};
use crate::t;
use crate::ui::{group, rem, secondary};

impl Create {
    /// In download order.
    pub(super) fn models_of(self, page: StartPage) -> Memo<Vec<ModelRow>> {
        computed(move || {
            let (engine, form) = (self.job.engine(), self.form());
            let models = self
                .job
                .read(|model| model.page_models(page, &engine.catalog, &form));
            models
                .into_iter()
                .map(|(id, role)| ModelRow {
                    name: engine.catalog.display_name(&id).to_string().into(),
                    role: Some(role_label(role).into()),
                    state: self.job.models_state([&id]),
                })
                .collect()
        })
    }

    pub(super) fn job_models(self, page: StartPage) -> View {
        let models = self.models_of(page);
        group(
            move || t!("job.models.title", count = models.with(Vec::len)),
            [view()
                .px(rem(1.0))
                .py(rem(0.75))
                .gap(rem(0.625))
                .child(model_list(move || models.get()))
                .child(secondary(move || texts::to_download(&models.get())))],
        )
    }
}
