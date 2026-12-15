//! The row above the grid for patterns A–H: one button per pattern, the shown pattern's length,
//! Rate (Follow or its own), Auto-Advance bars and "In chain", Auto-Advance and "Follow
//! playback", and Copy / Paste / Clear for the shown pattern. (Texts: [`crate::i18n`].)
//!
//! - A–H: a pattern with its own Rate shows it in the corner, short ("1/8", "16T"; the tooltip
//!   says it whole), the shown pattern has a frame, the playing one a small amber bar, a queued one
//!   blinks softly until it starts, empty ones are dimmed.
//! - Click: show (and edit) that pattern. Without Auto-Advance or MIDI control it is also queued:
//!   it starts at the next bar (or right away while the transport is stopped).
//! - Drag (Linux, Windows): the pattern as a MIDI clip, onto Bitwig ([`crate::drag_out`]); `draw` says
//!   which pattern to drag, the editor writes the file and starts the drag.
//! - Under each button its control note. With MIDI control on, "Playing" shows the playing
//!   pattern, or "–" when Gate has no note held.
//!
//! [`draw_midi_settings`] draws the MIDI control settings, right-aligned in the import row.

use crate::editor::{corner_radius, BUTTON_FONT_SIZE};
use crate::help;
use crate::history::History;
use crate::i18n::t;
use crate::midi_control::{clear_of_control, control_index, Quantize, MAX_BASE_NOTE};
use crate::pattern::{
    note_name, parse_note, Pattern, MAX_BARS, NUM_PATTERNS, NUM_STEPS, PATTERN_NAMES,
};
use crate::state::SlotState;
use crate::theme::{BLUE, BUTTON_HOVER, BUTTON_OFF, ORANGE, TEXT};
use crate::widgets::{parse_number, stepper, stepper_width, text_button, text_width, DIM_TEXT};
use nih_plug_egui::egui::{self, Align2, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

const PATTERN_BUTTON_WIDTH: f32 = 26.0;
/// Room under the A–H buttons for their control notes.
pub const NOTE_LABEL_HEIGHT: f32 = 12.0;
const NOTE_LABEL_FONT_SIZE: f32 = 9.0;
/// A pattern's own Rate, in the corner of its A–H button.
const RATE_LABEL_FONT_SIZE: f32 = 7.0;
/// Room between a pattern letter and the Rate label beside it.
const RATE_LABEL_GAP: f32 = 2.5;
/// The letter never goes nearer the button's left edge than this.
const LETTER_MIN_INSET: f32 = 1.0;
const GAP: f32 = 4.0;
const GROUP_GAP: f32 = 12.0;
/// Text buttons get this much room on each side of their text.
const BUTTON_PADDING: f32 = 6.0;
/// The Undo / Redo arrow buttons' width, and the room between them and Copy.
const ARROW_BUTTON_WIDTH: f32 = 26.0;
const HISTORY_GAP: f32 = 10.0;
const FRAME_WIDTH: f32 = 1.5;
/// The playing pattern's mark: a bar at the bottom of its button.
const PLAYING_MARK_HEIGHT: f32 = 3.0;
const PLAYING_MARK_INSET: f32 = 6.0;
/// Queued: the fill pulses towards amber this many times a second, between these strengths.
const BLINK_HZ: f64 = 1.2;
const BLINK_MIN: f32 = 0.12;
const BLINK_MAX: f32 = 0.38;

/// GUI-only pattern state, not saved with the plugin.
pub struct PatternBarUi {
    /// The pattern shown and edited in the grid.
    pub shown: usize,
    clipboard: Option<SlotState>,
    /// The playing pattern last frame, to follow changes ("Follow playback").
    last_playing: usize,
    /// The press on A–H or the A–H handle has become a drag (until the button is up).
    pub drag_started: bool,
}

impl PatternBarUi {
    pub fn new(pattern: &Pattern) -> Self {
        Self {
            shown: pattern.playing(),
            clipboard: None,
            last_playing: pattern.playing(),
            drag_started: false,
        }
    }

    /// "Follow playback": when the playing pattern changes, show it. Between changes any
    /// pattern can be shown.
    pub fn follow(&mut self, pattern: &Pattern) {
        let playing = pattern.playing();
        if pattern.follow() && playing != self.last_playing {
            self.shown = playing;
        }
        self.last_playing = playing;
    }
}

/// A button sized to its text, at `x`. Returns (clicked, x after it).
#[allow(clippy::too_many_arguments)]
fn sized_button(
    ui: &egui::Ui,
    s: f32,
    id: &str,
    x: f32,
    rect: Rect,
    text: &str,
    active: bool,
    enabled: bool,
) -> (bool, f32) {
    let width = text_width(ui, s, text) + 2.0 * BUTTON_PADDING * s;
    let button = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(width, rect.height()));
    let clicked = text_button(ui, s, id, button, text, active, enabled);
    (clicked, button.right())
}

