//! The box of the models chosen by hand: the saved preset they come from as its header, then a row
//! for each model. A preset holds all of them.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_core::settings::JobOptions;
use vopre_protocol::SepStep;

use super::Create;
use super::parts::below;
use crate::t;
use crate::ui::{
    MenuEntry, Tone, button, col, control_radius_outer, danger_color, dialog, dialog_actions,
    divider, divider_color, more_menu, muted, rem, row, secondary, select, subtle_color, tag,
    text_input, with_placeholder,
};

/// The width of the drop-down, in rems; less where there is little room.
const PRESET: f32 = 14.0;

/// What the preset name dialog does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PresetDialog {
    Save,
    Rename,
}

impl Create {
    pub(super) fn preset_box(self, page: StartPage) -> View {
        let midi = computed(move || self.transcribes(page));
        view().px(rem(1.0)).pb(rem(1.0)).child(
            view()
                .overflow_hidden()
                .rounded(control_radius_outer())
                .border_1()
                .border_color(divider_color)
                .child(self.preset_header())
                .child(divider())
                .child(self.step_row(SepStep::Vocals))
                .child(below(self.step_row(SepStep::Karaoke)))
                .child(when(midi, move || {
                    view()
                        .child(below(self.step_row(SepStep::Dereverb)))
                        .child(below(self.transcription_row()))
                })),
        )
    }

    fn preset_header(self) -> View {
        let known = computed(move || self.job.option(|o| o.current_preset().is_some()));
        let modified = computed(move || self.job.option(|o| o.preset_modified()));
        let picked = computed(move || {
            self.job
                .option(|o| o.current_preset().map(|preset| preset.name.clone()))
        });
        let choices = move || {
            self.job.option(|o| {
                let names = o.presets.iter().map(|preset| preset.name.clone());
                names.map(|name| (name.clone(), name)).collect()
            })
        };
        let pick = select(
            || t!("job.preset.label"),
            picked,
            choices,
            move || self.job.option(|o| o.presets.is_empty()),
            move |name: String| self.job.update_options(|o| o.load_preset(&name)),
        );
        let pick = with_placeholder(
            pick,
            move || !known.get(),
            || muted(|| t!("job.preset.unsaved")),
        );
        let save = button(move || {
            if known.get() {
                t!("job.preset.confirm")
            } else {
                t!("create.models.save_preset")
            }
        })
        .disabled(move || known.get() && !modified.get())
        .on_press(move || self.save_preset());
        // The buttons go to a second line before the drop-down gets too narrow.
        row()
            .flex_wrap()
            .px(rem(1.0))
            .py(rem(0.625))
            .bg(subtle_color)
            .child(
                row()
                    .flex_grow(1.0)
                    .flex_shrink(1.0)
                    .min_w_0()
                    .child(muted(|| t!("job.preset.label")).flex_none())
                    .child(
                        view()
                            .flex_row()
                            .w(rem(PRESET))
                            .min_w(rem(5.0))
                            .flex_shrink(1.0)
                            .child(pick),
                    )
                    .child(when(modified, || {
                        tag(Tone::Warning, || t!("job.preset.modified")).flex_none()
                    })),
            )
            .child(
                row()
                    .flex_none()
                    .child(save)
                    .child(self.preset_menu(known, modified)),
            )
    }

    /// What else can be done with the preset.
    fn preset_menu(self, known: Memo<bool>, modified: Memo<bool>) -> impl IntoElement {
        let ask = move |dialog| self.preset_dialog.set(Some(dialog));
        more_menu(
            || t!("job.preset.more"),
            move || {
                vec![
                    vec![
                        MenuEntry::new(
                            || t!("job.preset.save_as"),
                            move || ask(PresetDialog::Save),
                        ),
                        MenuEntry::new(
                            || t!("job.preset.undo"),
                            move || self.with_preset(|o, name| o.load_preset(name)),
                        )
                        .disabled(move || !modified.get()),
                    ],
                    vec![
                        MenuEntry::new(
                            || t!("job.preset.rename"),
                            move || ask(PresetDialog::Rename),
                        )
                        .disabled(move || !known.get()),
                        MenuEntry::new(
                            || t!("job.preset.delete"),
                            move || self.with_preset(|o, name| o.delete_preset(name)),
                        )
                        .danger()
                        .disabled(move || !known.get()),
                    ],
                ]
            },
        )
    }

    /// Into the preset in use, or a new one if there is none.
    fn save_preset(self) {
        if untracked(|| self.job.option(|o| o.current_preset().is_none())) {
            self.preset_dialog.set(Some(PresetDialog::Save));
            return;
        }
        self.with_preset(|o, name| o.save_preset(name));
        // The button is off now and would take the focus with it.
        self.focus();
    }

    /// Change the options with the name of the preset in use.
    fn with_preset(self, f: impl FnOnce(&mut JobOptions, &str)) {
        self.job.update_options(|o| {
            if let Some(name) = o.preset.clone() {
                f(o, &name);
            }
        });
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
                // A new preset gets a name of its own: `Save` is what replaces the one in use.
                let name = signal(current.filter(|_| rename).unwrap_or_default());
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
