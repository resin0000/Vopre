//! Language, theme, the UI scale, and the sound at the end of a job.

use nsh_core::prelude::*;
use vopre_core::settings::{
    DEFAULT_UI_SCALE_PCT, MAX_UI_SCALE_PCT, MIN_UI_SCALE_PCT, ThemeChoice, UI_SCALE_STEP_PCT,
};
use vopre_protocol::Language;

use super::{SettingsEvent, SettingsScreen};
use crate::i18n;
use crate::shared::language_name;
use crate::t;
use crate::ui::{
    Choice, Face, Icon, button, control_radius, face, group, icon_button, label, option_row, rem,
    row, segments, select, switch, view_of_width,
};

impl SettingsScreen {
    pub(super) fn appearance(self) -> View {
        group(
            || t!("settings_tab.appearance.title"),
            [
                option_row(|| t!("app.language"), None, self.language_select()),
                option_row(
                    || t!("settings_tab.appearance.theme"),
                    None,
                    self.theme_choice(),
                ),
                option_row(
                    || t!("settings_tab.appearance.scale"),
                    None,
                    self.scale_stepper(),
                ),
                option_row(
                    || t!("settings_tab.appearance.sound"),
                    None,
                    self.sound_switch(),
                ),
            ],
        )
    }

    fn language_select(self) -> View {
        view_of_width(10.5).child(select(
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
        ))
    }

    fn theme_choice(self) -> View {
        segments(
            || t!("settings_tab.appearance.theme"),
            move || {
                self.settings
                    .with(|s| (!s.follow_system).then_some(s.theme))
            },
            [
                Choice::new(None, || t!("settings_tab.appearance.theme_system")),
                Choice::new(Some(ThemeChoice::Light), || {
                    t!("settings_tab.appearance.theme_light")
                }),
                Choice::new(Some(ThemeChoice::Dark), || {
                    t!("settings_tab.appearance.theme_dark")
                }),
            ],
            false,
            move |theme| self.emit(SettingsEvent::SetTheme(theme)),
        )
    }

    /// The row names it already, so it has a name for screen readers but no text of its own.
    fn sound_switch(self) -> impl IntoElement {
        switch(
            move || self.settings.with(|s| s.job.sound),
            "",
            false,
            move |on| self.emit(SettingsEvent::SetSound(on)),
        )
        .accessibility_label(move || Some(t!("settings_tab.appearance.sound").into()))
    }

    fn scale_stepper(self) -> View {
        let pct = computed(move || self.ui_scale_pct());
        let stepper = row()
            .h(rem(2.0))
            .px(rem(0.125))
            .gap(rem(0.125))
            .rounded(control_radius())
            .child(
                icon_button(
                    || Icon::Minus,
                    || t!("settings_tab.appearance.scale_decrease"),
                )
                .small()
                .disabled(move || pct.get() <= MIN_UI_SCALE_PCT)
                .on_press(move || self.set_ui_scale(pct.get_untracked() - UI_SCALE_STEP_PCT)),
            )
            .child(
                view_of_width(3.0)
                    .items_center()
                    .child(label(move || format!("{}%", pct.get())).tabular_nums()),
            )
            .child(
                icon_button(
                    || Icon::Plus,
                    || t!("settings_tab.appearance.scale_increase"),
                )
                .small()
                .disabled(move || pct.get() >= MAX_UI_SCALE_PCT)
                .on_press(move || self.set_ui_scale(pct.get_untracked() + UI_SCALE_STEP_PCT)),
            );
        row()
            .child(when(
                move || pct.get() != DEFAULT_UI_SCALE_PCT,
                move || {
                    button(|| t!("settings_tab.appearance.scale_reset"))
                        .ghost()
                        .on_press(move || self.set_ui_scale(DEFAULT_UI_SCALE_PCT))
                },
            ))
            .child(face(stepper, || Face::Neutral, || false))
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
