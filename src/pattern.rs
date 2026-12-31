//! Lock-free drum pattern model: eight patterns A–H ([`Slot`]) of 16 rows × 32 steps, each with
//! an accent lane, per-step ratchets (1–4 hits), per-step velocity and note length (gate), its
//! own length and its
//! Auto-Advance settings. Shared by all patterns: each row's MIDI note and name, and mute/solo.
//!
//! Everything the audio thread reads is stored in atomics so it can read the pattern while a GUI
//! (or the host restoring state) writes to it, without ever taking a lock. Row names are only
//! used by the GUI and live behind a lock the audio thread never touches.

use crate::midi_control::{clear_of_control, Quantize, MAX_BASE_NOTE};
use crate::play_mode::{PlayMode, Running};
use crate::state::{PatternState, SlotState};
use crate::synth::Scale;
use crate::theme::Family;
use nih_plug::params::persist::PersistentField;
use std::sync::atomic::{
    AtomicBool, AtomicI8, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering,
};
use std::sync::RwLock;

pub const NUM_ROWS: usize = 16;
pub const NUM_STEPS: usize = 32;
pub const MAX_RATCHET: u8 = 4;
pub const NUM_PATTERNS: usize = 8;
pub const PATTERN_NAMES: [&str; NUM_PATTERNS] = ["A", "B", "C", "D", "E", "F", "G", "H"];
pub const STEPS_PER_BAR: usize = 16;
/// A new or empty pattern's own length.
pub const DEFAULT_PATTERN_LENGTH: u8 = 16;
/// Auto-Advance bars per pattern.
pub const DEFAULT_BARS: u8 = 4;
pub const MAX_BARS: u8 = 64;
/// Longest row name, in characters.
pub const MAX_NAME_CHARS: usize = 32;
/// Stored for "no accent note".
const NO_ACCENT_NOTE: u8 = 255;
/// No reset note, in [`Pattern::reset_note`]'s atomic.
const NO_NOTE: u8 = 255;
/// The highest MIDI channel, counted from 0 (channel 16).
pub const MAX_CHANNEL: u8 = 15;
/// A step's own note length (gate), in percent of the time to the next hit on its row: the
/// shortest and longest. 0 is stored for "the default".
pub const MIN_GATE: u16 = 5;
pub const MAX_GATE: u16 = 800;
/// The default note length, in percent: what a step with no gate of its own plays (and what
/// every step played before gates).
pub const DEFAULT_GATE: u16 = 90;
/// A step's pan: −[`MAX_PAN`] (left) to [`MAX_PAN`] (right), 0 in the middle.
pub const MAX_PAN: i8 = 100;

/// Bitwig Drum Machine pads, starting at C1 (36).
pub const DEFAULT_NOTES: [u8; NUM_ROWS] = [
    36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51,
];

/// Default row names.
pub const DEFAULT_NAMES: [&str; NUM_ROWS] = [
    "Kick",
    "Snare",
    "HH Closed",
    "HH Open",
    "Pad 5",
    "Pad 6",
    "Pad 7",
    "Pad 8",
    "Pad 9",
    "Pad 10",
    "Pad 11",
    "Pad 12",
    "Pad 13",
    "Pad 14",
    "Pad 15",
    "Pad 16",
];

/// Pattern A of a new instance. Bit `n` = step `n`. One bar (steps 0–15); with A's default
/// length of 16 it repeats every bar.
pub const DEFAULT_STEPS: [u32; NUM_ROWS] = [
    0x1111, // Kick: 0, 4, 8, 12
    0x1010, // Snare: 4, 12
    0x5555, // HH Closed: every even step
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, // HH Open, Pad 5–16
];

/// Set or clear bit `index` of an atomic bit mask, lock-free.
macro_rules! set_bit {
    ($bits:expr, $index:expr, $on:expr) => {{
        let mask = 1 << $index;
        if $on {
            $bits.fetch_or(mask, Ordering::Relaxed);
        } else {
            $bits.fetch_and(!mask, Ordering::Relaxed);
        }
    }};
}

/// One row's steps in one pattern, for the row menu's Copy, Paste and Move: what goes with the
/// steps. The row's name, notes and channel are the row's own and stay; the accent lane is shared
/// by every row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowSteps {
    steps: u32,
    row_accents: u32,
    ratchets: u64,
    velocities: [u8; NUM_STEPS],
    gates: [u16; NUM_STEPS],
    pans: [i8; NUM_STEPS],
    /// Own length (0 = follow the pattern's).
    length: u8,
}

/// One of the patterns A–H.
pub struct Slot {
    steps: [AtomicU32; NUM_ROWS],
    /// 2 bits per step (bits `2n..2n+2` = step `n`): stored 0–3 = 1–4 hits.
    ratchets: [AtomicU64; NUM_ROWS],
    /// Bit `n` = step `n` is accented (applies to every row playing on that step).
    accent: AtomicU32,
    /// Per row: bit `n` = step `n` is accented on this row only. Only where the step is on.
    row_accents: [AtomicU32; NUM_ROWS],
    /// Velocity per step, 1–127, or 0 = follow the global Velocity Normal.
    velocities: [[AtomicU8; NUM_STEPS]; NUM_ROWS],
    /// Note length per step, [`MIN_GATE`]–[`MAX_GATE`] percent, or 0 = [`DEFAULT_GATE`].
    gates: [[AtomicU16; NUM_STEPS]; NUM_ROWS],
    /// Pan per step, −100 (left) to 100 (right), 0 = the middle.
    pans: [[AtomicI8; NUM_STEPS]; NUM_ROWS],
    /// Own length in steps, 1–32.
    length: AtomicU8,
    /// Per row: own length in steps, 1–32, or 0 = follow the pattern's length.
    row_lengths: [AtomicU8; NUM_ROWS],
    /// Own Rate: 0 = follow the Rate parameter, 1–6 = Rate value 0–5.
    rate: AtomicU8,
    /// Auto-Advance: bars before the next pattern in the chain, 1–64.
    bars: AtomicU8,
    in_chain: AtomicBool,
}

impl Slot {
    pub fn new(state: &SlotState) -> Self {
        let slot = Self {
            steps: Default::default(),
            ratchets: Default::default(),
            accent: AtomicU32::new(0),
            row_accents: Default::default(),
            velocities: Default::default(),
            gates: Default::default(),
            pans: Default::default(),
            length: AtomicU8::new(DEFAULT_PATTERN_LENGTH),
            row_lengths: Default::default(),
            rate: AtomicU8::new(0),
            bars: AtomicU8::new(DEFAULT_BARS),
            in_chain: AtomicBool::new(false),
        };
        slot.set(state);
        slot
    }

    /// Is `step` (0..32) on in `row`?
    pub fn is_on(&self, row: usize, step: usize) -> bool {
        self.steps[row].load(Ordering::Relaxed) & (1 << step) != 0
    }

    pub fn row_steps(&self, row: usize) -> u32 {
        self.steps[row].load(Ordering::Relaxed)
    }

    /// The row's steps; a step that goes off loses its row accent.
    pub fn set_row_steps(&self, row: usize, bits: u32) {
        self.steps[row].store(bits, Ordering::Relaxed);
        self.row_accents[row].fetch_and(bits, Ordering::Relaxed);
    }

    /// A step that goes off loses its row accent.
    pub fn set_step(&self, row: usize, step: usize, on: bool) {
        set_bit!(self.steps[row], step, on);
        if !on {
            set_bit!(self.row_accents[row], step, false);
        }
    }

    /// Is `step` accented on `row` alone (its row accent)?
    pub fn is_row_accent(&self, row: usize, step: usize) -> bool {
        self.row_accents[row].load(Ordering::Relaxed) & (1 << step) != 0
    }

    /// Row accent on (the step goes on with it) or off (the step stays as it is).
    pub fn set_row_accent(&self, row: usize, step: usize, on: bool) {
        if on {
            set_bit!(self.steps[row], step, true);
        }
        set_bit!(self.row_accents[row], step, on);
    }

    pub fn row_accents(&self, row: usize) -> u32 {
        self.row_accents[row].load(Ordering::Relaxed)
    }

    /// No step on in any row (accents alone play nothing).
    pub fn is_empty(&self) -> bool {
        (0..NUM_ROWS).all(|row| self.row_steps(row) == 0)
    }