/// The PATTERN row. Returns the pattern to drag out, when a press on its button has just become
/// a drag.
pub fn draw(
    ui: &egui::Ui,
    rect: Rect,
    s: f32,
    pattern: &Pattern,
    running: bool,
    bar: &mut PatternBarUi,
    history: &mut History,
) -> Option<usize> {
    let mut drag = None;
    let h = rect.height();
    let playing = pattern.playing();
    let queued = pattern.queued();
    let auto = pattern.auto_advance();
    let midi = pattern.midi_control();
    let silent = midi && pattern.is_silent();
    let base_note = pattern.midi_base_note();

    // A–H.
    let mut x = rect.left();
    for (p, name) in PATTERN_NAMES.iter().enumerate() {
        let button = Rect::from_min_size(
            Pos2::new(x, rect.top()),
            Vec2::new(PATTERN_BUTTON_WIDTH * s, h),
        );
        x = button.right() + GAP * s;
        // (A drag needs the press followed past the click distance: not on macOS yet.)
        let sense = if crate::drag_out::supported() {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let mut response = ui.interact(button, Id::new(("pattern", p)), sense);
        if let Some(rate) = pattern.slot(p).rate() {
            response = response.on_hover_text(format!("{} {}", t().rate, crate::rate::label(rate)));
        }
        if crate::drag_out::supported() {
            response = help::tip(response, t().pattern_drag_tip);
            if crate::drag_out::starts(ui, &response, &mut bar.drag_started) {
                drag = Some(p);
            }
        }
        if response.clicked() {
            bar.shown = p;
            // Auto-Advance or MIDI decides what plays: a click only shows.
            if !auto && !midi {
                if !running {
                    // Nothing is playing: it's simply the pattern to start with.
                    pattern.set_playing(p);
                    pattern.queue(None);
                } else if p == playing {
                    pattern.queue(None);
                } else {
                    pattern.queue(Some(p));
                }
            }
        }

        let mut fill = if response.hovered() {
            BUTTON_HOVER
        } else {
            BUTTON_OFF
        };
        if queued == Some(p) {
            let t = ui.input(|i| i.time);
            let wave = (0.5 + 0.5 * (t * BLINK_HZ * std::f64::consts::TAU).sin()) as f32;
            fill = fill.lerp_to_gamma(ORANGE, BLINK_MIN + (BLINK_MAX - BLINK_MIN) * wave);
            ui.ctx().request_repaint();
        }
        let painter = ui.painter();
        painter.rect_filled(button, corner_radius(s), fill);
        let text_color = if pattern.slot(p).is_empty() {
            DIM_TEXT
        } else {
            TEXT
        };
        // Its own Rate, small and short ("1/8", "16T") in the top right corner (none while it
        // follows the parameter; the tooltip says it whole), and the letter moved left as far as it takes to
        // keep clear of it.
        let rate_label = pattern.slot(p).rate().map(|rate| {
            painter.text(
                Pos2::new(button.right() - 1.0 * s, button.top() + 0.5 * s),
                Align2::RIGHT_TOP,
                crate::rate::short_label(rate),
                FontId::proportional(RATE_LABEL_FONT_SIZE * s),
                BLUE,
            )
        });
        let letter_x = letter_center_x(ui, s, button, name, rate_label);
        #[cfg_attr(not(test), allow(unused_variables))]
        let letter = painter.text(
            Pos2::new(letter_x, button.center().y),
            Align2::CENTER_CENTER,
            *name,
            FontId::proportional(BUTTON_FONT_SIZE * s),
            text_color,
        );
        #[cfg(test)]
        if let Some(label) = rate_label {
            layout::log(letter, label);
        }
        // Its control note, under the button.
        painter.text(
            Pos2::new(button.center().x, button.bottom() + 1.0 * s),
            Align2::CENTER_TOP,
            note_name(base_note + p as u8),
            FontId::proportional(NOTE_LABEL_FONT_SIZE * s),
            DIM_TEXT,
        );
        if p == playing && !silent {
            let mark = Rect::from_min_max(
                Pos2::new(
                    button.left() + PLAYING_MARK_INSET * s,
                    button.bottom() - PLAYING_MARK_HEIGHT * s,
                ),
                Pos2::new(button.right() - PLAYING_MARK_INSET * s, button.bottom()),
            );
            painter.rect_filled(mark, corner_radius(s), ORANGE);
        }
        if p == bar.shown {
            painter.rect_stroke(
                button,
                corner_radius(s),
                Stroke::new(FRAME_WIDTH * s, TEXT),
                StrokeKind::Inside,
            );
        }
    }
    if midi {
        // What MIDI plays, "–" for none (Gate, no note held).
        let text = if silent {
            t().playing_none.to_owned()
        } else {
            (t().playing)(PATTERN_NAMES[playing])
        };
        let left = x + (GROUP_GAP - GAP) * s / 2.0;
        let drawn = ui.painter().text(
            Pos2::new(left, rect.center().y),
            Align2::LEFT_CENTER,
            &text,
            FontId::proportional(BUTTON_FONT_SIZE * s),
            TEXT,
        );
        let room = text_width(ui, s, &(t().playing)("H"));
        crate::widgets::log_text(
            &text,
            Rect::from_min_size(
                Pos2::new(left, rect.top()),
                Vec2::new(room + 1.0, rect.height()),
            ),
            drawn,
            false,
        );
        x += room + (GROUP_GAP - GAP) * s;
    }
    x += (GROUP_GAP - GAP) * s;

    // The shown pattern's settings.
    let slot = pattern.slot(bar.shown);
    let length = slot.length();
    let (new, next_x) = stepper(
        ui,
        s,
        "pattern-length",
        x,
        rect.top(),
        h,
        t().length,
        length,
        1,
        NUM_STEPS,
        &length.to_string(),
        &parse_number,
    );
    tip_stepper(
        ui,
        rect,
        x,
        next_x,
        "pattern-length",
        t().pattern_length_tip,
    );
    if let Some(length) = new {
        slot.set_length(length);
    }
    x = next_x + GROUP_GAP * s;
    // Rate: Follow (the Rate parameter), then 1/1 … 1/32T. Stored as 0 = Follow, 1–9.
    let rate = slot.rate().map_or(0, |r| r as usize + 1);
    let (new, next_x) = stepper(
        ui,
        s,
        "pattern-rate",
        x,
        rect.top(),
        h,
        t().rate,
        rate,
        0,
        crate::rate::RATES,
        &rate_text(slot.rate()),
        &parse_rate,
    );
    tip_stepper(ui, rect, x, next_x, "pattern-rate", t().pattern_rate_tip);
    if let Some(rate) = new {
        slot.set_rate(rate.checked_sub(1).map(|r| r as i32));
    }
    x = next_x + GROUP_GAP * s;
    let bars = slot.bars();
    let (new, next_x) = stepper(
        ui,
        s,
        "pattern-bars",
        x,
        rect.top(),
        h,
        t().bars,
        bars,
        1,
        MAX_BARS as usize,
        &bars.to_string(),
        &parse_number,
    );
    tip_stepper(ui, rect, x, next_x, "pattern-bars", t().bars_tip);
    if let Some(bars) = new {
        slot.set_bars(bars);
    }
    x = next_x + GAP * s;
    let (clicked, next_x) = sized_button(
        ui,
        s,
        "pattern-chain",
        x,
        rect,
        t().in_chain,
        slot.in_chain(),
        true,
    );
    tip_span(ui, rect, x, next_x, "pattern-chain", t().in_chain_tip);
    if clicked {
        slot.set_in_chain(!slot.in_chain());
    }
    x = next_x + GROUP_GAP * s;

    // Global switches.
    let (clicked, next_x) =
        sized_button(ui, s, "auto-advance", x, rect, t().auto_advance, auto, true);
    tip_span(ui, rect, x, next_x, "auto-advance", t().auto_advance_tip);
    if clicked {
        pattern.set_auto_advance(!auto);
        pattern.queue(None);
    }
    x = next_x + GAP * s;
    let follow = pattern.follow();
    let (clicked, next_x) =
        sized_button(ui, s, "follow", x, rect, t().follow_playback, follow, true);
    tip_span(ui, rect, x, next_x, "follow", t().follow_tip);
    if clicked {
        pattern.set_follow(!follow);
        if !follow {
            bar.shown = playing;
        }
    }

    // Undo / Redo, Copy / Paste / Clear, from the right.
    let mut right = rect.right();
    let mut right_button = |text: &str| {
        let width = text_width(ui, s, text) + 2.0 * BUTTON_PADDING * s;
        let button = Rect::from_min_max(
            Pos2::new(right - width, rect.top()),
            Pos2::new(right, rect.bottom()),
        );
        right = button.left() - GAP * s;
        button
    };
    let clear = right_button(t().clear);
    let paste = right_button(t().paste);
    let copy = right_button(t().copy);
    right -= (HISTORY_GAP - GAP) * s;
    let arrow = Vec2::new(ARROW_BUTTON_WIDTH * s, h);
    let redo = Rect::from_min_size(Pos2::new(right - arrow.x, rect.top()), arrow);
    let undo = redo.translate(Vec2::new(-(arrow.x + GAP * s), 0.0));
    history_buttons(ui, s, undo, redo, pattern, history);
    for (id, button, tip) in [
        ("copy", copy, t().copy_tip),
        ("paste", paste, t().paste_tip),
        ("clear", clear, t().clear_tip),
    ] {
        help::tip_at(ui, button, id, tip);
    }
    if text_button(ui, s, "pattern-copy", copy, t().copy, false, true) {
        bar.clipboard = Some(slot.snapshot());
    }
    if text_button(
        ui,
        s,
        "pattern-paste",
        paste,
        t().paste,
        false,
        bar.clipboard.is_some(),
    ) {
        if let Some(copied) = &bar.clipboard {
            slot.set_content(copied);
            crate::history::label((t().undo_paste)(PATTERN_NAMES[bar.shown]));
        }
    }
    if text_button(ui, s, "pattern-clear", clear, t().clear, false, true) {
        slot.clear();
        crate::history::label((t().undo_clear)(PATTERN_NAMES[bar.shown]));
    }

    debug_assert!(bar.shown < NUM_PATTERNS);
    drag
}

/// "Follow" or "1/16T".
/// Where a pattern letter's centre goes: the button's centre, or as far left as it takes to stay
/// [`RATE_LABEL_GAP`] clear of the Rate label in the corner (but never past the button's left
/// padding).
fn letter_center_x(ui: &egui::Ui, s: f32, button: Rect, letter: &str, label: Option<Rect>) -> f32 {
    let Some(label) = label else {
        return button.center().x;
    };
    let width = ui.fonts(|fonts| {
        fonts
            .layout_no_wrap(
                letter.to_owned(),
                FontId::proportional(BUTTON_FONT_SIZE * s),
                TEXT,
            )
            .size()
            .x
    });
    let clear = label.left() - RATE_LABEL_GAP * s - width / 2.0;
    button
        .center()
        .x
        .min(clear)
        .max(button.left() + LETTER_MIN_INSET * s + width / 2.0)
}

/// A pattern's Rate typed in, as the stepper counts it (0 = Follow, then 1/1 … 1/32T): "Follow" (in
/// either language), or a Rate as [`crate::rate::parse`] reads it.
fn parse_rate(text: &str) -> Option<i64> {
    let follow = crate::i18n::Lang::ALL
        .iter()
        .any(|lang| lang.text().follow.eq_ignore_ascii_case(text) || lang.text().follow == text);
    if follow {
        return Some(0);
    }
    crate::rate::parse(text).map(|i| i as i64 + 1)
}

fn rate_text(rate: Option<i32>) -> String {
    rate.map_or_else(
        || t().follow.to_owned(),
        |r| crate::rate::label(r).to_owned(),
    )
}

/// A reset note typed in, as the stepper counts it (0 = Off, then the notes): "Off" (in either
/// language), or a note as [`parse_note`] reads it.
fn parse_reset_note(text: &str) -> Option<i64> {
    let off = crate::i18n::Lang::ALL
        .iter()
        .any(|lang| lang.text().reset_note_off.eq_ignore_ascii_case(text));
    if off {
        return Some(0);
    }
    parse_note(text).map(|note| note.clamp(0, 127) + 1)
}

/// The reset note after its stepper went from `old` to `new` (0 = Off, then the notes), stepping
/// over the eight control notes from `base`. Turned on with a step up, it is the first note after
/// them.
fn stepped_reset_note(old: usize, new: usize, base: u8) -> Option<u8> {
    if old == 0 && new == 1 {
        return Some(clear_of_control(base, base));
    }
    let note = new.checked_sub(1)? as u8;
    if new < old && control_index(note, base).is_some() {
        return base.checked_sub(1);
    }
    Some(clear_of_control(note, base))
}

/// MIDI control settings, right-aligned in `rect`: MIDI control, Gate/Latch, Bar/Step/Immediate,
/// Start note, Reset note and Pass through. Returns the left edge of what it drew.
pub fn draw_midi_settings(ui: &egui::Ui, rect: Rect, s: f32, pattern: &Pattern) -> f32 {
    let h = rect.height();
    let width = |text: &str| text_width(ui, s, text) + 2.0 * BUTTON_PADDING * s;
    let modes = ["Gate", "Latch"];
    let quantize_labels = Quantize::ALL.map(Quantize::label);
    let group = |labels: &[&str]| {
        labels.iter().map(|l| width(l)).sum::<f32>() + (labels.len() - 1) as f32 * GAP * s
    };
    let total = width(t().midi_control)
        + group(&modes)
        + group(&quantize_labels)
        + stepper_width(ui, s, t().base_note, h)
        + stepper_width(ui, s, t().reset_note, h)
        + width(t().pass_through)
        + 5.0 * GROUP_GAP * s;
    let left = rect.right() - total;
    let mut x = left;

    let control = pattern.midi_control();
    let (clicked, next) = sized_button(
        ui,
        s,
        "midi-control",
        x,
        rect,
        t().midi_control,
        control,
        true,
    );
    tip_span(ui, rect, x, next, "midi-control", t().midi_control_tip);
    if clicked {
        pattern.set_midi_control(!control);
    }
    x = next + GROUP_GAP * s;

    let latch = pattern.midi_latch();
    for (i, label) in modes.iter().enumerate() {
        let is_latch = i == 1;
        let (clicked, next) = sized_button(ui, s, label, x, rect, label, latch == is_latch, true);
        let tip = if is_latch {
            t().latch_tip
        } else {
            t().gate_tip
        };
        tip_span(ui, rect, x, next, label, tip);
        if clicked {
            pattern.set_midi_latch(is_latch);
        }
        x = next + GAP * s;
    }
    x += (GROUP_GAP - GAP) * s;

    let quantize = pattern.midi_quantize();
    for q in Quantize::ALL {
        let (clicked, next) = sized_button(ui, s, q.key(), x, rect, q.label(), quantize == q, true);
        tip_span(ui, rect, x, next, q.key(), t().quantize_tip);
        if clicked {
            pattern.set_midi_quantize(q);
        }
        x = next + GAP * s;
    }
    x += (GROUP_GAP - GAP) * s;

    let base = pattern.midi_base_note() as usize;
    let (new, next) = stepper(
        ui,
        s,
        "midi-base-note",
        x,
        rect.top(),
        h,
        t().base_note,
        base,
        0,
        MAX_BASE_NOTE as usize,
        &note_name(base as u8),
        &parse_note,
    );
    tip_stepper(ui, rect, x, next, "midi-base-note", t().base_note_tip);
    if let Some(note) = new {
        pattern.set_midi_base_note(note as u8);
    }
    x = next + GROUP_GAP * s;

    // 0 is Off, then the notes 0–127.
    let reset_note = pattern.reset_note();
    let value = reset_note.map_or(0, |note| note as usize + 1);
    let (new, next) = stepper(
        ui,
        s,
        "midi-reset-note",
        x,
        rect.top(),
        h,
        t().reset_note,
        value,
        0,
        128,
        &reset_note.map_or_else(|| t().reset_note_off.to_owned(), note_name),
        &parse_reset_note,
    );
    tip_stepper(ui, rect, x, next, "midi-reset-note", t().reset_note_tip);
    if let Some(new) = new {
        pattern.set_reset_note(stepped_reset_note(value, new, pattern.midi_base_note()));
    }
    x = next + GROUP_GAP * s;

    let thru = pattern.midi_thru();
    let (clicked, next) = sized_button(ui, s, "midi-thru", x, rect, t().pass_through, thru, true);
    tip_span(ui, rect, x, next, "midi-thru", t().pass_through_tip);
    if clicked {
        pattern.set_midi_thru(!thru);
    }
    left
}

/// A help tip over what was drawn from `x` to `right` in the bar `rect`.
fn tip_span(ui: &egui::Ui, rect: Rect, x: f32, right: f32, id: &str, text: &str) {
    let span = Rect::from_min_max(Pos2::new(x, rect.top()), Pos2::new(right, rect.bottom()));
    help::tip_at(ui, span, id, text);
}

/// [`tip_span`] for a number box: `text`, then how the box is used.
fn tip_stepper(ui: &egui::Ui, rect: Rect, x: f32, right: f32, id: &str, text: &str) {
    let text = format!("{text}\n\n{}", t().stepper_use);
    tip_span(ui, rect, x, right, id, &text);
}

/// Undo and Redo as curved arrows: dimmed when there is nothing to undo or redo, the tooltip says
/// what.
fn history_buttons(
    ui: &egui::Ui,
    s: f32,
    undo_rect: Rect,
    redo_rect: Rect,
    pattern: &Pattern,
    history: &mut History,
) {
    let undo_label = history.undo_label().map(str::to_owned);
    let redo_label = history.redo_label().map(str::to_owned);
    let buttons = [
        (
            false,
            undo_rect,
            undo_label,
            t().undo_tooltip,
            t().nothing_to_undo,
        ),
        (
            true,
            redo_rect,
            redo_label,
            t().redo_tooltip,
            t().nothing_to_redo,
        ),
    ];
    for (redo, rect, label, tooltip, nothing) in buttons {
        let id = if redo { "history-redo" } else { "history-undo" };
        let enabled = label.is_some();
        let tip = label.as_deref().map_or_else(|| nothing.to_owned(), tooltip);
        let response =
            crate::widgets::arrow_button(ui, s, id, rect, redo, enabled).on_hover_text(tip);
        // For the layout test: the arrows take room like a button.
        crate::widgets::log_text(if redo { "Redo" } else { "Undo" }, rect, rect, true);
        if enabled && response.clicked() {
            if redo {
                history.redo(pattern);
            } else {
                history.undo(pattern);
            }
            history.rebase(pattern);
        }
    }
}

/// Test log: each pattern letter drawn next to a Rate label, and the label.
#[cfg(test)]
pub(crate) mod layout {
    use nih_plug_egui::egui::Rect;
    use std::cell::RefCell;

    thread_local! {
        static LOG: RefCell<Vec<(Rect, Rect)>> = const { RefCell::new(Vec::new()) };
    }

    pub fn log(letter: Rect, label: Rect) {
        LOG.with(|log| log.borrow_mut().push((letter, label)));
    }

    pub fn take() -> Vec<(Rect, Rect)> {
        LOG.with(|log| std::mem::take(&mut *log.borrow_mut()))
    }
}
