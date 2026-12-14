//! Synth mode: the rows are notes, filled from a root note and a scale, the highest at the top
//! like a piano roll. The drum mode's notes are kept aside meanwhile and come back with it.

use crate::pattern::NUM_ROWS;

/// The scales the rows can be filled with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Chromatic,
    Major,
    Minor,
    Dorian,
    PentatonicMajor,
    PentatonicMinor,
    Blues,
}

impl Scale {
    pub const ALL: [Scale; 7] = [
        Scale::Chromatic,
        Scale::Major,
        Scale::Minor,
        Scale::Dorian,
        Scale::PentatonicMajor,
        Scale::PentatonicMinor,
        Scale::Blues,
    ];

    /// The steps above the root, within an octave.
    pub fn intervals(self) -> &'static [u8] {
        match self {
            Scale::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::PentatonicMajor => &[0, 2, 4, 7, 9],
            Scale::PentatonicMinor => &[0, 3, 5, 7, 10],
            Scale::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }

    /// As saved.
    pub fn key(self) -> &'static str {
        match self {
            Scale::Chromatic => "chromatic",
            Scale::Major => "major",
            Scale::Minor => "minor",
            Scale::Dorian => "dorian",
            Scale::PentatonicMajor => "pentatonic-major",
            Scale::PentatonicMinor => "pentatonic-minor",
            Scale::Blues => "blues",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scale| scale.key() == key)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL[index.min(Self::ALL.len() - 1)]
    }
}

/// The default root: C2 (Bitwig's names; MIDI note 48), so the 16 rows of a major scale reach D4.
pub const DEFAULT_ROOT: u8 = 48;
pub const DEFAULT_SCALE: Scale = Scale::Major;

/// The highest root that still leaves room above it for the rows of `scale`.
pub fn max_root(scale: Scale) -> u8 {
    127 - span(scale)
}

/// Semitones from the lowest row to the highest in `scale`.
fn span(scale: Scale) -> u8 {
    let intervals = scale.intervals();
    let top = NUM_ROWS - 1;
    (top / intervals.len()) as u8 * 12 + intervals[top % intervals.len()]
}

/// The rows' notes for `root` and `scale`: row 0 (at the top) the highest, the last row the root.
pub fn row_notes(root: u8, scale: Scale) -> [u8; NUM_ROWS] {
    let root = root.min(max_root(scale));
    let intervals = scale.intervals();
    std::array::from_fn(|row| {
        let degree = NUM_ROWS - 1 - row;
        root + (degree / intervals.len()) as u8 * 12 + intervals[degree % intervals.len()]
    })
}

/// A black key on a piano?
pub fn is_black_key(note: u8) -> bool {
    matches!(note % 12, 1 | 3 | 6 | 8 | 10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::note_name;

    #[test]
    fn the_rows_hold_the_scale_from_the_root_up_with_the_highest_on_top() {
        let names = |notes: [u8; NUM_ROWS]| notes.map(note_name).to_vec();
        let major = row_notes(DEFAULT_ROOT, Scale::Major);
        assert_eq!(major[NUM_ROWS - 1], DEFAULT_ROOT);
        assert_eq!(
            names(major)[NUM_ROWS - 8..],
            ["C3", "B2", "A2", "G2", "F2", "E2", "D2", "C2"]
        );
        assert_eq!(names(major)[0], "D4");
        assert!(major.windows(2).all(|w| w[0] > w[1]), "highest on top");
        let minor = row_notes(57, Scale::PentatonicMinor);
        assert_eq!(
            names(minor)[NUM_ROWS - 6..],
            ["A3", "G3", "E3", "D3", "C3", "A2"]
        );
        let blues = row_notes(48, Scale::Blues);
        assert_eq!(
            names(blues)[NUM_ROWS - 7..],
            ["C3", "A#2", "G2", "F#2", "F2", "D#2", "C2"]
        );
        assert_eq!(row_notes(60, Scale::Chromatic)[0], 75);
        // Never past note 127: a root too high comes down.
        for scale in Scale::ALL {
            assert_eq!(row_notes(127, scale)[0], 127, "{scale:?}");
            assert_eq!(Scale::from_key(scale.key()), Some(scale));
        }
    }

    #[test]
    fn black_and_white_keys() {
        let keys: Vec<bool> = (60..72).map(is_black_key).collect();
        assert_eq!(
            keys,
            [false, true, false, true, false, false, true, false, true, false, true, false]
        );
    }
}
