//! The installed models: a summary, and a dialog that lists and deletes them.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::installed::{InstalledModels, InstalledModule};
use vopre_core::units;

use super::{SettingsEvent, SettingsScreen};
use crate::services::work;
use crate::shared::{preset_label, role_label};
use crate::t;
use crate::ui::{
    Icon, MONO, Tone, body_text, button, card, card_title, col, dialog, dialog_actions,
    full_text_on_hover, label, muted, rem, row, tag,
};

impl SettingsScreen {
    pub(super) fn modules_card(self) -> View {
        let count = computed(move || self.installed.with(|all| all.modules.len()));
        let any = move || count.get() > 0;
        card()
            .child(
                row()
                    .justify_between()
                    .gap_3()
                    .child(
                        col()
                            .gap(px(2.0))
                            .flex_1()
                            .min_w_0()
                            .child(card_title(|| t!("settings_tab.modules.title")))
                            .child(muted(move || {
                                t!(
                                    "settings_tab.modules.summary",
                                    count = count.get(),
                                    size = self.installed_size()
                                )
                            })),
                    )
                    .child(
                        row()
                            .flex_none()
                            .child(when(any, move || {
                                button(move || {
                                    t!("settings_tab.modules.manage", count = count.get())
                                })
                                .small()
                                .primary()
                                .on_press(move || self.open_modules_dialog())
                            }))
                            .child(
                                button(|| t!("settings_tab.modules.open_library"))
                                    .small()
                                    .icon(Icon::HardDrive)
                                    .on_press(move || self.emit(SettingsEvent::OpenModelsLibrary)),
                            ),
                    ),
            )
            .child(when(
                move || !any(),
                || muted(|| t!("settings_tab.modules.empty")),
            ))
    }

    fn installed_size(self) -> String {
        units::bytes(self.installed.with(InstalledModels::total_bytes))
    }

    fn open_modules_dialog(self) {
        self.installed.change(|all| all.pending_delete = None);
        self.refresh_installed();
        self.modules_open.set(true);
    }

    pub(super) fn modules_dialog(self) -> AnyElement {
        dialog(
            self.modules_open,
            move || {
                t!(
                    "settings_tab.modules.modal_title",
                    count = self.installed.with(|all| all.modules.len())
                )
            },
            68.0,
            move || self.modules_open.set(false),
            move || self.modules_dialog_content(),
        )
    }

    fn modules_dialog_content(self) -> View {
        let empty = computed(move || self.installed.with(|all| all.modules.is_empty()));
        let width = signal(0.0_f32);
        let stacked = computed(move || width.get() > 0.0 && width.get() < table_width());
        col()
            .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
            .gap_3()
            .min_h_0()
            .flex_shrink(1.0)
            .child(
                body_text(move || {
                    t!(
                        "settings_tab.modules.modal_subtitle",
                        size = self.installed_size()
                    )
                })
                .text_color(|| theme().muted_foreground),
            )
            .child(when(move || !stacked.get(), header))
            .child(
                when(empty, || {
                    view().p_5().child(
                        label(|| t!("settings_tab.modules.empty"))
                            .text_color(|| theme().muted_foreground),
                    )
                })
                .otherwise(move || {
                    scroll().max_h(rem(34.0)).min_h_0().flex_shrink(1.0).child(
                        view().w_full().child(each(
                            move || self.installed.with(|all| all.modules.clone()),
                            |module| module.id.clone(),
                            move |module, _| {
                                dynamic(move || self.module_row(module, stacked.get()))
                            },
                        )),
                    )
                }),
            )
            .child(
                dialog_actions().child(
                    button(|| t!("settings_tab.modules.close"))
                        .on_press(move || self.modules_open.set(false)),
                ),
            )
    }

    fn module_row(self, module: ReadSignal<InstalledModule>, stacked: bool) -> View {
        let id = stored(module.with_untracked(|m| m.id.clone()));
        let cells = [
            full_text_on_hover(
                move || module.with(|m| m.name.clone()),
                |name| label(name).font_weight(FontWeight::MEDIUM),
            ),
            row()
                .justify_center()
                .child(tag(Tone::Neutral, move || module.with(|m| m.arch.clone()))),
            row().justify_center().child(tag(Tone::Neutral, move || {
                match module.with(|m| m.role) {
                    Some(role) => role_label(role),
                    None => t!("models.step.other"),
                }
            })),
            row().justify_center().child(
                when(
                    move || module.with(|m| m.preset.is_some()),
                    move || {
                        tag(Tone::Neutral, move || {
                            module
                                .with(|m| m.preset)
                                .map(preset_label)
                                .unwrap_or_default()
                        })
                    },
                )
                .otherwise(|| label("—").text_color(|| theme().muted_foreground)),
            ),
            row().justify_end().child(
                label(move || units::bytes(module.with(|m| m.bytes)))
                    .font_family(MONO)
                    .text_color(|| theme().muted_foreground),
            ),
            self.delete_controls(id),
        ];
        if stacked {
            two_lines(cells)
        } else {
            columns(cells)
        }
        .py(px(10.0))
        .border_b_1()
        .border_color(|| theme().border)
    }

