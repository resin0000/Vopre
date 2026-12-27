//! The rows only this page has.

use nsh_core::prelude::*;

use crate::ui::{full_text_on_hover, label, rem, row, secondary};

/// The line below a name in `ui::option_row`.
pub(super) fn caption(text: impl IntoReactive<SharedString>) -> Option<Reactive<SharedString>> {
    Some(text.into_reactive())
}

/// `ui::option_row` for a folder: the path is cut off at the edge, whole on hover.
pub(super) fn folder_row(
    name: fn() -> String,
    path: impl IntoReactive<SharedString>,
    control: impl IntoElement,
) -> View {
    row()
        .role(AccessibilityRole::Group)
        .label(name)
        .gap(rem(1.0))
        .min_h(rem(3.25))
        .px(rem(1.0))
        .py(rem(0.625))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap(rem(0.125))
                .child(label(name))
                .child(full_text_on_hover(path, secondary)),
        )
        .child(view().flex_none().child(control))
}
