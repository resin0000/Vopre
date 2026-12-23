//! First run: pick a language (only the very first time) and the data folder, which will hold the
//! Python runtime, the models and the songs.
//!
//! Debug builds: with the variable `VOPRE_PREVIEW_LANGUAGE_STEP` set, the language step comes first
//! whatever the shell asked for. It is otherwise only seen without `--data-dir`.

mod folder;

use std::path::PathBuf;
use std::rc::Rc;

use nsh_base::theme;
use nsh_core::geometry::relative;
use nsh_core::prelude::*;
use vopre_protocol::Language;

use self::folder::{FolderCheck, check_folder, prepare_folder, suggest_for_pick};
use crate::services::{files, work};
use crate::ui::{
    Icon, body_text, button, card, card_title, col, danger_color, heading, label, muted, rem, row,
    text_input, warning_color,
};
use crate::{i18n, t};

pub struct FirstRunProps {
    /// The folder to suggest.
    pub initial: PathBuf,
    /// Start with the language step (the very first launch). Changing the data folder later goes
    /// straight to the folder step.
    pub ask_language: bool,
}

pub enum FirstRunEvent {
    /// A language was picked: the shell switches the UI at once.
    Language(Language),
    /// The folder was created and saved as the choice (`vopre_env::location::save_data_dir`, by
    /// this screen). The shell loads its settings and replaces this screen with setup.
    Chosen(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Language,
    Folder,
}

#[derive(Clone, Copy)]
pub struct FirstRun {
    scope: Owner,
    step: Signal<Step>,
    path: Signal<String>,
    check: Signal<FolderCheck>,
    /// Why creating or saving the folder failed.
    error: Signal<Option<String>>,
    emit: Stored<Rc<dyn Fn(FirstRunEvent)>>,
}

impl FirstRun {
    pub fn new(props: FirstRunProps, on_event: impl Fn(FirstRunEvent) + 'static) -> Self {
        let path = props.initial.display().to_string();
        let ask_language = props.ask_language;
        #[cfg(debug_assertions)]
        let ask_language =
            ask_language || std::env::var_os("VOPRE_PREVIEW_LANGUAGE_STEP").is_some();
        Self {
            scope: Owner::current(),
            step: signal(if ask_language {
                Step::Language
            } else {
                Step::Folder
            }),
            check: signal(check_folder(&path)),
            path: signal(path),
            error: signal(None),
            emit: stored(Rc::new(on_event)),
        }
    }

    fn emit(self, event: FirstRunEvent) {
        let emit = self.emit.get();
        emit(event);
    }

    fn set_path(self, path: String) {
        self.check.set(check_folder(&path));
        self.error.set(None);
        self.path.set(path);
    }

    fn browse(self) {
        work::spawn_in(self.scope, async move {
            if let Some(picked) = files::pick_folder(t!("first_run.pick_prompt"), None).await {
                self.set_path(suggest_for_pick(picked).display().to_string());
            }
        });
    }

    fn confirm(self) {
        let text = self.path.with_untracked(|path| path.trim().to_owned());
        // Again: the disk may have changed since the last key.
        let check = check_folder(&text);
        self.check.set(check);
        if check.is_error() {
            return;
        }
        let path = PathBuf::from(text);
        let saved = prepare_folder(&path).and_then(|()| vopre_env::location::save_data_dir(&path));
        match saved {
            Ok(_pointer_file) => self.emit(FirstRunEvent::Chosen(path)),
            Err(err) => self.error.set(Some(err.to_string())),
        }
    }

    pub fn view(self) -> AnyElement {
        dynamic(move || match self.step.get() {
            Step::Language => centered(28.0, self.language_step()),
            Step::Folder => centered(40.0, self.folder_step()),
        })
        .into_element()
    }

    fn language_step(self) -> View {
        card()
            .p_6()
            .gap_6()
            .child(intro(
                || t!("first_run.language_title"),
                || t!("first_run.language_body"),
            ))
            .child(col().children(Language::ALL.into_iter().map(|language| {
                button(language.native_name())
                    .selected(move || i18n::language() == language)
                    .on_press(move || self.emit(FirstRunEvent::Language(language)))
            })))
            .child(
                row().justify_end().child(
                    button(|| t!("first_run.continue"))
                        .primary()
                        .on_press(move || self.step.set(Step::Folder)),
                ),
            )
    }

    fn folder_step(self) -> View {
        card()
            .p_6()
            .gap_6()
            .child(intro(|| t!("first_run.title"), || t!("first_run.body")))
            .child(
                col()
                    .child(card_title(|| t!("first_run.folder_label")))
                    .child(
                        row()
                            .child(
                                text_input(
                                    || t!("first_run.folder_label"),
                                    self.path,
                                    move |text| self.set_path(text.to_owned()),
                                )
                                .auto_focus(true)
                                // Stay in the field when the folder can't be used.
                                .submit_behavior(SubmitBehavior::Submit)
                                .on_submit(move |_: &str| self.confirm())
                                .flex_1()
                                .min_w_0(),
                            )
                            .child(
                                button(|| t!("first_run.browse"))
                                    .icon(Icon::FolderOpen)
                                    .on_press(move || self.browse()),
                            ),
                    )
                    .child(self.note()),
            )
            .child(
                row().justify_end().child(
                    button(|| t!("first_run.continue"))
                        .primary()
                        .disabled(move || self.check.get().is_error())
                        .on_press(move || self.confirm()),
                ),
            )
    }

    /// What will happen to the folder, or why it can't be used.
    fn note(self) -> Text {
        label(move || match (self.error.get(), self.check.get()) {
            (Some(error), _) => t!("first_run.cannot_use", error = error),
            (None, FolderCheck::Blank) => t!("first_run.check.blank"),
            (None, FolderCheck::NotAbsolute) => t!("first_run.check.not_absolute"),
            (None, FolderCheck::IsFile) => t!("first_run.check.is_file"),
            (None, FolderCheck::NotEmpty) => t!("first_run.check.not_empty"),
            (None, FolderCheck::Existing) => t!("first_run.check.existing"),
            (None, FolderCheck::New) => t!("first_run.check.new"),
        })
        .text_color(move || {
            let check = self.check.get();
            if check.is_error() || self.error.with(Option::is_some) {
                danger_color()
            } else if check == FolderCheck::NotEmpty {
                warning_color()
            } else {
                theme().muted_foreground
            }
        })
    }
}

fn intro(title: impl Fn() -> String + 'static, body: impl Fn() -> String + 'static) -> View {
    col()
        .child(muted(|| t!("app.tagline")))
        .child(heading(title))
        .child(body_text(body))
}

/// Like `ui::page`, but in the middle of the window while there is room.
fn centered(max_width: f32, content: View) -> AnyElement {
    scroll()
        .flex_1()
        .min_h_0()
        .child(
            view()
                .w_full()
                .min_h(relative(1.0))
                .items_center()
                .justify_center()
                .p_6()
                .child(content.w_full().max_w(rem(max_width))),
        )
        .into_element()
}