    /// "Delete", and once pressed the confirmation in its place.
    fn delete_controls(self, id: Stored<String>) -> View {
        let is = move |which: Option<&String>| id.with(|id| which == Some(id));
        let pending = computed(move || self.installed.with(|all| is(all.pending_delete.as_ref())));
        let deleting = computed(move || self.installed.with(|all| is(all.deleting.as_ref())));
        let busy =
            move || self.is_using_models() || self.installed.with(|all| all.deleting.is_some());
        row().justify_end().child(
            when(pending, move || {
                row()
                    .gap_1()
                    .child(
                        button(|| t!("models.delete.confirm"))
                            .small()
                            .danger()
                            .disabled(busy)
                            .on_press(move || self.delete_module(id.get())),
                    )
                    .child(
                        button(|| t!("common.cancel"))
                            .small()
                            .ghost()
                            .on_press(move || {
                                self.installed.change(|all| all.pending_delete = None);
                            }),
                    )
            })
            .otherwise(move || {
                button(|| t!("settings_tab.modules.delete"))
                    .small()
                    .danger_outline()
                    .icon(Icon::Delete)
                    .loading(deleting)
                    .disabled(busy)
                    .on_press(move || {
                        let busy = untracked(|| self.is_using_models());
                        self.installed
                            .change(|all| all.request_delete(id.get(), busy));
                    })
            }),
        )
    }

    /// A job or the library is. Tracked.
    fn is_using_models(self) -> bool {
        self.activity.is_job_busy() || self.activity.is_library_busy()
    }

    /// Look at the disk again for what is installed.
    pub(super) fn refresh_installed(self) {
        let engine = self.engine.get();
        let scan = work::run(
            self.scope,
            move || {
                let mut found = InstalledModels::default();
                found.refresh(engine.data(), &engine.catalog);
                found.modules
            },
            move |modules| self.installed.change(|all| all.modules = modules),
        );
        if let Some(old) = self.installed_scan.replace(Some(scan)) {
            old.cancel();
        }
    }

    fn delete_module(self, id: String) {
        self.installed.change(|all| all.begin_delete(id.clone()));
        self.activity.set_library_busy(true);
        let engine = self.engine.get();
        work::run(
            self.scope,
            move || {
                if let Err(err) = vopre_env::delete_model(engine.data(), &engine.catalog, &id) {
                    log::warn!("delete model failed: {err}");
                }
                let mut left = InstalledModels::default();
                left.refresh(engine.data(), &engine.catalog);
                left.modules
            },
            move |modules| {
                self.installed.change(|all| {
                    all.deleting = None;
                    all.modules = modules;
                });
                self.activity.set_library_busy(false);
                self.activity.models_changed();
            },
        );
    }
}

/// The least width at which [`columns`] leave room for the name.
fn table_width() -> f32 {
    const GAPS_AND_PADDING: f32 = 92.0;
    rem(49.0)().0 + GAPS_AND_PADDING
}

/// One line of the table in a dialog too narrow for [`columns`] (a small window, a large UI
/// scale), where the name and the buttons would be pushed out.
fn two_lines(cells: [View; 6]) -> View {
    let [name, arch, stage, tier, size, buttons] = cells;
    col()
        .gap(px(6.0))
        .px_4()
        .child(
            row()
                .child(name.flex_1().min_w_0())
                .child(buttons.flex_none()),
        )
        .child(row().child(arch).child(stage).child(tier).child(size))
}

/// One line of the table: name, architecture, stage, tier, size, buttons.
fn columns(cells: [View; 6]) -> View {
    let [name, arch, stage, tier, size, buttons] = cells;
    row()
        .w_full()
        .gap_3()
        .px_4()
        .child(name.flex_1().min_w_0())
        .child(arch.w(rem(7.5)).flex_none())
        .child(stage.w(rem(10.5)).flex_none())
        .child(tier.w(rem(6.5)).flex_none())
        .child(size.w(rem(5.5)).flex_none())
        .child(buttons.w(rem(9.0)).flex_none())
}

fn header() -> View {
    let title = |text: fn() -> String| card_title(text).text_color(|| theme().muted_foreground);
    columns([
        view().child(title(|| t!("settings_tab.modules.col_name"))),
        row()
            .justify_center()
            .child(title(|| t!("settings_tab.modules.col_arch"))),
        row()
            .justify_center()
            .child(title(|| t!("settings_tab.modules.col_stage"))),
        row()
            .justify_center()
            .child(title(|| t!("settings_tab.modules.col_preset"))),
        row()
            .justify_end()
            .child(title(|| t!("settings_tab.modules.col_size"))),
        view(),
    ])
    .flex_none()
    .py_2()
    .border_t_1()
    .border_b_1()
    .border_color(|| theme().border)
}
