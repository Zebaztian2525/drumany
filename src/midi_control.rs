//! Switching patterns with MIDI notes (as in Groove Agent): eight notes in a row from a start
//! note play patterns A–H.
//!
//! - Gate: a pattern plays while its note is held; with several held the last pressed wins, and
//!   with none held it is silent.
//! - Latch: a note-on switches pattern; note-offs are ignored.
//! - A change takes effect at the next bar start, the next sixteenth, or right away
//!   ([`Quantize`]). The new pattern starts from its step 0 there.
//!
//! This module is the bookkeeping only: which notes are held, what should play, and where a
//! change takes effect. Positions are steps (see [`crate::rate`]), like the rest of the audio
//! thread; bar starts are the host's, from [`Bars`]. Allocation-free; the audio thread owns one
//! [`MidiControl`].

use crate::pattern::NUM_PATTERNS;
use crate::rate::Bars;

/// Highest start note, so that all eight control notes fit below 128.
pub const MAX_BASE_NOTE: u8 = 127 - (NUM_PATTERNS as u8 - 1);

/// Where a pattern change takes effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantize {
    /// At the next (host) bar start.
    Bar,
    /// At the next step (a sixteenth at Rate 1).
    Step,
    /// At the note's own sample.
    Direct,
}

impl Quantize {
    pub const ALL: [Quantize; 3] = [Quantize::Bar, Quantize::Step, Quantize::Direct];

    pub fn label(self) -> &'static str {
        match self {
            Quantize::Bar => crate::i18n::t().quantize_bar,
            Quantize::Step => crate::i18n::t().quantize_step,
            Quantize::Direct => crate::i18n::t().quantize_immediate,
        }
    }

    /// Name in the saved state.
    pub fn key(self) -> &'static str {
        match self {
            Quantize::Bar => "bar",
            Quantize::Step => "step",
            Quantize::Direct => "direct",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|q| q.key() == key)
    }

    pub fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => Quantize::Step,
            2 => Quantize::Direct,
            _ => Quantize::Bar,
        }
    }
}

/// Which pattern `note` controls, if it is one of the eight from `base_note`.
pub fn control_index(note: u8, base_note: u8) -> Option<usize> {
    let index = note.checked_sub(base_note)? as usize;
    (index < NUM_PATTERNS).then_some(index)
}

/// `note` as the reset note, kept clear of the eight control notes from `base_note`: one of
/// those becomes the first note after them, or before them when there is none after.
pub fn clear_of_control(note: u8, base_note: u8) -> u8 {
    if control_index(note, base_note).is_none() {
        return note;
    }
    let after = base_note + NUM_PATTERNS as u8;
    if after <= 127 {
        after
    } else {
        base_note - 1
    }
}

/// Where a change made at `pos` takes effect: the first boundary at or after `pos`. So a note on
/// a boundary, or just before it (a 1/32 note early, say), counts for that boundary. `late` is
/// how far after a boundary a note still counts as on it (a sample's worth: the host's position
/// and the note's sample offset can round differently).
pub fn switch_pos(pos: f64, quantize: Quantize, late: f64, bars: &Bars) -> f64 {
    match quantize {
        Quantize::Direct => pos,
        Quantize::Step => (pos - late).ceil(),
        Quantize::Bar => bars.next_bar_start(pos, late),
    }
}

/// A pattern change: what plays from `at` on. `None` is silence (Gate with no note held).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Switch {
    pub target: Option<usize>,
    pub at: f64,
}

/// The control notes' state.
#[derive(Clone, Debug)]
pub struct MidiControl {
    /// Per pattern: when its note was pressed (a counter, so the latest wins), 0 = not held.
    held: [u64; NUM_PATTERNS],
    presses: u64,
    /// Latch: the last note pressed.
    latched: Option<usize>,
    /// What plays now under MIDI control. `None`: silent.
    active: Option<usize>,
    /// A change waiting for its boundary.
    pending: Option<Switch>,
}

