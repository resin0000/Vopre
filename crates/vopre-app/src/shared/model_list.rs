//! How the job, setup and picker screens show models: one model's install state ("Installed" or
//! "Download · 120 MB"), and a list of models with a role and that state.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::units;

use crate::t;
use crate::ui::{Icon, col, full_text_on_hover, icon, label, muted, row, success_color};

/// Whether a model is on disk, and if not what downloading it costs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelState {
    Installed,
    /// `bytes` is 0 when the size is unknown.
    Download {
        bytes: u64,
    },
}

/// "✓ Installed" or "↓ Download · 120 MB". Icon and text both carry the state.
pub fn model_status(state: impl Fn() -> ModelState + 'static) -> View {
    let state = computed(move || Some(state()));
    let installed = computed(move || state.get() == Some(ModelState::Installed));
    row()
        .flex_none()
        .gap_1()
        .child(
            when(installed, || {
                icon(Icon::CircleCheck, 0.75).text_color(success_color)
            })
            .otherwise(|| icon(Icon::ArrowDown, 0.75).text_color(|| theme().muted_foreground)),
        )
        .child(muted(move || match state.get() {
            Some(ModelState::Installed) => t!("models.status.installed"),
            Some(ModelState::Download { bytes }) if bytes > 0 => {
                t!("job.needs_download", size = units::bytes(bytes))
            }
            _ => t!("job.needs_download_unknown"),
        }))
}

/// One row of a [`model_list`].
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRow {
    pub name: SharedString,
    /// What the job uses it for ("Step 1", "Always used"); `None` hides the column.
    pub role: Option<SharedString>,
    pub state: ModelState,
}

/// Models as a compact table: name, role, state. The caller owns the frame and scrolling.
pub fn model_list(rows: impl Fn() -> Vec<ModelRow> + 'static) -> View {
    col().gap_1().child(each(
        move || rows().into_iter().enumerate().collect::<Vec<_>>(),
        |(ix, _)| *ix,
        |item, _| {
            row()
                .child(full_text_on_hover(move || item.get().1.name, label).flex_1())
                .child(muted(move || item.get().1.role.unwrap_or_default()))
                .child(model_status(move || item.get().1.state))
        },
    ))
}
