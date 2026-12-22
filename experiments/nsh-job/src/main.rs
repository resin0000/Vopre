//! Vopre's job screen on nsh, in Rust only: does it look and behave right with Acrylic on
//! Windows and Liquid Glass on macOS? The job is simulated; nothing is downloaded or written.
//!
//! `VOPRE_BACKDROP` = popover (Acrylic, default) | window (Mica) | sidebar (Mica Alt) | none
//! `VOPRE_GLASS` = regular (default) | clear | off, on macOS 26+; `VOPRE_BACKDROP` counts when off
//! `VOPRE_WASH` = 0 to 100: how much of the sidebar's color covers the glass
//! `VOPRE_GLASS_TEST` = 1: a piece of glass over stripes, to see what it does to them
//! `VOPRE_LANG` = zh-TW (default) | zh-CN | en | ja | ko; `VOPRE_THEME` = light | dark

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod job;
#[path = "../../../crates/vopre-app/src/job_steps.rs"]
#[allow(dead_code)]
mod job_steps;
mod stage_text;
mod ui;
#[path = "../../../crates/vopre-app/src/units.rs"]
#[allow(dead_code)]
mod units;

use nsh_base::{input, number_input, progress, theme};
use nsh_core::desktop::{Backdrop, TitleBarOptions, TitleBarStyle, WindowAttributes};
use nsh_core::element::desktop::{title_bar, window as app_window};
use nsh_core::file_dialog::FileFilter;
use nsh_core::geometry::size;
use nsh_core::platform::{Appearance, Locale};
use nsh_core::prelude::*;
use nsh_core::{Color, GlassEffect};
use vopre_protocol::{LyricLanguage, QuantizeGrid, QuantizeMode, Stage};

use job::{Job, Run, SourceKind, Tier};
use job_steps::StepState;
use ui::{Kind, card, check, icon, label, muted, pick, push, range, row, segments, toggle};

#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

const LANGUAGES: [(&str, &str); 5] = [
    ("zh-TW", "繁體中文"),
    ("zh-CN", "简体中文"),
    ("en", "English"),
    ("ja", "日本語"),
    ("ko", "한국어"),
];

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

fn backdrop() -> Backdrop {
    match setting("VOPRE_BACKDROP").as_str() {
        "none" => Backdrop::None,
        "window" => Backdrop::Window,
        "sidebar" => Backdrop::Sidebar,
        _ => Backdrop::Popover,
    }
}

/// The Liquid Glass under the whole window. It needs a transparent window without a backdrop: over
/// a backdrop it only samples that already blurred material and looks like plain blur.
fn glass() -> GlassEffect {
    if !cfg!(target_os = "macos") {
        return GlassEffect::None;
    }
    match setting("VOPRE_GLASS").as_str() {
        "off" => GlassEffect::None,
        "clear" => GlassEffect::Clear,
        _ => GlassEffect::Regular,
    }
}

/// How much of the title bar's and sidebar's color covers the glass or material behind them.
fn wash(material: f32) -> f32 {
    if glass() == GlassEffect::None {
        return cover(material);
    }
    setting("VOPRE_WASH")
        .parse::<f32>()
        .map_or(0.25, |percent| (percent / 100.0).clamp(0.0, 1.0))
}

/// How much of a surface's own color covers the material behind it. With glass, the surfaces that
/// use this stay solid, so results are easy to read.
fn cover(alpha: f32) -> f32 {
    if glass() != GlassEffect::None || backdrop() == Backdrop::None {
        1.0
    } else {
        alpha
    }
}

fn field(s: Input) -> Input {
    s.text_sm()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().input)
        .bg(move || theme().card.opacity(0.6))
}

