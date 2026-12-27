//! "Used by Vopre": the installed models that aren't for separation (tempo, transcription, lyrics).
//! A job downloads them when it needs them, so they can only be deleted here.

use nsh_core::prelude::*;
use vopre_core::installed::InstalledModule;
use vopre_core::library::Library;
use vopre_core::model_query::{Size, StepFilter};

use super::{Models, cells};
use crate::shared::role_label;
use crate::t;
use crate::ui::{group, rem, row};

impl Models {
    /// Those that the search finds; they belong to no step. Tracked.
    pub(super) fn used(self) -> Vec<InstalledModule> {
        let (step, query) = self.read(|l: &Library| (l.filter.step, l.filter.query.clone()));
        if step != StepFilter::All {
            return Vec::new();
        }
        let engine = self.engine.get();
        self.installed.with(|all| {
            all.iter()
                .filter(|one| !engine.catalog.separators.contains_key(&one.id))
                .filter(|one| found(one, &role(one), &query))
                .cloned()
                .collect()
        })
    }

    pub(super) fn used_by_vopre(self) -> View {
        let shown = computed(move || self.used());
        view().child(dynamic(move || {
            let shown = shown.get();
            (!shown.is_empty()).then(|| {
                let rows = shown.into_iter().map(|one| self.used_row(one));
                group(|| t!("models.used.title"), rows).pt(rem(1.5))
            })
        }))
    }

    fn used_row(self, module: InstalledModule) -> View {
        let bytes = module.bytes;
        let id = stored(module.id.clone());
        let module = stored(module);
        row()
            .role(AccessibilityRole::Group)
            .label(module.with(|one| one.name.clone()))
            .min_h(rem(3.75))
            .gap(rem(1.0))
            .px(rem(1.0))
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap(rem(0.125))
                    .child(cells::name(
                        move || module.with(|one| one.name.clone()),
                        move || module.with(|one| one.arch.clone()),
                        move || module.with(|one| one.preset.into_iter().collect()),
                    ))
                    .child(cells::cut_off(move || module.with(|one| role(one)))),
            )
            .child(cells::size(move || Some(Size::Known(bytes))))
            .child(self.installed_cell(move || id.get()))
    }
}

/// What it is for, in the UI language.
fn role(module: &InstalledModule) -> String {
    module.role.map(role_label).unwrap_or_default()
}

/// Every word of `query` is in its name, its id, what it is built like or what it is for.
fn found(module: &InstalledModule, role: &str, query: &str) -> bool {
    let text = [&module.name, &module.id, &module.arch, role].join("\n");
    let text = text.to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_looks_at_the_name_and_at_what_it_is_for() {
        let module = InstalledModule {
            id: "beat_this".into(),
            name: "Beat This".into(),
            arch: "PyTorch".into(),
            role: None,
            preset: None,
            bytes: 1,
        };
        for query in ["", "beat", "THIS beat", "pytorch", "tempo", "beat tempo"] {
            assert!(found(&module, "Finds the tempo", query), "{query}");
        }
        for query in ["vocals", "beat vocals"] {
            assert!(!found(&module, "Finds the tempo", query), "{query}");
        }
    }
}
