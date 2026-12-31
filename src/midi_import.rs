//! MIDI file import: read a standard MIDI file and turn it into the pattern's rows.
//!
//! Runs on the GUI thread only. The result is the rows' notes and names (written with
//! [`crate::pattern::Pattern::set_rows`]) and one pattern's steps, ratchets, velocities and length
//! per bar range (written with [`crate::pattern::Slot::set_hits`]). Accent, mute and solo are
//! left alone.
//!
//! - Every note-on on every track and channel counts. Timing is assumed to be 4/4 (the panel
//!   warns when the file says otherwise).
//! - Hits are quantized to the nearest sixteenth; one or two bars are imported, from any bar.
//! - 2–4 evenly spaced hits of one note within one step become a ratchet on that step.
//! - Several hits on the same row and step merge: the loudest velocity and most hits win.
//! - Note lengths become the steps' gates: exactly as exported from a Drumany file (its label
//!   says how much swing is baked in), otherwise the length in steps (per ratchet hit).

use crate::export_tag::Tag;
use crate::pattern::{
    clamp_gate, note_name, DEFAULT_GATE, DEFAULT_NAMES, DEFAULT_NOTES, MAX_RATCHET, NUM_ROWS,
    NUM_STEPS,
};
use crate::state::SlotState;
use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};
use std::collections::BTreeMap;

const STEPS_PER_BEAT: u32 = 4;
const STEPS_PER_BAR: usize = 16;
/// Hits of one note that start within this part of a step from the first are ratchet candidates.
const RATCHET_WINDOW: f64 = 0.9;
/// How far (as a fraction of the even spacing) each gap may be off and still count as a ratchet.
const RATCHET_TOLERANCE: f64 = 0.2;

/// How the file's notes are mapped to rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Guess from the notes used.
    Auto,
    /// Bitwig Drum Machine layout (36 = Kick, 37 = Snare, …): notes are kept as they are.
    Bitwig,
    /// General MIDI drums (Cubase and most other DAWs): mapped onto the Bitwig layout.
    Gm,
    /// Synth mode: the file's notes as they are, one row each, the highest at the top. Not one
    /// of the panel's choices: the import uses it whenever Drumany is in synth mode.
    Synth,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Auto, Mode::Bitwig, Mode::Gm];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Auto => "Auto",
            Mode::Bitwig => "Bitwig",
            Mode::Gm => "General MIDI",
            Mode::Synth => "Synth",
        }
    }
}

/// One note-on read from the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Position in steps (sixteenths) from the start of the file, not yet quantized.
    pub pos: f64,
    pub note: u8,
    pub velocity: u8,
    /// How long the note sounds, in steps, if the file ends it.
    pub length: Option<f64>,
}

/// The note-ons of a MIDI file and how long it is.
#[derive(Debug)]
pub struct MidiFile {
    /// Every note-on, sorted by position.
    pub hits: Vec<Hit>,
    /// Length in 4/4 bars (at least 1): up to the last hit or the end of the longest track.
    pub bars: usize,
    /// Time signatures in the file other than 4/4, as (numerator, denominator), in order.
    pub other_time_signatures: Vec<(u8, u16)>,
    /// The label of a file exported by Drumany (see [`crate::export_tag`]).
    pub tag: Option<Tag>,
}

/// Read every note-on in a standard MIDI file.
pub fn read(bytes: &[u8]) -> Result<MidiFile, String> {
    let smf =
        Smf::parse(bytes).map_err(|e| (crate::i18n::t().could_not_read_midi)(&e.to_string()))?;
    let ticks_per_beat = match smf.header.timing {
        Timing::Metrical(ticks) if ticks.as_int() > 0 => ticks.as_int() as f64,
        Timing::Metrical(_) => return Err(crate::i18n::t().midi_no_timing.into()),
        Timing::Timecode(..) => return Err(crate::i18n::t().midi_smpte.into()),
    };
    let ticks_per_step = ticks_per_beat / STEPS_PER_BEAT as f64;

    let mut hits = Vec::new();
    let mut other_time_signatures = Vec::new();
    let mut texts = Vec::new();
    let mut end_tick: u64 = 0;
    for track in &smf.tracks {
        let mut tick: u64 = 0;
        // Notes sounding in this track, by (channel, key): (index in `hits`, start tick), first
        // started first.
        let mut open: BTreeMap<(u8, u8), Vec<(usize, u64)>> = BTreeMap::new();
        let end = |hits: &mut Vec<Hit>, index: usize, start: u64, now: u64| {
            hits[index].length = Some((now - start) as f64 / ticks_per_step);
        };
        for event in track {
            tick += event.delta.as_int() as u64;
            match event.kind {
                TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOn { key, vel },
                } if vel.as_int() > 0 => {
                    // The same note again before its note-off: the old one ends here.
                    let sounding = open.entry((channel.as_int(), key.as_int())).or_default();
                    for (index, start) in sounding.drain(..) {
                        end(&mut hits, index, start, tick);
                    }
                    sounding.push((hits.len(), tick));
                    hits.push(Hit {
                        pos: tick as f64 / ticks_per_step,
                        note: key.as_int(),
                        velocity: vel.as_int(),
                        length: None,
                    });
                }
                // (Velocity 0 is a note-off.)
                TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOff { key, .. } | MidiMessage::NoteOn { key, .. },
                } => {
                    if let Some(sounding) = open.get_mut(&(channel.as_int(), key.as_int())) {
                        if !sounding.is_empty() {
                            let (index, start) = sounding.remove(0);
                            end(&mut hits, index, start, tick);
                        }
                    }
                }
                TrackEventKind::Meta(MetaMessage::TimeSignature(numerator, power, ..)) => {
                    let signature = (numerator, 1u16 << power.min(15));
                    if signature != (4, 4) && !other_time_signatures.contains(&signature) {
                        other_time_signatures.push(signature);
                    }
                }
                TrackEventKind::Meta(MetaMessage::Text(text)) => {
                    texts.push(String::from_utf8_lossy(text).into_owned());
                }
                _ => {}
            }
        }
        end_tick = end_tick.max(tick);
    }
    hits.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.note.cmp(&b.note)));
    if hits.is_empty() {
        return Err(crate::i18n::t().midi_no_notes.into());
    }

    // The bar of the last (quantized) hit, or the bar the tracks end in, whichever is later.
    // An end exactly on a bar line doesn't start a new bar.
    // (Quantized as the import does: a ratchet on the last step is on that step, not the next.)
    let mut notes: Vec<u8> = hits.iter().map(|h| h.note).collect();
    notes.sort_unstable();
    notes.dedup();
    let last_step = notes
        .into_iter()
        .flat_map(|note| {
            let of_note: Vec<Hit> = hits.iter().copied().filter(|h| h.note == note).collect();
            quantize(&of_note)
        })
        .map(|(step, ..)| step.max(0) as usize)
        .max()
        .unwrap_or(0);
    let end_step = (end_tick as f64 / ticks_per_step).round() as usize;
    let bars = (last_step / STEPS_PER_BAR + 1)
        .max(end_step.div_ceil(STEPS_PER_BAR))
        .max(1);
    Ok(MidiFile {
        hits,
        bars,
        other_time_signatures,
        tag: Tag::parse(&texts),
    })
}

