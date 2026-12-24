//! "Separation": the quality, the tempo and the way to the page where models are chosen by hand.
//! The backing track has the quality and the models in "Mix".

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_core::settings::{MAX_BPM, MIN_BPM, Tier};
use vopre_protocol::JobMode;

use super::parts::{hinted, words};
use super::{Create, texts};
use crate::shared::tier_label;
use crate::t;
use crate::ui::{Choice, custom_row, group, label, link_row, number_input, secondary, segments};

impl Create {
    pub(super) fn separation_group(self) -> View {
        let page = StartPage::Create(JobMode::Separate);
        group(
            || t!("create.separation"),
            [
                self.quality_row(page),
                self.tempo_row(page),
                self.models_row(page),
            ],
        )
    }

    /// Models chosen by hand take the place of a quality.
    pub(super) fn quality_row(self, page: StartPage) -> View {
        let manual = computed(move || self.job.option(|o| o.is_manual()));
        let models = self.models_of(page);
        let caption = move || {
            let used = if manual.get() {
                t!("create.quality.by_you")
            } else {
                t!("create.quality.models", count = models.with(Vec::len))
            };
            format!("{used} · {}", texts::to_download(&models.get()))
        };
        custom_row(
            words(label(|| t!("create.quality.title")), secondary(caption)),
            when(
                move || !manual.get(),
                move || {
                    segments(
                        || t!("create.quality.title"),
                        move || self.job.option(|o| o.tier),
                        Tier::ALL.map(|tier| {
                            Choice::new(tier, move || tier_label(tier))
                                .tooltip(move || texts::tier_hint(tier))
                        }),
                        false,
                        move |tier| self.job.update_options(|o| o.tier = tier),
                    )
                },
            ),
        )
    }

    pub(super) fn tempo_row(self, page: StartPage) -> View {
        let too_slow = computed(move || self.bpm(page).is_some_and(|bpm| bpm < MIN_BPM));
        let caption = move || {
            if too_slow.get() {
                t!("create.tempo.too_slow", min = MIN_BPM)
            } else {
                t!("create.tempo.caption")
            }
        };
        custom_row(
            words(
                hinted(|| t!("create.tempo.title"), || t!("create.tempo.hint")),
                secondary(caption),
            ),
            number_input(
                || t!("create.tempo.title"),
                move || self.bpm(page),
                (0.0, MAX_BPM, 1.0),
                false,
                move |bpm| self.set_bpm(page, bpm),
            )
            .placeholder(|| Some(t!("create.tempo.auto").into())),
        )
    }

    pub(super) fn models_row(self, page: StartPage) -> View {
        link_row(
            || t!("create.models.title"),
            None,
            false,
            move || self.open_models(page),
        )
    }
}
