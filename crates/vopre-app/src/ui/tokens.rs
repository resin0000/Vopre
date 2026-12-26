//! The look in one place: the colors of `theme.json` by name, and what a theme can't hold (the
//! system's accent color, corner radii, shadows). Screens name these, never a color or a shadow.

use nsh_base::theme;
use nsh_core::BoxShadow;
use nsh_core::color::{Hsla, Rgba, black, white};
use nsh_core::element::{dark, set_tokens};
use nsh_core::prelude::*;

use super::rem;
use crate::window::Material;

/// The least contrast of text with what is behind it (WCAG AA).
const READABLE: f32 = 4.5;
const MAC: bool = cfg!(target_os = "macos");

macro_rules! colors {
    ($($(#[doc = $doc:literal])* $name:ident => $key:literal),* $(,)?) => {
        $($(#[doc = $doc])* pub fn $name() -> AdaptiveColor { named($key) })*

        #[cfg(test)]
        const COLORS: &[&str] = &[$($key),*];
    };
}

colors! {
    /// Text: names, values.
    text_color => "foreground",
    /// Text: captions, descriptions.
    secondary_color => "secondary-text",
    /// Text: placeholders and what is off. Too faint for something to read.
    tertiary_color => "tertiary-text",
    card_line => "card-line",
    /// Between the rows of a card.
    divider_color => "border",
    /// The face of a button, a drop-down, a stepper, a field.
    control_color => "control",
    control_hover => "control-hover",
    control_pressed => "control-pressed",
    /// The picked choice of a segmented control.
    picked_color => "picked",
    /// What a slider, a switch or a progress bar runs in.
    groove_color => "groove",
    /// A quiet fill: the track of segments, tags, a hovered row.
    subtle_color => "subtle",
    /// The frame of an empty checkbox or radio button.
    outline_color => "outline",
    /// Opaque, over everything else: the bottom bar, dialogs, menus, toasts.
    raised_color => "raised",
    success_color => "success",
    warning_color => "warning",
    /// Critical: errors, and the label of what deletes something.
    danger_color => "destructive",
}

fn named(name: &str) -> AdaptiveColor {
    let theme = theme();
    theme.color(name).unwrap_or(theme.foreground)
}

/// The page. Only Acrylic shows through it: elsewhere it is solid.
pub fn content_layer() -> AdaptiveColor {
    match Material::current() {
        Material::Acrylic => named("content"),
        _ => theme().background,
    }
}

/// The sidebar, over whatever material the system has.
pub fn sidebar_layer() -> AdaptiveColor {
    match Material::current() {
        Material::Acrylic => named("sidebar-layer"),
        material => theme().sidebar.opacity(material.sidebar_cover()),
    }
}

/// The fill of a card. Only Acrylic shows through it: elsewhere it is the same color, solid.
pub fn card_fill() -> AdaptiveColor {
    let theme = theme();
    match Material::current() {
        Material::Acrylic => theme.card,
        _ => AdaptiveColor {
            light: over(theme.background.light, theme.card.light),
            dark: over(theme.background.dark, theme.card.dark),
        },
    }
}

// ---- Accent

/// The accent color of the system's settings, else Windows' blue. `theme().primary` is this too.
pub fn accent() -> AdaptiveColor {
    #[cfg(debug_assertions)]
    if let Some(color) = preview_accent() {
        return color;
    }
    nsh_core::element::accent_color().unwrap_or_else(|| named("accent-default"))
}

/// `VOPRE_PREVIEW_ACCENT=FFD800`: look at another accent without changing the system's.
#[cfg(debug_assertions)]
fn preview_accent() -> Option<AdaptiveColor> {
    static CHOSEN: std::sync::LazyLock<Option<u32>> = std::sync::LazyLock::new(|| {
        let hex = std::env::var("VOPRE_PREVIEW_ACCENT").ok()?;
        u32::from_str_radix(hex.trim_start_matches('#'), 16).ok()
    });
    CHOSEN.map(|hex| AdaptiveColor::rgb(hex, hex))
}

/// Text and icons on the accent.
pub fn on_accent() -> AdaptiveColor {
    accent().map(text_on)
}

/// The accent as text or an icon on a page; the text color where the accent can't be read.
pub fn accent_text() -> AdaptiveColor {
    let (accent, page, ink) = (accent(), theme().background, text_color());
    AdaptiveColor {
        light: readable_on(accent.light, page.light, ink.light),
        dark: readable_on(accent.dark, page.dark, ink.dark),
    }
}

pub(super) fn accent_hover() -> AdaptiveColor {
    let (accent, page) = (accent(), theme().background);
    AdaptiveColor {
        light: toward(accent.light, page.light, 0.1),
        dark: toward(accent.dark, page.dark, 0.1),
    }
}

pub(super) fn accent_pressed() -> AdaptiveColor {
    accent().map(|accent| toward(accent, black(), 0.14))
}

/// Black or white, whichever reads better on `fill`. One of them always has 4.5:1.
fn text_on(fill: Hsla) -> Hsla {
    fill.readable_text()
}

/// `accent` if it can be read on `page`, else `ink`.
fn readable_on(accent: Hsla, page: Hsla, ink: Hsla) -> Hsla {
    if accent.contrast_ratio(page) >= READABLE {
        accent
    } else {
        ink
    }
}

/// `accent` a little toward `other`; if its text would be hard to read there, away from the text.
fn toward(accent: Hsla, other: Hsla, amount: f32) -> Hsla {
    let text = text_on(accent);
    let moved = over(accent, other.alpha(amount));
    if moved.contrast_ratio(text) >= READABLE {
        return moved;
    }
    let away = if text == white() { black() } else { white() };
    over(accent, away.alpha(amount))
}

/// `top` laid over `base`, as one color.
fn over(base: Hsla, top: Hsla) -> Hsla {
    base.to_rgb().blend(Rgba::from(top)).into()
}

/// Puts what is known only while the app runs into nsh's theme: the accent and the radius.
/// `theme().primary` and nsh's text selection follow then.
pub(super) fn follow_system() {
    effect(move || {
        let (accent, on_accent, radius) = (accent(), on_accent(), card_radius()());
        untracked(|| {
            let mut now = (*theme()).clone();
            if (now.primary, now.primary_foreground, now.radius) != (accent, on_accent, radius) {
                now.set_color("primary", accent);
                now.set_color("primary-foreground", on_accent);
                now.set_number("radius", radius.0);
                set_tokens(now);
            }
        });
    });
}

// ---- Shape

/// Corners of buttons, fields and tags.
pub fn control_radius() -> impl Fn() -> Points + Copy + 'static {
    rem(if MAC { 0.5 } else { 0.25 })
}

/// Corners of what holds controls: big buttons, the track of segments.
pub fn control_radius_outer() -> impl Fn() -> Points + Copy + 'static {
    rem(if MAC { 0.625 } else { 0.375 })
}

/// Corners of cards and dialogs.
pub fn card_radius() -> impl Fn() -> Points + Copy + 'static {
    rem(if MAC { 0.875 } else { 0.5 })
}

/// Corners of the bottom bar.
pub fn bar_radius() -> impl Fn() -> Points + Copy + 'static {
    rem(if MAC { 1.125 } else { 0.75 })
}

