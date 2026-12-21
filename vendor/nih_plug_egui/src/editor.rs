//! An [`Editor`] implementation for egui.

use crate::egui::Vec2;
use crate::egui::ViewportCommand;
use crate::EguiState;
use baseview::gl::GlConfig;
use baseview::PhySize;
use baseview::{Size, WindowHandle, WindowOpenOptions, WindowScalePolicy};
use crossbeam::atomic::AtomicCell;
use egui_baseview::egui::Context;
use egui_baseview::EguiWindow;
use nih_plug::prelude::{Editor, GuiContext, ParamSetter, ParentWindowHandle};
use parking_lot::RwLock;
use raw_window_handle::{HasRawWindowHandle, RawWindowHandle};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// An [`Editor`] implementation that calls an egui draw loop.
pub(crate) struct EguiEditor<T> {
    pub(crate) egui_state: Arc<EguiState>,
    /// The plugin's state. This is kept in between editor openenings.
    pub(crate) user_state: Arc<RwLock<T>>,

    /// The user's build function. Applied once at the start of the application.
    pub(crate) build: Arc<dyn Fn(&Context, &mut T) + 'static + Send + Sync>,
    /// The user's update function.
    pub(crate) update: Arc<dyn Fn(&Context, &ParamSetter, &mut T) + 'static + Send + Sync>,

    /// The scaling factor reported by the host, if any. On macOS this will never be set and we
    /// should use the system scaling factor instead.
    pub(crate) scaling_factor: AtomicCell<Option<f32>>,
}

/// This version of `baseview` uses a different version of `raw_window_handle than NIH-plug, so we
/// need to adapt it ourselves.
struct ParentWindowHandleAdapter(nih_plug::editor::ParentWindowHandle);

unsafe impl HasRawWindowHandle for ParentWindowHandleAdapter {
    fn raw_window_handle(&self) -> RawWindowHandle {
        match self.0 {
            ParentWindowHandle::X11Window(window) => {
                let mut handle = raw_window_handle::XcbWindowHandle::empty();
                handle.window = window;
                RawWindowHandle::Xcb(handle)
            }
            ParentWindowHandle::AppKitNsView(ns_view) => {
                let mut handle = raw_window_handle::AppKitWindowHandle::empty();
                handle.ns_view = ns_view;
                RawWindowHandle::AppKit(handle)
            }
            ParentWindowHandle::Win32Hwnd(hwnd) => {
                let mut handle = raw_window_handle::Win32WindowHandle::empty();
                handle.hwnd = hwnd;
                RawWindowHandle::Win32(handle)
            }
        }
    }
}

impl<T> Editor for EguiEditor<T>
where
    T: 'static + Send + Sync,
{
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn std::any::Any + Send> {
        let build = self.build.clone();
        let update = self.update.clone();
        let state = self.user_state.clone();
        let egui_state = self.egui_state.clone();

        let (unscaled_width, unscaled_height) = self.egui_state.size();
        let scaling_factor = self.scaling_factor.load();
        let window = EguiWindow::open_parented(
            &ParentWindowHandleAdapter(parent),
            WindowOpenOptions {
                title: String::from("egui window"),
                // Baseview should be doing the DPI scaling for us
                size: Size::new(unscaled_width as f64, unscaled_height as f64),
                // NOTE: For some reason passing 1.0 here causes the UI to be scaled on macOS but
                //       not the mouse events.
                scale: scaling_factor
                    .map(|factor| WindowScalePolicy::ScaleFactor(factor as f64))
                    .unwrap_or(WindowScalePolicy::SystemScaleFactor),

                #[cfg(feature = "opengl")]
                gl_config: Some(GlConfig {
                    version: (3, 2),
                    red_bits: 8,
                    blue_bits: 8,
                    green_bits: 8,
                    alpha_bits: 8,
                    depth_bits: 24,
                    stencil_bits: 8,
                    samples: None,
                    srgb: true,
                    double_buffer: true,
                    vsync: true,
                    ..Default::default()
                }),
            },
            Default::default(),
            state,
            move |egui_ctx, _queue, state| build(egui_ctx, &mut state.write()),
            move |egui_ctx, queue, state| {
                let setter = ParamSetter::new(context.as_ref());

                // If the window was requested to resize
                // Ask the plugin host to resize to self.size()
                if let Some(new_size) = take_new_size(&egui_state, || context.request_resize()) {
                    // Resize the content of egui window
                    // Drumany: in physical pixels, as `Queue` wants it. In logical ones, a
                    // Retina display (scale 2) got everything in the window's lower left
                    // quarter (nih-plug's issues 245 and 253).
                    queue.resize(physical_size(new_size, egui_ctx.pixels_per_point()));
                    egui_ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(
                        new_size.0 as f32,
                        new_size.1 as f32,
                    )));
                }

                // For now, just always redraw. Most plugin GUIs have meters, and those almost always
                // need a redraw. Later we can try to be a bit more sophisticated about this. Without
                // this we would also have a blank GUI when it gets first opened because most DAWs open
                // their GUI while the window is still unmapped.
                egui_ctx.request_repaint();
                (update)(egui_ctx, &setter, &mut state.write());
            },
        );

        self.egui_state.open.store(true, Ordering::Release);
        Box::new(EguiEditorHandle {
            egui_state: self.egui_state.clone(),
            window,
        })
    }

    /// Size of the editor window
    fn size(&self) -> (u32, u32) {
        size_for_host(&self.egui_state)
    }

    fn set_scale_factor(&self, factor: f32) -> bool {
        // If the editor is currently open then the host must not change the current HiDPI scale as
        // we don't have a way to handle that. Ableton Live does this.
        if self.egui_state.is_open() {
            return false;
        }

        self.scaling_factor.store(Some(factor));
        true
    }

    fn param_value_changed(&self, _id: &str, _normalized_value: f32) {
        // As mentioned above, for now we'll always force a redraw to allow meter widgets to work
        // correctly. In the future we can use an `Arc<AtomicBool>` and only force a redraw when
        // that boolean is set.
    }

    fn param_modulation_changed(&self, _id: &str, _modulation_offset: f32) {}

    fn param_values_changed(&self) {
        // Same
    }
}

