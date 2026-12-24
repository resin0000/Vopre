//! Buttons: [`button`] with a text, [`icon_button`] with only an icon.

use nsh_core::prelude::*;

use super::choice::focus_ring;
use super::tokens::{
    accent_text, body_size, control_radius, control_radius_outer, danger_color, on_accent,
    secondary_color, tertiary_color, text_color,
};
use super::{Face, Icon, button_face, icon, rem, spinner, tooltip};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Primary,
    Standard,
    Ghost,
    Danger,
    Info,
    /// One of several. `quiet`: nothing around those that aren't picked.
    Choice {
        picked: bool,
        quiet: bool,
    },
}

impl Look {
    fn face(self) -> Face {
        match self {
            Self::Primary => Face::Accent,
            Self::Standard | Self::Danger | Self::Info => Face::Neutral,
            Self::Ghost => Face::Quiet,
            Self::Choice { picked: true, .. } => Face::Picked,
            Self::Choice { quiet: true, .. } => Face::Quiet,
            Self::Choice { quiet: false, .. } => Face::Recessed,
        }
    }

    fn ink(self) -> AdaptiveColor {
        match self {
            Self::Primary => on_accent(),
            Self::Danger => danger_color(),
            Self::Info => accent_text(),
            Self::Choice { picked: false, .. } => secondary_color(),
            Self::Standard | Self::Ghost | Self::Choice { .. } => text_color(),
        }
    }

