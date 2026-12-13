//! Drumany: a small log of how dropping files on the window is set up and what arrives, in
//! `%TEMP%\drumany-drop.log`, to find out why a drop does nothing on someone's machine.
//! Only written if that file already exists: create an empty one to turn the log on, delete it
//! to turn it off. Appends; each window opened starts with a line naming the build, process and
//! thread.

use std::fs::OpenOptions;
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use winapi::shared::ntdef::HRESULT;
use winapi::um::processthreadsapi::{GetCurrentProcessId, GetCurrentThreadId};

/// Appends one line (with the time in seconds since 1970) to the log, if the file exists. Errors
/// are ignored: the log must never stop the plugin.
pub(super) fn log(line: &str) {
    let path = std::env::temp_dir().join("drumany-drop.log");
    let Ok(mut file) = OpenOptions::new().append(true).open(path) else {
        return;
    };
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = writeln!(file, "[{seconds}] {line}");
}

/// The process and thread the window is opened on.
pub(super) fn log_window_opened() {
    let (process, thread) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
    // The commit a GitHub Actions build was made from, so the log says which test build ran.
    let build = option_env!("GITHUB_SHA").map_or("local", |sha| &sha[..sha.len().min(7)]);
    log(&format!("window opened: build {build}, process {process}, thread {thread}"));
}

/// `name` = `hr` as hex, with the name of the result where it is one we expect.
pub(super) fn log_hresult(name: &str, hr: HRESULT) {
    log(&format!("{name} = 0x{:08X} {}", hr as u32, hresult_name(hr)));
}

fn hresult_name(hr: HRESULT) -> &'static str {
    match hr as u32 {
        0x0000_0000 => "(S_OK)",
        0x0000_0001 => "(S_FALSE: already initialized on this thread)",
        0x8001_0106 => "(RPC_E_CHANGED_MODE: thread is already a multithreaded apartment)",
        0x8004_01F0 => "(CO_E_NOTINITIALIZED)",
        0x8004_0101 => "(DRAGDROP_E_ALREADYREGISTERED)",
        0x8004_0100 => "(DRAGDROP_E_INVALIDHWND)",
        0x8007_000E => "(E_OUTOFMEMORY: OLE not initialized as single-threaded?)",
        0x8000_FFFF => "(E_UNEXPECTED)",
        0x8000_4005 => "(E_FAIL)",
        0x8004_0064 => "(DV_E_FORMATETC: the source doesn't offer this format)",
        0x8007_06BE => "(RPC_S_CALL_FAILED: the call to the drag's source failed)",
        0x8007_06BA => "(RPC_S_SERVER_UNAVAILABLE: the drag's source is gone)",
        _ => "",
    }
}

// Two ole32 functions winapi 0.3 doesn't declare.
#[link(name = "ole32")]
extern "system" {
    pub(super) fn OleUninitialize();
    pub(super) fn ReleaseStgMedium(medium: *mut winapi::um::objidl::STGMEDIUM);
}
