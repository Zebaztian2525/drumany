//! Rows that mirror a Drum Machine kit: "Match by name" and "Get pad names".
//!
//! The rows are shared by all patterns A–H, so everything here works on [`Rows`]: every row's
//! note, name, mute and solo, and every pattern's steps, row accents, ratchets, velocities and
//! row length.
//! Moving a row moves its steps in every pattern with it.
//!
//! Match by name, in order:
//! 1. A row whose name matches a pad keeps its steps and gets the pad's note and name.
//! 2. Several rows on the same pad (by name: the same name, or a plain synonym such as "BD" for
//!    "Kick", see [`bitwig::match_rows`]): the empty ones (no steps in any pattern) are cleared;
//!    of the rest, the first takes the others' steps (OR, the highest velocity, the most ratchet
//!    hits). A row is never merged for its note alone.
//! 3. A row with no pad: cleared if empty, otherwise kept (and marked "no pad"). If its note is
//!    a pad's or another row's, it moves to a free note, so it doesn't play someone else's pad.
//! 4. Free rows get the kit's other pads, in note order.
//! 5. The rest are blank rows: name "", no steps; they play nothing.
//!
//! Then the rows are in note order, the "no pad" rows after them, the blank rows last.
//!
//! Get pad names: a row whose note has a pad gets its name; then rules 3–5, rows staying where
//! they are.
//!
//! Accent pads: a pad named "<name> Acc", "<name> Accent" or "<name> Acc." (as in Bitwig's 808
//! kits) gets no row of its own; it becomes the accent note of the row for the pad "<name>".
//! Every row on a pad gets that pad's accent note, or none.

use crate::bitwig::{self, Pad};
use crate::pattern::{Pattern, NUM_PATTERNS, NUM_ROWS, NUM_STEPS};
use crate::state::SlotState;

/// Every row, in every pattern. Also what "Undo" puts back.
#[derive(Debug, Clone, PartialEq)]
pub struct Rows {
    pub notes: [u8; NUM_ROWS],
    pub names: [String; NUM_ROWS],
    pub accent_notes: [Option<u8>; NUM_ROWS],
    /// MIDI channels, 0–15. A row keeps its channel when it moves; new and blank rows get 1.
    pub channels: [u8; NUM_ROWS],
    pub mute: u16,
    pub solo: u16,
    pub slots: [SlotState; NUM_PATTERNS],
}

impl Rows {
    pub fn of(pattern: &Pattern) -> Self {
        Self {
            notes: pattern.notes(),
            names: pattern.names(),
            accent_notes: pattern.accent_notes(),
            channels: pattern.channels(),
            mute: pattern.mute_mask(),
            solo: pattern.solo_mask(),
            slots: std::array::from_fn(|p| pattern.slot(p).snapshot()),
        }
    }

    /// Write the rows to `pattern`: notes, names, mute and solo, and every pattern's steps,
    /// ratchets, velocities and row lengths (not accents, lengths, Rate or Auto-Advance).
    pub fn write_to(&self, pattern: &Pattern) {
        pattern.set_rows(&self.notes, &self.names);
        pattern.set_accent_notes(&self.accent_notes);
        pattern.set_channels(&self.channels);
        pattern.set_masks(self.mute, self.solo);
        for (p, slot) in self.slots.iter().enumerate() {
            let mut hits = pattern.slot(p).snapshot();
            hits.steps = slot.steps;
            hits.row_accents = slot.row_accents;
            hits.ratchets = slot.ratchets;
            hits.velocities = slot.velocities;
            hits.row_lengths = slot.row_lengths;
            pattern.slot(p).set_hits(&hits);
        }
    }

    /// Does `row` have a step on in any pattern?
    pub fn has_steps(&self, row: usize) -> bool {
        self.slots.iter().any(|slot| slot.steps[row] != 0)
    }
}

/// What a change did, for the status line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    /// The rows afterwards.
    pub rows: Option<Rows>,
    /// Rows (where they are afterwards) kept for their steps though no pad has their name/note.
    pub no_pad: Vec<usize>,
    /// "Kick → BD" (Match) or the rows that got a pad's name (Get).
    pub matched: Vec<String>,
    /// "Kick 2 → Kick": rows whose steps went into another row.
    pub merged: Vec<String>,
    /// Empty rows taken away.
    pub cleared: Vec<String>,
    /// Pads that got a free row.
    pub added: Vec<String>,
    /// "BD Acc > BD": accent pads that became a row's accent note.
    pub accents: Vec<String>,
    /// The kit's name, taken out of the row names ("Berlin 512"), if its pads have one.
    pub kit_name: Option<String>,
}

/// One row afterwards: which row it comes from (None: new or blank), which rows' steps it takes
/// as well, and its note and name.
#[derive(Debug, Clone)]
struct Plan {
    source: Option<usize>,
    merge: Vec<usize>,
    note: u8,
    name: String,
    accent_note: Option<u8>,
}

impl Plan {
    fn keep(before: &Rows, row: usize) -> Self {
        Self {
            source: Some(row),
            merge: Vec::new(),
            note: before.notes[row],
            name: before.names[row].clone(),
            accent_note: before.accent_notes[row],
        }
    }

    fn pad(pad: &Pad, kit: &Kit) -> Self {
        Self {
            source: None,
            merge: Vec::new(),
            note: pad.note,
            name: bitwig::without_kit_words(&pad.name, &kit.words),
            accent_note: kit.accent_of(pad.note),
        }
    }
}

