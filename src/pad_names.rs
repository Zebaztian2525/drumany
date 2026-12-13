//! "Get pad names" and "Match by name" in the GRID panel's title strip: rows that
//! mirror the Drum Machine on the track selected in Bitwig, through the Drumany Helper script
//! (see [`crate::bitwig`]; the rules are in [`crate::kit`]). Also the match after a MIDI import.
//!
//! The question to Bitwig runs on its own short-lived thread (it waits up to half a second); the
//! GUI looks for the answer each frame and applies it here, on the GUI thread. Never the audio
//! thread.

use crate::bitwig::{self, FetchError, Reply};
use crate::editor::BUTTON_FONT_SIZE;
use crate::i18n::t;
use crate::kit::{self, Outcome, Rows};
use crate::pattern::Pattern;
use crate::theme::WARNING_TEXT;
use crate::widgets::{text_button, text_width, DIM_TEXT};
use nih_plug_egui::egui::{self, Align2, FontId, Id, Pos2, Rect, Sense, Vec2};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Room on each side of a button's text.
const BUTTON_PADDING: f32 = 10.0;
const BUTTON_HEIGHT: f32 = 16.0;
const BUTTON_GAP: f32 = 6.0;
/// Room left free around the panel title in the middle of the strip.
const TITLE_ROOM: f32 = 90.0;

/// GUI-only state, not saved with the plugin.
#[derive(Default)]
pub struct PadsUi {
    /// The question on its way: the thread puts the answer here. (A mutex, not a channel: the
    /// editor's state must be shareable between threads.)
    pending: Option<(Action, Answer)>,
    status: Option<Status>,
    /// Rows marked "no pad": (row, its note, its name) when marked. The mark goes once the
    /// row's note or name changes.
    no_pad: Vec<(usize, u8, String)>,
}

type Answer = Arc<Mutex<Option<Result<Reply, FetchError>>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Names,
    Match,
    /// Match by name right after a MIDI import, if Drumany Helper answers.
    MatchAfterImport,
}

/// What the last fetch did, next to the buttons.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub text: String,
    /// The whole story, when the text is short of it.
    pub tooltip: Option<String>,
    pub warning: bool,
}

impl Status {
    fn info(text: String) -> Self {
        Self {
            text,
            tooltip: None,
            warning: false,
        }
    }

    fn warning(text: String) -> Self {
        Self {
            text,
            tooltip: None,
            warning: true,
        }
    }
}

impl PadsUi {
    /// Is `row` marked "no pad" (and still the row that was marked)?
    pub fn is_no_pad(&self, pattern: &Pattern, row: usize) -> bool {
        self.no_pad.iter().any(|(r, note, name)| {
            *r == row && pattern.note(row) == *note && pattern.name(row) == *name
        })
    }

    /// Ask Bitwig and match the rows to the kit, after a MIDI import.
    pub fn match_after_import(&mut self) {
        start(Action::MatchAfterImport, self);
    }

    /// As if Bitwig had just answered "Match by name" after an import.
    #[cfg(test)]
    pub fn answer_for_test(&mut self, reply: Reply) {
        let answer: Answer = Arc::new(Mutex::new(Some(Ok(reply))));
        self.pending = Some((Action::MatchAfterImport, answer));
    }

