//! What jobs run on, GPU or CPU (NVIDIA or Apple Silicon), and the GPU load limit (it throttles
//! CUDA work, so only with an NVIDIA GPU).

use nsh_core::prelude::*;
use vopre_core::settings::{MAX_GPU_LIMIT_PCT, MIN_GPU_LIMIT_PCT};
use vopre_protocol::{DeviceInfo, DeviceStatus};

use super::SettingsScreen;
use super::parts::caption;
use crate::t;
use crate::ui::{Choice, group, option_row, rem, row, segments, slider, value_text, view_of_width};

impl SettingsScreen {
    pub(super) fn processing(self) -> View {
        let status = self.job.engine().info.device.status;
        let has_gpu = status.has_gpu();
        let on_gpu = computed(move || has_gpu && self.job.read(|model| model.use_gpu));
        let device = move || {
            let device = if on_gpu.get() || !has_gpu {
                device_text(&self.job.engine().info.device)
            } else {
                t!("job.compute.cpu_active")
            };
            if self.job.busy.get() {
                format!("{device} · {}", t!("settings_tab.after_job"))
            } else {
                device
            }
        };
        let limit_row = matches!(status, DeviceStatus::Cuda).then(|| {
            option_row(
                || t!("job.compute.limit"),
                caption(|| t!("settings_tab.processing.limit_hint")),
                self.gpu_limit(on_gpu),
            )
        });
        let run_on = option_row(
            || t!("settings_tab.processing.run_on"),
            caption(device),
            segments(
                || t!("settings_tab.processing.run_on"),
                on_gpu,
                [Choice::new(true, "GPU"), Choice::new(false, "CPU")],
                move || self.job.busy.get() || !has_gpu,
                move |use_gpu| {
                    let limit = self.job.model.with(|model| model.gpu_limit_pct);
                    self.job.set_compute(use_gpu, limit);
                },
            ),
        );
        group(
            || t!("settings_tab.processing.title"),
            [run_on].into_iter().chain(limit_row),
        )
    }

    fn gpu_limit(self, on_gpu: Memo<bool>) -> View {
        let limit = move || self.job.read(|model| model.gpu_limit_pct);
        row()
            .gap(rem(0.75))
            .child(view_of_width(11.0).child(slider(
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
            )))
            .child(
                view_of_width(2.75)
                    .items_end()
                    .child(value_text(move || format!("{}%", limit()))),
            )
    }
}

/// One line about the compute device.
fn device_text(device: &DeviceInfo) -> String {
    let name = |fallback: &str| device.gpu_name.clone().unwrap_or(fallback.to_owned());
    match device.status {
        DeviceStatus::Cuda => t!("device.cuda", name = name("NVIDIA")),
        DeviceStatus::Mps => t!("device.mps", name = name("Apple GPU")),
        DeviceStatus::CpuBuild => t!("device.cpu_build"),
        DeviceStatus::NoGpu => t!("device.no_gpu"),
        DeviceStatus::Unknown => t!("device.unknown"),
    }
}
