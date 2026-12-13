use std::ffi::OsString;
use std::mem::transmute;
use std::os::windows::prelude::OsStringExt;
use std::ptr::null_mut;
use std::rc::{Rc, Weak};

use winapi::shared::guiddef::{IsEqualIID, REFIID};
use winapi::shared::minwindef::{DWORD, WPARAM};
use winapi::shared::ntdef::{HRESULT, ULONG};
use winapi::shared::windef::POINTL;
use winapi::shared::winerror::{E_NOINTERFACE, E_UNEXPECTED, S_OK};
use winapi::shared::wtypes::DVASPECT_CONTENT;
use winapi::um::combaseapi::CoTaskMemFree;
use winapi::um::objidl::{
    IDataObject, IEnumFORMATETC, DATADIR_GET, FORMATETC, STGMEDIUM, TYMED_HGLOBAL,
};
use winapi::um::oleidl::{
    IDropTarget, IDropTargetVtbl, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE,
    DROPEFFECT_NONE, DROPEFFECT_SCROLL,
};
use winapi::um::shellapi::{DragQueryFileW, HDROP};
use winapi::um::unknwnbase::{IUnknown, IUnknownVtbl};
use winapi::um::winbase::{GlobalLock, GlobalSize, GlobalUnlock};
use winapi::um::winuser::CF_HDROP;
use winapi::um::winuser::{GetClipboardFormatNameW, RegisterClipboardFormatW};
use winapi::Interface;

use crate::{DropData, DropEffect, Event, EventStatus, MouseEvent, PhyPoint, Point};

use super::drop_log::{self, ReleaseStgMedium};
use super::WindowState;

// These function pointers have to be stored in a (const) variable before they can be transmuted
// Transmuting is needed because winapi has a bug where the pt parameter has an incorrect
// type `*const POINTL`
const DRAG_ENTER_PTR: unsafe extern "system" fn(
    this: *mut IDropTarget,
    pDataObj: *const IDataObject,
    grfKeyState: DWORD,
    pt: POINTL,
    pdwEffect: *mut DWORD,
) -> HRESULT = DropTarget::drag_enter;
const DRAG_OVER_PTR: unsafe extern "system" fn(
    this: *mut IDropTarget,
    grfKeyState: DWORD,
    pt: POINTL,
    pdwEffect: *mut DWORD,
) -> HRESULT = DropTarget::drag_over;
const DROP_PTR: unsafe extern "system" fn(
    this: *mut IDropTarget,
    pDataObj: *const IDataObject,
    grfKeyState: DWORD,
    pt: POINTL,
    pdwEffect: *mut DWORD,
) -> HRESULT = DropTarget::drop;

#[allow(clippy::missing_transmute_annotations)]
const DROP_TARGET_VTBL: IDropTargetVtbl = IDropTargetVtbl {
    parent: IUnknownVtbl {
        QueryInterface: DropTarget::query_interface,
        AddRef: DropTarget::add_ref,
        Release: DropTarget::release,
    },
    DragEnter: unsafe { transmute(DRAG_ENTER_PTR) },
    DragOver: unsafe { transmute(DRAG_OVER_PTR) },
    DragLeave: DropTarget::drag_leave,
    Drop: unsafe { transmute(DROP_PTR) },
};

#[repr(C)]
pub(super) struct DropTarget {
    base: IDropTarget,

    window_state: Weak<WindowState>,

    // These are cached since DragOver and DragLeave callbacks don't provide them,
    // and handling drag move events gets awkward on the client end otherwise
    drag_position: Point,
    drop_data: DropData,
    /// Drumany: `DragOver` has been logged since the last `DragEnter` (it comes many times a
    /// second, so only the first is).
    logged_over: bool,
}

/// Drumany: the paths in a `HDROP`, shared with the `WM_DROPFILES` fallback in `window.rs`.
pub(super) unsafe fn paths_of(hdrop: HDROP) -> Vec<std::path::PathBuf> {
    let item_count = DragQueryFileW(hdrop, 0xFFFFFFFF, null_mut(), 0);
    let mut paths = Vec::with_capacity(item_count as usize);
    for i in 0..item_count {
        let characters = DragQueryFileW(hdrop, i, null_mut(), 0);
        let buffer_size = characters as usize + 1;
        let mut buffer = vec![0u16; buffer_size];

        DragQueryFileW(hdrop, i, buffer.as_mut_ptr().cast(), buffer_size as u32);

        paths.push(OsString::from_wide(&buffer[..characters as usize]).into())
    }
    paths
}

