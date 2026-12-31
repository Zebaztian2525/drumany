//! Every colour in the GUI, in one place.
//!
//! The palette is picked from screenshots of Bitwig Studio (`design/ref/bitwig1.png`,
//! `bitwig2.png`) so the plugin sits well next to Bitwig's own devices. The panel layout (rounded
//! panels, thin frame, centred title in capitals) follows the Masterbus UI
//! (`design/ref/masterbus-ui.png`). Each colour says where it was sampled, or what it was derived
//! from when it isn't a straight pick.

use nih_plug_egui::egui::Color32;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

// --- Surfaces -------------------------------------------------------------------------------

/// Window background: Bitwig's arranger / track list background.
pub const BACKGROUND: Color32 = rgb(0x1a1a1a);
/// Panel surface: Bitwig's device slots in the mixer and its inset displays.
pub const PANEL: Color32 = rgb(0x262626);
/// Panel frame: the thin border around Bitwig's devices in the device chain.
pub const BORDER: Color32 = rgb(0x3c3c3c);
/// Unlit step: Bitwig's device panel surface.
pub const STEP_OFF: Color32 = rgb(0x323232);
/// Unlit step in every other group of four: Bitwig's lighter device background (mixer side).
pub const STEP_OFF_ALT: Color32 = rgb(0x3d3d3d);
/// Button surface (M/S/V, text buttons, note display): Bitwig's buttons in the device chain
/// (Mid/Side, CHAIN) and the transport bar.
pub const BUTTON_OFF: Color32 = rgb(0x494949);
/// Hovered button: the grey of Bitwig's knob rings.
pub const BUTTON_HOVER: Color32 = rgb(0x585858);

// --- Text -----------------------------------------------------------------------------------

/// Text: Bitwig's labels (device parameter names, track names).
pub const TEXT: Color32 = rgb(0xb4b4b4);
/// Secondary text: hints, disabled buttons. Bitwig's dimmed values (the tempo range "55").
pub const DIM_TEXT: Color32 = rgb(0x848484);

// --- Accents --------------------------------------------------------------------------------

/// The main accent: Bitwig's orange, sampled from an active M button and the knob value arcs.
pub const ORANGE: Color32 = rgb(0xff8713);
/// Lit step: Bitwig's own dimmed orange (the M button of the inactive mixer view), a little
/// quieter than [`ORANGE`] so a full grid doesn't glare.
pub const STEP_ON: Color32 = rgb(0xbf650e);
/// Velocity bars: halfway between Bitwig's orange and the yellow of its instrument device dot
/// (`#ffde42`): lighter and warmer than the steps, so the two never mix up.
pub const VELOCITY_BAR: Color32 = rgb(0xffb22a);
/// Lit accent step: a dull rust. Between Bitwig's meter brown (`#764e28`) and [`STEP_ON`].
pub const ACCENT_ON: Color32 = rgb(0x8e4a1f);
/// A step's own (row) accent: a frame in a light version of the accent colour. Derived, not from
/// Bitwig's palette.
pub const ROW_ACCENT: Color32 = rgb(0xf0a060);
/// Bitwig's blue, sampled from the transport display and loop region; the same blue Bitwig gives
/// note / MIDI things (Note FX). Used for V and for selected or active modes.
pub const BLUE: Color32 = rgb(0x3ebaff);
/// The pan lane's bars.
pub const PAN_BAR: Color32 = rgb(0x4fc48a);
/// Mute on: Bitwig's active M button.
pub const MUTE_ON: Color32 = ORANGE;
/// Solo on: Bitwig's active S button.
pub const SOLO_ON: Color32 = rgb(0xd5cb00);
/// Warnings as text (the import's time signature note): Bitwig's solo yellow.
pub const WARNING_TEXT: Color32 = SOLO_ON;
/// A row name the kit has no pad for (after "Match by name"): a light red, readable on the
/// panel. Not from Bitwig's palette.
pub const NO_PAD_TEXT: Color32 = rgb(0xf0645a);
/// The selected file in the import browser: Bitwig's selected row in its file browser.
pub const SELECTED_ROW: Color32 = rgb(0x2c3b45);

// --- Knobs ----------------------------------------------------------------------------------

