# Changelog

All notable changes to Drumany are listed here.

## 0.16.0 – 2026-12-31

- **Pan per step**: **P** on a row opens its pan lane, beside V and G. Up is right, down is left;
  draw, Ctrl+drag for a straight line, double-click for the middle. Each hit is panned on its own
  (as a CLAP note expression), so one still ringing stays where it was. In drum and synth mode, and
  with Undo, Copy/Paste and saved patterns. Older projects and saved patterns open with everything
  in the middle and play as before.
- A MIDI file can't carry pan, so a clip dragged out or an exported file plays in the middle (the
  status line says so). Importing the export into Drumany brings the pan back.
- Drumany is now published for Linux only (CLAP). The code is MIT-licensed, so anyone who wants to
  is welcome to build it for other systems.
- Resizing: Bitwig is told the window's new size at once; it was a step behind.
- Double-click the window's corner for the normal size.
- In a tall, narrow window the rows no longer stretch; the room left over is below them.
- For anyone who builds Drumany for macOS: fixes for resizing the window on a Retina display and for
  keeping it within the screen. Not tested on a Mac.

## 0.15.0 – 2026-12-17

- **Save** in the MIDI panel saves the shown pattern under a name of its own, in
  `Music/Drumany/Patterns`: steps, accents, ratchets, velocities, note lengths, length, row lengths
  and Rate. The name box beside it lists the saved patterns; click one to load it into the shown
  pattern, in any project.
- **◀ ▶** beside the name box step through the saved patterns. While the pattern plays, the new one
  comes in at the next bar, from its step 1. Undo goes back to what you had before browsing.
- The star beside them makes the pattern a favorite. Favorites come first in the list, and **Only
  favorites** in it leaves the rest out, for ◀ ▶ too.
- What the last import or export did is now shown in the MIDI panel's title strip.

## 0.14.0 – 2026-12-16

- **Sync**, beside Hold in Note mode with synth mode on, plays in time with Bitwig: the first key
  waits for the next step on Bitwig's grid (or starts at once if it is up to 30 ms late), the steps
  and the swing stay on that grid, and the last step rings out when every key is let go. Off by
  default, saved with the project.
- Saved states are version 18; older ones load with Sync off, and play as before.

## 0.13.0 – 2026-12-15

- Note mode: **Hold**, a button beside Note, keeps the pattern playing after the key is let go.
  A new key takes over at the next step, and Hold off stops. Also a parameter, for automation or a
  controller.
- Note mode: a new key while the pattern plays no longer starts it over. The pattern plays on where
  it is, and the notes move to the new key at the next step. Before, a key a little after a step
  gave two chords close together, the old key's and the new one's. The first key still starts from
  step 1, on its own sample.
- Note mode: notes sounding in the old key end where the new key begins, also when a key is let go
  and the pattern plays on with the one still held. They used to sound on.
- Note mode: one key counts at a time, the last one pressed, however many are held. Of keys pressed
  together to start the pattern (within 50 ms) the first one counts. A key let go just as another
  is pressed, as Bitwig's Note Latch does it, changes the key and doesn't stop the pattern.

## 0.12.0 – 2026-12-15