    /// Number of hits (1–4) on `step` in `row`.
    pub fn ratchet(&self, row: usize, step: usize) -> u8 {
        ((self.ratchets[row].load(Ordering::Relaxed) >> (2 * step)) & 0b11) as u8 + 1
    }

    pub fn set_ratchet(&self, row: usize, step: usize, hits: u8) {
        let stored = (hits.clamp(1, MAX_RATCHET) - 1) as u64;
        let shift = 2 * step;
        // Lock-free read-modify-write of just this step's two bits.
        let _ = self.ratchets[row].try_update(Ordering::Relaxed, Ordering::Relaxed, |bits| {
            Some((bits & !(0b11 << shift)) | (stored << shift))
        });
    }

    /// 1 → 2 → 3 → 4 → 1.
    pub fn cycle_ratchet(&self, row: usize, step: usize) {
        let hits = self.ratchet(row, step);
        self.set_ratchet(row, step, hits % MAX_RATCHET + 1);
    }

    pub fn is_accent(&self, step: usize) -> bool {
        self.accent.load(Ordering::Relaxed) & (1 << step) != 0
    }

    pub fn set_accent(&self, step: usize, on: bool) {
        set_bit!(self.accent, step, on);
    }

    /// Velocity of `step` in `row`: 1–127, or 0 = follow the global Velocity Normal.
    pub fn step_velocity(&self, row: usize, step: usize) -> u8 {
        self.velocities[row][step].load(Ordering::Relaxed)
    }

    pub fn set_step_velocity(&self, row: usize, step: usize, velocity: u8) {
        self.velocities[row][step].store(velocity.min(127), Ordering::Relaxed);
    }

    /// Note length of `step` in `row`, in percent of the time to the next hit: [`MIN_GATE`]–
    /// [`MAX_GATE`], or 0 = the default ([`DEFAULT_GATE`]).
    pub fn step_gate(&self, row: usize, step: usize) -> u16 {
        self.gates[row][step].load(Ordering::Relaxed)
    }

    /// 0 = the default; anything else is kept within [`MIN_GATE`]–[`MAX_GATE`].
    pub fn set_step_gate(&self, row: usize, step: usize, gate: u16) {
        self.gates[row][step].store(clamp_gate(gate), Ordering::Relaxed);
    }

    /// Pan of `step` in `row`: −100 (left) to 100 (right), 0 = the middle.
    pub fn step_pan(&self, row: usize, step: usize) -> i8 {
        self.pans[row][step].load(Ordering::Relaxed)
    }

    pub fn set_step_pan(&self, row: usize, step: usize, pan: i8) {
        self.pans[row][step].store(pan.clamp(-MAX_PAN, MAX_PAN), Ordering::Relaxed);
    }

    /// Own length in steps, 1–32 (before the Length cap).
    pub fn length(&self) -> usize {
        (self.length.load(Ordering::Relaxed) as usize).clamp(1, NUM_STEPS)
    }

    pub fn set_length(&self, length: usize) {
        self.length
            .store(length.clamp(1, NUM_STEPS) as u8, Ordering::Relaxed);
    }

    /// `row`'s own length setting: 1–32, or 0 = follow the pattern's length.
    pub fn row_length(&self, row: usize) -> usize {
        (self.row_lengths[row].load(Ordering::Relaxed) as usize).min(NUM_STEPS)
    }

    /// 1–32, or 0 = follow the pattern's length.
    pub fn set_row_length(&self, row: usize, length: usize) {
        self.row_lengths[row].store(length.min(NUM_STEPS) as u8, Ordering::Relaxed);
    }

    /// The length `row` plays: its own length (or the pattern's), capped by `cap` (the Length
    /// parameter), 1–32.
    pub fn played_row_length(&self, row: usize, cap: usize) -> usize {
        let own = match self.row_length(row) {
            0 => self.length(),
            length => length,
        };
        own.min(cap).clamp(1, NUM_STEPS)
    }

    /// The length the pattern plays (and the accent lane with it): its own, capped by `cap`.
    pub fn played_length(&self, cap: usize) -> usize {
        self.length().min(cap).clamp(1, NUM_STEPS)
    }

    /// The pattern's own Rate (an index into [`crate::rate`]'s values), or None to follow the
    /// Rate parameter.
    pub fn rate(&self) -> Option<i32> {
        match self.rate.load(Ordering::Relaxed) {
            0 => None,
            r => Some((r as i32 - 1).min(crate::rate::RATES as i32 - 1)),
        }
    }

    pub fn set_rate(&self, rate: Option<i32>) {
        let stored = rate.map_or(0, |r| r.clamp(0, crate::rate::RATES as i32 - 1) as u8 + 1);
        self.rate.store(stored, Ordering::Relaxed);
    }

    /// The Rate this pattern plays at, given the Rate parameter's value.
    pub fn effective_rate(&self, parameter: i32) -> i32 {
        self.rate().unwrap_or(parameter)
    }

    /// Auto-Advance bars, 1–64.
    pub fn bars(&self) -> usize {
        (self.bars.load(Ordering::Relaxed) as usize).clamp(1, MAX_BARS as usize)
    }

    pub fn set_bars(&self, bars: usize) {
        self.bars
            .store(bars.clamp(1, MAX_BARS as usize) as u8, Ordering::Relaxed);
    }

    pub fn in_chain(&self) -> bool {
        self.in_chain.load(Ordering::Relaxed)
    }

    pub fn set_in_chain(&self, on: bool) {
        self.in_chain.store(on, Ordering::Relaxed);
    }

    /// `row`'s steps, with their row accents, ratchets, velocities, gates, pans and the row's own
    /// length.
    pub fn row(&self, row: usize) -> RowSteps {
        RowSteps {
            steps: self.row_steps(row),
            row_accents: self.row_accents(row),
            ratchets: self.ratchets[row].load(Ordering::Relaxed),
            velocities: std::array::from_fn(|step| self.step_velocity(row, step)),
            gates: std::array::from_fn(|step| self.step_gate(row, step)),
            pans: std::array::from_fn(|step| self.step_pan(row, step)),
            length: self.row_length(row) as u8,
        }
    }

    /// Put `steps` in `row` (Paste).
    pub fn set_row(&self, row: usize, steps: &RowSteps) {
        self.steps[row].store(steps.steps, Ordering::Relaxed);
        self.row_accents[row].store(steps.row_accents & steps.steps, Ordering::Relaxed);
        self.ratchets[row].store(steps.ratchets, Ordering::Relaxed);
        for (step, &velocity) in steps.velocities.iter().enumerate() {
            self.set_step_velocity(row, step, velocity);
        }
        for (step, &gate) in steps.gates.iter().enumerate() {
            self.set_step_gate(row, step, gate);
        }
        for (step, &pan) in steps.pans.iter().enumerate() {
            self.set_step_pan(row, step, pan);
        }
        self.set_row_length(row, steps.length as usize);
    }

    /// `a` and `b` trade steps (Move steps to row).
    pub fn swap_rows(&self, a: usize, b: usize) {
        let (steps_a, steps_b) = (self.row(a), self.row(b));
        self.set_row(a, &steps_b);
        self.set_row(b, &steps_a);
    }

    /// No steps in `row`: no row accents, ratchets, velocities, gates or pans either. Its length stays, as
    /// Clear keeps the pattern's.
    pub fn clear_row(&self, row: usize) {
        self.set_row(
            row,
            &RowSteps {
                steps: 0,
                row_accents: 0,
                ratchets: 0,
                velocities: [0; NUM_STEPS],
                gates: [0; NUM_STEPS],
                pans: [0; NUM_STEPS],
                length: self.row_length(row) as u8,
            },
        );
    }

    /// `row` with only every `every`th step on, from step 1 to the end of the row's length (its
    /// own, or the pattern's): the rest cleared as [`Slot::clear_row`].
    pub fn fill_row(&self, row: usize, every: usize) {
        self.clear_row(row);
        let length = self.played_row_length(row, NUM_STEPS);
        for step in (0..length).step_by(every.max(1)) {
            self.set_step(row, step, true);
        }
    }

