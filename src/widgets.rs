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

/// `label` then "− value +" at (`x`, `y`), `h` high. The wheel over the value steps it too.
/// Returns the new value (if changed) and the x after the stepper.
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

    let mut new = value;
    if text_button(ui, s, (id, "-"), minus, "-", false, value > min) {
        new = value - 1;
    }
    if text_button(ui, s, (id, "+"), plus, "+", false, value < max) {
        new = value + 1;
    }
    let response = ui.interact(value_rect, Id::new((id, "value")), Sense::hover());
    if response.hovered() {
        let scroll = ui.input(|i| i.raw_scroll_delta.y);
        if scroll > 0.0 {
            new = (value + 1).min(max);
        } else if scroll < 0.0 {
            new = value.saturating_sub(1).max(min);
        }
    }
    let painter = ui.painter();
    painter.rect_filled(value_rect, corner_radius(s), BACKGROUND);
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