/// Drumany: the formats the drag's source offers, for the log (when it doesn't give `CF_HDROP`).
unsafe fn log_formats(data_object: &IDataObject) {
    let mut enumerator: *mut IEnumFORMATETC = null_mut();
    let hresult = data_object.EnumFormatEtc(DATADIR_GET, &mut enumerator);
    if hresult != S_OK || enumerator.is_null() {
        drop_log::log_hresult("EnumFormatEtc", hresult);
        return;
    }
    let mut formats = Vec::new();
    // A limit, in case a source repeats itself.
    while formats.len() < 64 {
        let mut format: FORMATETC = std::mem::zeroed();
        let mut fetched = 0;
        if (*enumerator).Next(1, &mut format, &mut fetched) != S_OK || fetched == 0 {
            break;
        }
        if !format.ptd.is_null() {
            CoTaskMemFree(format.ptd as *mut _);
        }
        formats.push(format!("{} (tymed {})", format_name(format.cfFormat), format.tymed));
    }
    (*enumerator).Release();
    drop_log::log(&format!("source offers: {}", formats.join(", ")));
}

/// A clipboard format's name: the registered name, or the number of a standard one.
unsafe fn format_name(format: u16) -> String {
    let mut buffer = [0u16; 128];
    let length = GetClipboardFormatNameW(format as u32, buffer.as_mut_ptr(), buffer.len() as i32);
    if length > 0 {
        String::from_utf16_lossy(&buffer[..length as usize])
    } else if format as u32 == CF_HDROP {
        "CF_HDROP".to_owned()
    } else {
        format!("#{format}")
    }
}

/// The older single-file format "FileNameW", which some sources give instead of `CF_HDROP`.
unsafe fn file_name_of(data_object: &IDataObject) -> Option<std::path::PathBuf> {
    let name: Vec<u16> = "FileNameW\0".encode_utf16().collect();
    let format = FORMATETC {
        cfFormat: RegisterClipboardFormatW(name.as_ptr()) as u16,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL,
    };
    let mut medium = STGMEDIUM { tymed: 0, u: null_mut(), pUnkForRelease: null_mut() };
    let hresult = data_object.GetData(&format, &mut medium);
    if hresult != S_OK {
        drop_log::log_hresult("GetData(FileNameW)", hresult);
        return None;
    }
    let global = *(*medium.u).hGlobal();
    let chars = GlobalLock(global) as *const u16;
    let path = if chars.is_null() {
        None
    } else {
        let size = GlobalSize(global) / 2;
        let text = std::slice::from_raw_parts(chars, size);
        let length = text.iter().position(|&c| c == 0).unwrap_or(size);
        GlobalUnlock(global);
        Some(OsString::from_wide(&text[..length]).into())
    };
    ReleaseStgMedium(&mut medium);
    drop_log::log(&format!("GetData(FileNameW) = {path:?}"));
    path.filter(|p: &std::path::PathBuf| !p.as_os_str().is_empty())
}

/// Drumany: what a drop effect is called, for the log.
fn effect_name(effect: DWORD) -> &'static str {
    match effect {
        DROPEFFECT_NONE => "none",
        DROPEFFECT_COPY => "copy",
        DROPEFFECT_MOVE => "move",
        DROPEFFECT_LINK => "link",
        _ => "other",
    }
}

impl DropTarget {
    pub(super) fn new(window_state: Weak<WindowState>) -> Self {
        Self {
            base: IDropTarget { lpVtbl: &DROP_TARGET_VTBL },

            window_state,

            drag_position: Point::new(0.0, 0.0),
            drop_data: DropData::None,
            logged_over: false,
        }
    }

    #[allow(non_snake_case)]
    fn on_event(&self, pdwEffect: Option<*mut DWORD>, event: MouseEvent) {
        let Some(window_state) = self.window_state.upgrade() else {
            return;
        };

        unsafe {
            let mut window = crate::Window::new(window_state.create_window());

            let event = Event::Mouse(event);
            let event_status =
                window_state.handler_mut().as_mut().unwrap().on_event(&mut window, event);

            if let Some(pdwEffect) = pdwEffect {
                match event_status {
                    EventStatus::AcceptDrop(DropEffect::Copy) => *pdwEffect = DROPEFFECT_COPY,
                    EventStatus::AcceptDrop(DropEffect::Move) => *pdwEffect = DROPEFFECT_MOVE,
                    EventStatus::AcceptDrop(DropEffect::Link) => *pdwEffect = DROPEFFECT_LINK,
                    EventStatus::AcceptDrop(DropEffect::Scroll) => *pdwEffect = DROPEFFECT_SCROLL,
                    _ => *pdwEffect = DROPEFFECT_NONE,
                }
            }
        }
    }

    fn parse_coordinates(&mut self, pt: POINTL) {
        let Some(window_state) = self.window_state.upgrade() else {
            return;
        };

        let phy_point = PhyPoint::new(pt.x, pt.y);
        self.drag_position = phy_point.to_logical(&window_state.window_info());
    }

