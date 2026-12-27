# The nsh app

How `vopre-app` is put together, and the parts of nsh that surprise. Read it before changing a
screen. The logic is in `vopre-core`; the texts are in `vopre-app/locales`.

## Screens

All screens have the same form:

- `Screen::new(props, on_event)` runs once, under an owner made for the screen. The screen is a
  `Copy` struct of signals; keep `scope: Owner::current()` in it.
- `view(self)` is called each time the screen is shown. Going to another page drops the view, so
  state belongs in `new`, not in `view`: also how far it is scrolled (`ui::scroll_from`).
- Requests to the shell are events. Don't write settings: send the event. The shell saves
  `vopre.toml`, 400 ms after the last change.
- When the shell replaces the screen it disposes the scope: signals, tasks and timers end, and
  `cleanup` runs. Cancel `CancelToken`s there. Events of a replaced screen are dropped.

| Screen | Lives | Shell calls | Events |
|---|---|---|---|
| `FirstRun` | until a folder is chosen | `view` | `Language`, `Chosen` |
| `Setup` | until the engine is ready | `unfinished stop_installer view` | `TierChosen`, `Ready` (last), `ChangeFolder` |
| `Pages` (`shell/pages.rs`) | as long as the engine | `switch title caption action view unfinished` | those of the next ones |
| ├ `JobHandle` | as long as the engine | `start request_cancel dismiss unfinished set_sound set_default_output_dir on_progress on_engine_exited` | `OptionsChanged`, `ComputeChanged`, `Ended` |
| ├ `Songs` | as long as the engine | `list_page list_actions song_page song_actions open_name open_result start_redo redo_again show_player load_songs` | `Show`, `Redo`, `Separate`, `Deleted` |
| ├ `Models` | from first opening, as long as the engine | `show hide count_text search read cancel_download dismiss_outcome unfinished view` | `on_download_end` |
| ├ `Create` | as long as the engine | `create_form redo_form form redo_params start submit show_missing_model accept_files` | none |
| ├ `Bar` | as long as the engine | `view is_open close covers` | see `BarEvent` |
| └ `SettingsScreen` | as long as the engine | `scan_cache_size view` | see `SettingsEvent` |

Pages:

- `Page` (`shell/page.rs`) says what the content shows, which page a subpage goes back to and how
  wide it is. `Shell::go` is the only way to another one: `Pages::switch` tells the screens that one
  page was left and another is about to show. A new page needs a variant, a title, a view and, if it
  is not a subpage, a row in `shell/sidebar.rs`.
- The sidebar has icons only while the width of the window / UI scale is below 1008.
- The title of the page is in the title bar of the window (`Shell::title_line`): what can be pressed
  there needs `.window_drag(false)` around it. The banner of a stopped engine is over every page.
- First run and setup have no sidebar but a plain title bar (`Shell::plain`), and one card in the
  middle: `shared::start_page` with a `start_card`. `on_enter` presses its main button. When a step
  takes away what had the focus, the card takes it, not a text field of the next step: that submits
  again and again while Enter is held.
- `Material` (`window.rs`) says what is behind the window. Windows before 11 22H2 has nothing there,
  so `ui::content_layer`, `sidebar_layer` and `card_fill` are solid. See it on a newer Windows with
  `VOPRE_PREVIEW_BUILD=22000` (feature `demo`).
- The open song is `JobModel::open_song`, a name **and** a folder: two songs can share a name. It
  stays open when its page is left, and has nothing to do with the Create form. `Page::Song` shows it,
  or the job, deletion or cleanup that has its files (`open_use`).
- What the list of songs is searched, filtered and sorted by, and how far it is scrolled, is in `Songs`,
  so it stays when the page is left. `songs/lines.rs` makes the lines of the list: a group's title is a
  line as high as a song's, since `ui::virtual_list` has one height for all, and each song draws its
  piece of the card.
- `services/clock.rs` has the time zone: the standard library doesn't know it.
- The buttons of the title bar are outside of `Pages::root`: what hands the focus back after a question
  (`shell/keys.rs`) has to know `Songs::delete_button` too.
- `Page::Redo(mode)` makes things from the open song again: `Separate` its MIDI and lyrics, `Mmo` a
  backing track. It shows the cards of `create` (`create/redo.rs`), which take a `StartPage` to
  know whose tempo and lyrics they edit: those typed on Redo are in the model's `RedoForm`.
- The models chosen by hand ("Custom") are in one box under the level, with the preset that holds them
  as its header (`create/presets.rs`); those for MIDI are in it only while the lead vocal becomes MIDI.
  Redo has no separation: there the level and the models for MIDI are under the lead vocal, without
  presets. "Models for this job" always shows, below everything that changes it, so that it never
  moves what is being pressed.
