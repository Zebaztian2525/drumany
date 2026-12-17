# Drumany

A drum step sequencer for Bitwig Studio, as a CLAP plugin. Drumany makes no sound of its own: it
plays MIDI notes into the drum instrument after it, usually Bitwig's Drum Machine, and follows
Bitwig's transport.

![Drumany](docs/images/overview.png)

## Features

- 16 rows × 32 steps with accents, ratchets, velocity and note length (gate) per step, all in
  the grid; Ctrl+drag draws a straight line (a crescendo or a fade in one stroke)
- A ▶ button per row to hear its sound, also while stopped
- Choose which row controls are shown, for wider steps
- Synth mode: the rows become the notes of a scale (root, scale, octave), shown as piano keys,
  for bass lines and melodies; a Gate knob for every note's length
- Two kinds of accent: a whole step, or one row on one step, plus accent notes for kits with
  accent samples (such as 808 "BD Acc" pads)
- Eight patterns A–H, each with its own length and Rate as a note value (1/1 to 1/32T,
  including 8th, 16th and 32nd triplets)
- Save patterns under names of their own and step through them while they play, changing on the
  bar, in any project, with favorites
- Polymeter: any row can loop on its own length
- A row menu to copy, paste, move, fill (every 2nd, 3rd, 4th or 8th step) or clear a row's
  steps, and drag-drawing of every 2nd, 3rd or 4th step
- A MIDI channel per row, and drum family colours (your own, if you like) on the rows and,
  optionally, the lit steps
- Auto-Advance: chain patterns into a song structure, counted from the song start
- MIDI control: switch patterns from a keyboard or a clip (Gate or Latch, on the bar, the step
  or at once)
- Plays with Bitwig's transport, on its own with a Run button, or while you hold a key (which
  transposes the pattern in synth mode; with Hold it plays on after you let go, and with Sync it
  stays on Bitwig's grid), in Bitwig's tempo
- Reset to step 1, from a button, a MIDI note or a parameter you can automate
- Groove: Swing, Humanize, Drift and Chaos, with a Seed so the same settings always play the
  same way
- MIDI import with a file browser (or drag a .mid file onto the window), favorites, General MIDI or Bitwig note layouts, and
  splitting long files across patterns
- MIDI export of one pattern or A–H, with the rows' notes or General MIDI, and swing baked in or
  straight; on Linux and Windows, drag a pattern straight onto Bitwig's timeline as a MIDI clip
- An on/off button that is Bitwig's own on/off for the device: off, a clip on the track plays
  through Drumany alone
- With the small Drumany Helper script: rows take the names and notes of the pads in your Drum
  Machine, and kit names are left out of the row names
- Undo and Redo for every edit in the window, up to 100 steps
- English and Swedish

## Download

Get the latest version from the [Releases page](https://github.com/Zebaztian2525/drumany/releases).
There is a zip for Linux, Windows and macOS (universal: Intel and Apple Silicon), each with
`Drumany.clap` and the Drumany Helper script.

Download the zip for your system: Drumany-vX.Y.Z-linux.zip, -windows.zip or -macos.zip. The
'Source code' files are only the code, not the plugin.

Linux: tested with Bitwig Studio 6.1. Windows: dragging a `.mid` file onto the window and
dragging patterns out onto Bitwig are tested on Windows 11 with Bitwig; the rest is beta.
macOS: beta – built automatically but not yet tested on a real machine. Feedback is very
welcome via [GitHub Issues](https://github.com/Zebaztian2525/drumany/issues).

Other CLAP hosts: a user has confirmed that Drumany works in Reaper. Get pad names and Match by
name use Drumany Helper and only work in Bitwig. Dragging patterns out has only been tested in
Bitwig.

To hear about new versions, use GitHub's **Watch** button at the top of this page: **Watch →
Custom → Releases** (you need a GitHub account).

## Why CLAP only?

Drumany is made for Bitwig Studio, and CLAP is the open plugin standard that Bitwig helped create. CLAP lets Drumany work hand in hand with Bitwig's modulators and runs natively on Linux. Supporting CLAP is also a small way of supporting the companies and open standards that take Linux seriously as a platform for music.

Drumany is open source under the MIT License, so anyone is welcome to fork it and build other plugin formats such as VST3 or LV2. Those versions would be separate projects, run by whoever makes them: I won't build, test, support or answer issues for them, and they won't be released here. Official Drumany is, and will stay, CLAP only.

## Feature requests

Drumany does what I need it to do. Feature requests are welcome as
[issues](https://github.com/Zebaztian2525/drumany/issues), but there's no promise they'll be built.

## Installation in short

1. Copy `Drumany.clap` to your CLAP folder:
   - Linux: `~/.clap/`
   - Windows: `C:\Program Files\Common Files\CLAP\`
   - macOS: `~/Library/Audio/Plug-Ins/CLAP/` (the plugin is unsigned: see the manual for how to
     allow it)
2. Optional: copy the `DrumanyHelper` folder to Bitwig's `Controller Scripts` folder and add it
   under *Settings → Controllers* (vendor Drumany).
3. Restart Bitwig and put Drumany before the Drum Machine on a drum track.

## Manual

Everything else, with recipes and a quick reference: [docs/MANUAL.md](docs/MANUAL.md).

## Building from source

With a recent stable Rust:

```
cargo xtask bundle drumany --release
```

The plugin ends up in `target/bundled/Drumany.clap`. `cargo test` runs the tests.

## License

Drumany is released under the [MIT License](LICENSE). The licenses of the libraries and fonts in
the plugin are in [THIRD_PARTY_LICENSES](THIRD_PARTY_LICENSES).

## Thanks

- [nih-plug](https://github.com/robbert-vdh/nih-plug) by Robbert van der Helm, the plugin
  framework
- [egui](https://github.com/emilk/egui), the user interface
- [midly](https://github.com/negamartin/midly), for reading and writing MIDI files
- [Open Sans](https://fonts.google.com/specimen/Open+Sans), the font
- [Bitwig Studio](https://www.bitwig.com), for taking Linux seriously as a platform for music, and for the controller API that Drumany Helper uses
- [CLAP](https://github.com/free-audio/clap), the open plugin standard created by Bitwig and u-he
- [baseview](https://github.com/RustAudio/baseview), the window layer that Drumany builds on for drag and drop
