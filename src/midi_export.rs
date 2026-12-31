//! MIDI export: the shown pattern, or A–H in turn, as a standard MIDI file.
//!
//! The notes are what the plugin plays with Humanize, Drift and Chaos at zero, so a pattern comes
//! out exactly as it is drawn:
//!
//! - Accents: Velocity Accent (or a louder velocity of the step's own), and a row's accent note on
//!   accented steps when the notes stay as the rows.
//! - Velocity per step, ratchets as separate notes splitting the step, rows of their own length
//!   written out, the Length parameter as a cap, each pattern's Rate.
//! - Swing: baked into the timing, or straight.
//! - Muted (or not soloed) and blank rows are left out.
//!
//! The shown pattern is exported for as many whole bars as it takes to play it once; A–H for two
//! bars each, A first. Timing is 4/4 at 120 BPM, 3840 ticks per quarter note (fine enough for every gate to read back exactly). With the rows' notes
//! each row is on its own MIDI channel; in General MIDI everything is on channel 10, the drums.
//!
//! At Rate 1/16 with straight timing, importing the file again (Bitwig mode, all its bars) gives
//! back the same steps, ratchets and velocities on the same rows; A–H come back with "Split across
//! patterns" from bar 1, two bars each.

use crate::export_tag::{Pans, Tag, TagRow};
use crate::groove::Groove;
use crate::midi_import::gm_name;
use crate::pattern::{Pattern, NUM_PATTERNS, NUM_ROWS, STEPS_PER_BAR};
use crate::theme::Family;
use midly::num::{u15, u24, u28, u4, u7};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};

/// Bars per pattern when exporting A–H.
pub const BARS_EACH: usize = 2;
const TICKS_PER_QUARTER: u16 = 3840;
const TICKS_PER_SIXTEENTH: f64 = TICKS_PER_QUARTER as f64 / 4.0;
/// 120 BPM.
const MICROSECONDS_PER_QUARTER: u32 = 500_000;
/// MIDI channel 10 (counted from 0): General MIDI's drums.
const GM_CHANNEL: u8 = 9;

/// What to export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// One pattern (0–7 = A–H).
    Pattern(usize),
    /// A–H in turn, [`BARS_EACH`] bars each.
    All,
}

/// Which notes the rows play in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// The rows' own notes (and accent notes), as the plugin plays them into the Drum Machine.
    Rows,
    /// General MIDI drum notes, chosen from the row names (see [`gm_note`]).
    Gm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub which: Which,
    pub layout: Layout,
    /// Swing baked into the timing (else straight).
    pub swing: bool,
}

/// The parameters the export needs, read once.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub velocity_normal: f64,
    pub velocity_accent: f64,
    /// The Length parameter (a cap on every pattern's length).
    pub cap: usize,
    /// The Rate parameter (an index into [`crate::rate`]'s values).
    pub rate: i32,
    /// Swing in percent (50–75).
    pub swing: f64,
    /// The Gate knob in percent (5–100).
    pub gate: f64,
}

impl Settings {
    pub fn of(params: &crate::DrumanyParams) -> Self {
        Self {
            velocity_normal: params.velocity_normal.value() as f64,
            velocity_accent: params.velocity_accent.value() as f64,
            cap: params.length.value().max(1) as usize,
            rate: params.rate.value(),
            swing: params.swing.value() as f64,
            gate: params.gate.value() as f64,
        }
    }
}

/// One note in the file. Times in sixteenths from the start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub start: f64,
    pub length: f64,
    pub note: u8,
    pub velocity: u8,
    /// MIDI channel, 0–15.
    pub channel: u8,
    /// The row it is from, its pan (which a MIDI file can't have: see [`pans`]) and which hit of its
    /// step it is.
    pub row: usize,
    pub pan: i8,
    pub hit: u8,
}

/// Pattern `p`'s Rate (its own or the parameter's) in steps per bar.
fn steps_per_bar(pattern: &Pattern, settings: &Settings, p: usize) -> usize {
    crate::rate::steps_per_bar(pattern.slot(p).effective_rate(settings.rate)) as usize
}

/// (pattern, bars) in the order they are written.
fn sections(pattern: &Pattern, settings: &Settings, which: Which) -> Vec<(usize, usize)> {
    match which {
        Which::Pattern(p) => {
            let length = pattern.slot(p).played_length(settings.cap);
            vec![(
                p,
                length.div_ceil(steps_per_bar(pattern, settings, p)).max(1),
            )]
        }
        Which::All => (0..NUM_PATTERNS).map(|p| (p, BARS_EACH)).collect(),
    }
}

/// How many bars the file will have.
pub fn bars(pattern: &Pattern, settings: &Settings, which: Which) -> usize {
    sections(pattern, settings, which)
        .iter()
        .map(|&(_, bars)| bars)
        .sum()
}

