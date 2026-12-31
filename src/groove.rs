//! Humanize, Drift and Chaos: decides what one row plays on one global step.
//!
//! Pure functions of the settings, the pattern and the global step, so they are deterministic,
//! allocation-free and testable without a host.

use crate::pattern::Pattern;
use crate::random::{bipolar, unit, value_noise, Salt};

const HUMANIZE_MAX_VELOCITY: f64 = 20.0;
const HUMANIZE_MAX_DELAY_MS: f64 = 15.0;
const DRIFT_MAX_VELOCITY: f64 = 25.0;
const DRIFT_MAX_DELAY_MS: f64 = 15.0;
/// Drift curve period: two bars of sixteenths. Fixed (not tied to the pattern size) so existing
/// presets keep the same curve.
const DRIFT_PERIOD_STEPS: i64 = 32;
const CHAOS_MAX_SKIP: f64 = 0.30;
const CHAOS_MAX_GHOST: f64 = 0.15;
const GHOST_VELOCITY_MIN: f64 = 30.0;
const GHOST_VELOCITY_MAX: f64 = 50.0;

/// Settings read once per block. Amounts are 0–1.
#[derive(Clone, Copy)]
pub struct Groove {
    pub seed: u32,
    pub humanize: f64,
    pub drift: f64,
    pub chaos: f64,
    /// MIDI velocities 1–127.
    pub velocity_normal: f64,
    pub velocity_accent: f64,
    /// The Gate knob, in percent (5–100): every note's length scaled by it against the default
    /// (90).
    pub gate: f64,
}

/// What a row plays on one step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepPlan {
    pub note: u8,
    /// Velocity before per-hit humanize (MIDI units, not yet clamped).
    pub velocity: f64,
    /// Ghost notes keep their own velocity range and are not humanized further.
    pub ghost: bool,
    /// Number of hits (ratchet).
    pub hits: u8,
    /// Delay of the whole step, ≥ 0.
    pub delay_ms: f64,
    /// Each hit's note length, as a part of the time to the next hit (0.05–8; 0.9 by default).
    /// Humanize and Drift leave it alone.
    pub gate: f64,
    /// Every hit's pan, −100 (left) to 100 (right).
    pub pan: i8,
}

/// A step's note length as a part of the time to the next hit: its own gate, or the default.
pub fn gate_fraction(gate: u16) -> f64 {
    let percent = match gate {
        0 => crate::pattern::DEFAULT_GATE,
        gate => crate::pattern::clamp_gate(gate),
    };
    percent as f64 / 100.0
}

/// A step's velocity before Humanize/Drift. `step_velocity` 0 means "follow Velocity Normal";
/// otherwise it replaces it. On an accent step the louder of the two wins.
fn base_velocity(step_velocity: u8, accent: bool, normal: f64, accent_velocity: f64) -> f64 {
    let step = if step_velocity == 0 {
        normal
    } else {
        step_velocity as f64
    };
    if accent {
        if step_velocity == 0 {
            accent_velocity
        } else {
            step.max(accent_velocity)
        }
    } else {
        step
    }
}

impl Groove {
    /// What the Gate knob does to every note's length: 1 at its default.
    fn gate_scale(&self) -> f64 {
        self.gate / crate::pattern::DEFAULT_GATE as f64
    }

