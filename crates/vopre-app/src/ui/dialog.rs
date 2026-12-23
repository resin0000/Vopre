//! Dialogs over the window, and the "are you sure?" one.

use nsh_base::theme;
use nsh_core::element::ModalAnimation;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use super::toast::toasts_in_dialog;
use super::{Icon, body_text, button, col, heading, icon_button, rem, row, surface};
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
    let on_close = std::rc::Rc::new(on_close);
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
    row().justify_end().pt_2()
}

/// Dims the window and centers what is in it. A press beside that calls `on_press`.
fn backdrop(on_press: impl Fn() + 'static) -> View {
    surface()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .p_6()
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
    view()
        .w_full()
        .max_w(rem(width))
        .max_h_full()
        .p_5()
        .gap_3()
        .rounded(px(12.0))
        .border_1()
        .border_color(|| theme().border)
        .bg(|| theme().popover)
        .shadow_lg()
}

/// A question before something that can't be undone.
pub struct Confirm {
    pub title: String,
    pub body: String,
    /// The text of the button that does it: a verb, not "OK".
    pub action: String,
    /// It deletes something: the button is red.
    pub danger: bool,
}

#[derive(Clone)]
struct Asked {
    question: std::rc::Rc<Confirm>,
    scope: Owner,
    run: Answer,
}

/// What to do on yes; taken when it is done.
type Answer = std::rc::Rc<std::cell::RefCell<Option<Box<dyn FnOnce()>>>>;

#[derive(Clone, Default)]
struct Asking(Option<Asked>);

/// Ask, and run `on_confirm` under `scope` (the screen's) if the user agrees. Nothing happens if
/// they don't, or if the screen is gone by then.
pub fn confirm(scope: Owner, question: Confirm, on_confirm: impl FnOnce() + 'static) {
    global::<Asking>().set(Asking(Some(Asked {
        question: std::rc::Rc::new(question),
        scope,
        run: std::rc::Rc::new(std::cell::RefCell::new(Some(Box::new(on_confirm)))),
    })));
}

/// Whether such a question is open. Tracked. For shortcuts, which nsh also fires under a dialog.
pub fn confirming() -> bool {
    global::<Asking>().with(|asking| asking.0.is_some())
}

/// Shows the question asked with [`confirm`]. The shell has it once.
pub fn confirm_host() -> AnyElement {
    let asking = global::<Asking>();
    let close = move || asking.update(|asking| asking.0 = None);
    dynamic(move || {
        let question = asking.with(|asking| asking.0.as_ref().map(|asked| asked.question.clone()));
        question.map(|question| {
            close_on_escape(close);
            let (title, body) = (question.title.clone(), question.body.clone());
            let accept = button(question.action.clone()).on_press(move || {
                let asked = asking.get_untracked().0;
                close();
                if let Some(asked) = asked.filter(|asked| asked.scope.is_live())
                    && let Some(run) = asked.run.take()
                {
                    asked.scope.run(run);
                }
            });
            nsh_base::dialog()
                .animation(ModalAnimation::Fade)
                .role(AccessibilityRole::AlertDialog)
                .label(title.clone())
                .accessibility_description(body.clone())
                .on_cancel(close)
                .child(
                    backdrop(close)
                        .child(
                            panel(28.0)
                                .child(heading(title))
                                .child(col().child(body_text(body)))
                                .child(
                                    dialog_actions()
                                        .child(button(|| t!("common.cancel")).on_press(close))
                                        .child(if question.danger {
                                            accept.danger()
                                        } else {
                                            accept.primary()
                                        }),
                                ),
                        )
                        .child(toasts_in_dialog()),
                )
        })
    })
}