/// Every note of the export, in time order.
pub fn notes(pattern: &Pattern, settings: &Settings, options: Options) -> Vec<Note> {
    // The groove with nothing random: what is drawn, at the velocity it plays.
    let groove = Groove {
        seed: 0,
        humanize: 0.0,
        drift: 0.0,
        chaos: 0.0,
        velocity_normal: settings.velocity_normal,
        velocity_accent: settings.velocity_accent,
        gate: settings.gate,
    };
    let delay = swing_delay(settings, options);
    // Odd steps counted from the bar start, as the plugin plays (nothing swings at 1/1).
    let trigger = |step: usize, per_bar: usize| {
        step as f64 + if step % per_bar % 2 == 1 { delay } else { 0.0 }
    };
    let gm: [u8; NUM_ROWS] = gm_notes(pattern);

    let mut notes = Vec::new();
    let mut bar = 0;
    for (p, bars) in sections(pattern, settings, options.which) {
        let slot = pattern.slot(p);
        let per_bar = steps_per_bar(pattern, settings, p);
        // One step in sixteenths.
        let step_length = STEPS_PER_BAR as f64 / per_bar as f64;
        let start = (bar * STEPS_PER_BAR) as f64;
        let length = slot.played_length(settings.cap);
        for step in 0..bars * per_bar {
            let index = step % length;
            let gap = (trigger(step + 1, per_bar) - trigger(step, per_bar)) * step_length;
            let at = start + trigger(step, per_bar) * step_length;
            for row in (0..NUM_ROWS).filter(|&row| pattern.is_audible(row)) {
                let row_index = step % slot.played_row_length(row, settings.cap);
                let Some(plan) = groove.plan(pattern, p, row, step as i64, index, row_index) else {
                    continue;
                };
                let (note, channel) = match options.layout {
                    Layout::Rows => (plan.note, pattern.channel(row)),
                    Layout::Gm => (gm[row], GM_CHANNEL),
                };
                let interval = gap / plan.hits as f64;
                for hit in 0..plan.hits {
                    let velocity = groove.hit_velocity(&plan, step as i64, row, hit) * 127.0;
                    notes.push(Note {
                        start: at + hit as f64 * interval,
                        // The step's gate, as the plugin plays it.
                        length: interval * plan.gate,
                        note,
                        velocity: velocity.round().clamp(1.0, 127.0) as u8,
                        channel,
                        row,
                        pan: plan.pan,
                        hit,
                    });
                }
            }
        }
        bar += bars;
    }
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.note.cmp(&b.note)));
    // A long note ends where the next one of the same note on the same channel starts (as the
    // plugin ends it at the row's next hit), and at the end of the file.
    let end = (bars(pattern, settings, options.which) * STEPS_PER_BAR) as f64;
    // (From the back: where each note and channel next starts. Notes starting together don't
    // end each other.)
    let mut next_start = std::collections::HashMap::new();
    let mut i = notes.len();
    while i > 0 {
        let start = notes[i - 1].start;
        let together = notes[..i]
            .iter()
            .rev()
            .take_while(|n| n.start == start)
            .count();
        for note in &mut notes[i - together..i] {
            let next: f64 = next_start
                .get(&(note.note, note.channel))
                .copied()
                .unwrap_or(end);
            note.length = note.length.min(next.min(end) - start);
        }
        for note in &notes[i - together..i] {
            next_start.insert((note.note, note.channel), start);
        }
        i -= together;
    }
    notes
}

/// The notes' pan for the label, by row and sixteenth. The sixteenth is the step the import puts
/// the note on, so at 1/16 it all comes back; at a faster Rate the first of the notes that share a
/// step decides. A ratchet's later hits come after every step's first: the import may put them on a
/// step of their own (at slow Rates, or with swing baked in), and skips them otherwise.
fn pans(notes: &[Note]) -> Pans {
    let mut pans = Pans::new();
    let (first, later): (Vec<&Note>, Vec<&Note>) = notes.iter().partition(|note| note.hit == 0);
    for note in first.into_iter().chain(later) {
        let step = note.start.round() as i64;
        pans.entry((note.row, step)).or_insert(note.pan);
    }
    pans.retain(|_, pan| *pan != 0);
    pans
}

/// Whether any note of `which` is panned: a MIDI file, or a clip dragged out, loses it.
pub fn has_pan(params: &crate::DrumanyParams, which: Which) -> bool {
    let options = Options {
        which,
        layout: Layout::Rows,
        swing: false,
    };
    notes(&params.pattern, &Settings::of(params), options)
        .iter()
        .any(|note| note.pan != 0)
}

