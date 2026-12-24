//! The compute device, under the idle screen: what is used, GPU or CPU (NVIDIA or Apple Silicon),
//! and the GPU load limit (it throttles CUDA work, so only with an NVIDIA GPU).

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::settings::{MAX_GPU_LIMIT_PCT, MIN_GPU_LIMIT_PCT};
use vopre_protocol::DeviceStatus;

use super::{Create, texts};
use crate::t;
use crate::ui::{
    Choice, MONO, card, muted, row, secondary, segments, slider, slider_row, small_title,
    success_color, view_of_width,
};

impl Create {
    pub(crate) fn compute_card(self) -> View {
        let status = self.job.engine().info.device.status;
        let has_gpu = status.has_gpu();
        let on_gpu = computed(move || has_gpu && self.job.read(|model| model.use_gpu));
        let limit = move || self.job.read(|model| model.gpu_limit_pct);
        let limit_row = matches!(status, DeviceStatus::Cuda).then(|| {
            slider_row(
                text(|| t!("job.compute.limit")).text_xs(),
                slider(
                    || t!("job.compute.limit"),
                    move || f64::from(limit()),
                    (
                        f64::from(MIN_GPU_LIMIT_PCT),
                        f64::from(MAX_GPU_LIMIT_PCT),
                        5.0,
                    ),
                    move || self.job.busy.get() || !on_gpu.get(),
                    move |v| {
                        let use_gpu = self.job.model.with(|model| model.use_gpu);
                        self.job.set_compute(use_gpu, v.round() as u32);
                    },
                ),
                2.75,
                muted(move || format!("{}%", limit())).font_family(MONO),
            )
        });
        card()
            .w_full()
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .child(small_title(|| t!("job.compute.title")))
                    .child(
                        row()
                            .gap(px(6.0))
                            .px_2()
                            .py(px(2.0))
                            .rounded_full()
                            .border_1()
                            .border_color(|| theme().border)
                            .bg(|| theme().background)
                            .child(view().size(px(6.0)).rounded_full().bg(move || {
                                if on_gpu.get() {
                                    success_color()
                                } else {
                                    theme().muted_foreground
                                }
                            }))
                            .child(secondary(move || {
                                if on_gpu.get() {
                                    texts::device(&self.job.engine().info.device)
                                } else {
                                    t!("job.compute.cpu_active")
                                }
                            })),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .child(text(|| t!("job.compute.mode")).text_xs())
                    .child(view_of_width(16.0).max_w(relative(1.0)).child(segments(
                        || t!("job.compute.mode"),
                        on_gpu,
                        [
                            Choice::new(true, || t!("job.compute.gpu")),
                            Choice::new(false, || t!("job.compute.cpu")),
                        ],
                        move || self.job.busy.get() || !has_gpu,
                        move |use_gpu| {
                            let limit = self.job.model.with(|model| model.gpu_limit_pct);
                            self.job.set_compute(use_gpu, limit);
                        },
                    ))),
            )
            .children(limit_row)
    }
}