/// This is used to ask the host for a new size. If the editor is currently being resized and the
/// new size hasn't been consumed and set yet, return the new requested size.
fn size_for_host(egui_state: &EguiState) -> (u32, u32) {
    egui_state
        .requested_size
        .load()
        .unwrap_or_else(|| egui_state.size())
}

/// Drumany: the size asked for, if there is one and the host agrees. `ask_host` looks the size up
/// with [`size_for_host`], so it is only cleared afterwards. Upstream clears it first, and so asks
/// the host for the size the window already has.
fn take_new_size(egui_state: &EguiState, ask_host: impl FnOnce() -> bool) -> Option<(u32, u32)> {
    let new_size = egui_state.requested_size.load()?;
    let agreed = ask_host();
    if agreed {
        egui_state.size.store(new_size);
    }
    egui_state.requested_size.store(None);
    agreed.then_some(new_size)
}

/// Drumany: a size in logical pixels, in physical ones.
fn physical_size((width, height): (u32, u32), scale: f32) -> PhySize {
    let physical = |size: u32| (size as f32 * scale).round() as u32;
    PhySize::new(physical(width), physical(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_asked_for_the_new_size() {
        for agrees in [true, false] {
            let state = EguiState::from_size(1000, 700);
            assert_eq!(take_new_size(&state, || panic!("nothing asked for")), None);

            state.set_requested_size((1240, 800));
            let mut asked = None;
            let taken = take_new_size(&state, || {
                asked = Some(size_for_host(&state));
                agrees
            });
            assert_eq!(asked, Some((1240, 800)));
            assert_eq!(taken, agrees.then_some((1240, 800)));
            // Refused: the window keeps its size, and the host is told so.
            let now = if agrees { (1240, 800) } else { (1000, 700) };
            assert_eq!(size_for_host(&state), now);
            assert_eq!(state.requested_size(), None);
        }
    }

    #[test]
    fn a_new_size_is_in_the_displays_own_pixels() {
        assert_eq!(physical_size((1240, 800), 1.0), PhySize::new(1240, 800));
        assert_eq!(physical_size((1240, 800), 2.0), PhySize::new(2480, 1600));
        assert_eq!(physical_size((801, 521), 1.5), PhySize::new(1202, 782));
    }
}

/// The window handle used for [`EguiEditor`].
struct EguiEditorHandle {
    egui_state: Arc<EguiState>,
    window: WindowHandle,
}

/// The window handle enum stored within 'WindowHandle' contains raw pointers. Is there a way around
/// having this requirement?
unsafe impl Send for EguiEditorHandle {}

impl Drop for EguiEditorHandle {
    fn drop(&mut self) {
        self.egui_state.open.store(false, Ordering::Release);
        // XXX: This should automatically happen when the handle gets dropped, but apparently not
        self.window.close();
    }
}
