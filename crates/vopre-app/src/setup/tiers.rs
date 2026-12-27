//! The step where the user picks a tier: three cards, the models the picked one still needs, and
//! the button that downloads them.

use nsh_base::{RadioElement, radio, radio_group};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;
use vopre_core::engine::download_bytes;
use vopre_core::settings::Tier;
use vopre_core::setup::{Phase, tier_index};
use vopre_core::units;

use super::Setup;
use crate::shared::{ModelRow, ModelState, model_list, on_enter_in, start_actions, tier_label};
use crate::t;
use crate::ui::{
    Tone, accent, body_text, button, card_line, card_title, col, control_color, control_hover,
    control_radius, control_radius_outer, focus_ring, heading, muted, outline_color, rem, row,
    scale, secondary, subtle_color, tag,
};

/// Below this width of the window, in units of the UI scale, the tiers are one below the other.
const SIDE_BY_SIDE: f32 = 720.0;

impl Setup {
    pub(super) fn tiers(self) -> View {
        let missing = computed(move || self.missing(self.tier()));
        let nothing_missing = computed(move || missing.with(Vec::is_empty));
        let rows = computed(move || missing.with(|ids| self.model_rows(ids)));
        let stacked = computed(move || is_stacked(nsh_core::element::window().width.0, scale()));
        // As high for every tier, so that the buttons stay in place.
        let most = Tier::ALL.map(|tier| untracked(|| self.missing(tier)).len());
        let most = most.into_iter().max().unwrap_or(0).max(1) as f32;
        let cards = element_ref();
        on_enter_in(cards, move || self.confirm());
        col()
            .gap(rem(1.0))
            .child(
                col()
                    .child(heading(|| t!("setup.models.title")))
                    .child(body_text(|| t!("setup.models.body"))),
            )
            .child(
                view()
                    .element_ref(&cards)
                    .child(dynamic(move || self.tier_cards(stacked.get()))),
            )
            .child(
                view()
                    .min_h(rem(1.5 * most + 1.25))
                    .p(rem(0.75))
                    .rounded(control_radius())
                    .bg(subtle_color)
                    .child(
                        when(nothing_missing, || muted(|| t!("setup.models.installed")))
                            .otherwise(move || model_list(move || rows.get())),
                    ),
            )
    }

    pub(super) fn tier_buttons(self) -> View {
        let missing = computed(move || self.missing(self.tier()));
        start_actions()
            .child(button(|| t!("setup.models.later")).on_press(move || self.finish()))
            .child(
                button(move || {
                    missing.with(|ids| {
                        if ids.is_empty() {
                            t!("setup.models.use")
                        } else {
                            t!("setup.models.download", size = self.size_of(ids))
                        }
                    })
                })
                .primary()
                .on_press(move || self.download_tier()),
            )
    }

    fn tier_cards(self, stacked: bool) -> impl IntoElement {
        let group = radio_group()
            .accessibility_label(|| Some(t!("setup.models.title").into()))
            .gap(rem(if stacked { 0.5 } else { 0.75 }));
        let group = if stacked {
            group.axis(Axis::Vertical)
        } else {
            group.axis(Axis::Horizontal).flex_row().items_stretch()
        };
        group.children(Tier::ALL.map(|tier| self.tier_card(tier, stacked)))
    }

    /// One tier to pick: name, a hardware suggestion and what it still needs to download.
    fn tier_card(self, tier: Tier, stacked: bool) -> RadioElement {
        let on = computed(move || self.tier() == tier);
        let recommended = computed(move || self.read(|model| model.recommended_tier() == tier));
        let hardware = move || match tier {
            Tier::Fast => t!("setup.tier.fast_hw"),
            Tier::Balanced => t!("setup.tier.balanced_hw"),
            Tier::Quality => t!("setup.tier.quality_hw"),
        };
        let missing = computed(move || self.missing(tier));
        let size = move || {
            missing.with(|ids| {
                if ids.is_empty() {
                    t!("setup.models.installed")
                } else {
                    t!("setup.models.needs", size = self.size_of(ids))
                }
            })
        };
        let card = radio()
            .checked(on)
            .accessibility_label(move || {
                let tag = recommended.get().then(|| t!("setup.models.recommended"));
                let name = [Some(tier_label(tier)), tag].into_iter().flatten();
                let name = name.collect::<Vec<_>>().join(", ");
                Some(format!("{name}. {} {}", hardware(), size()).into())
            })
            .on_change(move |_: &bool| self.change(|model| model.tier = tier))
            .gap(rem(0.5))
            .p(rem(0.75))
            .rounded(control_radius_outer())
            .border_1()
            .border_color(move || if on.get() { accent() } else { card_line() })
            .bg(control_color)
            .hover(|s| s.bg(control_hover))
            .focus_visible(focus_ring);
        let name = row()
            .flex_wrap()
            .child(mark(on))
            .child(card_title(move || tier_label(tier)))
            .child(when(recommended, || {
                tag(Tone::Info, || t!("setup.models.recommended"))
            }));
        if stacked {
            card.child(name.child(view().flex_1()).child(muted(size)))
                .child(secondary(hardware))
        } else {
            // Share the row equally and let the text wrap instead of widening the card.
            card.flex_1()
                .min_w_0()
                .child(name)
                .child(secondary(hardware))
                .child(view().flex_1())
                .child(muted(size))
        }
    }

    /// The picked tier. Tracked.
    fn tier(self) -> Tier {
        self.read(|model| model.tier)
    }

    /// The models `tier` still needs. Tracked.
    fn missing(self, tier: Tier) -> Vec<String> {
        self.read(|model| match &model.phase {
            Phase::NeedModels { needs } => needs[tier_index(tier)].clone(),
            _ => Vec::new(),
        })
    }

    fn size_of(self, ids: &[String]) -> String {
        let mb = self
            .running_engine()
            .map_or(0, |engine| engine.size_mb(ids));
        units::megabytes(mb)
    }

    /// The models about to be downloaded, by name, with their sizes.
    fn model_rows(self, ids: &[String]) -> Vec<ModelRow> {
        let Some(engine) = self.running_engine() else {
            return Vec::new();
        };
        let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let known = vopre_env::known_sizes(engine.data(), &engine.catalog, &id_refs);
        ids.iter()
            .map(|id| {
                let (bytes, _) = download_bytes(&engine.catalog, std::slice::from_ref(id), &known);
                ModelRow {
                    name: engine.catalog.display_name(id).to_string().into(),
                    role: None,
                    state: ModelState::Download { bytes },
                }
            })
            .collect()
    }
}

/// The circle of a radio button.
fn mark(on: Memo<bool>) -> View {
    view()
        .size(rem(1.0))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(move || if on.get() { accent() } else { outline_color() })
        .child(when(on, || view().size(rem(0.5)).rounded_full().bg(accent)))
}

fn is_stacked(window_width: f32, scale: f32) -> bool {
    window_width / scale < SIDE_BY_SIDE
}

#[cfg(test)]
mod tests {
    use super::is_stacked;

    #[test]
    fn the_tiers_are_stacked_where_the_card_is_narrow() {
        assert!(!is_stacked(1280.0, 1.0));
        assert!(!is_stacked(1280.0, 1.5));
        assert!(!is_stacked(920.0, 1.0));
        assert!(is_stacked(920.0, 1.5));
    }
}
