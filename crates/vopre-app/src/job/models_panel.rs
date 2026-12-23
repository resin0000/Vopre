//! Single collapsible accordion card listing every model the active tab + options require.

use super::*;

impl JobView {
    pub(super) fn render_job_models(&self, cx: &mut Context<Self>) -> AnyElement {
        let catalog = &self.engine.catalog;
        let models = self.job.job_models(catalog, &self.form(cx));
        let MissingModels { bytes, unknown, .. } = self
            .job
            .missing_among(catalog, models.iter().map(|(id, _)| id));
        let state = self.models_state(models.iter().map(|(id, _)| id));
        let all_installed = matches!(state, ModelState::Installed);
        let summary: SharedString = match state {
            ModelState::Installed => t!("job.models.all_installed").into_owned().into(),
            ModelState::Download { .. } if unknown > 0 && bytes == 0 => {
                t!("job.models.to_download_unknown").into_owned().into()
            }
            ModelState::Download { .. } => t!("job.models.to_download", size = units::bytes(bytes))
                .into_owned()
                .into(),
        };
        let rows: Vec<ModelRow> = models
            .iter()
            .map(|(id, role)| ModelRow {
                name: self.engine.catalog.display_name(id).to_string().into(),
                role: Some(role_label(*role)),
                state: self.model_state(id),
            })
            .collect();
        let open = self.show_job_models;
        let theme = cx.theme();
        v_flex()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .child(
                h_flex()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .justify_between()
                    .child(
                        Button::new("toggle-job-models")
                            .ghost()
                            .xsmall()
                            .icon(if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .label(t!("job.models.title", count = rows.len()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_job_models = !this.show_job_models;
                                cx.notify();
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .pr_1()
                            .when(all_installed, |el| {
                                el.child(
                                    Icon::new(IconName::CircleCheck)
                                        .xsmall()
                                        .text_color(theme.success),
                                )
                            })
                            .child(Label::new(summary).text_xs().text_color(if all_installed {
                                theme.success
                            } else {
                                theme.muted_foreground
                            })),
                    ),
            )
            .when(open, |el| {
                el.child(
                    div()
                        .px_2()
                        .pb_2()
                        .pt_1()
                        .border_t_1()
                        .border_color(theme.border)
                        .child(ModelList::new(rows)),
                )
            })
            .into_any_element()
    }
}