    #[cfg(test)]
    /// After a fetch with no reply (or a match that missed rows), with Undo, for the editor
    /// preview.
    pub fn preview(no_reply: bool, pattern: &Pattern) -> Self {
        let result = if no_reply {
            Err(FetchError::NoReply)
        } else {
            Ok(Reply {
                track: "Drums".into(),
                pads: [
                    (36, "BD"),
                    (38, "SD"),
                    (42, "CH"),
                    (46, "OH"),
                    (49, "Crash"),
                ]
                .map(|(note, name)| bitwig::Pad {
                    note,
                    name: name.into(),
                })
                .to_vec(),
            })
        };
        let mut pads = Self::default();
        finish(Action::Match, pattern, result, &mut pads);
        pads
    }
}
/// The buttons and status in the title strip `strip` (the panel's own title is in the middle); the
/// status stops at `right`.
pub fn draw(ui: &egui::Ui, strip: Rect, s: f32, right: f32, pads: &mut PadsUi) {
    let height = BUTTON_HEIGHT * s;
    // Each button as wide as its text needs, in either language.
    let button = |x: f32, label: &str| {
        Rect::from_min_size(
            Pos2::new(x, strip.center().y - height / 2.0),
            Vec2::new(text_width(ui, s, label) + 2.0 * BUTTON_PADDING * s, height),
        )
    };
    let idle = pads.pending.is_none();
    let mut x = strip.left();
    for (action, id, label, tip) in [
        (
            Action::Names,
            "pads-names",
            t().get_pad_names,
            t().get_pad_names_tip,
        ),
        (
            Action::Match,
            "pads-match",
            t().match_by_name,
            t().match_by_name_tip,
        ),
    ] {
        let busy = pads.pending.as_ref().is_some_and(|(a, _)| *a == action);
        let rect = button(x, label);
        if text_button(ui, s, id, rect, label, busy, idle) {
            start(action, pads);
        }
        crate::help::tip_at(ui, rect, id, tip);
        x = rect.right() + BUTTON_GAP * s;
    }

    let status = if pads.pending.is_some() {
        Some(Status::info(t().asking_bitwig.into()))
    } else {
        pads.status.clone()
    };
    if let Some(status) = status {
        let area = strip
            .with_min_x((strip.center().x + TITLE_ROOM / 2.0 * s).max(x + BUTTON_GAP * s))
            .with_max_x(right);
        // Too long for the room: it ends in "…" (the tooltip has it whole).
        let font = FontId::proportional(BUTTON_FONT_SIZE * s);
        let (shown, _) = crate::editor::fit_with_ellipsis(ui, &status.text, &font, area.width());
        ui.painter().with_clip_rect(area).text(
            Pos2::new(area.left(), area.center().y),
            Align2::LEFT_CENTER,
            shown,
            font,
            if status.warning {
                WARNING_TEXT
            } else {
                DIM_TEXT
            },
        );
        let response = ui.interact(area, Id::new("pads-status"), Sense::hover());
        response.on_hover_text(status.tooltip.as_deref().unwrap_or(&status.text));
    }
}

/// Ask Bitwig, on a thread of its own.
fn start(action: Action, pads: &mut PadsUi) {
    let answer: Answer = Arc::default();
    let to = answer.clone();
    let spawned = std::thread::Builder::new()
        .name("drumany-pads".into())
        .spawn(move || {
            let result = bitwig::fetch(bitwig::HELPER_PORT, bitwig::TIMEOUT);
            if let Ok(mut slot) = to.lock() {
                *slot = Some(result);
            }
        });
    match spawned {
        Ok(_) => pads.pending = Some((action, answer)),
        Err(e) => pads.status = Some(Status::warning((t().could_not_ask)(&e.to_string()))),
    }
}

/// The answer, once it is there. Every frame, whatever is shown.
pub fn poll(ctx: &egui::Context, pattern: &Pattern, pads: &mut PadsUi) {
    let Some((action, answer)) = &pads.pending else {
        return;
    };
    // A poisoned lock: the thread died, so no answer is coming.
    let taken = answer.lock().ok().map(|mut slot| slot.take());
    let result = match taken {
        Some(Some(result)) => result,
        Some(None) if Arc::strong_count(answer) > 1 => {
            ctx.request_repaint_after(Duration::from_millis(30));
            return;
        }
        _ => Err(FetchError::NoReply),
    };
    let action = *action;
    pads.pending = None;
    finish(action, pattern, result, pads);
}

