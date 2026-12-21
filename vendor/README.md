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
- `src/editor.rs`, `physical_size`: a new window size goes to egui-baseview's `Queue` in physical
  pixels. Upstream gives it logical ones, so on a Retina display everything was drawn in the
  window's lower left quarter after a resize (nih-plug's issues
  [245](https://github.com/robbert-vdh/nih-plug/issues/245) and
  [253](https://github.com/robbert-vdh/nih-plug/issues/253); the fix is that of its PR 247).
- `src/editor.rs`, `take_new_size`: the host is asked for the new size. Upstream clears it before
  asking, so the host got the old one and was a step behind until the next request (all systems).
- `src/resizable_window.rs`, `wanted_size`: on macOS the corner follows the pointer on the screen
  instead of its place in the window, and the size stays within the screen, also one saved larger;
  a double-click on the corner gives `default_size`. `corner_id` and, in `src/lib.rs`,
  `EguiState::requested_size` are for the app and its tests.

Check: `cargo tree -i epaint_default_fonts` finds nothing.

## egui-baseview

From [egui-baseview](https://github.com/BillyDM/egui-baseview), rev
`ec70c3fe6b2f070dcacbc22924431edbe24bd1c0` (MIT), the one nih_plug_egui uses.

Why: Cmd+click on macOS, files dropped on the window, and dragging files out of it.

- Cmd+click: egui-baseview sets egui's `command` modifier from Ctrl in every mouse event, on every
  system. On macOS Cmd is the command key (and Ctrl+click is a right-click), so Cmd+click arrived
  as a plain click and row accents couldn't be set.
- Dropped files: baseview reports files dragged over and dropped on the window, but
  egui-baseview ignores those events, so egui never saw them.
- Dragging out: an egui app has no way to reach baseview's window, where a drag out starts
  (baseview's `Window::start_drag`, added in the copy of baseview below).

Changes:

- `src/window.rs`, `update_modifiers`: on macOS, `command` and `mac_cmd` come from Cmd
  (baseview's `META`); elsewhere `command` comes from Ctrl as before. `ctrl` follows Ctrl
  everywhere.
- `src/window.rs`, `on_event`: baseview's `DragEntered` / `DragMoved` set egui's
  `hovered_files` (cleared by `DragLeft` and `DragDropped`), `DragDropped` adds the files to
  `dropped_files`, and these events answer `AcceptDrop(Copy)` (the source needs that to allow
  the drop on Windows and macOS).
- `src/window.rs` and `src/lib.rs`: `start_file_drag(ctx, paths)` leaves the paths in egui's
  context data; after the app's update in each frame the window takes them and calls baseview's
  `Window::start_drag`. `file_drag_supported()` says where that works (Linux and Windows). In
  egui's context rather than in `Queue` because nih_plug_egui doesn't hand `Queue` to the
  plugin.
- `src/window.rs` and `src/lib.rs`: before each frame, baseview's `Window::screen_place` (below) is
  left in egui's context, for nih_plug_egui's corner: `screen_place(ctx)`.

## baseview

From [baseview](https://github.com/RustAudio/baseview), rev
`9a0b42c09d712777b2edb4c5e0cb6baf21e988f0` (MIT or Apache-2.0), the one egui-baseview uses.

Why: dropping files on the window on Linux, and dragging files out of it (Linux and Windows); and
finding out why a drop does nothing on Windows; and resizing on macOS. Five changes.

### 1. Dropping files on the window (X11)

This baseview takes dropped files on Windows and macOS but not on X11; baseview added that later,
in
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

### 2. Dragging files out of the window (X11), Drumany's own

Why: dragging a pattern onto Bitwig as a MIDI clip. baseview can't start a drag on any system
yet (its [issue #348](https://github.com/RustAudio/baseview/issues/348)), and no crate with a
fitting license does it for a plain X11 window: the `drag` crate needs GTK on Linux, which a
plugin can't bring along. So this is written here from the
[XDND spec](https://www.freedesktop.org/wiki/Specifications/XDND/) (version 5), as the source side
of the target code above, and in baseview's own style so it could be offered upstream.

- API, `src/window.rs`: `Window::start_drag(&mut self, data: DropData) -> bool`. Call it while the
  left button is down; only `DropData::Files`. Returns `false` where it doesn't work: on macOS
  for now (Windows: see change 4). On X11 the window keeps getting the pointer's events during
  the drag.
- `src/x11/window.rs`: `start_drag` leaves the data in `WindowInner::drag_requested` (like
  `close_requested`); the event loop starts it right after the handler returns.
- New, `src/x11/drag_source.rs`: the drag. It owns `XdndSelection` and grabs the pointer; under
  the pointer, the first window from the top with `XdndAware` (or its `XdndProxy`) is the target,
  never our own window. It sends `XdndEnter` (type `text/uri-list`), `XdndPosition` (action copy,
  one at a time, each waiting for `XdndStatus`) and `XdndLeave`; the cursor shows whether the
  target takes the drop. On release over a target that takes it: `XdndDrop`, then it answers the
  target's `SelectionRequest` with `file://` URIs (and `TARGETS`) until `XdndFinished`. Every
  wait has a deadline (2 s for a status after the release, 10 s to finish), so a target that
  stops answering can't hold the drag. Not handled: Escape (release the button instead), and
  more than one type.
- `src/x11/event_loop.rs`: pointer moves and the left button's release also go to the drag
  (and on to the handler, as before); `XdndStatus`, `XdndFinished` and `SelectionRequest` go to
  it; the time of the latest pointer event is kept for starting it; deadlines are checked each
  frame.
- `src/x11/xcb_connection.rs`: the atoms `XdndProxy` and `TARGETS`; `src/x11/mod.rs`: the module.
- Test: `cargo test -p baseview --lib` (the `file://` URIs). The drag itself can only be tried
  by hand: drag a pattern onto Bitwig's timeline on Linux.

### 3. Dropping files on the window (Windows): log and fallback, Drumany's own

Why: on Windows 11 (Bitwig, in VirtualBox) a dropped `.mid` did nothing at first. baseview called
`OleInitialize` and `RegisterDragDrop` without looking at the results, so if they failed nothing
said so. OLE drag and drop needs a single-threaded apartment; if the host has already made the
thread multithreaded, both fail.

- New, `src/win/drop_log.rs`: appends lines to `%TEMP%\drumany-drop.log`, only if that file
  already exists (an empty one turns the log on): the build (the commit, for a
  GitHub Actions build), process and thread when a window opens, the COM apartment before `OleInitialize`, the results of `OleInitialize`
  and `RegisterDragDrop` (as hex, with the name of the expected ones), and each `DragEnter`, the
  first `DragOver` after it, `DragLeave`, `Drop` and `WM_DROPFILES` with the files and the
  answered effect. Also declares `OleUninitialize` and `ReleaseStgMedium`, which winapi 0.3
  lacks.
- `src/win/window.rs`, `register_drop_target`: logs as above. If `RegisterDragDrop` fails, the
  window takes `DragAcceptFiles` instead and lets `WM_DROPFILES` (and `WM_COPYDATA`,
  `WM_COPYGLOBALDATA`) through User Interface Privilege Isolation; `WM_DROPFILES` becomes
  `DragDropped`. That gives only the drop, no `DragEntered` / `DragMoved`, so no highlight
  while dragging over. `OleUninitialize` and `RevokeDragDrop` only when their counterparts
  succeeded.
- `src/win/drop_target.rs`: the log lines; the paths of an `HDROP` in `paths_of` (shared with
  `WM_DROPFILES`); the `STGMEDIUM` from `GetData` is released (it leaked).
  When the source doesn't give `CF_HDROP`, the formats it offers are logged and the older
  single-file format `FileNameW` is tried instead.
  The effects the source allows are logged with each answer (`DragOver` only when they change,
  and its count at `DragLeave` / `Drop`), and the answer is always one the source allows: an
  answer it doesn't allow counts as none, which turns the drop into a `DragLeave`.
- `Cargo.toml`: winapi features `processthreadsapi`, `objidlbase` and `winbase`.

### 4. Dragging files out of the window (Windows), Drumany's own

Why: dragging a pattern onto Bitwig on Windows too (issue #5). OLE drag and drop, as Explorer
does it: the files as `CF_HDROP`.

- New, `src/win/drag_source.rs`: `drag_files(paths)` runs `DoDragDrop` (effect copy) with a data
  object that offers one format, `CF_HDROP` in `HGLOBAL` memory (`DROPFILES` and the paths in
  UTF-16), and a drop source: releasing the left button drops, Escape cancels, the cursors are
  the system's. Declares what winapi 0.3 lacks: `DoDragDrop`, `IDropSource`, `DROPFILES` and
  `SHCreateStdEnumFmtEtc` (for `EnumFormatEtc`). Logged to the drop log (change 3), if that's on.
- `src/win/window.rs`: `Window::start_drag` queues the drag as a deferred task, so it starts after
  the handler has returned (`DoDragDrop` runs its own message loop until the drop, and frames
  are still drawn in it). `DoDragDrop` takes the pointer, so the window gets no moves meanwhile
  and misses the left button's release: afterwards the handler gets that release and the
  pointer's position (or `CursorLeft`); after Escape with the button still down, the window takes
  the pointer back to get the release. The window's state is kept alive through the drag.
- `src/win/drop_target.rs`: while the window's own drag passes over it, it isn't a drop target
  (answers none, no events), as on X11.
- `src/window.rs`: `start_drag` on Windows too.
- Test: by hand only, drag a pattern onto Bitwig's timeline on Windows.

### 5. Resizing the window (macOS), Drumany's own

- `src/window.rs`, `src/macos/window.rs`: `Window::screen_place` gives the pointer's place on the
  screen and the largest size that fits there (the screen without menu bar and Dock, less what the
  host has around the view, at most 120 points). `None` on other systems.
- `src/macos/window.rs`, `keep_at_top`: after `Window::resize` the view keeps to the top of the
  host's view. AppKit keeps the lower left corner, which left an empty strip on top while the
  host's view was higher than ours.
- `src/macos/window.rs`: the frame timer runs in the run loop's common modes, so frames are drawn
  while AppKit follows the mouse (as upstream since its
  [PR #336](https://github.com/RustAudio/baseview/pull/336)); a frame that comes while the
  handler is running is skipped instead of a panic.
- `src/macos/view.rs`: a new scale is told also when the number of pixels is the same.
- Test: by hand only, on a Mac: resize by the corner on a Retina display and on one without.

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
   accent, and on Linux a `.mid` file dropped on the window opens in the import panel and a
   pattern dragged onto Bitwig's timeline makes a MIDI clip (on Linux and Windows).
5. Regenerate `THIRD_PARTY_LICENSES` (see `about.toml`).
