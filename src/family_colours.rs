//! Family colours. Each row has a strip in its drum family's colour (see
//! [`crate::theme::Family`]), and lit steps can take it too: an option, off by default (then every
//! lit step is [`crate::theme::STEP_ON`]). The user can pick an own colour per family in the
//! colours panel ([`crate::colours_panel`]); it is then used as it is for both the strip and the
//! lit steps, where the built-in colours have a muted shade for the steps. For every Drumany,
//! kept in the config file like the language.

use crate::theme::{Family, STEP_ON};
use nih_plug_egui::egui::Color32;
use std::sync::atomic::AtomicBool;
#[cfg(not(test))]
use std::sync::atomic::Ordering;
#[cfg(not(test))]
use std::sync::Mutex;

const FAMILIES: usize = Family::ALL.len();
type Own = [Option<Color32>; FAMILIES];

/// On, for every instance in this process.
static ON: AtomicBool = AtomicBool::new(false);
/// The user's own colours, for every instance in this process.
#[cfg(not(test))]
static OWN: Mutex<Own> = Mutex::new([None; FAMILIES]);

#[cfg(test)]
thread_local! {
    /// Tests run in parallel: each test thread has its own setting (off, no own colours).
    static TEST_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TEST_OWN: std::cell::Cell<Own> = const { std::cell::Cell::new([None; FAMILIES]) };
}

fn own_colours() -> Own {
    #[cfg(test)]
    {
        TEST_OWN.with(|own| own.get())
    }
    #[cfg(not(test))]
    {
        *OWN.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn store_own(own: Own) {
    #[cfg(test)]
    TEST_OWN.with(|cell| cell.set(own));
    #[cfg(not(test))]
    {
        *OWN.lock().unwrap_or_else(|e| e.into_inner()) = own;
    }
}

/// The colour the user picked for `family`, if any.
pub fn own(family: Family) -> Option<Color32> {
    own_colours()[family.index()]
}

/// Whether any family has a colour of the user's.
pub fn any_own() -> bool {
    own_colours().iter().any(Option::is_some)
}

/// Pick `colour` for `family` (none: back to the built-in colours), and save every own colour
/// in the config file.
pub fn set_own(family: Family, colour: Option<Color32>) {
    let mut own = own_colours();
    if own[family.index()] == colour {
        return;
    }
    own[family.index()] = colour;
    store_own(own);
    let saved: Vec<(&str, [u8; 3])> = Family::ALL
        .iter()
        .filter_map(|&f| own[f.index()].map(|c| (f.key(), [c.r(), c.g(), c.b()])))
        .collect();
    crate::config::set_own_family_colours(&saved);
}

/// Every family back to its built-in colours.
pub fn reset() {
    for family in Family::ALL {
        set_own(family, None);
    }
}

/// The colour of the strip by a row of `family`: the user's own, or the built-in one.
pub fn strip(family: Family) -> Color32 {
    own(family).unwrap_or_else(|| family.color())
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

/// The settings from the config file (off and the built-in colours if none). When an editor
/// opens.
pub fn load() {
    #[cfg(not(test))]
    {
        if let Some(on) = crate::config::family_colours() {
            ON.store(on, Ordering::Relaxed);
        }
        let mut own = [None; FAMILIES];
        for (key, [r, g, b]) in crate::config::own_family_colours() {
            if let Some(family) = Family::ALL.iter().find(|f| f.key() == key) {
                own[family.index()] = Some(Color32::from_rgb(r, g, b));
            }
        }
        store_own(own);
    }
}

/// The colour of a lit step in a row named `name`: orange, or with family colours on its
/// family's (the user's own, or the built-in step shade).
pub fn lit_step(name: &str) -> Color32 {
    if on() {
        let family = Family::of(name);
        own(family).unwrap_or_else(|| family.step_color())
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

    #[test]
    fn an_own_colour_is_the_strip_and_the_lit_step_and_is_saved_until_reset() {
        use crate::theme::FAMILY_KICK;
        let pink = Color32::from_rgb(0xff, 0x40, 0xa0);
        assert_eq!(strip(Family::Kick), FAMILY_KICK);
        set_own(Family::Kick, Some(pink));
        assert_eq!(strip(Family::Kick), pink);
        assert_eq!(strip(Family::Tom), Family::Tom.color());
        // Lit steps only with family colours on.
        assert_eq!(lit_step("Kick"), STEP_ON);
        set(true);
        assert_eq!(lit_step("BD 2"), pink);
        assert_eq!(lit_step("HH Closed"), STEP_HIHAT);
        assert_eq!(
            crate::config::own_family_colours(),
            [("kick".into(), [0xff, 0x40, 0xa0])]
        );
        assert!(any_own());
        reset();
        assert!(!any_own());
        assert_eq!(lit_step("Kick"), STEP_KICK);
        assert!(crate::config::own_family_colours().is_empty());
    }
}
