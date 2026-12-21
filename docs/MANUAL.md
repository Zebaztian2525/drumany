# Drumany – User Manual

![Drumany](images/overview.png)

## Contents

1. [Introduction](#1-introduction)
2. [Installation](#2-installation)
3. [Quick start](#3-quick-start)
4. [The window](#4-the-window)
5. [Editing the grid](#5-editing-the-grid)
6. [Patterns A–H](#6-patterns-ah)
7. [MIDI control](#7-midi-control)
8. [Importing MIDI](#8-importing-midi)
9. [Exporting MIDI](#9-exporting-midi)
10. [Drumany Helper](#10-drumany-helper)
11. [Groove](#11-groove)
12. [Synth mode](#12-synth-mode)
13. [Recipes](#13-recipes)
14. [Tips & troubleshooting](#14-tips--troubleshooting)
15. [Quick reference](#15-quick-reference)

---

## 1 Introduction

Drumany is a drum step sequencer for Bitwig Studio. It doesn't make any sound of its own: it plays MIDI notes into the drum instrument after it, usually Bitwig's **Drum Machine**.

Why use it instead of drawing notes in a clip?

- **You see the whole beat at once.** 16 rows × 32 steps, with accents, ratchets and velocity
  right in the grid.
- **It feels played, not programmed.** Swing, Humanize, Drift and Chaos add the small
  differences a drummer makes, and the same Seed always gives the same performance.
- **It knows your kit.** With the small Drumany Helper script, rows take the names and notes
  of the pads in your Drum Machine.
- **Eight patterns per instance.** You can chain them, or switch them live from a keyboard or a clip.
- **Rows can have their own lengths** (polymeter), and patterns can run at their own speed.

Drumany follows Bitwig's transport: it plays while the transport runs and stays quiet when it
stops. In **Free** it can also [run on its own](#play-mode-transport-free-or-note) while Bitwig is
stopped, and in **Note** it plays while you hold a key.

---

## 2 Installation

### System requirements

- **Bitwig Studio**, a version with CLAP support.
- **Linux**, **Windows** (64-bit) or **macOS** (Intel and Apple Silicon).
- Drumany is a standard CLAP note effect, so other CLAP hosts may run it. Tested here only in
  Bitwig, but a user has confirmed that it works in **Reaper**.
- Get pad names, Match by name and Match to kit use Drumany Helper and **only work in Bitwig**.
  Dragging patterns out has only been tested in Bitwig.

### The plugin

Download the zip for your system from the
[Releases page](https://github.com/Zebaztian2525/drumany/releases) and unpack it.

> Linux: tested with Bitwig Studio 6.1. Windows: dragging a `.mid` file onto the window and
> dragging patterns out onto Bitwig are tested on Windows 11 with Bitwig; the rest is beta.
> macOS: beta – built automatically but not yet tested on a real machine. Feedback is very
> welcome via [GitHub Issues](https://github.com/Zebaztian2525/drumany/issues).

Drumany is a CLAP plugin: one file (on macOS, a bundle that looks like a file) called `Drumany.clap`. Copy it
to the CLAP folder for your system:

| System  | Folder |
|---------|--------|
| Linux   | `~/.clap/` (a folder named `.clap` in your home folder) |
| Windows | `C:\Program Files\Common Files\CLAP\` |
| macOS   | `~/Library/Audio/Plug-Ins/CLAP/` |

Then restart Bitwig, or rescan plugins under *Settings → Locations*. Drumany appears in the
device browser as a note effect, by the vendor **Janne**.

### macOS: allowing an unsigned plugin

Drumany is not signed with an Apple developer certificate, so macOS blocks it the first time:
Bitwig doesn't list it, or macOS says that it "can't be opened" or that Apple "could not verify"
it. Why? macOS marks everything downloaded from the internet and only runs it if Apple knows the
developer. You can tell macOS that you trust this plugin in one of two ways:

- **System Settings**: after the warning, open *System Settings → Privacy & Security*, scroll
  down to the message about "Drumany.clap" and click **Open Anyway**. Then restart Bitwig.
- **Terminal**: remove the download mark from the plugin, then restart Bitwig:

  ```
  xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/Drumany.clap
  ```

Do the same once for each new version.

### The Drumany Helper script (optional, recommended)

Drumany Helper is a small Bitwig controller script. It lets Drumany ask Bitwig for the pad names of your Drum Machine, which is what **Get pad names**, **Match by name** and **Match to kit** use. Everything else works without it.

1. Copy the folder `DrumanyHelper` (with `DrumanyHelper.control.js` in it) to Bitwig's
   controller script folder:

   | System          | Folder |
   |-----------------|--------|
   | Linux           | `~/Bitwig Studio/Controller Scripts/` |
   | Windows / macOS | `Documents/Bitwig Studio/Controller Scripts/` |

2. In Bitwig, open *Settings → Controllers*, click **Add controller**, pick the vendor
   **Drumany** and then **Drumany Helper**.

That's all: the script has no MIDI ports and nothing to set up. It talks to Drumany over your
own computer only (network port 47823 on 127.0.0.1); nothing leaves the machine.

---

## 3 Quick start

1. Make an instrument track with a **Drum Machine** and load a kit.
2. Put **Drumany** on the same track, *before* the Drum Machine. It goes on the track itself, not inside a pad.
3. Press play. You hear Drumany's starter beat: kick, snare and hi-hat.
4. Click steps in the grid to turn them on and off. Drag over steps to draw or erase several at once.
5. If you installed Drumany Helper: select the drum track and click **Match by name**. The rows now carry your kit's pad names and notes.
6. Turn up **Swing** a little and **Humanize** to taste.

Your pattern is saved with the Bitwig project, and with presets you save from the device.

---

## 4 The window

The window has four panels. You can resize it from its bottom-right corner; the smallest size is 800 × 520.
Double-click the corner for the normal size, 1240 × 800.

The small **EN / SV** buttons in the top-right corner switch the language between English and
Swedish. The choice applies to every Drumany on your computer. It is kept in Drumany's settings file,
not in your project, together with the last import and export folders, your favorite MIDI
files and saved patterns, and the velocity lane's height:

- Linux: `~/.config/drumany/config.json`
- Windows: `%APPDATA%\drumany\config.json`
- macOS: `~/Library/Application Support/drumany/config.json`

The **?** button left of EN / SV turns help tips on (lit, the default) and off. Help tips
explain how something is used: clicking and dragging in the grid, Note, Acc, L, M, S and V, the
knobs, Match by name, the MIDI settings and so on. They show after the mouse has rested on
something for a moment, so they don't pop up while you move across the grid. Tooltips that show
information (a whole row name that is cut short, the details of a status line, what Undo and
Redo will do, a pattern's own Rate) are always shown. Like the language, the choice applies to
every Drumany and is kept in the settings file.

### PATTERN

![The PATTERN panel](images/pattern.png)

From left to right:

- **⏻** (top left) turns Drumany on (lit orange) and off (dimmed). It is the same switch as
  Bitwig's own on/off button for the device, and it can be automated. Off, Drumany plays nothing
  of its own, and every note that comes into it passes through, so a clip on the same track
  plays alone (see [Dragging to Bitwig](#dragging-to-bitwig-linux-and-windows)).
- **A–H** with a grip (Linux and Windows, above the pattern buttons): drag it onto Bitwig for all eight
  patterns as one MIDI clip (see [Dragging to Bitwig](#dragging-to-bitwig-linux-and-windows)).
- **Reset** (above the pattern buttons): start the playing pattern over from step 1 at the next
  step (see [Reset to step 1](#reset-to-step-1)).
- **Transport / Free / Note**, **Run** in Free, **Hold** and **Sync** in Note: what makes Drumany play (see
  [Play mode](#play-mode-transport-free-or-note)).
- **120.00 BPM**: the tempo Drumany gets from Bitwig, only to look at. "– BPM" until Bitwig has
  told one.
- **A–H**: the eight patterns. The note under each button is the note that selects it with MIDI
  control. A pattern with its own Rate shows it in the corner, in short (here "32" on B, for
  1/32; "16T" would be 1/16T; hover over the button to see "Rate 1/32"). The pattern you see has a frame. The one that plays has a small amber bar at the bottom. A pattern waiting to start blinks softly, and empty patterns are dimmed.
  On Linux and Windows you can also drag a pattern button onto Bitwig for a MIDI clip of that
  pattern.
- **Playing A**: shown when MIDI control is on, so you can tell what plays even when you look at another pattern. "Playing –" means nothing plays (Gate with no note held).
- **Length**: how many steps the shown pattern has, 1–32.

  Every number box with − / + (Length, Rate, Bars, and Start note and Reset note in the MIDI panel) works
  the same way: click − or +, scroll the mouse wheel over the value, or drag up/down on it
  (hold **Shift** to go slower). Double-click the value to type one: Enter keeps it, Esc cancels,
  and a value out of range is brought into it. Rate takes "Follow" or a note value such as
  1/8, 1/16T or just 16T; Start note takes a note name such as C1 or D#-2, or a note number,
  and Reset note that or "Off".
- **Rate**: the shown pattern's step length: **Follow** (use the Rate knob in GROOVE) or its own
  note value, 1/1 to 1/32T.
- **Bars** and **In chain**: how long the pattern plays in the chain, and whether it is in the
  chain at all (see [Auto-Advance](#auto-advance-and-the-chain)).
- **Auto-Advance**: play the chain of patterns automatically.
- **Follow playback**: when the playing pattern changes, show it.
- **Undo** and **Redo**, the two curved arrows (↶ ↷): step back and forth through your changes
  (see [Undo and Redo](#undo-and-redo)).
- **Copy**, **Paste**, **Clear**: for the shown pattern (see [Copy, Paste and
  Clear](#copy-paste-and-clear)).
- **Drums / Synth**, in the title strip left of **?**: drum mode or synth mode, where the rows
  are notes of a scale (see [Synth mode](#12-synth-mode)).

### MIDI

![The MIDI panel](images/midi.png)

- **Import** opens the MIDI file browser (see [Importing MIDI](#8-importing-midi)). After an
  import, a short summary appears above it.
- **Export** saves the shown pattern, or all of A–H, as a MIDI file (see [Exporting
  MIDI](#9-exporting-midi)).
- **Save**, **◀**, the name box, **▶** and the star: your saved patterns (see [Saving
  patterns](#saving-patterns)).
- On the right: the MIDI control settings (see [MIDI control](#7-midi-control)).

### GRID

![The GRID panel](images/grid.png)

The grid is where the beat lives.

- **Get pad names** and **Match by name** (top left) fetch names from your Drum Machine (in
  synth mode the scale is there instead, see [Synth mode](#12-synth-mode)). A
  status line appears to the right of the title; hover over it for the details.
- **Colours** (top right) opens the colours panel: lit steps in their row's drum family colour,
  and your own colour per family (see [Family colours](#family-colours)).
- **Columns** (left of Draw) chooses which row controls are shown (see
  [Choosing the columns](#choosing-the-columns)).
- **Accent**, the top lane: an accented step makes *every* row that plays on it louder. For a
  single row, Ctrl+click its step instead (Cmd+click on macOS; see
  [Accents](#accents-two-kinds)).
- **The rows**: up to 16 sounds. Each row has:
  - a **colour strip**, chosen from the name (kick, snare, hi-hat, tom, cymbal, percussion), so you can find your way at a glance. With **Steps in family colours** on, the row's lit steps have the same family colour (see [Family colours](#family-colours));
  - its **name**. Double-click to rename it. A name is shown in **red** when your kit has no pad for it; a row shown as "–" is empty and plays nothing;
  - **M** (mute) and **S** (solo). They apply to the row in all patterns. When any row is soloed, only soloed rows play;
  - **V** opens the row's velocity lane;
  - **G** opens the row's note length lane (see [Note length per step](#note-length-per-step-gate));
  - **▶** plays the row's note once, so you can hear which sound it is (see
    [Hearing a row](#hearing-a-row));
  - **Note**: the MIDI note the row plays;
  - **Acc**: the row's accent note, or "–" for none (see [Accent notes](#accent-notes));
  - **L**: the row's own length, or "–" when it follows the pattern (see
    [Polymeter](#polymeter-rows-of-their-own-length));
  - **Ch**: the MIDI channel the row plays on, 1–16 (see [MIDI channels](#midi-channels));
  - its 32 steps. Steps past the pattern's (or row's) length are dimmed.

While the transport runs, a discreet playhead marks the current step: an empty step gets a little lighter, a lit step gets a thin grey frame. Rows with their own length have their own playhead.

Row names can be up to 32 characters. A name that doesn't fit ends in "…"; hover over it to see it whole.

### Choosing the columns

**Right-click** the column headings (M S V G ▶ Note Acc L Ch), or click **Columns** in the GRID
title strip, for a menu with a check per column. Uncheck the ones you don't use: the steps get
their room, so they are wider. **M** and **S** always stay. The choice is kept for every Drumany
(in the settings file, like the language). All columns are shown at first.

A hidden column only hides its control: a row's note, length and channel still play as set.
Hiding **V** or **G** closes its lane if it is open.

### Family colours

![The colours panel](images/colours.png)

Click **Colours** at the top right of the GRID panel to open the colours panel:

- **Steps in family colours**: lit steps take their row's family colour, so kicks, snares and
  hi-hats are easy to tell apart. Off (the default), every lit step is orange.
- One line per family (kick; snare and clap; hi-hat; tom; cymbal and ride; percussion; other):
  click the swatch to pick your own colour. It is used at once for the family's colour strips
  and, with Steps in family colours on, its lit steps. Drumany's own colours have a muted tone
  for lit steps; a colour you pick is used as it is for both.
- **Reset** gives every family Drumany's own colours again.

Close the panel with **Esc**, a click outside it, or **Colours** again. Like the language, the
colours apply to every Drumany, and are kept for next time.

### GROOVE

![The GROOVE panel](images/groove.png)

Ten knobs that shape how the pattern is played. They are ordinary Bitwig parameters, so you can automate and modulate them. See [Groove](#11-groove).

### Undo and Redo

**Undo** and **Redo**, the two curved arrows (↶ ↷) just before Copy in the PATTERN panel, take back and bring back what you
changed in the window, one step at a time, up to 100 steps:

- steps, accents (in a row and in the Accent lane), ratchets, velocities and note lengths;
- row names, **Note**, **Acc**, **L** and **Ch**, and **M** / **S**;
- each pattern's Length, Rate, Bars and In chain;
- **Paste** and **Clear**, and the row menu's **Paste steps**, **Move steps to row…**,
  **Fill every…** and **Clear row**;
- a MIDI import (with **Split across patterns** and **Match to kit**: one step);
- **Get pad names** and **Match by name**;
- **Drums / Synth**, and synth mode's root, scale and octave.

A whole drag (drawing or erasing steps, a velocity or note length lane or a straight line in it, dragging a
Note, Acc, L or Ch box) is one step, and so are mouse-wheel turns on one box close together.
Hover over a button to see what it will undo or redo ("Undo: Import Groove 09.mid"); a dimmed
button has nothing to do. Changing something after an Undo clears what Redo could bring back.

Not in the history: hearing a row (**▶**), the GROOVE knobs (they are Bitwig parameters: use Bitwig's own Undo), which
pattern is shown or playing, and the MIDI settings. The history lives only while the window's
Drumany is loaded; it isn't saved with the project.

If the plugin window gets your keys, **Ctrl+Z** is Undo and **Ctrl+Shift+Z** or **Ctrl+Y** is
Redo (**⌘** on macOS). Bitwig keeps many keys for itself, so the buttons always work where the
keys don't.

---

## 5 Editing the grid

### Steps

- **Click** a step to turn it on or off.
- **Drag** to draw or erase. The first step decides: start on an empty step and you draw, start on a lit step and you erase. You can drag across several rows. A drag that starts on the Accent lane only changes the Accent lane.
- **Draw 1 · 2 · 3 · 4**, at the top right of the GRID panel, sets how a drag *draws*: 1 lights
  every step it passes (the default), 2 every 2nd step, and so on, counted from the step where
  the drag starts, in every row it crosses. Draw 4 and one drag gives you a four-on-the-floor
  kick. It works for Ctrl+drag (row accents) and the Accent lane too. Erasing is not affected: it
  takes every step it passes. The setting belongs to the window, not to the project.
- **Right-click** a step to set its **ratchets**: 1 → 2 → 3 → 4 → 1 hits within the step. Small
  vertical lines show the count. Ratchets are great for hi-hat rolls and snare flams.

### Accents: two kinds

Why two? Because sometimes you want the whole band to hit hard on the one, and sometimes you only want one drum to stand out.

- **The Accent lane** (top) accents a *step*: every row that plays on that step is accented.
  Click or drag in it like in any row.
- **A row accent** accents *one row on one step*. **Ctrl+click** a step (**⌘+click** on macOS),
  or Ctrl+drag (⌘+drag), to set it. The step turns on if it was off, and gets a light orange
  frame. Dragging like that from an accented step removes accents but leaves the steps on. A plain click that turns a step off removes its accent too.

With help tips on (**?**), hovering over the **Accent** label says the same in short.

An accented step plays at **Velocity Accent** (the Accent knob) instead of **Velocity Normal**.
If the step has its own velocity, the louder of the two wins.

### Accent notes

Some kits have a separate sample for the hard hit, such as "BD" and "BD Acc" in an 808 kit. Set it in the row's **Acc** box: on accented steps the row then plays that note instead of its
normal one (every ratchet hit too). Ghost notes from Chaos always use the normal note.

Scroll or drag on the Acc box to choose the note (it starts at the row's own note);
double-click to remove it. **Match by name** sets accent notes for you (see [Accent
pads](#accent-pads)).

### Velocity per step

Click **V** on a row to open its velocity lane under it.

![A velocity lane](images/velocity.png)

- **Click** a bar to set its velocity (1–127) from where you click.
- **Drag** across the lane to draw freely: every bar the pointer passes gets the pointer's height,
  and none is skipped however fast you move. One Undo step.
- **Ctrl+drag** (**⌘+drag** on macOS) draws a straight line from where you start to the pointer,
  with the velocity at its end. Let go, and every step along the line gets the velocity on the
  line: a crescendo or a fade in one stroke. One Undo step.
- **Double-click** a bar to return it to "follow Velocity Normal", shown faded.
- **Drag the lane's bottom edge** to make it higher (for finer values) or lower. It starts three
  rows high; the other rows shrink a little while it is open. Drumany remembers the height for
  every Drumany on your computer. In a small window the lane is as high as there is room for.

Why? Soft hi-hats between loud ones, or a snare roll that builds, without changing the knobs for the whole pattern.

### Note length per step (gate)

Click **G** on a row to open its note length lane, in place of the velocity lane (one lane is
open at a time; G on a row with V open switches it over). Each bar is how long that step's note
sounds, from 5 % of a step to 8 steps. A faint line marks one step. While you drag, the bar
shows its value: "45 %" below one step, "1 step", "2.5 steps" above. The scale is even by
ratio, so short notes get as much room as long ones.

![A note length lane](images/gate.png)

It works like the velocity lane: **click** or **drag** to draw, **Ctrl+drag** (**⌘+drag** on
macOS) for a straight line, **double-click** a bar to return it to the default, shown faded. The
default is 90 % of a step, as Drumany has always played. The lane has the same height as the
velocity lane, and its bottom edge sets it the same way.

- The length is counted from the step's own length, so **Swing** and **Rate** stretch or shrink it
  as they do the step; **Humanize** and **Drift** move a note, never change its length.
- A note that would reach the row's next hit ends right before it: a step can't play over the
  next one on its own row.
- With **ratchets** each hit gets the same part of its share of the step: 50 % on a 3× step is
  half of each third.

Why? Many drum sounds play out whatever the note length, but some listen to it:

- An **808 kick** (or any long, tuned kick) whose length follows the note: 2–4 steps for a long
  boom, 30 % for a short thump.
- An **open hi-hat** on a pad that plays only while the note is held (a Sampler in gate mode):
  a short note is a hat that closes quickly, a long one rings.
- **Synths** and other sounds with a release: short stabs or held notes from the same row.

If nothing changes, the sound ignores note length (many one-shot samples do): look for a gate
or "one shot" setting on the pad.

### Hearing a row

Click **▶** on a row to hear it: Drumany plays the row's note once, on the row's channel, at
Velocity Normal. It works while the transport is stopped too, and for muted rows (**M**), so you
can find the right sound without starting playback or changing the pattern. It isn't an edit:
nothing changes, and there's nothing to undo. The button lights while the note sounds.

### Notes and names

- **Note**: scroll or drag up/down to change the note; double-click resets it to the row's
  default (row 1 = C1, row 2 = C#1, and so on).
- **Name**: double-click, type, then press **Enter** to keep it or **Escape** to cancel.
- **An empty row** ("–") plays nothing. Double-click and give it a name to use it.

### The row menu

Right-click a row's name for its menu. It works on the row's steps in the pattern you see:

- **Copy steps**: remember the row's steps.
- **Paste steps**: put the copied steps in this row, replacing its own. They can come from
  another row or another pattern.
- **Move steps to row…**: pick a row; the two rows trade steps.
- **Fill every…** 2nd, 3rd, 4th or 8th step: the row gets steps 1, 3, 5 … (or 1, 4, 7 …, and so
  on) up to its length (its own **L**, or the pattern's), and nothing else: its old steps,
  accents, velocities and ratchets go, as with Clear row.
- **Clear row**: no steps left in the row.

The steps take their row accents, velocities, note lengths, ratchets and the row's own length (**L**) with
them. The row itself stays as it is: its name, **Note**, **Acc** and **Ch** don't move, so moved
steps play the other row's sound. The Accent lane belongs to the whole pattern and stays too.
Each action is one step in [Undo](#undo-and-redo).

### MIDI channels

Each row plays on its own MIDI channel, 1 by default (dimmed). Scroll or drag up/down on the
**Ch** box to change it; double-click it for channel 1. Like the note, the channel belongs to the
row in all patterns, and it stays with the row when Match by name moves it.

Why? Drum plugins or hardware that take one sound per channel, or sending some rows to another
instrument: in Bitwig, a Note Receiver on another track can listen to Drumany's track and only
take one channel.

### Polymeter: rows of their own length

A row can loop on its own length while the rest of the pattern keeps going. A 12-step hi-hat
against a 16-step kick drifts and comes back together, which gives a lot of life from very few
steps.

- **Shift+click** a step: the row now ends on that step.
- Or scroll/drag on the **L** box (1–32). Double-click it to go back to "–" (follow the pattern).

The Accent lane always follows the pattern's length, not the row's.

---

## 6 Patterns A–H

Each instance of Drumany has eight patterns. The rows (names, notes, mute and solo) are shared by all of them, while each pattern has its own steps, accents, ratchets, velocities, lengths and Rate.

### Showing and playing

**Click** a pattern to show it. When neither Auto-Advance nor MIDI control is on, the click also
queues it: it starts at the next bar (right away if the transport is stopped). The queued
pattern blinks until it starts. So you can switch patterns in time with the music, like on a
hardware drum machine.

With Auto-Advance or MIDI control on, a click only shows the pattern: they decide what plays.

**Follow playback** keeps the shown pattern on the one that plays. Turn it off when you want to edit one pattern while another plays.

### Play mode: Transport, Free or Note

**Transport / Free / Note**, at the top of the PATTERN panel, is saved with your project.

- **Transport**: Drumany plays while Bitwig plays. This is the default.
- **Free**: the same, and while Bitwig is stopped you can start Drumany on its own with **Run**.
  It starts from step 1, in Bitwig's tempo, and the button becomes **Stop**.
- **Note**: Drumany plays while a MIDI note is held, whether Bitwig plays or not (see
  [below](#note-play-while-a-key-is-held)).

#### Free: Run and Stop

When Bitwig starts, it takes over: Drumany goes to Bitwig's position and follows it, and Run is
dimmed. When Bitwig stops, Drumany stops too, until you click **Run** again.

On its own, Drumany counts bars from where it started, so a queued pattern, Auto-Advance and MIDI
control work as they do with Bitwig's transport.

**Run** is also a parameter, for a controller: off to on starts, on to off stops. Bitwig's stop
can't turn the parameter off, so a button on a controller may need an extra press after it. A
project never opens running.

#### Note: play while a key is held

Hold a note, from a keyboard or in a clip, and the pattern plays from step 1, starting exactly
with the note. Let go and it stops. It goes in Bitwig's tempo but doesn't care where Bitwig is, or
whether it plays.

- **A new key** while one is held doesn't start over: the pattern plays on where it is and changes
  key at the next step, so it stays in time however loosely you play. What sounds in the old key
  ends there. Let the new key go, and it changes back to the one still held, also at the next step.
- **To start over** from step 1, let go of every key first (with Hold on, turn it off), or use
  [Reset](#reset-to-step-1).
- **One key counts at a time**, however many are held: the last one pressed. Keys pressed together
  to start the pattern (within 50 ms) count as one, and the first of them decides. The pattern's
  own chords play as usual.
- **In synth mode the note transposes the pattern.** The scale's root (C2 to begin with) plays it
  as written, the key above it a semitone higher, and so on. Notes that end up off the keyboard
  aren't played. In drum mode every key plays the same.
- **The notes for A–H never trigger**, whether MIDI control is on or off, so you can switch patterns
  while you hold a key. They are the eight notes from [Start note](#7-midi-control), C-2 to G-2 to
  begin with. The Reset note doesn't trigger either.
- The trigger notes aren't passed on, whatever **Pass through** says.
- With MIDI control on **Gate**, a pattern only plays while its note is held too, so hold both, or
  use **Latch**.

**Hold**, beside Note, keeps the pattern playing after you let the key go. The last key
pressed counts until you press another, which takes over at the next step as above. Turn Hold off to
stop; if a key is still down, the pattern plays until you let it go. Hold is saved with your project,
but nothing plays until the first key. It is also a parameter, for automation or a controller, and
has nothing to do with **Latch** under MIDI control, which is about the notes for A–H.

**Sync** (in synth mode, beside Hold) plays in time with Bitwig, for melodies over other tracks:

- The first key waits for the next step on Bitwig's grid, as long as the pattern's Rate, and starts
  the pattern from step 1 there. A key up to 30 ms after a step starts at once instead, and the
  steps after it are on the grid.
- The last step isn't cut when you let go of every key: it rings out, at the longest until the next
  step would have come.
- A new key takes over at the next step, as without Sync. One pressed just after a step is late for
  it, so that step still plays in the old key.
- Swing falls on the same steps as in Bitwig's bar, wherever you start.
- A slow Rate makes the wait long: up to a whole bar at 1/1.

While Bitwig is stopped there is no grid to follow, and the pattern starts exactly with the key. Sync
is off to begin with, and saved with your project.

Tip: Bitwig's **Note Latch** before Drumany also keeps the pattern playing after you release the
key. Use one of them: with both on, turning one off doesn't stop the pattern.

### Copy, Paste and Clear

- **Copy** remembers the shown pattern.
- **Paste** replaces the shown pattern with it: steps, accents, ratchets, velocities, length, row lengths and Rate (not Bars or In chain).
- **Clear** empties the shown pattern. Its length, row lengths, Rate, Bars and In chain stay.

Copy A to B and change a few steps: a quick way to make a fill.

### Saving patterns

**Save** in the MIDI panel keeps the shown pattern in a file of its own, for any pattern in any
project. Type a name and press Enter (or click Save again); Escape saves nothing. If the name is
taken, the button says **Replace?**: once more replaces the saved pattern, or type another name.

The box beside Save shows the name, with a star when the pattern has changed since. Click the box
for the list, then a pattern in it to load it into the shown pattern, replacing what is there. **◀**
and **▶** load the one before or after it by name, and go round at the ends.

If the pattern is playing, the new one comes in at the next bar, from its step 1 (in a chain it keeps
the chain's count). Until then its name is orange, and you can step on to another. If the pattern
isn't playing, it changes at once.

**Undo** goes back to what you had before: several loaded after each other are one step, however
many you listened to. While the name is orange, Undo cancels the change.

The **star** after ▶ makes the pattern in the box a favorite; click again to take it away. The list
has a star for each pattern too, and shows the favorites first. **Only favorites** at the top of the
list leaves the rest out, and ◀ ▶ then go through the favorites only.

- A saved pattern has its steps, accents, ratchets, velocities, note lengths, length, row lengths
  and Rate. Not Bars or In chain, and not the rows' notes, names or scale, which all eight patterns
  share.
- The list shows drum patterns in drum mode and synth patterns in synth mode. A synth pattern plays
  in the root and scale you have chosen.
- The files are in `Drumany/Patterns` in your music folder, named after the pattern
  (`Groove 1.drumany`). Rename, delete or copy them in your file manager; the list is read again
  each time you open it. The favorites are kept by name in `config.json`, so a renamed pattern needs
  its star again.

### Rate per pattern

The **Rate** in the pattern row sets how long the pattern's steps are, as a note value.
**Follow** uses the Rate knob in GROOVE; the others are the pattern's own. A step is then:

| Rate  | One step is | Steps per bar | On the button |
|-------|-------------|---------------|---------------|
| 1/1   | a whole bar | 1  | 1/1 |
| 1/2   | a half note | 2  | 1/2 |
| 1/4   | a quarter note | 4 | 1/4 |
| 1/8   | an eighth note | 8 | 1/8 |
| 1/8T  | an eighth triplet | 12 | 8T |
| 1/16  | a 16th note (the default) | 16 | 16 |
| 1/16T | a 16th triplet | 24 | 16T |
| 1/32  | a 32nd note | 32 | 32 |
| 1/32T | a 32nd triplet | 48 | 32T |

Swing delays every second step counted from the bar start, so it is the same in every bar at any
Rate; at 1/1 every step starts a bar, so nothing swings.

Before 0.5.0 Rate was a speed (¼×, ½×, 1×, 1.5×, 2×, 3×). Projects and presets saved then load
with the note value of the same speed: ¼× is 1/4, ½× 1/8, 1× 1/16, 1.5× 1/16T, 2× 1/32 and 3×
1/32T.

Why? A double-time fill, a half-time breakdown or a triplet bar, all in one instance, without
touching the main pattern. A new Rate always starts at a bar start, so the beat stays on the
grid.

### Auto-Advance and the chain

Turn on **In chain** for the patterns you want, and set **Bars** (1–64) for each: how many bars
it plays. With **Auto-Advance** on, Drumany plays the chained patterns in order A → H, each for its bars, then starts over.

The chain is counted from the start of the song. Wherever you start playback, or when Bitwig loops, the right pattern plays at the right place, so you can arrange a whole song structure (4 bars verse, 1 bar fill, …) inside one device.

---

## 7 MIDI control

![MIDI control settings](images/midi.png)

With **MIDI control** on, notes into Drumany choose the pattern, as on Groove Agent and many hardware machines. Eight notes in a row select A–H: by default C-2 to G-2 (Bitwig's names for notes 0–7). The notes are shown under the A–H buttons.

Why? Play patterns live from a keyboard or pad controller, or write the song structure as notes in a clip on the drum track.

- **Gate**: a pattern plays while its note is held. With several held, the last one pressed
  wins. With none held, Drumany is silent.
- **Latch**: a note switches to its pattern, which keeps playing until another note arrives.
- **Bar / Step / Immediate**: when a switch takes effect: at the next bar start, at the next
  step, or right away. The new pattern starts from its first step.
- **Start note**: the note for pattern A. The others follow it.
- **Pass through**: other incoming notes go on to the Drum Machine, so you can play along on the pads. Turn it off to let only Drumany's own notes through. The control notes themselves are never passed on.
- **Reset note**: a note that starts the pattern over (see below). It works without MIDI control
  too.

### Reset to step 1

A reset starts the playing pattern over from step 1. Every row starts over together, so rows of
[different lengths](#polymeter-rows-of-their-own-length) meet again. There are three ways:

- the **Reset** button in the PATTERN panel;
- the **Reset note** in the MIDI panel, **Off** until you choose one. **+** from Off gives the
  first note after the notes for A–H (G#-2 to begin with). The notes for A–H are never the reset
  note: the box steps over them, and if you move Start note onto the reset note, it makes way.
  The reset note is never passed on to the Drum Machine;
- the parameter **Reset to step 1**, for automation or a controller. It resets each time it goes
  from off to on, so it has to go off again before the next reset.

The reset waits for the next step, so the beat stays in time, and the swing stays with the bar; a
note right on a step counts for that step. It lasts until another pattern starts. When Bitwig
starts, loops or jumps, the song position says what plays again, as always. While Drumany is
stopped there is nothing to reset.

---

## 8 Importing MIDI

![The import panel](images/import.png)

Click **Import** to open the browser. It starts in the folder you used last.

You can also drag a `.mid` file onto Drumany's window, from Bitwig's browser or from your file
manager. While you drag, a frame goes round the window and **Drop to import** shows in the middle.
Let go, and the panel opens in the file's folder with the file chosen and previewed, as if you had
clicked it; carry on from step 2. Only `.mid` files are imported: for anything else the frame says
**Only .mid files can be imported**, and nothing changes. Drop one file at a time; of several,
Drumany takes the first and says how many it left out.

1. Click a folder to open it ("..", at the top, goes up one level). Click a `.mid` file to see
   what it contains. Double-click a file to import it right away.
2. **Mode** says how the file's notes are turned into rows:
   - **Bitwig**: the notes are already laid out for a Bitwig Drum Machine (36 = kick,
     37 = snare, …) and are kept as they are.
   - **General MIDI**: the General MIDI drum layout used by most other programs and MIDI drum loops. Drumany moves the notes to the Bitwig layout: kick, snare and hi-hats to rows 1–4 (C1–D#1), every other drum to a row of its own after them, on notes E1, F1 … in order. A second kick or snare (Bass Drum 2, Electric Snare) and the pedal hi-hat get rows of their own too, so they never become one row with the first. With **Match to kit** on, rows the kit has no pad for move to a note no pad uses (see rule 3 under [Match by name](#match-by-name)).
   - **Auto** looks at how the notes are played and says what it found, and why, under
     **Detected**: "Detected: Bitwig – 37 used as main snare". A snare on beats 2 and 4 and a
     steady hi-hat tell the layouts apart (Bitwig: snare 37, hi-hat 38; General MIDI: snare 38,
     hi-hat 42), and notes outside 36–51 (35, 57 …) mean General MIDI. When it can't tell, it
     says **Uncertain – choose Bitwig or General MIDI**, and **Import** stays off until you
     choose one.
   - A file exported by Drumany says so itself: Auto shows **Drumany export detected** and gives
     you back the rows as they were: their names, notes and accent notes, nothing guessed.
3. **From bar** and **Bars** pick which bars of the file to take: one or two, from any bar.
4. **Split across patterns** puts the next bars into the next patterns: with 2 bars from bar 1,
   bars 1–2 go to the shown pattern, 3–4 to the next one, and so on.
5. **Match to kit** (on by default): afterwards, match the rows to the Drum Machine on the track selected in Bitwig, as [Match by name](#10-drumany-helper) does. This needs Drumany Helper. If
   it doesn't answer, the import simply isn't matched.
6. Check the preview (the rows, and where each one comes from), then click **Import**.
   **Cancel** or **Escape** closes the panel.

Notes are rounded to the nearest 16th. Two to four even hits of one note within a step become a ratchet. A note's length becomes the step's note length, counted in steps (a 1/16 note is one step, 100 %); a note the file never ends gets the default. Files are read as 4/4; you get a warning when a file says otherwise. If the file uses more than 16 different notes, the rest are left out, and the summary says which.

The rows are shared by all patterns, so an import renames them for every pattern.
**Undo** puts every row and pattern back as it was before the import (and before the match to
the kit after it): the import is one step.

### Favorites

![Favorites](images/favorites.png)

Click the star at the right of a `.mid` file to make it a favorite; click it again to take it
away. **Favorites**, above the list, shows your favorites from every folder: the file name, then
its folder. Click one to preview it and double-click to import, as in a folder. Click
**Favorites** again to go back to the folder.

Favorites are kept in Drumany's settings file (see [The window](#4-the-window)), so every Drumany
on your computer has the same ones. A favorite whose file has been moved or deleted is dimmed;
remove it with its **×**.

---

## 9 Exporting MIDI

![The export panel](images/export.png)

Click **Export** to save the pattern as a MIDI file, for example to use in a clip, in another
program or as a backup. The panel opens in the folder you exported to last.

1. Pick the folder on the left ("..", at the top, goes up one level). The `.mid` files already
   there are listed; click one to use its name.
2. Type the **File name**. ".mid" is added if you leave it out.
3. **Patterns**: the shown pattern, or **A–H**: all eight patterns in turn, two bars each, in
   one 16-bar file (an empty pattern gives two quiet bars).
4. **Notes**: **As the rows** uses the rows' own notes and accent notes, as Drumany plays them
   into the Drum Machine. **General MIDI** uses the General MIDI drum notes, chosen from the row
   names (Kick 36, Snare 38, Closed hi-hat 42, Open hi-hat 46, Ride 51 and so on); a row whose
   name says nothing about the drum keeps its place in the default layout (C1, C#1, D1, D#1 =
   kick, snare, closed and open hi-hat), or its own note.
5. **Swing**: **Baked in** moves the off-beat steps as Swing plays them; **Straight** leaves
   every step on the grid.
6. Click **Export** (or press Enter). If the file exists, the button says **Replace**. **Cancel**
   or **Escape** closes the panel.

The file is what Drumany plays, straight from the grid: Velocity Accent on accented steps (and
the step's own velocity), each step's note length, ratchets as separate short notes, rows of their own length written out
in full, each pattern's Rate and the Length knob. Humanize, Drift and Chaos are not included, and
muted rows (or rows that aren't soloed) are left out. The shown pattern is exported for as many
whole bars as it takes to play once. The file is 4/4 at 120 BPM; programs that import it at
another tempo keep the same bars. With the rows' notes every row is on its own MIDI channel (**Ch**);
in General MIDI everything is on channel 10, General MIDI's drum channel.

The file also says it is a Drumany export: which version wrote it, which notes it uses, and
every row's note, accent note, channel and name (in text events, which other programs ignore). So
it can be imported again: at Rate 1/16 with Swing straight, **Import** with **Auto** gives back the
same rows (names, notes, accent notes and channels) and the same steps, ratchets, velocities and note lengths, whether the
file uses the rows' notes or General MIDI. (Note lengths come back exactly with Swing baked in
too; a long note that met the next hit comes back as long as it played.) The pattern comes back in whole bars, with rows of their
own length written out; a row accent comes back as the loud velocity it played. Import an A–H
file with **Split across patterns** and 2 bars from bar 1.

In General MIDI, two rows of the same drum keep apart where General MIDI has two notes for it:
a second snare plays Electric Snare (40), a second kick Bass Drum 2 (35), a second crash
Crash 2, a second ride Ride 2.

### Dragging to Bitwig (Linux and Windows)

On Linux and Windows you can skip the file and drag a pattern straight into Bitwig:

- Press a pattern button **A–H** and drag it out of Drumany's window onto Bitwig's timeline or a
  launcher slot. Let go, and Bitwig makes a MIDI clip of that pattern.
- To get all eight patterns, drag the grip **A–H** at the top of the PATTERN panel instead:
  one clip with A–H in turn, two bars each, as **A–H** in the export panel.

The drag only starts when the mouse has moved a little with the button down, so a plain click on
A–H still shows the pattern, as always. While you drag, the cursor shows whether the place under
it takes the clip.

The clip has what **Export** writes with **As the rows** and Swing **Baked in**: the rows' notes,
each row on its own channel, Humanize, Drift and Chaos left out. Drumany writes it as a file
named after the pattern ("Drumany A.mid", "Drumany A–H.mid") in a folder for temporary files, and
deletes old ones from there itself.

**Turn Drumany off to hear only the clip.** A clip on Drumany's own track goes through Drumany,
and Drumany keeps playing too, so every note is heard twice. The status line says so after a
drag. Click **⏻** at the top left of the PATTERN panel (or Bitwig's on/off button for the
device): switched off, Drumany ends the notes it is playing, plays nothing more of its own and
lets the clip's notes through, whatever **Pass through** says. Turn it on again to play from
Drumany.

On macOS dragging out isn't there yet: the pattern buttons are only buttons, and **Export**
saves the file.

---

## 10 Drumany Helper

With [Drumany Helper](#the-drumany-helper-script-optional-recommended) installed, Drumany can ask
Bitwig for the pad names of the Drum Machine on the **selected track** (the first instrument on
it, pads from C1 up). Select the drum track in Bitwig first.

### Get pad names

Every row whose note has a pad gets that pad's name, and rows stay where they are. As with Match by name (rules 3–5 below), an empty row with no pad is cleared, a row with steps but no pad is kept in red, and free rows get the kit's other pads. Use it when your rows already play the right pads and you only want to see what they are.

### Match by name

Makes the rows mirror the kit, keeping your beat:

1. A row whose name matches a pad keeps its steps and gets the pad's note and name. Similar names match too: "Kick", "BD" and "Bass Drum" are the same drum; so are "HH Closed" and "Closed Hat". Rim, rimshot, side stick and cross stick are one drum, and clap another: a "Side Stick" row never takes a clap pad.
2. Several rows on the same pad: empty rows are removed, the others are merged into the first (all their steps, the loudest velocity, the most ratchets). Only rows whose names mean the same drum share a pad: the same name, or another plain name for it ("Kick", "BD", "Bass Drum"). "Snare 2" or "Electric Snare" is a snare of its own: it takes another snare pad, or none. A row is never merged because of its note.
3. A row with no pad is removed if it is empty. If it has steps it stays, with its name in red,
   so you never lose a part of your beat. If its note is one of the kit's pads (a GM import's
   Side Stick on E1, where your kit has its clap), it moves to a note no pad uses, so it doesn't
   play another drum; the status tooltip shows where. Give it a note or a name the kit has.
4. Free rows get the kit's other pads.
5. The remaining rows are empty ("–").

The rows are then sorted by note, the red rows after them and the empty ones last. Steps move with their rows in all patterns.

The status line tells you what happened ("From track: Drums – 9 matched, 3 new from kit");
hover over it for the full list. **Undo** (the ↶ arrow before Copy in the PATTERN panel) puts everything back
as it was.

### The kit's name is left out

Many kits put their own name in every pad: "Kick Berlin 512 Hard", "Hi-Hat Berlin 512 Closed", "Hi-Hat Berlin 512 Open". Drumany finds words that (nearly) every pad has and leaves them out of the row names, so you get "Kick Hard", "Hi-Hat Closed" and "Hi-Hat Open", which you can tell apart at a glance. Words that name a drum are never left out, and a name that would become empty stays whole. The status tooltip shows the kit name that was left out, and the full pad names.

### Accent pads

A pad named "*name* Acc", "*name* Accent" or "*name* Acc." (as in Bitwig's 808 kits: "BD" and
"BD Acc") gets no row of its own. It becomes the **accent note** of the row for "*name*": on
accented steps, that row plays the accent sample. See the [808 recipe](#808-accents-with-acc-pads).

---

## 11 Groove

All knobs: **drag** up/down (hold **Shift** for fine steps), **scroll** the mouse wheel, or
**double-click** to reset.

| Knob | Range | What it does, and why |
|------|-------|------------------------|
| **Length** | 1–32 steps | A *cap* on every pattern's length: each pattern plays its own length or this, whichever is shorter (rows of their own length too). 32 means no cap. Why: shorten all patterns at once, live, or make odd-length loops (see the recipes). |
| **Rate** | 1/1 1/2 1/4 1/8 1/8T 1/16 1/16T 1/32 1/32T | Step length for the patterns set to Follow, as a note value: 1/16 = 16ths (the default), 1/8T = 8th triplets, 1/32 = 32nds, and so on (see [Rate per pattern](#rate-per-pattern)). A change starts at the next bar. |
| **Velocity** | 1–127 | Velocity Normal: the velocity of ordinary steps. |
| **Accent** | 1–127 | Velocity Accent: the velocity of accented steps. |
| **Swing** | 50–75 % | Delays every second step. 50 % is straight, 66.7 % a triplet feel, 75 % a dotted feel. It follows the steps at any Rate (except 1/1, a step per bar, which doesn't swing). |
| **Gate** | 5–100 % | Every note's length, in percent of a step: 90 % is how Drumany has always played; lower makes every note shorter and tighter. It scales the steps' own note lengths (**G**) the same way: at 45 % a step set to 200 % plays 100 %. In drum and synth mode alike. |
| **Humanize** | 0–100 % | Small random differences per hit: velocity up to ±20, and up to 15 ms later. Never early, so the beat doesn't rush. |
| **Drift** | 0–100 % | A slow, shared wave over about two bars: velocity up to ±25 and up to 15 ms later. Feels like a drummer pushing and relaxing, where Humanize feels like small hand differences. |
| **Chaos** | 0–100 % | Leaves out up to 30 % of the steps and adds ghost notes (soft hits, velocity 30–50) on up to 15 % of the empty steps of the snare and hi-hat rows. Accented steps are never left out. |
| **Seed** | 0–999 | The dice for Humanize, Drift and Chaos. The same Seed always plays the same way, so a take you like stays like that. Try another number for another performance. |

**Which rows get ghost notes?** The ones whose name is a snare or a hi-hat, the same families
as the colour strips: snare, clap, rim and side stick rows are snares; "HH", "Hat" and
"Hi-Hat" rows are hi-hats. Wherever those rows are, after a Match by name too. Only when no row
has such a name do rows 2 and 3 get them.

---

## 12 Synth mode

![Synth mode](images/synth.png)

Drumany can play a bass line or a melody too. **Drums / Synth**, at the top right of the
PATTERN panel (left of **?**), switches the mode for this Drumany; it is saved with your project.
Drum mode is everything this manual describes elsewhere, exactly as it always was.

In synth mode the rows are notes:

- Each row shows a **piano key** (white or black) and the note's name (C3, D#3) instead of a
  drum name. Like a piano roll, the highest note is at the top. The name column is narrower
  than in drum mode, so the steps get more room.
- **The scale**, at the left of the GRID title strip, fills the 16 rows: the **root** note
  (**−** and **+** move it a semitone; it is the lowest row) and the **scale**: Chromatic, Major,
  Minor, Dorian, Pentatonic major, Pentatonic minor or Blues (**−** and **+** go through them).
  The rows hold the scale from the root up: in C major the bottom row is C, the next D, E and so
  on, over two octaves.
- **Oct −** and **Oct +** move every row an octave down or up, notes you set by hand too.
- Each row's **Note** box is still there, to change a single note. A new root or scale fills the
  rows again.
- The drum things are hidden: **Get pad names**, **Match by name**, the **Acc** column (accent
  notes) and the family colours. Lit steps all have the same colour. Every row plays, named or
  not, and Chaos adds no ghost notes.

Everything else works as in drum mode: steps and accents, ratchets, velocity and note length
per step (**V** and **G**: note length matters to most synths, see
[Note length per step](#note-length-per-step-gate)), patterns A–H, MIDI control, Export and
dragging out, Undo.

**Switching** changes only the rows' notes, never the patterns: Synth fills the rows from its
scale, and Drums gives the rows back the notes they had in drum mode. A switch is one step in
[Undo](#undo-and-redo), like each change of the root, scale or octave.

**Importing** in synth mode takes the file's notes as they are: no General MIDI mapping and no
guessing, one row per note (the 16 most used), the highest at the top. Rows left over go on down
by semitones. **Match to kit** isn't there.

Put Drumany on an instrument track in front of a synth, as you would in front of a Drum Machine.

---

## 13 Recipes

### Seven-step shuffle

A loop that is never quite the same twice.

1. Set the **Length** knob to **7**.
2. Set **Swing** to **66 %**.

Swing delays every second step of the song, but the pattern repeats every seven steps, so each time round the swung steps fall on different hits. The result limps and rolls in a way that grooves against the bar.

### Polymeter: Kick 16, HH 12, Rim 7

1. Program a kick on a 16-step pattern.
2. On the hi-hat row, **Shift+click** step 12. On the rim row, **Shift+click** step 7.
3. Fill in a few steps in each.

The three rows go in and out of phase and only line up again after 21 bars. Three short
patterns, a long evolving groove. Add a little **Drift** to make it breathe.

### 808 accents with Acc pads

1. Load an 808 kit with accent pads ("BD" and "BD Acc", "SD" and "SD Acc", …) in the Drum Machine.
2. Select the track and click **Match by name**. The accent pads become the **Acc** notes of
   their rows.
3. Click steps in the **Accent** lane for accents on the whole kit, or **Ctrl+click** (**⌘+click** on
   macOS) single steps for one drum only.

The accented hits now play the real accent samples, as on the original machine, and louder too.

### Double time in one segment

Let a section of the song run at double speed, without a second device.

1. Copy pattern **A** to **B**, then set B's **Rate** to **1/32** (with A at 1/16).
2. Turn on **MIDI control**, choose **Latch** and **Bar**.
3. In a note clip on the drum track, put a C-2 note where the song starts (pattern A), a C#-2 note where the double-time part starts (B), and a C-2 note where it ends.

Drumany switches at the bar starts, and B plays twice as fast for exactly that part. The same
trick works with 1/8 for a half-time breakdown, or 1/16T for a triplet bar.

---

## 14 Tips & troubleshooting

- **After updating Drumany, restart Bitwig.** Bitwig keeps a loaded plugin in memory, so the new version only loads after a restart.
- **A preset doesn't reload?** Bitwig doesn't load a preset again that the device is already
  marked with. Load a different preset, then the one you want.
- **"No reply" from Get pad names or Match by name.** Drumany Helper must be added in Bitwig under *Settings → Controllers* (see [Installation](#the-drumany-helper-script-optional-recommended)). The script file alone is not enough.
- **"No track selected" or "no Drum Machine".** Select the drum track in Bitwig. The Drum Machine must be the first instrument on that track.
- **No sound.** Drumany only plays while the transport runs, or in **Free** with **Run** on, or in **Note** while a key is held or kept by **Hold** (a row's **▶** excepted). Check that it sits *before* the Drum Machine, and that no rows are muted or other rows soloed.
- **No difference when you change velocity?** Check the drum sound itself: many kits have low
  velocity sensitivity (e.g. "Vel Sens." on Bitwig's drum devices, or the velocity amount in a
  Sampler). Drumany sends the right velocity – the sound decides how much it reacts.
- **Every note twice?** A clip on the track (one you dragged out, say) and Drumany both play.
  Turn Drumany off with **⏻** to hear only the clip (see
  [Dragging to Bitwig](#dragging-to-bitwig-linux-and-windows)).
- **The wrong drums play.** The rows' notes don't match the kit: use **Match by name**, or set
  each row's **Note**.
- **A row name is red.** Your kit has no pad for that row, but it has steps, so Drumany kept it.
  Give it a note or a name that is in the kit.
- **An import changed the other patterns' sounds.** The rows are shared by all patterns. Use
  **Undo** right away, or import into a new Drumany.
- **Pattern clicks don't switch the pattern.** Auto-Advance or MIDI control is on: they decide
  what plays, and a click only shows the pattern.
- **Windows: a dropped `.mid` file does nothing.** Drag it from Explorer on the same computer.
  In a virtual machine, a file dragged in from the host often never arrives (the virtual
  machine's drag and drop doesn't hand it over): copy it into the virtual machine first. To see
  what happens, create an empty file `drumany-drop.log` in `%TEMP%` (type `%TEMP%` in
  Explorer's address bar), try again and look in the file; delete it to stop the log. Please
  attach it to a [GitHub issue](https://github.com/Zebaztian2525/drumany/issues).

---

## 15 Quick reference

| Where | Action | Does |
|-------|--------|------|
| Step | Click | Step on/off |
| Step | Drag | Draw or erase (the first step decides), across rows too |
| Draw 1 · 2 · 3 · 4 (GRID) | Click | A drawing drag lights every step, or every 2nd, 3rd or 4th from where it starts |
| Step | Ctrl+click / Ctrl+drag (⌘+click / ⌘+drag on macOS) | The row's own accent (turns the step on) |
| Step | Shift+click | The row ends on this step (row length) |
| Step | Right-click | Ratchets 1 → 2 → 3 → 4 → 1 |
| Accent lane | Click / drag | Accent on/off for the whole step |
| Row name | Double-click | Rename (Enter keeps, Escape cancels) |
| Row name | Hover | The whole name, when it ends in "…" |
| Row name | Right-click | Row menu: copy, paste, move, fill or clear the row's steps (shown pattern) |
| Save (MIDI) | Click | Save the shown pattern under a name (Enter saves, Escape cancels) |
| Name box (MIDI) | Click | The saved patterns: click one to load it |
| ◀ ▶ (MIDI) | Click | Load the saved pattern before / after, at the next bar if it plays |
| Star (MIDI) | Click | Make the pattern in the name box a favorite, or not |
| Column headings, or Columns | Right-click / Click | Choose the columns shown (M and S always stay) |
| M / S | Click | Mute / solo the row (all patterns) |
| V | Click | Open/close the row's velocity lane |
| ▶ | Click | Play the row's note once (stopped or muted too) |
| Velocity lane | Click / drag | Set the step's velocity; a drag draws freely across the bars |
| Velocity lane | Ctrl+drag (⌘+drag on macOS) | A straight line; set along it on release |
| Velocity lane | Double-click | Back to Velocity Normal |
| Velocity lane, bottom edge | Drag | Make the lane higher or lower (remembered) |
| G | Click | Open or close the row's note length lane |
| Note length lane | Click / drag | Set the step's note length (5 % – 8 steps); a drag draws freely |
| Note length lane | Ctrl+drag (⌘+drag on macOS) | A straight line; set on release |
| Note length lane | Double-click | Back to the default (90 %) |
| Note box | Scroll / drag | Change the row's note |
| Note box | Double-click | Back to the row's default note |
| Acc box | Scroll / drag | Set the accent note |
| Acc box | Double-click | No accent note |
| L box | Scroll / drag | Set the row length |
| L box | Double-click | Follow the pattern's length ("–") |
| Ch box | Scroll / drag | Set the row's MIDI channel (1–16) |
| Ch box | Double-click | Channel 1 |
| Drums / Synth, PATTERN panel | Click | Drum mode or synth mode (see [Synth mode](#12-synth-mode)) |
| Root − / +, GRID strip (Synth) | Click | The scale's root a semitone down or up; the rows filled again |
| Scale − / +, GRID strip (Synth) | Click | The previous or next scale; the rows filled again |
| Oct − / Oct + (Synth) | Click | Every row an octave down or up |
| ⏻, PATTERN panel | Click | Drumany on/off (Bitwig's on/off for the device); off, notes pass through |
| A–H | Click | Show the pattern (and queue it, without Auto-Advance or MIDI control) |
| A–H (Linux, Windows) | Drag onto Bitwig | A MIDI clip of the pattern |
| Grip A–H, PATTERN panel (Linux, Windows) | Drag onto Bitwig | One MIDI clip of A–H, 2 bars each |
| Transport / Free / Note, PATTERN panel | Click | Play with Bitwig's transport only, also on its own with Run, or while a MIDI note is held |
| Run / Stop, PATTERN panel (Free) | Click | Start from step 1 or stop, while Bitwig is stopped |
| Hold, PATTERN panel (Note) | Click | Keep playing after the key is let go; off stops |
| Sync, PATTERN panel (Note, Synth) | Click | Start and play on Bitwig's grid |
| Reset, PATTERN panel | Click | The playing pattern starts over from step 1 at the next step |
| Length / Rate / Bars / Start note / Reset note | − / +, scroll, or drag up/down on the value (Shift: slower) | Change the value |
| Length / Rate / Bars / Start note / Reset note | Double-click the value | Type a value (Enter keeps it, Esc cancels) |
| Knob | Drag (Shift: fine) / scroll | Change the value |
| Knob | Double-click | Reset to default |
| Window | Drag a `.mid` file onto it | Open it in the import panel, chosen and previewed |
| Import browser | Click / double-click a file | Preview / import right away |
| Import browser | Star | Favorite on/off |
| Import browser | Favorites | All favorites, from every folder |
| Favorites | × | Remove a favorite whose file is gone |
| Import / export panel | Escape | Close |
| Export panel | Click a file | Use its name |
| Export panel | Enter | Export |
| Status line | Hover | Details of the last Get/Match |
| Undo / Redo arrows (↶ ↷) | Click | Take back / bring back the last change (hover: which) |
| Window | Ctrl+Z / Ctrl+Shift+Z or Ctrl+Y (⌘ on macOS) | Undo / Redo, if the window gets the keys |
| ? | Click | Help tips on / off (for every Drumany) |
| Colours (GRID) | Click | Open / close the colours panel: family colours on lit steps, own colours per family (for every Drumany) |
| EN / SV | Click | Language (for every Drumany) |
| Window corner | Drag | Resize |
| Window corner | Double-click | The normal size |
