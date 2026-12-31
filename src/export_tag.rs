//! The "Drumany export" label in an exported MIDI file: text meta events at the start that say
//! which version wrote it, which note layout it used, and every row's note, accent note, MIDI
//! channel, name and the note it has in the file. Importing such a file (with Auto) uses the label instead of
//! guessing, so the rows come back exactly as they were.
//!
//! ```text
//! Drumany 0.1.0
//! Drumany layout: rows                      (or: gm)
//! Drumany swing: 0.1667                      (only with swing baked in: odd steps' delay)
//! Drumany gate: 45                           (only when the Gate knob isn't at 90)
//! Drumany row 1: note 36 accent - file 36 channel 1 name Kick
//! Drumany row 5: note 42 accent 50 file 42 channel 3 name Snare 2
//! Drumany-pan row 5: 1 L100 9 R40           (only rows with pan)
//! ```
//!
//! All 16 rows are written; a label that doesn't have all of them is ignored. Labels from 0.1
//! have no channel: every row is on channel 1. The swing line (from 0.9) lets the import read
//! note lengths back exactly: a swung step is longer or shorter than a step.
//!
//! A MIDI file has no pan per note, so it is written here, by sixteenth from the start of the file
//! (from 1). The lines start with "Drumany-pan", not "Drumany ", so versions up to 0.15 skip them
//! instead of dropping the label.

use crate::pattern::{MAX_PAN, NUM_ROWS};
use std::collections::BTreeMap;

const PREFIX: &str = "Drumany ";
const LAYOUT: &str = "Drumany layout: ";
const SWING: &str = "Drumany swing: ";
const GATE: &str = "Drumany gate: ";
const ROW: &str = "Drumany row ";
const PAN: &str = "Drumany-pan row ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub version: String,
    /// The notes in the file are General MIDI (else the rows' own notes and accent notes).
    pub gm: bool,
    /// Swing baked into the file: how far odd steps are late, in ten-thousandths of a step (0 =
    /// none, or not baked in).
    pub swing: u16,
    /// The Gate knob in percent when it was written, which scales every note's length.
    pub gate: u16,
    /// Every row, in order.
    pub rows: Vec<TagRow>,
    /// Every hit that isn't in the middle.
    pub pans: Pans,
}

/// (row, sixteenth from the start of the file) → pan, −100–100.
pub type Pans = BTreeMap<(usize, i64), i8>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagRow {
    pub note: u8,
    pub accent: Option<u8>,
    /// The note this row plays in the file.
    pub file_note: u8,
    /// The row's MIDI channel, 0–15 (written 1–16).
    pub channel: u8,
    pub name: String,
}

impl Tag {
    /// The text events to write, in order.
    pub fn texts(&self) -> Vec<String> {
        let mut texts = vec![
            format!("{PREFIX}{}", self.version),
            format!("{LAYOUT}{}", if self.gm { "gm" } else { "rows" }),
        ];
        if self.swing > 0 {
            texts.push(format!("{SWING}{:.4}", self.swing as f64 / 10_000.0));
        }
        if self.gate != crate::pattern::DEFAULT_GATE {
            texts.push(format!("{GATE}{}", self.gate));
        }
        for (i, row) in self.rows.iter().enumerate() {
            let accent = row.accent.map_or("-".to_owned(), |note| note.to_string());
            texts.push(format!(
                "{ROW}{}: note {} accent {accent} file {} channel {} name {}",
                i + 1,
                row.note,
                row.file_note,
                row.channel + 1,
                row.name
            ));
        }
        for row in 0..NUM_ROWS {
            let pans: String = self
                .pans
                .range((row, i64::MIN)..=(row, i64::MAX))
                .map(|(&(_, step), &pan)| {
                    let side = if pan < 0 { 'L' } else { 'R' };
                    format!(" {} {side}{}", step + 1, pan.unsigned_abs())
                })
                .collect();
            if !pans.is_empty() {
                texts.push(format!("{PAN}{}:{pans}", row + 1));
            }
        }
        texts
    }