/// How late swing makes every odd step, in steps (as in the plugin), or 0 if it isn't baked in.
fn swing_delay(settings: &Settings, options: Options) -> f64 {
    if options.swing {
        (2.0 * settings.swing / 100.0 - 1.0).clamp(0.0, 0.5)
    } else {
        0.0
    }
}

/// The export as a standard MIDI file (format 0).
pub fn write(pattern: &Pattern, settings: &Settings, options: Options) -> Vec<u8> {
    let ticks = |sixteenths: f64| (sixteenths * TICKS_PER_SIXTEENTH).round().max(0.0) as u64;
    let end = ticks((bars(pattern, settings, options.which) * STEPS_PER_BAR) as f64);
    // (tick, note-offs first, channel, message)
    let mut timed: Vec<(u64, bool, u8, MidiMessage)> = Vec::new();
    let notes = notes(pattern, settings, options);
    for note in &notes {
        let on = ticks(note.start);
        // (The length rounded on its own, so it reads back as it was set.)
        let off = (on + ticks(note.length)).max(on + 1);
        let key = u7::new(note.note.min(127));
        timed.push((
            on,
            true,
            note.channel,
            MidiMessage::NoteOn {
                key,
                vel: u7::new(note.velocity),
            },
        ));
        timed.push((
            off,
            false,
            note.channel,
            MidiMessage::NoteOff {
                key,
                vel: u7::new(0),
            },
        ));
    }
    timed.sort_by_key(|&(tick, is_on, _, _)| (tick, is_on));

    let mut tag = tag(pattern, options.layout);
    tag.swing = (swing_delay(settings, options) * 10_000.0).round() as u16;
    tag.gate = settings.gate.round() as u16;
    tag.pans = pans(&notes);
    let texts = tag.texts();
    let mut track = vec![meta(0, MetaMessage::TrackName(b"Drumany"))];
    // The label that tells Drumany's import how to read the file back (see `export_tag`).
    track.extend(
        texts
            .iter()
            .map(|text| meta(0, MetaMessage::Text(text.as_bytes()))),
    );
    track.extend([
        meta(0, MetaMessage::Tempo(u24::new(MICROSECONDS_PER_QUARTER))),
        // 4/4, a click every quarter, 8 thirty-seconds to a quarter.
        meta(0, MetaMessage::TimeSignature(4, 2, 24, 8)),
    ]);
    let mut now = 0;
    for (tick, _, channel, message) in timed {
        track.push(TrackEvent {
            delta: u28::new((tick - now) as u32),
            kind: TrackEventKind::Midi {
                channel: u4::new(channel),
                message,
            },
        });
        now = tick;
    }
    // The file lasts its whole bars, even when the last ones are quiet.
    track.push(meta(
        end.saturating_sub(now) as u32,
        MetaMessage::EndOfTrack,
    ));

    let smf = Smf {
        header: Header::new(
            Format::SingleTrack,
            Timing::Metrical(u15::new(TICKS_PER_QUARTER)),
        ),
        tracks: vec![track],
    };
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes)
        .expect("writing to memory doesn't fail");
    bytes
}

/// The export's label: this version, the layout, and every row.
fn tag(pattern: &Pattern, layout: Layout) -> Tag {
    let gm = gm_notes(pattern);
    Tag {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        gm: layout == Layout::Gm,
        swing: 0,
        gate: crate::pattern::DEFAULT_GATE,
        rows: (0..NUM_ROWS)
            .map(|row| {
                let (note, name) = (pattern.note(row), pattern.name(row));
                TagRow {
                    note,
                    accent: pattern.accent_note(row),
                    file_note: match layout {
                        Layout::Rows => note,
                        Layout::Gm => gm[row],
                    },
                    channel: pattern.channel(row),
                    name,
                }
            })
            .collect(),
        pans: Pans::new(),
    }
}

