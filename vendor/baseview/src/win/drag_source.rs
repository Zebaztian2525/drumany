//! Dragging files out of a window with OLE (Drumany's own): [`drag_files`] runs `DoDragDrop` with
//! a data object that offers the files as `CF_HDROP`, as Explorer does.
//!
//! [`crate::Window::start_drag`] asks for a drag while the left button is down; the window starts
//! it as a deferred task, after the handler has returned, since `DoDragDrop` runs its own message
//! loop until the drop (and the window keeps drawing meanwhile). The drag ends when the left
//! button is released (a drop where the target takes it) or Escape is pressed.
//!
//! winapi 0.3 lacks `DoDragDrop`, `IDropSource`, `DROPFILES` and `SHCreateStdEnumFmtEtc`, so they
//! are declared here.

use std::cell::Cell;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::null_mut;

use winapi::ctypes::c_void;
use winapi::shared::guiddef::{IsEqualIID, GUID, REFIID};
use winapi::shared::minwindef::{BOOL, DWORD, UINT};
use winapi::shared::ntdef::{HRESULT, ULONG};
use winapi::shared::windef::POINT;
use winapi::shared::winerror::{
    DATA_S_SAMEFORMATETC, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS,
    DV_E_FORMATETC, E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, E_OUTOFMEMORY, E_POINTER,
    OLE_E_ADVISENOTSUPPORTED, S_OK,
};
use winapi::shared::wtypes::DVASPECT_CONTENT;
use winapi::um::objidl::{
    IAdviseSink, IDataObject, IDataObjectVtbl, IEnumFORMATETC, IEnumSTATDATA, DATADIR_GET,
    FORMATETC, STGMEDIUM, TYMED_HGLOBAL,
};
use winapi::um::oleidl::{DROPEFFECT_COPY, DROPEFFECT_NONE};
use winapi::um::unknwnbase::{IUnknown, IUnknownVtbl};
use winapi::um::winbase::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};
use winapi::um::winuser::{CF_HDROP, MK_LBUTTON};
use winapi::Interface;

use super::drop_log;

#[link(name = "ole32")]
extern "system" {
    fn DoDragDrop(
        data_object: *mut IDataObject, drop_source: *mut DropSource, ok_effects: DWORD,
        effect: *mut DWORD,
    ) -> HRESULT;
}

#[link(name = "shell32")]
extern "system" {
    fn SHCreateStdEnumFmtEtc(
        count: UINT, formats: *const FORMATETC, enumerator: *mut *mut IEnumFORMATETC,
    ) -> HRESULT;
}

/// The header of a `CF_HDROP`'s memory; the paths follow it.
#[repr(C)]
#[allow(non_snake_case)]
struct DROPFILES {
    pFiles: DWORD,
    pt: POINT,
    fNC: BOOL,
    fWide: BOOL,
}

/// `IID_IDropSource`.
const IID_IDROPSOURCE: GUID = GUID {
    Data1: 0x0000_0121,
    Data2: 0x0000,
    Data3: 0x0000,
    Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

/// Drags `paths` out of the window until the button is released or Escape is pressed. Returns
/// once the drag is over (`DoDragDrop` runs the window's messages meanwhile).
pub(super) fn drag_files(paths: &[PathBuf]) {
    let data_object = DataObject::new(paths);
    let drop_source = DropSource::new();
    let mut effect = DROPEFFECT_NONE;
    let hresult =
        unsafe { DoDragDrop(data_object.cast(), drop_source, DROPEFFECT_COPY, &mut effect) };
    drop_log::log(&format!(
        "drag out of {paths:?}: DoDragDrop = 0x{:08X} ({}), effect {effect}",
        hresult as u32,
        match hresult {
            DRAGDROP_S_DROP => "dropped",
            DRAGDROP_S_CANCEL => "cancelled",
            _ => "failed",
        }
    ));
    unsafe {
        DataObject::release(data_object.cast());
        DropSource::release(drop_source.cast());
    }
}

/// The memory of a `CF_HDROP` for `paths`: a `DROPFILES`, then each path in UTF-16 ending in a
/// 0, and one more 0 at the end. `GlobalAlloc` memory, as `STGMEDIUM` wants; the receiver frees it.
unsafe fn hdrop(paths: &[PathBuf]) -> *mut c_void {
    let mut text: Vec<u16> = Vec::new();
    for path in paths {
        text.extend(path.as_os_str().encode_wide());
        text.push(0);
    }
    text.push(0);

    let header = size_of::<DROPFILES>();
    let global = GlobalAlloc(GHND, header + text.len() * 2);
    if global.is_null() {
        return null_mut();
    }
    let memory = GlobalLock(global) as *mut u8;
    if memory.is_null() {
        return null_mut();
    }
    let dropfiles =
        DROPFILES { pFiles: header as DWORD, pt: POINT { x: 0, y: 0 }, fNC: 0, fWide: 1 };
    std::ptr::write_unaligned(memory as *mut DROPFILES, dropfiles);
    std::ptr::copy_nonoverlapping(text.as_ptr() as *const u8, memory.add(header), text.len() * 2);
    GlobalUnlock(global);
    global
}

/// The one format the data object offers.
fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP as u16,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL,
    }
}

