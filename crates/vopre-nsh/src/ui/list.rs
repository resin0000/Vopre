//! Long lists and parts that open and close.

use nsh_core::prelude::*;

use super::{Button, Icon, icon_button, rem};

/// The chevron that opens and closes a part of a card. `name` says what it opens.
pub fn disclosure_button(open: Signal<bool>, name: impl IntoReactive<SharedString>) -> Button {
    icon_button(
        move || {
            if open.get() {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            }
        },
        name,
    )
    .xsmall()
    .on_press(move || open.update(|open| *open = !*open))
}

/// A part that shows while `open`. Its content is made anew each time, so what it edits lives in
/// the screen's signals, not in the part.
pub fn collapsible<E: IntoElements>(
    open: impl IntoReactive<bool>,
    content: impl Fn() -> E + 'static,
) -> AnyElement {
    when(open, content).into_element()
}

/// A scrolling list of rows of one height (rems) of which only the visible ones exist: for the
/// model library, not for a handful of rows. `row(at)` runs once per visible cell and the cell
/// is used again for other rows, so read `at.index()` inside the bindings, never outside.
/// Fills its parent, which must have a height (`.flex_1().min_h_0()`).
pub fn virtual_list<E: IntoElement>(
    count: impl IntoReactive<usize>,
    row_height: f32,
    row: impl Fn(Position) -> E + 'static,
) -> List {
    let height = rem(row_height);
    list(count, move |at| view().h(height).child(row(at)))
        .estimated_item_size(px(row_height * 16.0))
        .flex_1()
}