- Play mode, in the PATTERN title strip, saved per instance: what makes Drumany play. (#16)
  - **Transport** (the default): Bitwig's transport, as always.
  - **Free**: also on its own while Bitwig is stopped. **Run** starts it from step 1 in Bitwig's
    tempo, **Stop** stops it. When Bitwig starts, Drumany follows it, and stops when it stops. Run
    is also a parameter. A project never opens running.
  - **Note**: while a MIDI note is held, from step 1 each time, whether Bitwig plays or not. In
    synth mode the note transposes the pattern; the scale's root plays it as written. The notes
    for patterns A–H and the reset note never trigger.
- The tempo Drumany gets from Bitwig is shown next to the play mode. (#16)
- Reset to step 1: every row of the playing pattern starts over at the next step, in time. With
  the **Reset** button in the PATTERN title strip, a **Reset note** in the MIDI panel (off by
  default; never one of the notes for A–H, and never passed on) or the new parameter
  **Reset to step 1**, which resets each time it goes from off to on. It lasts until the pattern
  changes or Bitwig starts, loops or jumps. (#16)
- Saved states are version 17; older ones load in Transport with no reset note, and play as
  before.

## 0.11.0 – 2026-12-14

- Choose the grid's columns: right-click the column headings (M S V G ▶ Note Acc L Ch), or
  click **Columns** in the GRID title strip, for a check per column. Hidden columns give the
  steps more room. M and S always stay. Kept in config.json for every Drumany; all shown by
  default. (#15)
- Synth mode's name column is narrower (the piano key and the note name), so the steps get more
  room. (#15)
- With help tips on, the **Accent** label explains that the Accent lane is for every row on the
  step, and that Ctrl+click (Cmd+click on macOS) accents a single row. (#15)

## 0.10.0 – 2026-12-14

- Synth mode, next to drum mode (which stays exactly as it was): **Drums / Synth** in the
  PATTERN title strip, saved per instance. In synth mode the rows are notes, shown as piano keys
  with note names, the highest at the top like a piano roll. A root note and a scale (Chromatic,
  Major, Minor, Dorian, Pentatonic major and minor, Blues) fill the 16 rows; Oct − / + move them
  all; each row's Note box still sets a single note. Get pad names, Match by name, the Acc
  column and the family colours are hidden; every row plays, with no accent notes and no ghost
  notes. Switching changes only the rows' notes (drum mode gets its own back) and is one Undo
  step. Importing in synth mode keeps the file's notes as they are, the highest at the top.
  (#14)
- A **Gate** knob in GROOVE (5–100 %, 90 % by default, automatable) that scales every note's
  length, the steps' own note lengths too, in both modes. Exports say what it was, so their note
  lengths still import back exactly.
- Saved states are version 16; older ones load in drum mode.

## 0.9.0 – 2026-12-14

- Note length (gate) per step. **G** after V on every row opens a note length lane in place of
  the velocity lane: 5 % of a step to 8 steps, drawn like velocities (drag, Ctrl/⌘+drag for a
  straight line, double-click for the default, 90 % as before), the value shown while dragging.
  A note that would reach the row's next hit ends right before it; ratchets share it out per
  hit; Swing and Rate stretch it like the step, Humanize and Drift don't. Export and dragging
  out write the lengths (3840 ticks per quarter now, so they read back exactly); import reads
  them, exactly from Drumany's own files (their label now says how much swing is baked in) and
  as a length in steps from others. Copy/Paste, the row menu and Undo take them along. Saved
  states are version 15; older ones load with the default length everywhere. (#13)

## 0.8.0 – 2026-12-14

- An on/off button (**⏻**, top left of the PATTERN panel): the same switch as Bitwig's own
  on/off button for the device (Drumany's Bypass parameter, which can be automated). Off,
  Drumany ends what it plays, plays nothing of its own and passes every incoming note through
  (whatever Pass through says, MIDI control's notes too), so a clip on the track plays alone.
  After dragging a pattern out the status line says so: otherwise the clip and Drumany both
  play and every note doubles. (#12)

## 0.7.0 – 2026-12-14

New features, both asked for by a user.

- A **▶** button on each row, after M S V: a click plays the row's note once on its channel, at
  Velocity Normal, also while the transport is stopped and for muted rows. It doesn't change the
  pattern and isn't an Undo step. (#10)
- Straight lines in the velocity lane: **Ctrl+drag** (**⌘+drag** on macOS) draws a line from
  where you start to the pointer, shown while you drag; on release, every step along it gets the
  velocity on the line. One Undo step. (#11)
- A plain drag in the velocity lane draws freely: every bar the pointer passes gets the pointer's
  height, and a fast drag skips no bar (as drawing in the grid). Before, a drag only changed the
  bar it started on. One Undo step.
- The velocity lane is higher, three rows instead of two, for finer values, and you can drag its
  bottom edge to make it higher or lower; the height is kept in `config.json`. In a small window
  it is as high as there is room for.

## 0.6.0 – 2026-12-13

New feature.

- Windows: drag a pattern A–H, or the grip A–H, out of Drumany onto Bitwig's timeline or a
  launcher slot for a MIDI clip, as on Linux (OLE drag and drop, the pattern as a temporary
  `.mid` file). Tested on Windows 11 with Bitwig. macOS still waits. (#5)

## 0.5.1 – 2026-12-13

- Windows: dragging a `.mid` file onto the window from Explorer is tested on Windows 11 with
  Bitwig and works. Drumany now always answers the drag with an effect the source allows, and
  if the window can't take drags the usual way, it still takes the drop (without the frame
  while dragging).
- Windows: a log for when a drop does nothing: create an empty file `drumany-drop.log` in
  `%TEMP%` and Drumany writes what it sees to it (see Tips & troubleshooting in the manual).
- Test builds: GitHub Actions builds a Windows zip to try out (no release) from branches named
  `test/...`.

## 0.5.0 – 2026-12-13

New features.

- A row menu: right-click a row's name to copy, paste, move (trade with another row) or clear
  the row's steps in the shown pattern. Row accents, velocities, ratchets and the row's own
  length go with the steps; the row's name, notes and channel stay. Each action is one Undo
  step. (#6)
- Rate as note values, for the Rate knob and each pattern's own Rate: 1/1, 1/2, 1/4, 1/8, 1/8T,
  1/16, 1/16T, 1/32 and 1/32T (new: 1/1, 1/2 and 1/8T). A pattern button shows its own Rate in
  short ("1/8", "16T"), and the Rate box takes a typed note value. Projects and presets saved
  with the old Rates (¼× … 3×) load with the note value of the same speed: ¼× is 1/4, ½× 1/8,
  1× 1/16, 1.5× 1/16T, 2× 1/32, 3× 1/32T. Swing now counts every second step from the bar start,
  which plays as before at every old Rate; at 1/1 nothing swings. Note: automation or
  modulation of the Rate knob saved in a project is kept by Bitwig as a position on the knob,
  not a value, so with more Rates on the knob it lands on a different one: set it again. (#7)
- Own family colours: **Colours** in the GRID panel now opens a small panel with Steps in
  family colours (the on/off from before), a swatch per drum family that opens a colour picker,
  and Reset. A colour you pick is used for the family's strips and lit steps, saved in
  config.json for every Drumany. (#8)
- Faster drawing: the row menu has **Fill every…** 2nd, 3rd, 4th or 8th step (replaces the
  row's steps in the shown pattern, within its length; one Undo step), and **Draw 1 · 2 · 3 · 4**
  in the GRID panel makes a drawing drag light only every Nth step, counted from where it starts
  (Ctrl+drag for row accents too; erasing takes every step). The Draw setting belongs to the
  window and is not saved. A status line too long for the GRID strip now ends in "…". (#9)

## 0.4.0 – 2026-12-13

New features. **Dragging out is Linux only for now**: on Windows and macOS this version works as
0.3.0 (the pattern buttons are only buttons, and there is no grip); use **Export** there.

- Linux only: drag a pattern out of Drumany onto Bitwig's timeline or a launcher slot for a
  MIDI clip of it: a pattern button A–H for that pattern, or the grip **A–H** at the top left of
  the PATTERN panel for all eight in one clip, two bars each. A plain click on A–H still only
  shows the pattern; the drag starts when the mouse has moved a little with the button down. The
  clip is what Export writes with the rows' notes and swing baked in (each row on its channel,
  Humanize, Drift and Chaos left out), from a temporary file Drumany cleans up itself. This
  needed dragging out in baseview, which Drumany adds to its copy (see `vendor/README.md`). (#2)

## 0.3.0 – 2026-12-13

New features.

- Drag a .mid file onto Drumany's window to import it, from Bitwig's browser or the file
  manager: the import panel opens in the file's folder with the file chosen and previewed, the
  same as choosing it after **Import**. While you drag, the window shows **Drop to import**.
  Other kinds of file aren't imported; of several files, the first is taken. On Linux this
  needed X11 drag and drop in baseview, which Drumany now carries a copy of (see
  `vendor/README.md`). (#2)

## 0.2.0

New features. Includes the fixes of 0.1.1.

- Step colours per drum family, an option: with **Colours** (in the GRID panel) on, lit steps
  take their row's family colour, as the colour strip (kick, snare, hi-hat, tom, cymbal,
  percussion, other), in muted tones. Off by default; kept for every Drumany, like the language.
  (#1)
- MIDI channel per row: a "Ch" box (1–16, default 1) after Note, Acc and L. Each row plays on its
  own channel, in every pattern; saved with the project (older projects: channel 1 everywhere),
  part of Undo and Redo, and kept when Match by name moves the row. (#4)
- MIDI export with the rows' notes writes each row's channel (it was channel 10 for every row);
  General MIDI export stays on channel 10. Importing a Drumany export brings the channels back.

## 0.1.1

Bug fixes.

- Windows: Get pad names and Match by name without Drumany Helper showed a raw network error
  ("os error 10054") instead of the usual "No reply" message with how to add the Helper.
  A connection reset or an unreachable port from the Helper now counts as no reply. (#3)
- Release build: GitHub Actions updated to versions that run on Node.js 24 (checkout,
  upload-artifact, download-artifact, action-gh-release).

## 0.1.0

First release (pre-release): a CLAP MIDI drum step sequencer for Bitwig Studio, for Linux,
Windows and macOS.

- 16 rows × 32 steps with accents, ratchets and velocity per step
- Eight patterns A–H with their own length and Rate, polymeter rows, Auto-Advance and MIDI control
- Groove: Swing, Humanize, Drift, Chaos and Seed
- MIDI import (with favorites) and export
- Drumany Helper script: pad names and notes from Bitwig's Drum Machine
- Undo and Redo, help tips, English and Swedish