/// What Auto makes of a file: a mode, or none when the two layouts score about the same, and
/// why.
#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    pub mode: Option<Mode>,
    pub why: String,
}

/// How many points ahead a layout must be for Auto to choose it.
const SURE: u32 = 2;

/// Auto's guess, from how the notes are played: points for each layout, the reasons for the
/// winner. Kick is 36 in both; what tells them apart is which notes are the snare and the
/// hi-hat (Bitwig: 37 and 38, GM: 38 and 42), and notes only GM uses.
pub fn guess_mode(hits: &[Hit]) -> Guess {
    let t = crate::i18n::t();
    let mut steps: BTreeMap<u8, Vec<i64>> = BTreeMap::new();
    for hit in hits {
        steps
            .entry(hit.note)
            .or_default()
            .push(hit.pos.round() as i64);
    }
    for list in steps.values_mut() {
        list.sort_unstable();
        list.dedup();
    }
    let counts: BTreeMap<u8, usize> = steps.iter().map(|(&n, s)| (n, s.len())).collect();
    let count = |note: u8| counts.get(&note).copied().unwrap_or(0);
    let empty = Vec::new();
    let steps_of = |note: u8| steps.get(&note).unwrap_or(&empty);

    // Nothing to choose: both layouts give the same rows (a kick alone, say).
    let (bitwig, gm) = (bitwig_layout(&counts), gm_layout(&counts));
    if bitwig.row_of == gm.row_of && bitwig.rows == gm.rows {
        return Guess {
            mode: Some(Mode::Bitwig),
            why: t.why_same_rows.into(),
        };
    }

    // (points, for GM, why)
    let mut evidence: Vec<(u32, bool, String)> = Vec::new();
    if on_backbeat(steps_of(37)) {
        evidence.push((3, false, t.why_main_snare_37.into()));
    } else if count(37) >= 4 {
        evidence.push((1, false, t.why_often_37.into()));
    }
    if count(37) > 0 && count(39) > 0 {
        evidence.push((1, false, t.why_37_39.into()));
    }
    if steady(steps_of(38)) {
        evidence.push((2, false, (t.why_steady)(38)));
    }
    if on_backbeat(steps_of(38)) {
        evidence.push((3, true, (t.why_backbeat)(38)));
    }
    if steady(steps_of(42)) {
        evidence.push((2, true, (t.why_steady)(42)));
    }
    let list = |notes: Vec<u8>| {
        notes
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let outside: Vec<u8> = counts
        .keys()
        .copied()
        .filter(|n| !(36..=51).contains(n))
        .collect();
    if !outside.is_empty() {
        evidence.push((3, true, (t.why_outside)(&list(outside))));
    }
    let typical: Vec<u8> = [40, 49, 51].into_iter().filter(|&n| count(n) > 0).collect();
    if !typical.is_empty() {
        evidence.push((1, true, (t.why_typical_gm)(&list(typical))));
    }

    let points = |for_gm: bool| -> u32 {
        evidence
            .iter()
            .filter(|(_, gm, _)| *gm == for_gm)
            .map(|(points, ..)| points)
            .sum()
    };
    let (for_bitwig, for_gm) = (points(false), points(true));
    if for_bitwig.abs_diff(for_gm) < SURE {
        return Guess {
            mode: None,
            why: t.guess_uncertain.into(),
        };
    }
    let gm_wins = for_gm > for_bitwig;
    let mut reasons: Vec<&(u32, bool, String)> = evidence
        .iter()
        .filter(|(_, gm, _)| *gm == gm_wins)
        .collect();
    reasons.sort_by_key(|(points, ..)| std::cmp::Reverse(*points));
    Guess {
        mode: Some(if gm_wins { Mode::Gm } else { Mode::Bitwig }),
        why: reasons
            .iter()
            .take(2)
            .map(|(.., why)| why.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// A snare's place: at least two hits, and at least half of them on beats 2 and 4.
fn on_backbeat(steps: &[i64]) -> bool {
    let on = steps
        .iter()
        .filter(|&&step| matches!(step.rem_euclid(STEPS_PER_BAR as i64), 4 | 12))
        .count();
    on >= 2 && on * 2 >= steps.len()
}

/// A hi-hat's way: at least 6 hits, three in four of them a 16th, an 8th or a quarter apart.
fn steady(steps: &[i64]) -> bool {
    if steps.len() < 6 {
        return false;
    }
    let gaps: Vec<i64> = steps.windows(2).map(|pair| pair[1] - pair[0]).collect();
    [1, 2, 4]
        .into_iter()
        .any(|gap| gaps.iter().filter(|&&g| g == gap).count() * 4 >= gaps.len() * 3)
}

/// Which bars of the file to import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarRange {
    /// First bar, counted from 1.
    pub from: usize,
    /// 1 or 2 bars.
    pub count: usize,
}

impl Default for BarRange {
    fn default() -> Self {
        Self { from: 1, count: 2 }
    }
}

impl BarRange {
    /// Keep the range inside a file of `bars` bars: `from` at most the last bar, and only one bar
    /// when `from` is the last.
    pub fn clamped(self, bars: usize) -> Self {
        let bars = bars.max(1);
        let from = self.from.clamp(1, bars);
        let count = self
            .count
            .clamp(1, NUM_STEPS / STEPS_PER_BAR)
            .min(bars - from + 1);
        Self { from, count }
    }

    /// "bars 3–4" or "bar 5" (in the language in use).
    pub fn label(self) -> String {
        (crate::i18n::t().bar_range)(self.from, self.from + self.count - 1)
    }

    /// "3–4" or "5".
    pub fn numbers(self) -> String {
        if self.count == 1 {
            self.from.to_string()
        } else {
            format!("{}–{}", self.from, self.from + self.count - 1)
        }
    }
}

/// A note that didn't get a row.
#[derive(Clone, Debug, PartialEq)]
pub struct Dropped {
    pub note: u8,
    pub name: String,
    pub hits: usize,
}

/// A row the import fills, and the file notes that go there.
#[derive(Clone, Debug, PartialEq)]
pub struct RowSource {
    pub row: usize,
    pub name: String,
    pub notes: Vec<u8>,
    pub hits: usize,
}

/// What an import will do, ready to apply.
#[derive(Debug)]
pub struct Imported {
    /// The mode actually used (never Auto).
    pub mode: Mode,
    /// The bars imported, one range per pattern (clamped to the file).
    pub ranges: Vec<BarRange>,
    /// Every row's note and name (shared by all patterns).
    pub notes: [u8; NUM_ROWS],
    pub names: [String; NUM_ROWS],
    /// One per range: steps, ratchets, velocities, pan (a Drumany export's) and length (16 per bar). Accent and the
    /// Auto-Advance settings are unused.
    pub patterns: Vec<SlotState>,
    /// The rows that get steps, in row order.
    pub row_sources: Vec<RowSource>,
    /// Number of rows that get steps.
    pub used_rows: usize,
    /// Note-ons in the ranges (ratchet hits counted one by one), dropped notes included.
    pub hits_in_range: usize,
    /// Notes left out because there were more than 16 rows' worth.
    pub dropped: Vec<Dropped>,
    /// From a Drumany export's label: every row's accent note.
    pub accent_notes: Option<[Option<u8>; NUM_ROWS]>,
    /// From a Drumany export's label: every row's MIDI channel (0–15).
    pub channels: Option<[u8; NUM_ROWS]>,
}

impl Imported {
    /// "bars 3–4", or for several patterns "bars 1–8".
    pub fn bars_label(&self) -> String {
        match (self.ranges.first(), self.ranges.last()) {
            (Some(first), Some(last)) => BarRange {
                from: first.from,
                count: last.from + last.count - first.from,
            }
            .label(),
            _ => String::new(),
        }
    }
}

/// "Split across patterns": `range` (from bar, bars per pattern), then the same number of bars
/// again for each following pattern, until the file ends or `patterns` ranges are made. The
/// last range may be a bar shorter if the file ends there.
pub fn distribute(range: BarRange, bars: usize, patterns: usize) -> Vec<BarRange> {
    let first = range.clamped(bars);
    let mut ranges = Vec::new();
    let mut from = first.from;
    while from <= bars && ranges.len() < patterns {
        ranges.push(
            BarRange {
                from,
                count: range.count,
            }
            .clamped(bars),
        );
        from += range.count.max(1);
    }
    ranges
}

/// (step, ratchet hits, velocity, gate) of one note in one range.
type StepHit = (usize, u8, u8, u16);

/// Turn the hits of `ranges` into rows in `mode`, one pattern per range (Auto is resolved with
/// [`guess_mode`] over the whole file, so the guess doesn't change with the range). The rows
/// (notes and names) are shared, so they are laid out once over all the ranges together.
pub fn build(file: &MidiFile, mode: Mode, ranges: &[BarRange]) -> Imported {
    // A Drumany export (with Auto): its own rows, no guessing.
    let tag = file.tag.as_ref().filter(|_| mode == Mode::Auto);
    let mode = match (mode, tag) {
        (Mode::Auto, Some(tag)) if tag.gm => Mode::Gm,
        (Mode::Auto, Some(_)) => Mode::Bitwig,
        // (An uncertain guess: the panel waits for a choice; Bitwig keeps the notes as they are.)
        (Mode::Auto, None) => guess_mode(&file.hits).mode.unwrap_or(Mode::Bitwig),
        (mode, _) => mode,
    };
    let ranges: Vec<BarRange> = ranges.iter().map(|r| r.clamped(file.bars)).collect();

    // Quantize each note over the whole file (so a ratchet or a slightly early hit at a range's
    // edge is judged the same as anywhere else), then keep what lands in each range.
    // by_note[note][range] = (step in that range, ratchet, velocity).
    let mut by_note: BTreeMap<u8, Vec<Vec<StepHit>>> = BTreeMap::new();
    let mut notes: Vec<u8> = file.hits.iter().map(|h| h.note).collect();
    notes.sort_unstable();
    notes.dedup();
    for note in notes {
        let note_hits: Vec<Hit> = file
            .hits
            .iter()
            .copied()
            .filter(|h| h.note == note)
            .collect();
        // Note lengths as gates: a Drumany export's exactly (with its swing), others in steps.
        let swing = file
            .tag
            .as_ref()
            .map_or(0.0, |tag| tag.swing as f64 / 10_000.0);
        // (The Gate knob scaled every length: take it back out.)
        let gate_scale = file.tag.as_ref().map_or(1.0, |tag| {
            tag.gate as f64 / crate::pattern::DEFAULT_GATE as f64
        });
        let quantized: Vec<(i64, u8, u8, u16)> = quantize(&note_hits)
            .into_iter()
            .map(|(step, ratchet, velocity, length)| {
                let gate = length.map_or(0, |length| {
                    gate_of(length / gate_scale, step, ratchet, swing)
                });
                (step, ratchet, velocity, gate)
            })
            .collect();
        let per_range: Vec<Vec<StepHit>> = ranges
            .iter()
            .map(|range| {
                let start = ((range.from - 1) * STEPS_PER_BAR) as i64;
                let steps = (range.count * STEPS_PER_BAR) as i64;
                quantized
                    .iter()
                    .filter(|&&(step, ..)| (start..start + steps).contains(&step))
                    .map(|&(step, ratchet, velocity, gate)| {
                        ((step - start) as usize, ratchet, velocity, gate)
                    })
                    .collect()
            })
            .collect();
        if per_range.iter().any(|hits| !hits.is_empty()) {
            by_note.insert(note, per_range);
        }
    }
    let counts: BTreeMap<u8, usize> = by_note
        .iter()
        .map(|(&note, ranges)| {
            let hits = ranges.iter().flatten().map(|&(_, r, ..)| r as usize).sum();
            (note, hits)
        })
        .collect();

    // Which row each file note goes to, and that row's note and name.
    let mut layout = match (tag, mode) {
        (_, Mode::Synth) => synth_layout(&counts),
        (Some(tag), _) => tag_layout(tag),
        (None, Mode::Gm) => gm_layout(&counts),
        (None, _) => bitwig_layout(&counts),
    };
    // (The label names every row's note, played or not.)
    layout.row_of.retain(|note, _| counts.contains_key(note));

    let mut row_notes = DEFAULT_NOTES;
    let mut names = DEFAULT_NAMES.map(String::from);
    for (row, target) in layout.rows.iter().enumerate() {
        if let Some((note, name)) = target {
            row_notes[row] = *note;
            names[row] = name.clone();
        }
    }

    let patterns = ranges
        .iter()
        .enumerate()
        .map(|(i, range)| {
            let mut slot = SlotState {
                length: (range.count * STEPS_PER_BAR) as u8,
                ..SlotState::empty()
            };
            for (&note, &row) in &layout.row_of {
                for &(step, ratchet, velocity, gate) in &by_note[&note][i] {
                    let bit = 1u32 << step;
                    let (old_ratchet, old_velocity, old_gate) = if slot.steps[row] & bit != 0 {
                        (
                            ((slot.ratchets[row] >> (2 * step)) & 0b11) as u8 + 1,
                            slot.velocities[row][step],
                            slot.gates[row][step],
                        )
                    } else {
                        (1, 0, 0)
                    };
                    slot.steps[row] |= bit;
                    let ratchet = ratchet.max(old_ratchet);
                    slot.ratchets[row] = (slot.ratchets[row] & !(0b11 << (2 * step)))
                        | (((ratchet - 1) as u64) << (2 * step));
                    slot.velocities[row][step] = velocity.max(old_velocity);
                    slot.gates[row][step] = gate.max(old_gate);
                    let at = ((range.from - 1) * STEPS_PER_BAR + step) as i64;
                    if let Some(&pan) = tag.and_then(|tag| tag.pans.get(&(row, at))) {
                        slot.pans[row][step] = pan;
                    }
                }
            }
            slot
        })
        .collect();

    let row_sources: Vec<RowSource> = (0..NUM_ROWS)
        .filter_map(|row| {
            let notes: Vec<u8> = layout
                .row_of
                .iter()
                .filter(|&(_, &r)| r == row)
                .map(|(&note, _)| note)
                .collect();
            (!notes.is_empty()).then(|| RowSource {
                row,
                name: names[row].clone(),
                hits: notes.iter().map(|note| counts[note]).sum(),
                notes,
            })
        })
        .collect();

    Imported {
        mode,
        accent_notes: tag.map(|tag| std::array::from_fn(|row| tag.rows[row].accent)),
        channels: tag.map(|tag| std::array::from_fn(|row| tag.rows[row].channel)),
        ranges,
        notes: row_notes,
        names,
        patterns,
        used_rows: row_sources.len(),
        row_sources,
        hits_in_range: counts.values().sum(),
        dropped: layout.dropped,
    }
}

/// A note `length` steps long on `step` with `ratchet` hits as a gate: a percent of the time to
/// the next hit (the step, longer on an even step and shorter on an odd one by `swing`, split by
/// the hits). The default length (90 %) is the default (0).
fn gate_of(length: f64, step: i64, ratchet: u8, swing: f64) -> u16 {
    let step_length = if step.rem_euclid(2) == 1 {
        1.0 - swing
    } else {
        1.0 + swing
    };
    let interval = step_length / ratchet.max(1) as f64;
    let percent = (length / interval * 100.0).round();
    match percent.clamp(0.0, u16::MAX as f64) as u16 {
        DEFAULT_GATE => 0,
        gate => clamp_gate(gate.max(1)),
    }
}

/// Hits of one note → (step, ratchet hits, velocity, the first hit's length). Steps are counted
/// from position 0 and can be negative or past the pattern; the caller picks the range.
fn quantize(hits: &[Hit]) -> Vec<(i64, u8, u8, Option<f64>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < hits.len() {
        let first = hits[i];
        let step = first.pos.round() as i64;
        // Hits starting within most of a step from this one: a ratchet if evenly spaced.
        let group = hits[i..]
            .iter()
            .take_while(|h| h.pos - first.pos < RATCHET_WINDOW)
            .count();
        if (2..=MAX_RATCHET as usize).contains(&group) && evenly_spaced(&hits[i..i + group]) {
            out.push((step, group as u8, first.velocity, first.length));
            i += group;
        } else {
            // A single hit (or a flam/uneven cluster: the others quantize on their own).
            out.push((step, 1, first.velocity, first.length));
            i += 1;
        }
    }
    out
}

/// Are these hits spread evenly over one step (gap ≈ 1/n step)?
fn evenly_spaced(group: &[Hit]) -> bool {
    let spacing = 1.0 / group.len() as f64;
    group
        .windows(2)
        .all(|pair| ((pair[1].pos - pair[0].pos) - spacing).abs() <= spacing * RATCHET_TOLERANCE)
}

/// A Drumany export's rows, as its label says: each row's note in the file (and, with the rows'
/// own notes, its accent note) goes to that row. Every row gets its note and name back.
fn tag_layout(tag: &Tag) -> Layout {
    let mut row_of = BTreeMap::new();
    // Blank rows (no name) play nothing, so they never take a note from a row that plays.
    let playing = || {
        tag.rows
            .iter()
            .enumerate()
            .filter(|(_, tagged)| !tagged.name.trim().is_empty())
    };
    for (row, tagged) in playing() {
        row_of.entry(tagged.file_note).or_insert(row);
    }
    if !tag.gm {
        for (row, tagged) in playing() {
            if let Some(accent) = tagged.accent {
                row_of.entry(accent).or_insert(row);
            }
        }
    }
    Layout {
        row_of,
        rows: std::array::from_fn(|row| Some((tag.rows[row].note, tag.rows[row].name.clone()))),
        dropped: Vec::new(),
    }
}

struct Layout {
    /// File note → row.
    row_of: BTreeMap<u8, usize>,
    /// Per row: the note and name to set, or None to leave the default.
    rows: [Option<(u8, String)>; NUM_ROWS],
    dropped: Vec<Dropped>,
}

/// (note, hits) pairs.
type NoteCounts = Vec<(u8, usize)>;

/// The `keep` most used of `notes` (ties: lower note first) and the rest.
fn most_used(notes: NoteCounts, keep: usize) -> (NoteCounts, NoteCounts) {
    let mut sorted = notes;
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let rest = sorted.split_off(keep.min(sorted.len()));
    (sorted, rest)
}

/// Notes as they are: 36–51 on their own row (row = note − 36), other notes in the free rows in
/// ascending order. Kick/Snare/HH Closed/HH Open for 36–39, otherwise "Pad N".
/// Synth mode: the (up to 16 most used) notes as they are, the highest on row 1. Rows left over
/// go on down by semitones below the lowest, so every row has a note.
fn synth_layout(counts: &BTreeMap<u8, usize>) -> Layout {
    let (kept, rest) = most_used(counts.iter().map(|(&n, &c)| (n, c)).collect(), NUM_ROWS);
    let mut notes: Vec<u8> = kept.iter().map(|&(note, _)| note).collect();
    notes.sort_unstable_by(|a, b| b.cmp(a));
    let mut rows: [Option<(u8, String)>; NUM_ROWS] = Default::default();
    let mut row_of = BTreeMap::new();
    for (row, &note) in notes.iter().enumerate() {
        rows[row] = Some((note, note_name(note)));
        row_of.insert(note, row);
    }
    let mut below = notes.last().copied().unwrap_or(60);
    for row in rows.iter_mut().skip(notes.len()) {
        below = below.saturating_sub(1);
        *row = Some((below, note_name(below)));
    }
    Layout {
        row_of,
        rows,
        dropped: rest
            .into_iter()
            .map(|(note, hits)| Dropped {
                note,
                name: note_name(note),
                hits,
            })
            .collect(),
    }
}

fn bitwig_layout(counts: &BTreeMap<u8, usize>) -> Layout {
    let (kept, rest) = most_used(counts.iter().map(|(&n, &c)| (n, c)).collect(), NUM_ROWS);
    let mut rows: [Option<(u8, String)>; NUM_ROWS] = Default::default();
    let mut row_of = BTreeMap::new();
    let mut others: Vec<u8> = Vec::new();
    for &(note, _) in &kept {
        match DEFAULT_NOTES.iter().position(|&n| n == note) {
            Some(row) => {
                rows[row] = Some((note, DEFAULT_NAMES[row].to_owned()));
                row_of.insert(note, row);
            }
            None => others.push(note),
        }
    }
    others.sort_unstable();
    // There are at most 16 kept notes, so there is always a free row.
    let free: Vec<usize> = (0..NUM_ROWS).filter(|&row| rows[row].is_none()).collect();
    for (note, row) in others.into_iter().zip(free) {
        rows[row] = Some((note, note_name(note)));
        row_of.insert(note, row);
    }
    Layout {
        row_of,
        rows,
        dropped: rest
            .into_iter()
            .map(|(note, hits)| Dropped {
                note,
                name: note_name(note),
                hits,
            })
            .collect(),
    }
}

/// GM onto the Bitwig layout: kick, snare and hi-hats on rows 1–4 (notes 36–39), every other GM
/// note (pedal hi-hat, a second kick or snare too) on its own row after them, in note order, with
/// notes 40, 41, 42 … and its GM name.
fn gm_layout(counts: &BTreeMap<u8, usize>) -> Layout {
    const CORE: usize = 4;
    // Bass Drum 2 and Electric Snare share the kick's and snare's rows only when the file has no
    // 36 or 38: two different kicks or snares get rows of their own.
    let core_row = |note: u8| match note {
        36 => Some(0),
        35 if !counts.contains_key(&36) => Some(0),
        38 => Some(1),
        40 if !counts.contains_key(&38) => Some(1),
        42 => Some(2),
        46 => Some(3),
        _ => None,
    };
    let mut rows: [Option<(u8, String)>; NUM_ROWS] = Default::default();
    let mut row_of = BTreeMap::new();
    let mut extras = Vec::new();
    for (&note, &count) in counts {
        match core_row(note) {
            Some(row) => {
                rows[row] = Some((DEFAULT_NOTES[row], DEFAULT_NAMES[row].to_owned()));
                row_of.insert(note, row);
            }
            None => extras.push((note, count)),
        }
    }
    let (mut kept, rest) = most_used(extras, NUM_ROWS - CORE);
    kept.sort_unstable();
    for (i, &(note, _)) in kept.iter().enumerate() {
        let row = CORE + i;
        rows[row] = Some((DEFAULT_NOTES[row], gm_name(note)));
        row_of.insert(note, row);
    }
    Layout {
        row_of,
        rows,
        dropped: rest
            .into_iter()
            .map(|(note, hits)| Dropped {
                note,
                name: gm_name(note),
                hits,
            })
            .collect(),
    }
}

/// Short General MIDI drum name (at most 16 characters), or the note name outside 35–81.
pub fn gm_name(note: u8) -> String {
    const NAMES: [&str; 47] = [
        "Bass Drum 2",    // 35
        "Bass Drum",      // 36
        "Side Stick",     // 37
        "Snare",          // 38
        "Hand Clap",      // 39
        "Electric Snare", // 40
        "Low Floor Tom",  // 41
        "HH Closed",      // 42
        "High Floor Tom", // 43
        "HH Pedal",       // 44
        "Low Tom",        // 45
        "HH Open",        // 46
        "Low-Mid Tom",    // 47
        "Hi-Mid Tom",     // 48
        "Crash 1",        // 49
        "High Tom",       // 50
        "Ride",           // 51
        "China",          // 52
        "Ride Bell",      // 53
        "Tambourine",     // 54
        "Splash",         // 55
        "Cowbell",        // 56
        "Crash 2",        // 57
        "Vibraslap",      // 58
        "Ride 2",         // 59
        "Hi Bongo",       // 60
        "Low Bongo",      // 61
        "Mute Hi Conga",  // 62
        "Open Hi Conga",  // 63
        "Low Conga",      // 64
        "High Timbale",   // 65
        "Low Timbale",    // 66
        "High Agogo",     // 67
        "Low Agogo",      // 68
        "Cabasa",         // 69
        "Maracas",        // 70
        "Short Whistle",  // 71
        "Long Whistle",   // 72
        "Short Guiro",    // 73
        "Long Guiro",     // 74
        "Claves",         // 75
        "Hi Wood Block",  // 76
        "Low Wood Block", // 77
        "Mute Cuica",     // 78
        "Open Cuica",     // 79
        "Mute Triangle",  // 80
        "Open Triangle",  // 81
    ];
    match note {
        35..=81 => NAMES[(note - 35) as usize].to_owned(),
        _ => note_name(note),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GM: &[u8] = include_bytes!("../tests/fixtures/midi/gm-1bar.mid");
    const BITWIG: &[u8] = include_bytes!("../tests/fixtures/midi/bitwig-2bars.mid");
    const RATCHETS: &[u8] = include_bytes!("../tests/fixtures/midi/ratchets.mid");
    const LONG: &[u8] = include_bytes!("../tests/fixtures/midi/long-4bars.mid");
    const MANY: &[u8] = include_bytes!("../tests/fixtures/midi/gm-many-notes.mid");
    const EIGHT: &[u8] = include_bytes!("../tests/fixtures/midi/eight-bars.mid");
    const WALTZ: &[u8] = include_bytes!("../tests/fixtures/midi/waltz-3-4.mid");

    fn steps_of(bits: u32) -> Vec<usize> {
        (0..NUM_STEPS).filter(|s| bits & (1 << s) != 0).collect()
    }

    /// One imported pattern with the shared rows, for short assertions.
    struct Rows {
        notes: [u8; NUM_ROWS],
        names: [String; NUM_ROWS],
        steps: [u32; NUM_ROWS],
        ratchets: [u64; NUM_ROWS],
        velocities: [[u8; NUM_STEPS]; NUM_ROWS],
    }

    impl Rows {
        fn of(imported: &Imported, pattern: usize) -> Self {
            let slot = &imported.patterns[pattern];
            Self {
                notes: imported.notes,
                names: imported.names.clone(),
                steps: slot.steps,
                ratchets: slot.ratchets,
                velocities: slot.velocities,
            }
        }
    }

    fn ratchet(rows: &Rows, row: usize, step: usize) -> u8 {
        ((rows.ratchets[row] >> (2 * step)) & 0b11) as u8 + 1
    }

    /// Hits on these (note, steps) for `bars` bars.
    fn beat(notes: &[(u8, &[usize])], bars: usize) -> Vec<Hit> {
        let mut hits = Vec::new();
        for bar in 0..bars {
            for &(note, steps) in notes {
                for &step in steps {
                    hits.push(Hit {
                        pos: (bar * STEPS_PER_BAR + step) as f64,
                        note,
                        velocity: 100,
                        length: None,
                    });
                }
            }
        }
        hits
    }

    const EIGHTHS: &[usize] = &[0, 2, 4, 6, 8, 10, 12, 14];

    #[test]
    fn a_ratchet_on_the_last_step_is_no_extra_bar() {
        let mut bytes = Vec::new();
        let ratchet = [(15.0, 36), (15.5, 36)];
        test_file(&ratchet, 16.0).write_std(&mut bytes).unwrap();
        assert_eq!(read(&bytes).unwrap().bars, 1);
        // A single hit there is the next bar's downbeat, played early.
        let mut bytes = Vec::new();
        test_file(&[(15.6, 36)], 16.0)
            .write_std(&mut bytes)
            .unwrap();
        assert_eq!(read(&bytes).unwrap().bars, 2);
    }

    /// A one-track file with these (step, note) hits, ending at step `end`.
    fn test_file(hits: &[(f64, u8)], end: f64) -> Smf<'static> {
        use midly::num::{u15, u28, u4, u7};
        use midly::{Format, Header, TrackEvent};
        let tick = |step: f64| (step * 24.0).round() as u32;
        let mut now = 0;
        let mut track = Vec::new();
        for &(step, note) in hits {
            track.push(TrackEvent {
                delta: u28::new(tick(step) - now),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(note),
                        vel: u7::new(100),
                    },
                },
            });
            now = tick(step);
        }
        track.push(TrackEvent {
            delta: u28::new(tick(end) - now),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        Smf {
            header: Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))),
            tracks: vec![track],
        }
    }

    #[test]
    fn synth_mode_keeps_the_notes_as_they_are_the_highest_on_top() {
        // A melody on general MIDI drum notes would be mapped in drum mode; here it stays.
        let smf = test_file(
            &[(0.0, 60), (2.0, 67), (4.0, 64), (6.0, 72), (8.0, 60)],
            16.0,
        );
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        let file = read(&bytes).unwrap();
        let imported = build(&file, Mode::Synth, &[BarRange { from: 1, count: 1 }]);
        assert_eq!(imported.mode, Mode::Synth);
        assert_eq!(imported.notes[..6], [72, 67, 64, 60, 59, 58]);
        let slot = &imported.patterns[0];
        let on = |row: usize| steps_of(slot.steps[row]);
        assert_eq!(on(0), [6]);
        assert_eq!(on(1), [2]);
        assert_eq!(on(2), [4]);
        assert_eq!(on(3), [0, 8]);
        assert!(imported.accent_notes.is_none() && imported.channels.is_none());
    }

    #[test]
    fn other_files_note_lengths_become_gates_in_steps() {
        use midly::num::{u15, u28, u4, u7};
        use midly::{Format, Header, TrackEvent};
        // (tick, on?, note); 24 ticks a step.
        let mut events = vec![
            (0, true, 36),
            (48, false, 36), // 2 steps
            (96, true, 38),
            (108, false, 38), // half a step
            (144, true, 36),
            (165, false, 36), // 0.875 step: 88 %
            (192, true, 42),  // never ended
            (240, true, 40),
            (288, true, 40), // again before its note-off: the first is 2 steps
            (312, false, 40),
            (336, true, 41),
            (336 + 22, false, 41), // 22/24 = 91.7 %, rounds to 92
        ];
        events.sort_by_key(|e| e.0);
        let mut now = 0;
        let mut track: Vec<TrackEvent> = events
            .iter()
            .map(|&(tick, on, note)| {
                let event = TrackEvent {
                    delta: u28::new(tick - now),
                    kind: TrackEventKind::Midi {
                        channel: u4::new(9),
                        message: if on {
                            MidiMessage::NoteOn {
                                key: u7::new(note),
                                vel: u7::new(100),
                            }
                        } else {
                            MidiMessage::NoteOff {
                                key: u7::new(note),
                                vel: u7::new(0),
                            }
                        },
                    },
                };
                now = tick;
                event
            })
            .collect();
        track.push(TrackEvent {
            delta: u28::new(384 - now),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        let smf = Smf {
            header: Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))),
            tracks: vec![track],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        let file = read(&bytes).unwrap();
        let imported = build(&file, Mode::Bitwig, &[BarRange { from: 1, count: 1 }]);
        let slot = &imported.patterns[0];
        let gate = |note: u8, step: usize| {
            let row = imported.notes.iter().position(|&n| n == note).unwrap();
            slot.gates[row][step]
        };
        assert_eq!(gate(36, 0), 200);
        assert_eq!(gate(38, 4), 50);
        assert_eq!(gate(36, 6), 88);
        assert_eq!(gate(42, 8), 0, "no note-off: the default");
        assert_eq!(gate(40, 10), 200);
        assert_eq!(gate(40, 12), 100);
        assert_eq!(gate(41, 14), 92);
    }

    #[test]
    fn auto_hears_a_general_midi_beat() {
        let hits = beat(
            &[(36, &[0, 8, 10]), (38, &[4, 12]), (42, EIGHTHS), (49, &[0])],
            2,
        );
        let guess = guess_mode(&hits);
        assert_eq!(guess.mode, Some(Mode::Gm));
        assert_eq!(
            guess.why,
            "38 on beats 2 and 4, as a snare, 42 played steadily, as a hi-hat"
        );
        // Notes only General MIDI uses are enough on their own.
        let guess = guess_mode(&beat(&[(35, &[0, 8]), (37, &[4]), (57, &[0])], 1));
        assert_eq!(guess.mode, Some(Mode::Gm));
        assert_eq!(guess.why, "notes outside 36–51 (35, 57)");
    }

    #[test]
    fn auto_hears_a_bitwig_beat() {
        let hits = beat(
            &[(36, &[0, 8]), (37, &[4, 12]), (38, EIGHTHS), (39, &[14])],
            2,
        );
        let guess = guess_mode(&hits);
        assert_eq!(guess.mode, Some(Mode::Bitwig));
        assert_eq!(
            guess.why,
            "37 used as main snare, 38 played steadily, as a hi-hat"
        );
    }

    #[test]
    fn auto_says_when_it_cant_tell() {
        // A few loose hits: nothing to go on.
        let guess = guess_mode(&beat(&[(36, &[0]), (38, &[3]), (42, &[7, 10])], 1));
        assert_eq!(guess.mode, None);
        assert_eq!(guess.why, "Uncertain – choose Bitwig or General MIDI");
        // Evidence both ways, about as strong: 37 played often (Bitwig), 49 (General MIDI).
        let guess = guess_mode(&beat(&[(36, &[0]), (37, &[1, 5, 9, 13]), (49, &[0])], 1));
        assert_eq!(guess.mode, None);
        // A kick alone is the same either way.
        let guess = guess_mode(&beat(&[(36, &[0, 8])], 1));
        assert_eq!(guess.mode, Some(Mode::Bitwig));
        assert_eq!(guess.why, "both layouts give the same rows");
        // Building with Auto then keeps the notes as they are.
        let file = MidiFile {
            hits: beat(&[(36, &[0]), (38, &[3])], 1),
            bars: 1,
            other_time_signatures: Vec::new(),
            tag: None,
        };
        assert_eq!(
            build(&file, Mode::Auto, &[BarRange::default()]).mode,
            Mode::Bitwig
        );
    }

    #[test]
    fn gm_file_is_guessed_and_mapped() {
        let file = read(GM).unwrap();
        assert_eq!(guess_mode(&file.hits).mode, Some(Mode::Gm));
        let imported = build(&file, Mode::Auto, &[BarRange::default()]);
        assert_eq!(imported.mode, Mode::Gm);
        assert_eq!(imported.patterns[0].length, 16);
        let rows = &Rows::of(&imported, 0);
        // Kick (36), snare (38), closed (42) and open (46) hi-hat on rows 1–4. Bass Drum 2 (35),
        // Electric Snare (40) and the pedal hi-hat (44) are other drums: rows of their own.
        assert_eq!(steps_of(rows.steps[0]), [0, 10]);
        assert_eq!(steps_of(rows.steps[1]), [4]);
        assert_eq!(steps_of(rows.steps[2]), [0, 4, 8, 12]);
        assert_eq!(steps_of(rows.steps[3]), [14]);
        assert_eq!(&rows.notes[..4], [36, 37, 38, 39]);
        assert_eq!(&rows.names[..4], ["Kick", "Snare", "HH Closed", "HH Open"]);
        // The others in GM note order, on notes 40, 41 …
        assert_eq!(&rows.notes[4..10], [40, 41, 42, 43, 44, 45]);
        assert_eq!(
            &rows.names[4..10],
            [
                "Bass Drum 2",
                "Hand Clap",
                "Electric Snare",
                "HH Pedal",
                "Crash 1",
                "Ride"
            ]
        );
        assert_eq!(steps_of(rows.steps[4]), [8]);
        assert_eq!(steps_of(rows.steps[6]), [12]);
        assert_eq!(steps_of(rows.steps[7]), [2, 6, 10, 14]);
        assert_eq!(steps_of(rows.steps[8]), [0]);
        assert_eq!(rows.names[10], "Pad 11");
        assert_eq!(rows.steps[10], 0);
        // Velocity per step.
        assert_eq!(rows.velocities[1][4], 110);
        assert_eq!(rows.velocities[7][2], 70);
        assert_eq!(rows.velocities[0][0], 120);
        assert!(imported.dropped.is_empty());
    }

    #[test]
    fn bitwig_file_keeps_notes() {
        let file = read(BITWIG).unwrap();
        assert_eq!(guess_mode(&file.hits).mode, Some(Mode::Bitwig));
        let imported = build(&file, Mode::Auto, &[BarRange::default()]);
        assert_eq!(imported.mode, Mode::Bitwig);
        assert_eq!(imported.patterns[0].length, 32);
        let rows = &Rows::of(&imported, 0);
        assert_eq!(rows.notes, DEFAULT_NOTES);
        assert_eq!(
            &rows.names[..5],
            ["Kick", "Snare", "HH Closed", "HH Open", "Pad 5"]
        );
        assert_eq!(steps_of(rows.steps[0]), [0, 8, 16, 24, 26]);
        assert_eq!(steps_of(rows.steps[1]), [4, 12, 20, 28]);
        assert_eq!(steps_of(rows.steps[4]), [31]);
        assert_eq!(rows.names[6], "Pad 7");
        // A slightly late and a slightly early hit land on the nearest sixteenth.
        assert_eq!(steps_of(rows.steps[2]), [2, 18]);
    }

    #[test]
    fn bitwig_mode_puts_other_notes_in_free_rows() {
        let file = read(GM).unwrap();
        let imported = build(&file, Mode::Bitwig, &[BarRange::default()]);
        let rows = &Rows::of(&imported, 0);
        // 36, 38, 39, 42, 46, 49, 51 keep their rows; 35 goes to the first free row (37 is row 1).
        assert_eq!(rows.notes[1], 35);
        assert_eq!(rows.names[1], "B0");
        assert_eq!(rows.notes[0], 36);
        assert_eq!(rows.names[13], "Pad 14");
        assert_eq!(steps_of(rows.steps[13]), [0]);
    }

    #[test]
    fn evenly_spaced_hits_become_ratchets() {
        let file = read(RATCHETS).unwrap();
        let imported = build(&file, Mode::Bitwig, &[BarRange::default()]);
        let rows = &Rows::of(&imported, 0);
        // HH Closed: 2 hits on step 0, 3 on step 4, 4 on step 8, single on 12.
        assert_eq!(steps_of(rows.steps[2]), [0, 4, 8, 12]);
        assert_eq!(ratchet(rows, 2, 0), 2);
        assert_eq!(ratchet(rows, 2, 4), 3);
        assert_eq!(ratchet(rows, 2, 8), 4);
        assert_eq!(ratchet(rows, 2, 12), 1);
        // Snare flam (two hits close together) is one hit, not a ratchet.
        assert_eq!(steps_of(rows.steps[1]), [4]);
        assert_eq!(ratchet(rows, 1, 4), 1);
        // Plain sixteenths on the kick stay separate steps.
        assert_eq!(steps_of(rows.steps[0]), [0, 1, 2, 3]);
        assert_eq!(ratchet(rows, 0, 1), 1);
    }

    #[test]
    fn longer_than_two_bars_is_cut() {
        let file = read(LONG).unwrap();
        let imported = build(&file, Mode::Auto, &[BarRange::default()]);
        assert_eq!(imported.patterns[0].length, 32);
        assert_eq!(
            steps_of(imported.patterns[0].steps[0]),
            [0, 4, 8, 12, 16, 20, 24, 28]
        );
        assert_eq!(file.bars, 4);
        assert_eq!(imported.hits_in_range, 8);
    }

    #[test]
    fn more_than_sixteen_rows_drops_least_used() {
        let file = read(MANY).unwrap();
        let imported = build(&file, Mode::Gm, &[BarRange::default()]);
        // Core 4 + 14 extras (47..=60): the 12 most used extras are kept, 59 and 60 drop.
        assert_eq!(imported.used_rows, NUM_ROWS);
        let dropped: Vec<u8> = imported.dropped.iter().map(|d| d.note).collect();
        assert_eq!(dropped, [59, 60]);
        assert_eq!(imported.dropped[0].name, "Ride 2");
        assert_eq!(imported.dropped[0].hits, 1);
    }

    #[test]
    fn file_length_and_time_signature() {
        assert_eq!(read(GM).unwrap().bars, 1);
        assert_eq!(read(BITWIG).unwrap().bars, 2);
        let eight = read(EIGHT).unwrap();
        assert_eq!(eight.bars, 8);
        assert!(eight.other_time_signatures.is_empty());
        assert_eq!(read(WALTZ).unwrap().other_time_signatures, [(3, 4)]);
    }

    #[test]
    fn bars_three_and_four_of_eight() {
        let file = read(EIGHT).unwrap();
        let range = BarRange { from: 3, count: 2 };
        let imported = build(&file, Mode::Auto, &[range]);
        assert_eq!(imported.mode, Mode::Bitwig);
        assert_eq!(imported.ranges, [range]);
        assert_eq!(range.label(), "bars 3–4");
        assert_eq!(imported.patterns[0].length, 32);
        let rows = &Rows::of(&imported, 0);
        // Kick on step b − 1 of bar b: bar 3 → step 2, bar 4 → 16 + 3.
        assert_eq!(steps_of(rows.steps[0]), [2, 19]);
        assert_eq!(rows.velocities[0][2], 63);
        assert_eq!(rows.velocities[0][19], 64);
        // Ratchet of 2 on step 12 of bar 4.
        assert_eq!(steps_of(rows.steps[1]), [28]);
        assert_eq!(ratchet(rows, 1, 28), 2);
        // A hit just before bar 3 lands on its first step; bar 5's note 39 isn't included.
        assert_eq!(steps_of(rows.steps[4]), [0]);
        assert_eq!(rows.steps[3], 0);
        assert_eq!(imported.hits_in_range, 5);
        let sources: Vec<(usize, Vec<u8>, usize)> = imported
            .row_sources
            .iter()
            .map(|r| (r.row, r.notes.clone(), r.hits))
            .collect();
        assert_eq!(
            sources,
            [(0, vec![36], 2), (1, vec![37], 2), (4, vec![40], 1)]
        );
        assert_eq!(imported.row_sources[0].name, "Kick");
    }

    #[test]
    fn one_bar_from_bar_five() {
        let file = read(EIGHT).unwrap();
        let imported = build(&file, Mode::Bitwig, &[BarRange { from: 5, count: 1 }]);
        assert_eq!(imported.patterns[0].length, 16);
        let rows = &Rows::of(&imported, 0);
        assert_eq!(steps_of(rows.steps[0]), [4]);
        assert_eq!(steps_of(rows.steps[3]), [15]);
        assert_eq!(rows.steps[1], 0);
        assert_eq!(rows.steps[4], 0);
        assert_eq!(imported.hits_in_range, 2);
    }

    #[test]
    fn distribution_over_patterns() {
        // Eight bars, two per pattern: four patterns; one per pattern from bar 3: six.
        let two = distribute(BarRange { from: 1, count: 2 }, 8, 8);
        assert_eq!(two.len(), 4);
        assert_eq!(two[1], BarRange { from: 3, count: 2 });
        let one = distribute(BarRange { from: 3, count: 1 }, 8, 8);
        assert_eq!(one.len(), 6);
        assert_eq!(one[5], BarRange { from: 8, count: 1 });
        // Starting at pattern F: only F, G, H are left.
        assert_eq!(distribute(BarRange { from: 1, count: 1 }, 8, 3).len(), 3);
        // An odd number of bars: the last pattern gets one bar.
        let odd = distribute(BarRange { from: 1, count: 2 }, 5, 8);
        assert_eq!(
            odd,
            [
                BarRange { from: 1, count: 2 },
                BarRange { from: 3, count: 2 },
                BarRange { from: 5, count: 1 },
            ]
        );

        let file = read(EIGHT).unwrap();
        let imported = build(&file, Mode::Bitwig, &two);
        assert_eq!(imported.bars_label(), "bars 1–8");
        assert_eq!(imported.patterns.len(), 4);
        // Kick on step b − 1 of bar b, so pattern k (bars 2k+1, 2k+2) has steps 2k and 16 + 2k + 1.
        for (k, slot) in imported.patterns.iter().enumerate() {
            assert_eq!(
                steps_of(slot.steps[0]),
                [2 * k, 16 + 2 * k + 1],
                "pattern {k}"
            );
            assert_eq!(slot.length, 32);
        }
        // Bar 4's ratchet in the second pattern, bar 5's note 39 in the third, the pickup to
        // bar 3 on the second pattern's first step.
        assert_eq!(steps_of(imported.patterns[1].steps[1]), [28]);
        assert_eq!(steps_of(imported.patterns[2].steps[3]), [15]);
        assert_eq!(steps_of(imported.patterns[1].steps[4]), [0]);
        assert_eq!(imported.hits_in_range, 8 + 2 + 1 + 1);
        // Shared rows: one layout for all of them.
        assert_eq!(imported.notes, DEFAULT_NOTES);
        assert_eq!(imported.names[3], "HH Open");

        let ones = build(&file, Mode::Bitwig, &one);
        assert_eq!(ones.patterns.len(), 6);
        assert!(ones.patterns.iter().all(|slot| slot.length == 16));
        assert_eq!(steps_of(ones.patterns[2].steps[0]), [4]); // bar 5
        assert_eq!(ones.bars_label(), "bars 3–8");
    }

    #[test]
    fn range_is_clamped_to_the_file() {
        let range = BarRange { from: 8, count: 2 }.clamped(8);
        assert_eq!(range, BarRange { from: 8, count: 1 });
        assert_eq!(range.label(), "bar 8");
        assert_eq!(
            BarRange { from: 20, count: 2 }.clamped(4),
            BarRange { from: 4, count: 1 }
        );
        // A one-bar file with the default range imports one bar, Length 16.
        assert_eq!(
            BarRange::default().clamped(1),
            BarRange { from: 1, count: 1 }
        );
    }

    #[test]
    fn broken_files_give_errors() {
        assert!(read(b"not midi").is_err());
        assert!(read(&[]).is_err());
    }

    #[test]
    fn gm_names_fit_a_row_name() {
        for note in 0..=127 {
            assert!(gm_name(note).chars().count() <= crate::pattern::MAX_NAME_CHARS);
        }
    }
}
