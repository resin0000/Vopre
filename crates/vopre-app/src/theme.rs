//! Vopre's own light and dark palettes (`themes/vopre.json`): soft greys instead of pure black and
//! white, on an 11-step ramp. From the title bar (darkest in light mode) through the options panel
//! (`sidebar`), the main area (`background`) and cards (`group_box`) to dialogs (`popover`), each
//! layer is its own step; dark mode runs the other way. Text has three levels: `foreground`,
//! [`secondary_text`] for descriptions and `muted_foreground` for hints and table heads. Colors
//! the file leaves out fall back to the component library's defaults.

use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, Theme, ThemeConfig, ThemeSet};
use gpui_kit::{App, Hsla, rgb};

const THEMES: &str = include_str!("../themes/vopre.json");

fn configs() -> Vec<ThemeConfig> {
    serde_json::from_str::<ThemeSet>(THEMES)
        .expect("themes/vopre.json is valid")
        .themes
}

/// A box whose text may not fit (names and paths cut off at the edge, `+N` tags): hovering it
/// shows the whole text in a tooltip.
pub fn full_text_on_hover(
    el: gpui_kit::Div,
    id: impl Into<gpui_kit::ElementId>,
    text: impl Into<gpui_kit::SharedString>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _};
    let text: gpui_kit::SharedString = text.into();
    el.id(id).tooltip(move |window, cx| {
        gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
    })
}

/// Tooltip for a description: long text wraps at a width given in rems, so the box grows and
/// shrinks with the UI scale like the rest of the window.
pub fn hint_tooltip(
    text: gpui_kit::SharedString,
    window: &mut gpui_kit::Window,
    cx: &mut App,
) -> gpui_kit::AnyView {
    use gpui_kit::{ParentElement as _, Styled as _};
    gpui_kit::component::tooltip::Tooltip::element(move |_, _| {
        gpui_kit::div()
            .max_w(gpui_kit::rems(22.))
            .child(text.clone())
    })
    .build(window, cx)
}

/// A small ⓘ icon that shows `text` when hovered: descriptions that would otherwise take a
/// line of their own under a control. Warnings stay visible instead of using this.
pub fn info_hint(
    id: impl Into<gpui_kit::ElementId>,
    text: impl Into<gpui_kit::SharedString>,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    use gpui_kit::component::{Icon, IconName, Sizable as _};
    use gpui_kit::{
        InteractiveElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    };
    let text: gpui_kit::SharedString = text.into();
    gpui_kit::div()
        .id(id)
        .flex_none()
        .child(
            Icon::new(IconName::Info)
                .xsmall()
                .text_color(cx.theme().muted_foreground),
        )
        .tooltip(move |window, cx| hint_tooltip(text.clone(), window, cx))
}

/// `label` followed by an [`info_hint`] icon.
pub fn with_hint(
    label: impl gpui_kit::IntoElement,
    id: impl Into<gpui_kit::ElementId>,
    text: impl Into<gpui_kit::SharedString>,
    cx: &App,
) -> gpui_kit::Div {
    use gpui_kit::component::h_flex;
    use gpui_kit::{ParentElement as _, Styled as _};
    h_flex()
        .gap_1()
        .items_center()
        .child(label)
        .child(info_hint(id, text, cx))
}

/// Text between `foreground` and `muted_foreground`: option descriptions, model notes, the
/// body text under a title. The component library's theme has no slot for it.
pub fn secondary_text(cx: &App) -> Hsla {
    if cx.theme().mode.is_dark() {
        rgb(0xABADB1).into()
    } else {
        rgb(0x55554F).into()
    }
}

/// Make the Vopre palettes the ones `Theme::change` loads for light and dark mode.
pub fn install(cx: &mut App) {
    Theme::update(cx, |theme| {
        for config in configs() {
            let config = Rc::new(config);
            if config.mode.is_dark() {
                theme.dark_theme = config;
            } else {
                theme.light_theme = config;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_file_has_one_light_and_one_dark_palette() {
        let modes: Vec<bool> = super::configs().iter().map(|c| c.mode.is_dark()).collect();
        assert_eq!(modes, [false, true]);
    }
}
