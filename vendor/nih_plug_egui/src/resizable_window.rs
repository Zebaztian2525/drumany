//! Resizable window wrapper for Egui editor.

use egui_baseview::egui::emath::GuiRounding;
use egui_baseview::egui::{InnerResponse, Pos2, UiBuilder};
use egui_baseview::screen_place;

use crate::egui::{pos2, CentralPanel, Context, Id, Rect, Response, Sense, Ui, Vec2};
use crate::EguiState;

/// Adds a corner to the plugin window that can be dragged in order to resize it.
/// Resizing happens through plugin API, hence a custom implementation is needed.
pub struct ResizableWindow {
    id: Id,
    min_size: Vec2,
    default_size: Option<Vec2>,
}

impl ResizableWindow {
    pub fn new(id_source: impl std::hash::Hash) -> Self {
        Self {
            id: Id::new(id_source),
            min_size: Vec2::splat(16.0),
            default_size: None,
        }
    }

    /// Won't shrink to smaller than this
    #[inline]
    pub fn min_size(mut self, min_size: impl Into<Vec2>) -> Self {
        self.min_size = min_size.into();
        self
    }

    /// A double-click on the corner gives this size (Drumany).
    #[inline]
    pub fn default_size(mut self, default_size: impl Into<Vec2>) -> Self {
        self.default_size = Some(default_size.into());
        self
    }

    /// The corner's id, for [`Context::read_response`] (Drumany).
    pub fn corner_id(id_source: impl std::hash::Hash) -> Id {
        Id::new(id_source).with("corner")
    }

    /// Drumany: the size to ask for now, if another than the window has. Upstream took it from the
    /// pointer's place in the window, which changes when the window moves as it grows; on macOS
    /// it now follows the pointer on the screen, and stays within the screen.
    fn wanted_size(&self, ctx: &Context, egui_state: &EguiState, corner: &Response) -> Option<Vec2> {
        let (width, height) = egui_state.size();
        let size = Vec2::new(width as f32, height as f32);
        let place = screen_place(ctx);
        let within = |size: Vec2| {
            let size = place.map_or(size, |place| size.min(place.room.floor()));
            size.max(self.min_size).round()
        };
        let start_id = self.id.with("drag start");
        let wanted = if corner.is_pointer_button_down_on() {
            if let Some(place) = place {
                let (start_size, from): (Vec2, Pos2) = ctx.data_mut(|data| {
                    *data.get_temp_mut_or_insert_with(start_id, || (size, place.pointer))
                });
                corner
                    .dragged()
                    .then(|| within(start_size + (place.pointer - from)))
            } else {
                let pointer = corner.interact_pointer_pos().filter(|_| corner.dragged());
                pointer.map(|pos| within(pos.to_vec2() + 0.5 * corner.rect.size()))
            }
        } else {
            ctx.data_mut(|data| data.remove::<(Vec2, Pos2)>(start_id));
            if corner.double_clicked() {
                self.default_size.map(within)
            } else {
                // Saved on a larger screen, or left too large: fit it in, but only ask once.
                let fitted_id = self.id.with("fitted");
                let fits = within(size);
                let asked = ctx.data(|data| data.get_temp::<Vec2>(fitted_id)) == Some(size);
                (fits != size && !asked).then(|| {
                    ctx.data_mut(|data| data.insert_temp(fitted_id, size));
                    fits
                })
            }
        };
        wanted.filter(|&wanted| wanted != size)
    }

    pub fn show<R>(
        self,
        context: &Context,
        egui_state: &EguiState,
        add_contents: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        CentralPanel::default().show(context, move |ui| {
            let ui_rect = ui.clip_rect();
            let mut content_ui =
                ui.new_child(UiBuilder::new().max_rect(ui_rect).layout(*ui.layout()));

            let ret = add_contents(&mut content_ui);

            let corner_size = Vec2::splat(ui.visuals().resize_corner_size);
            let corner_rect = Rect::from_min_size(ui_rect.max - corner_size, corner_size);

            let corner_response =
                ui.interact(corner_rect, self.id.with("corner"), Sense::click_and_drag());

            if let Some(size) = self.wanted_size(ui.ctx(), egui_state, &corner_response) {
                egui_state.set_requested_size((size.x as u32, size.y as u32));
            }

            paint_resize_corner(&content_ui, &corner_response);

            ret
        })
    }
}

pub fn paint_resize_corner(ui: &Ui, response: &Response) {
    let stroke = ui.style().interact(response).fg_stroke;

    let painter = ui.painter();
    let rect = response.rect.translate(-Vec2::splat(2.0)); // move away from the corner
    let cp = rect.max.round_to_pixels(painter.pixels_per_point());

    let mut w = 2.0;

    while w <= rect.width() && w <= rect.height() {
        painter.line_segment([pos2(cp.x - w, cp.y), pos2(cp.x, cp.y - w)], stroke);
        w += 4.0;
    }
}