    /// Everything, for saving and copying.
    pub fn snapshot(&self) -> SlotState {
        SlotState {
            steps: std::array::from_fn(|row| self.row_steps(row)),
            accent: self.accent.load(Ordering::Relaxed),
            row_accents: std::array::from_fn(|row| self.row_accents(row)),
            ratchets: std::array::from_fn(|row| self.ratchets[row].load(Ordering::Relaxed)),
            velocities: std::array::from_fn(|row| {
                std::array::from_fn(|step| self.step_velocity(row, step))
            }),
            gates: std::array::from_fn(|row| std::array::from_fn(|step| self.step_gate(row, step))),
            pans: std::array::from_fn(|row| std::array::from_fn(|step| self.step_pan(row, step))),
            length: self.length() as u8,
            row_lengths: std::array::from_fn(|row| self.row_length(row) as u8),
            rate: self.rate.load(Ordering::Relaxed),
            bars: self.bars() as u8,
            in_chain: self.in_chain(),
        }
    }

    /// Everything, for loading.
    pub fn set(&self, state: &SlotState) {
        self.set_content(state);
        self.set_bars(state.bars as usize);
        self.set_in_chain(state.in_chain);
    }

    /// Steps, accent, ratchets, velocities, gates, pans, length, row lengths and Rate; not the Auto-Advance
    /// settings. Paste.
    pub fn set_content(&self, state: &SlotState) {
        self.set_hits(state);
        self.accent.store(state.accent, Ordering::Relaxed);
        self.rate
            .store(state.rate.min(crate::rate::RATES as u8), Ordering::Relaxed);
    }

    /// Steps, row accents, ratchets, velocities, gates, pans, length and row lengths; not the accent lane,
    /// Rate or Auto-Advance.
    /// MIDI import (which sets every row length to 0) and its undo.
    pub fn set_hits(&self, state: &SlotState) {
        for row in 0..NUM_ROWS {
            self.steps[row].store(state.steps[row], Ordering::Relaxed);
            self.row_accents[row]
                .store(state.row_accents[row] & state.steps[row], Ordering::Relaxed);
            self.ratchets[row].store(state.ratchets[row], Ordering::Relaxed);
            for (step, &velocity) in state.velocities[row].iter().enumerate() {
                self.set_step_velocity(row, step, velocity);
            }
            for (step, &gate) in state.gates[row].iter().enumerate() {
                self.set_step_gate(row, step, gate);
            }
            for (step, &pan) in state.pans[row].iter().enumerate() {
                self.set_step_pan(row, step, pan);
            }
            self.set_row_length(row, state.row_lengths[row] as usize);
        }
        self.set_length(state.length as usize);
    }

    /// Empty: no steps, accents, ratchets or velocities. Length, row lengths, Rate and
    /// Auto-Advance stay.
    pub fn clear(&self) {
        self.set_content(&SlotState {
            length: self.length() as u8,
            row_lengths: std::array::from_fn(|row| self.row_length(row) as u8),
            rate: self.rate.load(Ordering::Relaxed),
            ..SlotState::empty()
        });
    }
}

/// A gate as stored: 0 (the default) stays, anything else within [`MIN_GATE`]–[`MAX_GATE`].
pub fn clamp_gate(gate: u16) -> u16 {
    match gate {
        0 => 0,
        gate => gate.clamp(MIN_GATE, MAX_GATE),
    }
}

pub struct Pattern {
    slots: [Slot; NUM_PATTERNS],
    notes: [AtomicU8; NUM_ROWS],
    /// Bit `n` = row `n` is muted.
    mute: AtomicU16,
    /// Bit `n` = row `n` is soloed.
    solo: AtomicU16,
    /// Row names, GUI only. Never touched by the audio thread.
    names: RwLock<[String; NUM_ROWS]>,
    /// Per row: the note played on accent steps, or [`NO_ACCENT_NOTE`].
    accent_notes: [AtomicU8; NUM_ROWS],
    /// Per row: the MIDI channel its notes go out on, 0–15 (shown as 1–16).
    channels: [AtomicU8; NUM_ROWS],
    /// Bit `n`: row `n` has no name, so it is a blank row and plays nothing. Kept in step with
    /// `names` (which the audio thread can't read).
    blank: AtomicU16,
    /// Bit `n`: Chaos may add ghost notes on row `n`. Rows whose name is a snare or hi-hat
    /// (by [`Family`], like the colour strips), or rows 2–3 if no name is. Kept in step with
    /// `names`.
    ghost_rows: AtomicU16,
    /// The pattern playing. Written by the audio thread at a bar start (or by the GUI while the
    /// transport is stopped), read by the GUI.
    playing: AtomicU8,
    /// A pattern the GUI wants next, or -1. The audio thread takes it at the next bar start.
    queued: AtomicI8,
    /// A saved pattern to load into a playing one at the next bar start: which one, and whether
    /// `loading` holds it (see [`LOAD_NONE`] and on), then what was there before it.
    load: AtomicU8,
    loading: Slot,
    auto_advance: AtomicBool,
    /// GUI only: the shown pattern follows the playing one.
    follow: AtomicBool,
    /// MIDI pattern control settings (see [`crate::midi_control`]).
    midi_control: AtomicBool,
    midi_latch: AtomicBool,
    midi_quantize: AtomicU8,
    midi_base_note: AtomicU8,
    midi_thru: AtomicBool,
    /// The note that resets to step 1, or [`NO_NOTE`].
    reset_note: AtomicU8,
    /// GUI → audio thread: the Reset button was clicked.
    reset: AtomicBool,
    play_mode: AtomicU8,
    note_sync: AtomicBool,
    /// GUI → audio thread: the Run button was clicked to start.
    run: AtomicBool,
    /// Audio thread → GUI: a [`Running`].
    running: AtomicU8,
    /// Audio thread → GUI: the host's tempo in BPM (the bits of an f32), 0 = none told yet.
    tempo: AtomicU32,
    /// Set by the audio thread: MIDI control in Gate mode with no note held, nothing plays.
    /// Not saved.
    silent: AtomicBool,
    /// Bit `n`: the GUI wants row `n` heard once (its ▶ button). The audio thread takes them all
    /// at the start of a block: a lock-free queue of at most one request per row. Not saved.
    previews: AtomicU16,
    /// Synth mode (see [`crate::synth`]): the rows are notes of a scale. Rows play whatever their
    /// name, no ghost notes, no accent notes.
    synth: AtomicBool,
    /// Synth mode's root note (the lowest row) and scale index.
    synth_root: AtomicU8,
    synth_scale: AtomicU8,
    /// The rows' notes in drum mode, kept while synth mode has its own; back with drum mode.
    drum_notes: [AtomicU8; NUM_ROWS],
}

/// Synth mode's settings, for saving and Undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SynthState {
    pub on: bool,
    pub root: u8,
    pub scale: Scale,
    pub drum_notes: [u8; NUM_ROWS],
}

impl Default for SynthState {
    fn default() -> Self {
        Self {
            on: false,
            root: crate::synth::DEFAULT_ROOT,
            scale: crate::synth::DEFAULT_SCALE,
            drum_notes: DEFAULT_NOTES,
        }
    }
}

/// `Pattern::load`: no load, one waiting for pattern `n` (`LOAD_WAITS + n`), the audio thread
/// copying it, one that landed in pattern `n` (`LOAD_LANDED + n`) and whose old content is still
/// to be taken. Only the GUI leaves NONE and LANDED, only [`Pattern::land_load`] LANDING.
const LOAD_NONE: u8 = 0;
const LOAD_WAITS: u8 = 1;
const LOAD_LANDING: u8 = LOAD_WAITS + NUM_PATTERNS as u8;
const LOAD_LANDED: u8 = LOAD_LANDING + 1;

/// Note name with Bitwig's octave numbering: 36 = "C1", 60 = "C3", 0 = "C-2", 127 = "G8".
pub fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let octave = (note / 12) as i32 - 2;
    format!("{}{}", NAMES[(note % 12) as usize], octave)
}

/// A note from its name ("C1", "D#-2", "Eb3", any case) or its number ("36"). Out-of-range
/// numbers are returned as they are, for the caller to clamp.
pub fn parse_note(text: &str) -> Option<i64> {
    let text = text.trim();
    if let Ok(number) = text.parse::<i64>() {
        return Some(number);
    }
    let mut chars = text.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let base = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = chars.as_str();
    let (shift, octave) = if let Some(rest) = rest.strip_prefix('#') {
        (1, rest)
    } else if let Some(rest) = rest.strip_prefix(['b', '♭']) {
        (-1, rest)
    } else {
        (0, rest)
    };
    let octave: i64 = octave.trim().parse().ok()?;
    Some((octave + 2) * 12 + base + shift)
}

/// Ghost-note rows when no row is named as a snare or hi-hat: rows 2 and 3 (Snare and HH Closed
/// by default).
const FALLBACK_GHOST_ROWS: u16 = 0b110;