fn meta(delta: u32, message: MetaMessage<'_>) -> TrackEvent<'_> {
    TrackEvent {
        delta: u28::new(delta),
        kind: TrackEventKind::Meta(message),
    }
}

/// Every row's General MIDI note (see [`gm_note`]). When two rows that play would share one, the
/// second gets General MIDI's other one if there is one: a second snare Electric Snare (40), a
/// second kick Bass Drum 2 (35), a second crash Crash 2, a second ride Ride 2.
fn gm_notes(pattern: &Pattern) -> [u8; NUM_ROWS] {
    let mut taken: Vec<u8> = Vec::new();
    std::array::from_fn(|row| {
        let mut note = gm_note(&pattern.name(row), pattern.note(row));
        if pattern.is_blank(row) {
            return note;
        }
        if taken.contains(&note) {
            let other = match note {
                38 => 40,
                36 => 35,
                49 => 57,
                51 => 59,
                _ => note,
            };
            if !taken.contains(&other) {
                note = other;
            }
        }
        taken.push(note);
        note
    })
}

/// The General MIDI drum note for a row: by its name (a GM name such as "Low Tom" or "Ride Bell",
/// or a kind of drum such as "Kick", "Open Hat", "Rim" or "Shaker"), or for a row without a known
/// name by the default layout (C1 Kick, C#1 Snare, D1 Closed hi-hat, D#1 Open hi-hat). Otherwise
/// the row's own note.
pub fn gm_note(name: &str, note: u8) -> u8 {
    let lower = name.trim().to_lowercase();
    if let Some(gm) = (35..=81).find(|&n| gm_name(n).to_lowercase() == lower) {
        return gm;
    }
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |keys: &[&str]| {
        keys.iter()
            .any(|key| words.iter().any(|word| word.starts_with(key)))
    };
    let by_kind = match Family::of(name) {
        Family::Kick => Some(36),
        Family::Snare if has(&["clap", "cp"]) => Some(39),
        Family::Snare if has(&["rim", "rs", "side", "stick"]) => Some(37),
        Family::Snare => Some(38),
        Family::HiHat if has(&["open", "oh"]) => Some(46),
        Family::HiHat if has(&["pedal", "foot"]) => Some(44),
        Family::HiHat => Some(42),
        Family::Tom if has(&["floor"]) => Some(41),
        Family::Tom if has(&["low", "lo"]) => Some(45),
        Family::Tom if has(&["mid"]) => Some(47),
        Family::Tom if has(&["high", "hi"]) => Some(50),
        Family::Tom => Some(47),
        Family::Cymbal if has(&["ride"]) && has(&["bell"]) => Some(53),
        Family::Cymbal if has(&["ride", "rd"]) => Some(51),
        Family::Cymbal if has(&["china"]) => Some(52),
        Family::Cymbal if has(&["splash"]) => Some(55),
        Family::Cymbal => Some(49),
        Family::Percussion => [
            (&["cowbell", "cow"][..], 56),
            (&["tamb"], 54),
            (&["shake", "maraca"], 70),
            (&["cabasa"], 69),
            (&["conga"], 63),
            (&["bongo"], 60),
            (&["timbal"], 65),
            (&["agogo"], 67),
            (&["clave"], 75),
            (&["wood", "block"], 76),
            (&["whistle"], 71),
            (&["guiro"], 73),
            (&["vibra"], 58),
            (&["triangle"], 81),
        ]
        .into_iter()
        .find(|(keys, _)| has(keys))
        .map(|(_, gm)| gm),
        Family::Other => None,
    };
    by_kind.unwrap_or(match note {
        36 => 36,
        37 => 38,
        38 => 42,
        39 => 46,
        note => note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi_import::{self, BarRange, Mode};
    use crate::state::SlotState;

    fn settings() -> Settings {
        Settings {
            velocity_normal: 100.0,
            velocity_accent: 127.0,
            cap: 32,
            rate: crate::rate::DEFAULT_RATE,
            swing: 50.0,
            gate: crate::pattern::DEFAULT_GATE as f64,
        }
    }

    const STRAIGHT: Options = Options {
        which: Which::Pattern(0),
        layout: Layout::Rows,
        swing: false,
    };

    /// Gates on row 0 of pattern 0 (steps 0, 2, 3, 5, 9, 12): (step, ratchet, gate).
    const GATES: [(usize, u8, u16); 6] = [
        (0, 1, 45),
        (2, 1, 0),
        (3, 2, 50),
        (5, 1, 250),
        (9, 3, 80),
        (12, 1, 5),
    ];

    /// (With swing baked in, ratchets don't import back as ratchets: their hits aren't even.)
    fn gated(pattern: &Pattern, ratchets: bool) {
        let slot = pattern.slot(0);
        slot.clear();
        slot.set_length(16);
        for (step, ratchet, gate) in GATES {
            slot.set_step(0, step, true);
            slot.set_ratchet(0, step, if ratchets { ratchet } else { 1 });
            slot.set_step_gate(0, step, gate);
        }
    }

    #[test]
    fn note_lengths_follow_the_gates_end_at_the_next_hit_and_import_back_exactly() {
        for (swing, percent, knob) in [
            (false, 50.0, 90.0),
            (true, 58.0, 90.0),
            (true, 66.0, 90.0),
            (false, 50.0, 45.0),
        ] {
            let pattern = Pattern::default();
            gated(&pattern, !swing);
            // A long one that meets the next hit two steps on: ends right there.
            pattern.slot(0).set_step(0, 14, true);
            pattern.slot(0).set_step_gate(0, 14, 800);
            pattern.slot(0).set_step(0, 15, true);
            let settings = Settings {
                swing: percent,
                gate: knob,
                ..settings()
            };
            // The Gate knob scales every length; the import takes it back out.
            let scale = knob / 90.0;
            let options = Options { swing, ..STRAIGHT };
            let notes = notes(&pattern, &settings, options);
            let delay = swing_delay(&settings, options);
            let first = notes.iter().find(|n| n.start == 0.0).unwrap();
            assert!(
                (first.length - 0.45 * scale * (1.0 + delay)).abs() < 1e-9,
                "{first:?}"
            );
            let at_14 = notes.iter().find(|n| n.start == 14.0).unwrap();
            assert!((at_14.length - (1.0 + delay)).abs() < 1e-9, "{at_14:?}");
            // The last note ends with the file.
            let last = notes.last().unwrap();
            assert!(last.start + last.length <= 16.0 + 1e-9);

            for mode in [Mode::Auto, Mode::Bitwig] {
                let file = midi_import::read(&write(&pattern, &settings, options)).unwrap();
                let imported = midi_import::build(&file, mode, &[BarRange { from: 1, count: 1 }]);
                let gates = &imported.patterns[0].gates[0];
                for (step, _, gate) in GATES {
                    assert_eq!(gates[step], gate, "swing {percent} {mode:?} step {step}");
                }
                // The one that met the next hit: as long as it played.
                if knob == 90.0 {
                    assert_eq!(gates[14], 100, "swing {percent} {mode:?}");
                }
                assert_eq!(gates[1], 0);
            }
        }
    }

    /// A pattern with a bit of everything: steps, ratchets, step velocities, both kinds of
    /// accent, a row of its own length, and a muted row.
    fn busy(p: usize, pattern: &Pattern) {
        let slot = pattern.slot(p);
        slot.clear();
        slot.set_length(32);
        for step in (0..32).step_by(4) {
            slot.set_step(0, step, true);
        }
        slot.set_step(1, 4 + p, true);
        slot.set_step(1, 12, true);
        slot.set_step_velocity(1, 12, 64);
        for step in (0..32).step_by(2) {
            slot.set_step(2, step, true);
        }
        slot.set_ratchet(2, 6, 2);
        slot.set_ratchet(2, 14, 3);
        slot.set_ratchet(2, 30, 4);
        slot.set_step_velocity(2, 10, 30);
        slot.set_accent(0, true);
        slot.set_accent(16, true);
        slot.set_row_accent(1, 12, true);
        // A row of 12 against 32: written out.
        slot.set_row_length(5, 12);
        slot.set_step(5, 3, true);
        slot.set_step(5, 7, true);
    }

    /// What the plugin plays on pattern `p`'s step `step` of row `row`: on, hits, velocity.
    fn played(pattern: &Pattern, p: usize, row: usize, step: usize) -> Option<(u8, u8)> {
        let s = settings();
        let slot = pattern.slot(p);
        if !pattern.is_audible(row) {
            return None;
        }
        let index = step % slot.played_length(s.cap);
        let row_index = step % slot.played_row_length(row, s.cap);
        if !slot.is_on(row, row_index) {
            return None;
        }
        let accent = slot.is_accent(index) || slot.is_row_accent(row, row_index);
        let own = slot.step_velocity(row, row_index);
        let velocity = match (own, accent) {
            (0, false) => s.velocity_normal as u8,
            (0, true) => s.velocity_accent as u8,
            (own, false) => own,
            (own, true) => own.max(s.velocity_accent as u8),
        };
        Some((slot.ratchet(row, row_index), velocity))
    }

    /// The imported slot against what pattern `p` plays over `steps` steps.
    fn assert_same(pattern: &Pattern, p: usize, imported: &SlotState, steps: usize) {
        assert_eq!(imported.length as usize, steps);
        for row in 0..NUM_ROWS {
            for step in 0..steps {
                let on = imported.steps[row] & (1 << step) != 0;
                let got = on.then(|| {
                    (
                        ((imported.ratchets[row] >> (2 * step)) & 0b11) as u8 + 1,
                        imported.velocities[row][step],
                    )
                });
                assert_eq!(
                    got,
                    played(pattern, p, row, step),
                    "{p} row {row} step {step}"
                );
            }
        }
    }

    #[test]
    fn pan_comes_back_in_drumany_and_changes_no_note() {
        let pattern = Pattern::default();
        busy(0, &pattern);
        for which in [Which::Pattern(0), Which::All] {
            for (layout, percent) in [
                (Layout::Rows, 50.0),
                (Layout::Rows, 66.7),
                (Layout::Gm, 66.7),
            ] {
                let slot = pattern.slot(0);
                let set = |by: i32| {
                    for step in 0..32 {
                        for row in 0..NUM_ROWS {
                            slot.set_step_pan(row, step, (by * (step as i32 * 6 - 96)) as i8);
                        }
                    }
                };
                let settings = Settings {
                    swing: percent,
                    ..settings()
                };
                let options = Options {
                    which,
                    layout,
                    swing: true,
                };
                set(0);
                let centred = midi_import::read(&write(&pattern, &settings, options)).unwrap();
                set(1);
                let file = midi_import::read(&write(&pattern, &settings, options)).unwrap();
                assert_eq!(file.hits, centred.hits);
                let ranges = [
                    BarRange { from: 1, count: 1 },
                    BarRange { from: 2, count: 1 },
                ];
                let back = midi_import::build(&file, Mode::Auto, &ranges);
                let mut panned = 0;
                for (i, imported) in back.patterns.iter().enumerate() {
                    for row in 0..NUM_ROWS {
                        for step in 0..16 {
                            let on = imported.steps[row] & (1 << step) != 0;
                            // (With swing a ratchet's later hit can be on the next step.)
                            let from = (16 * i + step) % slot.played_row_length(row, 32);
                            let from = from - !slot.is_on(row, from) as usize * on as usize;
                            let pan = if on { slot.step_pan(row, from) } else { 0 };
                            assert_eq!(
                                imported.pans[row][step], pan,
                                "{i} {row} {step} {layout:?} {percent}"
                            );
                            panned += (pan != 0) as usize;
                        }
                    }
                }
                assert!(panned > 20, "{panned}");
                // Another layout chosen by hand: no label, and all in the middle.
                let plain = midi_import::build(&file, Mode::Bitwig, &ranges);
                assert_eq!(plain.patterns[0].pans, SlotState::empty().pans);
            }
        }
    }

    #[test]
    fn an_exported_pattern_imports_back_as_the_same_pattern() {
        let pattern = Pattern::default();
        busy(0, &pattern);
        pattern.set_muted(3, true);
        pattern.slot(0).set_step(3, 8, true);
        let bytes = write(&pattern, &settings(), STRAIGHT);

        let file = midi_import::read(&bytes).unwrap();
        assert_eq!(file.bars, 2);
        assert!(file.other_time_signatures.is_empty());
        let imported = midi_import::build(&file, Mode::Bitwig, &[BarRange { from: 1, count: 2 }]);
        // The same notes on the same rows.
        for source in &imported.row_sources {
            assert_eq!(source.notes, [pattern.note(source.row)]);
        }
        assert_same(&pattern, 0, &imported.patterns[0], 32);
        // (Something to compare: four rows, ratchets and accents.)
        let slot = &imported.patterns[0];
        let on: u32 = slot.steps.iter().map(|bits| bits.count_ones()).sum();
        assert_eq!((imported.used_rows, on), (4, 8 + 2 + 16 + 6));
        assert_ne!(slot.ratchets[2], 0);
        assert_eq!(slot.velocities[1][12], 127);
        // The muted row is left out.
        assert_eq!(imported.patterns[0].steps[3], 0);
    }

    /// Rows like a Bitwig kit's, with Snare 2 on F#1 (42) and toms on 44–46: notes that look
    /// like General MIDI's kick, snare and hi-hat (36, 38, 42) but aren't.
    fn bitwig_kit(pattern: &Pattern) {
        let notes = [
            36, 37, 38, 42, 44, 45, 46, 39, 40, 41, 43, 47, 48, 49, 50, 51,
        ];
        let names = std::array::from_fn(|row| {
            [
                "Kick",
                "Snare",
                "HH Closed",
                "Snare 2",
                "Tom Hi",
                "Tom Mid",
                "Tom Low",
            ]
            .get(row)
            .map_or_else(String::new, |name| name.to_string())
        });
        pattern.set_rows(&notes, &names);
        pattern.set_accent_note(1, Some(50));
        let slot = pattern.slot(0);
        slot.clear();
        for (row, steps) in [
            (0, &[0, 8, 10][..]),
            (1, &[4, 12]),
            (2, &[0, 2, 4, 6, 8, 10, 12, 14]),
            (3, &[14]),
            (4, &[13]),
            (5, &[14]),
            (6, &[15]),
        ] {
            for &step in steps {
                slot.set_step(row, step, true);
            }
        }
        slot.set_row_accent(1, 12, true);
        slot.set_ratchet(6, 15, 2);
    }

    /// (note, channel 0–15) of every note-on in the file.
    fn channels_in(bytes: &[u8]) -> Vec<(u8, u8)> {
        let smf = Smf::parse(bytes).unwrap();
        smf.tracks[0]
            .iter()
            .filter_map(|event| match event.kind {
                TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOn { key, .. },
                } => Some((key.as_int(), channel.as_int())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn rows_go_out_on_their_channels_and_general_midi_on_channel_10() {
        let pattern = Pattern::default();
        bitwig_kit(&pattern);
        pattern.set_channel(0, 3);
        pattern.set_channel(2, 9);
        let rows = channels_in(&write(&pattern, &settings(), STRAIGHT));
        let row_of = |note: u8| pattern.notes().iter().position(|&n| n == note).unwrap();
        for (note, channel) in &rows {
            let row = row_of(*note);
            assert_eq!(*channel, pattern.channel(row), "note {note}");
        }
        assert!(rows.iter().any(|&(_, channel)| channel == 3));
        let gm = Options {
            layout: Layout::Gm,
            ..STRAIGHT
        };
        let gm = channels_in(&write(&pattern, &settings(), gm));
        assert!(!gm.is_empty() && gm.iter().all(|&(_, channel)| channel == 9));
    }

    #[test]
    fn a_drumany_export_imports_back_with_its_own_rows() {
        let pattern = Pattern::default();
        bitwig_kit(&pattern);
        pattern.set_channel(1, 4);
        pattern.set_channel(15, 15);
        let file = midi_import::read(&write(&pattern, &settings(), STRAIGHT)).unwrap();
        assert!(file.tag.is_some());
        let imported = midi_import::build(&file, Mode::Auto, &[BarRange::default()]);
        assert_eq!(imported.mode, Mode::Bitwig);
        assert_eq!(imported.notes, pattern.notes());
        assert_eq!(imported.names, pattern.names());
        assert_eq!(imported.accent_notes, Some(pattern.accent_notes()));
        assert_eq!(imported.channels, Some(pattern.channels()));
        // The accented snare (on its accent note, 50) is back on the snare row.
        assert_same(&pattern, 0, &imported.patterns[0], 16);
        assert_eq!(imported.patterns[0].velocities[1][12], 127);

        // Without the label, Auto still sees Bitwig: 37 is the snare, 38 the hi-hat.
        let unlabelled = midi_import::MidiFile {
            hits: file.hits.clone(),
            other_time_signatures: Vec::new(),
            tag: None,
            ..file
        };
        let guess = midi_import::guess_mode(&unlabelled.hits);
        assert_eq!(guess.mode, Some(Mode::Bitwig));
        // (The accented snare is on its accent note, so 37 has one hit: the hi-hat tells.)
        assert_eq!(guess.why, "38 played steadily, as a hi-hat");
        let guessed = midi_import::build(&unlabelled, Mode::Auto, &[BarRange::default()]);
        // The snare on its row (but the accented one on 50's: only the label knows it's the
        // snare's accent note).
        assert_eq!(guessed.patterns[0].steps[1], 1 << 4);
        assert_eq!(guessed.patterns[0].steps[2], pattern.slot(0).row_steps(2));
        assert_eq!(guessed.patterns[0].steps[14], 1 << 12);
        assert_eq!(guessed.patterns[0].steps[3], 0, "row 4 is 39 in Bitwig");

        // A label is only used with Auto: Bitwig and General MIDI do as they say.
        let as_gm = midi_import::build(&file, Mode::Gm, &[BarRange::default()]);
        assert_eq!(as_gm.accent_notes, None);
        assert_eq!(as_gm.channels, None);
        assert_ne!(as_gm.names, pattern.names());
    }

    #[test]
    fn a_general_midi_export_gets_its_rows_back_too() {
        let pattern = Pattern::default();
        bitwig_kit(&pattern);
        let options = Options {
            layout: Layout::Gm,
            ..STRAIGHT
        };
        let file = midi_import::read(&write(&pattern, &settings(), options)).unwrap();
        // In the file: General MIDI (the snare on 38, the hi-hat on 42).
        let notes = |at: f64| {
            let mut notes: Vec<u8> = file
                .hits
                .iter()
                .filter(|h| h.pos == at)
                .map(|h| h.note)
                .collect();
            notes.sort_unstable();
            notes
        };
        assert_eq!(notes(4.0), [38, 42]);
        // Snare 2 on Electric Snare, the toms on General MIDI's toms.
        assert_eq!(notes(14.0), [40, 42, 47]);
        assert_eq!(notes(13.0), [50]);
        // Imported: the rows as they were.
        let imported = midi_import::build(&file, Mode::Auto, &[BarRange::default()]);
        assert_eq!(imported.mode, Mode::Gm);
        assert_eq!(imported.names, pattern.names());
        assert_eq!(imported.notes, pattern.notes());
        assert_same(&pattern, 0, &imported.patterns[0], 16);
    }

    #[test]
    fn a_through_h_import_back_split_across_the_patterns() {
        let pattern = Pattern::default();
        for p in 0..NUM_PATTERNS {
            busy(p, &pattern);
        }
        // A short pattern is played twice in its two bars; an empty one stays quiet.
        pattern.slot(3).set_length(16);
        pattern.slot(7).clear();
        let options = Options {
            which: Which::All,
            ..STRAIGHT
        };
        assert_eq!(bars(&pattern, &settings(), Which::All), 16);
        let file = midi_import::read(&write(&pattern, &settings(), options)).unwrap();
        assert_eq!(file.bars, 16, "the quiet H still counts");
        let ranges = midi_import::distribute(BarRange { from: 1, count: 2 }, file.bars, 8);
        let imported = midi_import::build(&file, Mode::Bitwig, &ranges);
        assert_eq!(imported.patterns.len(), NUM_PATTERNS);
        for (p, slot) in imported.patterns.iter().enumerate() {
            assert_same(&pattern, p, slot, 32);
        }
    }

    #[test]
    fn ratchets_split_the_step_and_swing_can_be_baked_in() {
        let pattern = Pattern::default();
        let slot = pattern.slot(0);
        slot.clear();
        slot.set_length(4);
        slot.set_step(0, 1, true);
        slot.set_ratchet(0, 1, 2);
        let mut s = settings();
        s.swing = 75.0;
        let starts = |swing| {
            let options = Options { swing, ..STRAIGHT };
            notes(&pattern, &s, options)
                .iter()
                .take(2)
                .map(|n| (n.start, n.length))
                .collect::<Vec<_>>()
        };
        // Straight: two hits in step 1.
        assert_eq!(starts(false), [(1.0, 0.45), (1.5, 0.45)]);
        // 75 %: step 1 starts half a step late and has half a step until step 2.
        assert_eq!(starts(true), [(1.5, 0.225), (1.75, 0.225)]);
    }

    #[test]
    fn rate_and_length_set_the_bars() {
        let pattern = Pattern::default();
        let slot = pattern.slot(0);
        slot.clear();
        slot.set_length(32);
        slot.set_step(0, 31, true);
        let s = settings();
        // 32 steps at 1/32 are one bar: the last step is at sixteenth 15.5.
        slot.set_rate(crate::rate::parse("1/32"));
        assert_eq!(bars(&pattern, &s, Which::Pattern(0)), 1);
        assert_eq!(notes(&pattern, &s, STRAIGHT)[0].start, 15.5);
        // At 1/8, 32 steps are four bars; at 1/1, 32 bars.
        slot.set_rate(crate::rate::parse("1/1"));
        assert_eq!(bars(&pattern, &s, Which::Pattern(0)), 32);
        slot.set_rate(crate::rate::parse("1/8"));
        assert_eq!(bars(&pattern, &s, Which::Pattern(0)), 4);
        // The Length parameter caps it: 12 steps at 1/16 still need a whole bar.
        slot.set_rate(None);
        let capped = Settings { cap: 12, ..s };
        assert_eq!(bars(&pattern, &capped, Which::Pattern(0)), 1);
    }

    #[test]
    fn accent_notes_play_as_the_rows_but_not_in_general_midi() {
        let pattern = Pattern::default();
        let slot = pattern.slot(0);
        slot.clear();
        slot.set_step(0, 0, true);
        slot.set_step(0, 4, true);
        slot.set_accent(0, true);
        pattern.set_accent_note(0, Some(50));
        let played = |layout| {
            notes(&pattern, &settings(), Options { layout, ..STRAIGHT })
                .iter()
                .map(|n| (n.note, n.velocity))
                .collect::<Vec<_>>()
        };
        assert_eq!(played(Layout::Rows), [(50, 127), (36, 100)]);
        assert_eq!(played(Layout::Gm), [(36, 127), (36, 100)]);
    }

    #[test]
    fn general_midi_notes_come_from_the_row_names() {
        for (name, note, gm) in [
            ("Kick", 36, 36),
            ("Snare", 37, 38),
            ("HH Closed", 38, 42),
            ("HH Open", 39, 46),
            ("Open Hat 2", 60, 46),
            ("Pedal Hat", 60, 44),
            ("Clap", 60, 39),
            ("Rim", 60, 37),
            ("Low Tom", 60, 45),
            ("Hi-Mid Tom", 60, 48),
            ("Floor Tom", 60, 41),
            ("Ride Bell", 60, 53),
            ("Crash", 60, 49),
            ("Shaker", 60, 70),
            ("Cowbell", 60, 56),
            ("Pad 9", 44, 44),
            ("", 37, 38),
        ] {
            assert_eq!(gm_note(name, note), gm, "{name}");
        }
        // Default rows in General MIDI import back onto the same rows.
        let pattern = Pattern::default();
        let options = Options {
            layout: Layout::Gm,
            ..STRAIGHT
        };
        let file = midi_import::read(&write(&pattern, &settings(), options)).unwrap();
        let imported = midi_import::build(&file, Mode::Auto, &[BarRange::default()]);
        assert_eq!(imported.mode, Mode::Gm);
        assert_same(&pattern, 0, &imported.patterns[0], 16);
    }
}
