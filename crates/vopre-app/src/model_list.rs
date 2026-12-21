//! How the job and setup screens show models: one model's install state ("Installed" or
//! "Download · 120 MB"), and a list of models with a role and that state.

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use rust_i18n::t;

use crate::units;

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
#[derive(IntoElement)]
pub struct ModelStatus(pub ModelState);

impl RenderOnce for ModelStatus {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (icon, color, text) = match self.0 {
            ModelState::Installed => (
                IconName::CircleCheck,
                theme.success,
                t!("models.status.installed"),
            ),
            ModelState::Download { bytes: 0 } => (
                IconName::ArrowDown,
                theme.muted_foreground,
                t!("job.needs_download_unknown"),
            ),
            ModelState::Download { bytes } => (
                IconName::ArrowDown,
                theme.muted_foreground,
                t!("job.needs_download", size = units::bytes(bytes)),
            ),
        };
        h_flex()
            .flex_none()
            .gap_1()
            .child(Icon::new(icon).xsmall().text_color(color))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(text),
            )
    }
}

/// One row of a [`ModelList`].
#[derive(Debug, Clone)]
pub struct ModelRow {
    pub name: SharedString,
    /// What the job uses it for ("Step 1", "Always used"); `None` hides the column.
    pub role: Option<SharedString>,
    pub state: ModelState,
}

/// Models as a compact table: name, role, state. The caller owns the frame and scrolling.
#[derive(IntoElement)]
pub struct ModelList {
    rows: Vec<ModelRow>,
}

impl ModelList {
    pub fn new(rows: Vec<ModelRow>) -> Self {
        Self { rows }
    }
}

impl RenderOnce for ModelList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        v_flex()
            .gap_1()
            .children(self.rows.into_iter().enumerate().map(|(i, row)| {
                // Plain text in id'd rows: `Label`s with the same text share an a11y node id,
                // which panics in debug builds.
                h_flex()
                    .id(("model-row", i))
                    .gap_2()
                    .child(
                        crate::theme::full_text_on_hover(
                            div().flex_1().min_w_0().overflow_hidden(),
                            ("model-name", i),
                            row.name.clone(),
                        )
                        .child(div().text_sm().child(row.name)),
                    )
                    .children(row.role.map(|role| {
                        div()
                            .flex_none()
                            .child(div().text_xs().text_color(muted).child(role))
                    }))
                    .child(ModelStatus(row.state))
            }))
    }
}