/// Default names as owned strings.
pub fn default_names() -> [String; NUM_ROWS] {
    DEFAULT_NAMES.map(String::from)
}

/// Trim to [`MAX_NAME_CHARS`] characters (not bytes, so multi-byte letters like å stay whole).
pub fn clamp_name(name: &str) -> String {
    name.chars().take(MAX_NAME_CHARS).collect()
}

impl Default for Pattern {
    fn default() -> Self {
        let state = PatternState::default();
        let pattern = Self {
            slots: std::array::from_fn(|p| Slot::new(&state.patterns[p])),
            notes: DEFAULT_NOTES.map(AtomicU8::new),
            mute: AtomicU16::new(0),
            solo: AtomicU16::new(0),
            names: RwLock::new(default_names()),
            blank: AtomicU16::new(0),
            ghost_rows: AtomicU16::new(FALLBACK_GHOST_ROWS),
            accent_notes: std::array::from_fn(|_| AtomicU8::new(NO_ACCENT_NOTE)),
            channels: std::array::from_fn(|_| AtomicU8::new(0)),
            playing: AtomicU8::new(0),
            queued: AtomicI8::new(-1),
            load: AtomicU8::new(LOAD_NONE),
            loading: Slot::new(&SlotState::empty()),
            auto_advance: AtomicBool::new(false),
            follow: AtomicBool::new(false),
            midi_control: AtomicBool::new(false),
            midi_latch: AtomicBool::new(false),
            midi_quantize: AtomicU8::new(Quantize::Bar.to_u8()),
            midi_base_note: AtomicU8::new(0),
            midi_thru: AtomicBool::new(true),
            reset_note: AtomicU8::new(NO_NOTE),
            reset: AtomicBool::new(false),
            play_mode: AtomicU8::new(PlayMode::default().to_u8()),
            note_sync: AtomicBool::new(false),
            run: AtomicBool::new(false),
            running: AtomicU8::new(Running::default().to_u8()),
            tempo: AtomicU32::new(0),
            silent: AtomicBool::new(false),
            previews: AtomicU16::new(0),
            synth: AtomicBool::new(false),
            synth_root: AtomicU8::new(crate::synth::DEFAULT_ROOT),
            synth_scale: AtomicU8::new(crate::synth::DEFAULT_SCALE.index() as u8),
            drum_notes: DEFAULT_NOTES.map(AtomicU8::new),
        };
        pattern.set(state);
        pattern
    }
}

impl Pattern {
    /// Pattern `p` (0–7 = A–H).
    pub fn slot(&self, p: usize) -> &Slot {
        &self.slots[p]
    }

    /// Row name. GUI thread only (takes a lock).
    pub fn name(&self, row: usize) -> String {
        self.names
            .read()
            .map_or_else(|_| DEFAULT_NAMES[row].to_owned(), |n| n[row].clone())
    }

    /// Set a row name, trimmed to [`MAX_NAME_CHARS`]. GUI thread only (takes a lock).
    pub fn set_name(&self, row: usize, name: &str) {
        if let Ok(mut names) = self.names.write() {
            names[row] = clamp_name(name);
            self.update_name_masks(&names);
        }
    }

    /// Recompute what the audio thread knows from the names: blank rows and ghost-note rows.
    fn update_name_masks(&self, names: &[String; NUM_ROWS]) {
        let mask = |keep: &dyn Fn(&str) -> bool| {
            (0..NUM_ROWS)
                .filter(|&row| keep(&names[row]))
                .fold(0u16, |mask, row| mask | 1 << row)
        };
        self.blank
            .store(mask(&|name| name.trim().is_empty()), Ordering::Relaxed);
        let ghosts = mask(&|name| matches!(Family::of(name), Family::Snare | Family::HiHat));
        let ghosts = if ghosts == 0 {
            FALLBACK_GHOST_ROWS
        } else {
            ghosts
        };
        self.ghost_rows.store(ghosts, Ordering::Relaxed);
    }

    /// Chaos may add ghost notes on this row: a snare or hi-hat by name (see `ghost_rows`).
    /// Never in synth mode.
    pub fn is_ghost_row(&self, row: usize) -> bool {
        !self.is_synth() && self.ghost_rows.load(Ordering::Relaxed) & (1 << row) != 0
    }

    /// A row without a name: blank, plays nothing, shown as "–". Never in synth mode, where
    /// every row is a note.
    pub fn is_blank(&self, row: usize) -> bool {
        !self.is_synth() && self.blank.load(Ordering::Relaxed) & (1 << row) != 0
    }

    /// Synth mode is on.
    pub fn is_synth(&self) -> bool {
        self.synth.load(Ordering::Relaxed)
    }

    pub fn synth_root(&self) -> u8 {
        self.synth_root.load(Ordering::Relaxed).min(127)
    }

    pub fn synth_scale(&self) -> Scale {
        Scale::from_index(self.synth_scale.load(Ordering::Relaxed) as usize)
    }

    pub fn synth_state(&self) -> SynthState {
        SynthState {
            on: self.is_synth(),
            root: self.synth_root(),
            scale: self.synth_scale(),
            drum_notes: std::array::from_fn(|row| self.drum_notes[row].load(Ordering::Relaxed)),
        }
    }

    /// Put synth mode's settings back as they were (loading, Undo). The rows' notes are the
    /// caller's.
    pub fn set_synth_state(&self, state: &SynthState) {
        self.synth.store(state.on, Ordering::Relaxed);
        self.synth_root
            .store(state.root.min(127), Ordering::Relaxed);
        self.synth_scale
            .store(state.scale.index() as u8, Ordering::Relaxed);
        for (stored, &note) in self.drum_notes.iter().zip(&state.drum_notes) {
            stored.store(note.min(127), Ordering::Relaxed);
        }
    }

    /// Switch between drum and synth mode. Nothing in the patterns changes, only the rows'
    /// notes: synth mode fills them from its root and scale (the drum notes kept aside), drum mode
    /// gets its own back.
    pub fn set_synth(&self, on: bool) {
        if on == self.is_synth() {
            return;
        }
        if on {
            for (kept, note) in self.drum_notes.iter().zip(self.notes()) {
                kept.store(note, Ordering::Relaxed);
            }
            self.synth.store(true, Ordering::Relaxed);
            self.fill_from_scale();
        } else {
            self.synth.store(false, Ordering::Relaxed);
            for (row, kept) in self.drum_notes.iter().enumerate() {
                self.set_note(row, kept.load(Ordering::Relaxed));
            }
        }
    }

    /// Synth mode's root note and scale; in synth mode the rows are filled from them.
    pub fn set_scale(&self, root: u8, scale: Scale) {
        self.synth_root
            .store(root.min(crate::synth::max_root(scale)), Ordering::Relaxed);
        self.synth_scale
            .store(scale.index() as u8, Ordering::Relaxed);
        if self.is_synth() {
            self.fill_from_scale();
        }
    }

    fn fill_from_scale(&self) {
        let notes = crate::synth::row_notes(self.synth_root(), self.synth_scale());
        for (row, note) in notes.into_iter().enumerate() {
            self.set_note(row, note);
        }
    }

    /// Every row's note (and the root) an octave up (`up`) or down, if they all stay within
    /// 0–127. Single notes changed by hand move with the rest. Returns whether they moved.
    pub fn shift_octave(&self, up: bool) -> bool {
        let notes = self.notes();
        let fits = |note: u8| if up { note <= 115 } else { note >= 12 };
        if !notes.into_iter().all(fits) {
            return false;
        }
        let shift = |note: u8| if up { note + 12 } else { note - 12 };
        for (row, note) in notes.into_iter().enumerate() {
            self.set_note(row, shift(note));
        }
        let root = self.synth_root();
        if fits(root) {
            self.synth_root.store(shift(root), Ordering::Relaxed);
        }
        true
    }

    pub fn mute_mask(&self) -> u16 {
        self.mute.load(Ordering::Relaxed)
    }

    pub fn solo_mask(&self) -> u16 {
        self.solo.load(Ordering::Relaxed)
    }

    pub fn set_masks(&self, mute: u16, solo: u16) {
        self.mute.store(mute, Ordering::Relaxed);
        self.solo.store(solo, Ordering::Relaxed);
    }