/// Knob body: as dark as the window, like Bitwig's knob caps.
pub const KNOB_BODY: Color32 = BACKGROUND;
/// Knob rim: Bitwig's knob ring grey.
pub const KNOB_RING: Color32 = BUTTON_HOVER;
/// The unlit part of the value arc, and the scale ticks.
pub const KNOB_TRACK: Color32 = BORDER;
/// The lit part of the value arc: Bitwig's orange.
pub const KNOB_ARC: Color32 = ORANGE;
/// The pointer: light, as on Bitwig's knobs.
pub const KNOB_POINTER: Color32 = rgb(0xd0d0d0);

// --- Playhead ---------------------------------------------------------------------------------
// Discreet, nearly only sensed: no white frame. Same on the accent lane and on every row's own
// playhead (polymeter).

/// The current step, when it is empty: its own colour this much lighter (1.10 = 10 %).
pub const PLAYHEAD_LIGHTEN: f32 = 1.10;
/// The current step, when it is lit: a thin frame in a muted grey, about 28 % opacity
/// (#a0a0a0, premultiplied).
pub const PLAYHEAD_FRAME: Color32 = Color32::from_rgba_premultiplied(45, 45, 45, 72);
/// The frame's width, in points.
pub const PLAYHEAD_FRAME_WIDTH: f32 = 1.0;

/// `color` lightened for the playhead ([`PLAYHEAD_LIGHTEN`]); alpha kept.
pub fn playhead_fill(color: Color32) -> Color32 {
    let up = |c: u8| (c as f32 * PLAYHEAD_LIGHTEN).round().min(255.0) as u8;
    Color32::from_rgba_premultiplied(up(color.r()), up(color.g()), up(color.b()), color.a())
}

// --- Instrument families --------------------------------------------------------------------
//
// The thin strip left of each row name. From the darkest row of Bitwig's track colour palette
// (the swatches in the inspector), so they stay muted next to the orange.

/// Kick: Bitwig palette red.
pub const FAMILY_KICK: Color32 = rgb(0xac233a);
/// Snare, clap, rim: Bitwig palette orange.
pub const FAMILY_SNARE: Color32 = rgb(0xc25e2c);
/// Hi-hats: Bitwig palette yellow.
pub const FAMILY_HIHAT: Color32 = rgb(0xcc9a2c);
/// Toms: Bitwig palette green.
pub const FAMILY_TOM: Color32 = rgb(0x3ba56d);
/// Cymbals and ride: Bitwig's light-blue track colour (`#44c8fe`) at the darkness of the palette
/// row above (that row has no blue in view).
pub const FAMILY_CYMBAL: Color32 = rgb(0x2f8cb2);
/// Percussion: Bitwig palette purple.
pub const FAMILY_PERC: Color32 = rgb(0x7e2677);
/// Anything else: Bitwig's grey (an unlit S button).
pub const FAMILY_OTHER: Color32 = rgb(0x5f5f5f);

// Lit steps in each family's colour: the strip colours a little greyer and, for the dark ones,
// lighter, so a lit step stands clear of the unlit greys (`STEP_OFF`, `STEP_OFF_ALT`) while the
// row accent frame (`ROW_ACCENT`), the ratchet ticks and the playhead frame stay readable on
// them. Snares keep the old lit-step orange ([`STEP_ON`]).

/// Lit kick step: a dusty red.
pub const STEP_KICK: Color32 = rgb(0xa23a4a);
/// Lit snare, clap or rim step: [`STEP_ON`].
pub const STEP_SNARE: Color32 = STEP_ON;
/// Lit hi-hat step: a muted ochre.
pub const STEP_HIHAT: Color32 = rgb(0x9e8236);
/// Lit tom step: a muted green.
pub const STEP_TOM: Color32 = rgb(0x3e8a60);
/// Lit cymbal step: a muted steel blue.
pub const STEP_CYMBAL: Color32 = rgb(0x377f9e);
/// Lit percussion step: a muted plum, lighter than the strip's purple.
pub const STEP_PERC: Color32 = rgb(0x8a4682);
/// Lit step of any other row: a mid grey, clearly lighter than an unlit step.
pub const STEP_OTHER: Color32 = rgb(0x7a7a7a);

/// An instrument family, guessed from a row name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Kick,
    Snare,
    HiHat,
    Tom,
    Cymbal,
    Percussion,
    Other,
}

impl Family {
    /// Every family, in the order the colours panel lists them.
    pub const ALL: [Family; 7] = [
        Family::Kick,
        Family::Snare,
        Family::HiHat,
        Family::Tom,
        Family::Cymbal,
        Family::Percussion,
        Family::Other,
    ];

