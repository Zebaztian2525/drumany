use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

mod bitwig;
mod colours_panel;
mod columns;
mod config;
mod drag_out;
mod editor;
mod export_panel;
mod export_tag;
mod family_colours;
mod groove;
mod help;
mod history;
mod i18n;
mod import_panel;
mod kit;
mod knob;
mod midi_control;
mod midi_export;
mod midi_import;
mod pad_names;
mod pattern;
mod pattern_bar;
mod pattern_library;
mod play_mode;
#[cfg(test)]
mod preview;
mod random;
mod rate;
mod state;
mod synth;
mod theme;
mod widgets;
use groove::{Groove, StepPlan};
use midi_control::{control_index, MidiControl, Quantize, Switch};
use pattern::{Pattern, NUM_ROWS, NUM_STEPS, STEPS_PER_BAR};
use play_mode::{PlayMode, Running, Triggers};
use rate::Bars;

/// The playhead while the transport is stopped.
pub const PLAYHEAD_STOPPED: i64 = i64::MIN;

/// Saved editor state from the fixed-size window (before 32 steps).
const OLD_EDITOR_STATE: &str = r#"{"size":[760,480]}"#;
/// Default Length cap: no cap (each pattern's own length decides).
const DEFAULT_LENGTH: i32 = NUM_STEPS as i32;
/// Host sixteenths per beat (4/4).
const SIXTEENTHS_PER_BEAT: f64 = 4.0;
/// A new Rate that comes this late after a bar start (in sixteenths: a 1/32 note) still counts
/// from that bar start.
const RATE_LATE_SIXTEENTHS: f64 = 0.5;
/// Float slack (in steps) when deciding whether a step boundary lies at/after the block start.
const STEP_EPSILON: f64 = 1e-6;
/// Scheduled steps kept per row: the one playing and the next one, which can start while the
/// previous step's (delayed) hits are still due.
const QUEUE_LEN: usize = 2;
/// Incoming events kept per block; more are dropped rather than allocating on the audio thread.
const MAX_INPUT_EVENTS: usize = 1024;
/// A block that starts at most this far (in beats) after the loop start, right where the
/// previous one reached the loop end, is the loop starting over. (nih-plug adds the block's
/// offset to a position the host gave for a mid-block loop restart, so it comes out late.)
const LOOP_RESTART_SLACK: f64 = 1.0;

/// How long a row's ▶ button holds its note, in seconds.
pub(crate) const PREVIEW_SECONDS: f32 = 0.2;
/// Note mode: a new key this soon after a step still counts for it. A bar is seldom a whole number
/// of samples, so a key on the beat can come a sample after the step there. Too short to hear, or
/// to hit by hand.
const KEY_SLACK_SECONDS: f64 = 0.001;
/// Note mode: keys pressed this soon after the one that started the pattern are one chord with it,
/// and the first counts, as step 1 already sounds in its key. Fingers landing together are up to
/// some 40 ms apart, also as Bitwig's Note Latch sends them again.
const CHORD_SECONDS: f64 = 0.05;
/// Sync: a first key this long after a grid step still starts right there, at once, instead of
/// waiting a whole step. At most a quarter of a step.
const SYNC_LATE_SECONDS: f64 = 0.03;
/// Beats in a bar, as patterns count them.
const BEATS_PER_BAR: f64 = STEPS_PER_BAR as f64 / SIXTEENTHS_PER_BEAT;
/// The tempo of Drumany's own clock if the host has never told one.
const FALLBACK_TEMPO: f64 = 120.0;

/// Panned notes' ids start here, away from the low ones a host may give the notes passed through.
const PANNED_IDS: i32 = 1 << 30;

/// A note that is sounding on one row.
#[derive(Clone, Copy)]
struct SoundingNote {
    /// The note that was actually sent, so a note change mid-note still gets the right NoteOff.
    note: u8,
    /// Its channel, likewise.
    channel: u8,
    /// Its note id, if it is panned (see [`Drumany::send_note_on`]).
    voice_id: Option<i32>,
    /// Samples from the start of the current block until the NoteOff.
    off_in: u64,
    /// Samples from the start of the current block to its NoteOn: negative if that was before.
    on_at: i64,
    velocity: f32,
    pan: i8,
}

/// The hits of one step on one row (1 + ratchets), positioned in global steps (see
/// [`rate`]) so they survive block boundaries and follow tempo changes. Already includes the
/// step's delay.
#[derive(Clone, Copy)]
struct ScheduledStep {
    plan: StepPlan,
    /// Global step the hits belong to (for per-hit randomness).
    step: i64,
    /// Position of the next hit, in global steps.
    next_pos: f64,
    /// Distance between hits, in steps.
    interval: f64,
    /// Index of the next hit, 0..plan.hits.
    next_hit: u8,
}

struct Drumany {
    params: Arc<DrumanyParams>,
    /// For the GUI's playheads: steps since the playing pattern started (each row's step is this
    /// mod its length), or [`PLAYHEAD_STOPPED`].
    playhead: Arc<AtomicI64>,
    sample_rate: f32,
    /// One sounding note per row.
    sounding: [Option<SoundingNote>; NUM_ROWS],
    /// Panned notes sent so far, for their note ids.
    panned: u32,
    /// Scheduled steps per row, oldest first.
    scheduled: [[Option<ScheduledStep>; QUEUE_LEN]; NUM_ROWS],
    /// Global step of the last step triggered, to avoid double-triggering a boundary that falls
    /// exactly on a block edge.
    last_step: Option<i64>,
    /// Host bars in global steps, at the Rate in effect: where Rate last changed and how many
    /// steps a bar has. A new Rate takes over at the next bar start.
    bars: Bars,
    /// Where the next block should start (in beats) if the transport keeps running continuously.
    expected_next_beat: Option<f64>,
    /// The pattern being played and the global step it started on: the pattern's step is
    /// (global step − anchor) mod its played length.
    current: usize,
    anchor: i64,
    /// MIDI pattern control: held notes and waiting changes.
    midi: MidiControl,
    /// MIDI control was on in the previous block.
    midi_was_on: bool,
    /// The transport ran in the previous block.
    was_running: bool,
    /// MIDI control changed the pattern while stopped: it starts with the first bar.
    midi_restart: bool,
    /// Incoming events of the block being processed. Allocated once.
    input: Vec<NoteEvent<()>>,
    /// Where the part of the host's block being run starts, in samples: added to the timing of
    /// the events sent.
    out_offset: u32,
    /// Per row: a note sounding from its ▶ button (see [`Self::run_previews`]).
    previews: [Option<SoundingNote>; NUM_ROWS],
    /// The previous block ran switched off (bypassed).
    bypassed: bool,
    /// Reset to step 1 was asked for: the next step triggered is the pattern's first.
    reset_pending: bool,
    /// The anchor the pattern had before a reset moved it. The host jumping or starting over
    /// gives it back, so the position says what plays again.
    before_reset: Option<i64>,
    /// The Reset parameter in the previous block: off → on resets.
    reset_was_on: bool,
    /// Tests: the Reset parameter, which only a host can set.
    #[cfg(test)]
    test_reset: bool,
    /// Free: where Drumany's own clock is, in beats, while it runs (the host's transport doesn't).
    free_beat: Option<f64>,
    /// Note: the trigger notes held, and how far the one that counts moves the notes (synth mode).
    triggers: Triggers,
    transpose: i32,
    /// Note: how far the next step and those after it are moved: a new key waits for the step.
    transpose_to: i32,
    /// Note: samples since a trigger note started the pattern.
    trigger_age: u64,
    /// Sync: a key is pressed and waits for the host's next grid step to start the pattern.
    pending: bool,
    /// Sync: every key is let go. The step that plays rings out, and at the next one it's over.
    ending: bool,
    /// Sync: that next step was reached.
    ended: bool,
    /// Sync: the pattern starts in this part, and its first step is due, also if its position is
    /// a little before (a key just after the grid step).
    first_due: bool,
    /// Sync: the host's beat where the own clock is at 0, and the grid it is a multiple of, in
    /// beats (0: none yet).
    sync_origin: f64,
    sync_grid: f64,
    /// Samples from the last step triggered to the start of the current part.
    since_step: i64,
    /// Note: where the host's position should be at the start of the next block.
    host_next: Option<f64>,
    /// The play mode in the previous block.
    mode_was: PlayMode,
    /// Note: the incoming events that are not trigger notes. Allocated once.
    untriggered: Vec<NoteEvent<()>>,
    /// The Run parameter in the previous block: off → on starts, on → off stops.
    run_was_on: bool,
    /// The last tempo the host told, for a host that tells none while stopped.
    last_tempo: f64,
    /// Tests: the Run parameter.
    #[cfg(test)]
    test_run: bool,
    /// Tests: the Hold parameter.
    #[cfg(test)]
    test_hold: bool,
    /// Tests: switched off, standing in for the Bypass parameter (which only a host can set).
    #[cfg(test)]
    test_bypass: bool,
}

/// What the host says about the transport for one block.
#[derive(Clone, Copy, Debug)]
struct BlockTransport {
    playing: bool,
    pos_beats: Option<f64>,
    tempo: Option<f64>,
    /// The loop, in beats, when it is on.
    loop_range: Option<(f64, f64)>,
}

/// Where a block's events go: the host, or a test.
type Out<'a> = dyn FnMut(NoteEvent<()>) + 'a;

#[derive(Params)]
pub struct DrumanyParams {
    /// Saved with the host project. Lock-free, so a GUI can edit it while the audio thread plays.
    #[persist = "pattern"]
    pub pattern: Pattern,

    /// Velocity for steps without accent.
    #[id = "vel_normal"]
    pub velocity_normal: IntParam,
    /// Velocity for steps marked in the accent lane.
    #[id = "vel_accent"]
    pub velocity_accent: IntParam,
    /// Cap on the pattern length: each pattern plays min(its own length, Length) steps and wraps
    /// there regardless of the bar. Before patterns A–H this was the pattern length itself.
    #[id = "length"]
    pub length: IntParam,
    /// Steps per sixteenth: ¼, ½, 1, 1.5, 2, 3 (an index into [`rate`]'s values). A change takes
    /// effect at the next bar start.
    #[id = "rate"]
    pub rate: IntParam,
    /// Swing in percent: 50 = straight, 66.7 = triplet feel, 75 = dotted.
    #[id = "swing"]
    pub swing: FloatParam,
    /// Random velocity per hit and delay per step.
    #[id = "humanize"]
    pub humanize: FloatParam,
    /// Slow shared velocity/timing curve over about two bars.
    #[id = "drift"]
    pub drift: FloatParam,
    /// Skipped steps and ghost notes.
    #[id = "chaos"]
    pub chaos: FloatParam,
    /// Seed for all randomness. Same seed, same performance.
    #[id = "seed"]
    pub seed: IntParam,
    /// Every note's length, in percent of a step: 5–100, 90 as Drumany has always played. It
    /// scales the steps' own note lengths (gates) the same way: at 45 a step set to 200 % plays
    /// 100 %.
    #[id = "gate"]
    pub gate: FloatParam,
    /// Drumany switched off: the CLAP bypass, so it is Bitwig's own on/off button for the device
    /// too. Off, Drumany plays nothing of its own and passes every incoming note on (see
    /// [`Drumany::run_bypassed`]).
    #[id = "bypass"]
    pub bypass: BoolParam,
    /// Reset to step 1: going from off to on starts the playing pattern over at the next step
    /// (see [`Drumany::reset_step`]). For automation and controllers; the window's button and the
    /// reset note do the same.
    #[id = "reset"]
    pub reset: BoolParam,
    /// Free: going from off to on starts Drumany on its own clock, off stops it (see
    /// [`Drumany::own_transport`]). Loaded as off, so a project never starts playing by itself.
    #[id = "run"]
    pub run: BoolParam,
    /// Note: the pattern plays on after its key is let go, until this is off again.
    #[id = "hold"]
    pub hold: BoolParam,

    /// Editor window size, saved with the host project.
    #[persist = "editor-state"]
    editor_state: Arc<EguiState>,
}

/// The Gate knob, starting at `percent` (tests start it elsewhere).
fn gate_param(percent: f32) -> FloatParam {
    FloatParam::new(
        "Gate",
        percent,
        FloatRange::Linear {
            min: pattern::MIN_GATE as f32,
            max: 100.0,
        },
    )
    .with_unit(" %")
    .with_step_size(1.0)
    .with_value_to_string(formatters::v2s_f32_rounded(0))
}

fn percent_param(name: &str) -> FloatParam {
    FloatParam::new(
        name,
        0.0,
        FloatRange::Linear {
            min: 0.0,
            max: 100.0,
        },
    )
    .with_unit(" %")
    .with_step_size(1.0)
    .with_value_to_string(formatters::v2s_f32_rounded(0))
}

/// Rate, starting at `index` (tests start it elsewhere).
fn rate_param(index: i32) -> IntParam {
    IntParam::new(
        "Rate",
        index,
        IntRange::Linear {
            min: 0,
            max: rate::RATES as i32 - 1,
        },
    )
    .with_value_to_string(Arc::new(|index| rate::label(index).to_owned()))
    .with_string_to_value(Arc::new(rate::parse))
}

/// Swing, starting at `percent` (tests start it elsewhere).
fn swing_param(percent: f32) -> FloatParam {
    FloatParam::new(
        "Swing",
        percent,
        FloatRange::Linear {
            min: 50.0,
            max: 75.0,
        },
    )
    .with_unit(" %")
    .with_step_size(0.1)
    .with_value_to_string(formatters::v2s_f32_rounded(1))
}

impl Default for DrumanyParams {
    fn default() -> Self {
        Self {
            pattern: Pattern::default(),
            velocity_normal: IntParam::new(
                "Velocity Normal",
                100,
                IntRange::Linear { min: 1, max: 127 },
            ),
            velocity_accent: IntParam::new(
                "Velocity Accent",
                127,
                IntRange::Linear { min: 1, max: 127 },
            ),
            length: IntParam::new(
                "Length",
                DEFAULT_LENGTH,
                IntRange::Linear {
                    min: 1,
                    max: NUM_STEPS as i32,
                },
            )
            .with_unit(" steps"),
            rate: rate_param(rate::DEFAULT_RATE),
            swing: swing_param(50.0),
            humanize: percent_param("Humanize"),
            drift: percent_param("Drift"),
            chaos: percent_param("Chaos"),
            seed: IntParam::new("Seed", 0, IntRange::Linear { min: 0, max: 999 }),
            gate: gate_param(pattern::DEFAULT_GATE as f32),
            bypass: BoolParam::new("Bypass", false).make_bypass(),
            reset: BoolParam::new("Reset to step 1", false),
            run: BoolParam::new("Run", false),
            hold: BoolParam::new("Hold", false),
            editor_state: EguiState::from_size(editor::WIDTH, editor::HEIGHT),
        }
    }
}

impl Default for Drumany {
    fn default() -> Self {
        Self {
            params: Arc::new(DrumanyParams::default()),
            playhead: Arc::new(AtomicI64::new(PLAYHEAD_STOPPED)),
            sample_rate: 44100.0,
            sounding: [None; NUM_ROWS],
            panned: 0,
            scheduled: [[None; QUEUE_LEN]; NUM_ROWS],
            last_step: None,
            bars: Bars::default(),
            expected_next_beat: None,
            current: 0,
            anchor: 0,
            midi: MidiControl::new(Some(0)),
            midi_was_on: false,
            was_running: false,
            midi_restart: false,
            input: Vec::with_capacity(MAX_INPUT_EVENTS),
            out_offset: 0,
            previews: [None; NUM_ROWS],
            bypassed: false,
            reset_pending: false,
            before_reset: None,
            reset_was_on: false,
            #[cfg(test)]
            test_reset: false,
            free_beat: None,
            triggers: Triggers::default(),
            transpose: 0,
            transpose_to: 0,
            trigger_age: 0,
            pending: false,
            ending: false,
            ended: false,
            first_due: false,
            sync_origin: 0.0,
            sync_grid: 0.0,
            since_step: i64::MAX,
            host_next: None,
            mode_was: PlayMode::default(),
            untriggered: Vec::with_capacity(MAX_INPUT_EVENTS),
            run_was_on: false,
            last_tempo: FALLBACK_TEMPO,
            #[cfg(test)]
            test_run: false,
            #[cfg(test)]
            test_hold: false,
            #[cfg(test)]
            test_bypass: false,
        }
    }
}

/// Where global step `step` triggers, in steps. Odd steps, counted from the start of their bar
/// in `bars` (so the swing follows the bar whatever the pattern length, and every bar swings the
/// same at every Rate, even after a bar of 1/1), are pushed back by `delay` steps. `origin`: the
/// host's beat where step 0 is, for a pattern started on the host's grid (Sync): odd then means odd
/// there, so it swings with the other tracks. Otherwise 0.
fn trigger_pos(step: i64, delay: f64, origin: f64, bars: &Bars) -> f64 {
    let ahead = origin.rem_euclid(BEATS_PER_BAR) / BEATS_PER_BAR * bars.steps_per_bar as f64;
    let ahead = if (ahead - ahead.round()).abs() < 1e-3 {
        ahead.round() as i64
    } else {
        0
    };
    let in_bar = step - bars.bar_start(bars.bar_of(step)) + ahead;
    step as f64
        + if in_bar.rem_euclid(2) == 1 {
            delay
        } else {
            0.0
        }
}

/// Steps pattern `p` plays: its own length, capped by the Length parameter.
#[cfg(test)]
fn played_length(pattern: &Pattern, p: usize, cap: i32) -> i64 {
    (pattern.slot(p).length() as i64)
        .min(cap as i64)
        .clamp(1, NUM_STEPS as i64)
}

/// Positions in one part of a block, in steps of the Rate in effect: where it starts and ends,
/// and conversions between steps and samples.
#[derive(Clone, Copy)]
struct Grid {
    samples_per_step: f64,
    /// The part's first and end position, in global steps.
    start: f64,
    end: f64,
    /// A control note up to a sample after a boundary still counts as on it.
    late: f64,
    ms_to_steps: f64,
    num_samples: u64,
}

impl Grid {
    /// A part of `num_samples` starting `sixteenths` into the song, with `bars`.
    fn new(
        bars: &Bars,
        sixteenths: f64,
        samples_per_beat: f64,
        num_samples: u64,
        sample_rate: f64,
    ) -> Self {
        let samples_per_step = samples_per_beat / SIXTEENTHS_PER_BEAT / bars.rate();
        let start = bars.step_at(sixteenths);
        Self {
            samples_per_step,
            start,
            end: start + num_samples as f64 / samples_per_step,
            late: 1.0 / samples_per_step + STEP_EPSILON,
            ms_to_steps: sample_rate / 1000.0 / samples_per_step,
            num_samples,
        }
    }

    /// The position of the sample `timing` samples into the part.
    fn pos_of(&self, timing: u64) -> f64 {
        self.start + timing as f64 / self.samples_per_step
    }

    /// The sample (into the part) of position `pos`, kept inside the part.
    fn offset(&self, pos: f64) -> u64 {
        (((pos - self.start) * self.samples_per_step)
            .round()
            .max(0.0) as u64)
            .min(self.num_samples - 1)
    }

    /// A note's length in samples: `gate` (a part, see [`groove::StepPlan::gate`]) of the
    /// `steps` to the next hit. A note that would reach the row's next hit ends right there
    /// instead, its NoteOff just before that NoteOn (see `run_part`).
    fn note_samples(&self, steps: f64, gate: f64) -> u64 {
        (steps * self.samples_per_step * gate).round().max(1.0) as u64
    }
}

/// The delay of the odd steps: (2 × swing − 1) steps: 50 % → 0, 66.7 % → 1/3, 75 % → 1/2.
fn swing_delay(params: &DrumanyParams) -> f64 {
    (2.0 * params.swing.value() as f64 / 100.0 - 1.0).clamp(0.0, 0.5)
}

/// The loop starting over: the previous block reached the loop end (`expected`) and this one, at
/// `pos`, starts (a little after, see [`LOOP_RESTART_SLACK`]) the loop start. It starts right on it.
fn loop_restart(pos: f64, expected: f64, (start, end): (f64, f64), samples_per_beat: f64) -> f64 {
    let samples = |a: f64, b: f64| (a - b).abs() * samples_per_beat;
    if samples(expected, end) <= 1.0
        && samples(pos, expected) > 1.0
        && pos > start - 1.0 / samples_per_beat
        && pos < start + LOOP_RESTART_SLACK
    {
        start
    } else {
        pos
    }
}

/// The pattern that will play from host bar `bar` after a start or jump, as [`select_pattern`]
/// will pick it (without taking the queued one): Auto-Advance's, a queued one if the start is on
/// the bar start, otherwise the one playing. Only for choosing the Rate up front.
fn upcoming_pattern(pattern: &Pattern, bar: i64, at_bar_start: bool) -> usize {
    if pattern.auto_advance() {
        if let Some((p, _)) = pattern.chain_at(bar) {
            return p;
        }
    }
    match pattern.queued() {
        Some(q) if at_bar_start => q,
        _ => pattern.playing(),
    }
}

/// Which pattern plays from global step `step`, and the step it started on (its anchor), given
/// the pattern (`current`, `anchor`) that played before. `fresh`: the first step after a start
/// or a jump.
///
/// Changes happen only at a (host) bar start, found with `bars`, or on a fresh start
/// when the answer doesn't depend on what came before:
/// - Auto-Advance with a chain: the chain's pattern for this bar, from the bar it started in.
///   Worked out from the bar number alone, so a jump lands where continuous play would be.
/// - Otherwise a queued pattern takes over at the bar start, from its step 0.
/// - A pattern set while the transport was stopped (or loaded) starts at its first bar start.
fn select_pattern(
    pattern: &Pattern,
    step: i64,
    fresh: bool,
    current: usize,
    anchor: i64,
    bars: &Bars,
) -> (usize, i64) {
    let bar = bars.bar_of(step);
    let bar_start = bars.bar_start(bar);
    let at_bar_start = step == bar_start;
    if !at_bar_start && !fresh {
        return (current, anchor);
    }
    if pattern.auto_advance() {
        if let Some((p, start_bar)) = pattern.chain_at(bar) {
            pattern.queue(None);
            pattern.set_playing(p);
            return (p, bars.bar_start(start_bar));
        }
    }
    if at_bar_start {
        if let Some(q) = pattern.take_queued() {
            pattern.set_playing(q);
            return (q, bar_start);
        }
    }
    let playing = pattern.playing();
    if playing != current {
        return (playing, bar_start);
    }
    (current, anchor)
}

impl Drumany {
    fn send_note_off(&mut self, out: &mut Out, row: usize, timing: u32) {
        if let Some(sounding) = self.sounding[row].take() {
            out(NoteEvent::NoteOff {
                timing: timing + self.out_offset,
                voice_id: sounding.voice_id,
                channel: sounding.channel,
                note: sounding.note,
                velocity: 0.0,
            });
        }
    }

    /// Send every NoteOff due at or before `limit` samples into the block, in time order.
    fn flush_note_offs(&mut self, out: &mut Out, limit: u64) {
        loop {
            let next = (0..NUM_ROWS)
                .filter_map(|row| self.sounding[row].map(|s| (row, s.off_in)))
                .filter(|&(_, off)| off <= limit)
                .min_by_key(|&(_, off)| off);
            match next {
                Some((row, off)) => self.send_note_off(out, row, off as u32),
                None => break,
            }
        }
    }

    /// Stop/jump/silence: end every sounding note at `timing` and drop everything scheduled.
    fn all_notes_off(&mut self, out: &mut Out, timing: u32) {
        for row in 0..NUM_ROWS {
            self.send_note_off(out, row, timing);
        }
        self.scheduled = [[None; QUEUE_LEN]; NUM_ROWS];
    }

    /// `pan` (−100–100) goes with the note as a CLAP note expression, right after its NoteOn. Such a
    /// note has an id of its own, so the pan can't reach another one still ringing on the same
    /// key. A note in the middle is sent without either, as before there was pan: every new note
    /// starts in the middle.
    #[allow(clippy::too_many_arguments)]
    fn send_note_on(
        &mut self,
        out: &mut Out,
        row: usize,
        note: u8,
        velocity: f32,
        pan: i8,
        offset: u64,
        length: u64,
    ) {
        let channel = self.params.pattern.channel(row);
        let voice_id = (pan != 0).then(|| {
            self.panned = self.panned.wrapping_add(1);
            PANNED_IDS | (self.panned % PANNED_IDS as u32) as i32
        });
        out(NoteEvent::NoteOn {
            timing: offset as u32 + self.out_offset,
            voice_id,
            channel,
            note,
            velocity,
        });
        if voice_id.is_some() {
            out(NoteEvent::PolyPan {
                timing: offset as u32 + self.out_offset,
                voice_id,
                channel,
                note,
                pan: pan as f32 / pattern::MAX_PAN as f32,
            });
        }
        self.sounding[row] = Some(SoundingNote {
            note,
            channel,
            voice_id,
            off_in: offset + length,
            on_at: offset as i64,
            velocity,
            pan,
        });
    }

    /// The first hit waiting on a row is played: on to its next one (a ratchet), if any.
    fn hit_done(&mut self, row: usize) {
        let queue = &mut self.scheduled[row];
        if let Some(hit) = &mut queue[0] {
            hit.next_hit += 1;
            hit.next_pos += hit.interval;
            if hit.next_hit >= hit.plan.hits {
                queue[0] = None;
                queue.rotate_left(1);
            }
        }
    }

    /// Note mode: from `offset` on the notes are in the key that counts now. The old key's end.
    fn change_key(&mut self, out: &mut Out, offset: u64) {
        if self.transpose != self.transpose_to {
            self.transpose = self.transpose_to;
            for row in 0..NUM_ROWS {
                self.send_note_off(out, row, offset as u32);
            }
        }
    }

