//! Dialogs over the window, and the "are you sure?" one.

use std::cell::RefCell;
use std::rc::Rc;

use nsh_core::element::ModalAnimation;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use super::toast::toasts_in_dialog;
use super::tokens::{card_radius, floating, raised_color};
use super::{Icon, body_text, button, heading, icon_button, rem, row, surface};
use crate::t;

/// A dialog `width` rems wide that shows while `open`. Escape, its close button and a press
/// outside call `on_close`: change what `open` reads there. `content` is made anew at each
/// opening.
pub fn dialog<E: IntoElement>(
    open: impl IntoReactive<bool>,
    title: impl IntoReactive<SharedString>,
    width: f32,
    on_close: impl Fn() + 'static,
    content: impl Fn() -> E + 'static,
) -> AnyElement {
    let title = title.into_reactive();
    let on_close = Rc::new(on_close);
    when(open, move || {
        let (spoken, title) = (title.clone(), title.clone());
        let (cancel, outside, close) = (on_close.clone(), on_close.clone(), on_close.clone());
        let escape = on_close.clone();
        close_on_escape(move || escape());
        nsh_base::dialog()
            .animation(ModalAnimation::Fade)
            .on_cancel(move || cancel())
            .label(move || spoken.get().to_string())
            .child(
                backdrop(move || outside())
                    .child(
                        panel(width)
                            .child(
                                row()
                                    .items_start()
                                    .child(heading(title).flex_1().min_w_0())
                                    .child(
                                        icon_button(
                                            || Icon::Close,
                                            || t!("settings_tab.modules.close"),
                                        )
                                        .small()
                                        .on_press(move || close()),
                                    ),
                            )
                            .child(content()),
                    )
                    .child(toasts_in_dialog()),
            )
    })
    .into_element()
}

/// `on_cancel` alone isn't enough: a screen that binds Escape would get it from under the dialog.
/// The newest binding wins, so the topmost dialog takes it. It goes with the dialog's owner.
fn close_on_escape(close: impl Fn() + 'static) {
    let options = KeyOptions {
        when: When::Always,
        ..KeyOptions::default()
    };
    on_key_with("escape", options, move |_| close());
}

/// The row of buttons at the bottom of a dialog, to the right.
pub fn dialog_actions() -> View {
    row().justify_end().pt(rem(0.5))
}

/// Dims the window and centers what is in it. A press beside that calls `on_press`.
fn backdrop(on_press: impl Fn() + 'static) -> View {
    surface()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .p(rem(1.5))
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(rgba(0x0000_0066))
                .accessible(false)
                .focusable(false)
                .on_press(on_press),
        )
}

fn panel(width: f32) -> View {
    floating(view())
        .w_full()
        .max_w(rem(width))
        .max_h_full()
        .p(rem(1.5))
        .gap(rem(0.75))
        .rounded(card_radius())
        .bg(raised_color)
}

/// A question before something that can't be undone.
#[derive(Clone, PartialEq)]
pub struct Confirm {
    pub title: String,
    pub body: String,
    /// The text of the button that does it: a verb, not "OK".
    pub action: String,
    /// The text of the button that changes nothing. `None` is "Cancel", which reads both ways
    /// when the question is about cancelling something.
    pub keep: Option<String>,
    /// Something is lost: the label of the button is red, and the accent is on the other one.
    pub danger: bool,
}

/// Names one asked question, for [`is_asking`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct QuestionId(u64);

#[derive(Clone)]
struct Asked {
    id: QuestionId,
    question: Rc<dyn Fn() -> Option<Confirm>>,
    scope: Owner,
    run: Answer,
}

/// What to do on yes; taken when it is done.
type Answer = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

/// The open questions, the topmost last.
#[derive(Clone, Default)]
struct Asking {
    next: u64,
    open: Vec<Asked>,
}