/// Is `format` one we can give?
unsafe fn is_hdrop(format: *const FORMATETC) -> bool {
    let format = &*format;
    format.cfFormat == CF_HDROP as u16
        && format.dwAspect == DVASPECT_CONTENT
        && format.tymed & TYMED_HGLOBAL != 0
}

#[repr(C)]
struct DataObject {
    base: IDataObject,
    references: Cell<ULONG>,
    paths: Vec<PathBuf>,
}

const DATA_OBJECT_VTBL: IDataObjectVtbl = IDataObjectVtbl {
    parent: IUnknownVtbl {
        QueryInterface: DataObject::query_interface,
        AddRef: DataObject::add_ref,
        Release: DataObject::release,
    },
    GetData: DataObject::get_data,
    GetDataHere: DataObject::get_data_here,
    QueryGetData: DataObject::query_get_data,
    GetCanonicalFormatEtc: DataObject::get_canonical_format_etc,
    SetData: DataObject::set_data,
    EnumFormatEtc: DataObject::enum_format_etc,
    DAdvise: DataObject::d_advise,
    DUnadvise: DataObject::d_unadvise,
    EnumDAdvise: DataObject::enum_d_advise,
};

impl DataObject {
    /// A new data object with one reference, to be given back with `release`.
    fn new(paths: &[PathBuf]) -> *mut DataObject {
        Box::into_raw(Box::new(DataObject {
            base: IDataObject { lpVtbl: &DATA_OBJECT_VTBL },
            references: Cell::new(1),
            paths: paths.to_vec(),
        }))
    }

    unsafe extern "system" fn query_interface(
        this: *mut IUnknown, riid: REFIID, object: *mut *mut c_void,
    ) -> HRESULT {
        if object.is_null() {
            return E_POINTER;
        }
        if IsEqualIID(&*riid, &IUnknown::uuidof()) || IsEqualIID(&*riid, &IDataObject::uuidof()) {
            Self::add_ref(this);
            *object = this.cast();
            return S_OK;
        }
        *object = null_mut();
        E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut IUnknown) -> ULONG {
        let references = &(*(this as *mut DataObject)).references;
        references.set(references.get() + 1);
        references.get()
    }

    unsafe extern "system" fn release(this: *mut IUnknown) -> ULONG {
        let object = this as *mut DataObject;
        let left = (*object).references.get() - 1;
        (*object).references.set(left);
        if left == 0 {
            drop(Box::from_raw(object));
        }
        left
    }

    unsafe extern "system" fn get_data(
        this: *mut IDataObject, format: *const FORMATETC, medium: *mut STGMEDIUM,
    ) -> HRESULT {
        if format.is_null() || medium.is_null() {
            return E_INVALIDARG;
        }
        if !is_hdrop(format) {
            return DV_E_FORMATETC;
        }
        let global = hdrop(&(*(this as *mut DataObject)).paths);
        if global.is_null() {
            return E_OUTOFMEMORY;
        }
        (*medium).tymed = TYMED_HGLOBAL;
        // winapi declares the union `u` as a pointer to it; in the real layout it holds the
        // handle itself (all its members are pointer-sized).
        (*medium).u = global.cast();
        (*medium).pUnkForRelease = null_mut();
        S_OK
    }

    unsafe extern "system" fn get_data_here(
        _this: *mut IDataObject, _format: *const FORMATETC, _medium: *mut STGMEDIUM,
    ) -> HRESULT {
        E_NOTIMPL
    }

