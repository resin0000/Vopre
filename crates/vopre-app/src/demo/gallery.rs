//! `--gallery`: every control of `ui/` on one page, to look at and to copy from.

use nsh_core::prelude::*;
use vopre_protocol::Language;

use crate::i18n;
use crate::services::{files, work};
use crate::shared::{
    ModelRow, ModelState, download_progress, language_name, model_list, model_status,
};
use crate::t;
use crate::ui::*;

fn section(title: &'static str, content: View) -> View {
    card().child(card_title(title)).child(content)
}

fn line() -> View {
    row().flex_wrap().gap_3()
}

pub fn gallery() -> AnyElement {
    page(
        64.0,
        col()
            .gap_4()
            .child(buttons())
            .child(choices())
            .child(inputs())
            .child(feedback())
            .child(overlays())
            .child(lists())
            .child(icons()),
    )
    .into_element()
}

fn buttons() -> View {
    let busy = signal(false);
    let selected = signal(true);
    section(
        "Buttons",
        col()
            .child(
                line()
                    .child(button("Primary").primary())
                    .child(button("Outline").icon(Icon::FolderOpen))
                    .child(button("Ghost").ghost())
                    .child(button("Danger").danger().icon(Icon::Trash))
                    .child(button("Danger outline").danger_outline())
                    .child(button("Info").info())
                    .child(icon_button(|| Icon::RefreshCw, "Refresh")),
            )
            .child(
                line()
                    .child(button("Small").small())
                    .child(button("Extra small").xsmall().icon(Icon::Search))
                    .child(button("Disabled").disabled(true).tooltip("Why it is off"))
                    .child(
                        button("Load")
                            .primary()
                            .loading(busy)
                            .on_press(move || busy.set(true)),
                    )
                    .child(button("Stop").on_press(move || busy.set(false)))
                    .child(
                        button("Selected")
                            .ghost()
                            .selected(selected)
                            .on_press(move || selected.update(|s| *s = !*s)),
                    ),
            ),
    )
}

fn choices() -> View {
    let tier = signal(1);
    let ticked = signal(true);
    let on = signal(true);
    let volume = signal(40.0);
    section(
        "Choices",
        col()
            .gap_3()
            .child(segments(
                "Tier",
                tier,
                [
                    Choice::new(0, || t!("job.tier.fast")).tooltip(|| t!("job.tier.fast_hint")),
                    Choice::new(1, || t!("job.tier.balanced")),
                    Choice::new(2, || t!("job.tier.quality")).disabled(move || !on.get()),
                ],
                false,
                move |picked| tier.set(picked),
            ))
            .child(
                line()
                    .child(checkbox(ticked, "Checkbox", false, move |v| ticked.set(v)))
                    .child(checkbox(ticked, "Off", true, |_| {}))
                    .child(switch(on, "Switch", false, move |v| on.set(v)))
                    .child(view_of_width(10.0).child(select(
                        || t!("app.language"),
                        || Some(i18n::language()),
                        || {
                            Language::ALL
                                .into_iter()
                                .map(|one| (one, language_name(one).to_owned()))
                                .collect()
                        },
                        false,
                        i18n::apply,
                    ))),
            )
            .child(
                row()
                    .child(slider(
                        "Volume",
                        volume,
                        (0.0, 100.0, 5.0),
                        move || !on.get(),
                        move |v| volume.set(v),
                    ))
                    .child(muted(move || format!("{:.0}%", volume.get())).w(rem(3.0))),
            )
            .child(radio_group(
                "Radio",
                tier,
                [
                    Choice::new(0, "One"),
                    Choice::new(1, "Two, with a longer text beside it"),
                    Choice::new(2, "Three"),
                ],
                false,
                move |picked| tier.set(picked),
            )),
    )
}

fn inputs() -> View {
    let name = signal(String::new());
    let lyrics = signal("一行目\n二行目".to_owned());
    let bpm = signal(Some(120.0));
    section(
        "Inputs",
        col()
            .gap_3()
            .child(
                text_input("Name", name, move |text| name.set(text.to_owned()))
                    .placeholder("https://www.youtube.com/watch?v=…"),
            )
            .child(search_input(
                || t!("models.search"),
                name,
                move |text| name.set(text.to_owned()),
            ))
            .child(text_area("Lyrics", 4.0, lyrics, move |text| {
                lyrics.set(text.to_owned());
            }))
            .child(
                line()
                    .child(number_input(
                        "BPM",
                        bpm,
                        (0.0, 400.0, 1.0),
                        false,
                        move |v| bpm.set(v),
                    ))
                    .child(muted(move || format!("{:?}", bpm.get())))
                    .child(code(move || name.get())),
            ),
    )
}