    fn parse_drop_data(&mut self, data_object: &IDataObject) {
        let format = FORMATETC {
            cfFormat: CF_HDROP as u16,
            ptd: null_mut(),
            dwAspect: DVASPECT_CONTENT,
            lindex: -1,
            tymed: TYMED_HGLOBAL,
        };

        let mut medium = STGMEDIUM { tymed: 0, u: null_mut(), pUnkForRelease: null_mut() };

        unsafe {
            let hresult = data_object.GetData(&format, &mut medium);
            if hresult != S_OK {
                drop_log::log_hresult("GetData(CF_HDROP)", hresult);
                log_formats(data_object);
                self.drop_data = match file_name_of(data_object) {
                    Some(path) => DropData::Files(vec![path]),
                    None => DropData::None,
                };
                return;
            }

            let hdrop = *(*medium.u).hGlobal() as HDROP;
            let paths = paths_of(hdrop);
            ReleaseStgMedium(&mut medium);

            self.drop_data = if paths.is_empty() { DropData::None } else { DropData::Files(paths) };
        }
    }

    #[allow(non_snake_case)]
    unsafe extern "system" fn query_interface(
        this: *mut IUnknown, riid: REFIID, ppvObject: *mut *mut winapi::ctypes::c_void,
    ) -> HRESULT {
        if IsEqualIID(&*riid, &IUnknown::uuidof()) || IsEqualIID(&*riid, &IDropTarget::uuidof()) {
            Self::add_ref(this);
            *ppvObject = this as *mut winapi::ctypes::c_void;
            return S_OK;
        }

        E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut IUnknown) -> ULONG {
        let arc = Rc::from_raw(this);
        let result = Rc::strong_count(&arc) + 1;
        let _ = Rc::into_raw(arc);

        Rc::increment_strong_count(this);

        result as ULONG
    }

    unsafe extern "system" fn release(this: *mut IUnknown) -> ULONG {
        let arc = Rc::from_raw(this);
        let result = Rc::strong_count(&arc) - 1;
        let _ = Rc::into_raw(arc);

        Rc::decrement_strong_count(this);

        result as ULONG
    }

    #[allow(non_snake_case)]
    unsafe extern "system" fn drag_enter(
        this: *mut IDropTarget, pDataObj: *const IDataObject, grfKeyState: DWORD, pt: POINTL,
        pdwEffect: *mut DWORD,
    ) -> HRESULT {
        let drop_target = &mut *(this as *mut DropTarget);
        let Some(window_state) = drop_target.window_state.upgrade() else {
            return E_UNEXPECTED;
        };

        let modifiers =
            window_state.keyboard_state().get_modifiers_from_mouse_wparam(grfKeyState as WPARAM);

        drop_target.parse_coordinates(pt);
        drop_target.parse_drop_data(&*pDataObj);

        let event = MouseEvent::DragEntered {
            position: drop_target.drag_position,
            modifiers,
            data: drop_target.drop_data.clone(),
        };

        drop_target.on_event(Some(pdwEffect), event);
        drop_target.logged_over = false;
        drop_log::log(&format!(
            "DragEnter: {:?}, answered {}",
            drop_target.drop_data,
            effect_name(*pdwEffect)
        ));
        S_OK
    }

    #[allow(non_snake_case)]
    unsafe extern "system" fn drag_over(
        this: *mut IDropTarget, grfKeyState: DWORD, pt: POINTL, pdwEffect: *mut DWORD,
    ) -> HRESULT {
        let drop_target = &mut *(this as *mut DropTarget);
        let Some(window_state) = drop_target.window_state.upgrade() else {
            return E_UNEXPECTED;
        };

        let modifiers =
            window_state.keyboard_state().get_modifiers_from_mouse_wparam(grfKeyState as WPARAM);

        drop_target.parse_coordinates(pt);

        let event = MouseEvent::DragMoved {
            position: drop_target.drag_position,
            modifiers,
            data: drop_target.drop_data.clone(),
        };

        drop_target.on_event(Some(pdwEffect), event);
        if !drop_target.logged_over {
            drop_target.logged_over = true;
            drop_log::log(&format!("DragOver (first), answered {}", effect_name(*pdwEffect)));
        }
        S_OK
    }

    unsafe extern "system" fn drag_leave(this: *mut IDropTarget) -> HRESULT {
        let drop_target = &mut *(this as *mut DropTarget);
        drop_target.on_event(None, MouseEvent::DragLeft);
        drop_log::log("DragLeave");
        S_OK
    }

    #[allow(non_snake_case)]
    unsafe extern "system" fn drop(
        this: *mut IDropTarget, pDataObj: *const IDataObject, grfKeyState: DWORD, pt: POINTL,
        pdwEffect: *mut DWORD,
    ) -> HRESULT {
        let drop_target = &mut *(this as *mut DropTarget);
        let Some(window_state) = drop_target.window_state.upgrade() else {
            return E_UNEXPECTED;
        };

        let modifiers =
            window_state.keyboard_state().get_modifiers_from_mouse_wparam(grfKeyState as WPARAM);

        drop_target.parse_coordinates(pt);
        drop_target.parse_drop_data(&*pDataObj);

        let event = MouseEvent::DragDropped {
            position: drop_target.drag_position,
            modifiers,
            data: drop_target.drop_data.clone(),
        };

        drop_target.on_event(Some(pdwEffect), event);
        drop_log::log(&format!(
            "Drop: {:?}, answered {}",
            drop_target.drop_data,
            effect_name(*pdwEffect)
        ));
        S_OK
    }
}
