//! Rate: how long a pattern step is, as a note value, and the bar grid that follows.
//!
//! The audio thread counts in *steps*: pattern steps, numbered from a fixed point in the song.
//! At 1/16 a step is a sixteenth, at 1/32 a thirty-second, at 1/8 an eighth, at 1/16T a
//! sixteenth triplet, and so on from 1/1 (a whole bar) to 1/32T. Every Rate puts a whole number
//! of steps in a host bar (1, 2, 4, 8, 12, 16, 24, 32, 48), so steps always start on the bar
//! start. Swing counts its off-beats from the bar start (see `trigger_pos` in the plugin), so it
//! is the same in every bar at every Rate; at 1/1 every step starts a bar and nothing swings.
//!
//! [`Bars`] maps host positions to steps: from the bar where Rate last changed, steps run at the
//! current Rate. A Rate change takes effect at a bar start, and the step count runs on unbroken
//! there, so a pattern keeps its place. Pattern changes, Auto-Advance and MIDI control still go
//! by host bars: [`Bars`] says which step a host bar starts on.
//!
//! Until state version 14 Rate was a multiplier of the sixteenth (¼× ½× 1× 1.5× 2× 3×, indexes
//! 0–5): [`index_before_note_values`] turns those into today's indexes at the same speed.

use crate::pattern::STEPS_PER_BAR;

/// The Rate values, slowest first: 1/1, 1/2, 1/4, 1/8, 1/8T, 1/16, 1/16T, 1/32, 1/32T.
pub const RATES: usize = 9;
/// Default Rate (the index of 1/16). Also what older states get, as they have no Rate.
pub const DEFAULT_RATE: i32 = 5;
/// Steps per host bar for each Rate.
const STEPS_PER_HOST_BAR: [i64; RATES] = [1, 2, 4, 8, 12, 16, 24, 32, 48];
const LABELS: [&str; RATES] = [
    "1/1", "1/2", "1/4", "1/8", "1/8T", "1/16", "1/16T", "1/32", "1/32T",
];
/// In the corner of an A–H button, where there is little room.
const SHORT_LABELS: [&str; RATES] = ["1/1", "1/2", "1/4", "1/8", "8T", "16", "16T", "32", "32T"];
/// Today's index of each Rate before state version 14: ¼× ½× 1× 1.5× 2× 3×.
const BEFORE_NOTE_VALUES: [i32; 6] = [2, 3, 5, 6, 7, 8];

/// A Rate index saved before Rates were note values (¼× ½× 1× 1.5× 2× 3× = 0–5), as today's
/// index: the same speed.
pub fn index_before_note_values(old: i32) -> i32 {
    BEFORE_NOTE_VALUES[old.clamp(0, BEFORE_NOTE_VALUES.len() as i32 - 1) as usize]
}

/// A Rate index saved before 1.5× existed (¼ ½ 1 2 3 = 0–4), as the index of the multipliers
/// that followed (¼ ½ 1 1.5 2 3 = 0–5). Older still than [`index_before_note_values`].
pub fn index_before_one_and_a_half(old: i32) -> i32 {
    if old >= 3 {
        old + 1
    } else {
        old
    }
}

/// Steps per host bar at Rate `index` (clamped into range).
pub fn steps_per_bar(index: i32) -> i64 {
    STEPS_PER_HOST_BAR[clamped(index)]
}

fn clamped(index: i32) -> usize {
    index.clamp(0, RATES as i32 - 1) as usize
}

/// "1/1" … "1/32T".
pub fn label(index: i32) -> &'static str {
    LABELS[clamped(index)]
}

/// The short form, for the corner of an A–H button: "1/8", "8T", "16", "16T" ….
pub fn short_label(index: i32) -> &'static str {
    SHORT_LABELS[clamped(index)]
}

