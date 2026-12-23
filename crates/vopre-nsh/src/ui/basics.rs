//! Text, layout and the surfaces everything sits on.

use std::sync::atomic::{AtomicU32, Ordering};

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::window::Material;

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
/// stay as they are.
pub fn set_scale(scale: f32) {
    set_font_scale(Some(scale));
    LAST_SCALE.store(scale.to_bits(), Ordering::Relaxed);
    let current = global::<Scale>();
    if current.with_untracked(|current| current.0 != scale) {
        current.set(Scale(scale));
    }
}

/// `n` rems that follow the UI scale: 16 px each at 100%. Use it for widths and heights that hold
/// text (columns, buttons, inputs); vopre-app's `rems(..)` go here unchanged.
pub fn rem(n: f32) -> impl Fn() -> Points + Copy + 'static {
    move || px(n * 16.0 * global::<Scale>().with(|scale| scale.0))
}

/// The font for paths, sizes and logs.
pub const MONO: &str = "ui-monospace";

pub fn success_color() -> AdaptiveColor {
    named("success")
}

pub fn warning_color() -> AdaptiveColor {
    named("warning")
}

pub fn info_color() -> AdaptiveColor {
    named("info")
}

pub fn danger_color() -> AdaptiveColor {
    theme().destructive
}

/// Between the foreground and the muted foreground: descriptions and body text under a title.
pub fn secondary_color() -> AdaptiveColor {
    named("secondary-text")
}

/// A color of `theme.json` that nsh's `Theme` has no field for.
fn named(name: &str) -> AdaptiveColor {
    let theme = theme();
    theme.color(name).unwrap_or(theme.foreground)
}

/// The root of a window or dialog: the UI language's font and the text color.
pub fn surface() -> View {
    view()
        .font_family(crate::i18n::ui_font)
        .text_color(|| theme().foreground)
}

/// Normal text of the controls.
pub fn label(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_sm()
}

/// Small text for hints, table heads and amounts.
pub fn muted(content: impl IntoReactive<SharedString>) -> Text {
    text(content)
        .text_xs()
        .text_color(|| theme().muted_foreground)
}

/// Small text for descriptions: easier to read than [`muted`].
pub fn secondary(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_xs().text_color(secondary_color)
}

/// [`label`] in the description color, for paragraphs.
pub fn body_text(content: impl IntoReactive<SharedString>) -> Text {
    label(content).text_color(secondary_color)
}

/// The title of a card or a group of options.
pub fn card_title(content: impl IntoReactive<SharedString>) -> Text {
    label(content).font_weight(FontWeight::SEMIBOLD)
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
    view().flex_row().items_center().gap_2()
}

/// Children one below the other.
pub fn col() -> View {
    view().gap_2()
}

/// A group of options. Translucent, so the window's material shows through a little; never glass
/// itself, because it sits on the window's glass.
pub fn card() -> View {
    let opacity = match Material::current() {
        Material::Glass => 0.35,
        Material::Blur | Material::Acrylic => 0.6,
        Material::Solid => 1.0,
    };
    view()
        .p_3()
        .gap_3()
        .rounded(|| theme().radius)
        .border_1()
        .border_color(|| theme().border.opacity(0.7))
        .bg(move || theme().card.opacity(opacity))
}

/// A frame like an input's, for a value that can't be typed (a path).
pub fn field_box() -> View {
    view()
        .px_3()
        .py_2()
        .rounded(|| theme().radius)
        .border_1()
        .border_color(|| theme().input)
        .bg(|| theme().card.opacity(0.6))
}

/// A line between the parts of a card.
pub fn divider() -> View {
    view().h(px(1.0)).bg(|| theme().border)
}

/// An empty view `width` rems wide, for a control that fills what it is in.
pub fn view_of_width(width: f32) -> View {
    view().w(rem(width)).flex_none()
}

/// A scrolling screen with its content in a centered column at most `max_width` rems wide.
pub fn page(max_width: f32, content: impl IntoElement) -> Scroll {
    scroll().flex_1().min_h_0().child(
        view()
            .w_full()
            .items_center()
            .p_6()
            .child(view().w_full().max_w(rem(max_width)).gap_4().child(content)),
    )
}
