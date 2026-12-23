//! The step where the user picks a tier: three cards, the models the picked one still needs, and
//! the button that downloads them.

use nsh_base::{RadioElement, radio, radio_group, theme};
use nsh_core::element::{ElementRef, KeyOptions, on_key_with};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;
use vopre_core::engine::download_bytes;
use vopre_core::settings::Tier;
use vopre_core::setup::{Phase, tier_index};
use vopre_core::units;

use super::Setup;
use crate::shared::{ModelRow, ModelState, model_list};
use crate::t;
use crate::ui::{
    Icon, Tone, body_text, button, card, card_title, col, heading, label, muted, row, tag,
};

impl Setup {
    pub(super) fn tiers(self) -> View {
        let missing = computed(move || self.missing(self.read(|model| model.tier)));
        let nothing_missing = computed(move || missing.with(Vec::is_empty));
        let rows = computed(move || missing.with(|ids| self.model_rows(ids)));
        let cards = element_ref();
        self.confirm_from(cards);
        col()
            .gap_3()
            .child(heading(|| t!("setup.models.title")))
            .child(body_text(|| t!("setup.models.body")))
            .child(
                view().element_ref(&cards).child(
                    radio_group()
                        .axis(Axis::Horizontal)
                        .accessibility_label(|| Some(t!("setup.models.title").into()))
                        .flex_row()
                        .items_stretch()
                        .gap_3()
                        .children(Tier::ALL.into_iter().map(|tier| self.tier_card(tier))),
                ),
            )
            .child(
                when(nothing_missing, view)
                    .otherwise(move || card().child(model_list(move || rows.get()))),
            )
            .child(
                row()
                    .justify_end()
                    .child(
                        button(|| t!("setup.models.later"))
                            .ghost()
                            .on_press(move || self.finish()),
                    )
                    .child(
                        button(move || {
                            if nothing_missing.get() {
                                t!("setup.models.use")
                            } else {
                                let size = missing.with(|ids| self.size_of(ids));
                                t!("setup.models.download", size = size)
                            }
                        })
                        .primary()
                        .icon(Icon::ArrowDown)
                        .on_press(move || self.download_tier()),
                    ),
            )
    }

    /// A tier with the keyboard focus would take Enter for itself, to pick what is picked already.
    fn confirm_from(self, cards: ElementRef) {
        let focused = signal(false);
        cards.on_focus_in(move || focused.set(true));
        cards.on_focus_out(move || focused.set(false));
        effect(move || {
            if focused.get() {
                let options = KeyOptions {
                    for_focus: true,
                    ..KeyOptions::default()
                };
                on_key_with("enter", options, move |_| self.confirm());
            }
        });
    }

    /// One tier to pick: name, a hardware suggestion and what it still needs to download.
    fn tier_card(self, tier: Tier) -> RadioElement {
        let on = computed(move || self.read(|model| model.tier == tier));
        let recommended = computed(move || self.read(|model| model.recommended_tier() == tier));
        let name = move || match tier {
            Tier::Fast => t!("job.tier.fast"),
            Tier::Balanced => t!("job.tier.balanced"),
            Tier::Quality => t!("job.tier.quality"),
        };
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
        radio()
            .checked(on)
            .accessibility_label(move || {
                let default = recommended.get().then(|| t!("setup.models.recommended"));
                let name = [Some(name()), default].into_iter().flatten();
                let name = name.collect::<Vec<_>>().join(", ");
                Some(format!("{name}. {} {}", hardware(), size()).into())
            })
            .on_change(move |_: &bool| self.change(|model| model.tier = tier))
            // Share the row equally and let the text wrap instead of widening the card.
            .flex_1()
            .min_w_0()
            .gap_2()
            .p_3()
            .rounded(|| theme().radius)
            .border_2()
            .border_color(move || {
                if on.get() {
                    theme().primary
                } else {
                    theme().border
                }
            })
            .bg(move || {
                if on.get() {
                    theme().secondary
                } else {
                    theme().card.opacity(0.4)
                }
            })
            .hover(|s| s.bg(|| theme().secondary))
            .focus_visible(|s| {
                s.outline(px(2.0))
                    .outline_color(|| theme().ring)
                    .outline_offset(px(1.0))
            })
            .child(
                row()
                    .flex_wrap()
                    .child(card_title(name))
                    .child(when(recommended, || {
                        tag(Tone::Neutral, || t!("setup.models.recommended"))
                    })),
            )
            .child(label(hardware))
            .child(muted(size))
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
