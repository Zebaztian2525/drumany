# vendor/

Copies of three crates that Drumany needs changed. `Cargo.toml` puts them in place of the
originals with `[patch]` sections, so every crate that depends on them (nih-plug's included)
gets these copies. Each keeps its own license file; all are listed in `THIRD_PARTY_LICENSES`.

## nih_plug_egui

From [nih-plug](https://github.com/robbert-vdh/nih-plug), rev
`de421011f41a6d10fc8c7a6084e4f4dee0143683` (ISC).

Why: so that egui's built-in fonts really are left out. Drumany draws only Open Sans
(`assets/fonts/`), and turning off nih_plug_egui's `default_fonts` feature isn't enough on its
own: nih_plug_egui depends on egui-baseview with its default features, and those turn
`default_fonts` back on.

Changes:

- `Cargo.toml`: egui-baseview with `default-features = false` (the `opengl` feature and the
  rest are passed on as before), and `nih_plug` from git instead of from nih-plug's workspace.
- `src/widgets/param_slider.rs`: `1.0_f32` in one `Stroke::new`, which newer Rust versions
  warn about (and will refuse).

Check: `cargo tree -i epaint_default_fonts` finds nothing.

## egui-baseview

From [egui-baseview](https://github.com/BillyDM/egui-baseview), rev
`ec70c3fe6b2f070dcacbc22924431edbe24bd1c0` (MIT), the one nih_plug_egui uses.

Why: Cmd+click on macOS, and files dropped on the window.

- Cmd+click: egui-baseview sets egui's `command` modifier from Ctrl in every mouse event, on every
  system. On macOS Cmd is the command key (and Ctrl+click is a right-click), so Cmd+click arrived
  as a plain click and row accents couldn't be set.
- Dropped files: baseview reports files dragged over and dropped on the window, but
  egui-baseview ignores those events, so egui never saw them.

Changes:

- `src/window.rs`, `update_modifiers`: on macOS, `command` and `mac_cmd` come from Cmd
  (baseview's `META`); elsewhere `command` comes from Ctrl as before. `ctrl` follows Ctrl
  everywhere.
- `src/window.rs`, `on_event`: baseview's `DragEntered` / `DragMoved` set egui's
  `hovered_files` (cleared by `DragLeft` and `DragDropped`), `DragDropped` adds the files to
  `dropped_files`, and these events answer `AcceptDrop(Copy)` (the source needs that to allow
  the drop on Windows and macOS).

## baseview

From [baseview](https://github.com/RustAudio/baseview), rev
`9a0b42c09d712777b2edb4c5e0cb6baf21e988f0` (MIT or Apache-2.0), the one egui-baseview uses.

Why: dropping files on the window on Linux. This baseview takes dropped files on Windows and macOS
but not on X11; baseview added that later, in
[PR #187](https://github.com/RustAudio/baseview/pull/187) (merged June 2026, as
`b5f536e`), on top of a much newer baseview with large changes in between, so Drumany takes only
that change instead of a newer baseview.

Change: PR #187's X11 drag and drop, taken as it was merged:

- New, unchanged from the PR: `src/x11/drag_n_drop.rs` (the XDND protocol: a drop of
  `text/uri-list` becomes baseview's `DragEntered` / `DragMoved` / `DragDropped` / `DragLeft`
  with the file paths) and `src/x11/xcb_connection/get_property.rs`. Both are derived from winit
  and keep their license notices.
- `src/x11/xcb_connection.rs`: the XDND atoms and `get_property`; `src/x11/window.rs`: the
  window says it takes drops (`XdndAware`), and `window_id` is visible in the crate;
  `src/x11/event_loop.rs`: the XDND client messages and `SelectionNotify` go to the drag and drop
  state; `src/x11/mod.rs`: the module; `Cargo.toml`: `percent-encoding` and `bytemuck`. The same
  edits as the PR's, made in this older code (one field list differs).
- `Cargo.toml`: the examples and the workspace are left out (the examples aren't copied), and
  `feature = "cargo-clippy"` is declared for the objc macros on macOS, which otherwise warn in
  every macOS build (Cargo hid them while baseview was a git dependency).

Checked on Linux in Bitwig: a `.mid` file dropped from Bitwig's browser and from the file manager
arrives with its path.

## When updating nih-plug

These copies don't follow nih-plug: an update of nih-plug in `Cargo.lock` leaves them as they
are. So, when nih-plug is updated:

1. Copy nih_plug_egui from the new nih-plug rev, egui-baseview from the rev its `Cargo.toml`
   names, and baseview from the rev egui-baseview names, over these folders (keeping this
   README).
2. Make the changes above again, unless the originals have them by now; if they do, remove the
   copy and its `[patch]` section from `Cargo.toml`.
3. Update the revs here and in the comment at the top of each copy's `Cargo.toml`.
4. Check: `cargo tree -i epaint_default_fonts` finds nothing, the glyph test
   (`open_sans_has_the_special_characters_we_use`) passes, on a Mac Cmd+click sets a row
   accent, and on Linux a `.mid` file dropped on the window opens in the import panel.
5. Regenerate `THIRD_PARTY_LICENSES` (see `about.toml`).
