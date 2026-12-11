//! The "Drumany export" label in an exported MIDI file: text meta events at the start that say
//! which version wrote it, which note layout it used, and every row's note, accent note, name and
//! the note it has in the file. Importing such a file (with Auto) uses the label instead of
//! guessing, so the rows come back exactly as they were.
//!
//! ```text
//! Drumany 0.1.0
//! Drumany layout: rows                      (or: gm)
//! Drumany row 1: note 36 accent - file 36 name Kick
//! Drumany row 5: note 42 accent 50 file 42 name Snare 2
//! ```
//!
//! All 16 rows are written; a label that doesn't have all of them is ignored.

use crate::pattern::NUM_ROWS;

const PREFIX: &str = "Drumany ";
const LAYOUT: &str = "Drumany layout: ";
const ROW: &str = "Drumany row ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub version: String,
    /// The notes in the file are General MIDI (else the rows' own notes and accent notes).
    pub gm: bool,
    /// Every row, in order.
    pub rows: Vec<TagRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagRow {
    pub note: u8,
    pub accent: Option<u8>,
    /// The note this row plays in the file.
    pub file_note: u8,
    pub name: String,
}

impl Tag {
    /// The text events to write, in order.
    pub fn texts(&self) -> Vec<String> {
        let mut texts = vec![
            format!("{PREFIX}{}", self.version),
            format!("{LAYOUT}{}", if self.gm { "gm" } else { "rows" }),
        ];
        for (i, row) in self.rows.iter().enumerate() {
            let accent = row.accent.map_or("-".to_owned(), |note| note.to_string());
            texts.push(format!(
                "{ROW}{}: note {} accent {accent} file {} name {}",
                i + 1,
                row.note,
                row.file_note,
                row.name
            ));
        }
        texts
    }

    /// The label in a file's text events, if it has a whole one.
    pub fn parse(texts: &[String]) -> Option<Self> {
        let mut version = None;
        let mut gm = None;
        let mut rows: Vec<Option<TagRow>> = vec![None; NUM_ROWS];
        for text in texts {
            if let Some(rest) = text.strip_prefix(LAYOUT) {
                gm = match rest.trim() {
                    "gm" => Some(true),
                    "rows" => Some(false),
                    _ => return None,
                };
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
            rows: rows.into_iter().collect::<Option<Vec<_>>>()?,
        })
    }
}

/// "3: note 38 accent - file 42 name HH Closed" → (3, row).
fn parse_row(text: &str) -> Option<(usize, TagRow)> {
    let (number, rest) = text.split_once(": ")?;
    let (fields, name) = match rest.split_once(" name ") {
        Some((fields, name)) => (fields, name),
        // An empty name: "... file 42 name".
        None => (rest.strip_suffix(" name")?, ""),
    };
    let words: Vec<&str> = fields.split_whitespace().collect();
    let ["note", note, "accent", accent, "file", file] = words.as_slice() else {
        return None;
    };
    let note_of = |text: &str| text.parse::<u8>().ok().filter(|&n| n < 128);
    Some((
        number.trim().parse().ok()?,
        TagRow {
            note: note_of(note)?,
            accent: match *accent {
                "-" => None,
                accent => Some(note_of(accent)?),
            },
            file_note: note_of(file)?,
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
            rows: (0..NUM_ROWS as u8)
                .map(|i| TagRow {
                    note: 36 + i,
                    accent: (i == 4).then_some(50),
                    file_note: 36 + i,
                    name: match i {
                        0 => "Kick".into(),
                        4 => "Snare 2 – åäö name with name in it".into(),
                        15 => String::new(),
                        _ => format!("Pad {}", i + 1),
                    },
                })
                .collect(),
        }
    }

    #[test]
    fn the_label_reads_back_as_written() {
        let texts = tag().texts();
        assert_eq!(texts[0], "Drumany 0.1.0");
        assert_eq!(texts[1], "Drumany layout: rows");
        assert_eq!(
            texts[2],
            "Drumany row 1: note 36 accent - file 36 name Kick"
        );
        assert_eq!(Tag::parse(&texts), Some(tag()));
        let gm = Tag { gm: true, ..tag() };
        assert_eq!(Tag::parse(&gm.texts()), Some(gm));
        // Other text in the file doesn't matter.
        let mut more = vec!["Made with love".to_owned()];
        more.extend(texts.iter().cloned());
        assert_eq!(Tag::parse(&more), Some(tag()));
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
        assert_eq!(Tag::parse(&[]), None);
    }
}