impl MidiControl {
    /// Starting with `active` playing (the pattern that played before MIDI control took over).
    pub fn new(active: Option<usize>) -> Self {
        Self {
            held: [0; NUM_PATTERNS],
            presses: 0,
            latched: None,
            active,
            pending: None,
        }
    }

    pub fn active(&self) -> Option<usize> {
        self.active
    }

    pub fn pending(&self) -> Option<Switch> {
        self.pending
    }

    pub fn note_on(&mut self, index: usize) {
        self.presses += 1;
        self.held[index] = self.presses;
        self.latched = Some(index);
    }

    pub fn note_off(&mut self, index: usize) {
        self.held[index] = 0;
    }

    /// The transport stopped: held notes are forgotten, nothing waits.
    pub fn stop(&mut self) {
        self.held = [0; NUM_PATTERNS];
        self.pending = None;
    }

    /// What should play now. Gate: the last pressed of the held notes, or silence. Latch: the
    /// last pressed note, or whatever already plays.
    pub fn desired(&self, latch: bool) -> Option<usize> {
        if latch {
            return self.latched.or(self.active);
        }
        (0..NUM_PATTERNS)
            .filter(|&p| self.held[p] != 0)
            .max_by_key(|&p| self.held[p])
    }

    /// After a note (or a settings change) at `pos`: plan a change if what should play differs
    /// from what plays or is already planned. Going back to what plays cancels the plan.
    pub fn reconcile(&mut self, latch: bool, quantize: Quantize, pos: f64, late: f64, bars: &Bars) {
        let want = self.desired(latch);
        let planned = self.pending.map_or(self.active, |p| p.target);
        if want == planned {
            return;
        }
        self.pending = if want == self.active {
            None
        } else {
            Some(Switch {
                target: want,
                at: switch_pos(pos, quantize, late, bars),
            })
        };
    }

    /// Move the waiting change's position (Rate changed: steps have another length from here).
    pub fn remap_pending(&mut self, remap: impl Fn(f64) -> f64) {
        if let Some(pending) = &mut self.pending {
            pending.at = remap(pending.at);
        }
    }

    /// Take the waiting change if it is due at or before `pos`.
    pub fn take_due(&mut self, pos: f64) -> Option<Switch> {
        let due = self.pending.filter(|p| p.at <= pos)?;
        self.pending = None;
        self.active = due.target;
        Some(due)
    }