    /// What `row` plays on global step `step`, if anything: pattern `p`'s step `index` for the
    /// accent lane, and the row's own step `row_index` (they differ when the row has its own
    /// length) for everything else.
    pub fn plan(
        &self,
        pattern: &Pattern,
        p: usize,
        row: usize,
        step: i64,
        index: usize,
        row_index: usize,
    ) -> Option<StepPlan> {
        let r = row as u8;
        let slot = pattern.slot(p);
        let index_in_pattern = index;
        let index = row_index;
        // The pattern's accent lane, or the row's own accent on its step.
        let accent = slot.is_accent(index_in_pattern) || slot.is_row_accent(row, index);
        let delay_ms = self.delay_ms(step, r);

        if slot.is_on(row, index) {
            // Chaos may drop an active step, but never an accented one.
            let skip = CHAOS_MAX_SKIP * self.chaos;
            if !accent && unit(self.seed, step, r, 0, Salt::ChaosSkip) < skip {
                return None;
            }
            let base = base_velocity(
                slot.step_velocity(row, index),
                accent,
                self.velocity_normal,
                self.velocity_accent,
            );
            let drift = DRIFT_MAX_VELOCITY
                * self.drift
                * value_noise(self.seed, step, DRIFT_PERIOD_STEPS, Salt::DriftVelocity);
            // On an accent step a row with an accent note plays it (every ratchet hit too), in
            // drum mode.
            let note = match pattern.accent_note(row) {
                Some(note) if accent && !pattern.is_synth() => note,
                _ => pattern.note(row),
            };
            return Some(StepPlan {
                note,
                velocity: base + drift,
                ghost: false,
                hits: slot.ratchet(row, index),
                delay_ms,
                gate: gate_fraction(slot.step_gate(row, index)) * self.gate_scale(),
                pan: slot.step_pan(row, index),
            });
        }

        // Chaos may add a ghost note on an empty step of a snare or hi-hat row.
        let ghost = CHAOS_MAX_GHOST * self.chaos;
        if pattern.is_ghost_row(row) && unit(self.seed, step, r, 0, Salt::ChaosGhost) < ghost {
            let t = unit(self.seed, step, r, 0, Salt::GhostVelocity);
            return Some(StepPlan {
                note: pattern.note(row),
                velocity: GHOST_VELOCITY_MIN + t * (GHOST_VELOCITY_MAX - GHOST_VELOCITY_MIN),
                ghost: true,
                hits: 1,
                delay_ms,
                gate: gate_fraction(0) * self.gate_scale(),
                pan: 0,
            });
        }

        None
    }

    /// Final velocity (0–1) for hit `hit` of a planned step: per-hit humanize, clamped 1–127.
    pub fn hit_velocity(&self, plan: &StepPlan, step: i64, row: usize, hit: u8) -> f32 {
        let humanize = if plan.ghost {
            0.0
        } else {
            HUMANIZE_MAX_VELOCITY
                * self.humanize
                * bipolar(self.seed, step, row as u8, hit, Salt::HumanizeVelocity)
        };
        ((plan.velocity + humanize).round().clamp(1.0, 127.0) / 127.0) as f32
    }