/// A kit's pads, its accent pads taken apart.
struct Kit {
    /// The pads that get rows, in note order.
    pads: Vec<Pad>,
    /// (note of a pad, note of its accent pad).
    accents: Vec<(u8, u8)>,
    /// The kit's name in every pad name, left out of the row names ([`bitwig::kit_words`]).
    words: Vec<String>,
}

impl Kit {
    /// "BD Acc" with a "BD" pad becomes BD's accent note; an accent pad whose sound isn't in the
    /// kit stays an ordinary pad.
    fn new(pads: &[Pad], outcome: &mut Outcome) -> Self {
        let mut kit = Self {
            pads: Vec::new(),
            accents: Vec::new(),
            words: bitwig::kit_words(pads),
        };
        // As written in the first pad that has it all: "Berlin 512".
        outcome.kit_name = pads.iter().find_map(|pad| {
            let parts: Vec<&str> = pad
                .name
                .split_whitespace()
                .filter(|part| {
                    let words = bitwig::words(part);
                    !words.is_empty() && words.iter().all(|w| kit.words.contains(w))
                })
                .collect();
            let found: usize = parts.iter().map(|part| bitwig::words(part).len()).sum();
            (!kit.words.is_empty() && found >= kit.words.len()).then(|| parts.join(" "))
        });
        for pad in pads {
            let base = accent_base(&pad.name).and_then(|base| {
                pads.iter()
                    .find(|other| other.note != pad.note && bitwig::words(&other.name) == base)
            });
            match base {
                Some(base) if kit.accent_of(base.note).is_none() => {
                    kit.accents.push((base.note, pad.note));
                    outcome
                        .accents
                        .push(format!("{} > {}", pad.name, base.name));
                }
                _ => kit.pads.push(pad.clone()),
            }
        }
        kit
    }

    fn accent_of(&self, note: u8) -> Option<u8> {
        self.accents
            .iter()
            .find(|&&(base, _)| base == note)
            .map(|&(_, accent)| accent)
    }
}

/// The name (as words) an accent pad is the accent of: "BD Acc" / "BD Accent" / "BD Acc." → "bd".
fn accent_base(name: &str) -> Option<Vec<String>> {
    let mut words = bitwig::words(name);
    let last = words.pop()?;
    (matches!(last.as_str(), "acc" | "accent") && !words.is_empty()).then_some(words)
}

/// Match by name: rules 1–5, then note order.
pub fn match_kit(before: &Rows, pads: &[Pad]) -> Outcome {
    let mut outcome = Outcome::default();
    let kit = Kit::new(pads, &mut outcome);
    let pads = kit.pads.as_slice();
    let assigned = bitwig::match_rows(&before.names, pads);
    let mut kit_rows: Vec<Plan> = Vec::new();
    let mut no_pad: Vec<Plan> = Vec::new();

    // 1 and 2: per pad, the rows that matched it.
    let mut done = [false; NUM_ROWS];
    for row in 0..NUM_ROWS {
        let Some(note) = assigned[row].filter(|_| !done[row]) else {
            continue;
        };
        let rows: Vec<usize> = (row..NUM_ROWS)
            .filter(|&r| assigned[r] == Some(note))
            .collect();
        let with_steps: Vec<usize> = rows
            .iter()
            .copied()
            .filter(|&r| before.has_steps(r))
            .collect();
        let keep = with_steps.first().copied().unwrap_or(row);
        let pad = pads
            .iter()
            .find(|pad| pad.note == note)
            .expect("matched pad");
        for &r in &rows {
            done[r] = true;
            if r == keep {
                continue;
            }
            if with_steps.contains(&r) {
                outcome
                    .merged
                    .push(format!("{} > {}", before.names[r], before.names[keep]));
            } else {
                outcome.cleared.push(before.names[r].clone());
            }
        }
        outcome
            .matched
            .push(format!("{} > {}", before.names[keep], pad.name));
        kit_rows.push(Plan {
            source: Some(keep),
            merge: with_steps.into_iter().filter(|&r| r != keep).collect(),
            ..Plan::pad(pad, &kit)
        });
    }

    // 3: rows with no pad.
    for row in (0..NUM_ROWS).filter(|&row| assigned[row].is_none()) {
        if before.has_steps(row) {
            no_pad.push(Plan::keep(before, row));
        } else if !before.names[row].is_empty() {
            outcome.cleared.push(before.names[row].clone());
        }
    }

    // 4: the kit's other pads, in note order, while there is room.
    let room = NUM_ROWS - kit_rows.len() - no_pad.len();
    let used: Vec<u8> = kit_rows.iter().map(|plan| plan.note).collect();
    for pad in pads
        .iter()
        .filter(|pad| !used.contains(&pad.note))
        .take(room)
    {
        outcome.added.push(pad.name.clone());
        kit_rows.push(Plan::pad(pad, &kit));
    }

    // A row with no pad must not play one: if its note is a pad's (a GM import's row on E1, say,
    // where this kit has its clap) or another row's, it moves to a note nothing uses.
    let mut used: Vec<u8> = kit
        .pads
        .iter()
        .map(|pad| pad.note)
        .chain(kit.accents.iter().map(|&(_, accent)| accent))
        .chain(kit_rows.iter().map(|plan| plan.note))
        .collect();
    for plan in &mut no_pad {
        if used.contains(&plan.note) {
            if let Some(free) = (36..=127).chain(0..36).find(|note| !used.contains(note)) {
                plan.note = free;
            }
        }
        used.push(plan.note);
    }

    kit_rows.sort_by_key(|plan| plan.note);
    outcome.no_pad = (kit_rows.len()..kit_rows.len() + no_pad.len()).collect();
    let plans: Vec<Plan> = kit_rows.into_iter().chain(no_pad).collect();
    outcome.rows = Some(build(before, &plans));
    outcome
}