/// Normal text: 14, on macOS 13.
pub(super) fn body_size<E: Styled>(element: E) -> E {
    if MAC {
        element.text_size(px(13.0)).line_height(px(18.0))
    } else {
        element.text_sm()
    }
}

// ---- Light and shadow. Lines stay as thin as they are at any UI scale.

/// One layer. `white` is light, else shadow.
pub(super) fn layer(y: f32, blur: f32, spread: f32, white: bool, alpha: f32) -> BoxShadow {
    let hex = if white { 0xFFFF_FF00 } else { 0 };
    BoxShadow {
        offset_x: px(0.0),
        offset_y: px(y),
        blur: px(blur),
        spread: px(spread),
        color: nsh_core::Color(hex | (alpha * 255.0).round() as u32),
        inset: false,
    }
}

pub(super) fn inset(layer: BoxShadow) -> BoxShadow {
    BoxShadow {
        inset: true,
        ..layer
    }
}

/// The hairline inside the track of segments.
pub(super) fn track_line() -> [BoxShadow; 1] {
    let alpha = if dark() { 0.25 } else { 0.08 };
    [inset(layer(0.0, 0.0, 0.5, false, alpha))]
}

/// Around the knob of a switch or slider.
pub(super) fn knob_shadow(line: f32) -> [BoxShadow; 2] {
    [
        layer(0.0, 0.0, 0.5, false, line),
        layer(0.5, 1.5, 0.0, false, 0.14),
    ]
}