    fn ink_hovered(self) -> AdaptiveColor {
        match self {
            Self::Choice { .. } => text_color(),
            _ => self.ink(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Height {
    Big,
    Normal,
    Small,
    XSmall,
}

/// A button under construction; give it to `.child(..)` when done.
#[must_use]
pub struct Button {
    text: Reactive<SharedString>,
    icon: Option<Reactive<Icon>>,
    icon_only: bool,
    look: Reactive<Look>,
    height: Height,
    grow: bool,
    disabled: Reactive<bool>,
    loading: Reactive<bool>,
    selected: Option<Reactive<bool>>,
    tooltip: Option<Reactive<SharedString>>,
    element: Option<ElementRef>,
    on_press: Option<Box<dyn Fn()>>,
}

/// A button with a text: the standard one until told otherwise.
pub fn button(text: impl IntoReactive<SharedString>) -> Button {
    Button {
        text: text.into_reactive(),
        icon: None,
        icon_only: false,
        look: Reactive::Static(Look::Standard),
        height: Height::Normal,
        grow: false,
        disabled: Reactive::Static(false),
        loading: Reactive::Static(false),
        selected: None,
        tooltip: None,
        element: None,
        on_press: None,
    }
}

/// A ghost button with only an icon. `name` says what it does, to screen readers and in its
/// tooltip. The icon may change: `icon_button(move || if open.get() { … } else { … }, ..)`.
pub fn icon_button(
    icon: impl Fn() -> Icon + 'static,
    name: impl IntoReactive<SharedString>,
) -> Button {
    let name = name.into_reactive();
    let mut button = button(name.clone()).ghost().tooltip(name);
    button.icon = Some(Reactive::Bound(std::rc::Rc::new(icon)));
    button.icon_only = true;
    button
}

impl Button {
    /// The main action, in the accent color. One per view, and never one that deletes.
    pub fn primary(self) -> Self {
        self.look(Look::Primary)
    }

    /// The standard face, for an [`icon_button`] that stands on its own.
    pub fn standard(self) -> Self {
        self.look(Look::Standard)
    }

    /// Quiet: no face until hovered.
    pub fn ghost(self) -> Self {
        self.look(Look::Ghost)
    }

    /// Deletes something: a red label on the standard face, never a red fill.
    pub fn danger(self) -> Self {
        self.look(Look::Danger)
    }

    /// Leads to deleting something. Looks like [`Button::danger`].
    pub fn danger_outline(self) -> Self {
        self.danger()
    }

    /// Points at news (an update).
    pub fn info(self) -> Self {
        self.look(Look::Info)
    }

    fn look(mut self, look: Look) -> Self {
        self.look = Reactive::Static(look);
        self
    }

    /// The bottom bar's: 44 high.
    pub fn big(mut self) -> Self {
        self.height = Height::Big;
        self
    }

    pub fn small(mut self) -> Self {
        self.height = Height::Small;
        self
    }

    pub fn xsmall(mut self) -> Self {
        self.height = Height::XSmall;
        self
    }

    /// Takes the free width of its row.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    /// Shown before the text.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(Reactive::Static(icon));
        self
    }

    /// [`Button::icon`], read again when it changes: the button stays, and with it the focus.
    pub fn icon_from(mut self, icon: impl Fn() -> Icon + 'static) -> Self {
        self.icon = Some(Reactive::Bound(std::rc::Rc::new(icon)));
        self
    }

    pub fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = disabled.into_reactive();
        self
    }

    /// Busy with what it does: a spinner in place of the icon, and no presses.
    pub fn loading(mut self, loading: impl IntoReactive<bool>) -> Self {
        self.loading = loading.into_reactive();
        self
    }

    /// One of several (a tab, a filter): while `selected` it has the face of a picked segment, else
    /// it is flat, or quiet if [`Button::ghost`] came before.
    pub fn selected(mut self, selected: impl IntoReactive<bool>) -> Self {
        let selected = selected.into_reactive();
        let (rest, on) = (self.look, selected.clone());
        self.look = Reactive::Bound(std::rc::Rc::new(move || Look::Choice {
            picked: on.get(),
            quiet: rest.get() == Look::Ghost,
        }));
        self.selected = Some(selected);
        self
    }

    /// Shown while the pointer rests on it, also when disabled: say why there.
    pub fn tooltip(mut self, text: impl IntoReactive<SharedString>) -> Self {
        self.tooltip = Some(text.into_reactive());
        self
    }

    /// To give it the focus from elsewhere.
    pub fn element_ref(mut self, element: ElementRef) -> Self {
        self.element = Some(element);
        self
    }

    /// Runs under the owner of the UI around the button: start tasks with
    /// `work::spawn_in(scope, ..)`, not `spawn`.
    pub fn on_press(mut self, f: impl Fn() + 'static) -> Self {
        self.on_press = Some(Box::new(f));
        self
    }
}

impl IntoElement for Button {
    fn into_element(self) -> AnyElement {
        let Self {
            text: name,
            icon: glyph,
            icon_only,
            look,
            height,
            grow,
            disabled,
            loading,
            selected,
            tooltip: hint,
            element,
            on_press,
        } = self;
        let look = computed(move || look.get());
        let loading = computed(move || loading.get());
        let disabled = computed(move || disabled.get());
        let off = move || disabled.get() || loading.get();
        let ink = move || match (loading.get(), disabled.get()) {
            (_, true) => tertiary_color(),
            (true, false) => secondary_color(),
            (false, false) => look.get().ink(),
        };
        // A choice that isn't picked is quieter until the pointer is on it.
        let hovered_ink = move || {
            if off() {
                ink()
            } else {
                look.get().ink_hovered()
            }
        };
        let (tall, pad, glyph_size) = match height {
            Height::Big => (2.75, 1.625, 1.0),
            Height::Normal => (2.0, 0.875, 1.0),
            Height::Small => (1.75, 0.75, 0.875),
            Height::XSmall => (1.5, 0.5, 0.875),
        };
        let label = name.clone();
        let mut el = nsh_base::button()
            .on_press(move || {
                if let Some(f) = &on_press {
                    f();
                }
            })
            .disabled(off)
            .busy(loading)
            .accessibility_label(move || Some(label.get()))
            .h(rem(tall))
            .gap(rem(if height == Height::XSmall { 0.375 } else { 0.5 }))
            .flex_none()
            .flex_row()
            .items_center()
            .justify_center()
            .group()
            .focus_visible(focus_ring);
        el = match height {
            Height::Big => el.rounded(control_radius_outer()),
            _ => el.rounded(control_radius()),
        };
        el = button_face(el, move || look.get().face(), off);
        if icon_only {
            el = el.w(rem(tall));
        } else {
            el = el.px(rem(pad));
        }
        if grow {
            el = el.flex_1().min_w_0();
        }
        if let Some(selected) = selected {
            el = el.selected(selected);
        }
        if let Some(hint) = hint {
            el = el.tooltip(tooltip(hint));
        }
        if let Some(element) = element {
            el = el.element_ref(&element);
        }
        let has_glyph = glyph.is_some();
        el.children(glyph.map(|glyph| {
            let glyph = computed(move || glyph.get());
            dynamic(move || {
                if loading.get() {
                    spinner(glyph_size).text_color(ink)
                } else {
                    icon(glyph.get(), glyph_size).text_color(ink)
                }
            })
        }))
        .children((!has_glyph).then(|| when(loading, move || spinner(glyph_size).text_color(ink))))
        .children((!icon_only).then(|| {
            let content = text(name)
                .text_color(ink)
                .group_hover(move |s| s.text_color(hovered_ink))
                .number_of_lines(1_u32);
            match height {
                Height::XSmall => content.text_xs(),
                _ => body_size(content),
            }
        }))
        .into_element()
    }
}
