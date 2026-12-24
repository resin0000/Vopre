//! "Separation": whose models run, those chosen by hand, and the tempo. The backing track has the
//! models in "Mix".

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_core::settings::{MAX_BPM, MIN_BPM, Tier};
use vopre_protocol::{JobMode, SepStep};

use super::parts::{SUB, more_rows};
use super::{Create, texts};
use crate::shared::tier_label;
use crate::t;
use crate::ui::{Choice, group, number_input, option_row, rem, segments};

impl Create {
    pub(super) fn separation_group(self) -> View {
        let page = StartPage::Create(JobMode::Separate);
        group(
            || t!("create.separation"),
            [self.separation_models(), self.tempo_row(page)],
        )
    }

    /// Whose models separate the song, with a row for each that is chosen by hand.
    pub(super) fn separation_models(self) -> View {
        let custom = move || self.job.option(|o| o.is_manual());
        view()
            .child(self.level_choice_row())
            .child(more_rows(custom, move || {
                [
                    self.preset_row(),
                    self.step_row(SepStep::Vocals),
                    self.step_row(SepStep::Karaoke),
                ]
                .map(|row| row.pl(rem(SUB)))
                .into()
            }))
    }

    /// The three levels and "Custom", which shows a row for each model.
    pub(super) fn level_choice_row(self) -> View {
        let level = move || self.job.option(|o| o.level());
        let tiers = Tier::ALL.map(|tier| {
            Choice::new(Some(tier), move || tier_label(tier))
                .tooltip(move || texts::level_hint(Some(tier)))
        });
        let custom = Choice::new(None, || t!("create.models.custom"))
            .tooltip(|| texts::level_hint(None))
            .element_ref(self.custom_choice);
        option_row(
            || t!("create.models.title"),
            Some((move || texts::level_hint(level())).into_reactive()),
            segments(
                || t!("create.models.title"),
                level,
                tiers.into_iter().chain([custom]),
                false,
                move |level| self.job.update_options(|o| o.set_level(level)),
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
        option_row(
            || t!("create.tempo.title"),
            Some(caption.into_reactive()),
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
}