fn source_card(job: Job) -> View {
    let busy = move || job.busy();
    card()
        .child(label(move || t!("job.source.title")).font_weight(FontWeight::SEMIBOLD))
        .child(segments(
            job.source,
            vec![
                (SourceKind::File, "job.source.file"),
                (SourceKind::Url, "job.source.url"),
                (SourceKind::Song, "job.source.song"),
            ],
            busy,
        ))
        .child(when(
            move || job.source.get() == SourceKind::Url,
            move || {
                field(input())
                    .h_8()
                    .px_2()
                    .disabled(busy)
                    .opacity(move || if busy() { 0.5_f32 } else { 1.0 })
                    .value(move || job.url.get())
                    .on_change(move |t: &str| job.url.set(t.to_owned()))
                    .placeholder("https://www.youtube.com/watch?v=…")
                    .label(move || t!("job.source.url"))
            },
        ))
        .child(when(
            move || job.source.get() == SourceKind::File,
            move || {
                row()
                    .child(
                        label(move || {
                            job.file.with(|f| {
                                f.as_ref()
                                    .and_then(|p| p.file_name())
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| t!("job.source.no_file"))
                            })
                        })
                        .flex_1()
                        .number_of_lines(1u32),
                    )
                    .child(push(
                        Kind::Outline,
                        Some(include_str!("../icons/folder-open.svg")),
                        || t!("job.source.choose"),
                        busy,
                        move || {
                            spawn(async move {
                                let audio = FileFilter::new("Audio", ["wav", "flac", "mp3"]);
                                match file_dialog().filter(audio).open_file().await {
                                    Ok(Some(path)) => job.file.set(Some(path)),
                                    Ok(None) => {}
                                    Err(err) => log::warn!("file dialog: {err}"),
                                }
                            });
                        },
                    ))
            },
        ))
}

fn midi_card(job: Job) -> View {
    let busy = move || job.busy();
    let off = move || job.busy() || !job.midi.get();
    let no_grid = move || off() || job.quantize.get() <= 0.0;
    card()
        .child(
            row()
                .justify_between()
                .child(check(job.midi, "job.midi.master", busy))
                .child(
                    view()
                        .on_press(move || job.drawer.update(|o| *o = !*o))
                        .label(move || t!("job.midi.drawer_tooltip"))
                        .p_1()
                        .child(
                            when(
                                move || job.drawer.get(),
                                || icon(include_str!("../icons/chevron-up.svg"), 14.0),
                            )
                            .otherwise(|| icon(include_str!("../icons/chevron-down.svg"), 14.0)),
                        ),
                ),
        )
        .child(
            view()
                .ml_2()
                .pl_3()
                .gap_2()
                .border_l_1()
                .border_color(move || theme().border)
                .child(check(job.main_midi, "job.midi.main_sub", off))
                .child(check(job.backing_midi, "job.midi.backing_sub", off)),
        )
        .child(when(
            move || job.drawer.get(),
            move || {
                view()
                    .gap_3()
                    .pt_3()
                    .border_t_1()
                    .border_color(move || theme().border)
                    .child(toggle(job.auto_harmony, "job.harmony.auto", off))
                    .child(
                        row()
                            .child(label(move || t!("job.harmony.voices")).w(px(104.0)))
                            .child(range(
                                job.voices,
                                (1.0, 4.0, 1.0),
                                "job.harmony.voices",
                                move || off() || job.auto_harmony.get(),
                            ))
                            .child(
                                muted(move || {
                                    if job.auto_harmony.get() {
                                        t!("job.harmony.auto_value")
                                    } else {
                                        format!("{:.0}", job.voices.get())
                                    }
                                })
                                .w(px(40.0)),
                            ),
                    )
                    .child(
                        row()
                            .child(label(move || t!("job.quantize.label")).w(px(104.0)))
                            .child(range(
                                job.quantize,
                                (0.0, 1.0, 0.1),
                                "job.quantize.label",
                                off,
                            ))
                            .child(
                                muted(move || {
                                    if job.quantize.get() <= 0.0 {
                                        t!("job.quantize.off")
                                    } else {
                                        format!("{:.1}", job.quantize.get())
                                    }
                                })
                                .w(px(40.0)),
                            ),
                    )
                    .child(
                        row()
                            .child(label(move || t!("job.quantize.mode")).w(px(104.0)))
                            .child(
                                segments(
                                    job.quantize_mode,
                                    vec![
                                        (QuantizeMode::Smart, "job.quantize.smart"),
                                        (QuantizeMode::Soft, "job.quantize.soft"),
                                    ],
                                    no_grid,
                                )
                                .flex_1(),
                            ),
                    )
                    .child(
                        row()
                            .child(label(move || t!("job.quantize.grid")).w(px(104.0)))
                            .child(
                                segments(
                                    job.grid,
                                    QuantizeGrid::ALL
                                        .into_iter()
                                        .map(|g| {
                                            let name = match g.per_beat() * 4 {
                                                8 => "=1/8",
                                                16 => "=1/16",
                                                32 => "=1/32",
                                                64 => "=1/64",
                                                _ => "=1/?",
                                            };
                                            (g, name)
                                        })
                                        .collect(),
                                    no_grid,
                                )
                                .flex_1(),
                            ),
                    )
            },
        ))
}