    /// All row names. GUI thread only.
    pub fn names(&self) -> [String; NUM_ROWS] {
        self.names
            .read()
            .map_or_else(|_| default_names(), |n| n.clone())
    }

    /// Replace every row's note and name (MIDI import and its undo). GUI thread only.
    pub fn set_rows(&self, notes: &[u8; NUM_ROWS], names: &[String; NUM_ROWS]) {
        for (row, &note) in notes.iter().enumerate() {
            self.set_note(row, note);
        }
        if let Ok(mut current) = self.names.write() {
            *current = names.clone().map(|name| clamp_name(&name));
            self.update_name_masks(&current);
        }
    }

    pub fn note(&self, row: usize) -> u8 {
        self.notes[row].load(Ordering::Relaxed)
    }

    pub fn set_note(&self, row: usize, note: u8) {
        self.notes[row].store(note.min(127), Ordering::Relaxed);
    }

    pub fn notes(&self) -> [u8; NUM_ROWS] {
        std::array::from_fn(|row| self.note(row))
    }

    /// The note `row` plays on accent steps instead of its own, if any.
    pub fn accent_note(&self, row: usize) -> Option<u8> {
        let note = self.accent_notes[row].load(Ordering::Relaxed);
        (note <= 127).then_some(note)
    }

    pub fn set_accent_note(&self, row: usize, note: Option<u8>) {
        self.accent_notes[row].store(
            note.map_or(NO_ACCENT_NOTE, |n| n.min(127)),
            Ordering::Relaxed,
        );
    }

    pub fn accent_notes(&self) -> [Option<u8>; NUM_ROWS] {
        std::array::from_fn(|row| self.accent_note(row))
    }

    pub fn set_accent_notes(&self, notes: &[Option<u8>; NUM_ROWS]) {
        for (row, &note) in notes.iter().enumerate() {
            self.set_accent_note(row, note);
        }
    }

    /// The MIDI channel `row` plays on, 0–15 (channel 1–16).
    pub fn channel(&self, row: usize) -> u8 {
        self.channels[row].load(Ordering::Relaxed)
    }

    pub fn set_channel(&self, row: usize, channel: u8) {
        self.channels[row].store(channel.min(MAX_CHANNEL), Ordering::Relaxed);
    }

    pub fn channels(&self) -> [u8; NUM_ROWS] {
        std::array::from_fn(|row| self.channel(row))
    }

    pub fn set_channels(&self, channels: &[u8; NUM_ROWS]) {
        for (row, &channel) in channels.iter().enumerate() {
            self.set_channel(row, channel);
        }
    }

    pub fn is_muted(&self, row: usize) -> bool {
        self.mute.load(Ordering::Relaxed) & (1 << row) != 0
    }

    pub fn set_muted(&self, row: usize, on: bool) {
        set_bit!(self.mute, row, on);
    }

    pub fn is_soloed(&self, row: usize) -> bool {
        self.solo.load(Ordering::Relaxed) & (1 << row) != 0
    }

    pub fn set_soloed(&self, row: usize, on: bool) {
        set_bit!(self.solo, row, on);
    }

    /// Should `row` play? Never a blank row. If any row is soloed only soloed rows play,
    /// otherwise unmuted rows do.
    pub fn is_audible(&self, row: usize) -> bool {
        if self.is_blank(row) {
            return false;
        }
        let solo = self.solo.load(Ordering::Relaxed);
        if solo != 0 {
            solo & (1 << row) != 0
        } else {
            !self.is_muted(row)
        }
    }

    /// The pattern playing (or that will play when the transport starts).
    pub fn playing(&self) -> usize {
        (self.playing.load(Ordering::Relaxed) as usize).min(NUM_PATTERNS - 1)
    }

    pub fn set_playing(&self, p: usize) {
        self.playing
            .store(p.min(NUM_PATTERNS - 1) as u8, Ordering::Relaxed);
    }

    /// The pattern waiting for the next bar start, if any.
    pub fn queued(&self) -> Option<usize> {
        let q = self.queued.load(Ordering::Relaxed);
        (0..NUM_PATTERNS as i8).contains(&q).then_some(q as usize)
    }

    /// Ask for `p` at the next bar start (None: cancel).
    pub fn queue(&self, p: Option<usize>) {
        self.queued
            .store(p.map_or(-1, |p| p as i8), Ordering::Relaxed);
    }

    /// Audio thread: take the queued pattern, if any.
    pub fn take_queued(&self) -> Option<usize> {
        let q = self.queued.swap(-1, Ordering::Relaxed);
        (0..NUM_PATTERNS as i8).contains(&q).then_some(q as usize)
    }

    /// GUI: put `state` (its steps and the rest that Paste pastes) in pattern `p` at the next bar
    /// start, instead of any load still waiting. Take a landed one first
    /// ([`Self::take_landed`]): it is lost.
    pub fn load_at_bar(&self, p: usize, state: &SlotState) {
        self.cancel_load();
        self.take_landed();
        // Nothing waits now, so the audio thread doesn't look at `loading`.
        self.loading.set_content(state);
        self.load.store(LOAD_WAITS + p as u8, Ordering::Release);
    }

    /// The pattern a load waits for, if any.
    pub fn waiting_load(&self) -> Option<usize> {
        let load = self.load.load(Ordering::Relaxed);
        (LOAD_WAITS..LOAD_WAITS + NUM_PATTERNS as u8)
            .contains(&load)
            .then(|| (load - LOAD_WAITS) as usize)
    }

    /// Forget a waiting load. False if there was none (or it has just landed).
    pub fn cancel_load(&self) -> bool {
        self.waiting_load().is_some_and(|p| {
            self.load
                .compare_exchange(
                    LOAD_WAITS + p as u8,
                    LOAD_NONE,
                    Ordering::AcqRel,
                    Ordering::Relaxed,
                )
                .is_ok()
        })
    }

    /// Audio thread, at the bar start (or the GUI, when nothing plays): the load waiting for `p`
    /// happens now. What was in the pattern takes its place in `loading`, for Undo. Never waits
    /// or allocates. False if none was waiting.
    pub fn land_load(&self, p: usize) -> bool {
        if self
            .load
            .compare_exchange(
                LOAD_WAITS + p as u8,
                LOAD_LANDING,
                Ordering::AcqRel,
                Ordering::Relaxed,
            )
            .is_err()
        {
            return false;
        }
        let before = self.slots[p].snapshot();
        self.slots[p].set_content(&self.loading.snapshot());
        self.loading.set_content(&before);
        self.load.store(LOAD_LANDED + p as u8, Ordering::Release);
        true
    }

    /// GUI: a load has landed since last time: in which pattern, and what was there before
    /// (Bars and In chain aren't part of it).
    pub fn take_landed(&self) -> Option<(usize, SlotState)> {
        let load = loop {
            match self.load.load(Ordering::Acquire) {
                // The audio thread is copying: some microseconds.
                LOAD_LANDING => std::hint::spin_loop(),
                load => break load,
            }
        };
        let p = load.checked_sub(LOAD_LANDED)? as usize;
        let before = self.loading.snapshot();
        self.load.store(LOAD_NONE, Ordering::Release);
        Some((p, before))
    }

    pub fn auto_advance(&self) -> bool {
        self.auto_advance.load(Ordering::Relaxed)
    }

    pub fn set_auto_advance(&self, on: bool) {
        self.auto_advance.store(on, Ordering::Relaxed);
    }

    pub fn follow(&self) -> bool {
        self.follow.load(Ordering::Relaxed)
    }

    pub fn set_follow(&self, on: bool) {
        self.follow.store(on, Ordering::Relaxed);
    }

    pub fn midi_control(&self) -> bool {
        self.midi_control.load(Ordering::Relaxed)
    }

    pub fn set_midi_control(&self, on: bool) {
        self.midi_control.store(on, Ordering::Relaxed);
    }

    /// Latch (true) or Gate (false).
    pub fn midi_latch(&self) -> bool {
        self.midi_latch.load(Ordering::Relaxed)
    }

    pub fn set_midi_latch(&self, on: bool) {
        self.midi_latch.store(on, Ordering::Relaxed);
    }

    pub fn midi_quantize(&self) -> Quantize {
        Quantize::from_u8(self.midi_quantize.load(Ordering::Relaxed))
    }

    pub fn set_midi_quantize(&self, quantize: Quantize) {
        self.midi_quantize
            .store(quantize.to_u8(), Ordering::Relaxed);
    }

