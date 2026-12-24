//! Saved manual setups: pick, save, rename, delete.

use nsh_core::prelude::*;

use super::Create;
use super::parts::words;
use crate::t;
use crate::ui::{
    Icon, Tone, button, col, custom_row, danger_color, dialog, dialog_actions, icon_button, label,
    muted, rem, row, secondary, secondary_color, select, tag, text_color, text_input,
    view_of_width, with_placeholder,
};

/// The width of the drop-down, in rems.
const PRESET: f32 = 11.0;

/// What the preset name dialog does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PresetDialog {
    Save,
    Rename,
}

impl Create {
    pub(super) fn preset_row(self) -> View {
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
        let name = words(
            label(|| t!("job.preset.label")),
            when(modified, || {
                row().child(tag(Tone::Warning, || t!("job.preset.modified")))
            }),
        );
        let pick = select(
            || t!("job.preset.label"),
            picked,
            choices,
            move || self.job.option(|o| o.presets.is_empty()),
            move |name: String| self.job.update_options(|o| o.load_preset(&name)),
        );
        let pick = with_placeholder(
            pick,
            move || picked.with(Option::is_none),
            move || {
                muted(unpicked).text_color(move || {
                    if modified.get() {
                        text_color()
                    } else {
                        secondary_color()
                    }
                })
            },
        );
        let rename = move || {
            icon_button(|| Icon::Pencil, || t!("job.preset.rename"))
                .on_press(move || self.preset_dialog.set(Some(PresetDialog::Rename)))
        };
        let delete = move || {
            icon_button(|| Icon::Trash, || t!("job.preset.delete")).on_press(move || {
                self.job.update_options(|o| {
                    if let Some(name) = o.preset.clone() {
                        o.delete_preset(&name);
                    }
                });
                // The button goes and would take the focus with it.
                self.focus();
            })
        };
        custom_row(
            name,
            row()
                .child(view_of_width(PRESET).flex_row().child(pick))
                .child(when(known, move || {
                    row().gap(rem(0.125)).child(rename()).child(delete())
                }))
                .child(
                    button(|| t!("create.models.save_preset"))
                        .on_press(move || self.preset_dialog.set(Some(PresetDialog::Save))),
                ),
        )
    }

    pub(super) fn preset_name_dialog(self) -> impl IntoElement {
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
