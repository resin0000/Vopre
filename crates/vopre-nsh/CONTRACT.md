# vopre-nsh: contract for the screen ports

Temporary: delete this file when the migration from `vopre-app` (gpui-kit) to nsh is done.

Goal of each port: the same behaviour, texts and settings as the `vopre-app` screen, on `ui/`. The
look is the one of the foundation; it is discussed after the migration, so don't design new things.

## Who owns what

| Agent | Owns (edit freely, add files) | Port from `crates/vopre-app/src/` |
|---|---|---|
| Start | `src/first_run/`, `src/setup/` | `first_run.rs`, `setup.rs` |
| Job | `src/job/` | `job/{mod,actions,compute_card,delete_song,midi_panel,mmo_panel,models_panel,sep_panel,sidebar,source_panel,status}.rs` |
| Player | `src/player/` | `player/{mod,envelope,output,track,view,waveform}.rs` |
| Models | `src/models/` (with `picker.rs`) | `models/{mod,actions,view}.rs`, `model_picker.rs` |
| Settings | `src/settings_view/` | `settings_view.rs` |

Nobody edits `main.rs`, `shell/`, `ui/`, `services/`, `shared/`, `window.rs`, `i18n.rs`,
`activity.rs`, `demo/`, `Cargo.toml`, `Cargo.lock`, `theme.json`, another screen, `vopre-app`, its
`locales/`, or `vopre-core`. If something there is missing or wrong, build it privately in your
directory and report it.

Already ported to `shared/`: `model_list.rs`, `model_notes.rs`, `download_progress.rs`,
`stage_text.rs`, and the names of languages, roles, steps, presets and tiers.

Remove `#![allow(dead_code, ..)]` from your `mod.rs` when you are done.

## Contracts

The types and doc comments in each `mod.rs` are the contract: props, events, methods. Their
signatures stay as they are; fill in the bodies. All screens have the same form:

- `Screen::new(props, on_event)` runs once, under an owner made for the screen. The screen is a
  `Copy` struct of signals; keep `scope: Owner::current()` in it.
- `view(self)` is called each time the screen is shown. Tabs drop the view and call it again later,
  so state belongs in `new`, not in `view`.
- Requests to the shell are events. Don't write settings: send the event. The shell saves
  `settings.toml`, 400 ms after the last change.
- When the shell replaces the screen it disposes the scope: signals, tasks and timers end, and
  `cleanup` runs. Cancel `CancelToken`s there. Events of a replaced screen are dropped.

| Screen | Lives | Shell calls | Events |
|---|---|---|---|
| `FirstRun` | until a folder is chosen | `view` | `Language`, `Chosen` |
| `Setup` | until the engine is ready | `view` | `TierChosen`, `Ready` (last), `ChangeFolder` |
| `Job` | as long as the engine | `focus is_busy mode set_mode set_sound set_gpu_limit set_default_output_dir load_songs on_progress on_engine_exited view` | `OptionsChanged`, `ComputeChanged`, `SongDeleted` |
| `Models` | from first opening, as long as the engine | `show hide view` | `Back` |
| `SettingsScreen` | as long as the engine | `scan_cache_size view` | see `SettingsEvent` |

Between screens:

- **Job → Player**: `scope.run(|| Player::open(&tracks, volume, on_volume))`, then `view`, `toggle`,
  `step_track`, `skip`, `close`. The job screen binds the keys, the player doesn't. `close` frees
  the player's signals: take its view away first (set the signal holding it to `None`), then close.
- **Job → ModelPicker**: made inside the content of a `ui::dialog` that the job screen owns; the
  example is in `models/picker.rs`. It reports `Chosen` or `Cancelled` and the job closes the dialog.
- **`Activity`** (`Copy`): the job screen sets `job_busy`, the library sets `library_busy`. Whoever
  installs or deletes a model calls `models_changed()`; the others follow `models_revision()`.