- The form can be changed while a job runs: the job has its own copy of what it was started with.
- Every page has its own `.key(..)` in `shell/view.rs`. Without one, nsh makes the new page out of the
  views of the old one where they are alike, and it stays scrolled as far as that was.
- To focus something on a page you just went to: `scope.run(|| after_answer(move || control.focus()))`.
  Timers without a delay (`work::after`) run before its views are there.
- The player exists only while the Song page shows, so leaving it stops the player.
- What scrolls on a page ends with `pb(rem(ui::BAR_ROOM))`: the bar floats over its last rows.

The bottom bar (`bar/`):

- One bar over every page, put in by `Shell::with_sidebar`: Start, a job or a download at work, how it
  ended. **What it shows is decided in `vopre_core::bar::bar_state`**, not here. `Pages` gathers what
  that needs (`bar_of`) and `Shell::on_bar_event` does what a button asks for. No page shows a run or
  has a Start button of its own.
- The view is made from `Shape`, which stays the same while a job goes on: progress changes only
  texts and lines. Keep numbers out of `Shape`.
- A new shape replaces the buttons. If the focus was in the bar, the bar itself takes it, not the next
  button, which a second Return would press.
- Screen readers hear `texts::spoken` when it changes. Keep percentages out of it.
- In a narrow bar the elapsed time gives way first, then the step count, then the text of Dismiss
  (`Room`). The other buttons never do.
- `covers()` is how high it reaches, opened too: the toasts stand on it.

Between screens:

- **`job`, `create`, `songs`**: `job` has the engine, the model and the run, and knows neither of the
  others. `Create` (the form) and `Songs` (the list, the open song, the player) each hold a copy of
  the `JobHandle` and don't import each other; `Pages` puts them together. `Songs` hears of the
  run through `JobHandle::follow`, in the same update as the views: with an effect, the Song page
  would be built before its player. Never call `on_run_changed` while `model` is borrowed.
- **Songs → Player**: `scope.run(|| Player::open(&tracks, volume, on_volume))`, then `view`, `toggle`,
  `step_track`, `skip`, `close`. `Songs` binds the keys, the player doesn't. `close` frees
  the player's signals: take its view away first (set the signal holding it to `None`), then close.
- **Create → ModelPicker**: made inside the content of a `ui::dialog` that the form owns; the
  example is in `models/picker.rs`. It reports `Chosen` or `Cancelled` and the form closes the dialog.
- **Starting a job**: only `JobHandle::start`, which downloads missing models first. It is called for
  the bar's button and Ctrl+Return; `Pages::try_again` runs the last one again. A job on the open
  song goes through `Songs::start_redo`: it closes the player, starts in the next update and shows the
  Song page. `Songs::redo_again` does it for "Try again": another song that is open by then plays on.
  A Create job that turns out to be about the open song closes the player when `job.progress` names
  the song.
- **After a job or a deletion** `Songs` reads the list and the open song again. Call `on_run_changed`
  after a transition of the model: the player follows what the page plays.
- **A download of the library ended**: the job model hears of it before the library changes
  (`ModelsProps::on_download_end`), so that the bar shows the newer of two results.
- **Cleaning the cache** is between `JobHandle::begin_cleaning` and `finish_cleaning`. `Clear` takes the
  files of every song; `Trim` leaves the open one, whose name goes to `storage::auto_clean`.
- **`Activity`** (`Copy`): `JobHandle` sets `job_busy`, the library sets `library_busy`. Whoever
  installs or deletes a model calls `models_changed()`; the others follow `models_revision()`.
- **The update of the app** belongs to the shell (`shell/update.rs`), so it goes on when the engine is
  replaced. Settings only shows it and sends `CheckUpdates`, `InstallUpdate` and `RestartToUpdate`.
  Once it is installed the app restarts by itself (with nsh's `restart`: the new process has to wait
  until this one has ended, or it only shows it), but only if `Shell::can_restart`: not in first run
  or setup, nor while `JobHandle::is_at_work`, which counts deletions too. Else a toast says so, and
  the button in Settings restarts it. It is a `Watched`
  (`services/watched.rs`) that changes many times a second during an install: a `dynamic` that needs
  something of it reads a memo without the progress, or it makes its views anew each time.
- **Engine**: an `Arc<Engine>` in the props. Await its requests in a `work::spawn_in` task; run what
  blocks (downloads, disk scans) in `work::run`. Only the shell reads engine events and kills the
  engine. Exception: `Setup` kills one that it started but
  hasn't handed over.

