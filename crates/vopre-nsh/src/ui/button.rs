//! Buttons: [`button`] with a text, [`icon_button`] with only an icon.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{Icon, icon, rem, spinner, tooltip};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Primary,
    Outline,
    Ghost,
    Danger,
    DangerOutline,
    Info,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Height {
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
    spinning: Reactive<bool>,
    selected: Option<Reactive<bool>>,
    tooltip: Option<Reactive<SharedString>>,
    on_press: Option<Box<dyn Fn()>>,
}

/// A button with a text: outlined until told otherwise.
pub fn button(text: impl IntoReactive<SharedString>) -> Button {
    Button {
        text: text.into_reactive(),
        icon: None,
        icon_only: false,
        look: Reactive::Static(Look::Outline),
        height: Height::Normal,
        grow: false,
        disabled: Reactive::Static(false),
        loading: Reactive::Static(false),
        spinning: Reactive::Static(false),
        selected: None,
        tooltip: None,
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
    /// The main action.
    pub fn primary(self) -> Self {
        self.look(Look::Primary)
    }

    /// No frame until hovered.
    pub fn ghost(self) -> Self {
        self.look(Look::Ghost)
    }

    /// Deletes something: filled. For the last step (in a dialog).
    pub fn danger(self) -> Self {
        self.look(Look::Danger)
    }

    /// Leads to deleting something: only the text is red.
    pub fn danger_outline(self) -> Self {
        self.look(Look::DangerOutline)
    }

    /// Points at news (an update).
    pub fn info(self) -> Self {
        self.look(Look::Info)
    }

    fn look(mut self, look: Look) -> Self {
        self.look = Reactive::Static(look);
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

    pub fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = disabled.into_reactive();
        self
    }

    /// Busy with what it does: a spinner in place of the icon, and no presses.
    pub fn loading(mut self, loading: impl IntoReactive<bool>) -> Self {
        self.loading = loading.into_reactive();
        self
    }

    /// What it leads to is busy: a spinner in place of the icon, but it can be pressed.
    pub fn spinning(mut self, spinning: impl IntoReactive<bool>) -> Self {
        self.spinning = spinning.into_reactive();
        self
    }

    /// One of several (a tab, a filter): filled while `selected`, else `outline` (or ghost, if
    /// [`Button::ghost`] came before).
    pub fn selected(mut self, selected: impl IntoReactive<bool>) -> Self {
        let selected = selected.into_reactive();
        let (rest, on) = (self.look, selected.clone());
        self.look = Reactive::Bound(std::rc::Rc::new(move || {
            if on.get() { Look::Primary } else { rest.get() }
        }));
        self.selected = Some(selected);
        self
    }

    /// Shown while the pointer rests on it, also when disabled: say why there.
    pub fn tooltip(mut self, text: impl IntoReactive<SharedString>) -> Self {
        self.tooltip = Some(text.into_reactive());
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
            spinning,
            selected,
            tooltip: hint,
            on_press,
        } = self;
        let look = computed(move || look.get());
        let loading = computed(move || loading.get());
        let spins = computed(move || loading.get() || spinning.get());
        let disabled = computed(move || disabled.get());
        let off = move || disabled.get() || loading.get();
        let ink = move || {
            let theme = theme();
            match look.get() {
                Look::Primary => theme.primary_foreground,
                Look::Info => super::info_color(),
                Look::Danger => theme.color("destructive-foreground").unwrap_or(theme.card),
                Look::DangerOutline => theme.destructive,
                Look::Outline | Look::Ghost => theme.foreground,
            }
        };
        let (tall, pad, glyph_size) = match height {
            Height::Normal => (2.0, 12.0, 1.0),
            Height::Small => (1.75, 10.0, 0.875),
            Height::XSmall => (1.5, 8.0, 0.875),
        };
        let label = name.clone();
        let mut el = nsh_base::button()
            .on_press(move || {
                if let Some(f) = &on_press {
                    f();
                }
            })
            .disabled(off)
            .busy(spins)
            .accessibility_label(move || Some(label.get()))
            .h(rem(tall))
            .gap(px(6.0))
            .flex_none()
            .flex_row()
            .items_center()
            .justify_center()
            .rounded(|| theme().radius)
            .border_1()
            .border_color(move || match look.get() {
                Look::Primary => theme().primary,
                Look::Danger => theme().destructive,
                Look::Info => super::info_color().opacity(0.6),
                Look::Outline | Look::DangerOutline => theme().input,
                Look::Ghost => theme().input.opacity(0.0),
            })
            .bg(move || match look.get() {
                Look::Primary => theme().primary,
                Look::Danger => theme().destructive,
                Look::Info => super::info_color().opacity(0.12),
                Look::Outline | Look::DangerOutline => theme().card.opacity(0.5),
                Look::Ghost => theme().accent.opacity(0.0),
            })
            .opacity(move || if off() { 0.5_f32 } else { 1.0 })
            .hover(move |s| {
                s.bg(move || match look.get() {
                    Look::Primary => theme().primary.opacity(0.9),
                    Look::Danger => theme().destructive.opacity(0.9),
                    Look::Info => super::info_color().opacity(0.2),
                    _ => theme().accent,
                })
            })
            .active(|s| s.opacity(0.8))
            .focus_visible(|s| {
                s.outline(px(2.0))
                    .outline_color(|| theme().ring)
                    .outline_offset(px(1.0))
            });
        if icon_only {
            el = el.w(rem(tall));
        } else {
            el = el.px(px(pad));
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
        let has_glyph = glyph.is_some();
        el.children(glyph.map(|glyph| {
            let glyph = computed(move || glyph.get());
            dynamic(move || {
                if spins.get() {
                    spinner(glyph_size).text_color(ink)
                } else {
                    icon(glyph.get(), glyph_size).text_color(ink)
                }
            })
        }))
        .children((!has_glyph).then(|| when(spins, move || spinner(glyph_size).text_color(ink))))
        .children((!icon_only).then(|| {
            let content = text(name).text_color(ink).number_of_lines(1_u32);
            match height {
                Height::Normal | Height::Small => content.text_sm(),
                Height::XSmall => content.text_xs(),
            }
        }))
        .into_element()
    }
}
