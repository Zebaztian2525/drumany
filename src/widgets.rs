//! Small flat widgets drawn with the egui painter, in the editor's palette: a text button, a
//! −/+ number stepper and a favorite star. Sizes are at scale 1 times `s`.

use crate::editor::{corner_radius, BUTTON_FONT_SIZE};
pub use crate::theme::DIM_TEXT;
use crate::theme::{BACKGROUND, BLUE, BUTTON_HOVER, BUTTON_OFF, TEXT};
use nih_plug_egui::egui::{self, Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

/// An active text button: Bitwig's blue, as the V button.
const ACTIVE_FILL: nih_plug_egui::egui::Color32 = BLUE;
const GAP: f32 = 4.0;
const STEPPER_VALUE_WIDTH: f32 = 30.0;

/// Flat button in the M/S/V style. Returns true when clicked.
pub fn text_button(
    ui: &egui::Ui,
    s: f32,
    id: impl std::hash::Hash,
    rect: Rect,
    text: &str,
    active: bool,
    enabled: bool,
) -> bool {
    let response = ui.interact(
        rect,
        Id::new(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let (fill, text_color) = if active {
        (ACTIVE_FILL, BACKGROUND)
    } else if enabled && response.hovered() {
        (BUTTON_HOVER, TEXT)
    } else {
        (BUTTON_OFF, if enabled { TEXT } else { DIM_TEXT })
    };
    let painter = ui.painter();
    painter.rect_filled(rect, corner_radius(s), fill);
    let drawn = painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        text_color,
    );
    log_text(text, rect, drawn, true);
    enabled && response.clicked()
}

/// A button with a curved arrow instead of text: Undo (`redo` false: the arrow turns
/// anticlockwise and ends pointing down at the left, like ↶) or Redo (mirrored, ↷). The same
/// background, rounding and hover as [`text_button`]; the arrow in the text colour, dimmed when
/// not `enabled`. The response is for its tooltip; check `enabled` before acting on a click.
pub fn arrow_button(
    ui: &egui::Ui,
    s: f32,
    id: impl std::hash::Hash,
    rect: Rect,
    redo: bool,
    enabled: bool,
) -> egui::Response {
    let response = ui.interact(
        rect,
        Id::new(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let (fill, color) = if enabled && response.hovered() {
        (BUTTON_HOVER, TEXT)
    } else {
        (BUTTON_OFF, if enabled { TEXT } else { DIM_TEXT })
    };
    let painter = ui.painter();
    painter.rect_filled(rect, corner_radius(s), fill);
    for shape in arrow_shapes(rect, s, redo, color) {
        painter.add(shape);
    }
    response
}

/// The curved arrow of [`arrow_button`]: two thirds of a circle over the top, and a filled head.
fn arrow_shapes(rect: Rect, s: f32, redo: bool, color: Color32) -> Vec<egui::Shape> {
    use std::f32::consts::PI;
    let radius = 0.3 * rect.height().min(rect.width());
    // The arc reaches higher than the head goes low: a little lower keeps it in the middle.
    let center = rect.center() + Vec2::new(0.0, 0.08 * rect.height());
    // Screen angles (y down): from the lower right, anticlockwise over the top, to just past the
    // left. Redo is the mirror image.
    let (from, to) = (0.25 * PI, -1.08 * PI);
    let mirror = |v: Vec2| if redo { Vec2::new(-v.x, v.y) } else { v };
    let at = |angle: f32| center + mirror(radius * Vec2::new(angle.cos(), angle.sin()));
    const POINTS: usize = 24;
    let arc: Vec<Pos2> = (0..=POINTS)
        .map(|i| at(from + (to - from) * i as f32 / POINTS as f32))
        .collect();
    // The head: along the direction the arc runs at its end.
    let tangent = mirror(Vec2::new(to.sin(), -to.cos())).normalized();
    let across = Vec2::new(-tangent.y, tangent.x);
    let head = 0.75 * radius;
    let end = at(to);
    let tip = end + tangent * (0.65 * head);
    let base = end - tangent * (0.35 * head);
    let stroke = Stroke::new(1.3 * s, color);
    vec![
        egui::Shape::line(arc, stroke),
        egui::Shape::convex_polygon(
            vec![
                tip,
                base + across * (0.5 * head),
                base - across * (0.5 * head),
            ],
            color,
            Stroke::NONE,
        ),
    ]
}

/// A star that toggles (favorites): filled amber when `on`, an outline otherwise, brighter on
/// hover. Drawn in the middle of `rect`.
pub fn star_toggle(
    ui: &egui::Ui,
    s: f32,
    id: impl std::hash::Hash,
    rect: Rect,
    on: bool,
) -> egui::Response {
    let response = ui.interact(rect, Id::new(id), Sense::click());
    let outer = rect.height().min(rect.width()) * 0.36;
    let inner = outer * 0.45;
    let center = rect.center();
    // Ten points, outer and inner in turn, the first one pointing up.
    let points: Vec<Pos2> = (0..10)
        .map(|i| {
            let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
            let radius = if i % 2 == 0 { outer } else { inner };
            center + Vec2::angled(angle) * radius
        })
        .collect();
    let painter = ui.painter();
    if on {
        let color = if response.hovered() {
            crate::theme::VELOCITY_BAR
        } else {
            crate::theme::ORANGE
        };
        // A star isn't convex: the inner pentagon plus a triangle per tip.
        let pentagon: Vec<Pos2> = points.iter().skip(1).step_by(2).copied().collect();
        painter.add(egui::Shape::convex_polygon(pentagon, color, Stroke::NONE));
        for tip in (0..10).step_by(2) {
            let triangle = vec![points[(tip + 9) % 10], points[tip], points[tip + 1]];
            painter.add(egui::Shape::convex_polygon(triangle, color, Stroke::NONE));
        }
    } else {
        let color = if response.hovered() { TEXT } else { DIM_TEXT };
        painter.add(egui::Shape::closed_line(
            points,
            Stroke::new(1.0 * s, color),
        ));
    }
    response
}

/// Note a text and its room (see [`layout`]). Nothing outside tests.
#[inline]
pub fn log_text(text: &str, room: Rect, drawn: Rect, button: bool) {
    #[cfg(test)]
    layout::LOG.with(|log| {
        log.borrow_mut().push(layout::Drawn {
            text: text.to_owned(),
            room,
            drawn,
            button,
        })
    });
    #[cfg(not(test))]
    let _ = (text, room, drawn, button);
}

/// Width of a text in the button font.
pub fn text_width(ui: &egui::Ui, s: f32, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(
            text.to_owned(),
            FontId::proportional(BUTTON_FONT_SIZE * s),
            TEXT,
        )
        .size()
        .x
}

/// Width of a [`stepper`] with this label, `h` high.
pub fn stepper_width(ui: &egui::Ui, s: f32, label: &str, h: f32) -> f32 {
    text_width(ui, s, label) + 6.0 * s + 2.0 * h + 2.0 * GAP * s + STEPPER_VALUE_WIDTH * s
}

/// Pixels of drag per step of a [`stepper`]'s value; with Shift held, [`STEPPER_FINE`] times as
/// many.
const STEPPER_DRAG_PIXELS: f32 = 7.0;
const STEPPER_FINE: f32 = 4.0;

/// `label` then "− value +" at (`x`, `y`), `h` high. On the value: drag up/down (Shift: slower) or
/// the wheel steps it; a double-click types a value in (Enter keeps it, Esc or a click elsewhere
/// drops it), read by `parse` and clamped to `min`–`max`. Returns the new value (if changed) and
/// the x after the stepper.
#[allow(clippy::too_many_arguments)]
pub fn stepper(
    ui: &egui::Ui,
    s: f32,
    id: &str,
    x: f32,
    y: f32,
    h: f32,
    label: &str,
    value: usize,
    min: usize,
    max: usize,
    shown: &str,
    parse: &dyn Fn(&str) -> Option<i64>,
) -> (Option<usize>, f32) {
    let painter = ui.painter();
    let drawn = painter.text(
        Pos2::new(x, y + h / 2.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        TEXT,
    );
    let label_end = x + text_width(ui, s, label);
    log_text(
        label,
        Rect::from_min_max(Pos2::new(x, y), Pos2::new(label_end + 1.0, y + h)),
        drawn,
        false,
    );
    let mut x = label_end + 6.0 * s;
    let small = Vec2::splat(h);
    let minus = Rect::from_min_size(Pos2::new(x, y), small);
    x = minus.right() + GAP * s;
    let value_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(STEPPER_VALUE_WIDTH * s, h));
    x = value_rect.right() + GAP * s;
    let plus = Rect::from_min_size(Pos2::new(x, y), small);
    let clamp = |v: i64| v.clamp(min as i64, max as i64) as usize;

    let mut new = value;
    if text_button(ui, s, (id, "-"), minus, "-", false, value > min) {
        new = value - 1;
    }
    if text_button(ui, s, (id, "+"), plus, "+", false, value < max) {
        new = value + 1;
    }

    // Typing a value in.
    let edit_id = Id::new((id, "edit"));
    if let Some((mut text, started)) = ui.memory(|m| m.data.get_temp::<(String, bool)>(edit_id)) {
        // A Ui of its own for the text field: the stepper only borrows `ui`.
        let mut field = egui::Ui::new(
            ui.ctx().clone(),
            edit_id.with("ui"),
            egui::UiBuilder::new()
                .layer_id(ui.layer_id())
                .max_rect(value_rect),
        );
        let response = field.put(
            value_rect,
            egui::TextEdit::singleline(&mut text)
                .id(edit_id.with("text"))
                .font(FontId::proportional(BUTTON_FONT_SIZE * s))
                .text_color(TEXT)
                .background_color(BACKGROUND)
                .horizontal_align(egui::Align::Center)
                .margin(Vec2::new(2.0, 1.0) * s),
        );
        if !started {
            // Focus, with the whole text selected so typing replaces it.
            response.request_focus();
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id) {
                let all = egui::text_selection::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(text.chars().count()),
                );
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), response.id);
            }
        }
        let (enter, escape) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if escape || (!enter && started && !response.has_focus()) {
            ui.memory_mut(|m| m.data.remove::<(String, bool)>(edit_id));
        } else if enter {
            if let Some(typed) = parse(text.trim()) {
                new = clamp(typed);
            }
            ui.memory_mut(|m| m.data.remove::<(String, bool)>(edit_id));
        } else {
            ui.memory_mut(|m| m.data.insert_temp(edit_id, (text, true)));
        }
        log_text(shown, value_rect, value_rect, true);
        return ((new != value).then_some(new), plus.right());
    }

    let response = ui.interact(value_rect, Id::new((id, "value")), Sense::click_and_drag());
    if response.double_clicked() {
        ui.memory_mut(|m| m.data.insert_temp(edit_id, (shown.to_owned(), false)));
        ui.ctx().request_repaint();
    }
    // Drag: measured from where the press began (egui starts a drag only after a few pixels),
    // as (value there, y there, Shift held); taken again from here when Shift changes.
    let drag_id = Id::new((id, "drag"));
    if response.dragged() {
        let (fine, y_now, origin) = ui.input(|i| {
            (
                i.modifiers.shift,
                i.pointer.interact_pos().map_or(0.0, |p| p.y),
                i.pointer.press_origin().map_or(0.0, |p| p.y),
            )
        });
        let pixels = |fine: bool| STEPPER_DRAG_PIXELS * s * if fine { STEPPER_FINE } else { 1.0 };
        let mut anchor: (f32, f32, bool) =
            ui.memory(|m| m.data.get_temp(drag_id))
                .unwrap_or((value as f32, origin, fine));
        if anchor.2 != fine {
            let reached = anchor.0 - (y_now - anchor.1) / pixels(anchor.2);
            anchor = (reached, y_now, fine);
        }
        ui.memory_mut(|m| m.data.insert_temp(drag_id, anchor));
        let position = (anchor.0 - (y_now - anchor.1) / pixels(fine)).clamp(min as f32, max as f32);
        new = position.round() as usize;
    }
    if response.drag_stopped() {
        ui.memory_mut(|m| m.data.remove::<(f32, f32, bool)>(drag_id));
    }
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if response.hovered() && !response.dragged() {
        let scroll = ui.input(|i| i.raw_scroll_delta.y);
        if scroll > 0.0 {
            new = (value + 1).min(max);
        } else if scroll < 0.0 {
            new = value.saturating_sub(1).max(min);
        }
    }
    let painter = ui.painter();
    let fill = if response.dragged() {
        BUTTON_HOVER
    } else {
        BACKGROUND
    };
    painter.rect_filled(value_rect, corner_radius(s), fill);
    let drawn = painter.text(
        value_rect.center(),
        Align2::CENTER_CENTER,
        shown,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        TEXT,
    );
    log_text(shown, value_rect, drawn, true);
    ((new != value).then_some(new), plus.right())
}

/// A whole number typed into a [`stepper`] ("12", " 7 ").
pub fn parse_number(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

/// Tests: every text drawn with the room it has, to check that it fits in both languages.
#[cfg(test)]
pub mod layout {
    use super::Rect;
    use std::cell::RefCell;

    #[derive(Debug, Clone)]
    pub struct Drawn {
        pub text: String,
        /// The room for it: a button, or the space before the next thing.
        pub room: Rect,
        /// Where the text ended up.
        pub drawn: Rect,
        pub button: bool,
    }

    thread_local! {
        pub static LOG: RefCell<Vec<Drawn>> = const { RefCell::new(Vec::new()) };
    }

    pub fn take() -> Vec<Drawn> {
        LOG.with(|log| std::mem::take(&mut *log.borrow_mut()))
    }
}
