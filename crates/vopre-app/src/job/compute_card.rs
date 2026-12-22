//! Low-emphasis compute device card in the right workspace panel: shows GPU status with a
//! neutral muted pill, GPU/CPU inference switch (NVIDIA or Apple Silicon), and GPU duty limit
//! slider (NVIDIA only: the limit throttles CUDA work, so it is hidden without a CUDA GPU).

use super::*;

impl JobView {
    pub(super) fn render_compute_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let status = self.engine.info.device.status;
        let has_gpu = status.has_gpu();
        let has_cuda = matches!(status, DeviceStatus::Cuda);
        let active_gpu = has_gpu && self.job.use_gpu;
        let status_text: SharedString = if active_gpu {
            device_text(&self.engine.info.device).into()
        } else {
            t!("job.compute.cpu_active").into_owned().into()
        };
        let dot_color = if active_gpu {
            theme.success
        } else {
            theme.muted_foreground
        };
        let limit_text: SharedString = format!("{}%", self.job.gpu_limit_pct).into();

        v_flex()
            .w_full()
            .max_w(rems(28.))
            .gap_2p5()
            .p_3()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(
                        Label::new(t!("job.compute.title"))
                            .text_xs()
                            .font_semibold(),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .child(div().size(px(6.)).rounded_full().bg(dot_color))
                            .child(
                                Label::new(status_text)
                                    .text_xs()
                                    .text_color(crate::theme::secondary_text(cx)),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(Label::new(t!("job.compute.mode")).text_xs())
                    .child(
                        div().w(rems(11.)).child(
                            ButtonGroup::new("compute-mode")
                                .xsmall()
                                .w_full()
                                .disabled(busy || !has_gpu)
                                .child(segment(
                                    "compute-gpu",
                                    t!("job.compute.gpu"),
                                    self.job.use_gpu && has_gpu,
                                ))
                                .child(segment(
                                    "compute-cpu",
                                    t!("job.compute.cpu"),
                                    !self.job.use_gpu || !has_gpu,
                                ))
                                .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                                    let want_gpu = picked.first().copied() != Some(1);
                                    this.set_compute(want_gpu, this.job.gpu_limit_pct, cx);
                                })),
                        ),
                    ),
            )
            .when(has_cuda, |el| {
                el.child(
                    h_flex()
                        .gap_2()
                        .child(Label::new(t!("job.compute.limit")).text_xs().flex_none())
                        .child(
                            div().flex_1().min_w_0().child(
                                Slider::new(&self.gpu_limit)
                                    .disabled(busy || !active_gpu)
                                    .accessibility_label(t!("job.compute.limit").into_owned()),
                            ),
                        )
                        .child(
                            div().w(rems(2.75)).flex_none().child(
                                Label::new(limit_text)
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground),
                            ),
                        ),
                )
            })
            .into_any_element()
    }
}

/// One line about the compute device.
fn device_text(device: &DeviceInfo) -> String {
    match device.status {
        DeviceStatus::Cuda => t!(
            "device.cuda",
            name = device.gpu_name.as_deref().unwrap_or("NVIDIA")
        )
        .into_owned(),
        DeviceStatus::Mps => t!(
            "device.mps",
            name = device.gpu_name.as_deref().unwrap_or("Apple GPU")
        )
        .into_owned(),
        DeviceStatus::CpuBuild => t!("device.cpu_build").into_owned(),
        DeviceStatus::NoGpu => t!("device.no_gpu").into_owned(),
        DeviceStatus::Unknown => t!("device.unknown").into_owned(),
    }
}
