//! The colours panel, opened by "Colours" in the GRID title strip: family colours on lit steps
//! on or off, a swatch per drum family that opens a colour picker, and Reset (back to the
//! built-in colours). The settings are kept by [`crate::family_colours`], for every Drumany.
//!
//! The panel closes with Esc, a click outside it, or "Colours" again; never while a colour picker
//! is open (Esc or a click outside closes the picker first).

use crate::editor::{corner_radius, BUTTON_FONT_SIZE};
use crate::family_colours;
use crate::i18n::t;
use crate::theme::{Family, BORDER, PANEL, TEXT};
use crate::widgets::{log_text, text_button};
use nih_plug_egui::egui::{
    self, color_picker, Align2, Area, FontId, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};

const WIDTH: f32 = 176.0;
const PADDING: f32 = 6.0;
const ROW_HEIGHT: f32 = 18.0;
/// Between the toggle, the families and Reset.
const GROUP_GAP: f32 = 6.0;
const SWATCH_WIDTH: f32 = 28.0;
/// The swatch is this much shorter than its row.
const SWATCH_INSET: f32 = 2.0;
const LABEL_GAP: f32 = 7.0;
/// Between the button and the panel, and the panel and a colour picker.
const OFFSET: f32 = 4.0;

const PANEL_ID: &str = "colours-panel";

/// The id of `family`'s swatch.
pub fn swatch_id(family: Family) -> Id {
    Id::new(("colour", family.key()))
}

/// The panel's size at scale `s`.
fn size(s: f32) -> Vec2 {
    let rows = 2 + Family::ALL.len();
    Vec2::new(
        WIDTH,
        2.0 * PADDING + rows as f32 * ROW_HEIGHT + 2.0 * GROUP_GAP,
    ) * s
}

/// The panel, when `open`, under `button` (its right edges in line).
pub fn show(ui: &egui::Ui, s: f32, button: Rect, open: &mut bool) {
    if !*open {
        return;
    }
    let ctx = ui.ctx().clone();
    let picker_was_open = ctx.memory(|mem| mem.any_popup_open());
    let rect = Rect::from_min_size(
        Pos2::new(button.right() - WIDTH * s, button.bottom() + OFFSET * s),
        size(s),
    );
    Area::new(Id::new(PANEL_ID))
        .order(Order::Foreground)
        .fade_in(false)
        .fixed_pos(rect.min)
        .show(&ctx, |ui| {
            // The whole panel takes the pointer, so nothing under it does.
            ui.allocate_rect(rect, Sense::click());
            ui.painter().rect(
                rect,
                corner_radius(s),
                PANEL,
                Stroke::new(1.0_f32, BORDER),
                StrokeKind::Inside,
            );
            contents(ui, s, rect);
        });

    let picker_open = ctx.memory(|mem| mem.any_popup_open());
    let (escape, pressed_outside) = ctx.input(|i| {
        let outside = i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|pos| !rect.contains(pos) && !button.contains(pos));
        (i.key_pressed(egui::Key::Escape), outside)
    });
    if !picker_was_open && !picker_open && (escape || pressed_outside) {
        *open = false;
    }
}

fn contents(ui: &egui::Ui, s: f32, panel: Rect) {
    let x = panel.left() + PADDING * s;
    let width = panel.width() - 2.0 * PADDING * s;
    let row_at = |y: f32| Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, ROW_HEIGHT * s));
    let mut y = panel.top() + PADDING * s;

    let toggle = row_at(y);
    let on = family_colours::on();
    if text_button(ui, s, "colours-steps", toggle, t().colours_steps, on, true) {
        family_colours::set(!on);
    }
    crate::help::tip_at(ui, toggle, "colours-steps", t().colours_steps_tip);
    y += (ROW_HEIGHT + GROUP_GAP) * s;

    let font = FontId::proportional(BUTTON_FONT_SIZE * s);
    for (family, name) in Family::ALL.into_iter().zip(t().family_names) {
        let row = row_at(y);
        let swatch = Rect::from_min_size(
            row.min + Vec2::new(0.0, SWATCH_INSET * s),
            Vec2::new(SWATCH_WIDTH * s, (ROW_HEIGHT - 2.0 * SWATCH_INSET) * s),
        );
        swatch_with_picker(ui, s, family, swatch, panel);
        let label_left = swatch.right() + LABEL_GAP * s;
        let drawn = ui.painter().text(
            Pos2::new(label_left, row.center().y),
            Align2::LEFT_CENTER,
            name,
            font.clone(),
            TEXT,
        );
        log_text(
            name,
            Rect::from_min_max(Pos2::new(label_left, row.top()), row.max),
            drawn,
            false,
        );
        y += ROW_HEIGHT * s;
    }
    y += GROUP_GAP * s;

    let reset = row_at(y);
    let any_own = family_colours::any_own();
    if text_button(
        ui,
        s,
        "colours-reset",
        reset,
        t().colours_reset,
        false,
        any_own,
    ) {
        family_colours::reset();
    }
    crate::help::tip_at(ui, reset, "colours-reset", t().colours_reset_tip);
}

/// `family`'s colour in `rect`; a click opens a colour picker left of the panel, and what is
/// picked there becomes the family's own colour at once.
fn swatch_with_picker(ui: &egui::Ui, s: f32, family: Family, rect: Rect, panel: Rect) {
    let id = swatch_id(family);
    let response = ui.interact(rect, id, Sense::click());
    let colour = family_colours::strip(family);
    let picker = id.with("picker");
    let open = ui.memory(|mem| mem.is_popup_open(picker));
    let outline = if open || response.hovered() {
        TEXT
    } else {
        BORDER
    };
    ui.painter().rect(
        rect,
        corner_radius(s),
        colour,
        Stroke::new(1.0_f32, outline),
        StrokeKind::Inside,
    );
    crate::help::tip(response.clone(), t().colour_pick_tip);
    if response.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(picker));
    }
    if !ui.memory(|mem| mem.is_popup_open(picker)) {
        return;
    }
    let area = Area::new(picker)
        .order(Order::Foreground)
        .fade_in(false)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(Pos2::new(panel.left() - OFFSET * s, rect.top()))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                let mut picked = colour;
                if color_picker::color_picker_color32(ui, &mut picked, color_picker::Alpha::Opaque)
                {
                    family_colours::set_own(family, Some(picked));
                }
            });
        })
        .response;
    ui.ctx().move_to_top(area.layer_id);
    if !response.clicked()
        && (ui.input(|i| i.key_pressed(egui::Key::Escape)) || area.clicked_elsewhere())
    {
        ui.memory_mut(|mem| mem.close_popup());
    }
}
