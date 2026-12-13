//! Dragging files out of a window: the source side of XDND (version 5, see
//! <https://www.freedesktop.org/wiki/Specifications/XDND/>).
//!
//! [`crate::Window::start_drag`] asks for a drag while a mouse button is down; the event loop
//! then calls [`DragSource::start`], which owns `XdndSelection`, grabs the pointer and follows it:
//!
//! - Under the pointer, the first window from the top that has `XdndAware` (or the window its
//!   `XdndProxy` names) is the target. Our own window never is.
//! - Entering a target sends `XdndEnter` (one type: `text/uri-list`), leaving it `XdndLeave`;
//!   moves send `XdndPosition` (action copy), one at a time: the next waits for the target's
//!   `XdndStatus`, which says whether it would take the drop (the cursor shows it).
//! - Releasing the button over a target that takes the drop sends `XdndDrop`; the target asks for
//!   the data with a `SelectionRequest`, answered with the `file://` URIs, and ends with
//!   `XdndFinished`. Anywhere else the drag simply ends.
//!
//! A target that stops answering can't hold the drag: there is a deadline on every wait.

use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use percent_encoding::{percent_encode, AsciiSet, CONTROLS};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    self, Atom, ClientMessageEvent, ConnectionExt, EventMask, GrabMode, GrabStatus, PropMode,
    SelectionNotifyEvent, SelectionRequestEvent, Timestamp,
};
use x11rb::wrapper::ConnectionExt as _;
use x11rb::x11_utils::Serialize;

use super::xcb_connection::XcbConnection;
use crate::x11::WindowInner;
use crate::{DropData, MouseCursor};

/// The XDND version we speak.
const XDND_VERSION: u32 = 5;
/// The oldest version we talk to (version 3 added the type list in `XdndEnter`).
const MIN_TARGET_VERSION: u32 = 3;
/// How long a target may take to answer `XdndPosition` once the button is released, and to
/// finish after `XdndDrop`.
const STATUS_TIMEOUT: Duration = Duration::from_secs(2);
const FINISH_TIMEOUT: Duration = Duration::from_secs(10);

/// Bytes escaped in a `file://` URI's path: everything but unreserved characters and `/`.
const PATH: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// `text/uri-list` for `paths`: one `file://` URI per line, each line ending in CR LF.
pub(crate) fn uri_list(paths: &[PathBuf]) -> Vec<u8> {
    let mut list = String::new();
    for path in paths {
        list += "file://";
        list.extend(percent_encode(path.as_os_str().as_bytes(), PATH));
        list += "\r\n";
    }
    list.into_bytes()
}

/// A window that takes XDND drops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    /// The window under the pointer that has `XdndAware`; messages name it.
    window: xproto::Window,
    /// Where the messages go: `window`, or the window its `XdndProxy` names.
    proxy: xproto::Window,
    version: u32,
}

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    /// The button is down and the pointer moving.
    Dragging,
    /// Released (at `time`) over the target while it hadn't answered the last position yet.
    WaitingForStatus { since: Instant, time: Timestamp },
    /// `XdndDrop` sent; the target fetches the data and finishes.
    Dropped { since: Instant },
}

struct Session {
    uri_list: Vec<u8>,
    phase: Phase,
    target: Option<Target>,
    /// The target took the drop at the last position it answered.
    accepted: bool,
    /// An `XdndPosition` is out and not answered yet.
    awaiting_status: bool,
    /// The latest pointer position (root coordinates) and time, sent once the target answers.
    pending_position: Option<(i16, i16, Timestamp)>,
    grabbed: bool,
}

/// The drag out of the window, if one is on.
#[derive(Default)]
pub(crate) struct DragSource {
    session: Option<Session>,
}

impl DragSource {
    /// Start dragging `data` (only files can be dragged). Needs the left button down; `time` is
    /// that of the latest event. Returns whether the drag started.
    pub(crate) fn start(&mut self, window: &WindowInner, data: DropData, time: Timestamp) -> bool {
        self.cancel(window, time);
        let DropData::Files(paths) = data else {
            return false;
        };
        if paths.is_empty() {
            return false;
        }
        let conn = &window.xcb_connection;
        let root = conn.screen().root;
        let Ok(pointer) = conn.conn.query_pointer(root).map(|c| c.reply()) else {
            return false;
        };
        let Ok(pointer) = pointer else {
            return false;
        };
        if !pointer.mask.contains(xproto::KeyButMask::BUTTON1) {
            return false;
        }
        if conn.conn.set_selection_owner(window.window_id, conn.atoms.XdndSelection, time).is_err()
        {
            return false;
        }
        // The button's own (implicit) grab already sends us the pointer's moves and the release
        // anywhere on the screen; this grab adds the cursor.
        let grabbed = grab_pointer(conn, window.window_id, MouseCursor::PtrNotAllowed, time);
        self.session = Some(Session {
            uri_list: uri_list(&paths),
            phase: Phase::Dragging,
            target: None,
            accepted: false,
            awaiting_status: false,
            pending_position: None,
            grabbed,
        });
        self.motion(window, pointer.root_x, pointer.root_y, time);
        true
    }

