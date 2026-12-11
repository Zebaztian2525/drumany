//! Deterministic, allocation-free randomness for the audio thread.
//!
//! Every random value is a pure function of (seed, global step, row, hit, purpose), so the same
//! song position always plays the same way for a given seed.

/// What a random value is used for, so different uses of the same step never correlate.
#[derive(Clone, Copy)]
#[repr(u8)]
pub enum Salt {
    HumanizeVelocity = 1,
    HumanizeDelay = 2,
    DriftVelocity = 3,
    DriftDelay = 4,
    ChaosSkip = 5,
    ChaosGhost = 6,
    GhostVelocity = 7,
}

/// Row value used for values shared by all rows (drift).
pub const ALL_ROWS: u8 = u8::MAX;

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

pub fn hash(seed: u32, step: i64, row: u8, hit: u8, salt: Salt) -> u64 {
    let x = splitmix64(seed as u64);
    let x = splitmix64(x ^ step as u64);
    splitmix64(x ^ ((row as u64) << 16 | (hit as u64) << 8 | salt as u64))
}

/// Uniform in [0, 1).
pub fn unit(seed: u32, step: i64, row: u8, hit: u8, salt: Salt) -> f64 {
    (hash(seed, step, row, hit, salt) >> 11) as f64 / (1u64 << 53) as f64
}

/// Uniform in [-1, 1).
pub fn bipolar(seed: u32, step: i64, row: u8, hit: u8, salt: Salt) -> f64 {
    unit(seed, step, row, hit, salt) * 2.0 - 1.0
}

/// Smooth value noise in [-1, 1] over global steps: random values at every `period` steps,
/// smoothstep-interpolated in between. Shared by all rows.
pub fn value_noise(seed: u32, step: i64, period: i64, salt: Salt) -> f64 {
    let knot = step.div_euclid(period);
    let t = step.rem_euclid(period) as f64 / period as f64;
    let t = t * t * (3.0 - 2.0 * t);
    let a = bipolar(seed, knot, ALL_ROWS, 0, salt);
    let b = bipolar(seed, knot + 1, ALL_ROWS, 0, salt);
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_seed_dependent() {
        assert_eq!(
            hash(7, 123, 2, 0, Salt::ChaosSkip),
            hash(7, 123, 2, 0, Salt::ChaosSkip)
        );
        assert_ne!(
            hash(7, 123, 2, 0, Salt::ChaosSkip),
            hash(8, 123, 2, 0, Salt::ChaosSkip)
        );
        assert_ne!(
            hash(7, 123, 2, 0, Salt::ChaosSkip),
            hash(7, 123, 2, 0, Salt::ChaosGhost)
        );
    }

    #[test]
    fn unit_is_roughly_uniform() {
        let n = 100_000;
        let below_tenth = (0..n)
            .filter(|&i| unit(0, i, 0, 0, Salt::ChaosSkip) < 0.1)
            .count();
        assert!((9_000..11_000).contains(&below_tenth), "{below_tenth}");
    }

    #[test]
    fn value_noise_is_smooth_and_bounded() {
        let mut previous = value_noise(3, -40, 32, Salt::DriftVelocity);
        for step in -39..200 {
            let value = value_noise(3, step, 32, Salt::DriftVelocity);
            assert!((-1.0..=1.0).contains(&value));
            // Neighbouring steps can differ by at most 2 × (max smoothstep slope 1.5) / 32.
            assert!((value - previous).abs() <= 2.0 * 1.5 / 32.0 + 1e-9);
            previous = value;
        }
    }
}
