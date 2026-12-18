//! First run: choose the data folder that will hold the Python runtime, models and songs.

use std::path::{Path, PathBuf};

use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    label::Label,
    v_flex,
};
use gpui_kit::component::{Disableable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

/// Sub-folders a Vopre data folder has; one of them is enough to recognise one.
const MARKERS: [&str; 5] = ["envs", "tools", "models", "songs", "settings.toml"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderCheck {
    /// Doesn't exist yet or is empty: it will be created.
    New,
    /// Already a Vopre data folder: it will be reused.
    Existing,
    /// Has other files: allowed, but say so.
    NotEmpty,
    Blank,
    NotAbsolute,
    IsFile,
}

impl FolderCheck {
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Blank | Self::NotAbsolute | Self::IsFile)
    }
}

pub fn is_vopre_folder(path: &Path) -> bool {
    MARKERS.iter().any(|m| path.join(m).exists())
}

pub fn check_folder(text: &str) -> FolderCheck {
    let text = text.trim();
    if text.is_empty() {
        return FolderCheck::Blank;
    }
    let path = Path::new(text);
    if !path.is_absolute() {
        return FolderCheck::NotAbsolute;
    }
    if path.is_file() {
        return FolderCheck::IsFile;
    }
    if is_vopre_folder(path) {
        return FolderCheck::Existing;
    }
    let has_entries = std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_some());
    if has_entries {
        FolderCheck::NotEmpty
    } else {
        FolderCheck::New
    }
}

/// When the user picks a folder that already holds other things, put Vopre in a sub-folder.
pub fn suggest_for_pick(picked: PathBuf) -> PathBuf {
    match check_folder(&picked.to_string_lossy()) {
        FolderCheck::NotEmpty => picked.join("Vopre"),
        _ => picked,
    }
}

/// Create the folder and prove we can write there.
fn prepare_folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    let probe = path.join(".vopre-write-test");
    std::fs::write(&probe, b"ok")?;
    std::fs::remove_file(probe)
}

pub enum FirstRunEvent {
    Chosen(PathBuf),
}

pub struct FirstRunView {
    path: Entity<InputState>,
    check: FolderCheck,
    /// Set when creating or saving the folder failed.
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FirstRunEvent> for FirstRunView {}

impl FirstRunView {
    pub fn new(initial: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = initial.display().to_string();
        let check = check_folder(&text);
        let path = cx.new(|cx| InputState::new(window, cx).default_value(text));
        let sub = cx.subscribe_in(
            &path,
            window,
            |this, state, event, window, cx| match event {
                InputEvent::Change => {
                    this.check = check_folder(&state.read(cx).value());
                    this.error = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.confirm(window, cx),
                _ => {}
            },
        );
        path.update(cx, |state, cx| state.focus(window, cx));
        Self {
            path,
            check,
            error: None,
            _subscriptions: vec![sub],
        }
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("first_run.pick_prompt").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(picked) = paths.into_iter().next() else {
                return;
            };
            let path = suggest_for_pick(picked);
            let _ = this.update_in(cx, |this, window, cx| {
                this.path.update(cx, |state, cx| {
                    state.set_value(path.display().to_string(), window, cx)
                });
                this.check = check_folder(&this.path.read(cx).value());
                this.error = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.path.read(cx).value().trim().to_string();
        self.check = check_folder(&text);
        if self.check.is_error() {
            cx.notify();
            return;
        }
        let path = PathBuf::from(text);
        let result = prepare_folder(&path).and_then(|_| vopre_env::location::save_data_dir(&path));
        match result {
            Ok(_pointer_file) => cx.emit(FirstRunEvent::Chosen(path)),
            Err(err) => {
                self.error = Some(
                    t!("first_run.cannot_use", error = err.to_string())
                        .into_owned()
                        .into(),
                );
                cx.notify();
            }
        }
    }
}

impl Render for FirstRunView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (note, color) = match (&self.error, &self.check) {
            (Some(err), _) => (err.clone(), theme.danger),
            (None, FolderCheck::Blank) => (
                t!("first_run.check.blank").into_owned().into(),
                theme.danger,
            ),
            (None, FolderCheck::NotAbsolute) => (
                t!("first_run.check.not_absolute").into_owned().into(),
                theme.danger,
            ),
            (None, FolderCheck::IsFile) => (
                t!("first_run.check.is_file").into_owned().into(),
                theme.danger,
            ),
            (None, FolderCheck::NotEmpty) => (
                t!("first_run.check.not_empty").into_owned().into(),
                theme.warning,
            ),
            (None, FolderCheck::Existing) => (
                t!("first_run.check.existing").into_owned().into(),
                theme.muted_foreground,
            ),
            (None, FolderCheck::New) => (
                t!("first_run.check.new").into_owned().into(),
                theme.muted_foreground,
            ),
        };
        let blocked = self.check.is_error();

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_8()
            .child(
                v_flex()
                    .w_full()
                    .max_w(rems(40.))
                    .gap_6()
                    .child(
                        v_flex()
                            .gap_2()
                            .child(
                                Label::new(t!("app.tagline"))
                                    .text_sm()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(Label::new(t!("first_run.title")).text_xl().font_semibold())
                            .child(
                                Label::new(t!("first_run.body")).text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .child(
                                Label::new(t!("first_run.folder_label"))
                                    .text_sm()
                                    .font_medium(),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Input::new(&self.path)
                                                .aria_label(t!("first_run.folder_label")),
                                        ),
                                    )
                                    .child(
                                        Button::new("browse-data-folder")
                                            .icon(IconName::FolderOpen)
                                            .label(t!("first_run.browse"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.browse(window, cx)
                                            })),
                                    ),
                            )
                            .child(Label::new(note).text_sm().text_color(color)),
                    )
                    .child(
                        h_flex().justify_end().child(
                            Button::new("confirm-data-folder")
                                .primary()
                                .large()
                                .label(t!("first_run.continue"))
                                .disabled(blocked)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.confirm(window, cx)),
                                ),
                        ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the gpui_kit glob would shadow #[test] with GPUI's test macro.
    use super::{FolderCheck, check_folder, suggest_for_pick};
    use std::path::Path;

    #[test]
    fn folder_checks() {
        assert_eq!(check_folder("  "), FolderCheck::Blank);
        assert_eq!(check_folder("relative\\path"), FolderCheck::NotAbsolute);

        let root = std::env::temp_dir().join(format!("vopre-first-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let text = |p: &Path| p.display().to_string();

        assert_eq!(check_folder(&text(&root)), FolderCheck::New);
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(check_folder(&text(&root)), FolderCheck::New);

        std::fs::write(root.join("notes.txt"), "x").unwrap();
        assert_eq!(check_folder(&text(&root)), FolderCheck::NotEmpty);
        assert_eq!(
            check_folder(&text(&root.join("notes.txt"))),
            FolderCheck::IsFile
        );
        assert_eq!(suggest_for_pick(root.clone()), root.join("Vopre"));

        std::fs::create_dir_all(root.join("models")).unwrap();
        assert_eq!(check_folder(&text(&root)), FolderCheck::Existing);
        assert_eq!(suggest_for_pick(root.clone()), root);

        let _ = std::fs::remove_dir_all(root);
    }
}