/// Get pad names: the pad's name for each row on a pad's note, then rules 3–5 in place.
pub fn fetch_names(before: &Rows, pads: &[Pad]) -> Outcome {
    let mut outcome = Outcome::default();
    let kit = Kit::new(pads, &mut outcome);
    let pads = kit.pads.as_slice();
    let mut plans: Vec<Option<Plan>> = vec![None; NUM_ROWS];
    for row in 0..NUM_ROWS {
        let blank = before.names[row].is_empty() && !before.has_steps(row);
        if blank {
            continue;
        }
        let note = before.notes[row];
        if let Some(pad) = pads.iter().find(|pad| pad.note == note) {
            outcome.matched.push(pad.name.clone());
            plans[row] = Some(Plan {
                source: Some(row),
                ..Plan::pad(pad, &kit)
            });
        } else if before.has_steps(row) {
            outcome.no_pad.push(row);
            plans[row] = Some(Plan::keep(before, row));
        } else {
            outcome.cleared.push(before.names[row].clone());
        }
    }
    let used: Vec<u8> = plans.iter().flatten().map(|plan| plan.note).collect();
    let mut new_pads = pads.iter().filter(|pad| !used.contains(&pad.note));
    for plan in plans.iter_mut().filter(|plan| plan.is_none()) {
        match new_pads.next() {
            Some(pad) => {
                outcome.added.push(pad.name.clone());
                *plan = Some(Plan::pad(pad, &kit));
            }
            None => break,
        }
    }
    let plans: Vec<Plan> = plans
        .into_iter()
        .enumerate()
        .map(|(row, plan)| plan.unwrap_or_else(|| blank(before, row)))
        .collect();
    outcome.rows = Some(build(before, &plans));
    outcome
}

/// A blank row at `row`: no name, no steps. It keeps the note that was there.
fn blank(before: &Rows, row: usize) -> Plan {
    Plan {
        source: None,
        merge: Vec::new(),
        note: before.notes[row],
        name: String::new(),
        accent_note: None,
    }
}

/// The rows of `plans` (in order; blank rows after them), with their steps in every pattern.
fn build(before: &Rows, plans: &[Plan]) -> Rows {
    let plans: Vec<Plan> = (0..NUM_ROWS)
        .map(|row| {
            plans
                .get(row)
                .cloned()
                .unwrap_or_else(|| blank(before, row))
        })
        .collect();
    let bit = |mask: u16, row: usize| mask & (1 << row) != 0;
    let mut rows = Rows {
        notes: std::array::from_fn(|row| plans[row].note),
        names: std::array::from_fn(|row| plans[row].name.clone()),
        accent_notes: std::array::from_fn(|row| plans[row].accent_note),
        channels: std::array::from_fn(|row| plans[row].source.map_or(0, |s| before.channels[s])),
        mute: 0,
        solo: 0,
        slots: before.slots.clone(),
    };
    for (row, plan) in plans.iter().enumerate() {
        if let Some(source) = plan.source {
            rows.mute |= u16::from(bit(before.mute, source)) << row;
            rows.solo |= u16::from(bit(before.solo, source)) << row;
        }
        for (slot, old) in rows.slots.iter_mut().zip(&before.slots) {
            match plan.source {
                Some(source) => {
                    slot.steps[row] = old.steps[source];
                    slot.row_accents[row] = old.row_accents[source];
                    slot.ratchets[row] = old.ratchets[source];
                    slot.velocities[row] = old.velocities[source];
                    slot.row_lengths[row] = old.row_lengths[source];
                }
                None => {
                    slot.steps[row] = 0;
                    slot.row_accents[row] = 0;
                    slot.ratchets[row] = 0;
                    slot.velocities[row] = [0; NUM_STEPS];
                    slot.row_lengths[row] = 0;
                }
            }
            for &other in &plan.merge {
                merge_into(slot, row, old, other);
            }
        }
    }
    rows
}