    /// The control note for pattern A; B–H follow.
    pub fn midi_base_note(&self) -> u8 {
        self.midi_base_note
            .load(Ordering::Relaxed)
            .min(MAX_BASE_NOTE)
    }

    pub fn set_midi_base_note(&self, note: u8) {
        self.midi_base_note
            .store(note.min(MAX_BASE_NOTE), Ordering::Relaxed);
    }

    /// The note that resets to step 1, if there is one. Always clear of the eight control notes
    /// (it makes way when the start note moves onto it), MIDI control on or off.
    pub fn reset_note(&self) -> Option<u8> {
        let note = self.reset_note.load(Ordering::Relaxed);
        (note <= 127).then(|| clear_of_control(note, self.midi_base_note()))
    }

    pub fn set_reset_note(&self, note: Option<u8>) {
        let note = note.map_or(NO_NOTE, |note| note.min(127));
        self.reset_note.store(note, Ordering::Relaxed);
    }

    /// GUI: reset to step 1 (the Reset button).
    pub fn request_reset(&self) {
        self.reset.store(true, Ordering::Relaxed);
    }

    /// Audio thread: was the Reset button clicked since the last call?
    pub fn take_reset(&self) -> bool {
        self.reset.swap(false, Ordering::Relaxed)
    }

    pub fn midi_thru(&self) -> bool {
        self.midi_thru.load(Ordering::Relaxed)
    }

    pub fn set_midi_thru(&self, on: bool) {
        self.midi_thru.store(on, Ordering::Relaxed);
    }

    pub fn play_mode(&self) -> PlayMode {
        PlayMode::from_u8(self.play_mode.load(Ordering::Relaxed))
    }

    pub fn set_play_mode(&self, mode: PlayMode) {
        self.play_mode.store(mode.to_u8(), Ordering::Relaxed);
    }

    /// Note in synth mode: start on the host's grid, and let the last step ring out.
    pub fn note_sync(&self) -> bool {
        self.note_sync.load(Ordering::Relaxed)
    }

    pub fn set_note_sync(&self, on: bool) {
        self.note_sync.store(on, Ordering::Relaxed);
    }

    /// GUI: start running (the Run button, in Free). The Run parameter is set too, but it may
    /// be on already: the host's stop can't turn it off.
    pub fn request_run(&self) {
        self.run.store(true, Ordering::Relaxed);
    }

    /// Audio thread: was Run clicked since the last call?
    pub fn take_run(&self) -> bool {
        self.run.swap(false, Ordering::Relaxed)
    }

    /// GUI: what Drumany plays by now.
    pub fn running(&self) -> Running {
        Running::from_u8(self.running.load(Ordering::Relaxed))
    }

    pub fn set_running(&self, running: Running) {
        self.running.store(running.to_u8(), Ordering::Relaxed);
    }

    /// GUI: the last tempo the host told, in BPM, if it has told one.
    pub fn tempo(&self) -> Option<f32> {
        let tempo = f32::from_bits(self.tempo.load(Ordering::Relaxed));
        (tempo > 0.0).then_some(tempo)
    }

    pub fn set_tempo(&self, tempo: f32) {
        self.tempo.store(tempo.to_bits(), Ordering::Relaxed);
    }

    /// MIDI control is silencing the pattern (Gate, no note held).
    pub fn is_silent(&self) -> bool {
        self.silent.load(Ordering::Relaxed)
    }

    pub fn set_silent(&self, silent: bool) {
        self.silent.store(silent, Ordering::Relaxed);
    }

    /// GUI: play row `row`'s note once (the ▶ button), whatever the transport does.
    pub fn request_preview(&self, row: usize) {
        self.previews.fetch_or(1 << row, Ordering::Relaxed);
    }

    /// Audio thread: the rows asked to be heard since the last call (bit `n` = row `n`).
    pub fn take_previews(&self) -> u16 {
        self.previews.swap(0, Ordering::Relaxed)
    }

    /// Auto-Advance: the pattern playing in `bar` (counted from the song start, 0-based) and
    /// the bar it started in. The chain is the patterns marked "In chain" in order A → H,
    /// each for its number of bars, repeated from the song start. None if no pattern is in the
    /// chain. Allocation-free, so the audio thread can call it.
    pub fn chain_at(&self, bar: i64) -> Option<(usize, i64)> {
        let total: i64 = self
            .slots
            .iter()
            .filter(|slot| slot.in_chain())
            .map(|slot| slot.bars() as i64)
            .sum();
        if total == 0 {
            return None;
        }
        let mut pos = bar.rem_euclid(total);
        for (p, slot) in self.slots.iter().enumerate() {
            if !slot.in_chain() {
                continue;
            }
            let bars = slot.bars() as i64;
            if pos < bars {
                return Some((p, bar - pos));
            }
            pos -= bars;
        }
        None
    }

    pub fn snapshot(&self) -> PatternState {
        PatternState {
            version: crate::state::STATE_VERSION,
            notes: self.notes(),
            accent_notes: self.accent_notes(),
            channels: self.channels(),
            mute: self.mute.load(Ordering::Relaxed),
            solo: self.solo.load(Ordering::Relaxed),
            names: self.names(),
            patterns: std::array::from_fn(|p| self.slots[p].snapshot()),
            playing: self.playing() as u8,
            auto_advance: self.auto_advance(),
            follow: self.follow(),
            midi_control: self.midi_control(),
            midi_latch: self.midi_latch(),
            midi_quantize: self.midi_quantize(),
            midi_base_note: self.midi_base_note(),
            midi_thru: self.midi_thru(),
            reset_note: self.reset_note(),
            play_mode: self.play_mode(),
            note_sync: self.note_sync(),
            synth: self.synth_state(),
        }
    }
}

