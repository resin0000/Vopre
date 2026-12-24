//! Saved manual setups: pick, save, rename, delete.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::Create;
use crate::t;
use crate::ui::{
    Icon, Tone, button, col, danger_color, dialog, dialog_actions, muted, row, secondary, select,
    tag, text_input, with_placeholder,
};

/// What the preset name dialog does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PresetDialog {
    Save,
    Rename,
}

impl Create {
    pub(super) fn presets(self) -> View {
        let known = computed(move || self.job.option(|o| o.current_preset().is_some()));
        let modified = computed(move || self.job.option(|o| o.preset_modified()));
        // A select ignores a pick of what it shows already. A changed preset can be loaded again,
        // so it counts as not picked, with its name in the placeholder's place.
        let picked = computed(move || {
            let name = self.job.option(|o| o.preset.clone());
            name.filter(|_| known.get() && !modified.get())
        });
        let unpicked = move || {
            if modified.get() {
                self.job.option(|o| o.preset.clone()).unwrap_or_default()
            } else {
                t!("job.preset.unsaved")
            }
        };
        let choices = move || {
            self.job.option(|o| {
                let names = o.presets.iter().map(|preset| preset.name.clone());
                names.map(|name| (name.clone(), name)).collect()
            })
        };
        col()
            .gap_1()
            .child(
                row()
                    .child(with_placeholder(
                        select(
                            || t!("job.preset.label"),
                            picked,
                            choices,
                            move || {
                                self.job.busy.get() || self.job.option(|o| o.presets.is_empty())
                            },
                            move |name: String| self.job.update_options(|o| o.load_preset(&name)),
                        ),
                        move || picked.with(Option::is_none),
                        move || {
                            muted(unpicked).text_color(move || {
                                if modified.get() {
                                    theme().foreground
                                } else {
                                    theme().muted_foreground
                                }
                            })
                        },
                    ))
                    .child(
                        button(|| t!("job.preset.save"))
                            .small()
                            .disabled(self.job.busy)
                            .on_press(move || self.preset_dialog.set(Some(PresetDialog::Save))),
                    ),
            )
            .child(when(known, move || {
                row()
                    .gap_1()
                    .child(when(modified, || {
                        tag(Tone::Warning, || t!("job.preset.modified"))
                    }))
                    .child(view().flex_1())
                    .child(
                        button(|| t!("job.preset.rename"))
                            .ghost()
                            .xsmall()
                            .disabled(self.job.busy)
                            .on_press(move || self.preset_dialog.set(Some(PresetDialog::Rename))),
                    )
                    .child(
                        button(|| t!("job.preset.delete"))
                            .ghost()
                            .xsmall()
                            .icon(Icon::Delete)
                            .disabled(self.job.busy)
                            .on_press(move || {
                                self.job.update_options(|o| {
                                    if let Some(name) = o.preset.clone() {
                                        o.delete_preset(&name);
                                    }
                                });
                            }),
                    )
            }))
    }

    pub(crate) fn preset_name_dialog(self) -> impl IntoElement {
        let close = move || {
            self.preset_dialog.set(None);
            self.focus();
        };
        dialog(
            move || self.preset_dialog.with(Option::is_some),
            move || match self.preset_dialog.get() {
                Some(PresetDialog::Rename) => t!("job.preset.rename_title"),
                _ => t!("job.preset.save_title"),
            },
            32.0,
            close,
            move || {
                let kind = self.preset_dialog.get_untracked();
                let rename = kind == Some(PresetDialog::Rename);
                let current = self.job.model.with(|model| model.options.preset.clone());
                let name = signal(current.unwrap_or_default());
                let taken = signal(false);
                let submit = move || {
                    let name = name.get_untracked();
                    let name = name.trim();
                    if name.is_empty() {
                        return;
                    }
                    if self.name_preset(rename, name) {
                        close();
                    } else {
                        taken.set(true);
                    }
                };
                col()
                    .child(
                        text_input(
                            || t!("job.preset.name_placeholder"),
                            name,
                            move |text| {
                                name.set(text.to_owned());
                                taken.set(false);
                            },
                        )
                        .placeholder(|| t!("job.preset.name_placeholder"))
                        .on_submit(move |_: &str| submit())
                        .auto_focus(true),
                    )
                    .child(when(taken, || {
                        secondary(|| t!("job.preset.name_taken")).text_color(danger_color)
                    }))
                    .children((!rename).then(|| secondary(|| t!("job.preset.save_hint"))))
                    .child(
                        dialog_actions()
                            .child(button(|| t!("job.preset.cancel")).on_press(close))
                            .child(
                                button(|| t!("job.preset.confirm"))
                                    .primary()
                                    .on_press(submit),
                            ),
                    )
            },
        )
    }

    /// `false` when another preset has the name already. Saving replaces that one instead.
    fn name_preset(self, rename: bool, name: &str) -> bool {
        let (from, taken) = self.job.model.with(|model| {
            let o = &model.options;
            (o.preset.clone(), o.presets.iter().any(|p| p.name == name))
        });
        match from.filter(|_| rename) {
            Some(from) if taken && from != name => return false,
            Some(from) => self.job.update_options(|o| {
                o.rename_preset(&from, name);
            }),
            None => self.job.update_options(|o| {
                o.save_preset(name);
            }),
        }
        true
    }
}