/// For what floats over the page on [`raised_color`]: the bottom bar and dialogs.
pub fn floating<E: Styled>(element: E) -> E {
    element.style_with(|s| s.shadow(float_layers(true)))
}

/// [`floating`] for small things: menus, toasts, tooltips.
pub fn floating_small<E: Styled>(element: E) -> E {
    element.style_with(|s| s.shadow(float_layers(false)))
}

fn float_layers(large: bool) -> Vec<BoxShadow> {
    let (rim, line, near, far) = if dark() {
        (0.10, 0.5, 0.18, 0.34)
    } else {
        (1.0, 0.14, 0.06, 0.14)
    };
    let mut layers = vec![
        inset(layer(1.0, 0.0, 0.0, true, rim)),
        layer(0.0, 0.0, 0.5, false, line),
        layer(2.0, 6.0, 0.0, false, near),
    ];
    if large {
        layers.push(layer(10.0, 28.0, 0.0, false, far));
    }
    layers
}

#[cfg(test)]
mod tests {
    use nsh_core::color::rgb;

    use super::*;

    const YELLOW: u32 = 0xFFD800;
    const DARK_BLUE: u32 = 0x10203A;
    const LIGHT_PAGE: u32 = 0xF9F9F9;
    const DARK_PAGE: u32 = 0x272727;

    fn hsla(hex: u32) -> Hsla {
        rgb(hex).to_hsla()
    }

    /// Accents all over the color cube.
    fn accents() -> impl Iterator<Item = Hsla> {
        let steps = || (0..=0xFF).step_by(0x11);
        steps()
            .flat_map(move |r| steps().flat_map(move |g| steps().map(move |b| (r, g, b))))
            .map(|(r, g, b)| hsla(r << 16 | g << 8 | b))
    }

    #[test]
    fn text_on_any_accent_is_readable() {
        assert_eq!(text_on(hsla(YELLOW)), black());
        assert_eq!(text_on(hsla(DARK_BLUE)), white());
        assert_eq!(text_on(hsla(0x0067C0)), white());
        assert_eq!(text_on(hsla(0x4CC2FF)), black());
        for accent in accents() {
            let contrast = accent.contrast_ratio(text_on(accent));
            assert!(contrast >= READABLE, "{}: {contrast}", accent.to_hex());
        }
    }

    #[test]
    fn it_stays_readable_while_hovered_and_pressed() {
        for accent in accents() {
            let text = text_on(accent);
            for other in [hsla(LIGHT_PAGE), hsla(DARK_PAGE), black()] {
                let moved = toward(accent, other, 0.14);
                let contrast = moved.contrast_ratio(text);
                assert!(contrast >= READABLE, "{}: {contrast}", accent.to_hex());
            }
        }
    }

    #[test]
    fn an_accent_that_cannot_be_read_gives_way_to_the_text_color() {
        let (light, dark) = (hsla(LIGHT_PAGE), hsla(DARK_PAGE));
        assert_eq!(readable_on(hsla(YELLOW), light, black()), black());
        assert_eq!(readable_on(hsla(YELLOW), dark, white()), hsla(YELLOW));
        assert_eq!(
            readable_on(hsla(DARK_BLUE), light, black()),
            hsla(DARK_BLUE)
        );
        assert_eq!(readable_on(hsla(DARK_BLUE), dark, white()), white());
    }

    #[test]
    fn a_solid_card_looks_like_the_translucent_one() {
        let card = over(hsla(DARK_PAGE), white().alpha(0.05));
        assert_eq!(card.to_hex(), "#323232");
    }

    #[test]
    fn the_theme_has_every_color_in_both_appearances() {
        let theme = nsh_base::Theme::from_json_lenient(include_str!("../../theme.json"));
        let (theme, ignored) = theme.expect("theme.json is valid");
        assert!(ignored.is_empty(), "{ignored:?}");
        for name in COLORS
            .iter()
            .chain(&["accent-default", "card", "content", "sidebar-layer"])
        {
            let color = theme.color(name).unwrap_or_else(|| panic!("no {name}"));
            assert_ne!(color.light, color.dark, "{name} is in one appearance only");
        }
    }
}
