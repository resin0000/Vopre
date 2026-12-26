//! Short messages at the bottom center that go by themselves.

use std::time::Duration;

use nsh_base::{
    Anchor, ToastManager, ToastMotion, ToastOptions, ToastTransitionStatus, toast as toast_,
    toast_stack,
};
use nsh_core::PointerEvents;
use nsh_core::prelude::*;
use nsh_core::time::now;

use super::tokens::{card_radius, floating_small, raised_color, text_color};
use super::{Icon, Tone, icon, icon_button, label, rem};
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    /// Stays longer than the others.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
struct Message {
    kind: ToastKind,
    text: SharedString,
}

#[derive(Clone)]
struct Toasts {
    next: u64,
    manager: ToastManager<u64, Message>,
}

impl Default for Toasts {
    fn default() -> Self {
        Self {
            next: 0,
            manager: ToastManager::new(ToastMotion::sonner()),
        }
    }
}

/// Show a message for a few seconds. The text is what it is now: it doesn't follow a language
/// switch.
pub fn toast(kind: ToastKind, text: impl Into<SharedString>) {
    let shown_for = Duration::from_secs(if kind == ToastKind::Error { 8 } else { 5 });
    let message = Message {
        kind,
        text: text.into(),
    };
    global::<Toasts>().update(|toasts| {
        let id = toasts.next;
        toasts.next += 1;
        toasts
            .manager
            .push(id, message, ToastOptions::timeout(Some(shown_for)), now());
    });
}

type Shown = (u64, Message, ToastTransitionStatus);

/// How many dialogs are open. A dialog is a layer over the window, so the toasts move into the
/// topmost one: else they would be under it.
#[derive(Clone, Copy, Default)]
struct Dialogs(usize);

/// Shows the toasts over a dialog. Every dialog of `ui` has it.
pub(super) fn toasts_in_dialog() -> AnyElement {
    let dialogs = global::<Dialogs>();
    let layer = dialogs.with_untracked(|dialogs| dialogs.0) + 1;
    effect(move || untracked(|| dialogs.update(|dialogs| dialogs.0 += 1)));
    cleanup(move || {
        dialogs.update(|dialogs| dialogs.0 -= 1);
    });
    toasts_in(layer, || px(0.0), || px(0.0))
}

/// Shows the toasts, in the middle of what is right of `left` and above `bottom`: the content over
/// the bottom bar. The shell has it once.
pub fn toast_host(
    left: impl Fn() -> Points + Clone + 'static,
    bottom: impl Fn() -> Points + Clone + 'static,
) -> AnyElement {
    let toasts = global::<Toasts>();
    let any = computed(move || toasts.with(|toasts| !toasts.manager.is_empty()));
    // Time passes for the toasts only while there are some.
    effect(move || {
        if any.get() {
            let tick = set_interval(Duration::from_millis(50), move || {
                let paused = global::<Paused>().with_untracked(|paused| paused.0);
                toasts.update(|toasts| {
                    toasts.manager.advance(now(), paused);
                });
            });
            cleanup(move || tick.cancel());
        }
    });
    toasts_in(0, left, bottom)
}

/// The pointer is on the toasts: they stay.
#[derive(Clone, Copy, Default)]
struct Paused(bool);

fn toasts_in(
    layer: usize,
    left: impl Fn() -> Points + Clone + 'static,
    bottom: impl Fn() -> Points + Clone + 'static,
) -> AnyElement {
    let toasts = global::<Toasts>();
    let shown = computed(move || {
        toasts.with(|toasts| {
            toasts
                .manager
                .visible(4)
                .map(|(id, message, status)| (*id, message.clone(), status))
                .collect::<Vec<Shown>>()
        })
    });
    let here = computed(move || {
        global::<Dialogs>().with(|dialogs| dialogs.0 == layer) && shown.with(|all| !all.is_empty())
    });
    when(here, move || {
        // A stack that goes with the pointer on it, as when its last toast is closed, doesn't say
        // that it collapsed.
        let paused = global::<Paused>();
        cleanup(move || paused.set(Paused(false)));
        overlay()
            .left(left.clone())
            .right_0()
            .bottom(bottom.clone())
            .p(rem(1.0))
            .items_center()
            .pointer_events(PointerEvents::BoxNone)
            .child(
                toast_stack()
                    .placement(Anchor::BottomCenter)
                    .on_expanded_change(|expanded: &bool| {
                        global::<Paused>().set(Paused(*expanded));
                    })
                    // Escape is the screen's: it cancels a job, also while a toast shows.
                    .close_on_escape(false)
                    .w(rem(22.0))
                    .max_w(relative(1.0))
                    .child(each(shown, |shown| shown.0, one)),
            )
    })
    .into_element()
}

fn dismiss(id: u64) {
    global::<Toasts>().update(|toasts| {
        toasts.manager.dismiss(&id, now());
    });
}

fn one(shown: ReadSignal<Shown>, _: ReadSignal<usize>) -> impl IntoElement {
    let (id, message, _) = shown.get_untracked();
    let close = move || dismiss(id);
    let tone = match message.kind {
        ToastKind::Info => Tone::Info,
        ToastKind::Success => Tone::Success,
        ToastKind::Error => Tone::Danger,
    };
    let spoken = message.text.clone();
    floating_small(toast_())
        .transition_status(move || shown.get().2)
        .role(if message.kind == ToastKind::Error {
            AccessibilityRole::Alert
        } else {
            AccessibilityRole::Status
        })
        .accessibility_label(move || Some(spoken.clone()))
        .on_dismiss_request(close)
        .starting_class("opacity-0 translate-y-4")
        .ending_class("opacity-0")
        .transition_all()
        .w_full()
        .flex_row()
        .items_center()
        .gap(rem(0.75))
        .pl(rem(0.75))
        .pr(rem(0.5))
        .py(rem(0.5))
        .rounded(card_radius())
        .bg(raised_color)
        .child(icon(tone.icon(), 1.0).text_color(move || tone.color()))
        .child(
            label(message.text)
                .flex_1()
                .min_w_0()
                .font_family(crate::i18n::ui_font)
                .text_color(text_color),
        )
        .child(
            icon_button(|| Icon::Close, || t!("settings_tab.modules.close"))
                .xsmall()
                .on_press(close),
        )
}