    /// The label in a file's text events, if it has a whole one.
    pub fn parse(texts: &[String]) -> Option<Self> {
        let mut version = None;
        let mut gm = None;
        let mut swing = 0;
        let mut gate = crate::pattern::DEFAULT_GATE;
        let mut rows: Vec<Option<TagRow>> = vec![None; NUM_ROWS];
        let mut pans = Pans::new();
        for text in texts {
            if let Some(rest) = text.strip_prefix(LAYOUT) {
                gm = match rest.trim() {
                    "gm" => Some(true),
                    "rows" => Some(false),
                    _ => return None,
                };
            } else if let Some(rest) = text.strip_prefix(SWING) {
                swing = rest
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|d| (0.0..=0.5).contains(d))
                    .map_or(0, |d| (d * 10_000.0).round() as u16);
            } else if let Some(rest) = text.strip_prefix(GATE) {
                if let Some(percent) = rest
                    .trim()
                    .parse::<u16>()
                    .ok()
                    .filter(|p| (crate::pattern::MIN_GATE..=100).contains(p))
                {
                    gate = percent;
                }
            } else if let Some(rest) = text.strip_prefix(PAN) {
                pans.extend(parse_pans(rest).into_iter().flatten());
            } else if let Some(rest) = text.strip_prefix(ROW) {
                let (number, row) = parse_row(rest)?;
                *rows.get_mut(number.checked_sub(1)?)? = Some(row);
            } else if let Some(rest) = text.strip_prefix(PREFIX) {
                version = Some(rest.trim().to_owned());
            }
        }
        Some(Self {
            version: version?,
            gm: gm?,
            swing,
            gate,
            rows: rows.into_iter().collect::<Option<Vec<_>>>()?,
            pans,
        })
    }
}

/// "5: 1 L100 9 R40" → row 5's pans. What can't be read is left in the middle.
fn parse_pans(text: &str) -> Option<Vec<((usize, i64), i8)>> {
    let (number, rest) = text.split_once(':')?;
    let number: usize = number.trim().parse().ok()?;
    let row = number.checked_sub(1).filter(|&row| row < NUM_ROWS)?;
    let words: Vec<&str> = rest.split_whitespace().collect();
    let pans = words.as_chunks::<2>().0.iter().filter_map(|pair| {
        let step = pair[0].parse::<u32>().ok()?.checked_sub(1)?;
        let sign = match pair[1].chars().next()? {
            'L' => -1,
            'R' => 1,
            _ => return None,
        };
        let pan = pair[1][1..].parse::<u8>().ok()?.min(MAX_PAN as u8) as i8;
        Some(((row, step as i64), sign * pan))
    });
    Some(pans.collect())
}