/// Apply Bitwig's answer: the rows, Undo, the "no pad" marks and the status.
fn finish(action: Action, pattern: &Pattern, result: Result<Reply, FetchError>, pads: &mut PadsUi) {
    let after_import = action == Action::MatchAfterImport;
    let reply = match result {
        Ok(reply) => reply,
        Err(FetchError::NoReply) if after_import => {
            pads.status = Some(Status {
                text: (t().not_matched_after_import)(t().helper_not_answering),
                tooltip: Some(t().no_reply_tooltip.into()),
                warning: false,
            });
            return;
        }
        Err(FetchError::NoReply) => {
            pads.status = Some(Status {
                text: t().no_reply.into(),
                tooltip: Some(t().no_reply_tooltip.into()),
                warning: true,
            });
            return;
        }
        Err(FetchError::Invalid(e)) => {
            pads.status = Some(Status::warning((t().bad_reply)(&e)));
            return;
        }
        Err(FetchError::Network(e)) => {
            pads.status = Some(Status::warning((t().network_error)(&e)));
            return;
        }
    };
    let prefix = if after_import { t().import_matched } else { "" };
    let from = format!("{prefix}{}", (t().from_track)(&reply.track));
    if reply.track.is_empty() {
        pads.status = Some(if after_import {
            Status::info((t().not_matched_after_import)(t().no_track))
        } else {
            Status::warning(t().no_track.into())
        });
        return;
    }
    if reply.pads.is_empty() {
        let text = format!("{from} – {}", t().no_drum_machine);
        pads.status = Some(if after_import {
            Status::info(text)
        } else {
            Status::warning(text)
        });
        return;
    }

    let before = Rows::of(pattern);
    let outcome = match action {
        Action::Names => kit::fetch_names(&before, &reply.pads),
        Action::Match | Action::MatchAfterImport => kit::match_kit(&before, &reply.pads),
    };
    let after = outcome.rows.clone().expect("rows afterwards");
    if after != before {
        after.write_to(pattern);
        // A step in the Undo history; after an import, part of the import's step.
        match action {
            Action::Names => crate::history::label(t().get_pad_names.into()),
            Action::Match => crate::history::label(t().match_by_name.into()),
            Action::MatchAfterImport => crate::history::join_last(),
        }
    }
    pads.no_pad = outcome
        .no_pad
        .iter()
        .map(|&row| (row, after.notes[row], after.names[row].clone()))
        .collect();
    pads.status = Some(status(action, &from, &outcome));
}

