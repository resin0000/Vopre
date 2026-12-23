//! Language, theme, the sound at the end of a job, and the UI scale.

use nsh_core::prelude::*;
use vopre_core::settings::{
    DEFAULT_UI_SCALE_PCT, MAX_UI_SCALE_PCT, MIN_UI_SCALE_PCT, ThemeChoice, UI_SCALE_STEP_PCT,
};
use vopre_protocol::Language;

use super::parts::{name_with_hint, setting};
use super::{SettingsEvent, SettingsScreen};
use crate::i18n;
use crate::shared::language_name;
use crate::t;
use crate::ui::{
    Icon, MONO, button, card, card_title, divider, field_box, icon, icon_button, label, rem, row,
    select, switch, view_of_width,
};

impl SettingsScreen {
    pub(super) fn appearance_card(self) -> View {
        card()
            .child(card_title(|| t!("settings_tab.appearance.title")))
            .child(setting(
                name_with_hint(
                    || t!("app.language"),
                    || t!("settings_tab.appearance.lang_hint"),
                ),
                self.language_select(),
            ))
            .child(divider())
            .child(setting(
                name_with_hint(
                    || t!("settings_tab.appearance.theme"),
                    || t!("settings_tab.appearance.theme_hint"),
                ),
                self.theme_button(),
            ))
            .child(divider())
            .child(setting(
                name_with_hint(
                    || t!("job.sound"),
                    || t!("settings_tab.appearance.sound_hint"),
                ),
                self.sound_switch(),
            ))
            .child(divider())
            .child(setting(
                name_with_hint(
                    || t!("settings_tab.appearance.scale"),
                    || t!("settings_tab.appearance.scale_hint"),
                ),
                self.scale_stepper(),
            ))
    }

    fn language_select(self) -> View {
        row()
            .flex_none()
            .child(icon(Icon::Globe, 0.875))
            .child(view_of_width(10.5).child(select(
                || t!("app.language"),
                || Some(i18n::language()),
                || {
                    Language::ALL
                        .into_iter()
                        .map(|one| (one, language_name(one).to_owned()))
                        .collect()
                },
                false,
                move |language| self.emit(SettingsEvent::SetLanguage(language)),
            )))
    }

    fn theme_button(self) -> impl IntoElement {
        let dark = computed(move || self.settings.with(|s| s.theme == ThemeChoice::Dark));
        // Made anew for the other icon: a text button takes a fixed one.
        dynamic(move || {
            let dark = dark.get();
            button(move || {
                if dark {
                    t!("app.light_mode")
                } else {
                    t!("app.dark_mode")
                }
            })
            .small()
            .icon(if dark { Icon::Sun } else { Icon::Moon })
            .on_press(move || self.emit(SettingsEvent::ToggleTheme))
        })
    }

    /// The row names it already, so it has a name for screen readers but no text of its own.
    fn sound_switch(self) -> impl IntoElement {
        switch(
            move || self.settings.with(|s| s.job.sound),
            "",
            false,
            move |on| self.emit(SettingsEvent::SetSound(on)),
        )
        .accessibility_label(move || Some(t!("job.sound").into()))
        .gap(px(0.0))
        .flex_none()
    }

    fn scale_stepper(self) -> View {
        let pct = computed(move || self.ui_scale_pct());
        row()
            .flex_none()
            .gap(px(6.0))
            .child(when(
                move || pct.get() != DEFAULT_UI_SCALE_PCT,
                move || {
                    button(|| t!("settings_tab.appearance.scale_reset"))
                        .xsmall()
                        .ghost()
                        .on_press(move || self.set_ui_scale(DEFAULT_UI_SCALE_PCT))
                },
            ))
            .child(
                field_box()
                    .flex_row()
                    .items_center()
                    .px(px(0.0))
                    .py(px(0.0))
                    .child(
                        icon_button(
                            || Icon::ChevronLeft,
                            || t!("settings_tab.appearance.scale_decrease"),
                        )
                        .small()
                        .disabled(move || pct.get() <= MIN_UI_SCALE_PCT)
                        .on_press(move || {
                            self.set_ui_scale(pct.get_untracked() - UI_SCALE_STEP_PCT);
                        }),
                    )
                    .child(
                        view().w(rem(4.0)).items_center().child(
                            label(move || format!("{}%", pct.get()))
                                .font_weight(FontWeight::MEDIUM)
                                .font_family(MONO),
                        ),
                    )
                    .child(
                        icon_button(
                            || Icon::ChevronRight,
                            || t!("settings_tab.appearance.scale_increase"),
                        )
                        .small()
                        .disabled(move || pct.get() >= MAX_UI_SCALE_PCT)
                        .on_press(move || {
                            self.set_ui_scale(pct.get_untracked() + UI_SCALE_STEP_PCT);
                        }),
                    ),
            )
    }

    fn ui_scale_pct(self) -> u32 {
        self.settings
            .with(|s| s.ui_scale_pct.clamp(MIN_UI_SCALE_PCT, MAX_UI_SCALE_PCT))
    }

    fn set_ui_scale(self, pct: u32) {
        let pct = pct.clamp(MIN_UI_SCALE_PCT, MAX_UI_SCALE_PCT);
        if untracked(|| self.ui_scale_pct()) != pct {
            self.emit(SettingsEvent::SetUiScale(pct));
        }
    }
}
