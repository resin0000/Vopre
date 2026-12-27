//! First run: pick a language (only the very first time) and the data folder, which will hold the
//! Python runtime, the models and the songs.
//!
//! Feature `demo`: with the variable `VOPRE_PREVIEW_LANGUAGE_STEP` set, the language step comes
//! first whatever the shell asked for. It is otherwise only seen without `--data-dir`. With it, or
//! in a preview of setup, the chosen folder isn't saved as the choice.

mod folder;

use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use nsh_base::{RadioElement, radio, radio_group};
use nsh_core::LiveRegion;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;
use vopre_protocol::Language;

use self::folder::{FolderCheck, check_folder, prepare_folder, suggest_for_pick};
use crate::services::{files, work};
use crate::shared::{on_enter, on_enter_in, start_actions, start_card, start_page};
use crate::ui::{
    Icon, accent, accent_text, body_text, button, card_title, col, control_radius, danger_color,
    focus_ring, heading, icon, label, rem, row, secondary, secondary_color, subtle_color,
    text_input, warning_color,
};
use crate::{i18n, t};

/// The width of the card in rems.
const WIDTH: f32 = 35.0;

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
    /// The language step came first: there is a way back to it.
    asks_language: bool,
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
        #[cfg(feature = "demo")]
        let ask_language =
            ask_language || std::env::var_os("VOPRE_PREVIEW_LANGUAGE_STEP").is_some();
        Self {
            scope: Owner::current(),
            step: signal(if ask_language {
                Step::Language
            } else {
                Step::Folder
            }),
            asks_language: ask_language,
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
        let saved = prepare_folder(&path).and_then(|()| save_choice(&path));
        match saved {
            Ok(()) => self.emit(FirstRunEvent::Chosen(path)),
            Err(err) => self.error.set(Some(err.to_string())),
        }
    }

    pub fn view(self) -> AnyElement {
        let card = element_ref();
        let go = move |step| {
            self.step.set(step);
            // What had the focus goes. Not to the folder's field: it takes the repeats of an Enter
            // that is still held, and would confirm a folder that nobody has seen.
            work::after(self.scope, Duration::ZERO, move || card.focus());
        };
        on_enter(move || match self.step.get_untracked() {
            Step::Language => go(Step::Folder),
            Step::Folder => self.confirm(),
        });
        let name = move || match self.step.get() {
            Step::Language => t!("first_run.language_title"),
            Step::Folder => t!("first_run.title"),
        };
        let step = dynamic(move || match self.step.get() {
            Step::Language => self.language_step(move || go(Step::Folder)),
            Step::Folder => self.folder_step(move || go(Step::Language)),
        });
        start_page(WIDTH, start_card(&card, name).child(step)).into_element()
    }

    fn language_step(self, go_on: impl Fn() + Copy + 'static) -> View {
        let list = element_ref();
        on_enter_in(list, go_on);
        col()
            .gap(rem(1.0))
            .child(intro(
                || t!("first_run.language_title"),
                || t!("first_run.language_body"),
            ))
            .child(
                view().element_ref(&list).child(
                    radio_group()
                        .axis(Axis::Vertical)
                        .accessibility_label(|| Some(t!("app.language").into()))
                        .gap(rem(0.125))
                        .children(Language::ALL.map(|language| self.language_row(language))),
                ),
            )
            .child(
                start_actions().child(
                    button(|| t!("first_run.continue"))
                        .primary()
                        .on_press(go_on),
                ),
            )
    }

    fn language_row(self, language: Language) -> RadioElement {
        let picked = computed(move || i18n::language() == language);
        let row = element_ref();
        if picked.get_untracked() {
            // Where the arrow keys start, once it is there.
            work::after(self.scope, Duration::ZERO, move || row.focus());
        }
        radio()
            .element_ref(&row)
            .checked(picked)
            .accessibility_label(move || Some(language.native_name().into()))
            .on_change(move |_: &bool| self.emit(FirstRunEvent::Language(language)))
            .flex_row()
            .items_center()
            .h(rem(2.5))
            .px(rem(0.75))
            .rounded(control_radius())
            .bg(move || {
                if picked.get() {
                    subtle_color()
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .hover(|s| s.bg(subtle_color))
            .focus_visible(focus_ring)
            .child(when(picked, || {
                view()
                    .absolute()
                    .left(px(0.0))
                    .top(rem(0.75))
                    .w(px(3.0))
                    .h(rem(1.0))
                    .rounded_full()
                    .bg(accent)
            }))
            .child(label(language.native_name()).flex_1().min_w_0())
            .child(when(picked, || {
                icon(Icon::Check, 1.0).text_color(accent_text)
            }))
    }

    fn folder_step(self, go_back: impl Fn() + 'static) -> View {
        col()
            .gap(rem(1.0))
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
                                .auto_focus(!self.asks_language)
                                // Stay in the field when the folder can't be used.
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
                start_actions()
                    .children(
                        self.asks_language
                            .then(|| button(|| t!("nav.back")).on_press(go_back)),
                    )
                    .child(
                        button(|| t!("first_run.continue"))
                            .primary()
                            .disabled(move || self.check.get().is_error())
                            .on_press(move || self.confirm()),
                    ),
            )
    }

    /// What will happen to the folder, or why it can't be used. Room for two lines, so that the
    /// button stays where it is while the user types.
    fn note(self) -> View {
        let text = secondary(move || match (self.error.get(), self.check.get()) {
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
                secondary_color()
            }
        });
        view()
            .min_h(rem(2.0))
            .accessibility_live_region(|| LiveRegion::Polite)
            .child(text)
    }
}

fn intro(title: impl Fn() -> String + 'static, body: impl Fn() -> String + 'static) -> View {
    col().child(heading(title)).child(body_text(body))
}

/// Remember the folder, but not that of a preview: the choice is the user's.
fn save_choice(path: &Path) -> io::Result<()> {
    #[cfg(feature = "demo")]
    if ["VOPRE_PREVIEW_LANGUAGE_STEP", "VOPRE_PREVIEW_SETUP"]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
    {
        log::info!("preview: {} isn't saved as the choice", path.display());
        return Ok(());
    }
    vopre_env::location::save_data_dir(path).map(|_pointer_file| ())
}