/// "3: note 38 accent - file 42 channel 2 name HH Closed" → (3, row). Without "channel N" (0.1):
/// channel 1.
fn parse_row(text: &str) -> Option<(usize, TagRow)> {
    let (number, rest) = text.split_once(": ")?;
    let (fields, name) = match rest.split_once(" name ") {
        Some((fields, name)) => (fields, name),
        // An empty name: "... file 42 name".
        None => (rest.strip_suffix(" name")?, ""),
    };
    let words: Vec<&str> = fields.split_whitespace().collect();
    let (note, accent, file, channel) = match words.as_slice() {
        ["note", note, "accent", accent, "file", file] => (*note, *accent, *file, "1"),
        ["note", note, "accent", accent, "file", file, "channel", channel] => {
            (*note, *accent, *file, *channel)
        }
        _ => return None,
    };
    let channel = channel
        .parse::<u8>()
        .ok()
        .filter(|c| (1..=16).contains(c))?
        - 1;
    let note_of = |text: &str| text.parse::<u8>().ok().filter(|&n| n < 128);
    Some((
        number.trim().parse().ok()?,
        TagRow {
            note: note_of(note)?,
            accent: match accent {
                "-" => None,
                accent => Some(note_of(accent)?),
            },
            file_note: note_of(file)?,
            channel,
            name: name.to_owned(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag() -> Tag {
        Tag {
            version: "0.1.0".into(),
            gm: false,
            swing: 0,
            gate: crate::pattern::DEFAULT_GATE,
            rows: (0..NUM_ROWS as u8)
                .map(|i| TagRow {
                    note: 36 + i,
                    accent: (i == 4).then_some(50),
                    file_note: 36 + i,
                    channel: if i == 4 { 2 } else { 0 },
                    name: match i {
                        0 => "Kick".into(),
                        4 => "Snare 2 – åäö name with name in it".into(),
                        15 => String::new(),
                        _ => format!("Pad {}", i + 1),
                    },
                })
                .collect(),
            pans: Pans::new(),
        }
    }

    #[test]
    fn pans_have_lines_of_their_own_that_older_versions_skip() {
        let panned = Tag {
            pans: [((4, 0), -100), ((4, 8), 40), ((15, 255), 7)].into(),
            ..tag()
        };
        let texts = panned.texts();
        assert_eq!(
            texts[texts.len() - 2..],
            [
                "Drumany-pan row 5: 1 L100 9 R40",
                "Drumany-pan row 16: 256 R7"
            ]
        );
        assert!(!texts[texts.len() - 1].starts_with(PREFIX));
        assert_eq!(Tag::parse(&texts), Some(panned));
        // Broken ones are in the middle; the rest of the label still counts.
        let mut broken = tag().texts();
        for text in [
            "17: 1 L5",
            "0: 1 L5",
            "2: 0 L5 x R5 3 Q5 4 é 5 R",
            "3",
            "1: 2 R200 7",
        ] {
            broken.push(format!("{PAN}{text}"));
        }
        let read = Tag::parse(&broken).unwrap();
        assert_eq!(read.pans, [((0, 1), 100)].into());
    }

    #[test]
    fn the_label_reads_back_as_written() {
        let texts = tag().texts();
        assert_eq!(texts[0], "Drumany 0.1.0");
        assert_eq!(texts[1], "Drumany layout: rows");
        assert_eq!(
            texts[2],
            "Drumany row 1: note 36 accent - file 36 channel 1 name Kick"
        );
        assert!(texts[6].contains(" channel 3 name Snare 2"), "{}", texts[6]);
        assert_eq!(Tag::parse(&texts), Some(tag()));
        let gm = Tag { gm: true, ..tag() };
        assert_eq!(Tag::parse(&gm.texts()), Some(gm));
        // Swing baked in: its own line, read back.
        let swung = Tag {
            swing: 1667,
            ..tag()
        };
        assert_eq!(swung.texts()[2], "Drumany swing: 0.1667");
        assert_eq!(Tag::parse(&swung.texts()), Some(swung));
        let gated = Tag { gate: 45, ..tag() };
        assert_eq!(gated.texts()[2], "Drumany gate: 45");
        assert_eq!(Tag::parse(&gated.texts()), Some(gated));
        // Other text in the file doesn't matter.
        let mut more = vec!["Made with love".to_owned()];
        more.extend(texts.iter().cloned());
        assert_eq!(Tag::parse(&more), Some(tag()));
    }

    #[test]
    fn a_label_from_0_1_has_no_channels_so_every_row_is_on_channel_1() {
        let old: Vec<String> = tag()
            .texts()
            .iter()
            .map(|text| {
                text.replace(" channel 1 name", " name")
                    .replace(" channel 3 name", " name")
            })
            .collect();
        assert_eq!(old[2], "Drumany row 1: note 36 accent - file 36 name Kick");
        let read = Tag::parse(&old).unwrap();
        assert!(read.rows.iter().all(|row| row.channel == 0));
        assert_eq!(read.rows[4].name, tag().rows[4].name);
    }

    #[test]
    fn half_a_label_is_no_label() {
        let texts = tag().texts();
        assert_eq!(Tag::parse(&texts[..texts.len() - 1]), None, "a row missing");
        assert_eq!(Tag::parse(&texts[1..]), None, "no version");
        let mut broken = texts.clone();
        broken[3] = "Drumany row 2: note 300 accent - file 37 name Snare".into();
        assert_eq!(Tag::parse(&broken), None);
        broken[3] = "Drumany row 17: note 30 accent - file 37 name Snare".into();
        assert_eq!(Tag::parse(&broken), None);
        broken[3] = "Drumany row 2: note 30 accent - file 37 channel 17 name Snare".into();
        assert_eq!(Tag::parse(&broken), None);
        assert_eq!(Tag::parse(&[]), None);
    }
}