    /// The pointer moved to (`x`, `y`) on the root window.
    pub(crate) fn motion(&mut self, window: &WindowInner, x: i16, y: i16, time: Timestamp) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.phase != Phase::Dragging {
            return;
        }
        let conn = &window.xcb_connection;
        let target = find_target(window, x, y);
        if target != session.target {
            if let Some(old) = session.target {
                send(conn, old, conn.atoms.XdndLeave, [window.window_id, 0, 0, 0, 0]);
            }
            if let Some(new) = target {
                let version = new.version.min(XDND_VERSION);
                send(
                    conn,
                    new,
                    conn.atoms.XdndEnter,
                    [window.window_id, version << 24, conn.atoms.TextUriList, 0, 0],
                );
            }
            session.target = target;
            session.accepted = false;
            session.awaiting_status = false;
            set_cursor(conn, session, MouseCursor::PtrNotAllowed, time);
        }
        session.pending_position = Some((x, y, time));
        send_position(window, session);
    }

    /// The target's answer to a position.
    pub(crate) fn status(&mut self, window: &WindowInner, event: &ClientMessageEvent) {
        let Some(session) = &mut self.session else {
            return;
        };
        let data = event.data.as_data32();
        if session.target.map(|target| target.window) != Some(data[0]) {
            return;
        }
        session.awaiting_status = false;
        session.accepted = data[1] & 1 == 1;
        let conn = &window.xcb_connection;
        match session.phase {
            Phase::Dragging => {
                let cursor =
                    if session.accepted { MouseCursor::Copy } else { MouseCursor::PtrNotAllowed };
                set_cursor(conn, session, cursor, x11rb::CURRENT_TIME);
                send_position(window, session);
            }
            Phase::WaitingForStatus { time, .. } => self.drop_or_leave(window, time),
            Phase::Dropped { .. } => {}
        }
    }

    /// The button went up.
    pub(crate) fn release(&mut self, window: &WindowInner, time: Timestamp) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.phase != Phase::Dragging {
            return;
        }
        ungrab(window, session, time);
        if session.awaiting_status {
            session.phase = Phase::WaitingForStatus { since: Instant::now(), time };
        } else {
            self.drop_or_leave(window, time);
        }
    }

    /// Released, and the target has answered: drop if it takes it, else end.
    fn drop_or_leave(&mut self, window: &WindowInner, time: Timestamp) {
        let Some(session) = &mut self.session else {
            return;
        };
        let conn = &window.xcb_connection;
        match session.target {
            Some(target) if session.accepted => {
                send(conn, target, conn.atoms.XdndDrop, [window.window_id, 0, time, 0, 0]);
                session.phase = Phase::Dropped { since: Instant::now() };
            }
            _ => self.cancel(window, time),
        }
    }

    /// The target is done with the drop.
    pub(crate) fn finished(&mut self, event: &ClientMessageEvent) {
        let Some(session) = &self.session else {
            return;
        };
        let from_target =
            session.target.map(|target| target.window) == Some(event.data.as_data32()[0]);
        if from_target && matches!(session.phase, Phase::Dropped { .. }) {
            self.session = None;
        }
    }

    /// Someone asks for the dragged data: the URIs, or the list of what we have (`TARGETS`).
    pub(crate) fn selection_request(&self, window: &WindowInner, event: &SelectionRequestEvent) {
        let conn = &window.xcb_connection;
        if event.selection != conn.atoms.XdndSelection {
            return;
        }
        // Older clients leave the property out: use the target's name, as ICCCM says.
        let property = if event.property == x11rb::NONE { event.target } else { event.property };
        let answered = match &self.session {
            Some(session) if event.target == conn.atoms.TextUriList => conn
                .conn
                .change_property8(
                    PropMode::REPLACE,
                    event.requestor,
                    property,
                    conn.atoms.TextUriList,
                    &session.uri_list,
                )
                .is_ok(),
            Some(_) if event.target == conn.atoms.TARGETS => conn
                .conn
                .change_property32(
                    PropMode::REPLACE,
                    event.requestor,
                    property,
                    xproto::AtomEnum::ATOM,
                    &[conn.atoms.TARGETS, conn.atoms.TextUriList],
                )
                .is_ok(),
            _ => false,
        };
        let notify = SelectionNotifyEvent {
            response_type: xproto::SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: event.time,
            requestor: event.requestor,
            selection: event.selection,
            target: event.target,
            property: if answered { property } else { x11rb::NONE },
        };
        let _ = conn.conn.send_event(false, event.requestor, EventMask::NO_EVENT, &notify);
        let _ = conn.conn.flush();
    }

    /// Give up on a target that doesn't answer in time.
    pub(crate) fn check_timeouts(&mut self, window: &WindowInner) {
        let Some(session) = &self.session else {
            return;
        };
        match session.phase {
            Phase::WaitingForStatus { since, time } if since.elapsed() > STATUS_TIMEOUT => {
                self.cancel(window, time)
            }
            Phase::Dropped { since } if since.elapsed() > FINISH_TIMEOUT => self.session = None,
            _ => {}
        }
    }

    /// End the drag without a drop: leave the target, let go of the pointer.
    fn cancel(&mut self, window: &WindowInner, time: Timestamp) {
        let Some(mut session) = self.session.take() else {
            return;
        };
        let conn = &window.xcb_connection;
        if let Some(target) = session.target {
            if !matches!(session.phase, Phase::Dropped { .. }) {
                send(conn, target, conn.atoms.XdndLeave, [window.window_id, 0, 0, 0, 0]);
            }
        }
        ungrab(window, &mut session, time);
    }
}

