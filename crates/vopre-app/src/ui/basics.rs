//! Text, layout and the surfaces everything sits on.

use std::sync::atomic::{AtomicU32, Ordering};

use nsh_core::prelude::*;

use super::tokens::{
    body_size, card_fill, card_line, card_radius, control_color, control_radius, divider_color,
    follow_system, secondary_color, text_color,
};

/// The UI scale from the settings: 1.0 is 100%.
struct Scale(f32);

/// The bits of the scale set last, for the first [`Scale`]: written before the signal is made, the
/// first scale needs no signal write (nsh warns about those while the first view is made).
static LAST_SCALE: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());

impl Default for Scale {
    fn default() -> Self {
        Self(f32::from_bits(LAST_SCALE.load(Ordering::Relaxed)))
    }
}

/// Set the UI scale of the whole app (only the shell does).
///
/// nsh can zoom a whole window only from an embedding app, so this grows all text
/// (`set_font_scale`) and every length given in [`rem`]. The fixed steps (`.p_3()`, `.gap_2()`)
/// stay as they are, so use `.p(rem(0.75))`, `.gap(rem(0.5))`.
pub fn set_scale(scale: f32) {
    set_font_scale(Some(scale));
    LAST_SCALE.store(scale.to_bits(), Ordering::Relaxed);
    let current = global::<Scale>();
    if current.with_untracked(|current| current.0 != scale) {
        current.set(Scale(scale));
    }
}

/// The UI scale: 1.0 is 100%. Tracked.
pub fn scale() -> f32 {
    global::<Scale>().with(|scale| scale.0)
}

/// `n` rems that follow the UI scale: 16 px each at 100%. Use it for widths and heights that hold
/// text (columns, buttons, inputs).
pub fn rem(n: f32) -> impl Fn() -> Points + Copy + 'static {
    move || px(n * 16.0 * scale())
}

/// [`rem`] as it is now, for the defaults of [`row`], [`col`] and [`card`]: nsh applies fixed values
/// before those that follow something, so a `.gap_3()` after a closure would do nothing. A change of
/// the scale reaches these when the view is made again.
fn rem_now(n: f32) -> Points {
    untracked(rem(n))
}

/// What a page leaves empty at its end, in rems: the bottom bar floats there, and what is last must
/// scroll clear of it.
pub const BAR_ROOM: f32 = 7.25;

/// The font for paths, sizes and logs.
pub const MONO: &str = "ui-monospace";

/// The root of a window or dialog: the UI language's font, the text color and the system's accent.
pub fn surface() -> View {
    follow_system();
    view()
        .font_family(crate::i18n::ui_font)
        .text_color(text_color)
}

/// Normal text of the controls.
pub fn label(content: impl IntoReactive<SharedString>) -> Text {
    body_size(text(content))
}

/// Small text: hints, table heads, amounts.
pub fn muted(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_xs().text_color(secondary_color)
}

/// Small text for descriptions. Looks like [`muted`].
pub fn secondary(content: impl IntoReactive<SharedString>) -> Text {
    muted(content)
}

/// [`label`] in the description color, for paragraphs.
pub fn body_text(content: impl IntoReactive<SharedString>) -> Text {
    label(content).text_color(secondary_color)
}

/// The title of a card or a group of options.
pub fn card_title(content: impl IntoReactive<SharedString>) -> Text {
    label(content).font_weight(FontWeight::SEMIBOLD)
}

/// The title of a small card or of a part of one.
pub fn small_title(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_xs().font_weight(FontWeight::SEMIBOLD)
}

/// The title of a page or dialog.
pub fn heading(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_xl().font_weight(FontWeight::SEMIBOLD)
}

/// Paths and logs.
pub fn code(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_xs().font_family(MONO)
}

/// Children side by side, centered on each other.
pub fn row() -> View {
    view().flex_row().items_center().gap(rem_now(0.5))
}

/// Children one below the other.
pub fn col() -> View {
    view().gap(rem_now(0.5))
}

/// A group of options. On Windows the window's material shows through it.
pub fn card() -> View {
    view()
        .p(rem_now(1.0))
        .gap(rem_now(0.75))
        .rounded(card_radius())
        .border_1()
        .border_color(card_line)
        .bg(card_fill)
}

/// A frame like an input's, for a value that can't be typed (a path).
pub fn field_box() -> View {
    view()
        .px(rem(0.75))
        .py(rem(0.375))
        .rounded(control_radius())
        .border_1()
        .border_color(divider_color)
        .bg(control_color)
}

/// A line between the parts of a card.
pub fn divider() -> View {
    view().h(px(1.0)).flex_none().bg(divider_color)
}

/// An empty view `width` rems wide, for a control that fills what it is in.
pub fn view_of_width(width: f32) -> View {
    view().w(rem(width)).flex_none()
}

/// A scroll view that starts at `at` and keeps it up to date, for a page that is made again each
/// time it shows and should be where the user left it.
pub fn scroll_from(at: Stored<Points>) -> Scroll {
    scroll()
        .content_offset(Point {
            x: px(0.0),
            y: at.get(),
        })
        .on_scroll(move |event: &ScrollEvent| {
            at.replace(event.offset.y);
        })
}

/// A scrolling screen with its content in a centered column at most `max_width` rems wide.
pub fn page(max_width: f32, content: impl IntoElement) -> Scroll {
    scroll().flex_1().min_h_0().child(
        view()
            .w_full()
            .items_center()
            .p(rem(1.5))
            .child(view().w_full().max_w(rem(max_width)).child(content)),
    )
}