/// "From track: Drums – 9 matched, 1 merged, 3 new from kit, 1 with no pad", and the
/// details.
fn status(action: Action, from: &str, outcome: &Outcome) -> Status {
    let text = t();
    let mut parts = vec![match action {
        Action::Names => (text.got_pad_names_count)(outcome.matched.len()),
        _ => (text.matched_count)(outcome.matched.len()),
    }];
    if !outcome.merged.is_empty() {
        parts.push((text.merged_count)(outcome.merged.len()));
    }
    if !outcome.added.is_empty() {
        parts.push((text.added_count)(outcome.added.len()));
    }
    if !outcome.accents.is_empty() {
        parts.push((text.accent_notes_count)(outcome.accents.len()));
    }
    if !outcome.no_pad.is_empty() {
        parts.push((text.no_pad_count)(outcome.no_pad.len()));
    }
    let mut details = vec![from.to_owned()];
    if let Some(kit) = &outcome.kit_name {
        details.push((text.kit_name_removed)(kit));
    }
    let mut section = |title: &str, list: &[String]| {
        if !list.is_empty() {
            details.push(format!("\n{title}:\n{}", list.join("\n")));
        }
    };
    let titles = match action {
        Action::Names => text.got_pad_names_title,
        _ => text.matched_title,
    };
    section(titles, &outcome.matched);
    section(text.merged_title, &outcome.merged);
    section(text.cleared_title, &outcome.cleared);
    section(text.added_title, &outcome.added);
    section(text.accent_notes_title, &outcome.accents);
    let missing: Vec<String> = outcome
        .no_pad
        .iter()
        .filter_map(|&row| {
            let rows = outcome.rows.as_ref()?;
            Some(format!(
                "{} ({})",
                rows.names[row],
                crate::pattern::note_name(rows.notes[row])
            ))
        })
        .collect();
    section(text.no_pad_title, &missing);
    Status {
        text: format!("{from} – {}", parts.join(", ")),
        tooltip: Some(details.join("\n")),
        warning: !outcome.no_pad.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitwig::Pad;

    fn reply(pads: &[(u8, &str)]) -> Result<Reply, FetchError> {
        Ok(Reply {
            track: "Drums".into(),
            pads: pads
                .iter()
                .map(|&(note, name)| Pad {
                    note,
                    name: name.into(),
                })
                .collect(),
        })
    }

    #[test]
    fn matching_reports_and_marks_the_rows_without_a_pad() {
        let pattern = Pattern::default();
        // A row with steps the kit has no pad for.
        pattern.set_name(5, "Cowbell");
        pattern.slot(2).set_step(5, 3, true);
        let mut pads = PadsUi::default();
        finish(
            Action::Match,
            &pattern,
            reply(&[
                (36, "BD"),
                (40, "SD"),
                (42, "Closed Hat"),
                (46, "Open Hat"),
                (49, "Crash"),
            ]),
            &mut pads,
        );
        let status = pads.status.clone().unwrap();
        assert!(status.warning);
        assert_eq!(
            status.text,
            "From track: Drums – 4 matched, 1 new from kit, 1 with no pad"
        );
        assert!(status
            .tooltip
            .unwrap()
            .contains("No pad (has steps, kept in red):\nCowbell"));
        // Kit rows in note order, Cowbell after them, then blank rows.
        assert_eq!(
            &pattern.names()[..7],
            ["BD", "SD", "Closed Hat", "Open Hat", "Crash", "Cowbell", ""]
        );
        assert!(pads.is_no_pad(&pattern, 5));
        assert!(!pads.is_no_pad(&pattern, 4));
        assert!(pattern.slot(2).is_on(5, 3));
        // Renaming the row takes the mark away.
        pattern.set_name(5, "Agogo");
        assert!(!pads.is_no_pad(&pattern, 5));
    }

    #[test]
    fn the_kit_name_left_out_is_in_the_tooltip() {
        let pattern = Pattern::default();
        let mut pads = PadsUi::default();
        let kit = [
            (36, "Kick Berlin 512 Hard"),
            (38, "Snare Berlin 512 Center"),
            (42, "Hi-Hat Berlin 512 Closed"),
            (46, "Hi-Hat Berlin 512 Open"),
        ];
        finish(Action::Match, &pattern, reply(&kit), &mut pads);
        let tooltip = pads.status.unwrap().tooltip.unwrap();
        assert!(
            tooltip.contains("Kit name left out of the row names: Berlin 512"),
            "{tooltip}"
        );
        assert!(
            tooltip.contains("HH Closed > Hi-Hat Berlin 512 Closed"),
            "{tooltip}"
        );
        assert_eq!(pattern.name(2), "Hi-Hat Closed");
    }

    #[test]
    fn the_status_is_in_the_language_in_use() {
        let pattern = Pattern::default();
        let mut pads = PadsUi::default();
        crate::i18n::set_lang(crate::i18n::Lang::Sv);
        finish(Action::Names, &pattern, reply(&[]), &mut pads);
        crate::i18n::set_lang(crate::i18n::Lang::En);
        assert_eq!(
            pads.status.unwrap().text,
            "Från spår: Drums – ingen Drum Machine"
        );
    }

    #[test]
    fn no_reply_says_how_to_add_the_script_and_changes_nothing() {
        let pattern = Pattern::default();
        let mut pads = PadsUi::default();
        finish(Action::Match, &pattern, Err(FetchError::NoReply), &mut pads);
        let status = pads.status.clone().unwrap();
        assert!(status.warning);
        assert!(status.text.contains("Drumany Helper"));
        assert!(status
            .tooltip
            .unwrap()
            .contains("Settings > Controllers > Add controller > Drumany > Drumany Helper"));
        assert_eq!(pattern.notes(), crate::pattern::DEFAULT_NOTES);
        finish(Action::Names, &pattern, reply(&[]), &mut pads);
        assert_eq!(
            pads.status.unwrap().text,
            "From track: Drums – no Drum Machine"
        );
        // After an import, no reply is no news.
        let mut pads = PadsUi::default();
        finish(
            Action::MatchAfterImport,
            &pattern,
            Err(FetchError::NoReply),
            &mut pads,
        );
        assert!(!pads.status.unwrap().warning);
    }

    #[test]
    fn get_and_match_are_steps_in_the_history_that_undo_puts_back() {
        use crate::history::{FrameInput, History, Snapshot};
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let pattern = Pattern::default();
        pattern.slot(1).set_step(3, 7, true);
        let before = Snapshot::of(&pattern);
        let mut history = History::default();
        for (action, label) in [
            (Action::Match, "Match by name"),
            (Action::Names, "Get pad names"),
        ] {
            let mut pads = PadsUi::default();
            let answer: Answer = Arc::new(Mutex::new(Some(reply(&[
                (36, "BD"),
                (51, "Ride"),
                (60, "Zap"),
            ]))));
            pads.pending = Some((action, answer));
            history.begin(&pattern);
            poll(&egui::Context::default(), &pattern, &mut pads);
            history.end(&pattern, FrameInput::default());
            assert_eq!(history.undo_label(), Some(label));
            assert_ne!(Snapshot::of(&pattern), before);
            history.undo(&pattern);
            assert_eq!(Snapshot::of(&pattern), before);
        }
    }
}
