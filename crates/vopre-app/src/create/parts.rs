//! Rows of the form's groups that `ui::rows` has no ready-made one for.

use nsh_core::prelude::*;

use crate::ui::{
    Icon, card_radius, divider, focus_ring, icon, label, rem, secondary_color, subtle_color,
    with_hint,
};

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

/// A row that leads to another page.
pub(super) fn link_row(
    name: impl IntoReactive<SharedString>,
    on_press: impl Fn() + 'static,
) -> View {
    view().child(pressed_row(
        name,
        1.0,
        None,
        || Icon::ChevronRight,
        on_press,
    ))
}

/// A row that opens and closes those that follow it, `indent` rems in.
pub(super) fn expander(
    name: impl IntoReactive<SharedString>,
    open: Signal<bool>,
    indent: f32,
) -> View {
    let chevron = move || {
        if open.get() {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        }
    };
    view().child(pressed_row(name, indent, Some(open), chevron, move || {
        open.update(|open| *open = !*open);
    }))
}

fn pressed_row(
    name: impl IntoReactive<SharedString>,
    indent: f32,
    open: Option<Signal<bool>>,
    glyph: impl Fn() -> Icon + 'static,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let name = name.into_reactive();
    let spoken = name.clone();
    let glyph = computed(move || Some(glyph()));
    let row = nsh_base::button()
        .on_press(on_press)
        .accessibility_label(move || Some(spoken.get()))
        .flex_row()
        .items_center()
        .gap(rem(1.0))
        .min_h(rem(3.25))
        .pl(rem(indent))
        .pr(rem(1.0))
        .py(rem(0.625))
        .rounded(card_radius())
        .hover(|s| s.bg(subtle_color))
        .focus_visible(focus_ring)
        .child(label(name).flex_1().min_w_0())
        .child(dynamic(move || {
            glyph
                .get()
                .map(|glyph| icon(glyph, 0.875).text_color(secondary_color))
        }));
    match open {
        Some(open) => row.expanded(move || Some(open.get())).into_element(),
        None => row.into_element(),
    }
}