impl<'a> PersistentField<'a, PatternState> for Pattern {
    fn set(&self, new_value: PatternState) {
        for (slot, state) in self.slots.iter().zip(&new_value.patterns) {
            slot.set(state);
        }
        self.set_synth_state(&new_value.synth);
        self.set_rows(&new_value.notes, &new_value.names);
        self.set_accent_notes(&new_value.accent_notes);
        self.set_channels(&new_value.channels);
        self.mute.store(new_value.mute, Ordering::Relaxed);
        self.solo.store(new_value.solo, Ordering::Relaxed);
        self.set_playing(new_value.playing as usize);
        self.queue(None);
        self.cancel_load();
        self.take_landed();
        self.set_auto_advance(new_value.auto_advance);
        self.set_follow(new_value.follow);
        self.set_midi_control(new_value.midi_control);
        self.set_midi_latch(new_value.midi_latch);
        self.set_midi_quantize(new_value.midi_quantize);
        self.set_midi_base_note(new_value.midi_base_note);
        self.set_midi_thru(new_value.midi_thru);
        self.set_reset_note(new_value.reset_note);
        self.set_play_mode(new_value.play_mode);
        self.set_note_sync(new_value.note_sync);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&PatternState) -> R,
    {
        f(&self.snapshot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Row 1 of pattern C with a bit of everything: steps, a row accent, a ratchet, a velocity,
    /// a gate and its own length.
    fn busy_row(pattern: &Pattern) -> RowSteps {
        let slot = pattern.slot(2);
        slot.set_step(1, 0, true);
        slot.set_step(1, 6, true);
        slot.set_row_accent(1, 6, true);
        slot.set_ratchet(1, 0, 3);
        slot.set_step_velocity(1, 6, 90);
        slot.set_step_gate(1, 0, 300);
        slot.set_row_length(1, 7);
        slot.row(1)
    }

    #[test]
    fn synth_mode_fills_the_rows_from_the_scale_and_drum_mode_gets_its_notes_back() {
        let pattern = Pattern::default();
        pattern.set_name(5, "");
        pattern.set_note(2, 61);
        let drums = pattern.notes();
        let steps = pattern.slot(0).snapshot();
        assert!(pattern.is_blank(5) && pattern.is_ghost_row(2));

        pattern.set_synth(true);
        assert_eq!(
            pattern.notes(),
            crate::synth::row_notes(crate::synth::DEFAULT_ROOT, crate::synth::DEFAULT_SCALE)
        );
        // Every row plays; no ghost notes; the patterns are untouched.
        assert!(!pattern.is_blank(5) && pattern.is_audible(5));
        assert!(!pattern.is_ghost_row(2));
        assert_eq!(pattern.slot(0).snapshot(), steps);

        // A new scale refills the rows; an octave moves them all, a hand-set note too.
        pattern.set_scale(45, Scale::PentatonicMinor);
        assert_eq!(pattern.note(NUM_ROWS - 1), 45);
        pattern.set_note(0, 110);
        assert!(pattern.shift_octave(true));
        assert_eq!((pattern.note(0), pattern.note(NUM_ROWS - 1)), (122, 57));
        assert_eq!(pattern.synth_root(), 57);
        assert!(
            !pattern.shift_octave(true),
            "122 + 12 is past 127: nothing moves"
        );
        assert_eq!(pattern.note(0), 122);

        pattern.set_synth(false);
        assert_eq!(pattern.notes(), drums);
        assert!(pattern.is_blank(5) && pattern.is_ghost_row(2));
        // Back to synth: the same root and scale as left.
        pattern.set_synth(true);
        assert_eq!(pattern.note(NUM_ROWS - 1), 57);
        assert_eq!(pattern.synth_scale(), Scale::PentatonicMinor);
    }

    #[test]
    fn a_gate_is_the_default_or_within_5_to_800_and_a_pattern_copy_keeps_it() {
        let pattern = Pattern::default();
        let slot = pattern.slot(0);
        for (set, got) in [(0, 0), (1, MIN_GATE), (45, 45), (900, MAX_GATE)] {
            slot.set_step_gate(3, 7, set);
            assert_eq!(slot.step_gate(3, 7), got);
        }
        slot.set_step_gate(3, 7, 250);
        // Copy and Paste of a whole pattern (its snapshot) brings it along; Clear empties it.
        pattern.slot(5).set_content(&slot.snapshot());
        assert_eq!(pattern.slot(5).step_gate(3, 7), 250);
        pattern.slot(5).clear();
        assert_eq!(pattern.slot(5).step_gate(3, 7), 0);
    }

    #[test]
    fn row_steps_copy_move_and_clear_and_the_row_itself_stays() {
        let pattern = Pattern::default();
        let slot = pattern.slot(2);
        slot.clear();
        let busy = busy_row(&pattern);
        let (names, notes, channels) = (pattern.names(), pattern.notes(), pattern.channels());
        slot.set_accent(6, true);

        // Paste into row 5 of another pattern: everything that goes with the steps.
        pattern.slot(4).set_row(5, &busy);
        let other = pattern.slot(4);
        assert!(other.is_on(5, 0) && other.is_on(5, 6));
        assert!(other.is_row_accent(5, 6));
        assert_eq!(other.ratchet(5, 0), 3);
        assert_eq!(other.step_velocity(5, 6), 90);
        assert_eq!(other.step_gate(5, 0), 300);
        assert_eq!(other.row_length(5), 7);
        assert!(!other.is_accent(6), "the accent lane is the pattern's own");

        // Move: rows 1 and 3 trade steps.
        slot.set_step(3, 2, true);
        let three = slot.row(3);
        slot.swap_rows(1, 3);
        assert_eq!(slot.row(3), busy);
        assert_eq!(slot.row(1), three);
        slot.swap_rows(1, 3);

        // Clear: nothing left but its length.
        slot.clear_row(1);
        assert_eq!(slot.row_steps(1), 0);
        assert_eq!(slot.row_accents(1), 0);
        assert_eq!(slot.ratchet(1, 0), 1);
        assert_eq!(slot.step_velocity(1, 6), 0);
        assert_eq!(slot.step_gate(1, 0), 0);
        assert_eq!(slot.row_length(1), 7);
        assert!(slot.is_accent(6));

        // Names, notes and channels never moved.
        assert_eq!(pattern.names(), names);
        assert_eq!(pattern.notes(), notes);
        assert_eq!(pattern.channels(), channels);
    }

    fn load_into(pattern: &Pattern, json: &str) {
        pattern.set(serde_json::from_str(json).expect("old state should deserialize"));
    }

    fn load(json: &str) -> Pattern {
        let pattern = Pattern::default();
        load_into(&pattern, json);
        pattern
    }

    #[test]
    fn state_without_ratchets_loads_with_one_hit_everywhere() {
        // Loading over a pattern that already has ratchets must reset them to one hit.
        let pattern = Pattern::default();
        pattern.slot(0).set_ratchet(0, 3, 4);
        pattern.slot(2).set_ratchet(0, 3, 4);
        load_into(
            &pattern,
            r#"{"steps":[4369,4112,21845,0,0,0,0,0],"notes":[36,37,38,39,40,41,42,43],
                "accent":1,"mute":0,"solo":0}"#,
        );
        for p in 0..NUM_PATTERNS {
            for row in 0..NUM_ROWS {
                for step in 0..NUM_STEPS {
                    assert_eq!(pattern.slot(p).ratchet(row, step), 1);
                }
            }
        }
        assert!(pattern.slot(0).is_on(0, 4));
        assert!(pattern.slot(0).is_accent(0));
        assert!(pattern.slot(2).is_empty());
    }

    #[test]
    fn oldest_state_without_accent_mute_solo_loads() {
        let pattern = load(r#"{"steps":[4369,0,0,0,0,0,0,0],"notes":[36,38,37,39,42,46,45,50]}"#);
        assert_eq!(pattern.note(1), 38);
        assert_eq!(pattern.slot(0).ratchet(0, 0), 1);
        assert!(!pattern.slot(0).is_accent(0));
    }

    #[test]
    fn row_accents_go_with_their_steps_and_copy_paste() {
        let pattern = Pattern::default();
        let a = pattern.slot(0);
        a.clear();
        a.set_row_accent(3, 7, true);
        assert!(a.is_on(3, 7) && a.is_row_accent(3, 7));
        let b = pattern.slot(1);
        b.set_content(&a.snapshot());
        assert!(b.is_row_accent(3, 7));
        a.set_step(3, 7, false);
        assert!(!a.is_row_accent(3, 7));
        b.set_row_steps(3, 0);
        assert!(!b.is_row_accent(3, 7));
        b.set_content(&a.snapshot());
        assert_eq!(b.row_accents(3), 0);
    }

    #[test]
    fn a_patterns_rate_follows_copy_paste_and_clear_but_not_import() {
        let pattern = Pattern::default();
        let a = pattern.slot(0);
        assert_eq!(a.rate(), None);
        assert_eq!(a.effective_rate(1), 1);
        a.set_rate(Some(3));
        assert_eq!((a.rate(), a.effective_rate(1)), (Some(3), 3));
        a.set_rate(Some(12));
        assert_eq!(a.rate(), Some(8)); // clamped to 1/32T
        a.set_rate(Some(0));

        // Copy / Paste.
        let b = pattern.slot(1);
        b.set_content(&a.snapshot());
        assert_eq!(b.rate(), Some(0));
        // Clear keeps it.
        a.clear();
        assert_eq!(a.rate(), Some(0));
        // Import (and its undo) leaves it alone.
        a.set_hits(&SlotState::empty());
        assert_eq!(a.rate(), Some(0));
        // Follow again.
        a.set_rate(None);
        assert_eq!(a.snapshot().rate, 0);
    }

    #[test]
    fn row_lengths_follow_copy_paste_import_and_clear() {
        let pattern = Pattern::default();
        let a = pattern.slot(0);
        a.set_length(12);
        a.set_row_length(2, 5);
        a.set_row_length(3, 40); // clamped
        assert_eq!(
            (a.row_length(0), a.row_length(2), a.row_length(3)),
            (0, 5, 32)
        );
        // Played: own length (or the pattern's), capped by Length.
        assert_eq!(a.played_row_length(0, 32), 12);
        assert_eq!(a.played_row_length(2, 32), 5);
        assert_eq!(a.played_row_length(3, 32), 32);
        assert_eq!(a.played_row_length(3, 16), 16);
        assert_eq!(a.played_row_length(2, 4), 4);
        assert_eq!(a.played_length(32), 12);

        // Copy / Paste.
        let b = pattern.slot(1);
        b.set_content(&a.snapshot());
        assert_eq!((b.row_length(2), b.row_length(3)), (5, 32));
        // Clear keeps them, like the length.
        a.clear();
        assert_eq!(a.row_length(2), 5);
        // Import writes 0 (follow) everywhere.
        a.set_hits(&SlotState::empty());
        assert!((0..NUM_ROWS).all(|row| a.row_length(row) == 0));
    }

    #[test]
    fn set_hits_and_rows_leave_accent_mute_solo_and_undo_restores() {
        let pattern = Pattern::default();
        let slot = pattern.slot(1);
        slot.set_accent(3, true);
        pattern.set_muted(1, true);
        pattern.set_soloed(2, true);
        slot.set_ratchet(0, 4, 3);
        slot.set_step_velocity(0, 4, 90);
        slot.set_bars(7);
        let before = pattern.snapshot();

        let mut hits = SlotState::empty();
        hits.steps[5] = 0b101;
        hits.velocities[5][2] = 77;
        hits.gates[5][2] = 40;
        hits.pans[5][2] = -60;
        hits.ratchets[5] = 0b11 << 4;
        hits.length = 32;
        let mut notes = DEFAULT_NOTES;
        notes[5] = 60;
        let mut names = default_names();
        names[5] = "Ride".into();
        slot.set_hits(&hits);
        pattern.set_rows(&notes, &names);

        assert!(slot.is_accent(3));
        assert!(pattern.is_muted(1));
        assert!(pattern.is_soloed(2));
        assert_eq!(slot.bars(), 7);
        assert_eq!(slot.row_steps(0), 0);
        assert_eq!(slot.ratchet(0, 4), 1);
        assert_eq!(slot.row_steps(5), 0b101);
        assert_eq!(slot.length(), 32);
        assert_eq!(pattern.note(5), 60);
        assert_eq!(pattern.name(5), "Ride");
        assert_eq!(slot.step_velocity(5, 2), 77);
        assert_eq!(slot.step_gate(5, 2), 40);
        assert_eq!(slot.step_pan(5, 2), -60);
        assert_eq!(slot.ratchet(5, 2), 4);
        // Other patterns untouched.
        assert_eq!(pattern.slot(0).row_steps(0), DEFAULT_STEPS[0]);

        slot.set_hits(&before.patterns[1]);
        pattern.set_rows(&before.notes, &before.names);
        assert_eq!(pattern.snapshot(), before);
    }

    #[test]
    fn copy_paste_and_clear() {
        let pattern = Pattern::default();
        let a = pattern.slot(0);
        a.set_accent(2, true);
        a.set_length(12);
        let copied = a.snapshot();
        let c = pattern.slot(2);
        c.set_bars(9);
        c.set_content(&copied);
        assert_eq!(c.row_steps(0), DEFAULT_STEPS[0]);
        assert!(c.is_accent(2));
        assert_eq!(c.length(), 12);
        assert_eq!(c.bars(), 9); // Auto-Advance settings aren't pasted
        assert!(!c.in_chain());
        c.clear();
        assert!(c.is_empty() && !c.is_accent(2));
        assert_eq!(c.length(), 12);
    }

    #[test]
    fn chain_follows_bars_and_skips_patterns_not_in_it() {
        let pattern = Pattern::default();
        // A (in chain by default) 2 bars, B not in chain, C 1 bar, E 3 bars: cycle of 6 bars.
        pattern.slot(0).set_bars(2);
        pattern.slot(2).set_in_chain(true);
        pattern.slot(2).set_bars(1);
        pattern.slot(4).set_in_chain(true);
        pattern.slot(4).set_bars(3);
        let at = |bar| pattern.chain_at(bar);
        assert_eq!(at(0), Some((0, 0)));
        assert_eq!(at(1), Some((0, 0)));
        assert_eq!(at(2), Some((2, 2)));
        assert_eq!(at(3), Some((4, 3)));
        assert_eq!(at(5), Some((4, 3)));
        assert_eq!(at(6), Some((0, 6)));
        // Far into the song, and before it (count-in): same answer as counting from 0.
        assert_eq!(at(6 * 100 + 4), Some((4, 603)));
        assert_eq!(at(-1), Some((4, -3)));
        for p in 0..NUM_PATTERNS {
            pattern.slot(p).set_in_chain(false);
        }
        assert_eq!(at(3), None);
    }

    #[test]
    fn queue_is_taken_once() {
        let pattern = Pattern::default();
        assert_eq!(pattern.take_queued(), None);
        pattern.queue(Some(3));
        assert_eq!(pattern.queued(), Some(3));
        assert_eq!(pattern.take_queued(), Some(3));
        assert_eq!(pattern.take_queued(), None);
    }

    #[test]
    fn note_names_follow_bitwig() {
        assert_eq!(note_name(36), "C1");
        assert_eq!(note_name(39), "D#1");
        assert_eq!(note_name(60), "C3");
        assert_eq!(note_name(0), "C-2");
        assert_eq!(note_name(11), "B-2");
        assert_eq!(note_name(127), "G8");
    }

    #[test]
    fn notes_clamp_and_round_trip() {
        let pattern = Pattern::default();
        pattern.set_note(3, 200);
        assert_eq!(pattern.note(3), 127);
        pattern.set_note(5, 0);
        let json = pattern.map(|state| serde_json::to_string(state).unwrap());
        let restored = load(&json);
        assert_eq!(restored.note(3), 127);
        assert_eq!(restored.note(5), 0);
        assert_eq!(restored.note(0), DEFAULT_NOTES[0]);
    }

    #[test]
    fn everything_round_trips() {
        let pattern = Pattern::default();
        for _ in 0..5 {
            pattern.slot(6).cycle_ratchet(2, 15);
        }
        pattern.slot(6).set_length(5);
        pattern.slot(6).set_bars(64);
        pattern.slot(6).set_in_chain(true);
        pattern.set_playing(6);
        pattern.set_auto_advance(true);
        pattern.set_follow(true);
        pattern.set_midi_control(true);
        pattern.set_midi_latch(true);
        pattern.set_midi_quantize(Quantize::Step);
        pattern.set_midi_base_note(60);
        pattern.set_midi_thru(false);
        let json = pattern.map(|state| serde_json::to_string(state).unwrap());
        let restored = load(&json);
        assert_eq!(restored.snapshot(), pattern.snapshot());
        assert_eq!(restored.slot(6).ratchet(2, 15), 2);
        assert_eq!(restored.playing(), 6);
        assert!(restored.auto_advance() && restored.follow());
        assert!(restored.midi_control() && restored.midi_latch() && !restored.midi_thru());
        assert_eq!(restored.midi_quantize(), Quantize::Step);
        assert_eq!(restored.midi_base_note(), 60);
    }

    #[test]
    fn a_typed_note_is_read_by_name_or_number() {
        for (text, note) in [
            ("C-2", 0),
            ("c1", 36),
            ("D#1", 39),
            ("Eb1", 39),
            ("G8", 127),
            ("A#-1", 22),
            (" 60 ", 60),
            ("200", 200),
        ] {
            assert_eq!(parse_note(text), Some(note), "{text}");
            if (0..=127).contains(&note) {
                assert_eq!(parse_note(&note_name(note as u8)), Some(note));
            }
        }
        assert_eq!(parse_note("H2"), None);
        assert_eq!(parse_note("C"), None);
    }

    #[test]
    fn a_waiting_load_lands_once_and_only_where_it_should() {
        let pattern = Pattern::default();
        let saved = SlotState {
            steps: [9; NUM_ROWS],
            ..SlotState::empty()
        };
        let before = pattern.slot(2).snapshot();
        pattern.load_at_bar(2, &saved);
        assert!(!pattern.land_load(0));
        assert_eq!(pattern.take_landed(), None);
        assert!(pattern.land_load(2) && !pattern.land_load(2));
        assert_eq!(pattern.slot(2).snapshot().steps, saved.steps);
        assert!(!pattern.cancel_load());
        assert_eq!(pattern.take_landed(), Some((2, before)));
        assert_eq!(pattern.take_landed(), None);
        // A project or preset loaded meanwhile: the load is off.
        pattern.load_at_bar(2, &saved);
        pattern.set(PatternState::default());
        assert!(!pattern.land_load(2));
    }

    /// Both threads at once: a pattern is never half one load and half another.
    #[test]
    fn loads_from_two_threads_stay_whole() {
        let pattern = Pattern::default();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    if pattern.land_load(0) {
                        let steps = pattern.slot(0).snapshot().steps;
                        assert!(steps.iter().all(|&row| row == steps[0]), "{steps:?}");
                    }
                }
            });
            for i in 0..20_000_u32 {
                let state = SlotState {
                    steps: [i; NUM_ROWS],
                    ..SlotState::empty()
                };
                pattern.load_at_bar(0, &state);
                if i % 3 == 0 {
                    std::thread::yield_now();
                }
            }
            done.store(true, Ordering::Relaxed);
        });
    }
}