    /// Make what should play play now, without waiting (the transport is stopped).
    pub fn settle(&mut self, latch: bool) -> Option<usize> {
        self.pending = None;
        self.active = self.desired(latch);
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATE: f64 = 1e-3;
    const BARS: Bars = Bars {
        bar: 0,
        step: 0,
        steps_per_bar: 16,
    };
    /// A 1/32 note, in steps: notes this early must still count for the boundary.
    pub const EARLY_TOLERANCE: f64 = 0.5;

    #[test]
    fn the_reset_note_keeps_clear_of_the_control_notes() {
        assert_eq!(clear_of_control(0, 0), 8);
        assert_eq!(clear_of_control(7, 0), 8);
        assert_eq!(clear_of_control(8, 0), 8);
        assert_eq!(clear_of_control(35, 36), 35);
        assert_eq!(clear_of_control(40, 36), 44);
        // No room after the highest start note: the note before it.
        assert_eq!(clear_of_control(125, MAX_BASE_NOTE), MAX_BASE_NOTE - 1);
    }

    #[test]
    fn control_notes_are_eight_from_the_start_note() {
        assert_eq!(control_index(0, 0), Some(0));
        assert_eq!(control_index(7, 0), Some(7));
        assert_eq!(control_index(8, 0), None);
        assert_eq!(control_index(35, 36), None);
        assert_eq!(control_index(39, 36), Some(3));
        assert_eq!(control_index(127, MAX_BASE_NOTE), Some(7));
    }

    #[test]
    fn bar_quantize_counts_notes_on_or_just_before_the_bar_start() {
        let q = Quantize::Bar;
        assert_eq!(switch_pos(32.0, q, LATE, &BARS), 32.0); // on
        assert_eq!(switch_pos(32.0 - EARLY_TOLERANCE, q, LATE, &BARS), 32.0); // a 1/32 early
        assert_eq!(switch_pos(32.0 - 0.1, q, LATE, &BARS), 32.0);
        assert_eq!(switch_pos(32.0 + LATE / 2.0, q, LATE, &BARS), 32.0); // a rounding late
        assert_eq!(switch_pos(32.25, q, LATE, &BARS), 48.0); // in the bar: next bar
        assert_eq!(switch_pos(20.0, q, LATE, &BARS), 32.0);
        assert_eq!(switch_pos(0.0, q, LATE, &BARS), 0.0);
    }

    #[test]
    fn step_quantize_and_direct() {
        assert_eq!(switch_pos(5.0, Quantize::Step, LATE, &BARS), 5.0);
        assert_eq!(
            switch_pos(5.0 - EARLY_TOLERANCE, Quantize::Step, LATE, &BARS),
            5.0
        );
        assert_eq!(switch_pos(5.2, Quantize::Step, LATE, &BARS), 6.0);
        assert_eq!(switch_pos(5.2, Quantize::Direct, LATE, &BARS), 5.2);
    }

    #[test]
    fn gate_plays_the_last_pressed_held_note_and_silence_without() {
        let mut midi = MidiControl::new(Some(0));
        assert_eq!(midi.desired(false), None);
        midi.note_on(2);
        midi.note_on(5);
        assert_eq!(midi.desired(false), Some(5));
        midi.note_off(5);
        assert_eq!(midi.desired(false), Some(2));
        midi.note_on(5);
        midi.note_on(2); // pressed again: latest
        assert_eq!(midi.desired(false), Some(2));
        midi.note_off(2);
        midi.note_off(5);
        assert_eq!(midi.desired(false), None);
    }

    #[test]
    fn latch_ignores_note_offs() {
        let mut midi = MidiControl::new(Some(0));
        assert_eq!(midi.desired(true), Some(0)); // nothing pressed: what plays
        midi.note_on(4);
        midi.note_off(4);
        assert_eq!(midi.desired(true), Some(4));
        midi.note_on(1);
        assert_eq!(midi.desired(true), Some(1));
    }

    #[test]
    fn changes_wait_for_their_boundary_and_can_be_taken_back() {
        let mut midi = MidiControl::new(Some(0));
        midi.note_on(3);
        midi.reconcile(false, Quantize::Bar, 20.5, LATE, &BARS);
        assert_eq!(
            midi.pending(),
            Some(Switch {
                target: Some(3),
                at: 32.0
            })
        );
        assert_eq!(midi.take_due(31.0), None);
        // Released before the bar: the change to 3 becomes a change to silence.
        midi.note_off(3);
        midi.reconcile(false, Quantize::Bar, 25.0, LATE, &BARS);
        assert_eq!(midi.pending().unwrap().target, None);
        // Latch the playing pattern again: nothing to do.
        midi.note_on(0);
        midi.reconcile(true, Quantize::Bar, 26.0, LATE, &BARS);
        assert_eq!(midi.pending(), None);
        assert_eq!(midi.active(), Some(0));

        midi.note_on(6);
        midi.reconcile(true, Quantize::Step, 26.3, LATE, &BARS);
        let due = midi.take_due(27.0).unwrap();
        assert_eq!(due.target, Some(6));
        assert_eq!(midi.active(), Some(6));
        assert_eq!(midi.pending(), None);
    }

    #[test]
    fn stop_forgets_held_notes() {
        let mut midi = MidiControl::new(None);
        midi.note_on(2);
        midi.reconcile(false, Quantize::Bar, 3.0, LATE, &BARS);
        midi.stop();
        assert_eq!(midi.pending(), None);
        assert_eq!(midi.settle(false), None);
        // Latch remembers the last pressed note across a stop.
        assert_eq!(midi.settle(true), Some(2));
    }

    #[test]
    fn quantize_keys_round_trip() {
        for q in Quantize::ALL {
            assert_eq!(Quantize::from_key(q.key()), Some(q));
            assert_eq!(Quantize::from_u8(q.to_u8()), q);
        }
        assert_eq!(Quantize::from_key("x"), None);
    }
}
