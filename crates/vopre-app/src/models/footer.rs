//! Below the list: how the last download ended, and the selection or the running download.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::library::Library;
use vopre_core::model_query::{SelectionTotal, overall_fraction, selection_total};
use vopre_core::units;

use super::{Models, Notice};
use crate::shared::download_progress;
use crate::t;
use crate::ui::{
    Icon, Tone, alert, button, card_title, col, icon, label, muted, progress_bar, rem, row,
};

/// The running download as the footer shows it.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    cancelling: bool,
    processed: usize,
    total: usize,
    received: u64,
    /// `None` while a size isn't known.
    bytes: Option<u64>,
    fraction: f32,
    /// The model being downloaded.
    current: Option<String>,
    file: (u64, u64),
}

impl Shown {
    fn of(library: &Library) -> Option<Self> {
        let download = library.download.as_ref()?;
        let total = download.queue.len();
        let (tally, bytes) = (&download.tally, download.total_bytes);
        let current = download.current.as_deref();
        Some(Self {
            cancelling: download.cancel.is_cancelled(),
            processed: download.processed.min(total),
            total,
            received: tally.done().min(bytes.unwrap_or(u64::MAX)),
            bytes,
            fraction: overall_fraction(tally, bytes, download.processed, total) as f32,
            current: current.map(|id| library.display_name(id).to_owned()),
            file: tally.file(),
        })
    }

    fn amount(&self) -> String {
        match self.bytes {
            Some(bytes) => t!(
                "models.download.progress_bytes",
                done = self.processed,
                total = self.total,
                received = units::bytes(self.received),
                size = units::bytes(bytes)
            ),
            None => t!(
                "models.download.progress",
                done = self.processed,
                total = self.total
            ),
        }
    }
}

impl Models {
    pub(super) fn footer(self) -> View {
        let downloading = computed(move || self.read(|l| l.download.is_some()));
        view()
            .flex_none()
            .gap_3()
            .px(rem(1.5))
            .py(rem(1.0))
            .border_t_1()
            .border_color(|| theme().border)
            .child(dynamic(move || self.notice.get().map(notice)))
            .child(
                when(downloading, move || self.download_row())
                    .otherwise(move || self.selection_row()),
            )
    }

    fn download_row(self) -> View {
        let shown = computed(move || self.read(Shown::of));
        let with = move |f: fn(&Shown) -> f32| shown.with(|s| s.as_ref().map(f));
        let cancelling = computed(move || shown.with(|s| s.as_ref().is_some_and(|s| s.cancelling)));
        let current = computed(move || shown.with(|s| s.as_ref().and_then(|s| s.current.clone())));
        let has_current = computed(move || current.with(Option::is_some));
        row()
            .gap_4()
            .items_end()
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(
                        col()
                            .child(
                                row()
                                    .gap_3()
                                    .justify_between()
                                    .child(card_title(|| t!("models.download.title")))
                                    .child(
                                        label(move || {
                                            shown.with(|s| {
                                                s.as_ref().map(Shown::amount).unwrap_or_default()
                                            })
                                        })
                                        .tabular_nums()
                                        .text_color(|| theme().muted_foreground),
                                    ),
                            )
                            .child(progress_bar(
                                || t!("models.download.title"),
                                move || Some(with(|s| s.fraction).unwrap_or_default()),
                            )),
                    )
                    .child(when(has_current, move || {
                        download_progress(
                            move || current.get().unwrap_or_default(),
                            move || shown.with(|s| s.as_ref().map(|s| s.file).unwrap_or_default()),
                        )
                    })),
            )
            .child(
                button(move || {
                    if cancelling.get() {
                        t!("common.cancelling")
                    } else {
                        t!("common.cancel")
                    }
                })
                .disabled(cancelling)
                .on_press(move || self.cancel_download()),
            )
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

fn notice(notice: Notice) -> View {
    let tone = match notice {
        Notice::Cancelled => Tone::Info,
        _ => Tone::Danger,
    };
    alert(tone, move || match &notice {
        Notice::Cancelled => t!("models.download.cancelled"),
        Notice::DownloadFailed(detail) => {
            format!("{}\n{detail}", t!("models.download.failed_title"))
        }
        Notice::SomeFailed {
            count,
            name,
            detail,
        } => format!(
            "{}\n{detail}",
            t!("models.download.some_failed", count = count, name = name)
        ),
        Notice::DeleteFailed { name, detail } => {
            format!("{}\n{detail}", t!("models.delete.failed", name = name))
        }
    })
}