- **Engine**: an `Arc<Engine>` in the props. Await its requests in a `work::spawn_in` task; run what
  blocks (downloads, disk scans) in `work::run`. Only the shell reads engine events and kills the
  engine. Exception: `Setup` kills one that it started but
  hasn't handed over.

Use the models of `vopre-core` (`JobModel`, `SetupModel`, ...) for the logic, in a `Stored` or a
`Signal`; don't write it again.

## Signals

A component body and `view()` run once. Only closures, signals and memos given to a setter update.

```rust
label(move || t!("models.title"))                       // follows the language
label(t!("models.title"))                               // WRONG: stays in the first language
let ready = computed(move || !url.with(String::is_empty) && !busy.get());
button(|| t!("job.start")).primary().disabled(move || !ready.get()).on_press(move || self.start())
when(open, move || details()).otherwise(|| hint())   // structure
each(move || songs.get(), |song| song.id.clone(), |song, _at| row_of(song))
```

- `signal(v)` needs `PartialEq`; for other types `signal_with(v, SignalEquals::Never)`.
- `.update(..)` needs `T: Clone`. Data that nothing shows: `stored(v)`.
- `.get()`/`.with()` track. Use `get_untracked`/`with_untracked` in handlers and in `new`.
- `text(..)` and the `ui` texts take a `&str`, a `String` or a closure, not a `Signal<String>`:
  write `move || s.get()`.
- Write signals in handlers, tasks and effects, not while building a view (nsh logs a warning).
- Not `Copy` (an `Arc`, a `PathBuf`)? Put it in a `stored(..)` so the screen stays `Copy`.

## Work, timers, files, sound

```rust
use crate::services::{files, open, sound, work};

let sidecar = self.engine.with(|engine| engine.sidecar.clone());
work::spawn_in(self.scope, async move {                       // ask the engine
    let result = match sidecar.request::<SongsList>(&Empty {}) {
        Ok(pending) => pending.wait_async().await,
        Err(err) => Err(err),
    };
    self.show_songs(result);
});
work::run(self.scope, move || scan(&folder), move |size| self.size.set(size)); // blocking work
work::run_with_progress(self.scope, move |report| download(report), on_batch, on_done);
work::after(self.scope, Duration::from_secs(2), move || self.copied.set(false));
let search = work::Debounce::new(Duration::from_millis(150)); // in `new`; then search.run(..)
work::spawn_in(self.scope, async move {
    if let Some(path) = files::pick_audio(t!("job.source.choose_prompt")).await { self.set_file(path) }
});
open::path(&folder); open::url(&link); sound::play(sound::Cue::Done);
```

**Always pass the screen's scope.** nsh's own `spawn`, `set_timeout` and `set_interval` belong to
the current owner, and in a button's handler that is the button: the task ends when the tab
changes. Cancelling a task stops its callbacks, not blocking work, which needs a `CancelToken`.

## Controls (`crate::ui`)

See them all with `--gallery`; `src/demo/gallery.rs` is the example code.

- **Layout**: `page(max_width, content)`, `card`, `row`, `col`, `field_box`, `divider`,
  `view_of_width`, `rem(n)`. Text: `heading`, `card_title`, `label`, `body_text`, `secondary`,
  `muted`, `code`, `full_text_on_hover(text, look)`.
- **Buttons**: `button(text)`, `icon_button(icon, name)`; then `.primary() .ghost() .danger()
  .danger_outline() .info()`, `.small() .xsmall() .grow()`, `.icon(..) .disabled(..) .loading(..)
  .selected(..) .tooltip(..) .on_press(..)`. A loading button can't be pressed.
- **Choices**: `segments`, `radio_group` (both with `Choice::new(value, text)`), `select`,
  `checkbox`, `switch`, `slider(..)`, plus `.on_change_end(..)` for what is applied after a drag.
