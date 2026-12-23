//! Left sidebar layout: composes shared source, active tab panel (3-stem separation or MMO),
//! unified collapsible model list, and the Start action.

use super::*;

impl JobView {
    pub(super) fn render_start(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.is_busy();
        let blocker = if busy { None } else { self.start_blocker(cx) };
        let label = match self.job.mode {
            JobMode::Mmo => t!("job.mmo.start"),
            JobMode::Separate if self.job.source_kind == SourceKind::Song => t!("job.start_redo"),
            JobMode::Separate => t!("job.start"),
        };
        // Project files also work without MIDI (just the three stems), so the box stays.
        let export_box = (self.job.mode == JobMode::Separate).then(|| self.render_export_box(cx));
        let storage_box =
            (self.job.source_kind != SourceKind::Song).then(|| self.render_storage_box(cx));
        let job_models = self.render_job_models(cx);
        let theme = cx.theme();
        v_flex()
            .flex_none()
            .gap_2()
            .p_4()
            .border_t_1()
            .border_color(theme.border)
            .when_some(export_box, |el, box_el| el.child(box_el))
            .when_some(storage_box, |el, box_el| el.child(box_el))
            .child(job_models)
            .when_some(blocker.clone(), |el, text| {
                el.child(
                    h_flex()
                        .gap_1()
                        .child(
                            Icon::new(IconName::Info)
                                .small()
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            Label::new(text)
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        ),
                )
            })
            .child(
                Button::new("start-job")
                    .primary()
                    .large()
                    .w_full()
                    .icon(IconName::Play)
                    .label(label)
                    .loading(busy)
                    .disabled(busy || blocker.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
            )
            .child(
                h_flex()
                    .gap_1()
                    .justify_center()
                    .child(Kbd::label("Ctrl+Enter"))
                    .child(
                        Label::new(t!("job.start_shortcut"))
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    ),
            )
    }

    pub(super) fn render_options(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .w(rems(27.))
            .flex_none()
            .h_full()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .id("job-options")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .p_4()
                            .gap_4()
                            .child(self.render_source(cx))
                            .when(self.job.mode == JobMode::Separate, |el| {
                                el.when(self.job.source_kind != SourceKind::Song, |el| {
                                    el.child(self.render_separation(cx))
                                })
                                .when(
                                    self.job.source_kind == SourceKind::Song
                                        && self.job.options.is_manual()
                                        && self.job.options.effective_main_midi(),
                                    |el| el.child(self.render_manual(cx)),
                                )
                                .child(self.render_bpm_card(cx))
                                .child(self.render_midi_card(cx))
                                .child(self.render_lyric_card(cx))
                            })
                            .when(self.job.mode == JobMode::Mmo, |el| {
                                el.child(self.render_mmo_panel(cx))
                            }),
                    ),
            )
            .child(self.render_start(cx))
    }
}