Use the models of `vopre-core` (`JobModel`, `SetupModel`, ...) for the logic, in a `Stored` or a
`Signal`; don't write it again.

## Signals

A component body and `view()` run once. Only closures, signals and memos given to a setter update.

```rust
label(move || t!("songs.redo_midi"))                    // follows the language
label(t!("songs.redo_midi"))                            // WRONG: stays in the first language
let ready = computed(move || !url.with(String::is_empty) && !busy.get());
button(|| t!("bar.separate")).primary().disabled(move || !ready.get()).on_press(move || self.start())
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
the current owner, and in a button's handler that is the button: the task ends when the page
changes. Cancelling a task stops its callbacks, not blocking work, which needs a `CancelToken`.

## Controls (`crate::ui`)

See them all with `--gallery` (feature `demo`); `src/demo/gallery.rs` is the example code.

- **Layout**: `card`, `surface`, `row`, `col`, `divider`, `view_of_width`, `scroll_from`, `rem(n)`.
  Rows of settings: `group`, `titled_group`, `option_row`, `custom_row`, `sub_row`, `link_row`, `expander`, and
  `value_text` beside a slider. Text: `heading`, `card_title`, `label`, `body_text`, `secondary`,
  `muted`, `code`, `full_text_on_hover(text, look)`, `name_with_path`.
- **Buttons**: `button(text)`, `icon_button(icon, name)`; then `.primary() .ghost() .danger()
  .info()`, `.small() .xsmall()`, `.icon(..) .icon_from(..) .disabled(..)
  .loading(..) .tooltip(..) .element_ref(..) .on_press(..)`. A loading button can't be pressed.
  Something else that is pressed gets the same look from `button_face`.
  A button that is off doesn't take its presses: the nearest view around it that listens gets them.
  Where there is one, wrap the button, as `takes_presses` in `bar/mod.rs` does.
- **Choices**: `segments` (with `Choice::new(value, text)`), `select` (`with_placeholder` for a hint
  in it), `switch`, `slider(..)`, plus `.on_change_end(..)` for what is applied after a drag.
- **Menu**: `more_menu(name, groups)`, a "…" button for what doesn't need a button of its own, with
  `MenuEntry::new(text, action)`, `.disabled(..)`, `.danger()`. `select_open()` counts it too.
- **Input**: `text_input`, `text_area`, `number_input` (`None` = empty).
- **Feedback**: `alert(Tone, text)` (add a button with `.child`), `titled_alert(Tone, title, text)`,
  `progress_bar(name, fraction)` (0 to 1, `None` = unknown: a part of it moves), `spinner`, `tag`,
  `skeleton`, `key_hint` (a keycap and what it does).
- **Lists**: `virtual_list(count, row_height, row)`. A row is built once per cell and reused: read
  `at.index()` inside the closures.
- **Icons**: `icon(Icon::X, rems)`, Lucide only. Add another in `ui/icons.rs` with its SVG.

Every control takes a `name` or text for screen readers. Give it a translated one.

What an option does is said in the caption of its row, in one short line. There are no icons that
hide an explanation: leave out what the user doesn't need to decide.

Compiler warnings show what no screen uses any more, in `ui` too: remove it, with its row in the
gallery. With the feature `demo` the gallery counts as a use, so check without it. For texts,
`i18n_check.rs` tests that every key used exists, not that every key is used.

```rust
confirm(self.scope, Confirm { title, body, action, keep: None, danger: true }, move || self.delete(id));
toast(ToastKind::Error, t!("job.failed.title"));
dialog(open, || t!("songs.redo_midi"), 40.0, move || open.set(false), move || content())
```

The shell shows confirmations and toasts; toasts also appear above an open dialog. `dialog(..)`
goes anywhere in your view and disappears with it.

- `keep` names the button that changes nothing. Set it when "Cancel" would read both ways.
- Ask about work that can end by itself with `confirm_while(scope, question, on_confirm)`:
  `question` is read like a binding, and the question goes, unanswered, once it gives `None`.
- A second question opens above the first, which is there again afterwards.

Sizes: use `ui::rem(..)` for widths, heights and icons, or they ignore the UI scale. The shortcuts
`.p_4()`, `.gap_3()` don't scale (known limit of nsh). A value given as a closure wins over a
fixed one: `.p(rem(1.5)).pt(px(0.0))` still has room at the top.

## Keys

Bind in `view()`, so that the key lives as long as the view: `on_key("escape", move |_| ..)`.

- The newest binding wins, and nsh also fires a window's keys under an open dialog or drop-down.
  `ui::dialog` and `ui::confirm` take Escape themselves; bind other keys only while
  `!confirming() && !select_open()` and none of the screen's own dialogs is open.
- The keys of the pages are in `shell/keys.rs`, bound by the page that shows. Escape, after dialogs
  and drop-downs: closes the opened bar, then goes back from a subpage, then asks to cancel the job.
  The download before a job stops without a question, so not from a text field: there Escape only
  leaves the field.
- Plain keys and Escape don't fire while a text field has the focus. For that use `on_key_with` and
  `KeyOptions { when: When::Always, .. }`.
- Return and Space belong to the focused control. `over_focused: OverFocused::Pointer` takes them
  after a mouse click on one (the player's Space).
- Ctrl+Q, Alt+F4 and Cmd+Q can't be bound (`on_key` panics); the shell handles quitting.

## Closing the app

- Every way the user closes the app calls `Shell::request_quit` (`shell/close_guard.rs`): the
  window has `close_on_press: false`, and `on_quit_request` gets the menu, the Dock and the quit
  keys. nsh's `quit()` doesn't ask again; only `request_quit` and the app update call it.
- It asks while `Shell::unfinished` gives some `Work` (`vopre-core/src/closing.rs`): that of the
  screen, else an update being installed. New long work goes in there, with a text under `app.close`.
- What replaces a running engine (another data folder, "Restart engine") goes through
  `Shell::leave_engine`. It asks only while models download, since that stops them. The update of the
  app goes on.
- The system shutting down or logging out doesn't ask: nsh would hold it up, with an English text.
- `on_app_quit` has 200 ms. The sidecar ends with the app; other programs have to be stopped there,
  as `Setup::stop_installer` does with uv.
- `current_window()` is the main window only inside `window().content(..)`. Outside it is nsh's
  hidden host, which has no taskbar button. The shell keeps the right one in `window`.

## Traps

- **`cleanup` runs after the owner's `Stored` and signal values are gone**, so `try_with` there
  silently does nothing. What to stop must be captured by the closure: see `Running` in
  `setup/mod.rs`.
- Reading a signal inside `Stored::with` or `Memo::with` can reach the same value again and panic.
  Read it first.

- **Dropped files** (`create/file_drop.rs`): a view with `on_file_drop` gets everything dropped in it,
  except under a dialog. It can't refuse: the pointer says "copy" over a busy screen and for a web
  link too. On Windows nsh leaves out files with a `\\server\` path and then reports no drop. Of two
  such views, one in the other, only the inner one gets the drop, and nsh sends leave and enter when
  the drag goes from one to the other: the rows of the official instrumental are in the window, where
  a file is the song. `Create::dragged` has which of them files are over. A view that goes during a
  drag hears no leave, so each clears that in its `cleanup`.

## nsh rules here

- Never use nsh's system notifications, login item, URL schemes or file types: they write to the
  registry or profile. Nothing may be written outside the data folder.
- Rust only: no TSX, no webview, no installer, nothing system-wide.
- Code for one OS goes behind `#[cfg(target_os = "..")]`.
- nsh comes from crates.io. Its source: `%CARGO_HOME%\registry\src\*\nsh-*`. Its docs (`website/docs`)
  and Rust examples (`examples/gallery-rs`) are only in https://github.com/longbridge/nsh, at the tag
  of our version. Always build with `--locked`.
