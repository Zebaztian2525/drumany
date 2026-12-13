//! Family colours for lit steps: an option, off by default. When on, a row's lit steps take its
//! drum family's colour (as its colour strip, see [`crate::theme::Family`]); when off, every lit
//! step is [`crate::theme::STEP_ON`]. For every Drumany, kept in the config file like the
//! language.

use crate::theme::{Family, STEP_ON};
use nih_plug_egui::egui::Color32;
use std::sync::atomic::AtomicBool;
#[cfg(not(test))]
use std::sync::atomic::Ordering;

/// On, for every instance in this process.
static ON: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// Tests run in parallel: each test thread has its own setting (off).
    static TEST_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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

/// Turn family colours on or off from now on. Outside tests it is also saved in the config file.
pub fn set(on: bool) {
    #[cfg(test)]
    TEST_ON.with(|cell| cell.set(on));
    #[cfg(not(test))]
    {
        ON.store(on, Ordering::Relaxed);
        crate::config::set_family_colours(on);
    }
}

/// The setting from the config file (off if none). When an editor opens.
pub fn load() {
    #[cfg(not(test))]
    if let Some(on) = crate::config::family_colours() {
        ON.store(on, Ordering::Relaxed);
    }
}

/// The colour of a lit step in a row named `name`.
pub fn lit_step(name: &str) -> Color32 {
    if on() {
        Family::of(name).step_color()
    } else {
        STEP_ON
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{STEP_HIHAT, STEP_KICK};

    #[test]
    fn off_by_default_every_lit_step_is_orange_and_on_each_family_has_its_colour() {
        assert!(!on());
        assert_eq!(lit_step("Kick"), STEP_ON);
        assert_eq!(lit_step("HH Closed"), STEP_ON);
        set(true);
        assert_eq!(lit_step("Kick"), STEP_KICK);
        assert_eq!(lit_step("HH Closed"), STEP_HIHAT);
        assert_eq!(lit_step("Snare"), STEP_ON);
        set(false);
        assert_eq!(lit_step("Kick"), STEP_ON);
    }
}