fn lyric_card(job: Job) -> View {
    let off = move || job.busy() || !job.lyrics.get();
    card()
        .child(check(job.lyrics, "job.lyric.enable", move || job.busy()))
        .child(when(
            move || job.lyrics.get(),
            move || {
                view()
                    .gap_3()
                    .child(segments(
                        job.lyric_language,
                        vec![
                            (LyricLanguage::Ja, "job.lyric.ja"),
                            (LyricLanguage::Zh, "job.lyric.zh"),
                        ],
                        off,
                    ))
                    .child(
                        field(input())
                            .multiline(true)
                            .h(px(96.0))
                            .p_2()
                            .value(move || job.lyric_text.get())
                            .on_change(move |t: &str| job.lyric_text.set(t.to_owned()))
                            .label(move || t!("job.lyric.title")),
                    )
            },
        ))
}

fn sidebar(job: Job) -> View {
    let busy = move || job.busy();
    view()
        .w(px(432.0))
        // No glass here: the window's glass (macOS) or material (Windows) shows through.
        .bg(move || theme().sidebar.opacity(wash(0.55)))
        .border_r_1()
        .border_color(move || theme().sidebar_border.opacity(0.7))
        .child(
            scroll().flex_1().min_h_0().child(
                view()
                    .p_4()
                    .gap_3()
                    .child(source_card(job))
                    .child(
                        card()
                            .child(
                                label(move || t!("job.sep.title"))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(segments(
                                job.tier,
                                vec![
                                    (Tier::Fast, "job.tier.fast"),
                                    (Tier::Balanced, "job.tier.balanced"),
                                    (Tier::Quality, "job.tier.quality"),
                                ],
                                busy,
                            )),
                    )
                    .child(
                        card()
                            .flex_row()
                            .items_center()
                            .child(label(move || t!("job.bpm.label")))
                            .child(
                                number_input()
                                    .value(move || job.bpm.get())
                                    .min(0.0)
                                    .max(400.0)
                                    .disabled(busy)
                                    .accessibility_label(move || {
                                        Some(SharedString::from(t!("job.bpm.label")))
                                    })
                                    .on_change(move |v: &Option<f64>| job.bpm.set(*v))
                                    .opacity(move || if busy() { 0.5_f32 } else { 1.0 })
                                    .h_7()
                                    .w(px(128.0))
                                    .flex_row()
                                    .rounded(move || theme().radius)
                                    .border_1()
                                    .border_color(move || theme().input)
                                    .input_style(|s| s.flex_1().text_center().text_sm())
                                    .decrement_button_style(|s| {
                                        s.w_7().items_center().justify_center()
                                    })
                                    .increment_button_style(|s| {
                                        s.w_7().items_center().justify_center()
                                    })
                                    .decrement_button(text("−"))
                                    .increment_button(text("+")),
                            )
                            .child(muted(move || t!("job.bpm.hint")).flex_1()),
                    )
                    .child(midi_card(job))
                    .child(lyric_card(job)),
            ),
        )
        .child(
            view()
                .p_4()
                .gap_2()
                .border_t_1()
                .border_color(move || theme().sidebar_border.opacity(0.7))
                .child(
                    push(
                        Kind::Primary,
                        Some(include_str!("../icons/play.svg")),
                        || t!("job.start"),
                        move || !job.can_start(),
                        move || job.start(),
                    )
                    .h_10(),
                )
                .child(
                    row()
                        .justify_center()
                        .child(muted(key_label("mod+enter")))
                        .child(muted(move || t!("job.start_shortcut"))),
                ),
        )
}

fn step_row(item: ReadSignal<(Stage, StepState)>, index: ReadSignal<usize>) -> View {
    let state = move || item.get().1;
    let running = move || matches!(state(), StepState::Running { .. });
    let fraction = move || match state() {
        StepState::Running { fraction, .. } => fraction.unwrap_or(0.0) as f32 * 100.0,
        _ => 0.0,
    };
    row()
        .items_start()
        .gap_3()
        .child(
            when(
                move || matches!(state(), StepState::Done { .. }),
                || icon(include_str!("../icons/circle-check.svg"), 24.0).text_color(ui::success),
            )
            .otherwise(move || {
                view()
                    .size(px(24.0))
                    .rounded_full()
                    .items_center()
                    .justify_center()
                    .bg(move || {
                        if running() {
                            theme().primary
                        } else {
                            theme().secondary
                        }
                    })
                    .child(
                        text(move || (index.get() + 1).to_string())
                            .text_xs()
                            .text_color(move || {
                                if running() {
                                    theme().primary_foreground
                                } else {
                                    theme().secondary_foreground
                                }
                            }),
                    )
            }),
        )
        .child(
            view()
                .flex_1()
                .gap_2()
                .pb_3()
                .child(
                    row()
                        .h_6()
                        .justify_between()
                        .child(label(move || stage_text::label(item.get().0)).text_color(
                            move || {
                                if matches!(state(), StepState::Pending | StepState::Skipped) {
                                    theme().muted_foreground
                                } else {
                                    theme().foreground
                                }
                            },
                        ))
                        .child(
                            muted(move || match state() {
                                StepState::Done { took } => units::elapsed(took),
                                StepState::Skipped => t!("job.step_skipped"),
                                StepState::Running { .. } => format!("{:.0}%", fraction()),
                                StepState::Pending => String::new(),
                            })
                            .tabular_nums(),
                        ),
                )
                .child(when(running, move || {
                    progress()
                        .value(fraction)
                        .accessibility_label(move || {
                            Some(SharedString::from(stage_text::label(item.get().0)))
                        })
                        .track_style(|s| {
                            s.h(px(6.0))
                                .rounded_full()
                                .overflow_hidden()
                                .bg(move || theme().secondary)
                        })
                        .indicator_style(|s| s.h_full().rounded_full().bg(move || theme().primary))
                })),
        )
}

fn heading(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_xl().font_weight(FontWeight::SEMIBOLD)
}

fn message(glyph: &'static str, title: &'static str, body: impl Fn() -> String + 'static) -> View {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_3()
        .child(icon(glyph, 40.0).text_color(move || theme().muted_foreground))
        .child(heading(move || t!(title)))
        .child(label(body).text_color(move || theme().muted_foreground))
}

fn running(job: Job) -> View {
    let steps = move || {
        job.run.with(|r| match r {
            Run::Running { steps, .. } => steps.clone(),
            _ => Vec::new(),
        })
    };
    let cancelling = move || {
        job.run.with(|r| {
            matches!(
                r,
                Run::Running {
                    cancelling: true,
                    ..
                }
            )
        })
    };
    view()
        .gap_5()
        .child(
            row()
                .justify_between()
                .child(heading(move || t!("job.running_title")))
                .child(
                    heading(move || {
                        job.run.with(|r| match r {
                            Run::Running { fraction, .. } => format!("{:.0}%", fraction * 100.0),
                            _ => String::new(),
                        })
                    })
                    .tabular_nums(),
                ),
        )
        .child(muted(move || {
            job.run.with(|r| match r {
                Run::Running { started, .. } => {
                    t!("job.elapsed", time = units::elapsed(started.elapsed()))
                }
                _ => String::new(),
            })
        }))
        .child(view().child(each(steps, |(stage, _)| *stage as u32, step_row)))
        .child(row().child(push(
            Kind::Outline,
            None,
            move || {
                if cancelling() {
                    t!("common.cancelling")
                } else {
                    t!("common.cancel")
                }
            },
            cancelling,
            move || job.cancel(),
        )))
}

fn status(job: Job) -> impl IntoElement {
    // Which screen shows; its own values are bound inside, so progress doesn't rebuild it.
    let screen = computed(move || {
        job.run.with(|r| match r {
            Run::Idle => 0,
            Run::Running { .. } => 1,
            Run::Done { .. } => 2,
            Run::Cancelled { .. } => 3,
        })
    });
    dynamic(move || match screen.get() {
        1 => running(job),
        2 => message(
            include_str!("../icons/circle-check.svg"),
            "job.done.title",
            move || {
                job.run.with(|r| match r {
                    Run::Done { took } => t!("job.done.took", time = units::elapsed(*took)),
                    _ => String::new(),
                })
            },
        ),
        3 => message(
            include_str!("../icons/circle-x.svg"),
            "job.cancelled.title",
            move || {
                job.run.with(|r| match r {
                    Run::Cancelled { after: Some(s) } => {
                        t!("job.cancelled.after", step = stage_text::label(*s))
                    }
                    _ => t!("job.cancelled.before"),
                })
            },
        ),
        _ => message(include_str!("../icons/inbox.svg"), "job.idle.title", || {
            t!("job.idle.body")
        }),
    })
}

fn bar(language: Signal<Option<SharedString>>, dark: Signal<bool>) -> View {
    row()
        .h(px(40.0))
        .window_drag(true)
        .pl(move || title_bar().left + px(14.0))
        .pr(move || title_bar().right + px(8.0))
        .child(
            text("Vopre")
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .flex_1(),
        )
        .child(
            row()
                .window_drag(false)
                .child(pick(language, LANGUAGES.to_vec(), "Language", |tag| {
                    set_locale(Locale::parse(tag));
                }))
                .child(
                    view()
                        .on_press(move || {
                            dark.update(|d| *d = !*d);
                            set_color_scheme(if dark.get() {
                                Appearance::Dark
                            } else {
                                Appearance::Light
                            });
                        })
                        .label("Light or dark")
                        .size(px(28.0))
                        .items_center()
                        .justify_center()
                        .child(
                            when(dark, || icon(include_str!("../icons/sun.svg"), 16.0))
                                .otherwise(|| icon(include_str!("../icons/moon.svg"), 16.0)),
                        ),
                ),
        )
}

/// Glass over sharp stripes. Liquid Glass bends them near its edge and has a bright rim;
/// plain blur does neither.
fn glass_test() -> View {
    let stripes = (0..24).map(|i| {
        view().flex_1().bg(match i % 3 {
            0 => Color::rgba(255, 90, 80, 255),
            1 => Color::rgba(250, 250, 250, 255),
            _ => Color::rgba(40, 110, 240, 255),
        })
    });
    view()
        .h(px(180.0))
        .child(view().absolute().inset_0().flex_row().children(stripes))
        .child(
            view()
                .absolute()
                .top(px(40.0))
                .left(px(60.0))
                .w(px(300.0))
                .h(px(100.0))
                .rounded(px(50.0))
                .glass_effect(glass()),
        )
}

#[native_module("vopre/experiment")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[component]
pub fn App() -> impl IntoElement {
    let job = Job::new();
    let tag = LANGUAGES
        .iter()
        .map(|(tag, _)| *tag)
        .find(|tag| *tag == setting("VOPRE_LANG"))
        .unwrap_or("zh-TW");
    let language = signal(Some(SharedString::from(tag)));
    set_locale(Locale::parse(tag));
    let dark = signal(setting("VOPRE_THEME") != "light");
    set_color_scheme(if dark.get() {
        Appearance::Dark
    } else {
        Appearance::Light
    });
    on_key("mod+enter", move |_| job.start());
    on_key("escape", move |_| job.cancel());

    let mut title = TitleBarOptions::default();
    title.style = TitleBarStyle::Hidden;
    title.height = Some(px(40.0));
    let mut attributes = WindowAttributes::default();
    attributes.title_bar = Some(title);
    if glass() == GlassEffect::None {
        attributes.backdrop = Some(backdrop());
    } else {
        attributes.transparent = Some(true);
    }
    attributes.min_size = Some(Some(size(px(920.0), px(640.0))));

    app_window()
        .id("main")
        .title("Vopre (nsh experiment)".to_owned())
        .default_size(size(px(1180.0), px(860.0)))
        .attributes(attributes)
        .content(move || {
            view()
                .flex_1()
                .glass_effect(glass())
                .text_color(move || theme().foreground)
                .child(bar(language, dark).bg(move || theme().sidebar.opacity(wash(0.35))))
                .child(
                    view()
                        .flex_1()
                        .min_h_0()
                        .flex_row()
                        .child(sidebar(job))
                        .child(
                            // The work area stays close to opaque, so results are easy to read.
                            view()
                                .flex_1()
                                .bg(move || theme().background.opacity(cover(0.88)))
                                .child(
                                    scroll()
                                        .flex_1()
                                        .child(view().flex_1().p_6().child(status(job))),
                                )
                                .when(setting("VOPRE_GLASS_TEST") == "1", |work| {
                                    work.child(glass_test())
                                }),
                        ),
                )
        })
}

fn main() -> impl std::process::Termination {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    platform::set_ui_sets(vec![nsh_base::registry(), registry()]);
    let theme = nsh_base::Theme::from_json(include_str!("../theme.json")).expect("theme.json");
    let id = "dev.vopre.nsh-experiment";
    let mut options = platform::AppOptions {
        title: "Vopre (nsh experiment)".into(),
        ..Default::default()
    };
    #[cfg(target_os = "windows")]
    {
        options.app_id = id.into();
    }
    // Nothing is stored, but if nsh ever writes, it goes next to the program and not in the
    // user's profile.
    options.data_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("vopre-experiment-data")));
    platform::run_app(
        platform::AppSource::Rust(
            platform::Root::of::<App>()
                .tokens(theme.into_tokens())
                .translations_json(include_str!(concat!(env!("OUT_DIR"), "/translations.json")))
                .app_id(id),
        ),
        options,
    )
}
