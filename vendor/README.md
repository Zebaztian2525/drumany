# vendor/

Copies of two crates that Drumany needs changed. `Cargo.toml` puts them in place of the
originals with `[patch]` sections, so every crate that depends on them (nih-plug's included)
gets these copies. Each keeps its own license file; both are listed in `THIRD_PARTY_LICENSES`.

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

Why: Cmd+click on macOS. egui-baseview sets egui's `command` modifier from Ctrl in every mouse
event, on every system. On macOS Cmd is the command key (and Ctrl+click is a right-click), so
Cmd+click arrived as a plain click and row accents couldn't be set.

Change:

- `src/window.rs`, `update_modifiers`: on macOS, `command` and `mac_cmd` come from Cmd
  (baseview's `META`); elsewhere `command` comes from Ctrl as before. `ctrl` follows Ctrl
  everywhere.

## When updating nih-plug

These copies don't follow nih-plug: an update of nih-plug in `Cargo.lock` leaves them as they
are. So, when nih-plug is updated:

1. Copy nih_plug_egui from the new nih-plug rev, and egui-baseview from the rev its
   `Cargo.toml` names, over these folders (keeping this README).
2. Make the changes above again, unless the originals have them by now; if they do, remove the
   copy and its `[patch]` section from `Cargo.toml`.
3. Update the revs here and in the comment at the top of each copy's `Cargo.toml`.
4. Check: `cargo tree -i epaint_default_fonts` finds nothing, the glyph test
   (`open_sans_has_the_special_characters_we_use`) passes, and on a Mac Cmd+click sets a row
   accent.
5. Regenerate `THIRD_PARTY_LICENSES` (see `about.toml`).