    /// Queue a step's hits on a row. If the queue is full the oldest is dropped.
    fn schedule(&mut self, row: usize, scheduled: ScheduledStep) {
        let queue = &mut self.scheduled[row];
        if queue[QUEUE_LEN - 1].is_some() {
            queue.rotate_left(1);
            queue[QUEUE_LEN - 1] = None;
        }
        let free = queue.iter().position(Option::is_none).unwrap();
        queue[free] = Some(scheduled);
    }

    /// The scheduled hit that comes first, as (row, queue slot, position in steps).
    fn next_hit(&self) -> Option<(usize, usize, f64)> {
        (0..NUM_ROWS)
            .flat_map(|row| (0..QUEUE_LEN).map(move |slot| (row, slot)))
            .filter_map(|(row, slot)| self.scheduled[row][slot].map(|s| (row, slot, s.next_pos)))
            .min_by(|a, b| a.2.total_cmp(&b.2))
    }

    /// From host bar `bar` on, `steps_per_bar` steps per bar. Hits and a planned MIDI change
    /// still to come move with the song: the same moment, the new step length.
    fn change_rate(&mut self, bar: i64, steps_per_bar: i64) {
        let old = self.bars;
        let new = old.changed_at(bar, steps_per_bar);
        for scheduled in self.scheduled.iter_mut().flatten().flatten() {
            if scheduled.next_pos >= new.step as f64 {
                scheduled.next_pos = old.remap(&new, scheduled.next_pos);
                scheduled.interval *= new.rate() / old.rate();
            }
        }
        self.midi.remap_pending(|pos| old.remap(&new, pos));
        self.bars = new;
    }

    /// The Rate parameter: an index into [`rate`]'s values.
    fn rate_setting(&self) -> i32 {
        self.params.rate.value()
    }

    /// Forget the playhead so the next running block is treated as a fresh start.
    fn reset_position(&mut self) {
        self.last_step = None;
        self.expected_next_beat = None;
        self.reset_pending = false;
        self.playhead.store(PLAYHEAD_STOPPED, Ordering::Relaxed);
    }

    /// Decide what each row plays on pattern `p`'s step `counter` (steps since it started;
    /// global step `step`, for the randomness) triggered at `pos`, and schedule it. `gap` is the
    /// time to the next trigger. The accent lane is at `counter` mod the pattern's length, each
    /// row at `counter` mod its own (both capped by `cap`), so rows of different lengths drift
    /// apart and meet again, from the same start.
    #[allow(clippy::too_many_arguments)]
    fn plan_step(
        &mut self,
        pattern: &Pattern,
        groove: &Groove,
        p: usize,
        step: i64,
        counter: i64,
        cap: usize,
        pos: f64,
        gap: f64,
        ms_to_steps: f64,
    ) {
        let slot = pattern.slot(p);
        let index = counter.rem_euclid(slot.played_length(cap) as i64) as usize;
        for row in 0..NUM_ROWS {
            // Muted/non-soloed rows don't trigger; a note they already started ends normally.
            if !pattern.is_audible(row) {
                continue;
            }
            let row_index = counter.rem_euclid(slot.played_row_length(row, cap) as i64) as usize;
            if let Some(plan) = groove.plan(pattern, p, row, step, index, row_index) {
                self.schedule(
                    row,
                    ScheduledStep {
                        plan,
                        step,
                        next_pos: pos + plan.delay_ms * ms_to_steps,
                        // A step with N hits splits the time to the next trigger in N parts.
                        interval: gap / plan.hits as f64,
                        next_hit: 0,
                    },
                );
            }
        }
    }

    /// MIDI control: the pattern goes quiet at `offset`. Sounding notes get their NoteOff.
    fn silence(&mut self, out: &mut Out, pattern: &Pattern, offset: u64) {
        self.all_notes_off(out, offset as u32);
        pattern.set_silent(true);
    }

    /// MIDI control: pattern `p` plays from now.
    fn start_pattern(&mut self, pattern: &Pattern, p: usize) {
        self.current = p;
        self.before_reset = None;
        pattern.set_playing(p);
        pattern.set_silent(false);
    }

    /// The transport to play by: the host's, or in Free Drumany's own clock while the host is
    /// stopped. The clock starts at the first bar when Run goes on and runs in the host's tempo.
    /// The host starting takes over and leaves it stopped, so the host's stop is silence until
    /// Run goes on again.
    fn own_transport(&mut self, host: BlockTransport, num_samples: u64) -> BlockTransport {
        #[cfg(not(test))]
        let on = self.params.run.value();
        #[cfg(test)]
        let on = self.test_run;
        let params = self.params.clone();
        let pattern = &params.pattern;
        let start = (on && !self.run_was_on) | pattern.take_run();
        let stop = !on && self.run_was_on;
        self.run_was_on = on;
        if let Some(tempo) = host.tempo.filter(|&tempo| tempo > 0.0) {
            self.last_tempo = tempo;
            pattern.set_tempo(tempo as f32);
        }

        let mode = pattern.play_mode();
        if mode != self.mode_was {
            self.mode_was = mode;
            self.free_beat = None;
            self.triggers.clear();
            self.transpose = 0;
            self.transpose_to = 0;
            self.pending = false;
            self.ending = false;
            self.sync_origin = 0.0;
        }
        if mode == PlayMode::Note {
            // The notes say (see `run_triggered`), not the host.
            return host;
        }
        if host.playing || mode != PlayMode::Free || stop {
            self.free_beat = None;
        } else if start && self.free_beat.is_none() {
            self.start_clock();
        }
        pattern.set_running(match self.free_beat {
            _ if host.playing => Running::Host,
            Some(_) => Running::Own,
            None => Running::Stopped,
        });
        self.clock(num_samples).unwrap_or(host)
    }

    /// Drumany's own clock for the next `num_samples`, if it runs. Moves it on past them.
    fn clock(&mut self, num_samples: u64) -> Option<BlockTransport> {
        let beat = self.free_beat?;
        let tempo = self.last_tempo;
        self.free_beat = Some(beat + num_samples as f64 * tempo / (self.sample_rate as f64 * 60.0));
        Some(BlockTransport {
            playing: true,
            pos_beats: Some(beat),
            tempo: Some(tempo),
            loop_range: None,
        })
    }

    /// Drumany's own clock at the first bar, with the pattern on its step 1 there.
    fn start_clock(&mut self) {
        self.free_beat = Some(0.0);
        self.expected_next_beat = None;
        self.bars = Bars::new(self.bars.steps_per_bar);
        self.anchor = 0;
        self.before_reset = None;
        self.pending = false;
        self.ending = false;
        self.first_due = false;
        self.sync_origin = 0.0;
        self.sync_grid = 0.0;
    }

    /// Sync: the host's position in beats at the start of the block, if it plays. The loop starting
    /// over counts from right on its start, as in [`loop_restart`].
    fn host_position(&mut self, host: BlockTransport, num_samples: u64) -> Option<f64> {
        let (true, Some(mut pos)) = (host.playing, host.pos_beats) else {
            self.host_next = None;
            return None;
        };
        let samples_per_beat = self.sample_rate as f64 * 60.0 / self.last_tempo;
        if let (Some(expected), Some(range)) = (self.host_next, host.loop_range) {
            pos = loop_restart(pos, expected, range, samples_per_beat);
        }
        self.host_next = Some(pos + num_samples as f64 / samples_per_beat);
        Some(pos)
    }

    /// Sync: keeps the own clock on the host's grid, `pos` beats into the song. Played straight
    /// on, and round a loop, that changes nothing; after a jump off the grid it moves to the
    /// nearest place on it. Steps go on from the last one either way.
    fn follow_host(&mut self, pos: f64) {
        let Some(beat) = self.free_beat else { return };
        if self.sync_grid == 0.0 {
            self.sync_grid = BEATS_PER_BAR / self.bars.steps_per_bar as f64;
        }
        self.sync_origin = ((pos - beat) / self.sync_grid).round() * self.sync_grid;
        let beat = pos - self.sync_origin;
        self.free_beat = Some(beat);
        if self.expected_next_beat.is_some() {
            self.expected_next_beat = Some(beat);
        }
    }

    /// Sync: the host's grid step a key pressed at `pos` beats starts on, `late` samples after it
    /// at the most: (samples to wait, the host's beat of that step). Never a step the pattern has
    /// just played, so letting go and pressing right after one doesn't play it twice.
    fn next_start(&self, pos: f64, late: f64, grid: f64, delay: f64) -> (u64, f64) {
        let samples_per_beat = self.sample_rate as f64 * 60.0 / self.last_tempo;
        let per_bar = (BEATS_PER_BAR / grid).round() as i64;
        let mut step = (pos / grid).floor() as i64 - 1;
        loop {
            let odd = step.rem_euclid(per_bar) % 2 == 1;
            let at = (step as f64 + if odd { delay } else { 0.0 }) * grid;
            let passed = (pos - at) * samples_per_beat;
            let played = passed > -1.0 && (self.since_step as f64) <= passed + 2.0;
            if passed <= late.max(1.0) && !played {
                return ((-passed).round().max(0.0) as u64, step as f64 * grid);
            }
            step += 1;
        }
    }

    /// Note: no key counts any more. With Sync the step that plays rings out first (and a key let
    /// go while it waits still gets its one step).
    fn stop_triggered(&mut self, sync: bool) {
        if sync {
            self.ending = self.free_beat.is_some();
        } else {
            self.free_beat = None;
            self.pending = false;
            self.ending = false;
        }
    }

    /// The Reset parameter went from off to on, or the window's button was clicked, since the
    /// previous block.
    fn reset_asked(&mut self) -> bool {
        #[cfg(not(test))]
        let on = self.params.reset.value();
        #[cfg(test)]
        let on = self.test_reset;
        let pressed = on && !self.reset_was_on;
        self.reset_was_on = on;
        self.params.pattern.take_reset() | pressed
    }

    /// Reset to step 1: every row is at its first step at global step `step`. The bars, and so
    /// the swing, stay where the host has them.
    fn reset_step(&mut self, step: i64) {
        self.reset_pending = false;
        if self.anchor != step {
            self.before_reset.get_or_insert(self.anchor);
            self.anchor = step;
        }
    }

    /// One block: incoming events in `input` (sorted by timing), the generated and passed-on
    /// events to `out` in time order. Everything the host gives is in `transport`, so tests can
    /// drive it without a host.
    fn run_block(
        &mut self,
        transport: BlockTransport,
        num_samples: u64,
        input: &[NoteEvent<()>],
        out: &mut Out,
    ) {
        let reset = self.reset_asked();
        let mut transport = self.own_transport(transport, num_samples);
        if self.switched_off() {
            self.run_bypassed(input, out);
            if self.mode_was == PlayMode::Note {
                // Notes held now may be let go unseen.
                self.triggers.clear();
                self.stop_triggered(false);
                self.params.pattern.set_running(Running::Stopped);
            } else if self.free_beat.is_some() {
                // Still running: it starts afresh when switched on again.
                self.start_clock();
            }
            return;
        }
        self.bypassed = false;
        self.run_previews(num_samples, out);
        if self.mode_was == PlayMode::Note {
            self.run_triggered(transport, num_samples, input, reset, out);
            return;
        }
        // When the block crosses the loop end, run it in parts: up to the loop end, then from
        // the loop start, so what comes after the restart is at its real position.
        let mut done = 0;
        let mut first = 0;
        loop {
            let rest = num_samples - done;
            let split = match (transport.playing, transport.pos_beats, transport.tempo) {
                (true, Some(pos), Some(tempo)) if tempo > 0.0 => {
                    transport.loop_range.and_then(|(start, end)| {
                        let to_end = ((end - pos) * self.sample_rate as f64 * 60.0 / tempo).round();
                        (end > start && to_end >= 1.0 && to_end < rest as f64)
                            .then_some(to_end as u64)
                    })
                }
                _ => None,
            };
            let len = split.unwrap_or(rest);
            let end = (done + len) as u32;
            let count = match split {
                Some(_) => input[first..]
                    .iter()
                    .take_while(|e| e.timing() < end)
                    .count(),
                None => input.len() - first,
            };
            self.run_part(
                transport,
                done as u32,
                len,
                &input[first..first + count],
                reset && done == 0,
                out,
            );
            first += count;
            done += len;
            match (split, transport.loop_range) {
                (Some(_), Some((loop_start, _))) => transport.pos_beats = Some(loop_start),
                _ => break,
            }
        }
    }

    /// A block in Note mode: the clock starts at step 1 on the very sample a trigger note is
    /// pressed, and stops when the last one is let go. The last one pressed counts (but see
    /// [`CHORD_SECONDS`]): in synth mode it transposes the pattern, the scale's root playing it as
    /// written. A change of key never starts the pattern over: it plays on where it is, in the new
    /// key from the next step. With Hold on, letting go changes nothing: the key that counts does
    /// so until another is pressed, or Hold is off. The notes for patterns A–H (MIDI control on or
    /// off) and the reset note are never triggers.
    ///
    /// With Sync on (synth mode), while the host plays, the first key waits for the host's next
    /// grid step instead, and the steps stay on that grid. The last key let go lets the step that
    /// plays ring out.
    fn run_triggered(
        &mut self,
        host: BlockTransport,
        num_samples: u64,
        input: &[NoteEvent<()>],
        reset: bool,
        out: &mut Out,
    ) {
        let params = self.params.clone();
        let pattern = &params.pattern;
        let base_note = pattern.midi_base_note();
        let reset_note = pattern.reset_note();
        let is_trigger =
            |note: u8| control_index(note, base_note).is_none() && Some(note) != reset_note;
        let slack = (self.sample_rate as f64 * KEY_SLACK_SECONDS).ceil() as u64;
        let chord = (self.sample_rate as f64 * CHORD_SECONDS) as u64;
        let sync = pattern.is_synth() && pattern.note_sync();
        let host = self.host_position(host, num_samples).filter(|_| sync);
        match host {
            Some(pos) => self.follow_host(pos),
            None if !sync => self.sync_origin = 0.0,
            None => {}
        }
        let beats_per_sample = self.last_tempo / (self.sample_rate as f64 * 60.0);
        #[cfg(not(test))]
        let hold = params.hold.value();
        #[cfg(test)]
        let hold = self.test_hold;
        if !hold {
            self.triggers.drop_kept();
            if self.triggers.current().is_none() {
                self.stop_triggered(sync);
            }
        }

        // The other events apart, so each part of the block gets its own. A note held since it was
        // a trigger is one until it is let go, whatever the settings say now; a note that was let
        // in before is let out again.
        let mut others = std::mem::take(&mut self.untriggered);
        others.clear();
        let mut first = 0;
        let mut events = input.iter().peekable();
        let mut from = 0;
        // The last key let go just as a new one is pressed, as a latch does: the pattern plays on.
        let mut replaced: Option<u8> = None;
        while from < num_samples {
            // Everything up to the next press or release, which starts the next part.
            let mut to = num_samples;
            let mut started = false;
            let mut pressed_here = false;
            // The last key change, in samples from the start of the part.
            let mut change = None;
            while let Some(event) = events.peek() {
                let (note, pressed) = match **event {
                    NoteEvent::NoteOn { note, velocity, .. } => (Some(note), velocity > 0.0),
                    NoteEvent::NoteOff { note, .. } | NoteEvent::PolyPressure { note, .. } => {
                        (Some(note), false)
                    }
                    _ => (None, false),
                };
                let trigger = note.filter(|&note| {
                    if pressed {
                        is_trigger(note)
                    } else {
                        self.triggers.holds(note)
                    }
                });
                let Some(note) = trigger else {
                    others.push(**event);
                    events.next();
                    continue;
                };
                if matches!(event, NoteEvent::PolyPressure { .. }) {
                    events.next();
                    continue;
                }
                let at = (event.timing() as u64).min(num_samples - 1);
                let running = self.triggers.current().is_some();
                let last = !pressed && !hold && {
                    let mut others_held = self.triggers.clone();
                    others_held.release(note);
                    others_held.current().is_none()
                };
                let replacing = last
                    && events.clone().skip(1).any(|next| {
                        let next_at = (next.timing() as u64).min(num_samples - 1);
                        (at..=at + slack).contains(&next_at)
                            && matches!(*next, NoteEvent::NoteOn { note, velocity, .. }
                                if velocity > 0.0 && is_trigger(note))
                    });
                // A start and a stop are on their own sample, a change of key counts for a step
                // just before it too.
                let counts_from = if running && (!last || replacing) {
                    at.saturating_sub(slack)
                } else {
                    at
                };
                if counts_from > from {
                    to = counts_from;
                    break;
                }
                events.next();
                if pressed {
                    let old = replaced.take();
                    if !running {
                        self.triggers.press(note);
                        self.pending = true;
                        pressed_here = true;
                        // (While it waits the last key pressed counts, nothing has played yet.)
                        self.trigger_age = if host.is_some() { chord } else { 0 };
                    } else if old.is_none()
                        && self.triggers.any_held()
                        && (1..chord).contains(&(self.trigger_age + at - from))
                    {
                        self.triggers.press_under(note);
                    } else {
                        self.triggers.press(note);
                    }
                    if let Some(old) = old.filter(|&old| old != note) {
                        self.triggers.release(old);
                    }
                } else if replacing {
                    replaced = Some(note);
                } else if hold {
                    self.triggers.release_and_keep(note);
                } else {
                    self.triggers.release(note);
                }
                if self.triggers.current().is_none() {
                    self.stop_triggered(sync);
                }
                change = Some(at as i64 - from as i64);
            }
            if let Some(note) = self.triggers.current() {
                self.transpose_to = if pattern.is_synth() {
                    note as i32 - pattern.synth_root() as i32
                } else {
                    0
                };
            }
            if self.pending {
                // At once, or on the host's grid.
                let start = host.map(|pos| {
                    let p = if pattern.midi_control() {
                        self.current
                    } else {
                        upcoming_pattern(pattern, 0, true)
                    };
                    let rate = pattern.slot(p).effective_rate(self.rate_setting());
                    let grid = BEATS_PER_BAR / rate::steps_per_bar(rate) as f64;
                    let late = if pressed_here {
                        (SYNC_LATE_SECONDS * self.sample_rate as f64)
                            .min(0.25 * grid / beats_per_sample)
                    } else {
                        0.0
                    };
                    let pos = pos + from as f64 * beats_per_sample;
                    let (wait, origin) = self.next_start(pos, late, grid, swing_delay(&params));
                    (wait, pos - origin, origin, grid)
                });
                match start {
                    Some((wait, ..)) if wait > 0 => to = to.min(from + wait),
                    _ => {
                        self.start_clock();
                        if let Some((_, beat, origin, grid)) = start {
                            self.free_beat = Some(beat);
                            self.sync_origin = origin;
                            self.sync_grid = grid;
                            self.first_due = true;
                        }
                        // Let go while it waited: one step.
                        self.ending = self.triggers.current().is_none();
                        self.trigger_age = 0;
                        started = true;
                    }
                }
            }
            self.out_offset = from as u32;
            if started {
                self.change_key(out, 0);
            } else if let Some(change) = change
                .filter(|_| self.transpose != self.transpose_to && !self.pending && !self.ending)
            {
                // The step the key was meant for went out at the very end of the block before:
                // its notes again, in the new key.
                let late = self.sounding.map(|sounding| {
                    sounding.filter(|s| s.on_at < 0 && change - s.on_at <= slack as i64)
                });
                if late.iter().any(Option::is_some) {
                    let moved = self.transpose_to - self.transpose;
                    self.change_key(out, 0);
                    for (row, sounding) in late.iter().enumerate() {
                        let Some(s) = sounding else { continue };
                        let note = s.note as i32 + moved;
                        if (0..=127).contains(&note) {
                            self.send_note_on(out, row, note as u8, s.velocity, s.pan, 0, s.off_in);
                        }
                    }
                }
            }

            let len = to - from;
            self.trigger_age = self.trigger_age.saturating_add(len);
            let transport = self.clock(len).unwrap_or(BlockTransport {
                playing: false,
                pos_beats: None,
                tempo: None,
                loop_range: None,
            });
            // (A part can end a little before the key that ends it.)
            let count = others[first..]
                .iter()
                .take_while(|event| to == num_samples || (event.timing() as u64) < to)
                .count();
            self.run_part(
                transport,
                from as u32,
                len,
                &others[first..first + count],
                reset && from == 0,
                out,
            );
            if std::mem::take(&mut self.ended) {
                self.free_beat = None;
                self.ending = false;
            }
            self.since_step = self.since_step.saturating_add(len as i64);
            first += count;
            from = to;
        }
        self.untriggered = others;
        pattern.set_running(match self.free_beat {
            Some(_) => Running::Own,
            None => Running::Stopped,
        });
    }

    /// Bypass, Drumany's on/off switch, is off.
    fn switched_off(&self) -> bool {
        #[cfg(test)]
        if self.test_bypass {
            return true;
        }
        self.params.bypass.value()
    }

    /// A block switched off: no notes of Drumany's own, and every incoming event passed on as it
    /// came, whatever Pass through says and MIDI control's notes too, so a clip on the track
    /// plays alone (a pattern dragged out to it no longer doubles). On switching off, everything
    /// sounding (▶ too) ends at the block start and the position, scheduled hits and held control
    /// notes are forgotten, so switching on again starts afresh. ▶ clicks while off are dropped.
    fn run_bypassed(&mut self, input: &[NoteEvent<()>], out: &mut Out) {
        if !self.bypassed {
            self.out_offset = 0;
            self.all_notes_off(out, 0);
            for preview in &mut self.previews {
                if let Some(sounding) = preview.take() {
                    out(NoteEvent::NoteOff {
                        timing: 0,
                        voice_id: None,
                        channel: sounding.channel,
                        note: sounding.note,
                        velocity: 0.0,
                    });
                }
            }
            self.reset();
            self.midi = MidiControl::new(Some(self.current));
            self.params.pattern.set_silent(false);
            self.bypassed = true;
        }
        self.params.pattern.take_previews();
        for event in input {
            out(*event);
        }
    }

    /// The rows' ▶ buttons, at the start of the block (so before everything else it sends): a
    /// row asked for gets its note on its channel at Velocity Normal, muted or not, playing or
    /// not, and the NoteOff at the first block start [`PREVIEW_SECONDS`] later. Asked again while
    /// it sounds, the note starts over. The pattern's own notes are left alone.
    fn run_previews(&mut self, num_samples: u64, out: &mut Out) {
        let pattern = &self.params.pattern;
        let requested = pattern.take_previews();
        let velocity = self.params.velocity_normal.value() as f32 / 127.0;
        let length = (PREVIEW_SECONDS * self.sample_rate) as u64;
        for (row, preview) in self.previews.iter_mut().enumerate() {
            let asked = requested & (1 << row) != 0;
            if let Some(sounding) = *preview {
                if asked || sounding.off_in == 0 {
                    out(NoteEvent::NoteOff {
                        timing: 0,
                        voice_id: None,
                        channel: sounding.channel,
                        note: sounding.note,
                        velocity: 0.0,
                    });
                    *preview = None;
                }
            }
            if asked {
                let (note, channel) = (pattern.note(row), pattern.channel(row));
                out(NoteEvent::NoteOn {
                    timing: 0,
                    voice_id: None,
                    channel,
                    note,
                    velocity,
                });
                *preview = Some(SoundingNote {
                    note,
                    channel,
                    voice_id: None,
                    off_in: length,
                    on_at: 0,
                    velocity,
                    pan: 0,
                });
            }
            if let Some(sounding) = preview {
                sounding.off_in = sounding.off_in.saturating_sub(num_samples);
            }
        }
    }

