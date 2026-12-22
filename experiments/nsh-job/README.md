# nsh experiment: Vopre's job screen

Vopre's job screen rebuilt on [nsh](https://github.com/longbridge/nsh)'s `nightly` tag, in Rust only, to see
whether nsh can give Vopre Acrylic on Windows and Liquid Glass on macOS. It is not part of Vopre's
workspace and nothing in Vopre depends on it.

Text, step logic and units come from Vopre's own files; the colors are copied from its theme. The job
is simulated: no engine, no downloads.

## Run

```sh
cd experiments/nsh-job
cargo run
```

| Variable | Values (default first) |
|---|---|
| `VOPRE_BACKDROP` | `popover` (Acrylic), `window` (Mica), `sidebar` (Mica Alt), `none` |
| `VOPRE_THEME` | `dark`, `light` |
| `VOPRE_LANG` | `zh-TW`, `zh-CN`, `en`, `ja`, `ko` |

Paste any `https://` link to enable the start button. Ctrl+Enter (Cmd+Enter on macOS) starts, Esc
cancels.

## Windows notes

- Windows draws the material solid while the window is inactive or transparency effects are off.
- The released nsh 0.10.1 shows flat gray instead of Acrylic (nsh #6706); `nightly` has the fix.

## nsh version

`nightly` moves; `Cargo.lock` pins the commit, so every machine builds the same one. To take a newer
one, run `cargo update nsh-core` and commit `Cargo.lock`. nsh needs Rust 1.97 or later.

## To check on macOS (not run yet)

Needs macOS 14 or later; Liquid Glass needs macOS 26 or later.

- [ ] It builds and opens.
- [ ] The sidebar is Liquid Glass (`.glass_effect(..)` in `sidebar`). If the glass looks covered, lower
      the sidebar's own tint there, or try `VOPRE_BACKDROP=none`.
- [ ] The traffic lights sit well in the 40-point title bar, and the bar drags the window.
- [ ] Text is readable over a busy wallpaper, in light and dark.
- [ ] Typing Chinese or Japanese in the link and lyrics boxes, slider dragging, the file dialog.
