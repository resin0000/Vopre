//! "Separation": whose models run, those chosen by hand, and the tempo. The backing track has the
//! models in "Mix".

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_core::settings::{MAX_BPM, MIN_BPM, Tier};
use vopre_protocol::{DuetMode, JobMode};

use super::{Create, texts};
use crate::shared::tier_label;
use crate::t;
use crate::ui::{Choice, group, number_input, option_row, segments};

impl Create {
    pub(super) fn separation_group(self) -> View {
        let page = StartPage::Create(JobMode::Separate);
        group(
            || t!("create.separation"),
            [
                self.separation_models(page),
                self.duet_row(),
                self.tempo_row(page),
            ],
        )
    }

    /// Whose models the job runs, with a box of those chosen by hand.
    pub(super) fn separation_models(self, page: StartPage) -> View {
        let custom = computed(move || self.job.option(|o| o.is_manual()));
        view()
            .child(self.level_choice_row())
            .child(when(custom, move || self.preset_box(page)))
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

    /// Off by default. The caption warns about the models' license before anything is
    /// downloaded.
    fn duet_row(self) -> View {
        let duet = move || self.job.option(|o| o.duet);
        let caption = move || {
            if duet().is_some() {
                t!("create.duet.license")
            } else {
                t!("create.duet.caption")
            }
        };
        let off = Choice::new(None, || t!("create.duet.off"));
        let modes = DuetMode::ALL.map(|mode| {
            Choice::new(Some(mode), move || match mode {
                DuetMode::MaleFemale => t!("create.duet.male_female"),
                DuetMode::Singers => t!("create.duet.singers"),
            })
        });
        option_row(
            || t!("create.duet.title"),
            Some(caption.into_reactive()),
            segments(
                || t!("create.duet.title"),
                duet,
                std::iter::once(off).chain(modes),
                false,
                move |mode| self.job.update_options(|o| o.duet = mode),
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