/// Row `from` of `old` into row `row` of `slot`: steps and row accents OR'ed; on a step both
/// have, the higher velocity (an own velocity over "follow the global") and the most ratchet hits.
fn merge_into(slot: &mut SlotState, row: usize, old: &SlotState, from: usize) {
    slot.row_accents[row] |= old.row_accents[from];
    for step in 0..NUM_STEPS {
        let bit = 1 << step;
        if old.steps[from] & bit == 0 {
            continue;
        }
        let ratchet = |bits: u64| (bits >> (2 * step)) & 0b11;
        let theirs = (old.velocities[from][step], ratchet(old.ratchets[from]));
        let (velocity, hits) = if slot.steps[row] & bit != 0 {
            let ours = (slot.velocities[row][step], ratchet(slot.ratchets[row]));
            (ours.0.max(theirs.0), ours.1.max(theirs.1))
        } else {
            theirs
        };
        slot.steps[row] |= bit;
        slot.velocities[row][step] = velocity;
        slot.ratchets[row] = slot.ratchets[row] & !(0b11 << (2 * step)) | hits << (2 * step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi_import::{self, BarRange, Hit, MidiFile, Mode};

    /// A 12-pad kit, as Bitwig's Drum Machine might have it.
    fn kit() -> Vec<Pad> {
        [
            (36, "Kick"),
            (37, "Rim"),
            (38, "Snare"),
            (39, "Clap"),
            (42, "Closed Hat"),
            (44, "Pedal Hat"),
            (45, "Low Tom"),
            (46, "Open Hat"),
            (47, "Mid Tom"),
            (48, "High Tom"),
            (49, "Crash"),
            (51, "Ride"),
        ]
        .map(|(note, name)| Pad {
            note,
            name: name.into(),
        })
        .to_vec()
    }

    /// A kit whose pads all carry its name: "<sound> Berlin 512 <variant>".
    fn berlin() -> Vec<Pad> {
        [
            (36, "Kick Berlin 512 Hard"),
            (37, "Kick Berlin 512 Soft"),
            (38, "Snare Berlin 512 Center"),
            (39, "Snare Berlin 512 Rimshot"),
            (42, "Hi-Hat Berlin 512 Closed"),
            (44, "Hi-Hat Berlin 512 Pedal"),
            (46, "Hi-Hat Berlin 512 Open"),
            (45, "Tom Berlin 512 Low"),
            (48, "Tom Berlin 512 High"),
            (49, "Crash Berlin 512"),
            (51, "Ride Berlin 512 Bell"),
            (56, "Cowbell"),
        ]
        .map(|(note, name)| Pad {
            note,
            name: name.into(),
        })
        .to_vec()
    }

    #[test]
    fn the_kit_name_is_left_out_of_the_row_names() {
        let pads = berlin();
        assert_eq!(bitwig::kit_words(&pads), ["berlin", "512"]);
        // A fresh plugin's rows (Kick, Snare, HH Closed, HH Open, Pad 5 …).
        let pattern = Pattern::default();
        let outcome = apply_match(&pattern, &pads);
        assert_eq!(outcome.kit_name.as_deref(), Some("Berlin 512"));
        let names = pattern.names();
        assert_eq!(
            names[..12],
            [
                "Kick Hard",
                "Kick Soft",
                "Snare Center",
                "Snare Rimshot",
                "Hi-Hat Closed",
                "Hi-Hat Pedal",
                "Tom Low",
                "Hi-Hat Open",
                "Tom High",
                "Crash",
                "Ride Bell",
                "Cowbell",
            ]
        );
        // The steps went to the right hi-hats, closed and open apart.
        let notes = pattern.notes();
        let row = |note: u8| notes.iter().position(|&n| n == note).unwrap();
        let fresh = Pattern::default();
        assert_eq!(steps(&pattern, 0, row(42)), steps(&fresh, 0, 2));
        assert_eq!(steps(&pattern, 0, row(46)), steps(&fresh, 0, 3));
        // The status tooltip lists the pads by their whole names.
        assert!(outcome.added.contains(&"Tom Berlin 512 Low".to_owned()));

        // Matching again finds every row's own pad by the short name: nothing changes.
        let before = Rows::of(&pattern);
        let again = apply_match(&pattern, &pads);
        assert_eq!(Rows::of(&pattern), before);
        assert!(again.merged.is_empty() && again.no_pad.is_empty() && again.added.is_empty());

        // Get pad names gives the short names too.
        let fresh = Pattern::default();
        let outcome = fetch_names(&Rows::of(&fresh), &pads);
        let rows = outcome.rows.unwrap();
        let name_on = |note: u8| {
            let row = rows.notes.iter().position(|&n| n == note).unwrap();
            rows.names[row].clone()
        };
        assert_eq!(
            [36, 38, 42, 46].map(name_on),
            ["Kick Hard", "Snare Center", "Hi-Hat Closed", "Hi-Hat Open"]
        );
    }

    #[test]
    fn a_kit_name_needs_nearly_every_pad_and_is_never_a_drum() {
        let pads = |names: &[&str]| -> Vec<Pad> {
            names
                .iter()
                .enumerate()
                .map(|(i, name)| Pad {
                    note: 36 + i as u8,
                    name: (*name).into(),
                })
                .collect()
        };
        // Toms all: "tom" names the drum, the numbers differ.
        assert!(bitwig::kit_words(&pads(&["Tom 1", "Tom 2", "Tom 3", "Tom 4"])).is_empty());
        // Two pads are too few to tell.
        assert!(bitwig::kit_words(&pads(&["Kick 909", "Snare 909"])).is_empty());
        // 4 of 5 is enough, 3 of 5 isn't.
        let four = pads(&["Kick 909", "Snare 909", "Clap 909", "Hat 909", "Shaker"]);
        assert_eq!(bitwig::kit_words(&four), ["909"]);
        let three = pads(&["Kick 909", "Snare 909", "Clap 909", "Hat", "Shaker"]);
        assert!(bitwig::kit_words(&three).is_empty());

        let kit = ["berlin".to_owned(), "512".to_owned()];
        let short = |name| bitwig::without_kit_words(name, &kit);
        assert_eq!(short("Hi-Hat Berlin 512 Closed"), "Hi-Hat Closed");
        assert_eq!(short("Berlin 512 - Kick"), "Kick");
        assert_eq!(short("Kick - Berlin 512 - Hard"), "Kick - Hard");
        assert_eq!(short("Snare (Berlin512)"), "Snare");
        assert_eq!(short("Berlin 512"), "Berlin 512");
        assert_eq!(short("Berliner Kick"), "Berliner Kick");
    }

    fn apply_match(pattern: &Pattern, pads: &[Pad]) -> Outcome {
        let outcome = match_kit(&Rows::of(pattern), pads);
        outcome.rows.as_ref().unwrap().write_to(pattern);
        outcome
    }

    fn steps(pattern: &Pattern, p: usize, row: usize) -> Vec<usize> {
        (0..NUM_STEPS)
            .filter(|&step| pattern.slot(p).is_on(row, step))
            .collect()
    }

    /// A pattern with nothing in it, and rows named and noted as given (the rest blank).
    fn rows(list: &[(&str, u8)]) -> Pattern {
        let pattern = Pattern::default();
        for p in 0..NUM_PATTERNS {
            pattern.slot(p).clear();
        }
        let mut notes = [0; NUM_ROWS];
        let mut names: [String; NUM_ROWS] = Default::default();
        for (row, &(name, note)) in list.iter().enumerate() {
            notes[row] = note;
            names[row] = name.into();
        }
        pattern.set_rows(&notes, &names);
        pattern
    }

    #[test]
    fn a_gm_file_with_bongos_matched_to_a_12_pad_kit() {
        // GM: kick 36, snare 38, closed hat 42, open hat 46, hi bongo 60, low bongo 61.
        let hit = |pos: f64, note: u8| Hit {
            pos,
            note,
            velocity: 100,
            length: None,
        };
        let file = MidiFile {
            hits: vec![
                hit(0.0, 36),
                hit(8.0, 36),
                hit(4.0, 38),
                hit(12.0, 38),
                hit(2.0, 42),
                hit(6.0, 42),
                hit(14.0, 46),
                hit(1.0, 60),
                hit(3.0, 61),
                hit(11.0, 61),
            ],
            bars: 1,
            other_time_signatures: Vec::new(),
            tag: None,
        };
        let imported = midi_import::build(&file, Mode::Gm, &[BarRange::default()]);
        let pattern = Pattern::default();
        pattern.set_rows(&imported.notes, &imported.names);
        pattern.slot(0).set_hits(&imported.patterns[0]);
        let kick_steps = steps(&pattern, 0, 0);
        let bongo_rows: Vec<usize> = (0..NUM_ROWS)
            .filter(|&row| pattern.name(row).contains("Bongo"))
            .collect();
        assert_eq!(bongo_rows.len(), 2);
        let bongo_steps: Vec<Vec<usize>> = bongo_rows
            .iter()
            .map(|&row| steps(&pattern, 0, row))
            .collect();

        let outcome = apply_match(&pattern, &kit());
        // The whole kit in note order, the bongos (steps, no pad) after it, then 2 blank rows.
        let names = pattern.names();
        assert_eq!(
            names[..12],
            [
                "Kick",
                "Rim",
                "Snare",
                "Clap",
                "Closed Hat",
                "Pedal Hat",
                "Low Tom",
                "Open Hat",
                "Mid Tom",
                "High Tom",
                "Crash",
                "Ride"
            ]
        );
        assert_eq!(
            &pattern.notes()[..12],
            [36, 37, 38, 39, 42, 44, 45, 46, 47, 48, 49, 51]
        );
        assert_eq!(names[12..14], ["Hi Bongo", "Low Bongo"]);
        assert_eq!(names[14..], ["", ""]);
        assert_eq!(outcome.no_pad, [12, 13]);
        assert_eq!(outcome.matched.len(), 4);
        assert_eq!(outcome.added.len(), 8);
        // Steps went with their rows.
        assert_eq!(steps(&pattern, 0, 0), kick_steps);
        assert_eq!(steps(&pattern, 0, 2), [4, 12]);
        assert_eq!(steps(&pattern, 0, 4), [2, 6]);
        assert_eq!(steps(&pattern, 0, 7), [14]);
        assert_eq!(steps(&pattern, 0, 12), bongo_steps[0]);
        assert_eq!(steps(&pattern, 0, 13), bongo_steps[1]);
        // New rows from the kit and blank rows are empty; blank rows play nothing.
        for row in [1, 3, 5, 6, 8, 9, 10, 11, 14, 15] {
            assert!(steps(&pattern, 0, row).is_empty(), "row {row}");
        }
        assert!(pattern.is_blank(14) && !pattern.is_audible(14) && pattern.is_audible(12));
    }

    /// A GM file with a side stick and two snares, imported (General MIDI) into a fresh pattern.
    fn gm_with_side_stick() -> Pattern {
        let hits = [
            (36, &[0, 8][..]),
            (38, &[4, 12]),
            (40, &[14]),
            (37, &[3, 11]),
            (39, &[12]),
            (42, &[0, 2, 4, 6, 8, 10, 12, 14]),
        ]
        .iter()
        .flat_map(|&(note, steps)| {
            steps.iter().map(move |&step| Hit {
                pos: step as f64,
                note,
                velocity: 100,
                length: None,
            })
        })
        .collect();
        let file = MidiFile {
            hits,
            bars: 1,
            other_time_signatures: Vec::new(),
            tag: None,
        };
        let imported = midi_import::build(&file, Mode::Gm, &[BarRange::default()]);
        let pattern = Pattern::default();
        pattern.set_rows(&imported.notes, &imported.names);
        pattern.slot(0).set_hits(&imported.patterns[0]);
        pattern
    }

    /// Like Berlin 512: the kit's name in every pad, two kicks, two snares, the clap on E1 and no
    /// rim or side stick.
    fn berlin_with_clap(ghost_snare: bool) -> Vec<Pad> {
        [
            (36, "Kick Berlin 512 Hard"),
            (37, "Kick Berlin 512 Soft"),
            (38, "Snare Berlin 512 Center"),
            (39, "Snare Berlin 512 Ghost"),
            (40, "Clap Berlin 512"),
            (42, "Hi-Hat Berlin 512 Closed"),
            (44, "Hi-Hat Berlin 512 Pedal"),
            (46, "Hi-Hat Berlin 512 Open"),
            (45, "Tom Berlin 512 Low"),
            (48, "Tom Berlin 512 High"),
            (49, "Crash Berlin 512"),
            (51, "Ride Berlin 512 Bell"),
        ]
        .into_iter()
        .filter(|&(note, _)| ghost_snare || note != 39)
        .map(|(note, name)| Pad {
            note,
            name: name.into(),
        })
        .collect()
    }

    fn row_named(pattern: &Pattern, name: &str) -> usize {
        (0..NUM_ROWS)
            .find(|&row| pattern.name(row) == name)
            .unwrap_or_else(|| panic!("no row {name:?}: {:?}", pattern.names()))
    }

    #[test]
    fn a_side_stick_with_no_pad_keeps_apart_from_the_clap() {
        let pattern = gm_with_side_stick();
        // As imported: the side stick on E1 (40), the electric snare on F#1 (42).
        assert_eq!(pattern.note(row_named(&pattern, "Side Stick")), 40);
        assert_eq!(pattern.note(row_named(&pattern, "Electric Snare")), 42);

        let pads = berlin_with_clap(true);
        let outcome = apply_match(&pattern, &pads);
        assert!(outcome.merged.is_empty(), "{:?}", outcome.merged);
        // The clap on the clap pad, with its own steps.
        let clap = row_named(&pattern, "Clap");
        assert_eq!(
            (pattern.note(clap), steps(&pattern, 0, clap)),
            (40, vec![12])
        );
        // The side stick: no pad, steps kept, on a note no pad has.
        let side_stick = row_named(&pattern, "Side Stick");
        assert_eq!(steps(&pattern, 0, side_stick), [3, 11]);
        assert_eq!(outcome.no_pad, [side_stick]);
        assert!(pads.iter().all(|pad| pad.note != pattern.note(side_stick)));
        assert_eq!(pattern.note(side_stick), 41);
        // Two snares, two snare pads.
        let snare = row_named(&pattern, "Snare Center");
        let electric = row_named(&pattern, "Snare Ghost");
        assert_eq!(
            (pattern.note(snare), steps(&pattern, 0, snare)),
            (38, vec![4, 12])
        );
        assert_eq!(
            (pattern.note(electric), steps(&pattern, 0, electric)),
            (39, vec![14])
        );
        // Every row that plays has a note of its own.
        let mut notes: Vec<u8> = (0..NUM_ROWS)
            .filter(|&row| !pattern.is_blank(row))
            .map(|row| pattern.note(row))
            .collect();
        let count = notes.len();
        notes.sort_unstable();
        notes.dedup();
        assert_eq!(notes.len(), count, "{:?}", pattern.notes());
    }

    #[test]
    fn a_second_snare_with_no_pad_of_its_own_isnt_merged() {
        let pattern = gm_with_side_stick();
        let pads = berlin_with_clap(false);
        let outcome = apply_match(&pattern, &pads);
        assert!(outcome.merged.is_empty(), "{:?}", outcome.merged);
        let snare = row_named(&pattern, "Snare Center");
        assert_eq!(steps(&pattern, 0, snare), [4, 12]);
        // Electric Snare keeps its name and steps, on a free note, not on the snare's.
        let electric = row_named(&pattern, "Electric Snare");
        assert_eq!(steps(&pattern, 0, electric), [14]);
        assert!(outcome.no_pad.contains(&electric));
        let side_stick = row_named(&pattern, "Side Stick");
        let free = [pattern.note(side_stick), pattern.note(electric)];
        assert_eq!(free, [39, 41]);
        // Matching again changes nothing.
        let again = apply_match(&pattern, &pads);
        assert!(again.merged.is_empty());
        assert_eq!(
            steps(&pattern, 0, row_named(&pattern, "Electric Snare")),
            [14]
        );
    }

    /// Like Bitwig's 808 kits: 16 sounds, each with an accent pad, on 32 pads from C1.
    fn kit_808() -> Vec<Pad> {
        let sounds = [
            "BD", "SD", "LT", "MT", "HT", "RS", "CP", "CB", "CY", "OH", "CH", "MA", "CL", "LC",
            "MC", "HC",
        ];
        let accents = ["Acc", "Accent", "Acc.", "ACC"];
        sounds
            .iter()
            .enumerate()
            .flat_map(|(i, sound)| {
                [
                    Pad {
                        note: 36 + 2 * i as u8,
                        name: sound.to_string(),
                    },
                    Pad {
                        note: 37 + 2 * i as u8,
                        name: format!("{sound} {}", accents[i % accents.len()]),
                    },
                ]
            })
            .collect()
    }

    #[test]
    fn a_row_keeps_its_channel_when_the_match_moves_it() {
        let pattern = rows(&[("Snare", 50), ("Kick", 51), ("Shaker", 52)]);
        pattern.slot(0).set_step(0, 0, true);
        pattern.slot(0).set_step(1, 4, true);
        pattern.slot(0).set_step(2, 2, true);
        pattern.set_channel(0, 4);
        pattern.set_channel(1, 1);
        pattern.set_channel(2, 9);
        let pads: Vec<Pad> = [(36, "Kick"), (38, "Snare"), (42, "HH Closed")]
            .iter()
            .map(|&(note, name)| Pad {
                note,
                name: name.into(),
            })
            .collect();
        apply_match(&pattern, &pads);
        // In note order: Kick, Snare, then the new hi-hat; the shaker (no pad) in red after them.
        assert_eq!(
            pattern.names()[..4],
            ["Kick", "Snare", "HH Closed", "Shaker"]
        );
        assert_eq!(pattern.channels()[..4], [1, 4, 0, 9]);
        assert!(pattern.channels()[4..].iter().all(|&c| c == 0));
    }

    #[test]
    fn accent_pads_become_the_accent_notes_of_their_sounds_rows() {
        let pads = kit_808();
        assert_eq!(pads.len(), 32);
        let pattern = rows(&[
            ("Kick", 10),
            ("Snare", 11),
            ("HH Closed", 12),
            ("BD Acc", 13),
        ]);
        pattern.slot(0).set_step(0, 0, true);
        pattern.slot(1).set_step(1, 4, true);
        pattern.set_accent_note(1, Some(99));
        let outcome = apply_match(&pattern, &pads);

        // 16 rows: the 16 sounds in note order, no accent pads among them.
        let names = pattern.names();
        assert_eq!(names[..3], ["BD", "SD", "LT"]);
        assert!(
            names
                .iter()
                .all(|name| !name.to_lowercase().contains("acc")),
            "{names:?}"
        );
        assert_eq!(
            pattern.notes()[..],
            (0..16).map(|i| 36 + 2 * i).collect::<Vec<u8>>()[..]
        );
        // Each with its accent pad: BD 36 → 37, SD 38 → 39 ("SD Accent"), CY → "CY Acc." …
        assert_eq!(pattern.accent_note(0), Some(37));
        assert_eq!(pattern.accent_note(1), Some(39));
        for row in 0..16 {
            assert_eq!(
                pattern.accent_note(row),
                Some(pattern.note(row) + 1),
                "row {row}"
            );
        }
        assert_eq!(outcome.accents.len(), 16);
        assert!(outcome.accents.contains(&"BD Acc > BD".to_owned()));
        // The kick and snare kept their steps; "BD Acc" (a row name, no steps) went away.
        assert_eq!(steps(&pattern, 0, 0), [0]);
        assert_eq!(steps(&pattern, 1, 1), [4]);
        assert!(outcome.cleared.contains(&"BD Acc".to_owned()));

        // Get pad names on rows on the right notes gets the accent notes too.
        let pattern = rows(&[("x", 36), ("y", 52)]);
        let outcome = fetch_names(&Rows::of(&pattern), &pads);
        outcome.rows.as_ref().unwrap().write_to(&pattern);
        assert_eq!(&pattern.names()[..2], ["BD", "CY"]);
        assert_eq!(pattern.accent_notes()[..2], [Some(37), Some(53)]);
        assert_eq!(pattern.names()[2], "SD");
        assert_eq!(pattern.accent_note(2), Some(39));
    }

    #[test]
    fn an_accent_pad_without_its_sound_is_an_ordinary_pad_and_a_kit_without_accents_clears_them() {
        assert_eq!(accent_base("BD Acc."), Some(vec!["bd".to_owned()]));
        assert_eq!(accent_base("Snare Accent"), Some(vec!["snare".to_owned()]));
        assert_eq!(accent_base("Accent"), None);
        assert_eq!(accent_base("Accordion"), None);
        let pads = [(36, "Kick"), (40, "Zap Acc")].map(|(note, name)| Pad {
            note,
            name: name.into(),
        });
        let pattern = rows(&[("Kick", 36)]);
        pattern.set_accent_note(0, Some(50));
        let outcome = apply_match(&pattern, &pads);
        assert_eq!(&pattern.names()[..2], ["Kick", "Zap Acc"]);
        assert_eq!(pattern.accent_notes()[..2], [None, None]);
        assert!(outcome.accents.is_empty());
    }

    #[test]
    fn duplicates_merge_if_they_have_steps_and_go_if_they_dont() {
        let pattern = rows(&[
            ("Snare", 40),
            ("BD", 30),
            ("Kick", 31),
            ("Bass Drum", 32),
            ("Kick", 33),
        ]);
        // BD: A steps 0 and 4 (velocity 90 on 4, 2 hits); Kick (row 2): A step 4 (velocity 120,
        // 1 hit) and 8, C step 1 with its own velocity; Bass Drum and the second Kick: nothing.
        let a = pattern.slot(0);
        a.set_step(1, 0, true);
        a.set_step(1, 4, true);
        a.set_step_velocity(1, 4, 90);
        a.set_ratchet(1, 4, 2);
        a.set_step(2, 4, true);
        a.set_step_velocity(2, 4, 120);
        a.set_step(2, 8, true);
        a.set_row_accent(1, 0, true);
        a.set_row_accent(2, 8, true);
        pattern.slot(2).set_step(2, 1, true);
        pattern.slot(2).set_step_velocity(2, 1, 77);
        pattern.set_muted(1, true);

        let pads = [(36, "Kick"), (38, "Snare")].map(|(note, name)| Pad {
            note,
            name: name.into(),
        });
        let outcome = apply_match(&pattern, &pads);
        assert_eq!(outcome.merged, ["Kick > BD"]);
        assert_eq!(outcome.cleared, ["Bass Drum", "Kick"]);
        assert_eq!(&pattern.names()[..3], ["Kick", "Snare", ""]);
        assert_eq!(&pattern.notes()[..2], [36, 38]);
        // One kick row with both rows' steps, in every pattern.
        assert_eq!(steps(&pattern, 0, 0), [0, 4, 8]);
        assert_eq!(steps(&pattern, 2, 0), [1]);
        let a = pattern.slot(0);
        assert_eq!((a.step_velocity(0, 4), a.ratchet(0, 4)), (120, 2));
        assert_eq!(pattern.slot(2).step_velocity(0, 1), 77);
        // Row accents OR'ed: BD's on 0, Kick's on 8.
        assert!(a.is_row_accent(0, 0) && a.is_row_accent(0, 8) && !a.is_row_accent(0, 4));
        // BD's mute went with it.
        assert!(pattern.is_muted(0) && !pattern.is_muted(1));
        assert!((2..NUM_ROWS).all(|row| pattern.is_blank(row)));
    }

    #[test]
    fn rows_without_a_pad_stay_if_they_have_steps() {
        let pattern = rows(&[("Cowbell", 56), ("Kick", 30), ("Shaker", 70), ("Zap", 80)]);
        pattern.slot(7).set_step(0, 5, true);
        pattern.slot(3).set_step(3, 9, true);
        let outcome = apply_match(&pattern, &kit());
        // Kick and the 11 other pads, then Cowbell and Zap in their old order; Shaker is gone.
        assert_eq!(&pattern.names()[12..], ["Cowbell", "Zap", "", ""]);
        assert_eq!(outcome.no_pad, [12, 13]);
        assert_eq!(outcome.cleared, ["Shaker"]);
        assert_eq!(steps(&pattern, 7, 12), [5]);
        assert_eq!(steps(&pattern, 3, 13), [9]);
        assert_eq!(pattern.notes()[12..14], [56, 80]);
    }

    #[test]
    fn steps_move_with_their_rows_in_every_pattern() {
        // Rows out of note order, steps in several patterns, a solo and a row length.
        let pattern = rows(&[("Ride", 1), ("Snare", 2), ("Kick", 3)]);
        for p in [0, 3, 7] {
            for row in 0..3 {
                pattern.slot(p).set_step(row, p + row, true);
            }
        }
        pattern.slot(3).set_row_length(0, 5);
        pattern.slot(7).set_row_accent(1, 8, true);
        pattern.set_soloed(0, true);
        let pads = [(36, "Kick"), (38, "Snare"), (51, "Ride")].map(|(note, name)| Pad {
            note,
            name: name.into(),
        });
        apply_match(&pattern, &pads);
        assert_eq!(&pattern.names()[..3], ["Kick", "Snare", "Ride"]);
        for p in [0, 3, 7] {
            assert_eq!(steps(&pattern, p, 0), [p + 2], "Kick in {p}");
            assert_eq!(steps(&pattern, p, 1), [p + 1], "Snare in {p}");
            assert_eq!(steps(&pattern, p, 2), [p], "Ride in {p}");
        }
        assert_eq!(pattern.slot(3).row_length(2), 5);
        // Snare (row 1 before) stays row 1; its accent with it.
        assert!(pattern.slot(7).is_row_accent(1, 8));
        assert!(pattern.is_soloed(2) && !pattern.is_soloed(0));
    }

    #[test]
    fn fetching_names_keeps_rows_in_place_and_fills_free_ones_from_the_kit() {
        let pattern = rows(&[
            ("Pad 1", 36),
            ("Cowbell", 56),
            ("Pad 3", 99),
            ("x", 38),
            ("", 42),
        ]);
        pattern.slot(1).set_step(1, 2, true);
        pattern.slot(0).set_step(3, 6, true);
        let before = Rows::of(&pattern);
        let outcome = fetch_names(&before, &kit());
        outcome.rows.as_ref().unwrap().write_to(&pattern);
        let names = pattern.names();
        // Row 0 and 3 are on pads; Cowbell has steps, no pad; "Pad 3" is empty with no pad and
        // becomes the first free row, then the blank ones: the kit's pads that have no row.
        assert_eq!(names[0], "Kick");
        assert_eq!(names[1], "Cowbell");
        assert_eq!(names[2], "Rim");
        assert_eq!(names[3], "Snare");
        assert_eq!(names[4], "Clap");
        assert_eq!(names[5], "Closed Hat");
        assert_eq!(pattern.notes()[..6], [36, 56, 37, 38, 39, 42]);
        assert_eq!(outcome.no_pad, [1]);
        assert_eq!(outcome.cleared, ["Pad 3"]);
        assert_eq!(outcome.added.len(), 10);
        // 2 named + Cowbell + 10 added = 13 rows, 3 blank.
        assert_eq!(names.iter().filter(|n| n.is_empty()).count(), 3);
        assert_eq!(steps(&pattern, 1, 1), [2]);
        assert_eq!(steps(&pattern, 0, 3), [6]);
        // Undo puts it all back.
        before.write_to(&pattern);
        assert_eq!(Rows::of(&pattern), before);
    }
}
