//! Rotary knob for a nih-plug parameter, drawn with the egui painter.
//!
//! - drag up/down changes the value (sideways does nothing), Shift + drag for fine control
//! - mouse wheel moves one step (the parameter's own stepping: whole numbers for Length/Seed)
//! - double click resets to the default
//!
//! Every change goes through [`ParamSetter`] with begin/set/end, so the host sees a gesture and can
//! record automation. The knob always draws the parameter's current (possibly automated) value.
//!
//! Sizes below are at scale 1; the editor passes its window scale.

use nih_plug::prelude::{Param, ParamSetter};
use nih_plug_egui::egui::{self, Align2, FontId, Id, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use std::f32::consts::PI;

use crate::theme::{
    KNOB_ARC as ARC, KNOB_BODY as BODY, KNOB_POINTER as POINTER, KNOB_RING as RING,
    KNOB_TRACK as TRACK, TEXT,
};

pub const DIAMETER: f32 = 44.0;
/// Scale ticks; a stepped parameter with fewer steps gets one tick per value instead.
const TICKS: usize = 11;
/// Total rotation: 270°, from about 7:30 to 4:30 through 12 o'clock.
const SWEEP: f32 = 1.5 * PI;
/// The value arc hugs the body, Bitwig style; the ticks sit just outside it.
const ARC_RADIUS: f32 = DIAMETER / 2.0 + 2.0;
const ARC_WIDTH: f32 = 2.5;
/// Line segments per full sweep of the arc.
const ARC_SEGMENTS: usize = 48;
const TICK_INNER: f32 = DIAMETER / 2.0 + 5.0;
const TICK_OUTER: f32 = DIAMETER / 2.0 + 7.0;
const LABEL_FONT_SIZE: f32 = 12.0;
const LABEL_HEIGHT: f32 = 16.0;
/// Space between the labels and the tick ring.
const LABEL_GAP: f32 = 2.0;
/// Pixels of vertical drag for the full range; Shift makes it this many times finer.
const DRAG_PIXELS_FULL_RANGE: f32 = 200.0;
const FINE_FACTOR: f32 = 10.0;

/// Height of a knob with its name and value, at scale 1.
pub const HEIGHT: f32 = 2.0 * (LABEL_HEIGHT + LABEL_GAP + TICK_OUTER);

/// Draw a knob for `param` centred horizontally in `rect`, name above, value below, with every
/// size multiplied by `scale`.
pub fn knob<P: Param>(
    ui: &mut egui::Ui,
    rect: Rect,
    scale: f32,
    name: &str,
    param: &P,
    setter: &ParamSetter,
) {
    let center = Pos2::new(
        rect.center().x,
        rect.top() + (LABEL_HEIGHT + LABEL_GAP + TICK_OUTER) * scale,
    );
    let hit = Rect::from_center_size(center, Vec2::splat(2.0 * TICK_OUTER * scale));
    let id = Id::new(("knob", name));
    let response = ui.interact(hit, id, Sense::click_and_drag());

    if response.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, param.default_plain_value());
        setter.end_set_parameter(param);
    } else {
        // Dragging: keep an unsnapped position of our own so whole-number parameters still move
        // smoothly under the mouse and land on whole numbers.
        if response.drag_started() {
            setter.begin_set_parameter(param);
            let start = param.unmodulated_normalized_value();
            ui.memory_mut(|m| m.data.insert_temp(id, start));
        }
        if response.dragged() {
            let fine = ui.input(|i| i.modifiers.shift);
            let pixels = DRAG_PIXELS_FULL_RANGE * scale * if fine { FINE_FACTOR } else { 1.0 };
            let delta = -response.drag_delta().y / pixels;
            let position: f32 = ui.memory(|m| m.data.get_temp(id)).unwrap_or(0.0);
            let position = (position + delta).clamp(0.0, 1.0);
            ui.memory_mut(|m| m.data.insert_temp(id, position));
            setter.set_parameter(param, param.preview_plain(position));
        }
        if response.drag_stopped() {
            setter.end_set_parameter(param);
            ui.memory_mut(|m| m.data.remove::<f32>(id));
        }

        // Mouse wheel: one step per notch, finer with Shift.
        if response.hovered() && !response.dragged() {
            let (scroll, fine) = ui.input(|i| (i.raw_scroll_delta.y, i.modifiers.shift));
            if scroll != 0.0 {
                let current = param.unmodulated_plain_value();
                let next = if scroll > 0.0 {
                    param.next_step(current, fine)
                } else {
                    param.previous_step(current, fine)
                };
                setter.begin_set_parameter(param);
                setter.set_parameter(param, next);
                setter.end_set_parameter(param);
            }
        }
    }

    paint(ui, rect, center, scale, name, param);
}

fn paint<P: Param>(ui: &egui::Ui, rect: Rect, center: Pos2, scale: f32, name: &str, param: &P) {
    let painter = ui.painter();
    let radius = DIAMETER / 2.0 * scale;
    // Angle measured clockwise from 12 o'clock.
    let point =
        |angle: f32, distance: f32| center + Vec2::new(angle.sin(), -angle.cos()) * distance;
    let angle_of = |normalized: f32| -SWEEP / 2.0 + normalized.clamp(0.0, 1.0) * SWEEP;

    let ticks = match param.step_count() {
        Some(steps) if steps + 1 < TICKS => steps + 1,
        _ => TICKS,
    };
    for i in 0..ticks {
        let angle = angle_of(i as f32 / (ticks - 1) as f32);
        painter.line_segment(
            [
                point(angle, TICK_INNER * scale),
                point(angle, TICK_OUTER * scale),
            ],
            Stroke::new(1.5 * scale, TRACK),
        );
    }

    // The value arc: the whole sweep unlit, then lit from the minimum up to the value.
    let value = param.modulated_normalized_value();
    let arc = |from: f32, to: f32, color| {
        let segments = ((ARC_SEGMENTS as f32 * (to - from)).ceil() as usize).max(1);
        let points: Vec<Pos2> = (0..=segments)
            .map(|i| {
                let t = from + (to - from) * i as f32 / segments as f32;
                point(angle_of(t), ARC_RADIUS * scale)
            })
            .collect();
        painter.add(Shape::line(points, Stroke::new(ARC_WIDTH * scale, color)));
    };
    arc(0.0, 1.0, TRACK);
    if value > 0.0 {
        arc(0.0, value.min(1.0), ARC);
    }

    painter.circle(center, radius, BODY, Stroke::new(scale, RING));
    painter.line_segment(
        [
            point(angle_of(value), radius * 0.3),
            point(angle_of(value), radius - 4.0 * scale),
        ],
        Stroke::new(2.5 * scale, POINTER),
    );

    let font = FontId::proportional(LABEL_FONT_SIZE * scale);
    painter.text(
        Pos2::new(rect.center().x, rect.top()),
        Align2::CENTER_TOP,
        name,
        font.clone(),
        TEXT,
    );
    painter.text(
        Pos2::new(rect.center().x, center.y + (TICK_OUTER + LABEL_GAP) * scale),
        Align2::CENTER_TOP,
        param.normalized_value_to_string(value, true),
        font,
        TEXT,
    );
}
