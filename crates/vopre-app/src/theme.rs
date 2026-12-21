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
