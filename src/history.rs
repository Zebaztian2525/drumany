//! Undo / Redo for everything edited in the window: steps, accents, ratchets, velocities, row
//! names, notes, accent notes and lengths, mute and solo, each pattern's length, Rate, bars and
//! chain, Copy/Paste/Clear, MIDI import (with its match to the kit), Get pad names and Match by
//! name.
//!
//! Not the Bitwig parameters (the GROOVE knobs: Bitwig's own undo has those), nor which pattern
//! is shown or playing, nor the MIDI settings.
//!
//! How: every frame starts with a [`Snapshot`] of all rows and patterns, and ends by comparing.
//! A change is one step in the history, with the snapshot from before it. While the mouse button
//! is down the frame's snapshot stays the one from the press, so a whole drag is one step; turns
//! of the mouse wheel on one control follow each other closely enough to be one step too. An
//! action can name itself ([`label`]) where the change alone wouldn't say ("Import Groove
//! 09.mid"); otherwise the name comes from what changed.
//!
//! GUI thread only, memory only (not in the plugin state). Undo and Redo write back through the
//! same atomics the editor uses, so the audio thread never waits.

use crate::i18n::t;
use crate::pattern::{Pattern, NUM_PATTERNS, NUM_ROWS, PATTERN_NAMES};
use crate::state::SlotState;
use std::cell::RefCell;
use std::collections::VecDeque;

/// Steps kept.
pub const MAX_STEPS: usize = 100;
/// Mouse-wheel changes this close together (seconds) on the same thing are one step.
const WHEEL_JOIN_SECONDS: f64 = 1.0;

/// Every row and pattern, as far as the history goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    notes: [u8; NUM_ROWS],
    names: [String; NUM_ROWS],
    accent_notes: [Option<u8>; NUM_ROWS],
    channels: [u8; NUM_ROWS],
    mute: u16,
    solo: u16,
    slots: [SlotState; NUM_PATTERNS],
    /// Drum or synth mode, its root and scale.
    synth: crate::pattern::SynthState,
}

impl Snapshot {
    pub fn of(pattern: &Pattern) -> Self {
        Self {
            notes: pattern.notes(),
            names: pattern.names(),
            accent_notes: pattern.accent_notes(),
            channels: pattern.channels(),
            mute: pattern.mute_mask(),
            solo: pattern.solo_mask(),
            slots: std::array::from_fn(|p| pattern.slot(p).snapshot()),
            synth: pattern.synth_state(),
        }
    }

    fn write_to(&self, pattern: &Pattern) {
        pattern.set_synth_state(&self.synth);
        pattern.set_rows(&self.notes, &self.names);
        pattern.set_accent_notes(&self.accent_notes);
        pattern.set_channels(&self.channels);
        pattern.set_masks(self.mute, self.solo);
        for (p, slot) in self.slots.iter().enumerate() {
            pattern.slot(p).set(slot);
        }
    }
}

struct Entry {
    label: String,
    /// What Undo (or Redo) puts back.
    state: Snapshot,
}

/// The history, in the editor's GUI state.
#[derive(Default)]
pub struct History {
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
    /// The rows and patterns as the frame (or the drag) began.
    base: Option<Snapshot>,
    /// The mouse button went down in an earlier frame and is still down.
    dragging: bool,
    /// The last step came from the mouse wheel: when, so the next turn can join it.
    wheel_at: Option<f64>,
}

/// What happened in a frame, from its input.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInput {
    /// The primary button is down at the end of the frame.
    pub pointer_down: bool,
    /// The mouse wheel turned.
    pub wheel: bool,
    pub time: f64,
}

thread_local! {
    /// The name the frame's action gave itself, and whether it belongs with the step before it.
    static LABEL: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
}

/// Name this frame's change ("Paste A", "Import Groove 09.mid"). GUI thread.
pub fn label(text: String) {
    LABEL.with(|label| *label.borrow_mut() = Some((text, false)));
}

/// This frame's change finishes the last step (the match to the kit after an import): it joins
/// that step rather than making one of its own.
pub fn join_last() {
    LABEL.with(|label| {
        let mut label = label.borrow_mut();
        if label.is_none() {
            *label = Some((String::new(), true));
        }
    });
}

fn take_label() -> Option<(String, bool)> {
    LABEL.with(|label| label.borrow_mut().take())
}

impl History {
    /// At the start of a frame, before anything is drawn.
    pub fn begin(&mut self, pattern: &Pattern) {
        if !self.dragging || self.base.is_none() {
            self.base = Some(Snapshot::of(pattern));
        }
        take_label();
    }