/// Rate index from text: a note value ("1/16", "1/8T", "1/8t", or the short "16", "16T"), or a
/// multiplier of the sixteenth as Rate was shown before ("2×", "2x", "0.5x", "1/2x").
pub fn parse(text: &str) -> Option<i32> {
    let text = text.trim();
    let by_steps = |steps: f64| {
        STEPS_PER_HOST_BAR
            .iter()
            .position(|&s| (s as f64 - steps).abs() < 1e-6)
            .map(|i| i as i32)
    };
    let number = |text: &str| -> Option<f64> {
        match text.split_once('/') {
            Some((a, b)) => Some(a.trim().parse::<f64>().ok()? / b.trim().parse::<f64>().ok()?),
            None => text.trim().replace(',', ".").parse().ok(),
        }
    };
    if let Some(multiplier) = text.strip_suffix(['×', 'x', 'X']) {
        return by_steps(number(multiplier)? * STEPS_PER_BAR as f64);
    }
    let upper = text.to_uppercase();
    if let Some(i) = LABELS
        .iter()
        .chain(SHORT_LABELS.iter())
        .position(|label| *label == upper)
    {
        return Some((i % RATES) as i32);
    }
    // A note value: 1/16 is 16 steps to a bar; T makes three in the time of two.
    let (value, triplet) = match upper.strip_suffix('T') {
        Some(value) => (value, true),
        None => (upper.as_str(), false),
    };
    let fraction = number(value)?;
    let steps = if value.contains('/') {
        1.0 / fraction
    } else {
        fraction
    };
    by_steps(if triplet { steps * 1.5 } else { steps })
}

/// The bar grid in steps: host bar `bar` starts on step `step`, and from there every host bar
/// has `steps_per_bar` steps (backwards too, before `bar`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bars {
    pub bar: i64,
    pub step: i64,
    pub steps_per_bar: i64,
}

impl Default for Bars {
    /// Rate 1 from the song start: steps are the host's sixteenths.
    fn default() -> Self {
        Self::new(steps_per_bar(DEFAULT_RATE))
    }
}

impl Bars {
    /// `steps_per_bar` from the song start.
    pub fn new(steps_per_bar: i64) -> Self {
        Self {
            bar: 0,
            step: 0,
            steps_per_bar,
        }
    }

    /// Steps per host sixteenth.
    pub fn rate(&self) -> f64 {
        self.steps_per_bar as f64 / STEPS_PER_BAR as f64
    }

    /// The host bar that step `step` is in.
    pub fn bar_of(&self, step: i64) -> i64 {
        self.bar + (step - self.step).div_euclid(self.steps_per_bar)
    }

    /// The step host bar `bar` starts on.
    pub fn bar_start(&self, bar: i64) -> i64 {
        self.step + (bar - self.bar) * self.steps_per_bar
    }

    /// The step position of host position `sixteenths` (sixteenths from the song start).
    pub fn step_at(&self, sixteenths: f64) -> f64 {
        self.step as f64 + (sixteenths - (self.bar * STEPS_PER_BAR as i64) as f64) * self.rate()
    }

    /// The first bar start at or after step position `pos` (less `late`, so a position just
    /// after a bar start still counts as on it).
    pub fn next_bar_start(&self, pos: f64, late: f64) -> f64 {
        let spb = self.steps_per_bar as f64;
        self.step as f64 + ((pos - late - self.step as f64) / spb).ceil() * spb
    }

    /// The same grid with `steps_per_bar` from host bar `bar` on. The step count runs on
    /// unbroken at that bar start.
    pub fn changed_at(&self, bar: i64, steps_per_bar: i64) -> Bars {
        Bars {
            bar,
            step: self.bar_start(bar),
            steps_per_bar,
        }
    }

    /// Step `step` under this grid, moved to `new`: the same host bar, the same step in it.
    pub fn convert(&self, new: &Bars, step: i64) -> i64 {
        let bar = self.bar_of(step);
        new.bar_start(bar) + (step - self.bar_start(bar))
    }