    unsafe extern "system" fn query_get_data(
        _this: *mut IDataObject, format: *const FORMATETC,
    ) -> HRESULT {
        if format.is_null() {
            return E_INVALIDARG;
        }
        if is_hdrop(format) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    unsafe extern "system" fn get_canonical_format_etc(
        _this: *mut IDataObject, _format_in: *const FORMATETC, format_out: *mut FORMATETC,
    ) -> HRESULT {
        if !format_out.is_null() {
            (*format_out).ptd = null_mut();
        }
        DATA_S_SAMEFORMATETC
    }

    unsafe extern "system" fn set_data(
        _this: *mut IDataObject, _format: *const FORMATETC, _medium: *const FORMATETC,
        _release: BOOL,
    ) -> HRESULT {
        E_NOTIMPL
    }

    unsafe extern "system" fn enum_format_etc(
        _this: *mut IDataObject, direction: DWORD, enumerator: *mut *mut IEnumFORMATETC,
    ) -> HRESULT {
        if enumerator.is_null() {
            return E_POINTER;
        }
        if direction != DATADIR_GET {
            *enumerator = null_mut();
            return E_NOTIMPL;
        }
        let format = hdrop_format();
        SHCreateStdEnumFmtEtc(1, &format, enumerator)
    }

    unsafe extern "system" fn d_advise(
        _this: *mut IDataObject, _format: *const FORMATETC, _advf: DWORD,
        _sink: *const IAdviseSink, _connection: *mut DWORD,
    ) -> HRESULT {
        OLE_E_ADVISENOTSUPPORTED
    }

    unsafe extern "system" fn d_unadvise(_this: *mut IDataObject, _connection: DWORD) -> HRESULT {
        OLE_E_ADVISENOTSUPPORTED
    }

    unsafe extern "system" fn enum_d_advise(
        _this: *mut IDataObject, _enumerator: *const *const IEnumSTATDATA,
    ) -> HRESULT {
        OLE_E_ADVISENOTSUPPORTED
    }
}

/// `IDropSource`'s table of functions.
#[repr(C)]
#[allow(non_snake_case)]
struct DropSourceVtbl {
    parent: IUnknownVtbl,
    QueryContinueDrag:
        unsafe extern "system" fn(this: *mut DropSource, escape: BOOL, keys: DWORD) -> HRESULT,
    GiveFeedback: unsafe extern "system" fn(this: *mut DropSource, effect: DWORD) -> HRESULT,
}

#[repr(C)]
struct DropSource {
    vtbl: *const DropSourceVtbl,
    references: Cell<ULONG>,
}

const DROP_SOURCE_VTBL: DropSourceVtbl = DropSourceVtbl {
    parent: IUnknownVtbl {
        QueryInterface: DropSource::query_interface,
        AddRef: DropSource::add_ref,
        Release: DropSource::release,
    },
    QueryContinueDrag: DropSource::query_continue_drag,
    GiveFeedback: DropSource::give_feedback,
};

impl DropSource {
    /// A new drop source with one reference, to be given back with `release`.
    fn new() -> *mut DropSource {
        Box::into_raw(Box::new(DropSource { vtbl: &DROP_SOURCE_VTBL, references: Cell::new(1) }))
    }

    unsafe extern "system" fn query_interface(
        this: *mut IUnknown, riid: REFIID, object: *mut *mut c_void,
    ) -> HRESULT {
        if object.is_null() {
            return E_POINTER;
        }
        if IsEqualIID(&*riid, &IUnknown::uuidof()) || IsEqualIID(&*riid, &IID_IDROPSOURCE) {
            Self::add_ref(this);
            *object = this.cast();
            return S_OK;
        }
        *object = null_mut();
        E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut IUnknown) -> ULONG {
        let references = &(*(this as *mut DropSource)).references;
        references.set(references.get() + 1);
        references.get()
    }

    unsafe extern "system" fn release(this: *mut IUnknown) -> ULONG {
        let source = this as *mut DropSource;
        let left = (*source).references.get() - 1;
        (*source).references.set(left);
        if left == 0 {
            drop(Box::from_raw(source));
        }
        left
    }

    /// Escape cancels; releasing the left button drops; otherwise the drag goes on.
    unsafe extern "system" fn query_continue_drag(
        _this: *mut DropSource, escape: BOOL, keys: DWORD,
    ) -> HRESULT {
        if escape != 0 {
            DRAGDROP_S_CANCEL
        } else if keys & MK_LBUTTON as DWORD == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    unsafe extern "system" fn give_feedback(_this: *mut DropSource, _effect: DWORD) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}