/// Ask, and run `on_confirm` under `scope` (the screen's) if the user agrees. Nothing happens if
/// they don't, or if the screen is gone by then.
pub fn confirm(scope: Owner, question: Confirm, on_confirm: impl FnOnce() + 'static) {
    confirm_while(scope, move || Some(question.clone()), on_confirm);
}

/// [`confirm`] about something that may change or end by itself. `question` is read like a
/// binding: its texts follow, and once it gives `None` the question goes, unanswered.
///
/// A question that is open already stays under the new one.
pub fn confirm_while(
    scope: Owner,
    question: impl Fn() -> Option<Confirm> + 'static,
    on_confirm: impl FnOnce() + 'static,
) -> QuestionId {
    let asking = global::<Asking>();
    let id = QuestionId(asking.with_untracked(|asking| asking.next));
    let asked = Asked {
        id,
        question: Rc::new(question),
        scope,
        run: Rc::new(RefCell::new(Some(Box::new(on_confirm)))),
    };
    asking.update(|asking| {
        asking.next += 1;
        asking.open.push(asked);
    });
    id
}

/// Whether a question is open. Tracked. For shortcuts, which nsh also fires under a dialog.
pub fn confirming() -> bool {
    global::<Asking>().with(|asking| !asking.open.is_empty())
}

/// Whether this question is still open. Tracked.
pub fn is_asking(id: QuestionId) -> bool {
    global::<Asking>().with(|asking| asking.open.iter().any(|asked| asked.id == id))
}

/// Shows the questions asked with [`confirm`]. The shell has it once.
pub fn confirm_host() -> AnyElement {
    let asking = global::<Asking>();
    let ids = move || asking.with(|asking| asking.open.iter().map(|q| q.id).collect::<Vec<_>>());
    each(
        ids,
        |id| *id,
        move |id, _| {
            let id = id.get_untracked();
            let asked =
                asking.with_untracked(|asking| asking.open.iter().find(|q| q.id == id).cloned());
            asked.map(question_dialog)
        },
    )
}

fn question_dialog(asked: Asked) -> AnyElement {
    let Asked {
        id,
        question,
        scope,
        run,
    } = asked;
    let close = move || {
        global::<Asking>().update(|asking| asking.open.retain(|asked| asked.id != id));
    };
    let question = computed(move || scope.is_live().then(|| question()).flatten());
    effect(move || {
        if question.with(Option::is_none) {
            untracked(close);
        }
    });
    let text = move |of: fn(&Confirm) -> String| {
        move || question.with(|question| question.as_ref().map(of).unwrap_or_default())
    };
    let title = text(|question| question.title.clone());
    let body = text(|question| question.body.clone());
    let keep = move || {
        question
            .with(|question| question.as_ref().and_then(|question| question.keep.clone()))
            .unwrap_or_else(|| t!("common.cancel"))
    };
    let keep = button(keep).on_press(close);
    let accept = button(text(|question| question.action.clone())).on_press(move || {
        let stands = scope.is_live() && question.with_untracked(Option::is_some);
        close();
        if stands && let Some(run) = run.take() {
            scope.run(run);
        }
    });
    let danger = question.with_untracked(|q| q.as_ref().is_some_and(|q| q.danger));
    let (keep, accept) = if danger {
        (keep.primary(), accept.danger())
    } else {
        (keep, accept.primary())
    };
    close_on_escape(close);
    nsh_base::dialog()
        .animation(ModalAnimation::Fade)
        .role(AccessibilityRole::AlertDialog)
        .label(title)
        .accessibility_description(body)
        .on_cancel(close)
        .child(
            backdrop(close)
                .child(
                    panel(28.0)
                        .child(heading(title))
                        // Scrolls in a small window, so that the buttons stay in reach.
                        .child(scroll().min_h_0().flex_shrink(1.0).child(body_text(body)))
                        // nsh gives the first control the focus: the one that changes nothing.
                        .child(dialog_actions().child(keep).child(accept)),
                )
                .child(toasts_in_dialog()),
        )
        .into_element()
}