    /// Samples `offset..offset + num_samples` of the host's block, with no loop restart inside.
    /// `input` has the incoming events of that part, timed from the host block's start.
    fn run_part(
        &mut self,
        transport: BlockTransport,
        offset: u32,
        num_samples: u64,
        input: &[NoteEvent<()>],
        reset: bool,
        out: &mut Out,
    ) {
        self.out_offset = offset;
        let timing = |event: &NoteEvent<()>| event.timing().saturating_sub(offset) as u64;
        let params = self.params.clone();
        let pattern = &params.pattern;

        // MIDI control settings, read once per block.
        let midi_on = pattern.midi_control();
        let latch = pattern.midi_latch();
        let quantize = pattern.midi_quantize();
        let base_note = pattern.midi_base_note();
        let thru = pattern.midi_thru();
        if midi_on != self.midi_was_on {
            // Taking over (or handing back): start from what plays now.
            self.midi = MidiControl::new(Some(self.current));
            pattern.set_silent(false);
            self.midi_was_on = midi_on;
        }
        // The reset note, pressed (true) or anything else about it. Never one of the eight
        // control notes (see `Pattern::reset_note`), and never passed on.
        let reset_note = pattern.reset_note();
        let reset_event = |event: &NoteEvent<()>| -> Option<bool> {
            match *event {
                NoteEvent::NoteOn { note, velocity, .. } if Some(note) == reset_note => {
                    Some(velocity > 0.0)
                }
                NoteEvent::NoteOff { note, .. } | NoteEvent::PolyPressure { note, .. }
                    if Some(note) == reset_note =>
                {
                    Some(false)
                }
                _ => None,
            }
        };
        // Not a control note or the reset note: passed on.
        let passes = |event: &NoteEvent<()>| thru && reset_event(event).is_none();
        // A control note event: (pattern, pressed). Anything else is passed on (or dropped).
        let control = |event: &NoteEvent<()>| -> Option<(usize, bool)> {
            if !midi_on {
                return None;
            }
            match *event {
                NoteEvent::NoteOn { note, velocity, .. } => {
                    control_index(note, base_note).map(|p| (p, velocity > 0.0))
                }
                NoteEvent::NoteOff { note, .. } | NoteEvent::PolyPressure { note, .. } => {
                    control_index(note, base_note).map(|p| (p, false))
                }
                _ => None,
            }
        };
        let apply_control =
            |midi: &mut MidiControl, (p, pressed): (usize, bool), event| match (pressed, event) {
                (true, _) => midi.note_on(p),
                (false, NoteEvent::NoteOff { .. }) => midi.note_off(p),
                _ => {}
            };

        let (mut block_start_beat, tempo) =
            match (transport.playing, transport.pos_beats, transport.tempo) {
                (true, Some(pos), Some(tempo)) if tempo > 0.0 => (pos, tempo),
                _ => {
                    // Stopped (or no usable position): silence anything still sounding. Held
                    // control notes are forgotten at the stop.
                    if self.was_running {
                        // (Not when a trigger note is let go: the pattern's is still held.)
                        if self.mode_was != PlayMode::Note {
                            self.midi.stop();
                        }
                        self.was_running = false;
                    }
                    self.all_notes_off(out, 0);
                    self.reset_position();
                    for event in input {
                        match control(event) {
                            Some(c) => apply_control(&mut self.midi, c, *event),
                            None if passes(event) => out(*event),
                            None => {}
                        }
                    }
                    if midi_on {
                        // Nothing plays, so nothing to wait for: settle now. The pattern then
                        // starts with the first bar when the transport runs.
                        let was = (self.current, pattern.is_silent());
                        match self.midi.settle(latch) {
                            Some(p) => self.start_pattern(pattern, p),
                            None => pattern.set_silent(true),
                        }
                        if (self.current, pattern.is_silent()) != was {
                            self.midi_restart = true;
                        }
                    }
                    return;
                }
            };
        self.was_running = true;

        let samples_per_beat = self.sample_rate as f64 * 60.0 / tempo;
        if let (Some(expected), Some(range)) = (self.expected_next_beat, transport.loop_range) {
            block_start_beat = loop_restart(block_start_beat, expected, range, samples_per_beat);
        }
        // Jump detection: if this block doesn't start where the previous one ended (loop,
        // relocate), end the sounding notes and start counting steps afresh.
        let jumped = match self.expected_next_beat {
            Some(expected) => (block_start_beat - expected).abs() * samples_per_beat > 1.0,
            None => true,
        };

        let sixteenths = block_start_beat * SIXTEENTHS_PER_BEAT;
        let block_end_beat = block_start_beat + num_samples as f64 / samples_per_beat;
        let sample_rate = self.sample_rate as f64;
        let grid_at =
            |bars: &Bars| Grid::new(bars, sixteenths, samples_per_beat, num_samples, sample_rate);
        // Provisional for a jump: only the notes right at the new position are read with it.
        let mut grid = grid_at(&self.bars);

        let mut next_input = 0;
        if jumped {
            // First the jump: everything stops, the steps are counted afresh.
            self.all_notes_off(out, 0);
            self.last_step = None;
            // The host's position says what plays from here: a reset before it is over.
            self.reset_pending = false;
            if let Some(anchor) = self.before_reset.take() {
                self.anchor = anchor;
            }
            if midi_on {
                // Then the notes at the new position (a clip's note on the loop start, the note
                // under the playhead after a click): they count right there, whatever the
                // quantizing.
                while let Some(event) = input
                    .get(next_input)
                    .filter(|e| grid.pos_of(timing(e)) <= grid.start + grid.late)
                {
                    next_input += 1;
                    self.reset_pending |= reset_event(event) == Some(true);
                    match control(event) {
                        Some(c) => apply_control(&mut self.midi, c, *event),
                        None if passes(event) => out(*event),
                        None => {}
                    }
                }
                // What the held (Latch: last) note says plays from here, in step with the bar,
                // as after a start. Nothing that was waiting waits any longer.
                match self.midi.settle(latch) {
                    Some(p) => self.start_pattern(pattern, p),
                    None => pattern.set_silent(true),
                }
                self.midi_restart = true;
            }
        }

        // Rate: the playing pattern's own, or the Rate parameter (automated or modulated alike).
        let parameter_rate = self.rate_setting();
        let steps_per_bar_of =
            |p: usize| rate::steps_per_bar(pattern.slot(p).effective_rate(parameter_rate));
        let bar_len = STEPS_PER_BAR as f64;
        let nearest_bar = (sixteenths / bar_len).round();
        // Sixteenths since the nearest bar start (negative: just before it).
        let since_bar = sixteenths - nearest_bar * bar_len;
        let one_sample = SIXTEENTHS_PER_BEAT / samples_per_beat;
        if jumped {
            // After a start or jump, steps count as if the Rate of the pattern playing here had
            // been the same since the song start, so every position is the same however it was
            // reached.
            let bar = ((sixteenths + one_sample) / bar_len).floor() as i64;
            let p = if midi_on {
                self.current
            } else {
                upcoming_pattern(pattern, bar, since_bar.abs() <= one_sample)
            };
            let new = Bars::new(steps_per_bar_of(p));
            if new != self.bars {
                // The pattern keeps its place in its bar.
                self.anchor = self.bars.convert(&new, self.anchor);
                self.bars = new;
            }
        } else {
            // While playing on, a new Rate takes over at a bar start: the step loop changes it
            // there. A value that comes on the bar start or a little after (within a 1/32 note:
            // automation or a modulator that lands late) still counts from that bar start.
            let wanted = steps_per_bar_of(self.current);
            if wanted != self.bars.steps_per_bar
                && since_bar >= -one_sample
                && since_bar <= RATE_LATE_SIXTEENTHS
            {
                self.change_rate(nearest_bar as i64, wanted);
            }
        }
        grid = grid_at(&self.bars);

        if midi_on {
            // Settings may have changed (Gate ↔ Latch, MIDI control just switched on).
            self.midi
                .reconcile(latch, quantize, grid.start, grid.late, &self.bars);
        }

        let cap = params.length.value();
        let groove = Groove {
            seed: params.seed.value() as u32,
            humanize: params.humanize.value() as f64 / 100.0,
            drift: params.drift.value() as f64 / 100.0,
            chaos: params.chaos.value() as f64 / 100.0,
            velocity_normal: params.velocity_normal.value() as f64,
            velocity_accent: params.velocity_accent.value() as f64,
            gate: params.gate.value() as f64,
        };
        let delay = swing_delay(&params);

        // Playhead: the latest step whose (swung) trigger lies at or before the block start.
        let mut current_step = (grid.start + STEP_EPSILON).floor() as i64;
        if trigger_pos(current_step, delay, self.sync_origin, &self.bars)
            > grid.start + STEP_EPSILON
        {
            current_step -= 1;
        }
        self.playhead
            .store(current_step - self.anchor, Ordering::Relaxed);

        // First step to consider. While running continuously that's the one after the last
        // trigger (never twice, never skipped, even if the swing amount just changed). After a
        // start or jump it's the first step whose trigger is at or after the block start.
        let mut step = match self.last_step {
            Some(last) => last + 1,
            None if std::mem::take(&mut self.first_due) => 0,
            None => {
                let mut step = (grid.start - STEP_EPSILON).ceil() as i64 - 1;
                while trigger_pos(step, delay, self.sync_origin, &self.bars)
                    < grid.start - STEP_EPSILON
                {
                    step += 1;
                }
                step
            }
        };

        // A reset asked for at `pos` waits for the next step. A step up to a sample before `pos`
        // was meant to be the first (the host and Drumany can round a position to different
        // samples): it starts over right here.
        let ask_reset = |this: &mut Self, grid: &Grid, pos: f64, step: i64| {
            let last = step - 1;
            let just_played = this.last_step == Some(last)
                && pos - trigger_pos(last, delay, this.sync_origin, &this.bars) <= grid.late;
            if !just_played {
                this.reset_pending = true;
            } else if this.anchor != last {
                this.reset_step(last);
                this.scheduled = [[None; QUEUE_LEN]; NUM_ROWS];
                if !(midi_on && this.midi.active().is_none()) {
                    this.plan_step(
                        pattern,
                        &groove,
                        this.current,
                        last,
                        0,
                        cap as usize,
                        pos,
                        trigger_pos(step, delay, this.sync_origin, &this.bars) - pos,
                        grid.ms_to_steps,
                    );
                }
                this.playhead.store(0, Ordering::Relaxed);
            }
        };
        if reset {
            ask_reset(self, &grid, grid.start, step);
        }

        // Walk all events in [block_start, block_end) in time order:
        // - incoming events: control notes plan pattern changes, other notes are passed on,
        // - a pattern change at its own sample (MIDI control, Direct),
        // - scheduled hits (delayed by humanize/drift, plus ratchets) send the notes,
        // - step triggers (at the swung position) pick the pattern and schedule what each row
        //   plays.
        // On a tie: incoming events first (a control note on a boundary counts for it), then a
        // Direct change, then hits, then the step, so a zero-delay hit is scheduled before it
        // is played.
        loop {
            let step_pos = trigger_pos(step, delay, self.sync_origin, &self.bars);
            let input_event = input
                .get(next_input)
                .filter(|e| grid.pos_of(timing(e)) <= step_pos);
            let direct = self
                .midi
                .pending()
                .filter(|_| midi_on && quantize == Quantize::Direct)
                .filter(|p| p.at < step_pos - STEP_EPSILON);
            let next_hit = self.next_hit().filter(|&(_, _, pos)| pos < step_pos);

            if let Some(event) = input_event.filter(|e| {
                direct.is_none_or(|d| grid.pos_of(timing(e)) <= d.at)
                    && next_hit.is_none_or(|(_, _, pos)| grid.pos_of(timing(e)) <= pos)
            }) {
                next_input += 1;
                let offset = timing(event).min(num_samples - 1);
                self.flush_note_offs(out, offset);
                if reset_event(event) == Some(true) {
                    ask_reset(self, &grid, grid.pos_of(timing(event)), step);
                }
                match control(event) {
                    Some(c) => {
                        apply_control(&mut self.midi, c, *event);
                        self.midi.reconcile(
                            latch,
                            quantize,
                            grid.pos_of(timing(event)),
                            grid.late,
                            &self.bars,
                        );
                    }
                    None if passes(event) => out(*event),
                    None => {}
                }
                continue;
            }

            if let Some(switch) = direct.filter(|d| next_hit.is_none_or(|(_, _, pos)| d.at <= pos))
            {
                // Direct: the change happens between two step triggers.
                if switch.at >= grid.end - STEP_EPSILON {
                    // Not in this block (can't happen: it was planned here); wait.
                } else {
                    self.midi.take_due(switch.at);
                    let offset = grid.offset(switch.at);
                    self.flush_note_offs(out, offset);
                    match switch.target {
                        None => self.silence(out, pattern, offset),
                        Some(p) => {
                            // Its step 0 now; the coming trigger is its step 1.
                            self.start_pattern(pattern, p);
                            self.anchor = step - 1;
                            self.plan_step(
                                pattern,
                                &groove,
                                p,
                                step - 1,
                                0,
                                cap as usize,
                                switch.at,
                                step_pos - switch.at,
                                grid.ms_to_steps,
                            );
                            self.playhead.store(0, Ordering::Relaxed);
                        }
                    }
                    continue;
                }
            }

            let event_pos = next_hit.map_or(step_pos, |(_, _, pos)| pos);
            if event_pos >= grid.end - STEP_EPSILON {
                break;
            }
            let offset = grid.offset(event_pos);

            // NoteOffs due before (or on) this event go out first to keep events ordered.
            self.flush_note_offs(out, offset);

            if let Some((row, slot, _)) = next_hit {
                // Once a newer step on this row starts, anything left of the older one is stale.
                if slot > 0 {
                    self.scheduled[row].rotate_left(slot);
                    for stale in &mut self.scheduled[row][QUEUE_LEN - slot..] {
                        *stale = None;
                    }
                }
                let hit = self.scheduled[row][0].unwrap();
                if pattern.is_audible(row) {
                    // Retrigger: the previous note on this row ends here, before the NoteOn.
                    self.send_note_off(out, row, offset as u32);
                    let velocity = groove.hit_velocity(&hit.plan, hit.step, row, hit.next_hit);
                    let length = grid.note_samples(hit.interval, hit.plan.gate);
                    // Transposed off the keyboard, it isn't played.
                    let note = hit.plan.note as i32 + self.transpose;
                    if (0..=127).contains(&note) {
                        let pan = hit.plan.pan;
                        self.send_note_on(out, row, note as u8, velocity, pan, offset, length);
                    }
                }
                self.hit_done(row);
                continue;
            }

            if self.ending && self.last_step.is_some() {
                // Sync: the last step has had its time.
                self.all_notes_off(out, offset as u32);
                self.ended = true;
                break;
            }

            // A step trigger: pick the pattern, then decide what each row plays and schedule
            // it, delayed. A new key in Note mode counts from here.
            self.change_key(out, offset);
            let fresh = self.last_step.is_none();
            if midi_on {
                // A planned change due at this step (bar start or step, or Direct on a step).
                let due_at = match quantize {
                    Quantize::Direct => step_pos,
                    _ => step as f64,
                };
                match self.midi.take_due(due_at + STEP_EPSILON) {
                    Some(Switch { target: None, .. }) => self.silence(out, pattern, offset),
                    Some(Switch {
                        target: Some(p), ..
                    }) => {
                        // The new pattern starts from its step 0 here.
                        self.start_pattern(pattern, p);
                        self.anchor = step;
                    }
                    None if fresh && self.midi_restart => {
                        // Chosen while stopped: it starts with the bar.
                        self.anchor = self.bars.bar_start(self.bars.bar_of(step));
                    }
                    None => {}
                }
                if fresh {
                    self.midi_restart = false;
                }
            } else {
                // (A reset lasts until the pattern changes, so compare with where it started.)
                let before = (self.current, self.before_reset.unwrap_or(self.anchor));
                let picked = select_pattern(pattern, step, fresh, before.0, before.1, &self.bars);
                if picked != before {
                    (self.current, self.anchor) = picked;
                    self.before_reset = None;
                }
            }
            // A saved pattern waiting for the bar starts there from its step 1, like a pattern
            // change; in a chain it keeps the chain's count. No longer playing: nothing to wait for.
            if let Some(p) = pattern.waiting_load() {
                let bar = self.bars.bar_of(step);
                if p != self.current {
                    pattern.land_load(p);
                } else if step == self.bars.bar_start(bar) && pattern.land_load(p) {
                    let chained =
                        !midi_on && pattern.auto_advance() && pattern.chain_at(bar).is_some();
                    if !chained {
                        self.anchor = step;
                        self.before_reset = None;
                    }
                }
            }
            // Reset to step 1, also by a note up to a sample after this step (see `ask_reset`).
            let reset_now = self.reset_pending
                || input[next_input..]
                    .iter()
                    .take_while(|e| grid.pos_of(timing(e)) <= step_pos + grid.late)
                    .any(|e| reset_event(e) == Some(true));
            if reset_now {
                self.reset_step(step);
            }
            let p = self.current;
            // The pattern's Rate (its own, or the parameter's) takes over at a bar start, with
            // the pattern. The step count runs on unbroken: this step is the bar's first under
            // either Rate, so from here the steps simply get their new length.
            let wanted = steps_per_bar_of(p);
            let bar = self.bars.bar_of(step);
            if wanted != self.bars.steps_per_bar && self.bars.bar_start(bar) == step {
                self.change_rate(bar, wanted);
                grid = grid_at(&self.bars);
            }
            // Counted from where the pattern started: a pattern (or row) shorter than a bar drifts
            // against the bar on purpose, until the next pattern change.
            let counter = step - self.anchor;
            // Gate with no control note held: the steps go by in silence.
            if !(midi_on && self.midi.active().is_none()) {
                let gap = trigger_pos(step + 1, delay, self.sync_origin, &self.bars) - step_pos;
                self.plan_step(
                    pattern,
                    &groove,
                    p,
                    step,
                    counter,
                    cap as usize,
                    step_pos,
                    gap,
                    grid.ms_to_steps,
                );
            }

            self.last_step = Some(step);
            self.since_step = -(offset as i64);
            self.playhead.store(counter, Ordering::Relaxed);
            step += 1;
        }

        // Incoming events after the last step of the block.
        for event in &input[next_input..] {
            let offset = timing(event).min(num_samples - 1);
            self.flush_note_offs(out, offset);
            if reset_event(event) == Some(true) {
                ask_reset(self, &grid, grid.pos_of(timing(event)), step);
            }
            match control(event) {
                Some(c) => {
                    apply_control(&mut self.midi, c, *event);
                    self.midi.reconcile(
                        latch,
                        quantize,
                        grid.pos_of(timing(event)),
                        grid.late,
                        &self.bars,
                    );
                }
                None if passes(event) => out(*event),
                None => {}
            }
        }

        // NoteOffs that land later in this block; carry the rest into the next block.
        self.flush_note_offs(out, num_samples - 1);
        for sounding in self.sounding.iter_mut().flatten() {
            sounding.off_in -= num_samples;
            sounding.on_at -= num_samples as i64;
        }

        self.expected_next_beat = Some(block_end_beat);
    }
}

impl Plugin for Drumany {
    const NAME: &'static str = "Drumany";
    const VENDOR: &'static str = "Janne";
    const URL: &'static str = "https://github.com/Zebaztian2525/drumany";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // No audio inputs or outputs. Kept empty (rather than one layout with no ports) so that
    // clap.audio-ports-config reports zero configs: a config without main ports carries NULL
    // port-type pointers, which crashes clap-info.
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[];

    // Notes in: control notes switch patterns, other notes are passed on.
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::Basic;

    // Makes nih-plug split the host block whenever the host sends new transport info mid-block
    // (e.g. at a loop point), so `context.transport()` is accurate for each sub-block.
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    /// Before the window became resizable it was always 760 × 480, and that fixed size was saved
    /// with every project. Drop it so older projects open at the new start size.
    ///
    /// Before patterns A–H (state version 5) the Length parameter was the pattern's length. Hand
    /// its value to the pattern field, whose migration makes it pattern A's own length.
    ///
    /// Before state version 12 Rate had no 1.5×: a saved 2× or 3× moves up one index. Before
    /// version 14 Rate was a multiplier (¼× … 3×): it becomes the note value of the same speed.
    fn filter_state(state: &mut PluginState) {
        if state.fields.get("editor-state").map(String::as_str) == Some(OLD_EDITOR_STATE) {
            state.fields.remove("editor-state");
        }
        let length = match state.params.get("length") {
            Some(nih_plug::wrapper::state::ParamValue::I32(length)) => *length,
            _ => state::LEGACY_DEFAULT_LENGTH as i32,
        };
        // Momentary: a project saved with one of them on neither starts playing nor resets.
        for id in ["run", "reset"] {
            if let Some(value) = state.params.get_mut(id) {
                *value = nih_plug::wrapper::state::ParamValue::Bool(false);
            }
        }
        if let Some(pattern) = state.fields.get_mut("pattern") {
            // Saved before 1.5× existed: its Rate counted ¼ ½ 1 2 3 as 0–4.
            if let Some(nih_plug::wrapper::state::ParamValue::I32(rate)) =
                state.params.get_mut("rate")
            {
                if state::older_rate_parameter(pattern) {
                    *rate = rate::index_before_one_and_a_half(*rate);
                }
                // Saved before Rates were note values: ¼× … 3× counted 0–5.
                if state::rate_before_note_values(pattern) {
                    *rate = rate::index_before_note_values(*rate);
                }
            }
            *pattern = state::add_legacy_length(pattern, length);
        }
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(
            self.params.clone(),
            self.playhead.clone(),
            self.params.editor_state.clone(),
        )
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        true
    }

    fn reset(&mut self) {
        self.sounding = [None; NUM_ROWS];
        self.previews = [None; NUM_ROWS];
        self.scheduled = [[None; QUEUE_LEN]; NUM_ROWS];
        self.reset_position();
        self.midi.stop();
        self.triggers.clear();
        if self.mode_was == PlayMode::Note {
            self.stop_triggered(false);
        }
        self.was_running = false;
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        // Incoming events, into a buffer allocated up front (more than it holds are dropped).
        let mut input = std::mem::take(&mut self.input);
        input.clear();
        while let Some(event) = context.next_event() {
            if input.len() < MAX_INPUT_EVENTS {
                input.push(event);
            }
        }
        let num_samples = buffer.samples() as u64;
        if num_samples > 0 {
            let host = context.transport();
            let transport = BlockTransport {
                playing: host.playing,
                pos_beats: host.pos_beats(),
                tempo: host.tempo,
                loop_range: host.loop_range_beats(),
            };
            self.run_block(transport, num_samples, &input, &mut |event| {
                context.send_event(event)
            });
        }
        self.input = input;

        // Keep being called even though we produce no audio.
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for Drumany {
    const CLAP_ID: &'static str = "se.janne.drumany";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("MIDI drum pattern generator");
    const CLAP_MANUAL_URL: Option<&'static str> =
        Some("https://github.com/Zebaztian2525/drumany/blob/main/docs/MANUAL.md");
    const CLAP_SUPPORT_URL: Option<&'static str> =
        Some("https://github.com/Zebaztian2525/drumany/issues");
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::NoteEffect, ClapFeature::Utility];
}

nih_export_clap!(Drumany);

/// The audio thread run block by block without a host: patterns, transport and incoming notes
/// in, every outgoing event (with its sample from the song start) out.
#[cfg(test)]
mod engine_tests {
    use super::*;

    const SAMPLE_RATE: f32 = 48_000.0;
    const TEMPO: f64 = 120.0;
    /// 48 kHz at 120 BPM: 6000 samples per sixteenth.
    const STEP: i64 = 6000;
    const BLOCK: u64 = 512;

    /// Pattern p plays only its own row p (note 36 + p) on every step, with velocity = its
    /// step index + 1, so every NoteOn says which pattern and which step played.
    fn setup() -> Drumany {
        let plugin = Drumany {
            sample_rate: SAMPLE_RATE,
            ..Drumany::default()
        };
        let pattern = &plugin.params.pattern;
        for p in 0..pattern::NUM_PATTERNS {
            let slot = pattern.slot(p);
            slot.clear();
            slot.set_row_steps(p, u32::MAX);
            for step in 0..NUM_STEPS {
                slot.set_step_velocity(p, step, step as u8 + 1);
            }
            slot.set_length(16);
        }
        plugin
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Out {
        /// (pattern, pattern step) from a generated NoteOn.
        Played(usize, usize),
        /// A generated NoteOff.
        Off,
        /// An incoming event passed on.
        Thru(NoteEvent<()>),
    }

    fn note_on(note: u8) -> NoteEvent<()> {
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note,
            velocity: 0.8,
        }
    }

    fn note_off(note: u8) -> NoteEvent<()> {
        NoteEvent::NoteOff {
            timing: 0,
            voice_id: None,
            channel: 0,
            note,
            velocity: 0.0,
        }
    }

    fn with_timing(event: NoteEvent<()>, timing: u32) -> NoteEvent<()> {
        match event {
            NoteEvent::NoteOn {
                voice_id,
                channel,
                note,
                velocity,
                ..
            } => NoteEvent::NoteOn {
                timing,
                voice_id,
                channel,
                note,
                velocity,
            },
            NoteEvent::NoteOff {
                voice_id,
                channel,
                note,
                velocity,
                ..
            } => NoteEvent::NoteOff {
                timing,
                voice_id,
                channel,
                note,
                velocity,
            },
            NoteEvent::PolyPan {
                voice_id,
                channel,
                note,
                pan,
                ..
            } => NoteEvent::PolyPan {
                timing,
                voice_id,
                channel,
                note,
                pan,
            },
            other => other,
        }
    }

    /// Run from sample `from` to `to` (song positions), playing or stopped, with incoming
    /// `events` at song samples. Returns (song sample, what came out).
    fn run(
        plugin: &mut Drumany,
        from: i64,
        to: i64,
        playing: bool,
        events: &[(i64, NoteEvent<()>)],
    ) -> Vec<(i64, Out)> {
        let mut result = Vec::new();
        let mut start = from;
        while start < to {
            let len = BLOCK.min((to - start) as u64);
            let input: Vec<NoteEvent<()>> = events
                .iter()
                .filter(|(at, _)| (start..start + len as i64).contains(at))
                .map(|&(at, e)| with_timing(e, (at - start) as u32))
                .collect();
            let transport = BlockTransport {
                playing,
                pos_beats: Some(start as f64 / (STEP * 4) as f64),
                tempo: Some(TEMPO),
                loop_range: None,
            };
            let mut sent = Vec::new();
            plugin.run_block(transport, len, &input, &mut |e| sent.push(e));
            let mut last = 0;
            for event in sent {
                assert!(event.timing() >= last, "events out of order");
                last = event.timing();
                let at = start + event.timing() as i64;
                let thru = input.contains(&event);
                result.push((
                    at,
                    match event {
                        _ if thru => Out::Thru(event),
                        NoteEvent::NoteOn { note, velocity, .. } => {
                            Out::Played(note as usize - 36, (velocity * 127.0).round() as usize - 1)
                        }
                        NoteEvent::NoteOff { .. } => Out::Off,
                        other => panic!("unexpected {other:?}"),
                    },
                ));
            }
            start += len as i64;
        }
        result
    }

    /// Just the generated NoteOns, as (step from the song start, pattern, pattern step).
    fn played(out: &[(i64, Out)]) -> Vec<(f64, usize, usize)> {
        out.iter()
            .filter_map(|&(at, o)| match o {
                Out::Played(p, i) => Some((at as f64 / STEP as f64, p, i)),
                _ => None,
            })
            .collect()
    }

    fn at_step(step: f64) -> i64 {
        (step * STEP as f64).round() as i64
    }

