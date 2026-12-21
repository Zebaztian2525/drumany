use std::marker::PhantomData;

use raw_window_handle::{
    HasRawDisplayHandle, HasRawWindowHandle, RawDisplayHandle, RawWindowHandle,
};

use crate::event::{Event, EventStatus};
use crate::window_open_options::WindowOpenOptions;
use crate::{MouseCursor, Size};

#[cfg(target_os = "macos")]
use crate::macos as platform;
#[cfg(target_os = "windows")]
use crate::win as platform;
#[cfg(target_os = "linux")]
use crate::x11 as platform;

pub struct WindowHandle {
    window_handle: platform::WindowHandle,
    // so that WindowHandle is !Send on all platforms
    phantom: PhantomData<*mut ()>,
}

impl WindowHandle {
    fn new(window_handle: platform::WindowHandle) -> Self {
        Self { window_handle, phantom: PhantomData }
    }

    /// Close the window
    pub fn close(&mut self) {
        self.window_handle.close();
    }

    /// Returns `true` if the window is still open, and returns `false`
    /// if the window was closed/dropped.
    pub fn is_open(&self) -> bool {
        self.window_handle.is_open()
    }
}

unsafe impl HasRawWindowHandle for WindowHandle {
    fn raw_window_handle(&self) -> RawWindowHandle {
        self.window_handle.raw_window_handle()
    }
}

pub trait WindowHandler {
    fn on_frame(&mut self, window: &mut Window);
    fn on_event(&mut self, window: &mut Window, event: Event) -> EventStatus;
}

/// See [`Window::screen_place`]. In logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenPlace {
    /// The pointer, from any fixed point on the screens, y downwards. Unlike the pointer events'
    /// positions it doesn't change when the window moves or grows under the pointer.
    pub pointer: crate::Point,
    /// The largest size that fits on the window's screen, with what the host has around it.
    pub room: Size,
}

pub struct Window<'a> {
    window: platform::Window<'a>,

    // so that Window is !Send on all platforms
    phantom: PhantomData<*mut ()>,
}

impl<'a> Window<'a> {
    #[cfg(target_os = "windows")]
    pub(crate) fn new(window: platform::Window<'a>) -> Window<'a> {
        Window { window, phantom: PhantomData }
    }

    #[cfg(not(target_os = "windows"))]
    pub(crate) fn new(window: platform::Window) -> Window {
        Window { window, phantom: PhantomData }
    }

    pub fn open_parented<P, H, B>(parent: &P, options: WindowOpenOptions, build: B) -> WindowHandle
    where
        P: HasRawWindowHandle,
        H: WindowHandler + 'static,
        B: FnOnce(&mut Window) -> H,
        B: Send + 'static,
    {
        let window_handle = platform::Window::open_parented::<P, H, B>(parent, options, build);
        WindowHandle::new(window_handle)
    }

    pub fn open_blocking<H, B>(options: WindowOpenOptions, build: B)
    where
        H: WindowHandler + 'static,
        B: FnOnce(&mut Window) -> H,
        B: Send + 'static,
    {
        platform::Window::open_blocking::<H, B>(options, build)
    }

    /// Close the window
    pub fn close(&mut self) {
        self.window.close();
    }

    /// Resize the window to the given size. The size is always in logical pixels. DPI scaling will
    /// automatically be accounted for.
    pub fn resize(&mut self, size: Size) {
        self.window.resize(size);
    }

    pub fn set_mouse_cursor(&mut self, cursor: MouseCursor) {
        self.window.set_mouse_cursor(cursor);
    }

    pub fn has_focus(&mut self) -> bool {
        self.window.has_focus()
    }

    pub fn focus(&mut self) {
        self.window.focus()
    }

    /// Where the pointer is on the screen, and how large the window may be there (Drumany's own).
    /// On macOS; `None` elsewhere, and while the window isn't on a screen.
    pub fn screen_place(&self) -> Option<ScreenPlace> {
        #[cfg(target_os = "macos")]
        {
            self.window.screen_place()
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    }

    /// Start dragging `data` out of the window, to drop it on another window or application.
    ///
    /// Call this while the left mouse button is down, for instance when the pointer has moved a
    /// little since the press. The drag follows the pointer until the button is released, and the
    /// window keeps getting the pointer's events as usual meanwhile (positions may be outside
    /// the window).
    ///
    /// Only [`DropData::Files`] can be dragged. Returns `false` when no drag can start: for now
    /// X11 and Windows support dragging out, macOS doesn't yet.
    ///
    /// On Windows the drag runs after the handler returns, in OLE's own loop until the drop
    /// (frames are still drawn); the window gets no pointer moves meanwhile, only the left
    /// button's release and the pointer's position once it's over.
    pub fn start_drag(&mut self, data: crate::DropData) -> bool {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            self.window.start_drag(data)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            let _ = data;
            false
        }
    }

    /// If provided, then an OpenGL context will be created for this window. You'll be able to
    /// access this context through [crate::Window::gl_context].
    #[cfg(feature = "opengl")]
    pub fn gl_context(&self) -> Option<&crate::gl::GlContext> {
        self.window.gl_context()
    }
}

unsafe impl<'a> HasRawWindowHandle for Window<'a> {
    fn raw_window_handle(&self) -> RawWindowHandle {
        self.window.raw_window_handle()
    }
}

unsafe impl<'a> HasRawDisplayHandle for Window<'a> {
    fn raw_display_handle(&self) -> RawDisplayHandle {
        self.window.raw_display_handle()
    }
}
