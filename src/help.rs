//! Help tips: tooltips that explain how something is used. The "?" button in the PATTERN panel
//! turns them on and off for every Drumany (kept in the config file, like the language); on by
//! default. Tooltips that show data (a whole row name, the status details, what Undo undoes) are
//! ordinary tooltips and always shown.

use nih_plug_egui::egui::{self, Id, Rect, Response, Sense, WidgetText};
use std::sync::atomic::AtomicBool;
#[cfg(not(test))]
use std::sync::atomic::Ordering;

/// How long the pointer rests before a help tip shows, in seconds: longer than an ordinary
/// tooltip, so they don't pop up while the mouse just passes over the grid.
pub const DELAY: f32 = 0.8;

/// Help tips on, for every instance in this process.
static ON: AtomicBool = AtomicBool::new(true);

#[cfg(test)]
thread_local! {
    /// Tests run in parallel: each test thread has its own setting (on).
    static TEST_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

pub fn on() -> bool {
    #[cfg(test)]
    {
        let _ = &ON;
        TEST_ON.with(|on| on.get())
    }
    #[cfg(not(test))]
    {
        ON.load(Ordering::Relaxed)
    }
}

/// Turn help tips on or off from now on. Outside tests it is also saved in the config file.
pub fn set(on: bool) {
    #[cfg(test)]
    TEST_ON.with(|cell| cell.set(on));
    #[cfg(not(test))]
    {
        ON.store(on, Ordering::Relaxed);
        crate::config::set_help_tips(on);
    }
}

/// The setting from the config file (on if none). When an editor opens.
pub fn load() {
    #[cfg(not(test))]
    if let Some(on) = crate::config::help_tips() {
        ON.store(on, Ordering::Relaxed);
    }
}

/// Show `text` as a help tip on `response`: when help tips are on and the pointer has rested
/// [`DELAY`] seconds.
pub fn tip(response: Response, text: impl Into<WidgetText>) -> Response {
    if !on() || !response.hovered() {
        return response;
    }
    let still = resting_for(&response.ctx);
    if still < DELAY {
        response
            .ctx
            .request_repaint_after(std::time::Duration::from_secs_f32(DELAY - still));
        return response;
    }
    let text = text.into();
    #[cfg(test)]
    SHOWN.with(|shown| shown.borrow_mut().push(text.text().to_owned()));
    response.on_hover_text(text)
}

#[cfg(test)]
thread_local! {
    /// Tests: the help tips shown, in order.
    static SHOWN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Tests: the help tips shown since the last call.
#[cfg(test)]
pub fn take_shown() -> Vec<String> {
    SHOWN.with(|shown| std::mem::take(&mut *shown.borrow_mut()))
}

/// How long the pointer has stayed where it is, in seconds. Kept here, not taken from egui, which
/// counts a move only once the pointer has a speed.
fn resting_for(ctx: &egui::Context) -> f32 {
    let (pos, time) = ctx.input(|i| (i.pointer.hover_pos(), i.time));
    let id = Id::new("help-tip-rest");
    let since = ctx.data_mut(|data| {
        let rest = data.get_temp_mut_or_insert_with(id, || (pos, time));
        if rest.0 != pos {
            *rest = (pos, time);
        }
        rest.1
    });
    (time - since) as f32
}

/// A help tip over `rect`, for something that gives no response of its own (or that is made of
/// several parts, like a stepper).
pub fn tip_at(ui: &egui::Ui, rect: Rect, id: impl std::hash::Hash, text: impl Into<WidgetText>) {
    if on() {
        tip(
            ui.interact(rect, Id::new(("help", id)), Sense::hover()),
            text,
        );
    }
}