- A `a signal was written in a component body` warning in the log is about our code.

## Run and look

```powershell
cargo run -p vopre-app --locked --features demo -- --demo --data-dir <new folder>      # with a pretend engine
cargo run -p vopre-app --locked --features demo -- --gallery --data-dir <new folder>   # every control
```

The demo has songs of today, this week and long ago: two of one name, one whose cache is gone, one
without MIDI, one too fast to double, one with nothing to play, one about which little is known, and
some that open slowly, fail to open the first time or can't be deleted (`demo/songs.rs`). Set
`VOPRE_PREVIEW_SONGS` to `none`, `slow` or `fail` for the other states of the list. A job at 66 BPM
fails. One with MIDI has a step without a percentage and a skipped one. A cancelled job finishes its
step first.

Add `--demo-update` for a pretend update of the app: installing it takes about 5 seconds and restarts
this program. It works without `--demo` too.

These need the feature `demo`, which normal builds don't have; `--release` works with it too.
Without `--data-dir` the app uses the user's config and data folder, and a second start only shows the
first. Setup with invented steps: set `VOPRE_PREVIEW_SETUP` (see `setup/preview.rs`). *Change folder…* leads
to the first run from there. With `--data-dir`, a folder chosen there counts for that run only; in a
preview without it the config isn't written.
