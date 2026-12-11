//! Rate: how many pattern steps go in a sixteenth of the host, and the bar grid that follows.
//!
//! The audio thread counts in *steps*: pattern steps, numbered from a fixed point in the song.
//! At Rate 1 a step is a sixteenth, at Rate 2 a thirty-second, at Rate ½ an eighth, at 1.5 a
//! sixteenth triplet and at 3 a thirty-second triplet. Every Rate puts a whole, even number of
//! steps in a host bar (4, 8, 16, 24, 32, 48), so steps always start
//! on the bar start and odd/even (the swing) is the same in every bar.
//!
//! [`Bars`] maps host positions to steps: from the bar where Rate last changed, steps run at the
//! current Rate. A Rate change takes effect at a bar start, and the step count runs on unbroken
//! there, so a pattern keeps its place. Pattern changes, Auto-Advance and MIDI control still go
//! by host bars: [`Bars`] says which step a host bar starts on.

use crate::pattern::STEPS_PER_BAR;

/// The Rate parameter's values, in order: ¼, ½, 1, 1.5, 2, 3.
pub const RATES: usize = 6;
/// Index of 1.5×. Saved Rates from before it existed (state version 11 and older) at this index
/// or above meant the next Rate up: see [`index_before_one_and_a_half`].
pub const ONE_AND_A_HALF: i32 = 3;
/// Default Rate (the index of 1×). Also what older states get, as they have no Rate.
pub const DEFAULT_RATE: i32 = 2;
/// Steps per host bar for each Rate.
const STEPS_PER_HOST_BAR: [i64; RATES] = [4, 8, 16, 24, 32, 48];
const LABELS: [&str; RATES] = ["¼×", "½×", "1×", "1.5×", "2×", "3×"];

/// A Rate index saved before 1.5× existed (¼ ½ 1 2 3 = 0–4), as today's index.
pub fn index_before_one_and_a_half(old: i32) -> i32 {
    if old >= ONE_AND_A_HALF {
        old + 1
    } else {
        old
    }
}

/// Steps per host bar at Rate `index` (clamped into range).
pub fn steps_per_bar(index: i32) -> i64 {
    STEPS_PER_HOST_BAR[index.clamp(0, RATES as i32 - 1) as usize]
}

/// "¼×", "½×", "1×", "1.5×", "2×", "3×".
pub fn label(index: i32) -> &'static str {
    LABELS[index.clamp(0, RATES as i32 - 1) as usize]
}

/// Rate index from a label, with or without the "×" ("2", "2x", "1/2", "0.5" …).
pub fn parse(text: &str) -> Option<i32> {
    let text = text.trim().trim_end_matches(['×', 'x', 'X']).trim();
    if let Some(i) = LABELS.iter().position(|l| l.trim_end_matches('×') == text) {
        return Some(i as i32);
    }
    let value: f64 = match text.split_once('/') {
        Some((a, b)) => a.trim().parse::<f64>().ok()? / b.trim().parse::<f64>().ok()?,
        None => text.replace(',', ".").parse().ok()?,
    };
    STEPS_PER_HOST_BAR
        .iter()
        .position(|&steps| (steps as f64 / STEPS_PER_BAR as f64 - value).abs() < 1e-6)
        .map(|i| i as i32)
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
    fn every_rate_has_a_whole_even_number_of_steps_per_bar() {
        for i in 0..RATES as i32 {
            let steps = steps_per_bar(i);
            assert_eq!(steps % 2, 0, "{}", label(i));
            assert_eq!(steps as f64, Bars::new(steps).rate() * 16.0);
        }
        assert_eq!(steps_per_bar(DEFAULT_RATE), 16);
    }

    #[test]
    fn labels_parse_back() {
        for i in 0..RATES as i32 {
            assert_eq!(parse(label(i)), Some(i));
        }
        assert_eq!(parse("2"), Some(4));
        assert_eq!(parse("2x"), Some(4));
        assert_eq!(parse("1/2"), Some(1));
        assert_eq!(parse("0,25"), Some(0));
        assert_eq!(parse("1.5"), Some(3));
        assert_eq!(parse("1,5×"), Some(3));
        assert_eq!(parse("3/2"), Some(3));
        assert_eq!(parse("1.25"), None);
    }

    #[test]
    fn one_and_a_half_is_sixteenth_triplets_and_three_is_thirty_second_triplets() {
        // A sixteenth triplet: three in the time of two sixteenths, 24 to a bar.
        assert_eq!(steps_per_bar(parse("1.5").unwrap()), 24);
        assert_eq!(steps_per_bar(parse("3").unwrap()), 48);
        // Rates saved before 1.5× existed (¼ ½ 1 2 3 = 0–4) keep their value.
        let old: Vec<_> = (0..5)
            .map(|i| label(index_before_one_and_a_half(i)))
            .collect();
        assert_eq!(old, ["¼×", "½×", "1×", "2×", "3×"]);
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
