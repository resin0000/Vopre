//! "Models for this job": every model the page and its options need, and whether it is there. The
//! card comes after all that changes it, so that it doesn't move what is being pressed.

use nsh_core::prelude::*;
use vopre_core::job::{ModelRole, StartPage};

use super::{Create, texts};
use crate::shared::{ModelRow, ModelState, model_list, role_label};
use crate::t;
use crate::ui::{Tone, card_title, rem, row, secondary, tag, titled_group};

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
                .filter_map(|(id, role)| {
                    let state = self.job.models_state([&id]);
                    listed(role, state).then(|| ModelRow {
                        name: engine.catalog.display_name(&id).to_string().into(),
                        role: Some(role_label(role).into()),
                        state,
                    })
                })
                .collect()
        })
    }

    pub(super) fn job_models(self, page: StartPage) -> View {
        let models = self.models_of(page);
        let title = row()
            .child(card_title(|| t!("job.models.title")))
            .child(tag(Tone::Neutral, move || {
                models.with(Vec::len).to_string()
            }))
            .child(view().flex_1())
            .child(secondary(move || texts::to_download(&models.get())));
        titled_group(
            title,
            [view()
                .px(rem(1.0))
                .py(rem(0.75))
                .child(model_list(move || models.get()))],
        )
    }
}

/// audio-separator's model lists are its own catalog, not a model: they show only while they
/// still have to be downloaded, so that the download total stays right.
fn listed(role: ModelRole, state: ModelState) -> bool {
    role != ModelRole::SepLists || state != ModelState::Installed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_lists_show_only_while_missing() {
        let download = ModelState::Download { bytes: 1 };
        assert!(!listed(ModelRole::SepLists, ModelState::Installed));
        assert!(listed(ModelRole::SepLists, download));
    }
}