    /// Humanize (per row and step) + Drift (shared curve). Only ever later, never earlier.
    fn delay_ms(&self, step: i64, row: u8) -> f64 {
        let humanize = HUMANIZE_MAX_DELAY_MS
            * self.humanize
            * unit(self.seed, step, row, 0, Salt::HumanizeDelay);
        let drift_curve = value_noise(self.seed, step, DRIFT_PERIOD_STEPS, Salt::DriftDelay);
        let drift = DRIFT_MAX_DELAY_MS * self.drift * (drift_curve + 1.0) / 2.0;
        humanize + drift
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::NUM_ROWS;

    fn groove(humanize: f64, drift: f64, chaos: f64) -> Groove {
        Groove {
            seed: 42,
            humanize,
            drift,
            chaos,
            velocity_normal: 100.0,
            velocity_accent: 127.0,
            gate: crate::pattern::DEFAULT_GATE as f64,
        }
    }

    #[test]
    fn a_row_of_its_own_length_reads_its_own_step_and_the_patterns_accent() {
        let pattern = Pattern::default();
        let slot = pattern.slot(0);
        slot.clear();
        // Row 0's own step 1: on, 3 hits, velocity 60. Pattern step 1 is not accented, 4 is.
        slot.set_step(0, 1, true);
        slot.set_ratchet(0, 1, 3);
        slot.set_step_velocity(0, 1, 60);
        slot.set_accent(4, true);
        let g = groove(0.0, 0.0, 0.0);
        // Pattern step 1, row step 1: no accent.
        let plan = g.plan(&pattern, 0, 0, 1, 1, 1).unwrap();
        assert_eq!((plan.hits, plan.velocity), (3, 60.0));
        // Pattern step 4 (accented), row step 1 (a row of 3): the row's step plays, accented.
        let plan = g.plan(&pattern, 0, 0, 4, 4, 1).unwrap();
        assert_eq!((plan.hits, plan.velocity), (3, 127.0));
        // Pattern step 1 but row step 4: row step 4 is off.
        assert!(g.plan(&pattern, 0, 0, 1, 1, 4).is_none());
    }

    #[test]
    fn last_row_and_second_bar_play_with_accent_ratchet_and_velocity() {
        let pattern = Pattern::default();
        pattern.slot(0).set_step(15, 31, true);
        pattern.slot(0).set_ratchet(15, 31, 4);
        pattern.slot(0).set_step_velocity(15, 31, 80);
        pattern.slot(0).set_accent(31, true);
        let plan = groove(0.0, 0.0, 0.0)
            .plan(&pattern, 0, 15, 31, 31, 31)
            .unwrap();
        assert_eq!(plan.note, 51);
        assert_eq!(plan.hits, 4);
        assert_eq!(plan.velocity, 127.0); // accent: max(80, 127)
                                          // Step 30 is off, and nothing else plays on row 15.
        assert!(groove(0.0, 0.0, 0.0)
            .plan(&pattern, 0, 15, 30, 30, 30)
            .is_none());
    }

    fn plans(groove: &Groove, pattern: &Pattern, steps: i64) -> Vec<(i64, usize, StepPlan)> {
        (0..steps)
            .flat_map(|step| (0..NUM_ROWS).map(move |row| (step, row)))
            .filter_map(|(step, row)| {
                // The default Length of 16.
                let index = step.rem_euclid(16) as usize;
                groove
                    .plan(pattern, 0, row, step, index, index)
                    .map(|p| (step, row, p))
            })
            .collect()
    }

    #[test]
    fn zero_amounts_play_the_pattern_unchanged() {
        let pattern = Pattern::default();
        let g = groove(0.0, 0.0, 0.0);
        for (step, row, plan) in plans(&g, &pattern, 256) {
            let index = step.rem_euclid(16) as usize;
            assert!(pattern.slot(0).is_on(row, index));
            assert_eq!(plan.delay_ms, 0.0);
            assert_eq!(g.hit_velocity(&plan, step, row, 0), 100.0 / 127.0);
        }
        let active = (0..256)
            .flat_map(|s| (0..NUM_ROWS).map(move |r| (s, r)))
            .filter(|&(s, r)| pattern.slot(0).is_on(r, s as usize % 16))
            .count();
        assert_eq!(plans(&g, &pattern, 256).len(), active);
    }

    #[test]
    fn full_amounts_stay_within_limits() {
        let pattern = Pattern::default();
        let g = groove(1.0, 1.0, 1.0);
        for (step, row, plan) in plans(&g, &pattern, 4096) {
            assert!((0.0..=30.0).contains(&plan.delay_ms), "{}", plan.delay_ms);
            for hit in 0..plan.hits {
                let v = g.hit_velocity(&plan, step, row, hit) * 127.0;
                assert!((1.0..=127.0).contains(&v));
            }
            if plan.ghost {
                assert!(pattern.is_ghost_row(row));
                assert!(!pattern.slot(0).is_on(row, step as usize % 16));
                let v = g.hit_velocity(&plan, step, row, 0) * 127.0;
                assert!((30.0..=50.0).contains(&v.round()), "{v}");
            }
        }
    }

    #[test]
    fn chaos_skips_about_30_percent_but_never_accents() {
        let pattern = Pattern::default();
        pattern.slot(0).set_accent(0, true);
        let g = groove(0.0, 0.0, 1.0);
        let played = plans(&g, &pattern, 16 * 1000);
        // Kick on accented step 0 is never dropped.
        let kick_on_0 = played
            .iter()
            .filter(|(s, r, _)| *r == 0 && s % 16 == 0)
            .count();
        assert_eq!(kick_on_0, 1000);
        // Kick on unaccented steps 4, 8, 12: about 70 % survive.
        let kick_other = played
            .iter()
            .filter(|(s, r, _)| *r == 0 && s % 16 != 0)
            .count();
        assert!((1950..2250).contains(&kick_other), "{kick_other}");
        // Ghosts only on snare and hi-hat rows.
        assert!(played
            .iter()
            .all(|(_, r, p)| !p.ghost || pattern.is_ghost_row(*r)));
        assert!(played.iter().any(|(_, _, p)| p.ghost));
    }

    #[test]
    fn ghost_notes_go_to_rows_named_as_snares_and_hi_hats() {
        let ghost_rows = |names: &[&str]| {
            let pattern = Pattern::default();
            let mut all = std::array::from_fn(|_| String::new());
            for (row, name) in names.iter().enumerate() {
                all[row] = (*name).to_owned();
            }
            pattern.set_rows(&std::array::from_fn(|row| 36 + row as u8), &all);
            let g = groove(0.0, 0.0, 1.0);
            let mut rows: Vec<usize> = plans(&g, &pattern, 16 * 200)
                .into_iter()
                .filter(|(_, _, p)| p.ghost)
                .map(|(_, r, _)| r)
                .collect();
            rows.sort();
            rows.dedup();
            rows
        };
        // Wherever they are, by name (the colour strips' families: claps and rims are snares).
        assert_eq!(
            ghost_rows(&[
                "Kick",
                "Tom Low",
                "Crash",
                "Snare Tight",
                "Ride",
                "Closed Hat",
                "Clap"
            ]),
            [3, 5, 6]
        );
        // No snare or hi-hat name: rows 2 and 3, as before.
        assert_eq!(
            ghost_rows(&["Kick", "Tom Low", "Tom High", "Crash", "Conga"]),
            [1, 2]
        );
        // Never a blank row.
        assert_eq!(ghost_rows(&["Kick", "", "HH"]), [2]);
    }

    #[test]
    fn step_velocity_replaces_normal_and_accent_takes_the_louder() {
        assert_eq!(base_velocity(0, false, 100.0, 127.0), 100.0);
        assert_eq!(base_velocity(64, false, 100.0, 127.0), 64.0);
        assert_eq!(base_velocity(0, true, 100.0, 120.0), 120.0);
        assert_eq!(base_velocity(64, true, 100.0, 120.0), 120.0);
        assert_eq!(base_velocity(127, true, 100.0, 120.0), 127.0);
        // Unchanged from before step velocities: an accent step uses Velocity Accent even when
        // Velocity Normal is louder.
        assert_eq!(base_velocity(0, true, 110.0, 90.0), 90.0);
    }

    #[test]
    fn step_velocity_reaches_the_played_note() {
        let pattern = Pattern::default();
        pattern.slot(0).set_accent(8, true);
        pattern.slot(0).set_step_velocity(0, 4, 40);
        pattern.slot(0).set_step_velocity(0, 8, 40);
        let g = groove(0.0, 0.0, 0.0);
        let velocity = |step: i64| {
            let plan = g
                .plan(&pattern, 0, 0, step, step as usize, step as usize)
                .unwrap();
            (g.hit_velocity(&plan, step, 0, 0) * 127.0).round()
        };
        assert_eq!(velocity(0), 100.0); // follows Velocity Normal
        assert_eq!(velocity(4), 40.0); // own velocity
        assert_eq!(velocity(8), 127.0); // accent wins over the quieter step velocity
    }

    #[test]
    fn same_seed_same_result_other_seed_differs() {
        let pattern = Pattern::default();
        let a = plans(&groove(1.0, 1.0, 1.0), &pattern, 512);
        let b = plans(&groove(1.0, 1.0, 1.0), &pattern, 512);
        assert_eq!(a, b);
        let mut other = groove(1.0, 1.0, 1.0);
        other.seed = 43;
        assert_ne!(a, plans(&other, &pattern, 512));
    }
}