    /// Raw events from running stopped from sample `from` to `to`, as (song sample, event).
    fn run_stopped_raw(plugin: &mut Drumany, from: i64, to: i64) -> Vec<(i64, NoteEvent<()>)> {
        let mut result = Vec::new();
        let mut start = from;
        while start < to {
            let len = BLOCK.min((to - start) as u64);
            let transport = BlockTransport {
                playing: false,
                pos_beats: Some(start as f64 / (STEP * 4) as f64),
                tempo: Some(TEMPO),
                loop_range: None,
            };
            let mut sent = Vec::new();
            plugin.run_block(transport, len, &[], &mut |e| sent.push(e));
            result.extend(sent.into_iter().map(|e| (start + e.timing() as i64, e)));
            start += len as i64;
        }
        result
    }

    /// Raw events from playing from the song start to sample `to`.
    fn run_raw(plugin: &mut Drumany, to: i64) -> Vec<NoteEvent<()>> {
        let mut sent = Vec::new();
        for start in (0..to).step_by(BLOCK as usize) {
            let transport = BlockTransport {
                playing: true,
                pos_beats: Some(start as f64 / (STEP * 4) as f64),
                tempo: Some(TEMPO),
                loop_range: None,
            };
            plugin.run_block(transport, BLOCK, &[], &mut |e| {
                sent.push(with_timing(e, start as u32 + e.timing()))
            });
        }
        sent
    }

    #[test]
    fn a_panned_step_sends_its_pan_right_after_its_note_with_an_id_of_its_own() {
        for synth in [false, true] {
            let mut plugin = setup();
            plugin.params.pattern.set_synth(synth);
            let slot = plugin.params.pattern.slot(0);
            slot.clear();
            for (step, pan) in [(0, -100), (1, 0), (2, 40), (3, 100)] {
                slot.set_step(3, step, true);
                slot.set_step_pan(3, step, pan);
            }
            slot.set_ratchet(3, 2, 2);
            // Off: its pan does nothing.
            slot.set_step_pan(3, 5, 70);
            let sent = run_raw(&mut plugin, STEP * 8);

            let mut ids = Vec::new();
            let mut pans = Vec::new();
            for (i, event) in sent.iter().enumerate() {
                let NoteEvent::NoteOn {
                    timing,
                    voice_id,
                    channel,
                    note,
                    ..
                } = *event
                else {
                    continue;
                };
                // Its NoteOff has the same id.
                let off = sent[i..].iter().find_map(|e| match *e {
                    NoteEvent::NoteOff { voice_id, .. } => Some(voice_id),
                    _ => None,
                });
                assert_eq!(off, Some(voice_id));
                match sent[i + 1] {
                    NoteEvent::PolyPan {
                        timing: at,
                        voice_id: id,
                        channel: on,
                        note: key,
                        pan,
                    } => {
                        assert_eq!((at, id, on, key), (timing, voice_id, channel, note));
                        ids.push(id.expect("an id"));
                        pans.push((pan * 100.0).round() as i32);
                    }
                    _ => {
                        assert_eq!(voice_id, None);
                        pans.push(0);
                    }
                }
            }
            assert_eq!(pans, [-100, 0, 40, 40, 100]);
            ids.dedup();
            assert_eq!(ids.len(), 4);
            assert!(ids.iter().all(|&id| id >= PANNED_IDS));
            let count = |f: fn(&NoteEvent<()>) -> bool| sent.iter().filter(|e| f(e)).count();
            assert_eq!(count(|e| matches!(e, NoteEvent::PolyPan { .. })), 4);
        }
    }

    #[test]
    fn preview_plays_the_rows_note_once_while_stopped_even_when_muted() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_muted(2, true);
        pattern.slot(0).clear();
        let (note, channel) = (pattern.note(2), 5);
        pattern.set_channel(2, channel);
        pattern.request_preview(2);

        let out = run_stopped_raw(&mut plugin, 0, (SAMPLE_RATE * 0.5) as i64);
        // Velocity Normal (100 by default), at once; the NoteOff at the first block start
        // 200 ms (9600 samples) later: block 19 of 512.
        assert_eq!(
            out,
            vec![
                (
                    0,
                    NoteEvent::NoteOn {
                        timing: 0,
                        voice_id: None,
                        channel,
                        note,
                        velocity: 100.0 / 127.0
                    }
                ),
                (
                    19 * BLOCK as i64,
                    NoteEvent::NoteOff {
                        timing: 0,
                        voice_id: None,
                        channel,
                        note,
                        velocity: 0.0
                    }
                ),
            ]
        );
        // Once: nothing more without another click.
        assert!(run_stopped_raw(&mut plugin, 24_000, 48_000).is_empty());
    }

    #[test]
    fn preview_again_while_it_sounds_starts_the_note_over_and_events_stay_in_order() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.request_preview(0);
        pattern.request_preview(1);
        let first = run_stopped_raw(&mut plugin, 0, 2048);
        assert_eq!(first.len(), 2);
        plugin.params.pattern.request_preview(0);
        let again = run_stopped_raw(&mut plugin, 2048, 2560);
        assert!(matches!(again[0].1, NoteEvent::NoteOff { note: 36, .. }));
        assert!(matches!(again[1].1, NoteEvent::NoteOn { note: 36, .. }));
        assert_eq!(again.len(), 2);