    /// At the end of a frame: a change since [`Self::begin`] (or the press) is a step, once the
    /// button is up.
    pub fn end(&mut self, pattern: &Pattern, input: FrameInput) {
        self.dragging = input.pointer_down;
        if input.pointer_down {
            return;
        }
        let Some(before) = self.base.take() else {
            return;
        };
        let label = take_label();
        let after = Snapshot::of(pattern);
        if after == before {
            return;
        }
        let (text, join) = label.unwrap_or_else(|| (describe(&before, &after), false));
        // A wheel turn soon after the last one, on the same thing: the same step.
        let wheel_join = input.wheel
            && self.redo.is_empty()
            && self
                .wheel_at
                .is_some_and(|at| input.time - at < WHEEL_JOIN_SECONDS)
            && self.undo.back().is_some_and(|last| last.label == text);
        self.wheel_at = input.wheel.then_some(input.time);
        self.redo.clear();
        if (join || wheel_join) && !self.undo.is_empty() {
            return;
        }
        self.undo.push_back(Entry {
            label: text,
            state: before,
        });
        while self.undo.len() > MAX_STEPS {
            self.undo.pop_front();
        }
    }

    /// What Undo would undo.
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.back().map(|entry| entry.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|entry| entry.label.as_str())
    }

    pub fn undo(&mut self, pattern: &Pattern) {
        if let Some(entry) = self.undo.pop_back() {
            self.redo.push(Self::swap(pattern, entry));
        }
    }

    pub fn redo(&mut self, pattern: &Pattern) {
        if let Some(entry) = self.redo.pop() {
            self.undo.push_back(Self::swap(pattern, entry));
        }
        self.wheel_at = None;
    }

    /// Put `entry`'s state back; the entry for going the other way.
    fn swap(pattern: &Pattern, entry: Entry) -> Entry {
        let now = Snapshot::of(pattern);
        entry.state.write_to(pattern);
        Entry {
            label: entry.label,
            state: now,
        }
    }

    /// After Undo or Redo in a frame: that change isn't a new step.
    pub fn rebase(&mut self, pattern: &Pattern) {
        self.base = Some(Snapshot::of(pattern));
        self.wheel_at = None;
    }

    #[cfg(test)]
    pub fn len(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }
}

/// One kind of change: copies its fields from the state after into a state before, and names
/// the change.
type Kind<'a> = (&'a dyn Fn(&mut SlotState), fn(&str) -> String);

