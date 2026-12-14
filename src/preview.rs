//! Test-only software renderer: draws one egui frame into an RGB image, so the editor's look can
//! be checked without a host. Run `cargo test render_editor_preview -- --ignored` and open
//! `target/preview/*.ppm`.

use nih_plug::prelude::{GuiContext, ParamPtr, PluginApi};
use nih_plug::wrapper::state::PluginState;
use nih_plug_egui::egui::{self, epaint, Color32, ImageData, Pos2, TextureId};
use std::collections::HashMap;
use std::path::Path;

/// A host stand-in for [`nih_plug::prelude::ParamSetter`]: parameter changes go nowhere.
pub struct NoHost;

#[cfg(test)]
thread_local! {
    /// Tests: what was set through a [`NoHost`] (parameter name, normalized value).
    pub static SET: std::cell::RefCell<Vec<(String, f32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

impl GuiContext for NoHost {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Clap
    }
    fn request_resize(&self) -> bool {
        false
    }
    unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
    unsafe fn raw_set_parameter_normalized(&self, _param: ParamPtr, _normalized: f32) {
        #[cfg(test)]
        SET.with(|set| {
            set.borrow_mut()
                .push((_param.name().to_owned(), _normalized))
        });
    }
    unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
    fn get_state(&self) -> PluginState {
        unimplemented!()
    }
    fn set_state(&self, _: PluginState) {}
}

struct Texture {
    size: [usize; 2],
    pixels: Vec<Color32>,
}

/// Run `draw` for two frames (the first lays out fonts) at `width` × `height` and write the
/// result to `path` as a binary PPM.
pub fn render(
    width: u32,
    height: u32,
    visuals: egui::Visuals,
    fonts: egui::FontDefinitions,
    path: &Path,
    draw: impl FnMut(&mut egui::Ui),
) {
    render_hovering(width, height, visuals, fonts, path, &[], draw);
}

/// [`render`] with `hovering` files dragged over the window.
pub fn render_hovering(
    width: u32,
    height: u32,
    visuals: egui::Visuals,
    fonts: egui::FontDefinitions,
    path: &Path,
    hovering: &[&str],
    mut draw: impl FnMut(&mut egui::Ui),
) {
    let ctx = egui::Context::default();
    ctx.set_visuals(visuals);
    ctx.set_fonts(fonts);
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(width as f32, height as f32),
        )),
        hovered_files: hovering
            .iter()
            .map(|file| egui::HoveredFile {
                path: Some(file.into()),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let mut textures: HashMap<TextureId, Texture> = HashMap::new();
    let mut output = None;
    for _ in 0..2 {
        let out = ctx.run(input(), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| draw(ui));
        });
        for (id, delta) in &out.textures_delta.set {
            let (size, pixels): ([usize; 2], Vec<Color32>) = match &delta.image {
                ImageData::Color(image) => (image.size, image.pixels.clone()),
                ImageData::Font(image) => (image.size, image.srgba_pixels(None).collect()),
            };
            match delta.pos {
                None => {
                    textures.insert(*id, Texture { size, pixels });
                }
                Some([x0, y0]) => {
                    let texture = textures.get_mut(id).expect("patch of unknown texture");
                    for y in 0..size[1] {
                        for x in 0..size[0] {
                            texture.pixels[(y0 + y) * texture.size[0] + x0 + x] =
                                pixels[y * size[0] + x];
                        }
                    }
                }
            }
        }
        output = Some(out);
    }
    let output = output.unwrap();
    let primitives = ctx.tessellate(output.shapes, 1.0);

    let (w, h) = (width as usize, height as usize);
    // Premultiplied linear-ish blending in gamma space, as egui's own renderers do.
    let mut image = vec![[0.0_f32; 3]; w * h];
    for primitive in primitives {
        let epaint::Primitive::Mesh(mesh) = primitive.primitive else {
            continue;
        };
        let clip = primitive.clip_rect;
        let texture = textures.get(&mesh.texture_id);
        for tri in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = [0, 1, 2].map(|i| &mesh.vertices[tri[i] as usize]);
            let min_x = a
                .pos
                .x
                .min(b.pos.x)
                .min(c.pos.x)
                .max(clip.min.x)
                .max(0.0)
                .floor() as i32;
            let max_x = a
                .pos
                .x
                .max(b.pos.x)
                .max(c.pos.x)
                .min(clip.max.x)
                .min(w as f32)
                .ceil() as i32;
            let min_y = a
                .pos
                .y
                .min(b.pos.y)
                .min(c.pos.y)
                .max(clip.min.y)
                .max(0.0)
                .floor() as i32;
            let max_y = a
                .pos
                .y
                .max(b.pos.y)
                .max(c.pos.y)
                .min(clip.max.y)
                .min(h as f32)
                .ceil() as i32;
            let area = (b.pos.x - a.pos.x) * (c.pos.y - a.pos.y)
                - (b.pos.y - a.pos.y) * (c.pos.x - a.pos.x);
            if area.abs() < 1e-6 {
                continue;
            }
            for py in min_y..max_y {
                for px in min_x..max_x {
                    let p = Pos2::new(px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = ((b.pos.x - p.x) * (c.pos.y - p.y)
                        - (b.pos.y - p.y) * (c.pos.x - p.x))
                        / area;
                    let w1 = ((c.pos.x - p.x) * (a.pos.y - p.y)
                        - (c.pos.y - p.y) * (a.pos.x - p.x))
                        / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let mix = |f: fn(&epaint::Vertex) -> f32| w0 * f(a) + w1 * f(b) + w2 * f(c);
                    let mut rgba = [
                        mix(|v| v.color.r() as f32),
                        mix(|v| v.color.g() as f32),
                        mix(|v| v.color.b() as f32),
                        mix(|v| v.color.a() as f32),
                    ];
                    if let Some(texture) = texture {
                        let u = mix(|v| v.uv.x) * texture.size[0] as f32;
                        let v = mix(|v| v.uv.y) * texture.size[1] as f32;
                        let tx = (u as usize).min(texture.size[0] - 1);
                        let ty = (v as usize).min(texture.size[1] - 1);
                        let t = texture.pixels[ty * texture.size[0] + tx];
                        rgba[0] *= t.r() as f32 / 255.0;
                        rgba[1] *= t.g() as f32 / 255.0;
                        rgba[2] *= t.b() as f32 / 255.0;
                        rgba[3] *= t.a() as f32 / 255.0;
                    }
                    let dst = &mut image[py as usize * w + px as usize];
                    let keep = 1.0 - rgba[3] / 255.0;
                    for i in 0..3 {
                        dst[i] = rgba[i] + dst[i] * keep;
                    }
                }
            }
        }
    }

    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
    for px in image {
        ppm.extend(px.map(|c| c.round().clamp(0.0, 255.0) as u8));
    }
    std::fs::write(path, ppm).unwrap();
}
