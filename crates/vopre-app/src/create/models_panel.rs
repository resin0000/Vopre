//! "Models for this job": every model the page and its options need, in a card that opens.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_core::units;

use super::Create;
use crate::shared::{ModelRow, ModelState, model_list, role_label};
use crate::t;
use crate::ui::{
    Icon, card, collapsible, disclosure_button, icon, muted, row, ruled, small_title, success_color,
};

impl Create {
    pub(super) fn job_models(self, page: StartPage) -> View {
        let models = computed(move || {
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
                .collect::<Vec<_>>()
        });
        // How many bytes to download; `None` when all are there.
        let missing = computed(move || {
            models.with(|models| {
                let mut missing = None;
                for model in models {
                    if let ModelState::Download { bytes } = model.state {
                        *missing.get_or_insert(0) += bytes;
                    }
                }
                missing
            })
        });
        let complete = computed(move || missing.get().is_none());
        let summary = move || match missing.get() {
            None => t!("job.models.all_installed"),
            Some(0) => t!("job.models.to_download_unknown"),
            Some(bytes) => t!("job.models.to_download", size = units::bytes(bytes)),
        };
        let open = self.show_job_models;
        let title = move || t!("job.models.title", count = models.with(Vec::len));
        card()
            .gap_1()
            .px_2()
            .py_1()
            .child(
                row()
                    .gap_1()
                    .child(disclosure_button(open, title))
                    .child(small_title(title).flex_1())
                    .child(when(complete, || {
                        icon(Icon::CircleCheck, 0.75).text_color(success_color)
                    }))
                    .child(muted(summary).text_color(move || {
                        if complete.get() {
                            success_color()
                        } else {
                            theme().muted_foreground
                        }
                    })),
            )
            .child(collapsible(open, move || {
                ruled(view()).pb_1().child(model_list(move || models.get()))
            }))
    }
}
