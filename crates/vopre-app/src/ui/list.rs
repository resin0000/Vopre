//! Long lists.

use nsh_core::prelude::*;

use super::rem;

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
        .estimated_item_size(height)
        .flex_1()
}