    /// The family's name in the config file.
    pub fn key(self) -> &'static str {
        match self {
            Family::Kick => "kick",
            Family::Snare => "snare",
            Family::HiHat => "hihat",
            Family::Tom => "tom",
            Family::Cymbal => "cymbal",
            Family::Percussion => "percussion",
            Family::Other => "other",
        }
    }

    /// Its place in [`Family::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// The built-in colour of its strip (see [`crate::family_colours`] for the user's own).
    pub fn color(self) -> Color32 {
        match self {
            Family::Kick => FAMILY_KICK,
            Family::Snare => FAMILY_SNARE,
            Family::HiHat => FAMILY_HIHAT,
            Family::Tom => FAMILY_TOM,
            Family::Cymbal => FAMILY_CYMBAL,
            Family::Percussion => FAMILY_PERC,
            Family::Other => FAMILY_OTHER,
        }
    }

    /// The colour of a lit step in a row of this family.
    pub fn step_color(self) -> Color32 {
        match self {
            Family::Kick => STEP_KICK,
            Family::Snare => STEP_SNARE,
            Family::HiHat => STEP_HIHAT,
            Family::Tom => STEP_TOM,
            Family::Cymbal => STEP_CYMBAL,
            Family::Percussion => STEP_PERC,
            Family::Other => STEP_OTHER,
        }
    }

    /// The family of a row name ("Kick", "HH Open", "Low-Mid Tom", "Ride Bell", "Cowbell" …).
    /// Words are compared case-insensitively: short abbreviations (BD, SD, HH …) must be a whole
    /// word, longer keywords only start one ("Toms", "Kick2"). The first family that matches wins,
    /// in the order of [`FAMILY_WORDS`].
    pub fn of(name: &str) -> Family {
        let lower = name.to_lowercase();
        let words: Vec<&str> = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        for (family, keywords) in FAMILY_WORDS {
            let hit = keywords.iter().any(|key| {
                words.iter().any(|word| {
                    if key.len() <= 2 {
                        word == key
                    } else {
                        word.starts_with(key)
                    }
                })
            });
            if hit {
                return *family;
            }
        }
        Family::Other
    }
}

/// Keywords per family, checked in this order.
const FAMILY_WORDS: &[(Family, &[&str])] = &[
    (Family::Kick, &["kick", "bd", "kd", "bass"]),
    (
        Family::Snare,
        &[
            "snare", "sd", "sn", "clap", "cp", "rim", "rs", "side", "stick", "snap",
        ],
    ),
    (Family::HiHat, &["hh", "oh", "ch", "hat", "hihat"]),
    (Family::Tom, &["tom", "floor"]),
    (
        Family::Cymbal,
        &[
            "ride", "crash", "china", "splash", "cymbal", "cym", "rd", "cr",
        ],
    ),
    (
        Family::Percussion,
        &[
            "perc", "tamb", "cowbell", "conga", "bongo", "timbal", "agogo", "cabasa", "maraca",
            "shake", "whistle", "guiro", "clave", "wood", "block", "cuica", "triangle", "vibra",
            "cajon", "cow", "bell", "djembe", "tabla", "udu",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::Family::{self, *};
    use crate::midi_import::gm_name;

    #[test]
    fn families_from_names() {
        for (name, family) in [
            ("Kick", Kick),
            ("BD 909", Kick),
            ("Bass Drum 2", Kick),
            ("Kick Sub Layer B", Kick),
            ("Snare", Snare),
            ("Electric Snare", Snare),
            ("Hand Clap", Snare),
            ("Side Stick", Snare),
            ("Snare Rimshot 02", Snare),
            ("HH Closed", HiHat),
            ("HH Open", HiHat),
            ("Open Hi-Hat", HiHat),
            ("Hihat.Open", HiHat),
            ("Low-Mid Tom", Tom),
            ("High Floor Tom", Tom),
            ("Toms", Tom),
            ("Ride", Cymbal),
            ("Ride Bell", Cymbal),
            ("Crash 2", Cymbal),
            ("China", Cymbal),
            ("Splash", Cymbal),
            ("Cowbell", Percussion),
            ("Hi Bongo", Percussion),
            ("Tambourine", Percussion),
            ("Open Triangle", Percussion),
            ("Pad 5", Other),
            ("FX Riser", Other),
            ("", Other),
        ] {
            assert_eq!(Family::of(name), family, "{name:?}");
        }
    }

    #[test]
    fn every_gm_drum_has_a_family() {
        for note in 35..=81 {
            let name = gm_name(note);
            assert_ne!(Family::of(&name), Other, "{name:?} ({note})");
        }
    }
}