/// A name for the change from `before` to `after`, from what changed.
fn describe(before: &Snapshot, after: &Snapshot) -> String {
    let t = t();
    let changed_rows = |of: &dyn Fn(&Snapshot, usize) -> bool| -> Vec<usize> {
        (0..NUM_ROWS)
            .filter(|&row| of(before, row) != of(after, row))
            .collect()
    };
    let name = |row: usize| {
        let name = if after.names[row].is_empty() {
            &before.names[row]
        } else {
            &after.names[row]
        };
        if name.is_empty() {
            format!("{}", row + 1)
        } else {
            name.clone()
        }
    };
    let rows_same = before.notes == after.notes
        && before.names == after.names
        && before.accent_notes == after.accent_notes
        && before.channels == after.channels;
    let masks_same = before.mute == after.mute && before.solo == after.solo;
    let slots: Vec<usize> = (0..NUM_PATTERNS)
        .filter(|&p| before.slots[p] != after.slots[p])
        .collect();

    if slots.is_empty() && rows_same && before.solo == after.solo {
        let rows = changed_rows(&|s, row| s.mute & (1 << row) != 0);
        if let [row] = rows.as_slice() {
            return (t.undo_mute)(&name(*row));
        }
    }
    if slots.is_empty() && rows_same && before.mute == after.mute {
        let rows = changed_rows(&|s, row| s.solo & (1 << row) != 0);
        if let [row] = rows.as_slice() {
            return (t.undo_solo)(&name(*row));
        }
    }
    if slots.is_empty() && masks_same {
        let renamed: Vec<usize> = (0..NUM_ROWS)
            .filter(|&row| before.names[row] != after.names[row])
            .collect();
        let renoted: Vec<usize> = (0..NUM_ROWS)
            .filter(|&row| before.notes[row] != after.notes[row])
            .collect();
        let accented: Vec<usize> = (0..NUM_ROWS)
            .filter(|&row| before.accent_notes[row] != after.accent_notes[row])
            .collect();
        let rechanneled: Vec<usize> = (0..NUM_ROWS)
            .filter(|&row| before.channels[row] != after.channels[row])
            .collect();
        match (
            renamed.as_slice(),
            renoted.as_slice(),
            accented.as_slice(),
            rechanneled.as_slice(),
        ) {
            ([row], [], [], []) => return (t.undo_name)(&name(*row)),
            ([], [row], [], []) => return (t.undo_note)(&name(*row)),
            ([], [], [row], []) => return (t.undo_accent_note)(&name(*row)),
            ([], [], [], [row]) => return (t.undo_channel)(&name(*row)),
            _ => {}
        }
    }
    if let ([p], true, true) = (slots.as_slice(), rows_same, masks_same) {
        let (a, b) = (&before.slots[*p], &after.slots[*p]);
        let letter = PATTERN_NAMES[*p];
        let row_lengths: Vec<usize> = (0..NUM_ROWS)
            .filter(|&row| a.row_lengths[row] != b.row_lengths[row])
            .collect();
        let only = |same: SlotState| same == *b;
        if let [row] = row_lengths.as_slice() {
            let mut same = a.clone();
            same.row_lengths = b.row_lengths;
            if only(same) {
                return (t.undo_row_length)(&name(*row));
            }
        }
        let single = |set: &dyn Fn(&mut SlotState)| {
            let mut same = a.clone();
            set(&mut same);
            only(same)
        };
        let kinds: [Kind; 9] = [
            (&|s| s.length = b.length, t.undo_length),
            (&|s| s.rate = b.rate, t.undo_rate),
            (&|s| s.bars = b.bars, t.undo_bars),
            (&|s| s.in_chain = b.in_chain, t.undo_in_chain),
            (&|s| s.velocities = b.velocities, t.undo_velocity),
            (&|s| s.gates = b.gates, t.undo_gate),
            (&|s| s.ratchets = b.ratchets, t.undo_ratchets),
            (
                &|s| {
                    s.accent = b.accent;
                    s.row_accents = b.row_accents;
                },
                t.undo_accents,
            ),
            (
                &|s| {
                    // Steps, and what goes with them: an accent set or cleared with its step.
                    s.steps = b.steps;
                    s.row_accents = b.row_accents;
                    s.velocities = b.velocities;
                    s.gates = b.gates;
                    s.ratchets = b.ratchets;
                },
                t.undo_steps,
            ),
        ];
        for (set, text) in kinds {
            if single(set) {
                return text(letter);
            }
        }
        return (t.undo_pattern)(letter);
    }
    if !slots.is_empty() && rows_same && masks_same {
        return t.undo_patterns.into();
    }
    t.undo_rows.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: FrameInput = FrameInput {
        pointer_down: false,
        wheel: false,
        time: 0.0,
    };

    /// One frame in which `change` happens.
    fn frame(history: &mut History, pattern: &Pattern, input: FrameInput, change: impl FnOnce()) {
        history.begin(pattern);
        change();
        history.end(pattern, input);
    }

    #[test]
    fn a_change_is_a_step_and_undo_redo_go_back_and_forth() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let pattern = Pattern::default();
        let mut history = History::default();
        let before = Snapshot::of(&pattern);
        frame(&mut history, &pattern, UP, || {
            pattern.slot(0).set_step(5, 3, true)
        });
        let after = Snapshot::of(&pattern);
        assert_eq!(history.undo_label(), Some("Steps A"));
        // A frame with no change: no step.
        frame(&mut history, &pattern, UP, || {});
        assert_eq!(history.len(), (1, 0));

        history.undo(&pattern);
        assert_eq!(Snapshot::of(&pattern), before);
        assert_eq!(
            (history.undo_label(), history.redo_label()),
            (None, Some("Steps A"))
        );
        history.redo(&pattern);
        assert_eq!(Snapshot::of(&pattern), after);
        history.undo(&pattern);

        // Something new after Undo: nothing to redo any more.
        frame(&mut history, &pattern, UP, || pattern.set_muted(2, true));
        assert_eq!(history.redo_label(), None);
        assert_eq!(history.undo_label(), Some("Mute: HH Closed"));
    }

    #[test]
    fn a_drag_is_one_step() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let pattern = Pattern::default();
        let mut history = History::default();
        let down = FrameInput {
            pointer_down: true,
            ..UP
        };
        let before = Snapshot::of(&pattern);
        for step in 0..6 {
            frame(&mut history, &pattern, down, || {
                pattern.slot(0).set_step(7, step, true)
            });
            assert_eq!(history.len(), (0, 0), "nothing while the button is down");
        }
        frame(&mut history, &pattern, UP, || {
            pattern.slot(0).set_step(7, 6, true)
        });
        assert_eq!(history.len(), (1, 0));
        history.undo(&pattern);
        assert_eq!(Snapshot::of(&pattern), before);
    }

    #[test]
    fn wheel_turns_close_together_are_one_step() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let pattern = Pattern::default();
        let mut history = History::default();
        let wheel = |time| FrameInput {
            wheel: true,
            time,
            ..UP
        };
        let before = Snapshot::of(&pattern);
        for (i, time) in [0.0, 0.2, 0.5, 0.9].into_iter().enumerate() {
            frame(&mut history, &pattern, wheel(time), || {
                pattern.set_note(0, 40 + i as u8)
            });
        }
        assert_eq!(history.len(), (1, 0));
        assert_eq!(history.undo_label(), Some("Note: Kick"));
        // A pause: a new step.
        frame(&mut history, &pattern, wheel(3.0), || {
            pattern.set_note(0, 50)
        });
        assert_eq!(history.len(), (2, 0));
        history.undo(&pattern);
        history.undo(&pattern);
        assert_eq!(Snapshot::of(&pattern), before);
    }

    #[test]
    fn at_most_100_steps() {
        let pattern = Pattern::default();
        let mut history = History::default();
        for step in 0..120 {
            frame(&mut history, &pattern, UP, || {
                pattern.slot(step / 32).set_step(9, step % 32, true)
            });
        }
        assert_eq!(history.len(), (MAX_STEPS, 0));
        for _ in 0..MAX_STEPS {
            history.undo(&pattern);
        }
        // Back to the state after the first 20 steps: the oldest went.
        assert_eq!(pattern.slot(0).row_steps(9), (1 << 20) - 1);
        assert_eq!(history.undo_label(), None);
        assert_eq!(history.len(), (0, MAX_STEPS));
    }

    #[test]
    fn a_named_action_and_one_that_joins_it() {
        let pattern = Pattern::default();
        let mut history = History::default();
        let before = Snapshot::of(&pattern);
        frame(&mut history, &pattern, UP, || {
            pattern.slot(0).clear();
            label("Import Groove 09.mid".into());
        });
        frame(&mut history, &pattern, UP, || {
            pattern.set_note(0, 60);
            join_last();
        });
        assert_eq!(history.len(), (1, 0));
        assert_eq!(history.undo_label(), Some("Import Groove 09.mid"));
        history.undo(&pattern);
        assert_eq!(Snapshot::of(&pattern), before);
        // Undo isn't a step of its own.
        history.rebase(&pattern);
        history.end(&pattern, UP);
        assert_eq!(history.len(), (0, 1));
    }

    type Change = Box<dyn Fn(&Pattern)>;

    #[test]
    fn each_kind_of_change_has_its_name() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let cases: Vec<(&str, Change)> = vec![
            ("Steps B", Box::new(|p| p.slot(1).set_step(0, 2, true))),
            ("Accent A", Box::new(|p| p.slot(0).set_accent(3, true))),
            (
                "Accent A",
                Box::new(|p| p.slot(0).set_row_accent(0, 0, true)),
            ),
            ("Ratchets A", Box::new(|p| p.slot(0).set_ratchet(0, 0, 3))),
            (
                "Velocity A",
                Box::new(|p| p.slot(0).set_step_velocity(0, 0, 60)),
            ),
            ("Name: Kick 2", Box::new(|p| p.set_name(0, "Kick 2"))),
            ("Note: Snare", Box::new(|p| p.set_note(1, 50))),
            ("Acc: Snare", Box::new(|p| p.set_accent_note(1, Some(51)))),
            ("Ch: Snare", Box::new(|p| p.set_channel(1, 9))),
            ("L: HH Closed", Box::new(|p| p.slot(0).set_row_length(2, 7))),
            ("Rate C", Box::new(|p| p.slot(2).set_rate(Some(4)))),
            ("Length A", Box::new(|p| p.slot(0).set_length(12))),
            ("Bars D", Box::new(|p| p.slot(3).set_bars(8))),
            ("In chain E", Box::new(|p| p.slot(4).set_in_chain(true))),
            ("Mute: HH Open", Box::new(|p| p.set_muted(3, true))),
            ("Solo: Kick", Box::new(|p| p.set_soloed(0, true))),
            (
                "Pattern A",
                Box::new(|p| {
                    p.slot(0).set_length(8);
                    p.slot(0).set_step(0, 5, true);
                }),
            ),
            (
                "Patterns",
                Box::new(|p| {
                    p.slot(0).set_length(8);
                    p.slot(1).set_length(8);
                }),
            ),
            (
                "Rows",
                Box::new(|p| {
                    p.set_note(0, 40);
                    p.set_note(1, 41);
                }),
            ),
        ];
        for (expected, change) in cases {
            let pattern = Pattern::default();
            let mut history = History::default();
            let before = Snapshot::of(&pattern);
            frame(&mut history, &pattern, UP, || change(&pattern));
            assert_eq!(history.undo_label(), Some(expected));
            history.undo(&pattern);
            assert_eq!(Snapshot::of(&pattern), before, "{expected}");
            history.redo(&pattern);
            assert_ne!(Snapshot::of(&pattern), before, "{expected}");
        }
    }
}
