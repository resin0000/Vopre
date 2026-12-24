//! The page before there is an engine, which the first run and setup fill: logo and name, and one
//! card in the middle of the window. Also Enter, which presses the card's main button.

use nsh_core::element::ImageSrc;
use nsh_core::geometry::relative;
use nsh_core::keymap::OverFocused;
use nsh_core::prelude::*;

use crate::t;
use crate::ui::{card, confirming, focus_ring, heading, muted, rem, row};

/// `content` in the middle, at most `max_width` rems wide, or at the top of a page that scrolls when
/// it is higher than the window.
pub fn start_page(max_width: f32, content: impl IntoElement) -> Scroll {
    scroll().flex_1().min_h_0().child(
        view()
            .w_full()
            .min_h(relative(1.0))
            .items_center()
            .justify_center()
            .gap(rem(1.5))
            .px(rem(1.5))
            .pt(rem(0.5))
            .pb(rem(1.5))
            .child(brand())
            .child(view().w_full().max_w(rem(max_width)).child(content)),
    )
}

/// The card. `name` is what screen readers call it. It can hold the focus, for when the button that
/// had it goes: Tab goes on from there.
pub fn start_card(at: &ElementRef, name: impl IntoReactive<SharedString>) -> View {
    let name = name.into_reactive();
    card()
        .element_ref(at)
        .focusable(true)
        .role(AccessibilityRole::Group)
        .label(move || name.get().to_string())
        .focus_visible(focus_ring)
        .p(rem(1.5))
        .gap(rem(1.0))
}

/// The buttons at the end of the card, the main one last.
pub fn start_actions() -> View {
    row().flex_wrap().justify_end()
}

/// Vopre's logo, `size` rems wide.
pub fn logo(size: f32) -> impl IntoElement {
    let logo = ImageSrc::svg_markup(include_str!("../../../../assets/icon.svg"));
    image(logo).size(rem(size)).accessible(false)
}

fn brand() -> View {
    view()
        .flex_none()
        .items_center()
        .gap(rem(0.375))
        .child(
            row()
                .gap(rem(0.625))
                .child(logo(2.0))
                .child(heading("Vopre")),
        )
        .child(muted(|| t!("app.tagline")).text_center())
}

/// Enter does `confirm` as long as the view this is called in shows. Also after a click, which
/// leaves the focus where it was; a button reached with Tab keeps its Enter.
pub fn on_enter(confirm: impl Fn() + 'static) {
    let options = KeyOptions {
        over_focused: OverFocused::Pointer,
        ..KeyOptions::default()
    };
    on_key_with("enter", options, move |_| {
        if !untracked(confirming) {
            confirm();
        }
    });
}

/// [`on_enter`] while the focus is in `choices`: a radio button would take Enter for itself, to pick
/// what is picked already.
pub fn on_enter_in(choices: ElementRef, confirm: impl Fn() + Copy + 'static) {
    let focused = signal(false);
    choices.on_focus_in(move || focused.set(true));
    choices.on_focus_out(move || focused.set(false));
    effect(move || {
        if focused.get() {
            let options = KeyOptions {
                for_focus: true,
                ..KeyOptions::default()
            };
            on_key_with("enter", options, move |_| confirm());
        }
    });
}