    /// A step position under this grid, moved to `new` (which changed the rate at a bar start):
    /// the same moment in the song. Positions before the change are not moved.
    pub fn remap(&self, new: &Bars, pos: f64) -> f64 {
        let from = new.step as f64;
        if pos <= from {
            pos
        } else {
            from + (pos - from) * new.rate() / self.rate()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rate_has_a_whole_number_of_steps_per_bar_and_even_from_one_half_on() {
        for i in 0..RATES as i32 {
            let steps = steps_per_bar(i);
            assert!(steps == 1 || steps % 2 == 0, "{}", label(i));
            assert_eq!(steps as f64, Bars::new(steps).rate() * 16.0);
        }
        assert_eq!(steps_per_bar(DEFAULT_RATE), 16);
        assert_eq!(label(DEFAULT_RATE), "1/16");
    }

    #[test]
    fn labels_and_note_values_parse_back() {
        for i in 0..RATES as i32 {
            assert_eq!(parse(label(i)), Some(i));
            assert_eq!(parse(short_label(i)), Some(i));
        }
        let steps = |text| parse(text).map(steps_per_bar);
        assert_eq!(steps("1/8t"), Some(12));
        assert_eq!(steps(" 16t "), Some(24));
        assert_eq!(steps("32"), Some(32));
        assert_eq!(steps("1/4"), Some(4));
        assert_eq!(steps("4"), Some(4));
        // The old multipliers still work, with their "×".
        assert_eq!(steps("2×"), Some(32));
        assert_eq!(steps("2x"), Some(32));
        assert_eq!(steps("1/2x"), Some(8));
        assert_eq!(steps("1,5×"), Some(24));
        assert_eq!(steps("3x"), Some(48));
        assert_eq!(parse("1/64"), None);
        assert_eq!(parse("2/1"), None);
        assert_eq!(parse("fast"), None);
    }

    #[test]
    fn rates_saved_as_multipliers_keep_their_speed() {
        // ¼× ½× 1× 1.5× 2× 3× (0–5): 4, 8, 16, 24, 32, 48 steps a bar.
        let migrated: Vec<_> = (0..6)
            .map(|i| steps_per_bar(index_before_note_values(i)))
            .collect();
        assert_eq!(migrated, [4, 8, 16, 24, 32, 48]);
        let labels: Vec<_> = (0..6).map(|i| label(index_before_note_values(i))).collect();
        assert_eq!(labels, ["1/4", "1/8", "1/16", "1/16T", "1/32", "1/32T"]);
        // From before 1.5× (¼ ½ 1 2 3 = 0–4), through both.
        let oldest: Vec<_> = (0..5)
            .map(|i| label(index_before_note_values(index_before_one_and_a_half(i))))
            .collect();
        assert_eq!(oldest, ["1/4", "1/8", "1/16", "1/32", "1/32T"]);
    }

    #[test]
    fn bars_map_host_positions_and_bar_starts() {
        let half = Bars::new(8);
        assert_eq!(half.step_at(16.0), 8.0);
        assert_eq!(half.step_at(18.0), 9.0);
        assert_eq!(half.bar_of(7), 0);
        assert_eq!(half.bar_of(8), 1);
        assert_eq!(half.bar_start(2), 16);

        // Rate 1 until bar 4, then 3: step 64 starts bar 4, then 48 steps per bar.
        let three = Bars::default().changed_at(4, 48);
        assert_eq!(three.bar_start(4), 64);
        assert_eq!(three.bar_start(5), 112);
        assert_eq!(three.step_at(64.0), 64.0);
        assert_eq!(three.step_at(65.0), 67.0);
        assert_eq!(three.bar_of(111), 4);
        assert_eq!(three.next_bar_start(70.0, 1e-3), 112.0);
        assert_eq!(three.next_bar_start(64.0 + 1e-4, 1e-3), 64.0);
        // A hit due one sixteenth after the change: 1 step under the old grid, 3 under the new.
        assert_eq!(Bars::default().remap(&three, 65.0), 67.0);
        assert_eq!(Bars::default().remap(&three, 63.5), 63.5);
        // Bar 5 starts on step 112 under `three`, on 80 at Rate 1 from the song start.
        assert_eq!(three.convert(&Bars::default(), 112 + 5), 80 + 5);
        // Bar 3 starts on step 16 under `three` (counting back at 48 per bar), on 48 at Rate 1.
        assert_eq!(three.convert(&Bars::default(), 16), 48);
    }
}