/// Send the latest position, unless the target hasn't answered the last one yet.
fn send_position(window: &WindowInner, session: &mut Session) {
    let (Some(target), false) = (session.target, session.awaiting_status) else {
        return;
    };
    let Some((x, y, time)) = session.pending_position.take() else {
        return;
    };
    let conn = &window.xcb_connection;
    let position = ((x as u16 as u32) << 16) | y as u16 as u32;
    send(
        conn,
        target,
        conn.atoms.XdndPosition,
        [window.window_id, 0, position, time, conn.atoms.XdndActionCopy],
    );
    session.awaiting_status = true;
}

/// The XDND target under (`x`, `y`) on the root window: from the top, the first window with
/// `XdndAware`, but never `window` itself.
fn find_target(window: &WindowInner, x: i16, y: i16) -> Option<Target> {
    let conn = &window.xcb_connection;
    let root = conn.screen().root;
    let mut parent = root;
    loop {
        let reply = conn.conn.translate_coordinates(root, parent, x, y).ok()?.reply().ok()?;
        let child = reply.child;
        if child == x11rb::NONE || child == window.window_id {
            return None;
        }
        if let Some(version) = xdnd_aware(conn, child) {
            if version < MIN_TARGET_VERSION {
                return None;
            }
            let proxy = conn
                .get_property::<u32>(child, conn.atoms.XdndProxy, xproto::AtomEnum::WINDOW.into())
                .ok()
                .and_then(|proxy| proxy.first().copied())
                .unwrap_or(child);
            return Some(Target { window: child, proxy, version });
        }
        parent = child;
    }
}

/// The XDND version `window` speaks, if it takes drops.
fn xdnd_aware(conn: &XcbConnection, window: xproto::Window) -> Option<u32> {
    conn.get_property::<u32>(window, conn.atoms.XdndAware, xproto::AtomEnum::ATOM.into())
        .ok()
        .and_then(|versions| versions.first().copied())
}

fn send(conn: &XcbConnection, target: Target, type_: Atom, data: [u32; 5]) {
    let event = ClientMessageEvent {
        response_type: xproto::CLIENT_MESSAGE_EVENT,
        format: 32,
        sequence: 0,
        window: target.window,
        type_,
        data: data.into(),
    };
    let _ = conn.conn.send_event(false, target.proxy, EventMask::NO_EVENT, event.serialize());
    let _ = conn.conn.flush();
}

fn grab_pointer(
    conn: &XcbConnection, window: xproto::Window, cursor: MouseCursor, time: Timestamp,
) -> bool {
    let cursor = conn.get_cursor(cursor).unwrap_or(x11rb::NONE);
    let grabbed = conn
        .conn
        .grab_pointer(
            false,
            window,
            EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            cursor,
            time,
        )
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .is_some_and(|reply| reply.status == GrabStatus::SUCCESS);
    let _ = conn.conn.flush();
    grabbed
}

fn set_cursor(conn: &XcbConnection, session: &Session, cursor: MouseCursor, time: Timestamp) {
    if !session.grabbed {
        return;
    }
    let cursor = conn.get_cursor(cursor).unwrap_or(x11rb::NONE);
    let _ = conn.conn.change_active_pointer_grab(
        cursor,
        time,
        EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
    );
    let _ = conn.conn.flush();
}

fn ungrab(window: &WindowInner, session: &mut Session, time: Timestamp) {
    if std::mem::take(&mut session.grabbed) {
        let _ = window.xcb_connection.conn.ungrab_pointer(time);
        let _ = window.xcb_connection.conn.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_list_escapes_what_a_uri_path_cannot_hold() {
        let paths = [
            PathBuf::from("/tmp/drumany-drag/Drumany A.mid"),
            PathBuf::from("/tmp/x/Drumany A–H #1 100%.mid"),
        ];
        assert_eq!(
            String::from_utf8(uri_list(&paths)).unwrap(),
            "file:///tmp/drumany-drag/Drumany%20A.mid\r\n\
             file:///tmp/x/Drumany%20A%E2%80%93H%20%231%20100%25.mid\r\n"
        );
    }
}
