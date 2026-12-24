//! Rows of the form's groups that `ui::rows` has no ready-made one for.

use nsh_core::prelude::*;

use crate::ui::{divider, label, rem, with_hint};

/// How far the rows that belong to another one are indented, in rems.
pub(super) const SUB: f32 = 2.5;
/// The same for those that belong to an indented one.
pub(super) const SUB_SUB: f32 = 3.5;

/// The words of a row: `name`, with `below` under it.
pub(super) fn words(name: impl IntoElement, below: impl IntoElement) -> View {
    view().gap(rem(0.125)).child(name).child(below)
}

/// The name of an option with a hint beside it, for what doesn't fit in a caption.
pub(super) fn hinted(
    name: impl IntoReactive<SharedString>,
    hint: impl IntoReactive<SharedString>,
) -> View {
    with_hint(label(name).flex_shrink(1.0), hint)
}

/// `row` with the line above it that parts it from the one before.
pub(super) fn below(row: impl IntoElement) -> View {
    view().child(divider().mx(rem(1.0))).child(row)
}

/// Rows that follow another one of their group while `on`.
pub(super) fn more_rows(
    on: impl IntoReactive<bool>,
    rows: impl Fn() -> Vec<View> + 'static,
) -> AnyElement {
    when(on, move || {
        view().children(rows().into_iter().map(below).collect::<Vec<_>>())
    })
    .into_element()
}