- **Input**: `text_input`, `text_area`, `search_input`, `number_input` (`None` = empty).
- **Feedback**: `alert(Tone, text)` (add a button with `.child`), `progress_bar(name, fraction)`
  (0 to 1, `None` = unknown), `spinner`, `tag`, `kbd`, `skeleton`, `info_hint`, `with_hint`.
- **Lists**: `disclosure_button` with `collapsible`; `virtual_list(count, row_height, row)`. A row
  is built once per cell and reused: read `at.index()` inside the closures.
- **Icons**: `icon(Icon::X, rems)`, Lucide only. Need another? Report it.

Every control takes a `name` or text for screen readers. Give it a translated one.

```rust
confirm(self.scope, Confirm { title, body, action, danger: true }, move || self.delete(id));
toast(ToastKind::Error, t!("job.failed.title"));
dialog(open, || t!("models.title"), 40.0, move || open.set(false), move || content())
```

The shell shows confirmations and toasts; toasts also appear above an open dialog. `dialog(..)`
goes anywhere in your view and disappears with it.

Sizes: use `ui::rem(..)` for widths, heights and icons, or they ignore the UI scale. The shortcuts
`.p_4()`, `.gap_3()` don't scale (known limit of nsh).

## Keys

The old bindings are in `vopre-app/src/main.rs` (lines 116 to 126): Enter in setup; Ctrl+Enter,
Escape, Space, Q, E, A, D, Left and Right in the job screen; Escape in the library.

Bind in `view()`, so that the key lives as long as the view: `on_key("escape", move |_| ..)`. A
plain key like `space` or `a` doesn't fire while the user types in a field; check that when you
port one. Ctrl+Q, Alt+F4 and Cmd+Q can't be bound (`on_key` panics); the shell handles quitting.

## Texts

`t!("key", name = value)` returns a `String`. The texts are `vopre-app/locales/*.yml`, the single
source; don't copy or change them. All keys should exist already. If one is missing, report it.
Outside a closure `t!` doesn't follow the language. A test checks each literal key and that a text
with `%{..}` gets arguments (not their names).

## nsh rules here

- Never use nsh's system notifications, login item, URL schemes or file types: they write to the
  registry or profile. Nothing may be written outside the data folder.
- Rust only: no TSX, no webview, no new dependency (`rodio` is there for the player).
- Code for one OS goes behind `#[cfg(target_os = "..")]`.
- nsh source and docs: `%CARGO_HOME%\git\checkouts\nsh-*\d596c3c`, docs in `website/docs`, Rust
  examples in `examples/gallery-rs`. Always build with `--locked`, or the `nightly` tag may move.
- Showing a toast logs one `a signal was written in a component body` warning from `toast/root.rs`.
  That one is nsh's own; any other is yours.

## Run and check

```powershell
cargo build -p vopre-nsh --locked
target\debug\vopre-nsh.exe --demo --data-dir <new folder>      # job, library, settings
target\debug\vopre-nsh.exe --gallery --data-dir <new folder>   # controls
target\debug\vopre-nsh.exe --data-dir <new folder>             # setup
```

`--demo` is only in debug builds. Its pretend engine has songs, 170+ models with downloads from a
local server, jobs with progress and cancel, and short WAV previews. `--demo-update` adds an update
notice. Setup and first run have no demo: a real setup downloads several GB.

**Always pass `--data-dir` with a scratch folder.** Without it the app opens the user's real data
folder. Confirming the first-run screen writes `vopre.toml` next to the exe: don't do it on the
user's checkout (a separate worktree has its own `target`, unless `CARGO_TARGET_DIR` is set).

Before handing over:

```powershell
cargo fmt --check
cargo clippy -p vopre-nsh --all-targets --locked -- -D warnings
cargo clippy -p vopre-nsh --release --locked -- -D warnings
cargo test -p vopre-nsh --locked
```

To drive the app without faking mouse or keys, use Windows UI Automation. Setting a slider's value
that way moves it only one step per call (nsh does that).

Look at your screen in light and dark, in two languages, at 920×640 and at 150% UI scale.
