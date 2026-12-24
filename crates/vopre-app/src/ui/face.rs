//! The face of controls: one flat color, a faint light line on its edge, a hairline around it and
//! a very small shadow. [`face`] draws it for buttons, drop-downs, steppers and the picked choice
//! of segments alike, so that they can't drift apart.

use nsh_base::ButtonElement;
use nsh_core::BoxShadow;
use nsh_core::element::{StyleRefinement, dark};
use nsh_core::prelude::*;

use super::tokens::{
    accent, accent_hover, accent_pressed, control_color, control_hover, control_pressed,
    groove_color, inset, layer, picked_color, subtle_color, track_line,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// The one main action of a view.
    Accent,
    Neutral,
    /// The picked one of several choices.
    Picked,
    /// Another choice, in the track of segments: nothing, only its text changes when hovered.
    Unpicked,
    /// Another choice, where no track is around it: flat.
    Recessed,
    /// Nothing until hovered.
    Quiet,
}

impl Face {
    fn fill(self) -> AdaptiveColor {
        match self {
            Self::Accent => accent(),
            Self::Neutral => control_color(),
            Self::Picked => picked_color(),
            Self::Recessed => subtle_color(),
            Self::Unpicked | Self::Quiet => AdaptiveColor::TRANSPARENT,
        }
    }

    fn hovered(self) -> AdaptiveColor {
        match self {
            Self::Accent => accent_hover(),
            Self::Neutral => control_hover(),
            Self::Quiet => subtle_color(),
            Self::Picked | Self::Unpicked | Self::Recessed => self.fill(),
        }
    }

    fn pressed(self) -> AdaptiveColor {
        match self {
            Self::Accent => accent_pressed(),
            Self::Neutral => control_pressed(),
            Self::Recessed | Self::Quiet => subtle_color().opacity(0.7),
            Self::Picked | Self::Unpicked => self.fill(),
        }
    }

    fn off(self) -> AdaptiveColor {
        match self {
            Self::Accent => groove_color(),
            Self::Neutral | Self::Picked | Self::Recessed => subtle_color(),
            Self::Unpicked | Self::Quiet => AdaptiveColor::TRANSPARENT,
        }
    }

    /// The light on the edge, brighter on top, the hairline and the shadow.
    fn edge(self) -> Vec<BoxShadow> {
        let dark = dark();
        let (top, rim, line) = match (self, dark) {
            (Self::Accent, _) => (0.20, 0.07, 0.10),
            (Self::Neutral | Self::Picked, false) => (0.50, 0.35, 0.10),
            (Self::Neutral | Self::Picked, true) => (0.10, 0.035, 0.20),
            (Self::Recessed, _) => return track_line().into(),
            (Self::Unpicked | Self::Quiet, _) => return Vec::new(),
        };
        vec![
            inset(layer(1.0, 0.0, 0.0, true, top - rim / 2.0)),
            inset(layer(0.0, 0.0, 1.0, true, rim)),
            layer(0.0, 0.0, 0.5, false, line),
            layer(0.5, 1.0, 0.0, false, if dark { 0.10 } else { 0.05 }),
        ]
    }
}

/// Gives `element` a face. While `off` it has no light and no shadow. Set the corners with
/// `.rounded(control_radius())`. For what can be pressed there is [`button_face`].
pub fn face<E: Styled>(
    element: E,
    kind: impl Fn() -> Face + 'static,
    off: impl Fn() -> bool + 'static,
) -> E {
    element.style_with(move |s| {
        let face = kind();
        if off() {
            s.bg(face.off())
        } else {
            s.bg(face.fill()).shadow(face.edge())
        }
    })
}

/// [`face`] with its hovered and pressed looks.
pub fn button_face(
    button: ButtonElement,
    kind: impl Fn() -> Face + Copy + 'static,
    off: impl Fn() -> bool + Copy + 'static,
) -> ButtonElement {
    let pressed = move |s: StyleRefinement| {
        if off() {
            s
        } else {
            s.bg(kind().pressed()).shadow([])
        }
    };
    face(button, kind, off)
        .hover(hovered(kind, off))
        .active(move |s| s.style_with(pressed))
}

/// The hovered look, for the `.hover(..)` of something that isn't a button.
pub(super) fn hovered(
    kind: impl Fn() -> Face + 'static,
    off: impl Fn() -> bool + 'static,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement {
    move |s| s.style_with(move |s| if off() { s } else { s.bg(kind().hovered()) })
}