        // While playing, the previews come first in the block and the pattern's notes after.
        plugin.params.pattern.request_preview(3);
        let out = run(&mut plugin, 0, at_step(4.0), true, &[]);
        assert!(!out.is_empty());
    }

    #[test]
    fn switched_off_it_ends_its_notes_plays_nothing_and_passes_every_note_on() {
        let mut plugin = setup();
        plugin.params.pattern.set_midi_thru(false);
        // Playing: notes of its own.
        let out = run(&mut plugin, 0, at_step(2.0) + 100, true, &[]);
        assert!(!played(&out).is_empty());

        // Off: the sounding note ends at once, nothing of its own, and incoming notes pass on
        // although Pass through is off (MIDI control's notes too).
        plugin.params.pattern.set_midi_control(true);
        plugin.test_bypass = true;
        plugin.params.pattern.request_preview(1);
        let from = at_step(2.0) + 512;
        let incoming = [(from + 10, note_on(60)), (from + 600, note_on(0))];
        let out = run(&mut plugin, from, from + at_step(8.0), true, &incoming);
        assert_eq!(
            out[0],
            (from, Out::Off),
            "the sounding note ends at the block start"
        );
        assert!(played(&out).is_empty(), "nothing of its own: {out:?}");
        let thru: Vec<i64> = out
            .iter()
            .filter(|(_, o)| matches!(o, Out::Thru(_)))
            .map(|&(at, _)| at)
            .collect();
        assert_eq!(thru, [from + 10, from + 600], "both passed on, in time");
        assert_eq!(
            out.len(),
            3,
            "no NoteOffs of its own after the first block: {out:?}"
        );
        assert_eq!(
            plugin.params.pattern.take_previews(),
            0,
            "▶ dropped while off"
        );

        // On again: it plays from where the song is.
        plugin.test_bypass = false;
        plugin.params.pattern.set_midi_control(false);
        let from = from + at_step(8.0);
        let out = run(&mut plugin, from, from + at_step(4.0), true, &[]);
        assert!(!played(&out).is_empty());
    }

    const RESET: u8 = 60;

    fn steps(notes: &[(f64, usize, usize)]) -> Vec<usize> {
        notes.iter().map(|n| n.2).collect()
    }

    /// A pattern of one row, on every step, whose velocities count the steps from `from`.
    fn counting(from: u8, length: u8) -> state::SlotState {
        let mut saved = state::SlotState::empty();
        saved.steps[0] = u32::MAX;
        saved.length = length;
        for (step, velocity) in saved.velocities[0].iter_mut().enumerate() {
            *velocity = from + step as u8 + 1;
        }
        saved
    }

    #[test]
    fn a_saved_pattern_starts_at_the_next_bar_from_step_1() {
        let mut plugin = setup();
        let params = plugin.params.clone();
        let pattern = &params.pattern;
        // Five steps: out of step with the bar, which the new one isn't.
        pattern.slot(0).set_content(&counting(0, 5));
        let first = played(&run(&mut plugin, 0, at_step(4.5), true, &[]));
        pattern.load_at_bar(0, &counting(50, 7));
        let rest = played(&run(&mut plugin, at_step(4.5), at_step(40.0), true, &[]));
        let all = steps(&[first, rest].concat());
        let expected: Vec<usize> = (0..40)
            .map(|step| match step {
                0..16 => step % 5,
                _ => 50 + (step - 16) % 7,
            })
            .collect();
        assert_eq!(all, expected);
        assert_eq!(pattern.waiting_load(), None);
    }

    #[test]
    fn a_saved_patterns_rate_comes_with_it() {
        let mut plugin = setup();
        let params = plugin.params.clone();
        let mut saved = counting(50, 8);
        params.pattern.slot(0).set_content(&counting(0, 16));
        params.pattern.slot(1).set_rate(rate::parse("1/8"));
        saved.rate = params.pattern.slot(1).snapshot().rate;
        run(&mut plugin, 0, at_step(3.5), true, &[]);
        params.pattern.load_at_bar(0, &saved);
        let notes = played(&run(&mut plugin, at_step(3.5), at_step(32.0), true, &[]));
        let new: Vec<_> = notes.into_iter().filter(|n| n.2 >= 50).collect();
        assert_eq!(steps(&new), (50..58).collect::<Vec<_>>());
        assert!(new
            .iter()
            .enumerate()
            .all(|(i, n)| n.0 == 16.0 + 2.0 * i as f64));
    }

    #[test]
    fn a_saved_pattern_for_one_no_longer_playing_doesnt_wait() {
        let mut plugin = setup();
        let params = plugin.params.clone();
        run(&mut plugin, 0, at_step(2.5), true, &[]);
        params.pattern.load_at_bar(3, &counting(50, 8));
        run(&mut plugin, at_step(2.5), at_step(4.0), true, &[]);
        assert_eq!(params.pattern.take_landed().map(|(p, _)| p), Some(3));
        assert_eq!(params.pattern.slot(3).length(), 8);
    }

    #[test]
    fn in_a_chain_a_saved_pattern_keeps_the_chains_count() {
        let mut plugin = setup();
        let params = plugin.params.clone();
        let pattern = &params.pattern;
        pattern.set_auto_advance(true);
        pattern.slot(0).set_bars(4);
        pattern.slot(0).set_in_chain(true);
        pattern.slot(0).set_content(&counting(0, 7));
        run(&mut plugin, 0, at_step(2.5), true, &[]);
        pattern.load_at_bar(0, &counting(50, 7));
        let notes = steps(&played(&run(
            &mut plugin,
            at_step(2.5),
            at_step(48.0),
            true,
            &[],
        )));
        let expected: Vec<usize> = (3..48)
            .map(|step| if step < 16 { step % 7 } else { 50 + step % 7 })
            .collect();
        assert_eq!(notes, expected);
    }

    #[test]
    fn the_reset_note_starts_every_row_over_at_the_next_step() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_reset_note(Some(RESET));
        // Row 1 too, 3 steps long: both start over together.
        let a = pattern.slot(0);
        a.set_row_steps(1, u32::MAX);
        a.set_row_length(1, 3);
        for step in 0..3 {
            a.set_step_velocity(1, step, step as u8 + 1);
        }
        let events = [
            (at_step(4.5), note_on(RESET)),
            (at_step(4.8), note_off(RESET)),
        ];
        let out = run(&mut plugin, 0, at_step(24.0), true, &events);
        // The note itself isn't passed on, though Pass through is on.
        assert!(out.iter().all(|(_, o)| !matches!(o, Out::Thru(_))));
        let of_row = |row: usize| -> Vec<(f64, usize, usize)> {
            played(&out).into_iter().filter(|n| n.1 == row).collect()
        };
        let main = of_row(0);
        // Still a note on every step of the bar, in time.
        assert!(main.iter().enumerate().all(|(i, n)| n.0 == i as f64));
        assert_eq!(steps(&main)[..8], [0, 1, 2, 3, 4, 0, 1, 2]);
        assert_eq!(main[21].2, 0, "16 steps after the reset");
        assert_eq!(steps(&of_row(1))[3..9], [0, 1, 0, 1, 2, 0]);
    }

    #[test]
    fn a_reset_on_a_step_counts_for_it() {
        // Right on the step, and up to a sample late (the host rounds its position), in the same
        // block and in the next one.
        for tempo_step in [4.0, 64.0] {
            for late in [0, 1] {
                let mut plugin = setup();
                plugin.params.pattern.slot(0).set_length(7);
                plugin.params.pattern.set_reset_note(Some(RESET));
                let at = at_step(tempo_step) + late;
                let out = run(&mut plugin, 0, at + 2 * STEP, true, &[(at, note_on(RESET))]);
                let notes = played(&out);
                let first = notes
                    .iter()
                    .rposition(|n| (n.0 - tempo_step).abs() < 0.01)
                    .unwrap();
                assert_eq!(
                    steps(&notes)[first..first + 2],
                    [0, 1],
                    "{tempo_step} {late}"
                );
            }
        }
    }

    #[test]
    fn the_reset_parameter_resets_when_it_goes_on_and_so_does_the_button() {
        let mut plugin = setup();
        plugin.test_reset = true;
        // On from the start (a saved project): nothing happens when the transport starts.
        run(&mut plugin, 0, 1000, false, &[]);
        let notes = played(&run(&mut plugin, 0, at_step(4.0), true, &[]));
        assert_eq!(steps(&notes), [0, 1, 2, 3]);
        plugin.test_reset = false;
        let notes = played(&run(&mut plugin, at_step(4.0), at_step(6.0), true, &[]));
        assert_eq!(steps(&notes), [4, 5]);
        // Off → on, exactly at step 6. Staying on does nothing more.
        plugin.test_reset = true;
        let notes = played(&run(&mut plugin, at_step(6.0), at_step(9.0), true, &[]));
        assert_eq!(steps(&notes), [0, 1, 2]);
        plugin.params.pattern.request_reset();
        let notes = played(&run(&mut plugin, at_step(9.0), at_step(11.0), true, &[]));
        assert_eq!(steps(&notes), [0, 1]);
    }

    #[test]
    fn the_reset_parameter_a_sample_after_a_step_starts_over_right_there() {
        // The step was played at the end of one block, the parameter comes with the next.
        let mut plugin = setup();
        let at = at_step(6.0) + 1;
        let notes = played(&run(&mut plugin, 0, at, true, &[]));
        assert_eq!(notes.last().unwrap().2, 6);
        plugin.test_reset = true;
        let out = run(&mut plugin, at, at_step(9.0), true, &[]);
        assert_eq!(out[0], (at, Out::Off), "the old step's note ends first");
        assert_eq!(out[1], (at, Out::Played(0, 0)));
        assert_eq!(steps(&played(&out)), [0, 1, 2]);
    }

    #[test]
    fn a_jump_or_a_new_start_ends_a_reset() {
        for stop in [false, true] {
            let mut plugin = setup();
            plugin.params.pattern.set_reset_note(Some(RESET));
            let events = [(at_step(4.5), note_on(RESET))];
            run(&mut plugin, 0, at_step(8.0), true, &events);
            if stop {
                // Asked for while stopped: nothing to reset.
                let events = [(at_step(8.0) + 10, note_on(RESET))];
                let out = run(&mut plugin, at_step(8.0), at_step(9.0), false, &events);
                assert!(out.iter().all(|(_, o)| *o == Out::Off), "{out:?}");
                plugin.params.pattern.request_reset();
                run(&mut plugin, at_step(9.0), at_step(10.0), false, &[]);
            }
            let notes = played(&run(&mut plugin, at_step(34.0), at_step(37.0), true, &[]));
            assert_eq!(steps(&notes), [2, 3, 4], "stopped: {stop}");
        }
    }

    #[test]
    fn a_reset_lasts_until_the_pattern_changes() {
        // Auto-Advance: A for two bars, then B for one.
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_reset_note(Some(RESET));
        pattern.set_auto_advance(true);
        for (p, bars) in [(0, 2), (1, 1)] {
            pattern.slot(p).set_in_chain(true);
            pattern.slot(p).set_bars(bars);
        }
        let events = [(at_step(3.5), note_on(RESET))];
        let notes = played(&run(&mut plugin, 0, at_step(50.0), true, &events));
        assert_eq!(notes[4], (4.0, 0, 0));
        // Still counted from the reset after the bar start at 16 …
        assert_eq!(notes[17], (17.0, 0, 13));
        // … and B, then A again, start on their bars.
        assert_eq!(notes[32], (32.0, 1, 0));
        assert_eq!(notes[48], (48.0, 0, 0));
    }

    #[test]
    fn a_reset_with_midi_control_keeps_the_pattern_and_a_switch_still_waits_for_its_bar() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_midi_control(true);
        pattern.set_midi_latch(true);
        pattern.set_reset_note(Some(8));
        let events = [
            (at_step(3.5), note_on(8)),
            (at_step(5.5), note_on(1)),
            (at_step(20.5), note_on(8)),
        ];
        let notes = played(&run(&mut plugin, 0, at_step(24.0), true, &events));
        assert_eq!(notes[4], (4.0, 0, 0));
        assert_eq!(notes[16], (16.0, 1, 0));
        assert_eq!(notes[21], (21.0, 1, 0));
        // Gate with no note held: a reset plays nothing.
        let mut plugin = setup();
        plugin.params.pattern.set_midi_control(true);
        plugin.params.pattern.set_reset_note(Some(8));
        let events = [(at_step(0.0), note_on(8)), (at_step(20.5), note_on(8))];
        let notes = played(&run(&mut plugin, 0, at_step(40.0), true, &events));
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn the_swing_stays_with_the_bar_after_a_reset() {
        let mut plugin = setup();
        plugin.params.pattern.set_reset_note(Some(RESET));
        set_swing(&mut plugin, 75.0);
        let events = [(at_step(2.6), note_on(RESET))];
        let notes = played(&run(&mut plugin, 0, at_step(6.0), true, &events));
        // Step 3 of the bar is swung, and is now the pattern's first.
        let expected = [
            (0.0, 0, 0),
            (1.5, 0, 1),
            (2.0, 0, 2),
            (3.5, 0, 0),
            (4.0, 0, 1),
        ];
        assert_notes(&notes[..5], &expected, "swing");
    }

    fn free() -> Drumany {
        let plugin = setup();
        plugin.params.pattern.set_play_mode(PlayMode::Free);
        plugin
    }

    /// While stopped (the host's position stays where it is): from `from` to `to`, in steps from
    /// when the clock starts.
    fn stopped(plugin: &mut Drumany, from: f64, to: f64) -> Vec<(f64, usize, usize)> {
        played(&run(plugin, at_step(from), at_step(to), false, &[]))
    }

    #[test]
    fn free_runs_on_its_own_from_step_1_until_run_goes_off() {
        let mut plugin = free();
        assert!(stopped(&mut plugin, 0.0, 4.0).is_empty());
        assert_eq!(plugin.params.pattern.running(), Running::Stopped);
        plugin.test_run = true;
        let notes = stopped(&mut plugin, 0.0, 20.0);
        let expected: Vec<_> = (0..20).map(|i| (i as f64, 0, i % 16)).collect();
        assert_eq!(notes, expected);
        assert_eq!(plugin.params.pattern.running(), Running::Own);
        // Off: what sounds ends, and then it's quiet.
        plugin.test_run = false;
        let out = run(&mut plugin, at_step(20.0), at_step(24.0), false, &[]);
        assert!(out
            .iter()
            .all(|(at, o)| *o == Out::Off && *at == at_step(20.0)));
        assert_eq!(plugin.params.pattern.running(), Running::Stopped);
        // On again: from step 1, whatever it had come to.
        plugin.test_run = true;
        assert_eq!(steps(&stopped(&mut plugin, 0.0, 3.0)), [0, 1, 2]);
    }

    #[test]
    fn run_does_nothing_in_transport_mode_and_leaving_free_stops() {
        let mut plugin = setup();
        plugin.test_run = true;
        plugin.params.pattern.request_run();
        assert!(stopped(&mut plugin, 0.0, 4.0).is_empty());
        // Already on when Free is chosen: it doesn't start by itself.
        plugin.params.pattern.set_play_mode(PlayMode::Free);
        assert!(stopped(&mut plugin, 0.0, 4.0).is_empty());
        // The button starts it all the same.
        plugin.params.pattern.request_run();
        assert_eq!(steps(&stopped(&mut plugin, 0.0, 2.0)), [0, 1]);
        plugin.params.pattern.set_play_mode(PlayMode::Transport);
        assert!(stopped(&mut plugin, 2.0, 4.0).is_empty());
    }

    #[test]
    fn the_host_takes_over_from_free_and_its_stop_stops_both() {
        let mut plugin = free();
        plugin.test_run = true;
        assert_eq!(
            steps(&stopped(&mut plugin, 0.0, 6.5)),
            [0, 1, 2, 3, 4, 5, 6]
        );
        // Bitwig starts at step 35: what plays there, with the old notes ended.
        let out = run(&mut plugin, at_step(35.0), at_step(38.0), true, &[]);
        assert_eq!(out[0], (at_step(35.0), Out::Off));
        assert_eq!(steps(&played(&out)), [3, 4, 5]);
        assert_eq!(plugin.params.pattern.running(), Running::Host);
        // Clicked while Bitwig plays: nothing, then or at the stop.
        plugin.params.pattern.request_run();
        run(&mut plugin, at_step(38.0), at_step(39.0), true, &[]);
        assert!(stopped(&mut plugin, 39.0, 44.0).is_empty());
        assert_eq!(plugin.params.pattern.running(), Running::Stopped);
        // The parameter is still on, so the button asks for itself.
        plugin.params.pattern.request_run();
        assert_eq!(steps(&stopped(&mut plugin, 0.0, 2.0)), [0, 1]);
    }

    #[test]
    fn free_follows_the_host_without_run() {
        let mut plugin = free();
        let notes = played(&run(&mut plugin, at_step(16.0), at_step(19.0), true, &[]));
        assert_eq!(steps(&notes), [0, 1, 2]);
        assert!(stopped(&mut plugin, 19.0, 22.0).is_empty());
    }

    #[test]
    fn free_starts_the_pattern_at_step_1_after_odd_lengths_and_rate_changes() {
        // A 7-step pattern queued into bar 2, with another Rate from there.
        let mut plugin = free();
        let pattern = &plugin.params.pattern;
        pattern.slot(1).set_length(7);
        pattern.slot(1).set_rate(Some(note("1/8")));
        pattern.queue(Some(1));
        run(&mut plugin, at_step(8.0), at_step(27.0), true, &[]);
        assert_eq!(plugin.params.pattern.playing(), 1);
        stopped(&mut plugin, 27.0, 28.0);
        plugin.test_run = true;
        let notes = stopped(&mut plugin, 0.0, 18.0);
        assert_eq!(steps(&notes), [0, 1, 2, 3, 4, 5, 6, 0, 1]);
        assert!(notes
            .iter()
            .enumerate()
            .all(|(i, n)| n.0 == 2.0 * i as f64 && n.1 == 1));
    }

    #[test]
    fn free_has_bars_for_the_chain_the_queue_and_midi_control() {
        let mut plugin = free();
        let pattern = &plugin.params.pattern;
        pattern.set_auto_advance(true);
        for p in [0, 1] {
            pattern.slot(p).set_in_chain(true);
            pattern.slot(p).set_bars(1);
        }
        plugin.test_run = true;
        let notes = stopped(&mut plugin, 0.0, 33.0);
        assert_eq!(
            (notes[0], notes[16], notes[32]),
            ((0.0, 0, 0), (16.0, 1, 0), (32.0, 0, 0))
        );

        let mut plugin = free();
        plugin.params.pattern.set_midi_control(true);
        plugin.params.pattern.set_midi_latch(true);
        plugin.params.pattern.set_reset_note(Some(RESET));
        plugin.test_run = true;
        let events = [(at_step(2.5), note_on(RESET)), (at_step(5.0), note_on(2))];
        let notes = played(&run(&mut plugin, 0, at_step(18.0), false, &events));
        assert_eq!(notes[3], (3.0, 0, 0));
        assert_eq!(notes[16], (16.0, 2, 0));
    }

    #[test]
    fn free_goes_by_the_hosts_tempo_even_if_it_tells_none_while_stopped() {
        let mut plugin = free();
        plugin.test_run = true;
        let mut at = 0;
        let mut notes = Vec::new();
        assert_eq!(plugin.params.pattern.tempo(), None);
        // 60 BPM for a while, then no tempo (the last known), then 240 BPM.
        for (tempo, blocks) in [(Some(60.0), 60), (None, 40), (Some(240.0), 100)] {
            for _ in 0..blocks {
                let transport = BlockTransport {
                    playing: false,
                    pos_beats: None,
                    tempo,
                    loop_range: None,
                };
                plugin.run_block(transport, BLOCK, &[], &mut |e| {
                    if let NoteEvent::NoteOn { timing, .. } = e {
                        notes.push(at + timing as i64);
                    }
                });
                at += BLOCK as i64;
            }
            // Shown: what the host told last.
            let shown = tempo.unwrap_or(60.0) as f32;
            assert_eq!(plugin.params.pattern.tempo(), Some(shown));
        }
        // 51200 samples at 12000 a step, then 51200 at 3000.
        let expected: Vec<i64> = (0..5)
            .map(|i| i * 12000)
            .chain((0..17).map(|i| 51200 + 2200 + i * 3000))
            .collect();
        assert!(
            notes.len() == expected.len()
                && notes.iter().zip(&expected).all(|(a, b)| (a - b).abs() <= 1),
            "{notes:?}"
        );
    }

    #[test]
    fn switched_off_in_free_it_starts_afresh_when_on_again() {
        let mut plugin = free();
        plugin.test_run = true;
        stopped(&mut plugin, 0.0, 5.0);
        plugin.test_bypass = true;
        let out = run(&mut plugin, at_step(5.0), at_step(8.0), false, &[]);
        assert!(out.iter().all(|(_, o)| *o == Out::Off));
        plugin.test_bypass = false;
        assert_eq!(steps(&stopped(&mut plugin, 0.0, 2.0)), [0, 1]);
    }

    fn note_mode() -> Drumany {
        let plugin = setup();
        plugin.params.pattern.set_play_mode(PlayMode::Note);
        plugin
    }

    #[test]
    fn a_held_note_plays_from_step_1_on_its_own_sample_and_stops_when_let_go() {
        // Whether Bitwig plays (anywhere in the song) or not.
        for playing in [false, true] {
            let mut plugin = note_mode();
            let at = at_step(2.0) + 1234;
            let end = at + 3 * STEP + 777;
            let again = at_step(8.0) + 5;
            let events = [
                (at, note_on(48)),
                (end, note_off(48)),
                (again, note_on(50)),
                (again + STEP + 10, note_off(50)),
            ];
            let out = run(&mut plugin, 0, at_step(12.0), playing, &events);
            // The trigger notes themselves go no further.
            assert!(out.iter().all(|(_, o)| !matches!(o, Out::Thru(_))));
            let on: Vec<(i64, usize)> = out
                .iter()
                .filter_map(|&(t, o)| match o {
                    Out::Played(0, i) => Some((t, i)),
                    _ => None,
                })
                .collect();
            let expected = [
                (at, 0),
                (at + STEP, 1),
                (at + 2 * STEP, 2),
                (at + 3 * STEP, 3),
                (again, 0),
                (again + STEP, 1),
            ];
            assert_eq!(on, expected, "playing: {playing}");
            // The last note ends as its trigger does.
            assert!(out.contains(&(end, Out::Off)));
            assert!(out.contains(&(again + STEP + 10, Out::Off)));
            assert_eq!(plugin.params.pattern.running(), Running::Stopped);
        }
    }

    #[test]
    fn without_a_trigger_note_mode_is_silent_though_the_host_plays() {
        let mut plugin = note_mode();
        plugin.test_run = true;
        let notes = played(&run(&mut plugin, 0, at_step(20.0), true, &[]));
        assert!(notes.is_empty());
    }

    #[test]
    fn a_new_key_plays_on_without_starting_over() {
        let cases = [
            // Pressed and let go, the first one still held.
            vec![
                (0, note_on(48)),
                (at_step(2.4), note_on(50)),
                (at_step(5.5), note_off(50)),
                (at_step(8.5), note_off(48)),
            ],
            // Legato, and a latch: let go and pressed on the same sample, also the same key.
            vec![
                (0, note_on(48)),
                (at_step(2.0), note_off(48)),
                (at_step(2.0), note_on(50)),
                (at_step(5.5), note_on(52)),
                (at_step(5.5) + 1, note_off(50)),
                (at_step(6.2), note_off(52)),
                (at_step(6.2) + 30, note_on(52)),
                (at_step(8.5), note_off(52)),
            ],
        ];
        for events in cases {
            let mut plugin = note_mode();
            let notes = played(&run(&mut plugin, 0, at_step(12.0), false, &events));
            assert_eq!(steps(&notes), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
            assert!(notes.iter().enumerate().all(|(i, n)| n.0 == i as f64));
            assert_eq!(plugin.params.pattern.running(), Running::Stopped);
        }
        // All let go, then a key again: from step 1, on its sample.
        let mut plugin = note_mode();
        let events = [
            (0, note_on(48)),
            (at_step(2.5), note_off(48)),
            (at_step(2.75), note_on(50)),
            (at_step(2.75), note_off(50)),
            (at_step(3.25), note_on(50)),
        ];
        let notes = played(&run(&mut plugin, 0, at_step(5.0), false, &events));
        assert_eq!(
            notes,
            [
                (0.0, 0, 0),
                (1.0, 0, 1),
                (2.0, 0, 2),
                (3.25, 0, 0),
                (4.25, 0, 1)
            ]
        );
    }

    /// Synth mode, with the root's row on every step.
    fn one_row_synth() -> Drumany {
        let plugin = note_mode();
        let pattern = &plugin.params.pattern;
        pattern.set_synth(true);
        pattern.set_scale(48, crate::synth::Scale::Major);
        pattern.slot(0).set_row_steps(0, 0);
        pattern.slot(0).set_row_steps(NUM_ROWS - 1, u32::MAX);
        plugin
    }

    /// Every NoteOn and NoteOff sent, as (sample, on, note), stopped.
    fn sent_events(
        plugin: &mut Drumany,
        to: i64,
        events: &[(i64, NoteEvent<()>)],
    ) -> Vec<(i64, bool, u8)> {
        let mut sent = Vec::new();
        let mut start = 0;
        while start < to {
            let len = BLOCK.min((to - start) as u64);
            let input: Vec<_> = events
                .iter()
                .filter(|(at, _)| (start..start + len as i64).contains(at))
                .map(|&(at, e)| with_timing(e, (at - start) as u32))
                .collect();
            let transport = BlockTransport {
                playing: false,
                pos_beats: None,
                tempo: Some(TEMPO),
                loop_range: None,
            };
            plugin.run_block(transport, len, &input, &mut |e| match e {
                NoteEvent::NoteOn { note, .. } => {
                    sent.push((start + e.timing() as i64, true, note))
                }
                NoteEvent::NoteOff { note, .. } => {
                    sent.push((start + e.timing() as i64, false, note))
                }
                _ => {}
            });
            start += len as i64;
        }
        assert!(sent.windows(2).all(|w| w[0].0 <= w[1].0), "out of order");
        sent
    }

    /// The key pressed a little before or after a step: every step plays once, on time, the
    /// change from the next one on. (Starting over at once played two chords close together.)
    #[test]
    fn a_key_near_a_step_never_gives_two_attacks() {
        for first in [0, 100, 255] {
            // Samples from step 4 to the key. Within 1 ms after it still counts for the step.
            for (late, old) in [(-3000, 4), (-600, 4), (-1, 4), (0, 4), (40, 4)]
                .into_iter()
                .chain([(60, 5), (576, 5), (1500, 5), (5900, 5)])
            {
                for latch in [true, false] {
                    let mut plugin = one_row_synth();
                    let key = first + at_step(4.0) + late;
                    let mut events = vec![(first, note_on(48))];
                    if latch {
                        events.push((key, note_off(48)));
                    }
                    events.push((key, note_on(50)));
                    let sent = sent_events(&mut plugin, first + at_step(7.5), &events);
                    let on: Vec<(i64, u8)> =
                        sent.iter().filter(|e| e.1).map(|e| (e.0, e.2)).collect();
                    let expected: Vec<(i64, u8)> = (0..8)
                        .map(|i| (first + at_step(i as f64), if i < old { 48 } else { 50 }))
                        .collect();
                    assert_eq!(on, expected, "first {first}, late {late}, latch {latch}");
                }
            }
        }
        // The step in one block and its key in the next, a sample later: the step's note moves.
        let mut plugin = one_row_synth();
        let step = at_step(4.0) + 63;
        assert_eq!((step + 1) % BLOCK as i64, 0);
        let events = [(63, note_on(48)), (step + 1, note_on(50))];
        let sent = sent_events(&mut plugin, step + 100, &events);
        let around: Vec<_> = sent.into_iter().filter(|e| e.0 >= step).collect();
        assert_eq!(
            around,
            [
                (step, true, 48),
                (step + 1, false, 48),
                (step + 1, true, 50)
            ]
        );
    }

    /// Long notes sounding in the old key end where the new key begins, however it changes.
    #[test]
    fn a_new_key_ends_every_note_of_the_old_one() {
        type Case = (&'static str, Vec<(i64, NoteEvent<()>)>);
        let key = at_step(5.3);
        let change = at_step(6.0);
        let (c, d) = (note_on(48), note_on(50));
        let cases: [Case; 5] = [
            ("pressed", vec![(0, c), (key, d)]),
            (
                "latch, off first",
                vec![(0, c), (key, note_off(48)), (key, d)],
            ),
            (
                "latch, on first",
                vec![(0, c), (key, d), (key, note_off(48))],
            ),
            (
                "let go, back to the one held",
                vec![(0, d), (0, c), (key, note_off(48))],
            ),
            ("pressed in time", vec![(0, c), (change, d)]),
        ];
        for (what, events) in cases {
            let mut plugin = one_row_synth();
            // A chord on step 1, eight steps long, and nothing more.
            let slot = plugin.params.pattern.slot(0);
            for row in [NUM_ROWS - 1, NUM_ROWS - 3, NUM_ROWS - 5] {
                slot.set_row_steps(row, 1);
                slot.set_step_gate(row, 0, 800);
            }
            let sent = sent_events(&mut plugin, at_step(8.5), &events);
            let mut on: Vec<_> = sent.iter().filter(|e| e.1).copied().collect();
            on.sort_unstable();
            assert_eq!(on, [(0, true, 48), (0, true, 52), (0, true, 55)], "{what}");
            let offs: Vec<i64> = sent.iter().filter(|e| !e.1).map(|e| e.0).collect();
            assert_eq!(offs, [change; 3], "{what}");
        }
    }

    /// However many keys are held, and in whatever order they come and go: one transposition at a
    /// time for every note that sounds, the steps in time, and none of them twice.
    #[test]
    fn many_keys_held_never_sound_in_two_keys() {
        // Small steps of a fixed sequence, the same every time.
        let mut seed = 1u64;
        let mut random = move |below: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % below
        };
        let slack = 48;
        let mut chords = 0;
        for round in 0..60 {
            let mut plugin = one_row_synth();
            // Three-note chords on every other step, up to four beats long.
            let slot = plugin.params.pattern.slot(0);
            for row in [NUM_ROWS - 1, NUM_ROWS - 3, NUM_ROWS - 5] {
                slot.set_row_steps(row, 0x5555_5555);
                for step in 0..NUM_STEPS {
                    slot.set_step_gate(row, step, [90, 400, 800][random(3) as usize]);
                }
            }
            let mut held: Vec<u8> = Vec::new();
            let mut events: Vec<(i64, NoteEvent<()>)> = Vec::new();
            // Where the pattern starts and stops, as (sample, starts).
            let mut runs: Vec<(i64, bool)> = Vec::new();
            let mut now = 0;
            let to = at_step(60.0);
            while now < to {
                now += [1, 20, 700, 3000, 9000][random(5) as usize] + random(300) as i64;
                if round % 2 == 0 && !held.is_empty() && random(2) == 0 {
                    // A latch: every key let go, and others pressed, on one sample.
                    for note in held.drain(..) {
                        events.push((now, note_off(note)));
                    }
                    for note in [43 + random(6) as u8, 50 + random(6) as u8] {
                        held.push(note);
                        events.push((now, note_on(note)));
                    }
                    continue;
                }
                let note = 43 + random(12) as u8;
                if held.contains(&note) {
                    held.retain(|&n| n != note);
                    events.push((now, note_off(note)));
                    if held.is_empty() {
                        // Well before the next press: a real stop.
                        runs.push((now, false));
                        now += 100;
                    }
                } else {
                    if held.is_empty() {
                        runs.push((now, true));
                    }
                    held.push(note);
                    events.push((now, note_on(note)));
                }
            }
            let mut sounding: Vec<u8> = Vec::new();
            let mut last_on = Vec::new();
            let sent = sent_events(&mut plugin, to, &events);
            for (i, &(at, on, note)) in sent.iter().enumerate() {
                let &(start, running) = runs.iter().rev().find(|r| r.0 <= at).unwrap();
                if on {
                    assert!(running && !sounding.contains(&note));
                    let late = (at - start) % at_step(2.0);
                    assert!(late <= slack, "round {round}: {late} after its step");
                    // Again only if the key came right after the step, in the next block.
                    if late == 0 {
                        last_on.clear();
                    }
                    last_on.push(note);
                    assert!(last_on.len() <= 6, "round {round}, at {at}: {last_on:?}");
                    sounding.push(note);
                } else {
                    assert!(sounding.contains(&note));
                    sounding.retain(|&n| n != note);
                }
                // All of the sample's events in: what sounds is one key's chord, or some of it.
                if sent.get(i + 1).is_none_or(|next| next.0 > at) {
                    let one_key = (0..=127u8).any(|key| {
                        let chord = [key, key + 4, key + 7];
                        sounding.iter().all(|n| chord.contains(n))
                    });
                    assert!(one_key, "round {round}, at {at}: {sounding:?}");
                    chords += (sounding.len() == 3) as usize;
                }
            }
        }
        assert!(chords > 1000, "the chords play: {chords}");
    }

    /// Fingers never land on the same sample: the first one's key counts, as step 1 is in it.
    #[test]
    fn keys_pressed_together_start_in_the_first_ones_key() {
        for late in [1, 20, 60, 400, 1848, 2398] {
            let mut plugin = one_row_synth();
            let events = [
                (0, note_on(50)),
                (late, note_on(48)),
                (late + 1, note_on(52)),
                // The first one let go: the last of the others.
                (at_step(2.5), note_off(50)),
            ];
            let notes = sent_notes(&mut plugin, at_step(4.5), &events);
            assert_eq!(notes, [50, 50, 50, 52, 52], "late {late}");
        }
        // On the same sample (a clip) and after the chord, the last one counts.
        let mut plugin = one_row_synth();
        let events = [(0, note_on(50)), (0, note_on(48)), (2400, note_on(52))];
        let notes = sent_notes(&mut plugin, at_step(1.5), &events);
        assert_eq!(notes, [48, 52]);
    }

    /// Drums: every key plays the same, so a change of key cuts nothing.
    #[test]
    fn a_note_moved_to_a_new_key_keeps_its_pan() {
        let mut plugin = one_row_synth();
        let slot = plugin.params.pattern.slot(0);
        slot.set_row_steps(NUM_ROWS - 1, 0b11);
        for step in 0..2 {
            slot.set_step_pan(NUM_ROWS - 1, step, 60);
        }
        // Step 2 goes out at the end of a block, and the new key comes at the start of the next.
        let events = [(112, note_on(48)), (6149, note_on(50))];
        let mut sent = Vec::new();
        for start in (0..9000).step_by(BLOCK as usize) {
            let input: Vec<_> = events
                .iter()
                .filter(|(at, _)| (start..start + BLOCK as i64).contains(at))
                .map(|&(at, e)| with_timing(e, (at - start) as u32))
                .collect();
            let transport = BlockTransport {
                playing: false,
                pos_beats: None,
                tempo: Some(TEMPO),
                loop_range: None,
            };
            plugin.run_block(transport, BLOCK, &input, &mut |e| {
                sent.push(with_timing(e, start as u32 + e.timing()))
            });
        }
        let ons: Vec<_> = sent
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, NoteEvent::NoteOn { .. }))
            .map(|(i, e)| (e.timing(), sent[i + 1]))
            .collect();
        assert_eq!(
            ons.iter().map(|on| on.0).collect::<Vec<_>>(),
            [112, 6112, 6144]
        );
        for (_, next) in ons {
            assert!(
                matches!(next, NoteEvent::PolyPan { pan, .. } if pan == 0.6),
                "{next:?}"
            );
        }
    }

    #[test]
    fn a_new_key_cuts_nothing_when_the_notes_stay_the_same() {
        let mut plugin = note_mode();
        plugin.params.pattern.slot(0).set_row_steps(0, 1);
        plugin.params.pattern.slot(0).set_step_gate(0, 0, 800);
        let events = [
            (0, note_on(48)),
            (3000, note_on(50)),
            (at_step(4.0), note_off(50)),
        ];
        let sent = sent_events(&mut plugin, at_step(12.0), &events);
        assert_eq!(sent, [(0, true, 36), (8 * STEP, false, 36)]);
    }

    /// The notes sent (not through [`run`], which reads them as rows), stopped.
    fn sent_notes(plugin: &mut Drumany, to: i64, events: &[(i64, NoteEvent<()>)]) -> Vec<u8> {
        let mut notes = Vec::new();
        let mut start = 0;
        while start < to {
            let len = BLOCK.min((to - start) as u64);
            let input: Vec<_> = events
                .iter()
                .filter(|(at, _)| (start..start + len as i64).contains(at))
                .map(|&(at, e)| with_timing(e, (at - start) as u32))
                .collect();
            let transport = BlockTransport {
                playing: false,
                pos_beats: None,
                tempo: Some(TEMPO),
                loop_range: None,
            };
            plugin.run_block(transport, len, &input, &mut |e| match e {
                NoteEvent::NoteOn { note, .. } => {
                    notes.push(note);
                }
                NoteEvent::NoteOff { note, .. } => {
                    assert!(
                        notes.contains(&note),
                        "NoteOff for a note never sent: {note}"
                    );
                }
                _ => {}
            });
            start += len as i64;
        }
        notes
    }

    #[test]
    fn in_synth_mode_the_trigger_transposes_from_the_root() {
        let mut plugin = note_mode();
        let pattern = &plugin.params.pattern;
        pattern.set_synth(true);
        pattern.set_scale(48, crate::synth::Scale::Major);
        // Only the root's row (the last) plays.
        pattern.slot(0).set_row_steps(0, 0);
        pattern.slot(0).set_row_steps(NUM_ROWS - 1, u32::MAX);
        let events = [
            (0, note_on(48)),
            (at_step(2.0), note_on(50)),
            (at_step(4.0), note_off(50)),
            (at_step(6.0), note_on(41)),
        ];
        let notes = sent_notes(&mut plugin, at_step(8.0), &events);
        assert_eq!(notes, [48, 48, 50, 50, 48, 48, 41, 41]);
        // Off the keyboard: not played, rather than wrong.
        let mut plugin = note_mode();
        let pattern = &plugin.params.pattern;
        pattern.set_synth(true);
        pattern.slot(0).set_row_steps(0, u32::MAX);
        pattern.slot(0).set_row_steps(NUM_ROWS - 1, u32::MAX);
        let notes = sent_notes(&mut plugin, at_step(2.0), &[(0, note_on(120))]);
        assert_eq!(notes, [120, 120]);

        // Drum mode: every key plays the same.
        let mut plugin = note_mode();
        let notes = sent_notes(&mut plugin, at_step(2.0), &[(0, note_on(60))]);
        assert_eq!(notes, [36, 36]);
        // And the other modes are never transposed, also after it.
        plugin.params.pattern.set_synth(true);
        sent_notes(&mut plugin, at_step(1.0), &[(0, note_on(60))]);
        plugin.params.pattern.set_play_mode(PlayMode::Free);
        plugin.test_run = true;
        let top = plugin.params.pattern.notes()[0];
        assert_eq!(sent_notes(&mut plugin, at_step(2.0), &[]), [top, top]);
    }

    #[test]
    fn hold_plays_on_after_the_key_is_let_go() {
        let mut plugin = one_row_synth();
        plugin.test_hold = true;
        // Nothing starts by itself.
        assert!(stopped(&mut plugin, 0.0, 2.0).is_empty());
        assert_eq!(plugin.params.pattern.running(), Running::Stopped);

        let events = [
            (0, note_on(48)),
            (at_step(0.5), note_off(48)),
            // A new key: in time, from the next step.
            (at_step(3.4), note_on(50)),
            (at_step(3.6), note_off(50)),
            // Two keys held, let go in any order: the last one pressed still counts.
            (at_step(5.2), note_on(52)),
            (at_step(5.7), note_on(53)),
            (at_step(6.2), note_off(53)),
            (at_step(7.2), note_off(52)),
            // The same key again changes nothing.
            (at_step(8.5), note_on(53)),
            (at_step(8.6), note_off(53)),
        ];
        let on: Vec<(i64, u8)> = sent_events(&mut plugin, at_step(10.0), &events)
            .iter()
            .filter(|e| e.1)
            .map(|e| (e.0, e.2))
            .collect();
        let keys = [48, 48, 48, 48, 50, 50, 53, 53, 53, 53];
        let expected: Vec<_> = (0..10).map(|i| (at_step(i as f64), keys[i])).collect();
        assert_eq!(on, expected);
        assert_eq!(plugin.params.pattern.running(), Running::Own);

        // Off: what sounds ends, and it stops. The next key starts from step 1.
        plugin.test_hold = false;
        let sent = sent_events(&mut plugin, at_step(4.0), &[]);
        assert!(sent.iter().all(|e| !e.1 && e.0 == 0), "{sent:?}");
        assert_eq!(plugin.params.pattern.running(), Running::Stopped);
        let sent = sent_events(&mut plugin, 1000, &[(300, note_on(55))]);
        assert_eq!(sent[0], (300, true, 55));
    }

    #[test]
    fn hold_off_plays_on_while_a_key_is_held() {
        let mut plugin = note_mode();
        plugin.test_hold = true;
        let events = [
            (0, note_on(48)),
            (at_step(1.0), note_on(50)),
            (at_step(2.0), note_off(50)),
        ];
        run(&mut plugin, 0, at_step(3.0), false, &events);
        plugin.test_hold = false;
        let off = [(at_step(5.5), note_off(48))];
        let out = run(&mut plugin, at_step(3.0), at_step(8.0), false, &off);
        assert_eq!(steps(&played(&out)), [3, 4, 5]);
        // Hold on while a key is held keeps that one. Another play mode forgets it.
        let mut plugin = note_mode();
        run(&mut plugin, 0, at_step(1.0), false, &[(0, note_on(48))]);
        plugin.test_hold = true;
        let off = [(at_step(1.5), note_off(48))];
        let out = run(&mut plugin, at_step(1.0), at_step(4.0), false, &off);
        assert_eq!(steps(&played(&out)), [1, 2, 3]);
        plugin.params.pattern.set_play_mode(PlayMode::Free);
        assert!(stopped(&mut plugin, 4.0, 6.0).is_empty());
        plugin.params.pattern.set_play_mode(PlayMode::Note);
        assert!(stopped(&mut plugin, 6.0, 9.0).is_empty());
    }

    /// A latch before Drumany as well: off and on at once is a change of key, as without Hold.
    #[test]
    fn hold_and_a_latch_before_it_go_together() {
        for at in [1000, at_step(2.5)] {
            let mut plugin = one_row_synth();
            plugin.test_hold = true;
            let events = [(0, note_on(48)), (at, note_off(48)), (at, note_on(50))];
            let notes = sent_notes(&mut plugin, at_step(4.5), &events);
            let old = if at == 1000 { 1 } else { 3 };
            let expected: Vec<u8> = (0..5).map(|i| if i < old { 48 } else { 50 }).collect();
            assert_eq!(notes, expected);
        }
    }

    /// One row of synth mode with Sync on.
    fn synced() -> Drumany {
        let plugin = one_row_synth();
        plugin.params.pattern.set_note_sync(true);
        plugin
    }

    /// Every NoteOn and NoteOff, as (sample, on, note), while the host plays from `pos` (its sample
    /// 0), looping `range` (in samples of its position) if there is one.
    fn sent_playing(
        plugin: &mut Drumany,
        pos: i64,
        to: i64,
        range: Option<(i64, i64)>,
        events: &[(i64, NoteEvent<()>)],
    ) -> Vec<(i64, bool, u8)> {
        let beat = |sample: i64| sample as f64 / (4 * STEP) as f64;
        let mut sent = Vec::new();
        let (mut start, mut pos) = (0, pos);
        while start < to {
            let len = (BLOCK as i64).min(to - start);
            let input: Vec<_> = events
                .iter()
                .filter(|(at, _)| (start..start + len).contains(at))
                .map(|&(at, e)| with_timing(e, (at - start) as u32))
                .collect();
            let transport = BlockTransport {
                playing: true,
                pos_beats: Some(beat(pos)),
                tempo: Some(TEMPO),
                loop_range: range.map(|(a, b)| (beat(a), beat(b))),
            };
            plugin.run_block(transport, len as u64, &input, &mut |e| match e {
                NoteEvent::NoteOn { note, .. } => {
                    sent.push((start + e.timing() as i64, true, note))
                }
                NoteEvent::NoteOff { note, .. } => {
                    sent.push((start + e.timing() as i64, false, note))
                }
                _ => {}
            });
            start += len;
            pos += len;
            if let Some((a, b)) = range.filter(|&(_, b)| pos >= b) {
                pos += a - b;
            }
        }
        assert!(sent.windows(2).all(|w| w[0].0 <= w[1].0), "out of order");
        sent
    }

    fn ons(sent: &[(i64, bool, u8)]) -> Vec<(i64, u8)> {
        sent.iter().filter(|e| e.1).map(|e| (e.0, e.2)).collect()
    }

    /// The first key starts on the host's grid: at once if it is up to 30 ms late for a step,
    /// otherwise at the next one. The rest of the steps are on the grid either way.
    #[test]
    fn sync_starts_on_the_hosts_grid() {
        // The host's position at sample 0, not on a step.
        for pos in [0, 2000, 17 * STEP + 333] {
            let grid = |i: i64| i * STEP - pos % STEP;
            for after in [1, 48, 700, 1400, 1500, 3000, 5000, 5999, 6000] {
                let mut plugin = synced();
                let key = grid(3) + after;
                let sent = sent_playing(&mut plugin, pos, grid(8), None, &[(key, note_on(50))]);
                let (first, rest) = if after <= 1440 {
                    (key, 4)
                } else {
                    (grid(4), 5)
                };
                let mut expected = vec![(first, 50)];
                expected.extend((rest..8).map(|i| (grid(i), 50)));
                assert_eq!(ons(&sent), expected, "{pos}, {after}");
            }
        }
        // The pattern starts from step 1 there, wherever the host is in its bar.
        let mut plugin = synced();
        plugin.params.pattern.slot(0).set_row_steps(NUM_ROWS - 1, 1);
        let sent = sent_playing(&mut plugin, 0, at_step(30.0), None, &[(4000, note_on(48))]);
        assert_eq!(ons(&sent), [(STEP, 48), (17 * STEP, 48)]);
    }

    /// While the first key waits the last one pressed counts, and one only tapped gets its step.
    #[test]
    fn sync_plays_what_was_pressed_while_it_waited() {
        let keys = [
            (2000, note_on(48)),
            (2500, note_on(50)),
            (3000, note_on(52)),
            (3500, note_off(52)),
        ];
        let sent = sent_playing(&mut synced(), 0, at_step(2.5), None, &keys);
        assert_eq!(ons(&sent), [(STEP, 50), (2 * STEP, 50)]);

        let keys = [(2000, note_on(52)), (3500, note_off(52))];
        let mut plugin = synced();
        let sent = sent_playing(&mut plugin, 0, at_step(4.0), None, &keys);
        assert_eq!(sent, [(STEP, true, 52), (STEP + STEP * 9 / 10, false, 52)]);
        assert_eq!(plugin.params.pattern.running(), Running::Stopped);
        // With Hold it goes on.
        let mut plugin = synced();
        plugin.test_hold = true;
        let sent = sent_playing(&mut plugin, 0, at_step(3.5), None, &keys);
        assert_eq!(ons(&sent), [(STEP, 52), (2 * STEP, 52), (3 * STEP, 52)]);
    }

    /// The last key let go: the step that plays has its whole length, and no other follows. A long
    /// note ends where the next step would be.
    #[test]
    fn sync_lets_the_last_step_ring_out() {
        for playing in [true, false] {
            for after in [1, 240, 3000, 5900] {
                for (gate, length) in [(50, STEP / 2), (90, STEP * 9 / 10), (400, STEP)] {
                    let mut plugin = synced();
                    let slot = plugin.params.pattern.slot(0);
                    for step in 0..NUM_STEPS {
                        slot.set_step_gate(NUM_ROWS - 1, step, gate);
                    }
                    let keys = [(0, note_on(48)), (2 * STEP + after, note_off(48))];
                    let sent = if playing {
                        sent_playing(&mut plugin, 0, at_step(6.0), None, &keys)
                    } else {
                        sent_events(&mut plugin, at_step(6.0), &keys)
                    };
                    let last = &sent[sent.len() - 2..];
                    assert_eq!(
                        last,
                        [(2 * STEP, true, 48), (2 * STEP + length, false, 48)],
                        "{playing}, {after}, {gate}"
                    );
                    assert_eq!(plugin.params.pattern.running(), Running::Stopped);
                }
            }
        }
    }

    /// Melodies, the keys a little early or late and the old one let go before or after: every
    /// step once, all on the grid.
    #[test]
    fn sync_keeps_loosely_played_melodies_on_the_grid() {
        let mut seed = 7u64;
        let mut random = move |below: i64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as i64 % below
        };
        for round in 0..200 {
            let mut plugin = synced();
            plugin.test_hold = round % 5 == 4;
            let slot = plugin.params.pattern.slot(0);
            for step in 0..NUM_STEPS {
                slot.set_step_gate(NUM_ROWS - 1, step, [50, 90, 100][random(3) as usize]);
            }
            let mut events = Vec::new();
            for i in 1..12 {
                let beat = i * 4 * STEP;
                let key = 48 + (i % 5) as u8;
                events.push((beat + random(4000) - 2000, note_on(key)));
                events.push((beat + 4 * STEP + random(4000) - 2500, note_off(key)));
            }
            events.sort_by_key(|e| e.0);
            let sent = sent_playing(&mut plugin, 0, at_step(52.0), None, &events);
            let on = ons(&sent);
            assert!(on.len() > 30, "{round}");
            let mut last = -1;
            for &(at, _) in &on {
                let late = at % STEP;
                assert!(late <= 1440, "{round}: {late} after a step");
                assert!(at / STEP > last, "{round}: step {last} twice");
                // Only a first key is late, never a step of a pattern that plays.
                if late > 0 {
                    assert!(events.iter().any(|e| e.0 == at), "{round}: {at}");
                }
                last = at / STEP;
            }
            if !plugin.test_hold {
                assert_eq!(sent.len(), 2 * on.len(), "every note ends");
            }
        }
    }

    /// Let go just after a step and the next key right after: the step isn't played twice.
    #[test]
    fn sync_never_plays_a_grid_step_twice() {
        let step = 4 * STEP;
        let keys = [
            (0, note_on(48)),
            (step + 200, note_off(48)),
            (step + 900, note_on(50)),
        ];
        let sent = sent_playing(&mut synced(), 0, at_step(6.5), None, &keys);
        let after: Vec<_> = ons(&sent).into_iter().filter(|e| e.0 >= step).collect();
        assert_eq!(after, [(step, 48), (5 * STEP, 50), (6 * STEP, 50)]);
        // Let go just before it: the new key is the first on it.
        let keys = [
            (0, note_on(48)),
            (step - 200, note_off(48)),
            (step + 900, note_on(50)),
        ];
        let sent = sent_playing(&mut synced(), 0, at_step(5.5), None, &keys);
        let after: Vec<_> = ons(&sent).into_iter().filter(|e| e.0 >= step).collect();
        assert_eq!(after, [(step + 900, 50), (5 * STEP, 50)]);
    }

    /// Round a loop the steps go on evenly. A loop that isn't whole steps long, and a jump, move
    /// them onto the grid again.
    #[test]
    fn sync_follows_the_host_round_a_loop() {
        let keys = [(100, note_on(48))];
        let range = Some((4 * STEP, 20 * STEP));
        let sent = sent_playing(&mut synced(), 4 * STEP, at_step(70.0), range, &keys);
        let mut expected = vec![(100, 48)];
        expected.extend((1..70).map(|i| (i * STEP, 48)));
        assert_eq!(ons(&sent), expected);

        // Ten and a third steps long.
        let length = 10 * STEP + 2000;
        let sent = sent_playing(&mut synced(), 0, 6 * length, Some((0, length)), &keys);
        let late = |at: i64| (at % length) % STEP;
        // (The host tells where it is once a block.)
        assert!(ons(&sent)[1..].iter().all(|e| late(e.0) <= BLOCK as i64));
        let count = ons(&sent).len() as i64;
        assert!((6 * 10..=6 * 11).contains(&count), "{count}");
    }

    /// The steps that swing are the host's, not every other from where the pattern started.
    #[test]
    fn sync_swings_with_the_host() {
        // The same steps, started on each of the host's.
        let swung = |sample: i64| {
            let step = (sample + 100).div_euclid(STEP);
            step % 2 * 2000
        };
        for start in 0..4 {
            let mut plugin = synced();
            Arc::get_mut(&mut plugin.params).unwrap().swing = swing_param(66.666_67);
            let key = start * STEP + 2100;
            let sent = sent_playing(&mut plugin, 0, at_step(12.0), None, &[(key, note_on(48))]);
            for (at, _) in &ons(&sent)[1..] {
                assert!(((at % STEP) - swung(*at)).abs() <= 1, "{start}: {at}");
            }
            assert!(ons(&sent).len() >= 8);
        }
    }

    /// Stopped, there is no grid: the key starts the pattern on its sample. Off, or with drums,
    /// Sync changes nothing. The host starting moves the steps onto its grid.
    #[test]
    fn sync_needs_a_host_that_plays_and_synth_mode() {
        let keys = [(1777, note_on(48)), (30000, note_on(50))];
        let free = sent_events(&mut one_row_synth(), at_step(9.0), &keys);
        assert_eq!(sent_events(&mut synced(), at_step(9.0), &keys), free);
        for sync in [false, true] {
            let drums = || {
                let plugin = note_mode();
                plugin.params.pattern.set_note_sync(sync);
                plugin
            };
            let sent = sent_playing(&mut drums(), 0, at_step(4.0), None, &keys);
            assert_eq!(ons(&sent)[..2], [(1777, 36), (1777 + STEP, 36)]);
        }
        let mut plugin = synced();
        sent_events(&mut plugin, 6400, &[(1777, note_on(48))]);
        let sent = sent_playing(&mut plugin, 0, at_step(6.0), None, &[]);
        assert!(ons(&sent).iter().all(|e| e.0 % STEP == 0), "{sent:?}");
        assert!(ons(&sent).len() >= 5);
        // Turned off in the middle of it all nothing hangs.
        let mut plugin = synced();
        sent_playing(
            &mut plugin,
            100,
            512,
            None,
            &[(0, note_on(48)), (300, note_off(48))],
        );
        plugin.params.pattern.set_note_sync(false);
        assert!(ons(&sent_playing(&mut plugin, 612, at_step(4.0), None, &[])).is_empty());
    }

    #[test]
    fn pattern_notes_and_the_reset_note_never_trigger() {
        // MIDI control off: the notes for A–H do nothing, and pass like any other.
        let mut plugin = note_mode();
        plugin.params.pattern.set_midi_base_note(36);
        let events: Vec<_> = (36..44).map(|n| (n as i64 * 100, note_on(n))).collect();
        let out = run(&mut plugin, 0, at_step(4.0), false, &events);
        assert_eq!(out.len(), 8);
        assert!(out.iter().all(|(_, o)| matches!(o, Out::Thru(_))));
        // The notes right around them do trigger.
        for note in [35, 44] {
            let mut plugin = note_mode();
            plugin.params.pattern.set_midi_base_note(36);
            let out = run(&mut plugin, 0, 100, false, &[(0, note_on(note))]);
            assert_eq!(out, [(0, Out::Played(0, 0))]);
        }

        // With MIDI control: B chosen before the trigger, C while it plays, at the next bar. The
        // steps go on, nothing stops or starts over.
        let mut plugin = note_mode();
        let pattern = &plugin.params.pattern;
        pattern.set_midi_control(true);
        pattern.set_midi_latch(true);
        pattern.set_reset_note(Some(8));
        let events = [
            (at_step(0.5), note_on(1)),
            (at_step(0.7), note_off(1)),
            (at_step(0.8), note_on(8)),
            (at_step(2.0), note_on(48)),
            (at_step(6.5), note_on(2)),
            (at_step(6.7), note_off(2)),
            (at_step(20.5), note_on(8)),
        ];
        let notes = played(&run(&mut plugin, 0, at_step(24.0), false, &events));
        assert_eq!((notes[0], notes[15]), ((2.0, 1, 0), (17.0, 1, 15)));
        assert_eq!((notes[16], notes[18]), ((18.0, 2, 0), (20.0, 2, 2)));
        // The reset note resets while a trigger plays.
        assert_eq!(notes[19], (21.0, 2, 0));
    }

    #[test]
    fn a_gate_pattern_note_stays_held_between_triggers() {
        let mut plugin = note_mode();
        plugin.params.pattern.set_midi_control(true);
        let events = [
            (0, note_on(3)),
            (at_step(1.0), note_on(48)),
            (at_step(2.5), note_off(48)),
            (at_step(4.0), note_on(48)),
            (at_step(5.5), note_off(48)),
            (at_step(6.0), note_off(3)),
            (at_step(7.0), note_on(48)),
        ];
        let notes = played(&run(&mut plugin, 0, at_step(9.0), false, &events));
        let expected = [(1.0, 3, 0), (2.0, 3, 1), (4.0, 3, 0), (5.0, 3, 1)];
        assert_eq!(notes, expected);
    }

    #[test]
    fn no_trigger_is_stuck_after_the_settings_change() {
        // The pattern notes move onto a held trigger: letting it go still stops.
        let mut plugin = note_mode();
        run(&mut plugin, 0, at_step(1.0), false, &[(0, note_on(48))]);
        plugin.params.pattern.set_midi_base_note(44);
        let out = run(
            &mut plugin,
            at_step(1.0),
            at_step(4.0),
            false,
            &[(at_step(2.5), note_off(48))],
        );
        assert_eq!(steps(&played(&out)), [1, 2]);
        // A note let in before the mode was chosen is let out.
        let mut plugin = setup();
        run(&mut plugin, 0, 1000, false, &[(0, note_on(60))]);
        plugin.params.pattern.set_play_mode(PlayMode::Note);
        let out = run(&mut plugin, 1000, 2000, false, &[(1500, note_off(60))]);
        assert!(matches!(out[..], [(1500, Out::Thru(_))]));
        // Switched off, or another mode, while held: quiet after.
        for bypass in [true, false] {
            let mut plugin = note_mode();
            run(&mut plugin, 0, at_step(1.0), false, &[(0, note_on(48))]);
            if bypass {
                plugin.test_bypass = true;
            } else {
                plugin.params.pattern.set_play_mode(PlayMode::Free);
            }
            run(&mut plugin, at_step(1.0), at_step(2.0), false, &[]);
            plugin.test_bypass = false;
            plugin.params.pattern.set_play_mode(PlayMode::Note);
            assert!(stopped(&mut plugin, 2.0, 5.0).is_empty(), "{bypass}");
            assert_eq!(plugin.params.pattern.running(), Running::Stopped);
        }
    }

    #[test]
    fn a_saved_project_never_loads_running_or_resetting() {
        use nih_plug::wrapper::state::ParamValue;
        let mut state = PluginState {
            version: String::new(),
            params: ["run", "reset", "bypass"]
                .map(|id| (id.to_owned(), ParamValue::Bool(true)))
                .into(),
            fields: Default::default(),
        };
        Drumany::filter_state(&mut state);
        let on = |id: &str| matches!(state.params[id], ParamValue::Bool(true));
        assert!(!on("run") && !on("reset") && on("bypass"));
    }

    #[test]
    fn without_midi_control_it_plays_as_before_and_notes_pass() {
        let mut plugin = setup();
        let out = run(
            &mut plugin,
            0,
            at_step(20.0),
            true,
            &[(at_step(3.5), note_on(0))],
        );
        let notes = played(&out);
        assert_eq!(notes.len(), 20);
        for (step, &(at, p, index)) in notes.iter().enumerate() {
            assert_eq!((at, p, index), (step as f64, 0, step % 16));
        }
        // MIDI control is off: note 0 is just a note, passed on at its sample.
        let thru: Vec<i64> = out
            .iter()
            .filter(|(_, o)| matches!(o, Out::Thru(NoteEvent::NoteOn { note: 0, .. })))
            .map(|&(at, _)| at)
            .collect();
        assert_eq!(thru, [at_step(3.5)]);
    }

    #[test]
    fn gate_plays_while_held_and_goes_quiet_at_the_bar() {
        let mut plugin = setup();
        plugin.params.pattern.set_midi_control(true);
        // Nothing held: quiet. B pressed at step 5 → B from bar 2 (step 16), its step 0.
        // Released at step 40 → quiet from step 48, with a NoteOff there.
        let events = [(at_step(5.0), note_on(1)), (at_step(40.2), note_off(1))];
        let out = run(&mut plugin, 0, at_step(60.0), true, &events);
        let notes = played(&out);
        assert_eq!(notes.first(), Some(&(16.0, 1, 0)));
        assert_eq!(notes[1], (17.0, 1, 1));
        assert_eq!(notes.last(), Some(&(47.0, 1, 15)));
        assert_eq!(notes.len(), 32);
        let last_off = out
            .iter()
            .filter(|(_, o)| *o == Out::Off)
            .map(|&(at, _)| at)
            .max()
            .unwrap();
        assert!(last_off <= at_step(48.0));
        assert!(plugin.params.pattern.is_silent());
        // Control notes are not passed on.
        assert!(!out.iter().any(|(_, o)| matches!(o, Out::Thru(_))));
    }

    #[test]
    fn gate_last_pressed_wins_and_falls_back_to_the_other_held_note() {
        let mut plugin = setup();
        plugin.params.pattern.set_midi_control(true);
        let events = [
            (at_step(1.0), note_on(2)),   // C from 16
            (at_step(20.0), note_on(4)),  // E from 32
            (at_step(40.0), note_off(4)), // back to C from 48
        ];
        let notes = played(&run(&mut plugin, 0, at_step(50.0), true, &events));
        let at = |step: f64| notes.iter().find(|n| n.0 == step).map(|n| (n.1, n.2));
        assert_eq!(at(15.0), None);
        assert_eq!(at(16.0), Some((2, 0)));
        assert_eq!(at(31.0), Some((2, 15)));
        assert_eq!(at(32.0), Some((4, 0)));
        assert_eq!(at(47.0), Some((4, 15)));
        assert_eq!(at(48.0), Some((2, 0)));
    }

    #[test]
    fn a_note_on_or_just_before_the_bar_start_counts_for_it() {
        for early in [0.0, 0.5, 0.02] {
            let mut plugin = setup();
            plugin.params.pattern.set_midi_control(true);
            plugin.params.pattern.set_midi_latch(true);
            let events = [(at_step(32.0 - early), note_on(6))];
            let notes = played(&run(&mut plugin, 0, at_step(36.0), true, &events));
            let first = notes.iter().find(|n| n.1 == 6).copied();
            assert_eq!(first, Some((32.0, 6, 0)), "{early} steps early");
            assert_eq!(notes.iter().find(|n| n.0 == 31.0), Some(&(31.0, 0, 15)));
        }
        // Just after: the next bar.
        let mut plugin = setup();
        plugin.params.pattern.set_midi_control(true);
        plugin.params.pattern.set_midi_latch(true);
        let notes = played(&run(
            &mut plugin,
            0,
            at_step(50.0),
            true,
            &[(at_step(32.1), note_on(6))],
        ));
        assert_eq!(notes.iter().find(|n| n.1 == 6).copied(), Some((48.0, 6, 0)));
    }

    #[test]
    fn latch_switches_on_note_on_and_ignores_note_off() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_midi_control(true);
        pattern.set_midi_latch(true);
        let events = [(at_step(3.0), note_on(3)), (at_step(4.0), note_off(3))];
        let notes = played(&run(&mut plugin, 0, at_step(40.0), true, &events));
        // A until the bar, then D from its step 0, on and on.
        assert_eq!(notes[15], (15.0, 0, 15));
        assert_eq!(notes[16], (16.0, 3, 0));
        assert_eq!(notes[39], (39.0, 3, 7));
        assert_eq!(notes.len(), 40);
    }

    #[test]
    fn step_quantize_switches_at_the_next_sixteenth() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_midi_control(true);
        pattern.set_midi_latch(true);
        pattern.set_midi_quantize(Quantize::Step);
        let events = [(at_step(5.3), note_on(2)), (at_step(9.0 - 0.5), note_on(5))];
        let notes = played(&run(&mut plugin, 0, at_step(12.0), true, &events));
        assert_eq!(notes[5], (5.0, 0, 5));
        assert_eq!(notes[6], (6.0, 2, 0));
        assert_eq!(notes[8], (8.0, 2, 2));
        assert_eq!(notes[9], (9.0, 5, 0)); // a 1/32 early: that step
    }

    #[test]
    fn direct_switches_on_the_sample() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_midi_control(true);
        pattern.set_midi_latch(true);
        pattern.set_midi_quantize(Quantize::Direct);
        let events = [(at_step(5.25), note_on(7)), (at_step(10.0), note_on(1))];
        let notes = played(&run(&mut plugin, 0, at_step(12.0), true, &events));
        assert_eq!(notes[5], (5.0, 0, 5));
        // H's step 0 right at the note, its step 1 at the next sixteenth.
        assert_eq!(notes[6], (5.25, 7, 0));
        assert_eq!(notes[7], (6.0, 7, 1));
        // On a step: that step is B's step 0.
        assert_eq!(notes[11], (10.0, 1, 0));
        assert_eq!(notes[12], (11.0, 1, 1));
    }

    #[test]
    fn direct_gate_release_silences_with_note_offs_on_the_sample() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_midi_control(true);
        pattern.set_midi_quantize(Quantize::Direct);
        let events = [(at_step(2.0), note_on(1)), (at_step(4.5), note_off(1))];
        let out = run(&mut plugin, 0, at_step(10.0), true, &events);
        let notes = played(&out);
        assert_eq!(notes, [(2.0, 1, 0), (3.0, 1, 1), (4.0, 1, 2)]);
        // Step 4's note (0.9 steps long) is cut at 4.5.
        assert_eq!(out.last(), Some(&(at_step(4.5), Out::Off)));
    }

    #[test]
    fn other_notes_pass_unchanged_unless_switched_off() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_midi_control(true);
        pattern.set_midi_base_note(36);
        // 36 is pattern A's control note now; 60 and 35 are ordinary notes.
        let events = [
            (at_step(1.5), note_on(60)),
            (at_step(1.5), note_on(36)),
            (at_step(2.25), note_off(60)),
            (at_step(3.0), note_on(35)),
        ];
        let out = run(&mut plugin, 0, at_step(4.0), true, &events);
        let thru: Vec<(i64, NoteEvent<()>)> = out
            .iter()
            .filter_map(|&(at, o)| match o {
                Out::Thru(e) => Some((at, e)),
                _ => None,
            })
            .collect();
        let notes: Vec<(i64, u8)> = thru
            .iter()
            .map(|(at, e)| match *e {
                NoteEvent::NoteOn { note, .. } | NoteEvent::NoteOff { note, .. } => (*at, note),
                _ => (*at, 255),
            })
            .collect();
        assert_eq!(
            notes,
            [(at_step(1.5), 60), (at_step(2.25), 60), (at_step(3.0), 35)]
        );
        assert!(matches!(thru[0].1, NoteEvent::NoteOn { velocity, .. } if velocity == 0.8));

        // "Pass through" off: nothing passes, also while stopped.
        let mut plugin = setup();
        plugin.params.pattern.set_midi_thru(false);
        let out = run(
            &mut plugin,
            0,
            at_step(4.0),
            false,
            &[(at_step(1.0), note_on(60))],
        );
        assert!(out.is_empty());
        let mut plugin = setup();
        let out = run(
            &mut plugin,
            0,
            at_step(4.0),
            false,
            &[(at_step(1.0), note_on(60))],
        );
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn stop_forgets_held_notes() {
        let mut plugin = setup();
        plugin.params.pattern.set_midi_control(true);
        let held = [(at_step(1.0), note_on(2))];
        let notes = played(&run(&mut plugin, 0, at_step(20.0), true, &held));
        assert_eq!(notes[0], (16.0, 2, 0));
        // Stop (the note is still held on the keyboard), then play again: quiet.
        run(&mut plugin, at_step(20.0), at_step(21.0), false, &[]);
        let notes = played(&run(&mut plugin, 0, at_step(40.0), true, &[]));
        assert!(notes.is_empty());
        assert!(plugin.params.pattern.is_silent());

        // Latch keeps its pattern across a stop.
        let mut plugin = setup();
        plugin.params.pattern.set_midi_control(true);
        plugin.params.pattern.set_midi_latch(true);
        run(
            &mut plugin,
            0,
            at_step(20.0),
            true,
            &[(at_step(1.0), note_on(5))],
        );
        run(&mut plugin, at_step(20.0), at_step(21.0), false, &[]);
        let notes = played(&run(&mut plugin, 0, at_step(4.0), true, &[]));
        assert_eq!(notes[0], (0.0, 5, 0));
    }

    #[test]
    fn a_pattern_picked_while_stopped_starts_with_the_first_bar() {
        let mut plugin = setup();
        plugin.params.pattern.set_midi_control(true);
        let held = [(at_step(0.0), note_on(3))];
        let out = run(&mut plugin, 0, 2000, false, &held);
        assert!(out.is_empty());
        assert_eq!(plugin.params.pattern.playing(), 3);
        // Start mid-bar (step 21): D plays as if it had started at bar 2.
        let notes = played(&run(&mut plugin, at_step(21.0), at_step(24.0), true, &[]));
        assert_eq!(notes[0], (21.0, 3, 5));
    }

    #[test]
    fn a_change_waiting_when_the_host_jumps_happens_at_the_jump() {
        let mut plugin = setup();
        plugin.params.pattern.set_midi_control(true);
        plugin.params.pattern.set_midi_latch(true);
        // Planned for bar start 16, but the host jumps to step 100 first: E from there, in step
        // with the bar.
        let events = [(at_step(2.0), note_on(4))];
        run(&mut plugin, 0, at_step(10.0), true, &events);
        let notes = played(&run(&mut plugin, at_step(100.0), at_step(115.0), true, &[]));
        assert_eq!(notes[0], (100.0, 4, 4));
        assert_eq!(notes[12], (112.0, 4, 0));
    }

    #[test]
    fn clicking_in_the_middle_of_a_clip_plays_its_held_note() {
        for quantize in Quantize::ALL {
            let mut plugin = setup();
            plugin.params.pattern.set_midi_control(true);
            plugin.params.pattern.set_midi_quantize(quantize);
            // A held from the start; the playhead is moved into the clip with B (bars 7–8):
            // the host ends A and sends B's note at the new position.
            run(&mut plugin, 0, at_step(20.0), true, &[(0, note_on(0))]);
            let at = at_step(101.5);
            let events = [(at, note_off(0)), (at, note_on(1))];
            let notes = played(&run(&mut plugin, at, at_step(120.0), true, &events));
            assert_eq!(notes[0], (102.0, 1, 6), "{quantize:?}");
            assert_eq!(notes[10], (112.0, 1, 0), "{quantize:?}");
            // Moved again, with B still held (no new note): B goes on, from there.
            let notes = played(&run(&mut plugin, at_step(40.0), at_step(42.0), true, &[]));
            assert_eq!(notes[0], (40.0, 1, 8), "{quantize:?}");
        }
    }

    /// How a host can give the plugin the moment a loop starts over in the middle of its block.
    #[derive(Clone, Copy, Debug)]
    enum LoopHost {
        /// Two process calls: up to the loop end, then from the loop start.
        SplitsCalls,
        /// One call with the position at the block start (the plugin must find the loop end).
        OneCall,
        /// A transport event at the restart: nih-plug runs the plugin in two parts, the second
        /// one's position too late by the samples before it. Notes on the restart come after the
        /// transport event…
        TransportEvent,
        /// …or before it, landing at the very end of the first part.
        TransportEventNotesFirst,
    }

    type ClipEvent = (i64, bool, NoteEvent<()>);

    /// Bars 1–12 looped `loops` times from a Play at bar 1, with the clip's notes, the way
    /// `host` delivers them. Returns the patterns played, as (song sample, pattern, step).
    fn play_loop(
        plugin: &mut Drumany,
        host: LoopHost,
        loops: i64,
        clip: &[(f64, NoteEvent<()>)],
    ) -> Vec<(i64, usize, usize)> {
        const LOOP_STEPS: i64 = 12 * 16;
        let loop_len = LOOP_STEPS * STEP;
        let total = loops * loop_len;
        // A block size that doesn't fit the loop, so the restart lands inside blocks.
        let block = 441;
        let mut events: Vec<ClipEvent> = (0..loops)
            .flat_map(|i| {
                clip.iter().map(move |&(step, e)| {
                    let on = matches!(e, NoteEvent::NoteOn { .. });
                    (i * loop_len + at_step(step), on, e)
                })
            })
            .filter(|&(at, _, _)| at < total)
            .collect();
        // At a restart the ending note goes first.
        events.sort_by_key(|&(at, on, _)| (at, on));
        let pos_beats = |t: i64| (t % loop_len) as f64 / (STEP * 4) as f64;
        let mut played = Vec::new();
        // One call: `len` samples of song sample `start` on, at `pos`, with `events` timed from
        // `timing_base`.
        let mut call = |plugin: &mut Drumany,
                        playing: bool,
                        (start, pos, len): (i64, f64, i64),
                        events: &[ClipEvent],
                        timing_base: i64| {
            let input: Vec<NoteEvent<()>> = events
                .iter()
                .map(|&(at, _, e)| with_timing(e, (at - timing_base) as u32))
                .collect();
            let transport = BlockTransport {
                playing,
                pos_beats: Some(pos),
                tempo: Some(TEMPO),
                loop_range: Some((0.0, (LOOP_STEPS / 4) as f64)),
            };
            plugin.run_block(transport, len as u64, &input, &mut |e| {
                if let NoteEvent::NoteOn { note, velocity, .. } = e {
                    if !input.contains(&e) {
                        let at = start + e.timing() as i64;
                        let step = (velocity * 127.0).round() as usize - 1;
                        played.push((at, note as usize - 36, step));
                    }
                }
            });
        };
        let in_range = |from: i64, to: i64, and_end: bool| -> Vec<ClipEvent> {
            events
                .iter()
                .filter(|&&(at, _, _)| (from..to).contains(&at) || (and_end && at == to))
                .copied()
                .collect()
        };
        // Stopped first, then Play at bar 1.
        call(plugin, false, (0, 0.0, block), &[], 0);
        let mut t = 0;
        while t < total {
            let len = block.min(total - t);
            let restart = (t / loop_len + 1) * loop_len;
            if restart >= t + len || matches!(host, LoopHost::OneCall) {
                call(
                    plugin,
                    true,
                    (t, pos_beats(t), len),
                    &in_range(t, t + len, false),
                    t,
                );
            } else {
                let k = restart - t;
                let notes_first = matches!(host, LoopHost::TransportEventNotesFirst);
                call(
                    plugin,
                    true,
                    (t, pos_beats(t), k),
                    &in_range(t, restart, notes_first),
                    t,
                );
                let rest: Vec<ClipEvent> = in_range(restart, t + len, false)
                    .into_iter()
                    .filter(|&(at, _, _)| !(notes_first && at == restart))
                    .collect();
                let pos = match host {
                    LoopHost::SplitsCalls => 0.0,
                    _ => k as f64 / (STEP * 4) as f64,
                };
                call(plugin, true, (restart, pos, len - k), &rest, restart);
            }
            t += len;
        }
        played
    }

    /// C-2 in bars 1–4, C#-2 in bars 5–8, D-2 in bars 9–12: A, B, C.
    fn loop_clip() -> Vec<(f64, NoteEvent<()>)> {
        (0..3u8)
            .flat_map(|p| {
                let start = p as f64 * 64.0;
                [(start, note_on(p)), (start + 64.0, note_off(p))]
            })
            .collect()
    }

    #[test]
    fn a_loop_ending_inside_a_block_starts_over_on_its_sample() {
        // A 6-step loop, the host giving one call per block with the position at its start:
        // after the loop end come steps 0, 1, … again, on time.
        let mut plugin = setup();
        let loop_len = 6 * STEP;
        let mut played = Vec::new();
        let mut t = 0;
        while t < 3 * loop_len {
            let len = 441.min(3 * loop_len - t);
            let transport = BlockTransport {
                playing: true,
                pos_beats: Some((t % loop_len) as f64 / (STEP * 4) as f64),
                tempo: Some(TEMPO),
                loop_range: Some((0.0, 1.5)),
            };
            plugin.run_block(transport, len as u64, &[], &mut |e| {
                if let NoteEvent::NoteOn { velocity, .. } = e {
                    played.push((t + e.timing() as i64, (velocity * 127.0).round() as i64 - 1));
                }
            });
            t += len;
        }
        let expected: Vec<(i64, i64)> = (0..18).map(|i| (i * STEP, i % 6)).collect();
        assert_eq!(played, expected);
    }

    #[test]
    fn a_looped_clip_plays_every_bar_every_time_round() {
        let hosts = [
            LoopHost::SplitsCalls,
            LoopHost::OneCall,
            LoopHost::TransportEvent,
            LoopHost::TransportEventNotesFirst,
        ];
        for quantize in Quantize::ALL {
            for host in hosts {
                let mut plugin = setup();
                plugin.params.pattern.set_midi_control(true);
                plugin.params.pattern.set_midi_quantize(quantize);
                let played = play_loop(&mut plugin, host, 3, &loop_clip());
                let expected: Vec<(i64, usize, usize)> = (0..3 * 192)
                    .map(|step| {
                        (
                            step * STEP,
                            (step % 192 / 64) as usize,
                            (step % 16) as usize,
                        )
                    })
                    .collect();
                assert_eq!(played, expected, "{quantize:?}, {host:?}");
            }
        }
    }

    #[test]
    fn midi_control_pauses_auto_advance() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_auto_advance(true);
        pattern.slot(0).set_bars(1);
        pattern.slot(1).set_in_chain(true);
        pattern.slot(1).set_bars(1);
        pattern.set_midi_control(true);
        pattern.set_midi_latch(true);
        let notes = played(&run(&mut plugin, 0, at_step(40.0), true, &[]));
        assert!(notes.iter().all(|n| n.1 == 0));
    }

    // --- Rate ---------------------------------------------------------------------------------

    /// Rate index of 1/16.
    const RATE_1: i32 = rate::DEFAULT_RATE;

    /// The index of the Rate with this label ("1/32T").
    fn note(label: &str) -> i32 {
        rate::parse(label).unwrap_or_else(|| panic!("no Rate {label}"))
    }
    /// Rate index → steps per sixteenth.
    fn steps_per_sixteenth(index: i32) -> f64 {
        rate::steps_per_bar(index) as f64 / 16.0
    }

    /// Set Rate as automation would, between two blocks.
    fn set_rate(plugin: &mut Drumany, index: i32) {
        Arc::get_mut(&mut plugin.params).unwrap().rate = rate_param(index);
    }

    fn set_swing(plugin: &mut Drumany, percent: f32) {
        Arc::get_mut(&mut plugin.params).unwrap().swing = swing_param(percent);
    }

    /// Where song sample `at` is, in sixteenths, rounded to a sample's worth.
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() * STEP as f64 <= 1.0
    }

    fn assert_notes(notes: &[(f64, usize, usize)], expected: &[(f64, usize, usize)], what: &str) {
        assert_eq!(notes.len(), expected.len(), "{what}: {notes:?}");
        for (n, e) in notes.iter().zip(expected) {
            assert!(
                close(n.0, e.0) && (n.1, n.2) == (e.1, e.2),
                "{what}: got {n:?}, want {e:?}"
            );
        }
    }

    #[test]
    fn every_rate_counts_steps_from_the_bar_start() {
        for index in 0..rate::RATES as i32 {
            let r = steps_per_sixteenth(index);
            let mut plugin = setup();
            set_rate(&mut plugin, index);
            let out = run(&mut plugin, 0, at_step(32.0), true, &[]);
            // Two bars: 32 × Rate steps, each 1/Rate sixteenths long, from the song start.
            let expected: Vec<_> = (0..(32.0 * r) as usize)
                .map(|k| (k as f64 / r, 0, k % 16))
                .collect();
            assert_notes(&played(&out), &expected, rate::label(index));
            // The note is 0.9 of a step long.
            let first_off = out.iter().find(|(_, o)| *o == Out::Off).unwrap().0;
            assert!(
                close(first_off as f64 / STEP as f64, 0.9 / r),
                "{}",
                rate::label(index)
            );

            // Started mid-bar: the steps still lie on the bar's grid, where they would have been.
            let mut plugin = setup();
            set_rate(&mut plugin, index);
            let from = 21.3;
            let out = run(&mut plugin, at_step(from), at_step(48.0), true, &[]);
            let first = (from * r).ceil() as usize;
            let expected: Vec<_> = (first..(48.0 * r) as usize)
                .map(|k| (k as f64 / r, 0, k % 16))
                .collect();
            assert_notes(&played(&out), &expected, rate::label(index));
        }
    }

    #[test]
    fn a_rate_change_takes_effect_at_the_next_bar_start() {
        let mut plugin = setup();
        // Bar 1 (sixteenth 16) starts inside a block, so the change lands mid-block.
        assert_ne!(at_step(16.0) % BLOCK as i64, 0);
        let mut notes = played(&run(&mut plugin, 0, at_step(6.5), true, &[]));
        set_rate(&mut plugin, note("1/8")); // turned in the middle of bar 0
        notes.extend(played(&run(
            &mut plugin,
            at_step(6.5),
            at_step(48.0),
            true,
            &[],
        )));
        // Bar 0 at 1/16, then eighths from bar 1 on. The step count runs on: step 16 is the
        // first eighth, so the pattern goes on from its step 0.
        let mut expected: Vec<_> = (0..16).map(|k| (k as f64, 0, k)).collect();
        expected.extend((0..16).map(|j| (16.0 + 2.0 * j as f64, 0, j)));
        assert_notes(&notes, &expected, "1/16 → 1/8");

        // And back up mid-bar: 1/32 from the bar after.
        let mut plugin = setup();
        set_rate(&mut plugin, note("1/8"));
        let mut notes = played(&run(&mut plugin, 0, at_step(20.0), true, &[]));
        set_rate(&mut plugin, note("1/32"));
        notes.extend(played(&run(
            &mut plugin,
            at_step(20.0),
            at_step(40.0),
            true,
            &[],
        )));
        let mut expected: Vec<_> = (0..16).map(|k| (2.0 * k as f64, 0, k % 16)).collect();
        expected.extend((0..16).map(|j| (32.0 + j as f64 / 2.0, 0, j)));
        assert_notes(&notes, &expected, "1/8 → 1/32");
    }

    #[test]
    fn swing_follows_the_steps_at_half_triplet_and_double_rate() {
        // 75 %: every odd step half a step late.
        for (index, r) in [
            (note("1/8"), 0.5),
            (note("1/16T"), 1.5),
            (note("1/32"), 2.0),
        ] {
            let mut plugin = setup();
            set_rate(&mut plugin, index);
            set_swing(&mut plugin, 75.0);
            let out = run(&mut plugin, 0, at_step(16.0), true, &[]);
            let expected: Vec<_> = (0..(16.0 * r) as usize)
                .map(|k| {
                    let late = if k % 2 == 1 { 0.5 } else { 0.0 };
                    ((k as f64 + late) / r, 0, k % 16)
                })
                .collect();
            assert_notes(&played(&out), &expected, rate::label(index));
        }
    }

    #[test]
    fn a_jump_at_rate_3_lands_where_continuous_play_would() {
        let mut plugin = setup();
        set_rate(&mut plugin, note("1/32T"));
        let continuous = played(&run(&mut plugin, 0, at_step(80.0), true, &[]));
        for jump in [37.2, 16.0, 70.9, 3.0] {
            let mut plugin = setup();
            set_rate(&mut plugin, note("1/32T"));
            run(&mut plugin, 0, at_step(10.0), true, &[]);
            let after_jump = played(&run(&mut plugin, at_step(jump), at_step(80.0), true, &[]));
            let expected: Vec<_> = continuous
                .iter()
                .copied()
                .filter(|&(at, _, _)| at >= jump - 1e-9)
                .collect();
            assert_notes(&after_jump, &expected, &format!("jump to {jump}"));
        }
        // Also when Rate was changed during play: after a jump the position is as if the Rate had
        // been 1/32T all along.
        let mut plugin = setup();
        run(&mut plugin, 0, at_step(20.0), true, &[]);
        set_rate(&mut plugin, note("1/32T"));
        run(&mut plugin, at_step(20.0), at_step(60.0), true, &[]);
        let after_jump = played(&run(&mut plugin, at_step(37.2), at_step(80.0), true, &[]));
        let expected: Vec<_> = continuous
            .iter()
            .copied()
            .filter(|&(at, _, _)| at >= 37.2)
            .collect();
        assert_notes(&after_jump, &expected, "after a change");
    }

    #[test]
    fn a_loop_at_rate_3_restarts_on_the_grid() {
        let mut plugin = setup();
        set_rate(&mut plugin, note("1/32T"));
        // Loop bars 1–2 (sixteenths 16–48), blocks that don't fit it.
        let mut notes = Vec::new();
        let (loop_start, loop_end) = (16.0, 48.0);
        let mut pos = loop_start * STEP as f64;
        for _ in 0..3 * 32 * STEP as usize / 441 {
            let transport = BlockTransport {
                playing: true,
                pos_beats: Some(pos / (STEP * 4) as f64),
                tempo: Some(TEMPO),
                loop_range: Some((loop_start / 4.0, loop_end / 4.0)),
            };
            let start = pos;
            plugin.run_block(transport, 441, &[], &mut |e| {
                if let NoteEvent::NoteOn { velocity, .. } = e {
                    let mut at = start + e.timing() as f64;
                    if at >= loop_end * STEP as f64 {
                        at -= (loop_end - loop_start) * STEP as f64;
                    }
                    notes.push((at / STEP as f64, (velocity * 127.0).round() as usize - 1));
                }
            });
            pos += 441.0;
            if pos >= loop_end * STEP as f64 {
                pos -= (loop_end - loop_start) * STEP as f64;
            }
        }
        // Every time round: 96 steps a third of a sixteenth apart, from step 48 (index 0).
        for (n, &(at, index)) in notes.iter().enumerate() {
            let k = n % 96;
            assert!(close(at, loop_start + k as f64 / 3.0), "note {n} at {at}");
            assert_eq!(index, (48 + k) % 16, "note {n}");
        }
        assert!(notes.len() >= 2 * 96);
    }

    #[test]
    fn patterns_still_change_on_host_bars() {
        // Auto-Advance A (1 bar) → B (1 bar) at 1/8: each host bar is 8 steps of one pattern.
        let mut plugin = setup();
        set_rate(&mut plugin, note("1/8"));
        let pattern = &plugin.params.pattern;
        pattern.set_auto_advance(true);
        pattern.slot(0).set_bars(1);
        pattern.slot(1).set_in_chain(true);
        pattern.slot(1).set_bars(1);
        let notes = played(&run(&mut plugin, 0, at_step(48.0), true, &[]));
        let mut expected = Vec::new();
        for bar in 0..3 {
            let p = bar % 2;
            expected.extend((0..8).map(|j| (16.0 * bar as f64 + 2.0 * j as f64, p, j)));
        }
        assert_notes(&notes, &expected, "Auto-Advance at 1/8");

        // MIDI control, Bar, at 1/32: B pressed at sixteenth 5 starts at host bar 1.
        let mut plugin = setup();
        set_rate(&mut plugin, note("1/32"));
        plugin.params.pattern.set_midi_control(true);
        let notes = played(&run(
            &mut plugin,
            0,
            at_step(24.0),
            true,
            &[(at_step(5.0), note_on(1))],
        ));
        let expected: Vec<_> = (0..16).map(|j| (16.0 + j as f64 / 2.0, 1, j)).collect();
        assert_notes(&notes, &expected, "MIDI control at 1/32");
    }

    /// Pattern A, every step, bar by bar with these steps per bar: (sixteenth, A, A's step).
    /// The step count runs on unbroken from bar to bar.
    fn bars_at(steps_per_bar: &[i64]) -> Vec<(f64, usize, usize)> {
        let mut step = 0;
        let mut notes = Vec::new();
        for (bar, &spb) in steps_per_bar.iter().enumerate() {
            for j in 0..spb {
                notes.push((
                    16.0 * bar as f64 + j as f64 * 16.0 / spb as f64,
                    0,
                    step % 16,
                ));
                step += 1;
            }
        }
        notes
    }

    /// Play from the song start to `to` (sixteenths) with Rate changes `(sample, Rate index)`,
    /// each arriving as automation would: between two host blocks.
    fn play_with_rate_changes(to: f64, changes: &[(i64, i32)]) -> Vec<(f64, usize, usize)> {
        let mut plugin = setup();
        let mut notes = Vec::new();
        let mut at = 0;
        for &(sample, rate) in changes {
            notes.extend(played(&run(&mut plugin, at, sample, true, &[])));
            set_rate(&mut plugin, rate);
            at = sample;
        }
        notes.extend(played(&run(&mut plugin, at, at_step(to), true, &[])));
        notes
    }

    #[test]
    fn a_rate_change_on_or_just_around_a_bar_start_counts_from_that_bar() {
        let bar_1 = at_step(16.0);
        // 1/16 → 1/32 from bar 1, whether it comes on the bar start, a sample after, a 1/32 before
        // or just under a 1/32 after.
        for (what, sample) in [
            ("on the bar start", bar_1),
            ("1 sample after", bar_1 + 1),
            ("a little before", bar_1 - STEP / 4),
            ("just before", bar_1 - 1),
            ("a 1/32 before", bar_1 - STEP / 2),
            ("0.4 sixteenths after", bar_1 + STEP * 2 / 5),
            ("a 1/32 after", bar_1 + STEP / 2),
        ] {
            let notes = play_with_rate_changes(48.0, &[(sample, note("1/32"))]);
            assert_notes(&notes, &bars_at(&[16, 32, 32]), what);
        }
        // Down again (1/32 → 1/16), late by 0.4 sixteenths: bar 1 is at 1× from its start.
        let notes =
            play_with_rate_changes(48.0, &[(0, note("1/32")), (bar_1 + STEP * 2 / 5, RATE_1)]);
        assert_notes(&notes, &bars_at(&[32, 16, 16]), "1/32 → 1/16, late");
        // Later than a 1/32: from the next bar start, as before.
        let notes = play_with_rate_changes(48.0, &[(bar_1 + STEP * 3 / 5, note("1/32"))]);
        assert_notes(&notes, &bars_at(&[16, 16, 32]), "0.6 sixteenths after");
    }

    #[test]
    fn a_modulator_switching_rate_every_other_bar_keeps_every_bar_exact() {
        // Like Bitwig's Steps on Rate: 1/16, 1/32, 1/16, 1/32 …, its value landing a little late or a
        // little early around each bar start, mid-block.
        let changes: Vec<(i64, i32)> = (1..8)
            .map(|bar| {
                let jitter = if bar % 2 == 1 { 37 } else { -211 };
                let rate = if bar % 2 == 1 { note("1/32") } else { RATE_1 };
                (at_step(16.0 * bar as f64) + jitter, rate)
            })
            .collect();
        let notes = play_with_rate_changes(128.0, &changes);
        assert_notes(
            &notes,
            &bars_at(&[16, 32, 16, 32, 16, 32, 16, 32]),
            "every other bar",
        );
    }

    #[test]
    fn a_pattern_with_its_own_rate_switches_rate_with_the_pattern_under_midi_control() {
        let mut plugin = setup();
        // B plays at 2× whatever the Rate parameter (1×) says.
        plugin.params.pattern.slot(1).set_rate(Some(note("1/32")));
        plugin.params.pattern.set_midi_control(true);
        plugin.params.pattern.set_midi_latch(true);
        // A in bar 0; B pressed in bar 0 → bar 1; A pressed in bar 1 → bar 2.
        let events = [(at_step(5.0), note_on(1)), (at_step(20.0), note_on(0))];
        let notes = played(&run(&mut plugin, 0, at_step(48.0), true, &events));
        let mut expected: Vec<_> = (0..16).map(|k| (k as f64, 0, k)).collect();
        expected.extend((0..32).map(|j| (16.0 + j as f64 / 2.0, 1, j % 16)));
        expected.extend((0..16).map(|k| (32.0 + k as f64, 0, k)));
        assert_notes(&notes, &expected, "A 1/16, B 1/32, A 1/16");
    }

    /// Auto-Advance A (1×, 1 bar) → B (own 3×, 1 bar) → A …: (sixteenth, pattern, step).
    fn chain_with_rates() -> Drumany {
        let plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_auto_advance(true);
        pattern.slot(0).set_bars(1);
        pattern.slot(1).set_in_chain(true);
        pattern.slot(1).set_bars(1);
        pattern.slot(1).set_rate(Some(note("1/32T")));
        plugin
    }

    fn chain_with_rates_expected(to_bar: usize) -> Vec<(f64, usize, usize)> {
        (0..to_bar)
            .flat_map(|bar| {
                let (p, spb) = if bar % 2 == 0 { (0, 16) } else { (1, 48) };
                (0..spb).map(move |j| (16.0 * bar as f64 + j as f64 * 16.0 / spb as f64, p, j % 16))
            })
            .collect()
    }

    #[test]
    fn patterns_with_their_own_rate_land_right_after_a_jump_or_loop() {
        let continuous = played(&run(&mut chain_with_rates(), 0, at_step(96.0), true, &[]));
        let expected = chain_with_rates_expected(6);
        assert_notes(&continuous, &expected, "continuous");
        for jump in [21.3, 40.0, 55.9, 16.0, 3.2] {
            let mut plugin = chain_with_rates();
            run(&mut plugin, 0, at_step(70.0), true, &[]);
            let after = played(&run(&mut plugin, at_step(jump), at_step(96.0), true, &[]));
            let want: Vec<_> = expected
                .iter()
                .copied()
                .filter(|&(at, _, _)| at >= jump - 1e-9)
                .collect();
            assert_notes(&after, &want, &format!("jump to {jump}"));
        }

        // Loop bars 1–2 (B at 3×, then A at 1×), blocks that don't fit it: the same each time.
        let mut plugin = chain_with_rates();
        let (loop_start, loop_end) = (16.0, 48.0);
        let mut pos = loop_start * STEP as f64;
        let mut notes = Vec::new();
        for _ in 0..3 * 32 * STEP as usize / 441 {
            let transport = BlockTransport {
                playing: true,
                pos_beats: Some(pos / (STEP * 4) as f64),
                tempo: Some(TEMPO),
                loop_range: Some((loop_start / 4.0, loop_end / 4.0)),
            };
            let start = pos;
            plugin.run_block(transport, 441, &[], &mut |e| {
                if let NoteEvent::NoteOn { note, velocity, .. } = e {
                    let mut at = start + e.timing() as f64;
                    if at >= loop_end * STEP as f64 {
                        at -= (loop_end - loop_start) * STEP as f64;
                    }
                    let index = (velocity * 127.0).round() as usize - 1;
                    notes.push((at / STEP as f64, note as usize - 36, index));
                }
            });
            pos += 441.0;
            if pos >= loop_end * STEP as f64 {
                pos -= (loop_end - loop_start) * STEP as f64;
            }
        }
        let round: Vec<_> = expected
            .iter()
            .copied()
            .filter(|&(at, _, _)| (16.0..48.0).contains(&at))
            .collect();
        assert!(notes.len() >= 2 * round.len());
        for (n, (got, want)) in notes.iter().zip(round.iter().cycle()).enumerate() {
            assert!(
                close(got.0, want.0) && (got.1, got.2) == (want.1, want.2),
                "loop note {n}: got {got:?}, want {want:?}"
            );
        }
    }

    // --- Accent notes -----------------------------------------------------------------------

    /// Every NoteOn and NoteOff from `from` to `to` (song samples), as (sample, on?, note).
    fn raw_notes(plugin: &mut Drumany, from: i64, to: i64) -> Vec<(i64, bool, u8)> {
        let mut result = Vec::new();
        let mut start = from;
        while start < to {
            let len = BLOCK.min((to - start) as u64);
            let transport = BlockTransport {
                playing: true,
                pos_beats: Some(start as f64 / (STEP * 4) as f64),
                tempo: Some(TEMPO),
                loop_range: None,
            };
            plugin.run_block(transport, len, &[], &mut |e| match e {
                NoteEvent::NoteOn { note, timing, .. } => {
                    result.push((start + timing as i64, true, note))
                }
                NoteEvent::NoteOff { note, timing, .. } => {
                    result.push((start + timing as i64, false, note))
                }
                _ => {}
            });
            start += len as i64;
        }
        result
    }

    #[test]
    fn a_row_plays_on_its_channel_and_a_change_mid_note_ends_it_on_the_old_one() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        pattern.set_channel(0, 9);
        // (sample, on?, channel)
        let run = |plugin: &mut Drumany, from: i64, to: i64| {
            let mut events = Vec::new();
            let transport = BlockTransport {
                playing: true,
                pos_beats: Some(from as f64 / (STEP * 4) as f64),
                tempo: Some(TEMPO),
                loop_range: None,
            };
            plugin.run_block(transport, (to - from) as u64, &[], &mut |e| match e {
                NoteEvent::NoteOn {
                    channel, timing, ..
                } => events.push((from + timing as i64, true, channel)),
                NoteEvent::NoteOff {
                    channel, timing, ..
                } => events.push((from + timing as i64, false, channel)),
                _ => {}
            });
            events
        };
        // Block 1 ends while step 0's note sounds; the channel changes before the next block.
        let first = run(&mut plugin, 0, STEP / 2);
        assert_eq!(first, [(0, true, 9)]);
        plugin.params.pattern.set_channel(0, 2);
        let second = run(&mut plugin, STEP / 2, STEP * 2 - STEP / 4);
        let ons: Vec<u8> = second.iter().filter(|e| e.1).map(|e| e.2).collect();
        let offs: Vec<u8> = second.iter().filter(|e| !e.1).map(|e| e.2).collect();
        assert_eq!(
            offs.first(),
            Some(&9),
            "the note from before ends on its channel"
        );
        assert_eq!(ons, [2]);
    }

    /// (NoteOn sample, NoteOff sample) of each note of `note`, in order.
    fn note_spans(events: &[(i64, bool, u8)], note: u8) -> Vec<(i64, i64)> {
        let mut spans = Vec::new();
        let mut on = None;
        for &(at, is_on, _) in events.iter().filter(|e| e.2 == note) {
            if is_on {
                assert_eq!(on, None, "a note on at {at} over another");
                on = Some(at);
            } else {
                spans.push((on.take().expect("an off after an on"), at));
            }
        }
        spans
    }

    #[test]
    fn a_steps_gate_sets_its_note_length_and_a_long_note_ends_just_before_the_next_hit() {
        let mut plugin = setup();
        let a = plugin.params.pattern.slot(0);
        a.set_row_steps(0, 1 << 0 | 1 << 2 | 1 << 4 | 1 << 6 | 1 << 8);
        a.set_step_gate(0, 0, 45); // 45 % of a step
        a.set_step_gate(0, 4, 800); // 8 steps, but step 6 comes first
        a.set_ratchet(0, 6, 2);
        a.set_step_gate(0, 6, 50); // half of each half step
        a.set_step_gate(0, 8, 250); // 2.5 steps, nothing in the way
        let events = raw_notes(&mut plugin, 0, at_step(16.0));
        let spans = note_spans(&events, 36);
        assert_eq!(
            spans,
            [
                (0, at_step(0.45)),
                // No gate of its own: 90 %, as always.
                (at_step(2.0), at_step(2.9)),
                // Reaches step 6: ends right on it, before its NoteOn.
                (at_step(4.0), at_step(6.0)),
                (at_step(6.0), at_step(6.25)),
                (at_step(6.5), at_step(6.75)),
                (at_step(8.0), at_step(10.5)),
            ]
        );
        let at_6: Vec<bool> = events
            .iter()
            .filter(|e| e.0 == at_step(6.0))
            .map(|e| e.1)
            .collect();
        assert_eq!(at_6, [false, true], "the NoteOff first, then the NoteOn");
    }

    #[test]
    fn in_synth_mode_every_row_plays_its_scale_note_and_accent_notes_are_left_out() {
        let mut plugin = setup();
        let pattern = &plugin.params.pattern;
        let a = pattern.slot(0);
        a.clear();
        a.set_step(0, 0, true);
        a.set_step(5, 2, true);
        a.set_accent(0, true);
        pattern.set_accent_note(0, Some(99));
        pattern.set_name(5, "");
        pattern.set_synth(true);
        pattern.set_scale(48, synth::Scale::Major);
        let ons: Vec<u8> = raw_notes(&mut plugin, 0, at_step(4.0))
            .into_iter()
            .filter(|e| e.1)
            .map(|e| e.2)
            .collect();
        let notes = synth::row_notes(48, synth::Scale::Major);
        // Row 0's own note on its accent step (not 99), and the nameless row 5 plays too.
        assert_eq!(ons, [notes[0], notes[5]]);
    }

    #[test]
    fn the_gate_knob_scales_every_notes_length() {
        let mut plugin = setup();
        Arc::get_mut(&mut plugin.params).unwrap().gate = gate_param(45.0);
        let a = plugin.params.pattern.slot(0);
        a.set_row_steps(0, 1 << 0 | 1 << 4);
        a.set_step_gate(0, 4, 200);
        let spans = note_spans(&raw_notes(&mut plugin, 0, at_step(8.0)), 36);
        // The default (90 %) at half: 45 %; 200 % at half: 100 %.
        assert_eq!(spans, [(0, at_step(0.45)), (at_step(4.0), at_step(5.0))]);
    }

    #[test]
    fn swing_and_rate_stretch_the_gate_like_the_step_and_humanize_leaves_it() {
        // 75 % swing: the even step lasts 1.5 steps, the odd one 0.5.
        let mut plugin = setup();
        set_swing(&mut plugin, 75.0);
        let a = plugin.params.pattern.slot(0);
        a.set_row_steps(0, 0b11);
        a.set_step_gate(0, 0, 50);
        a.set_step_gate(0, 1, 50);
        let spans = note_spans(&raw_notes(&mut plugin, 0, at_step(4.0)), 36);
        assert_eq!(spans, [(0, at_step(0.75)), (at_step(1.5), at_step(1.75))]);

        // At 1/32 a step is half as long, and so is the note.
        let mut plugin = setup();
        let a = plugin.params.pattern.slot(0);
        a.set_rate(crate::rate::parse("1/32"));
        a.set_row_steps(0, 1);
        a.set_step_gate(0, 0, 200);
        let spans = note_spans(&raw_notes(&mut plugin, 0, at_step(4.0)), 36);
        assert_eq!(spans[0], (0, at_step(1.0)));

        // Humanize moves the hit, not its length.
        let mut plugin = setup();
        Arc::get_mut(&mut plugin.params).unwrap().humanize = FloatParam::new(
            "Humanize",
            100.0,
            FloatRange::Linear {
                min: 0.0,
                max: 100.0,
            },
        );
        let a = plugin.params.pattern.slot(0);
        a.set_row_steps(0, 1 << 2 | 1 << 6);
        a.set_step_gate(0, 2, 30);
        a.set_step_gate(0, 6, 30);
        let spans = note_spans(&raw_notes(&mut plugin, 0, at_step(12.0)), 36);
        assert_eq!(spans.len(), 2);
        for (on, off) in spans {
            assert!(((off - on) - at_step(0.3)).abs() <= 1, "{on}–{off}");
        }
    }

    #[test]
    fn a_row_plays_its_accent_note_on_accent_steps_and_ratchets_and_ends_it() {
        let mut plugin = setup();
        let a = plugin.params.pattern.slot(0);
        a.set_accent(0, true);
        a.set_accent(4, true);
        a.set_ratchet(0, 4, 3);
        a.set_ratchet(0, 5, 2);
        plugin.params.pattern.set_accent_note(0, Some(60));

        let events = raw_notes(&mut plugin, 0, at_step(8.0));
        let ons: Vec<u8> = events.iter().filter(|e| e.1).map(|e| e.2).collect();
        // Steps 0–7: accent, 3 plain, the accent step's 3 hits, 2 hits, 2 plain.
        assert_eq!(ons, [60, 36, 36, 36, 60, 60, 60, 36, 36, 36, 36]);
        // Every NoteOff is for the note that was sounding.
        let mut sounding = None;
        for &(at, on, note) in &events {
            if on {
                assert_eq!(sounding, None, "a note on at {at} over another");
                sounding = Some(note);
            } else {
                assert_eq!(sounding.take(), Some(note), "note off at {at}");
            }
        }

        // Without an accent note, an accent step plays the row's own note, as before.
        let mut plugin = setup();
        plugin.params.pattern.slot(0).set_accent(0, true);
        let events = raw_notes(&mut plugin, 0, at_step(2.0));
        assert!(events.iter().filter(|e| e.1).all(|e| e.2 == 36));
    }

    #[test]
    fn ghost_notes_use_the_rows_own_note_even_on_accent_steps() {
        let mut plugin = setup();
        Arc::get_mut(&mut plugin.params).unwrap().chaos = FloatParam::new(
            "Chaos",
            100.0,
            FloatRange::Linear {
                min: 0.0,
                max: 100.0,
            },
        );
        let pattern = &plugin.params.pattern;
        for step in 0..16 {
            pattern.slot(0).set_accent(step, true);
        }
        // Row 1 (Snare) has no steps in A: anything it plays is a ghost note.
        pattern.set_accent_note(1, Some(70));
        let events = raw_notes(&mut plugin, 0, at_step(64.0));
        let ghosts: Vec<u8> = events
            .iter()
            .filter(|e| e.1 && e.2 != 36)
            .map(|e| e.2)
            .collect();
        assert!(!ghosts.is_empty());
        // Snare (37) and HH Closed (38) ghosts; never the Snare's accent note.
        assert!(ghosts.contains(&37) && !ghosts.contains(&70), "{ghosts:?}");
    }

    #[test]
    fn a_row_accent_accents_like_the_accent_lane_on_that_row_only() {
        let mut plugin = setup();
        let a = plugin.params.pattern.slot(0);
        a.set_accent(0, true);
        a.set_row_accent(0, 3, true);
        // On row 1 (not playing in A) a row accent on step 5 changes nothing for row 0.
        a.set_row_accent(1, 5, true);
        a.set_step(1, 5, false);
        let notes = played(&run(&mut plugin, 0, at_step(8.0), true, &[]));
        // Velocity Accent (127) on the accent-lane step and the row-accented one; the step's
        // own velocity (step + 1) elsewhere.
        let velocities: Vec<usize> = notes.iter().map(|n| n.2 + 1).collect();
        assert_eq!(velocities, [127, 2, 3, 127, 5, 6, 7, 8]);

        // The accent note plays on row-accented steps.
        let mut plugin = setup();
        plugin.params.pattern.set_accent_note(0, Some(60));
        plugin.params.pattern.slot(0).set_row_accent(0, 2, true);
        let ons: Vec<u8> = raw_notes(&mut plugin, 0, at_step(4.0))
            .iter()
            .filter(|e| e.1)
            .map(|e| e.2)
            .collect();
        assert_eq!(ons, [36, 36, 60, 36]);
    }

    #[test]
    fn chaos_never_skips_a_row_accented_step() {
        let mut plugin = setup();
        Arc::get_mut(&mut plugin.params).unwrap().chaos = FloatParam::new(
            "Chaos",
            100.0,
            FloatRange::Linear {
                min: 0.0,
                max: 100.0,
            },
        );
        for step in 0..16 {
            plugin.params.pattern.slot(0).set_row_accent(0, step, true);
        }
        let kicks = played(&run(&mut plugin, 0, at_step(64.0), true, &[]))
            .iter()
            .filter(|n| n.1 == 0)
            .count();
        assert_eq!(kicks, 64);
    }

    // --- Row lengths ------------------------------------------------------------------------

    /// Pattern A only, rows 0–3 on every step (velocity = row step + 1), rows 1–3 with their
    /// own lengths 3, 5 and 20. Row 0 follows A's 16.
    fn polymeter() -> Drumany {
        let plugin = setup();
        let a = plugin.params.pattern.slot(0);
        for row in 0..4 {
            a.set_row_steps(row, u32::MAX);
            for step in 0..NUM_STEPS {
                a.set_step_velocity(row, step, step as u8 + 1);
            }
        }
        for (row, length) in [(1, 3), (2, 5), (3, 20)] {
            a.set_row_length(row, length);
        }
        plugin
    }

    const POLY_LENGTHS: [i64; 4] = [16, 3, 5, 20];

    /// Every step from `from` to `to` (sixteenths): (step, row, row step) for rows 0–3, as
    /// steps since the song start mod each row's length.
    fn poly_expected(from: i64, to: i64) -> Vec<(f64, usize, usize)> {
        (from..to)
            .flat_map(|k| {
                (0..4).map(move |row| (k as f64, row, k.rem_euclid(POLY_LENGTHS[row]) as usize))
            })
            .collect()
    }

    /// (step, row, row step), sorted the same way as [`poly_expected`].
    fn poly_played(out: &[(i64, Out)]) -> Vec<(f64, usize, usize)> {
        let mut notes = played(out);
        notes.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        notes
    }

    #[test]
    fn rows_of_their_own_length_drift_apart_and_meet_again() {
        let mut plugin = polymeter();
        // 15 bars: 16, 3, 5 and 20 all line up again at step 240.
        let out = run(&mut plugin, 0, at_step(241.0), true, &[]);
        let notes = poly_played(&out);
        assert_notes(&notes, &poly_expected(0, 241), "four lengths");
        let at_240: Vec<_> = notes.iter().filter(|n| n.0 == 240.0).map(|n| n.2).collect();
        assert_eq!(at_240, [0, 0, 0, 0]);
        // Row 3 (20 steps) is longer than A (16): it runs on over A's end.
        assert!(notes.contains(&(17.0, 3, 17)));

        // Length caps every row: at 4, row 3 (20) and row 0 (16) play 4, row 2 (5) plays 4.
        let mut plugin = polymeter();
        Arc::get_mut(&mut plugin.params).unwrap().length = IntParam::new(
            "Length",
            4,
            IntRange::Linear {
                min: 1,
                max: NUM_STEPS as i32,
            },
        );
        let notes = poly_played(&run(&mut plugin, 0, at_step(12.0), true, &[]));
        for &(at, row, index) in &notes {
            let length = POLY_LENGTHS[row].min(4);
            assert_eq!(index as i64, at as i64 % length, "row {row} at {at}");
        }
    }

    #[test]
    fn rows_of_their_own_length_restart_with_a_new_pattern() {
        // A plays 10 steps, then B is queued: from bar 1 B's rows count from its own step 0.
        let mut plugin = polymeter();
        let b = plugin.params.pattern.slot(1);
        b.set_row_steps(1, u32::MAX);
        b.set_row_length(1, 3);
        run(&mut plugin, 0, at_step(10.0), true, &[]);
        plugin.params.pattern.queue(Some(1));
        let notes = poly_played(&run(&mut plugin, at_step(10.0), at_step(24.0), true, &[]));
        let from_bar_1: Vec<_> = notes.iter().filter(|n| n.0 >= 16.0 && n.1 == 1).collect();
        for &&(at, _, index) in &from_bar_1 {
            assert_eq!(index as i64, (at as i64 - 16) % 3);
        }
        assert_eq!(from_bar_1.len(), 8);
    }

    #[test]
    fn a_jump_or_loop_lands_every_row_where_straight_play_would() {
        for jump in [37.0, 16.0, 113.4, 5.0] {
            let mut plugin = polymeter();
            run(&mut plugin, 0, at_step(50.0), true, &[]);
            let notes = poly_played(&run(&mut plugin, at_step(jump), at_step(150.0), true, &[]));
            let first = jump.ceil() as i64;
            assert_notes(
                &notes,
                &poly_expected(first, 150),
                &format!("jump to {jump}"),
            );
        }

        // Loop bars 2–4 (sixteenths 32–80), in blocks that don't fit it: every time round the
        // rows are where straight play has them at bar 2 (32 mod 3 = 2, 32 mod 5 = 2, …).
        let mut plugin = polymeter();
        let (loop_start, loop_end) = (32.0, 80.0);
        let mut pos = loop_start * STEP as f64;
        let mut notes = Vec::new();
        for _ in 0..3 * 48 * STEP as usize / 441 {
            let transport = BlockTransport {
                playing: true,
                pos_beats: Some(pos / (STEP * 4) as f64),
                tempo: Some(TEMPO),
                loop_range: Some((loop_start / 4.0, loop_end / 4.0)),
            };
            let start = pos;
            plugin.run_block(transport, 441, &[], &mut |e| {
                if let NoteEvent::NoteOn { note, velocity, .. } = e {
                    let mut at = start + e.timing() as f64;
                    if at >= loop_end * STEP as f64 {
                        at -= (loop_end - loop_start) * STEP as f64;
                    }
                    let row = note as usize - 36;
                    notes.push((
                        (at / STEP as f64).round(),
                        row,
                        (velocity * 127.0).round() as usize - 1,
                    ));
                }
            });
            pos += 441.0;
            if pos >= loop_end * STEP as f64 {
                pos -= (loop_end - loop_start) * STEP as f64;
            }
        }
        assert!(notes.len() >= 2 * 48 * 4);
        for &(at, row, index) in &notes {
            assert_eq!(
                index as i64,
                at as i64 % POLY_LENGTHS[row],
                "row {row} at {at}"
            );
        }
    }

    #[test]
    fn rate_1_16_is_the_default_and_older_states_get_it() {
        let plugin = setup();
        assert_eq!(plugin.params.rate.value(), RATE_1);
        assert_eq!(rate::label(RATE_1), "1/16");
        // A version 6 state has no Rate: loading it leaves the default.
        let v6 = include_str!("../tests/fixtures/state-version6.json");
        let raw: serde_json::Value = serde_json::from_str(v6).unwrap();
        assert!(raw["params"].get("rate").is_none());
    }

    #[test]
    fn a_rate_parameter_saved_as_a_multiplier_keeps_its_speed() {
        use nih_plug::wrapper::state::ParamValue;
        let load = |json: &str| {
            let mut state: PluginState = serde_json::from_str(json).unwrap();
            Drumany::filter_state(&mut state);
            match state.params.get("rate") {
                Some(ParamValue::I32(index)) => rate::label(*index),
                other => panic!("{other:?}"),
            }
        };
        // Version 11 saved 3× as 4 (¼ ½ 1 2 3): 1/32T today, through 1.5× and note values.
        let v11 = include_str!("../tests/fixtures/state-version11.json");
        assert!(v11.contains(r#""rate": {"#) && v11.contains(r#""i32": 4"#));
        assert_eq!(load(v11), "1/32T");
        // Version 12 and 13 saved 2× as 4 (¼ ½ 1 1.5 2 3): 1/32.
        for version in [12, 13] {
            let saved = v11.replace(
                r#"{\"version\":11,"#,
                &format!(r#"{{\"version\":{version},"#),
            );
            assert_ne!(saved, v11);
            assert_eq!(load(&saved), "1/32", "version {version}");
        }
        // Saved today: left alone (4 is 1/8T).
        let v14 = v11.replace(r#"{\"version\":11,"#, r#"{\"version\":14,"#);
        assert_eq!(load(&v14), "1/8T");
    }

    #[test]
    fn at_1_1_nothing_swings_and_a_bar_of_it_leaves_the_swing_on_the_bar() {
        // 75 % swing at 1/1: one step a bar, on the bar start, never late.
        let mut plugin = setup();
        set_rate(&mut plugin, note("1/1"));
        set_swing(&mut plugin, 75.0);
        let notes = played(&run(&mut plugin, 0, at_step(64.0), true, &[]));
        let expected: Vec<_> = (0..4).map(|k| (16.0 * k as f64, 0, k)).collect();
        assert_notes(&notes, &expected, "1/1");

        // One bar at 1/1 (bar 0), then 1/16: bar 1 starts on step 1, an odd step, and still its
        // second, fourth … sixteenths are the late ones.
        let mut plugin = setup();
        set_rate(&mut plugin, note("1/1"));
        set_swing(&mut plugin, 75.0);
        let mut notes = played(&run(&mut plugin, 0, at_step(8.0), true, &[]));
        set_rate(&mut plugin, RATE_1);
        notes.extend(played(&run(
            &mut plugin,
            at_step(8.0),
            at_step(32.0),
            true,
            &[],
        )));
        let mut expected = vec![(0.0, 0, 0)];
        expected.extend((0..16).map(|k| {
            let late = if k % 2 == 1 { 0.5 } else { 0.0 };
            (16.0 + k as f64 + late, 0, (1 + k) % 16)
        }));
        assert_notes(&notes, &expected, "1/1 → 1/16");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Play `steps` continuously from `from`, returning (pattern, pattern step) per step.
    fn play(pattern: &Pattern, cap: i32, from: i64, steps: i64) -> Vec<(usize, i64)> {
        let (mut current, mut anchor) = (pattern.playing(), 0);
        (from..from + steps)
            .map(|step| {
                (current, anchor) = select_pattern(
                    pattern,
                    step,
                    step == from,
                    current,
                    anchor,
                    &Bars::default(),
                );
                let length = played_length(pattern, current, cap);
                (current, (step - anchor).rem_euclid(length))
            })
            .collect()
    }

    #[test]
    fn one_pattern_plays_exactly_as_before() {
        // Before patterns, step index = global step mod Length. A migrated preset has A's length
        // = the old Length and the cap unchanged.
        for length in [1, 7, 12, 16, 23, 32] {
            let pattern = Pattern::default();
            pattern.slot(0).set_length(length as usize);
            for (step, (p, index)) in (0..).zip(play(&pattern, length, 0, 200)) {
                assert_eq!((p, index), (0, step % length as i64));
            }
            // Started mid-song, too.
            for (step, (p, index)) in (77..).zip(play(&pattern, length, 77, 100)) {
                assert_eq!((p, index), (0, step % length as i64));
            }
        }
    }

    #[test]
    fn length_caps_each_pattern() {
        let pattern = Pattern::default();
        pattern.slot(0).set_length(24);
        pattern.slot(1).set_length(12);
        assert_eq!(played_length(&pattern, 0, 16), 16);
        assert_eq!(played_length(&pattern, 0, 32), 24);
        assert_eq!(played_length(&pattern, 1, 32), 12);
        assert_eq!(played_length(&pattern, 1, 1), 1);
        let steps = play(&pattern, 16, 0, 40);
        assert_eq!(steps[17], (0, 1));
    }

    #[test]
    fn queued_pattern_starts_at_the_next_bar_from_its_step_0() {
        let pattern = Pattern::default();
        pattern.slot(0).set_length(12);
        let (mut current, mut anchor) = (0, 0);
        let mut at = |step: i64| {
            (current, anchor) =
                select_pattern(&pattern, step, false, current, anchor, &Bars::default());
            (current, step - anchor)
        };
        for step in 0..20 {
            at(step);
        }
        pattern.queue(Some(3));
        // Steps 20–31 are still in bar 2: A keeps playing.
        for step in 20..32 {
            assert_eq!(at(step).0, 0, "step {step}");
            assert_eq!(pattern.queued(), Some(3));
        }
        assert_eq!(at(32), (3, 0));
        assert_eq!(at(33), (3, 1));
        assert_eq!(pattern.playing(), 3);
        assert_eq!(pattern.queued(), None);
    }

    #[test]
    fn pattern_chosen_while_stopped_starts_at_the_first_bar_start() {
        let pattern = Pattern::default();
        pattern.set_playing(2);
        let steps = play(&pattern, 32, 40, 30);
        // Started mid-bar (step 40): the old pattern finishes the bar.
        assert_eq!(steps[0], (2, 8));
        let pattern = Pattern::default();
        let (current, anchor) = select_pattern(&pattern, 40, true, 0, 0, &Bars::default());
        assert_eq!((current, anchor), (0, 0));
        pattern.set_playing(2);
        assert_eq!(
            select_pattern(&pattern, 41, false, 0, 0, &Bars::default()),
            (0, 0)
        );
        assert_eq!(
            select_pattern(&pattern, 48, false, 0, 0, &Bars::default()),
            (2, 48)
        );
    }

    #[test]
    fn auto_advance_chain_is_the_same_after_a_jump() {
        let pattern = Pattern::default();
        pattern.set_auto_advance(true);
        pattern.slot(0).set_bars(2);
        pattern.slot(0).set_length(12);
        pattern.slot(1).set_in_chain(true);
        pattern.slot(1).set_bars(1);
        pattern.slot(3).set_in_chain(true);
        pattern.slot(3).set_bars(3);
        pattern.slot(3).set_length(32);
        let continuous = play(&pattern, 32, 0, 16 * 30);
        // A, A, B, D, D, D, A, …
        let bars: Vec<usize> = (0..12).map(|bar| continuous[bar * 16].0).collect();
        assert_eq!(bars, [0, 0, 1, 3, 3, 3, 0, 0, 1, 3, 3, 3]);
        // Each pattern starts from its step 0 at its first bar.
        assert_eq!(continuous[32], (1, 0));
        assert_eq!(continuous[48], (3, 0));
        assert_eq!(continuous[64], (3, 16));
        assert_eq!(continuous[16 + 3], (0, 7)); // A (12 steps) runs on over its 2 bars
                                                // Jump anywhere (a loop or relocate in the host): same pattern and position.
        for jump in [5, 16, 37, 64, 70, 100, 250, 401] {
            for (offset, played) in play(&pattern, 32, jump, 60).into_iter().enumerate() {
                assert_eq!(played, continuous[jump as usize + offset], "jump to {jump}");
            }
        }
    }

    #[test]
    fn auto_advance_ignores_clicks_and_without_a_chain_falls_back() {
        let pattern = Pattern::default();
        pattern.set_auto_advance(true);
        pattern.queue(Some(5));
        // A (4 bars, the whole chain) keeps playing from bar 0; the click isn't queued.
        assert_eq!(
            select_pattern(&pattern, 16, false, 0, 0, &Bars::default()),
            (0, 0)
        );
        assert_eq!(pattern.queued(), None);
        pattern.slot(0).set_in_chain(false);
        pattern.queue(Some(5));
        assert_eq!(
            select_pattern(&pattern, 32, false, 0, 16, &Bars::default()),
            (5, 32)
        );
    }

    #[test]
    fn legacy_length_goes_to_pattern_a() {
        let v4 = include_str!("../tests/fixtures/state-version4.json");
        let raw: serde_json::Value = serde_json::from_str(v4).unwrap();
        let field = raw["fields"]["pattern"].as_str().unwrap();
        let with_length = state::add_legacy_length(field, 7);
        let state: state::PatternState = serde_json::from_str(&with_length).unwrap();
        assert_eq!(state.patterns[0].length, 7);
        assert_eq!(state.patterns[1].length, 16);
        // Not added twice, and never to a version 5 pattern.
        assert_eq!(state::add_legacy_length(&with_length, 9), with_length);
        let v5 = serde_json::to_string(&state).unwrap();
        assert_eq!(state::add_legacy_length(&v5, 9), v5);
    }
}
