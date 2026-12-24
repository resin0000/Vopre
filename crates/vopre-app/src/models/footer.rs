//! Below the list: what couldn't be deleted, and the selection with its Download button. The download
//! is in the bottom bar.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::model_query::{SelectionTotal, selection_total};
use vopre_core::units;

use super::{DeleteFailed, Models};
use crate::t;
use crate::ui::{Icon, Tone, alert, button, icon, label, muted, rem, row};

impl Models {
    pub(super) fn footer(self) -> View {
        view()
            .flex_none()
            .gap_3()
            .px(rem(1.5))
            .py(rem(1.0))
            .border_t_1()
            .border_color(|| theme().border)
            .child(dynamic(move || self.delete_failed.get().map(delete_failed)))
            .child(self.selection_row())
    }

    fn selection_row(self) -> View {
        let total = computed(move || self.read(|l| selection_total(&l.selected, &l.sizes)));
        let any = computed(move || total.get().count > 0);
        let blocked = computed(move || self.activity.is_job_busy());
        row()
            .gap_3()
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        label(move || selection_text(total.get())).text_color(move || {
                            if any.get() {
                                theme().foreground
                            } else {
                                theme().muted_foreground
                            }
                        }),
                    )
                    .child(when(blocked, || {
                        row()
                            .gap_1()
                            .child(icon(Icon::Info, 0.875).text_color(|| theme().muted_foreground))
                            .child(muted(|| t!("models.blocked_by_job")).flex_1().min_w_0())
                    })),
            )
            .child(when(any, move || {
                button(|| t!("models.selection.clear"))
                    .ghost()
                    .on_press(move || self.change(|l| l.selected.clear()))
            }))
            .child(
                button(|| t!("models.download.button"))
                    .primary()
                    .icon(Icon::ArrowDown)
                    .disabled(move || !(self.can_modify() && any.get()))
                    .on_press(move || self.start_download()),
            )
    }
}

fn selection_text(total: SelectionTotal) -> String {
    let SelectionTotal {
        count,
        bytes,
        unknown,
    } = total;
    if count == 0 {
        t!("models.selection.none")
    } else if unknown == 0 {
        t!(
            "models.selection.summary",
            count = count,
            size = units::bytes(bytes)
        )
    } else if unknown == count {
        t!("models.selection.summary_unknown", count = count)
    } else {
        t!(
            "models.selection.summary_partial",
            count = count,
            size = units::bytes(bytes),
            unknown = unknown
        )
    }
}

fn delete_failed(failed: DeleteFailed) -> View {
    let DeleteFailed { name, detail } = failed;
    alert(Tone::Danger, move || {
        format!("{}\n{detail}", t!("models.delete.failed", name = name))
    })
}