fn feedback() -> View {
    let done = signal(40_u64);
    section(
        "Feedback",
        col()
            .gap_3()
            .child(alert(Tone::Info, "Something to know."))
            .child(alert(Tone::Success, "It worked."))
            .child(
                alert(Tone::Warning, || t!("app.engine_stopped"))
                    .child(button(|| t!("app.restart_engine")).primary().small()),
            )
            .child(alert(Tone::Danger, "It didn't work."))
            .child(
                line()
                    .child(tag(Tone::Neutral, "Tag"))
                    .child(tag(Tone::Info, "Info"))
                    .child(tag(Tone::Success, "Success"))
                    .child(tag(Tone::Warning, "Warning"))
                    .child(tag(Tone::Danger, "Danger"))
                    .child(kbd("mod+enter"))
                    .child(kbd("space"))
                    .child(spinner(1.0))
                    .child(skeleton(8.0)),
            )
            .child(progress_bar("Unknown", None::<f32>))
            .child(download_progress("Demo model", move || {
                (done.get() * 1_000_000, 100_000_000)
            }))
            .child(row().child(button("More").small().on_press(move || {
                done.update(|n| *n = (*n + 10) % 110);
            }))),
    )
}

fn overlays() -> View {
    let scope = Owner::current();
    let open = signal(false);
    section(
        "Dialogs, messages, hints",
        line()
            .child(button("Dialog").on_press(move || open.set(true)))
            .child(button("Confirm").on_press(move || {
                confirm(
                    scope,
                    Confirm {
                        title: "Delete this?".into(),
                        body: "It can't be undone.".into(),
                        action: "Delete".into(),
                        keep: None,
                        danger: true,
                    },
                    || toast(ToastKind::Success, "Confirmed"),
                );
            }))
            .child(button("Info toast").on_press(|| toast(ToastKind::Info, "For your information")))
            .child(button("Error toast").on_press(|| {
                toast(
                    ToastKind::Error,
                    "Something went wrong, and this is a longer text about it.",
                );
            }))
            .child(button("Pick a file").on_press(move || {
                work::spawn_in(scope, async {
                    if let Some(path) = files::pick_audio("Pick a song".into()).await {
                        toast(ToastKind::Info, path.display().to_string());
                    }
                });
            }))
            .child(with_hint(label("With a hint"), "The hint."))
            .child(
                view()
                    .tooltip(tooltip("A tooltip. Long texts wrap: this one says why a button is off and what to do about it.").default_open(true))
                    .child(label("Tooltip open at first")),
            )
            .child(dialog(
                open,
                "A dialog",
                40.0,
                move || open.set(false),
                move || {
                    col()
                        .child(body_text("Its content, made anew at each opening."))
                        .child(
                            button("Toast over the dialog")
                                .on_press(|| toast(ToastKind::Info, "Over the dialog?")),
                        )
                        .child(
                            dialog_actions()
                                .child(button("Done").primary().on_press(move || open.set(false))),
                        )
                },
            )),
    )
}

fn lists() -> View {
    let open = signal(true);
    section(
        "Lists",
        col()
            .child(model_list(|| {
                vec![
                    ModelRow {
                        name: "Demo vocals fast".into(),
                        role: Some("Step 1".into()),
                        state: ModelState::Installed,
                    },
                    ModelRow {
                        name: "Demo karaoke fast".into(),
                        role: None,
                        state: ModelState::Download { bytes: 120_000_000 },
                    },
                ]
            }))
            .child(
                row()
                    .child(label("A virtual list of 10 000").flex_1())
                    .child(disclosure_button(open, "Show the list")),
            )
            .child(collapsible(open, || {
                view()
                    .h(rem(10.0))
                    .child(virtual_list(10_000_usize, 2.0, |at| {
                        row()
                            .h_full()
                            .child(label(move || format!("Row {}", at.index() + 1)).flex_1())
                            .child(model_status(move || {
                                if at.index() % 3 == 0 {
                                    ModelState::Installed
                                } else {
                                    ModelState::Download { bytes: 0 }
                                }
                            }))
                    }))
            })),
    )
}

fn icons() -> View {
    section(
        "Icons",
        line().children(Icon::ALL.iter().map(|one| {
            view()
                .tooltip(tooltip(format!("{one:?}")))
                .child(icon(*one, 1.25))
        })),
    )
}
