//! Every text the user sees, in English (the default) and Swedish.
//!
//! [`t`] gives the table of the language in use. The language is chosen with the "EN / SV" button
//! in the editor and kept in the shared config file (see [`crate::config`]), so every instance
//! uses the same one; it is not part of the plugin state.
//!
//! Not here, on purpose:
//! - Parameter names and units (Length, Rate, Velocity Normal …, "steps", "%"): what the host
//!   shows, English in both languages, with unchanged IDs. The knobs use the same names.
//! - Drum names (Kick, Snare, GM names, the default row names "Pad 5" …): data, not interface
//!   text, and the same in both languages.
//! - Note names (C1, F#2), Rate values (1/8, 1/16T), pattern letters, "M", "S", "V", "L", "Gate",
//!   "Latch", "Auto-Advance" and the MIDI import modes: the same in both languages.
//!
//! Texts made at a moment (status lines) stay in the language they were made in until the next
//! one.

use std::sync::atomic::AtomicU8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Sv,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Sv];

    /// The code shown on the language button and saved in the config file.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "EN",
            Lang::Sv => "SV",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL
            .into_iter()
            .find(|lang| lang.code().eq_ignore_ascii_case(code))
    }

    pub fn text(self) -> &'static Text {
        match self {
            Lang::En => &EN,
            Lang::Sv => &SV,
        }
    }
}

/// The language in use, for every instance in this process.
static LANG: AtomicU8 = AtomicU8::new(0);

#[cfg(test)]
thread_local! {
    /// Tests run in parallel: each test thread has its own language (English unless the test
    /// sets one), so no test depends on another.
    static TEST_LANG: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::En) };
}

pub fn lang() -> Lang {
    #[cfg(test)]
    {
        let _ = &LANG;
        TEST_LANG.with(|lang| lang.get())
    }
    #[cfg(not(test))]
    {
        match LANG.load(std::sync::atomic::Ordering::Relaxed) {
            1 => Lang::Sv,
            _ => Lang::En,
        }
    }
}

/// Use `lang` from now on. Outside tests it is also saved in the config file.
pub fn set_lang(lang: Lang) {
    #[cfg(test)]
    TEST_LANG.with(|cell| cell.set(lang));
    #[cfg(not(test))]
    {
        LANG.store(lang as u8, std::sync::atomic::Ordering::Relaxed);
        crate::config::set_language(lang.code());
    }
}

/// The language from the config file (English if none). When an editor opens.
pub fn load() {
    #[cfg(not(test))]
    if let Some(lang) = crate::config::language()
        .as_deref()
        .and_then(Lang::from_code)
    {
        LANG.store(lang as u8, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The texts of the language in use.
pub fn t() -> &'static Text {
    lang().text()
}

/// "1 row" / "2 rows": `one` or `many` after the number.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Every text, in one language.
pub struct Text {
    // Panels.
    pub pattern_panel: &'static str,
    pub midi_panel: &'static str,
    pub grid_panel: &'static str,
    pub import_panel: &'static str,
    pub groove_panel: &'static str,

    // Pattern bar.
    pub playing_none: &'static str,
    pub playing: fn(&str) -> String,
    pub length: &'static str,
    pub rate: &'static str,
    pub bars: &'static str,
    pub follow: &'static str,
    pub in_chain: &'static str,
    pub auto_advance: &'static str,
    pub follow_playback: &'static str,
    pub copy: &'static str,
    pub paste: &'static str,
    pub clear: &'static str,

    // MIDI control.
    pub midi_control: &'static str,
    pub quantize_bar: &'static str,
    pub quantize_step: &'static str,
    pub quantize_immediate: &'static str,
    pub base_note: &'static str,
    pub reset: &'static str,
    pub reset_note: &'static str,
    pub reset_note_off: &'static str,
    pub pass_through: &'static str,

    // Grid.
    pub accent_lane: &'static str,
    pub note_heading: &'static str,
    pub accent_note_heading: &'static str,
    pub grid_tooltip: &'static str,
    pub note_tooltip: &'static str,
    pub accent_note_tooltip: &'static str,
    pub row_length_tooltip: &'static str,
    pub channel_tooltip: &'static str,
    pub family_colours: &'static str,
    /// A–H (Linux, Windows): dragging a pattern out.
    pub pattern_drag_tip: &'static str,
    /// The handle that drags A–H out, and its help tip.
    pub drag_all: &'static str,
    pub drag_all_tip: &'static str,
    /// Over the window while a file is dragged on it.
    pub drop_hint: &'static str,
    pub drop_not_midi_hint: &'static str,
    /// A dropped file that isn't a .mid file (its name).
    pub drop_not_midi: fn(&str) -> String,
    /// Several files dropped: how many after the first were left out.
    pub drop_ignored: fn(usize) -> String,
    pub family_colours_tip: &'static str,
    /// The colours panel: family colours on lit steps (on/off), each family's name in the order
    /// of `Family::ALL`, Reset, and their help tips.
    pub colours_steps: &'static str,
    pub colours_steps_tip: &'static str,
    pub family_names: [&'static str; 7],
    pub colour_pick_tip: &'static str,
    pub colours_reset: &'static str,
    pub colours_reset_tip: &'static str,
    pub blank_row_tooltip: &'static str,
    pub no_pad_tooltip: &'static str,
    pub language_tooltip: &'static str,
    pub help_tooltip: &'static str,
    /// Help tips for the GROOVE knobs, in their order, and how every knob is used.
    pub knob_tips: [&'static str; 10],
    pub knob_use: &'static str,
    /// How the number boxes with − / + are used.
    pub stepper_use: &'static str,
    pub mute_tip: &'static str,
    pub solo_tip: &'static str,
    pub velocity_tip: &'static str,
    /// A row's ▶ button.
    pub preview_tip: &'static str,
    /// The velocity lane's bottom edge.
    pub velocity_lane_grip_tip: &'static str,
    /// A row's G button.
    pub note_length_tip: &'static str,
    /// A row's P button.
    pub pan_tip: &'static str,
    /// The mode switch in the PATTERN panel: drum mode, synth mode, and its tip.
    pub mode_drums: &'static str,
    pub mode_synth: &'static str,
    pub mode_tip: &'static str,
    /// The grid's column menu: a line per column, the Columns button, its tip and the headings'.
    pub column_names: [&'static str; 10],
    pub columns_button: &'static str,
    pub columns_tip: &'static str,
    pub column_headings_tip: &'static str,
    /// The "Accent" label at the left of the accent lane.
    pub accent_lane_tip: &'static str,
    /// The import panel in synth mode, in place of the layout choice.
    pub import_synth: &'static str,
    /// Synth mode: a row's piano key and note name.
    pub synth_row_tip: &'static str,
    /// Synth mode's root note, scale and octave buttons.
    pub root_tip: &'static str,
    pub scales: [&'static str; 7],
    pub scale_tip: &'static str,
    pub octave_down: &'static str,
    pub octave_up: &'static str,
    pub octave_tip: &'static str,
    pub undo_mode: &'static str,
    pub undo_scale: &'static str,
    pub undo_octave: &'static str,
    /// A note length of one step or more: "1 step", "2.5 steps".
    pub gate_steps: fn(f32) -> String,
    /// The on/off button.
    pub power_tip: &'static str,
    /// After a pattern is dragged out while Drumany is on.
    pub drag_out_still_plays: &'static str,
    /// After a pattern with pan is dragged out: while Drumany is on, and off.
    pub drag_out_no_pan_still_plays: &'static str,
    pub drag_out_no_pan: &'static str,
    pub get_pad_names_tip: &'static str,
    pub match_by_name_tip: &'static str,
    pub pattern_length_tip: &'static str,
    pub pattern_rate_tip: &'static str,
    pub bars_tip: &'static str,
    pub in_chain_tip: &'static str,
    pub auto_advance_tip: &'static str,
    pub follow_tip: &'static str,
    pub copy_tip: &'static str,
    pub paste_tip: &'static str,
    pub clear_tip: &'static str,
    pub midi_control_tip: &'static str,
    pub gate_tip: &'static str,
    pub latch_tip: &'static str,
    pub quantize_tip: &'static str,
    pub base_note_tip: &'static str,
    pub reset_tip: &'static str,
    pub play_transport_tip: &'static str,
    pub play_free_tip: &'static str,
    pub play_note_tip: &'static str,
    pub run_tip: &'static str,
    pub tempo_tip: &'static str,
    pub run_host_tip: &'static str,
    pub hold_tip: &'static str,
    pub note_sync_tip: &'static str,
    pub reset_note_tip: &'static str,
    pub pass_through_tip: &'static str,
    pub import_tip: &'static str,
    pub export_tip: &'static str,

    // Pad names from Bitwig.
    pub get_pad_names: &'static str,
    pub match_by_name: &'static str,
    /// "Undo: Import Groove 09.mid".
    pub undo_tooltip: fn(&str) -> String,
    pub redo_tooltip: fn(&str) -> String,
    pub nothing_to_undo: &'static str,
    pub nothing_to_redo: &'static str,
    // What a step in the history is called.
    pub undo_steps: fn(&str) -> String,
    pub undo_accents: fn(&str) -> String,
    pub undo_ratchets: fn(&str) -> String,
    pub undo_velocity: fn(&str) -> String,
    pub undo_gate: fn(&str) -> String,
    pub undo_pan: fn(&str) -> String,
    pub undo_length: fn(&str) -> String,
    pub undo_rate: fn(&str) -> String,
    pub undo_bars: fn(&str) -> String,
    pub undo_in_chain: fn(&str) -> String,
    pub undo_pattern: fn(&str) -> String,
    pub undo_patterns: &'static str,
    pub undo_rows: &'static str,
    pub undo_name: fn(&str) -> String,
    pub undo_note: fn(&str) -> String,
    pub undo_accent_note: fn(&str) -> String,
    pub undo_channel: fn(&str) -> String,
    pub undo_row_length: fn(&str) -> String,
    pub undo_mute: fn(&str) -> String,
    pub undo_solo: fn(&str) -> String,
    pub undo_paste: fn(&str) -> String,
    pub undo_clear: fn(&str) -> String,
    /// The row menu (right-click on a row name) and its Undo labels.
    pub row_name_tip: &'static str,
    pub row_copy: &'static str,
    pub row_paste: &'static str,
    pub row_move: &'static str,
    pub row_clear: &'static str,
    /// The row menu's Fill submenu, its entries ("2nd step") and the Undo label.
    pub row_fill: &'static str,
    pub row_fill_every: fn(usize) -> String,
    pub undo_fill_row: fn(usize, &str) -> String,
    /// The GRID strip's drawing stride ("Draw" 1–4) and its help tip.
    pub draw_every: &'static str,
    pub draw_every_tip: &'static str,
    pub undo_paste_row: fn(&str) -> String,
    pub undo_move_row: fn(&str, &str) -> String,
    pub undo_clear_row: fn(&str) -> String,
    pub undo_import_file: fn(&str) -> String,
    pub asking_bitwig: &'static str,
    pub could_not_ask: fn(&str) -> String,
    pub no_reply: &'static str,
    pub no_reply_tooltip: &'static str,
    pub not_matched_after_import: fn(&str) -> String,
    pub helper_not_answering: &'static str,
    pub bad_reply: fn(&str) -> String,
    pub network_error: fn(&str) -> String,
    pub import_matched: &'static str,
    pub from_track: fn(&str) -> String,
    pub no_track: &'static str,
    pub no_drum_machine: &'static str,
    pub got_pad_names_count: fn(usize) -> String,
    pub matched_count: fn(usize) -> String,
    pub merged_count: fn(usize) -> String,
    pub added_count: fn(usize) -> String,
    pub accent_notes_count: fn(usize) -> String,
    pub no_pad_count: fn(usize) -> String,
    pub got_pad_names_title: &'static str,
    pub matched_title: &'static str,
    pub merged_title: &'static str,
    pub cleared_title: &'static str,
    pub added_title: &'static str,
    pub accent_notes_title: &'static str,
    pub no_pad_title: &'static str,
    /// The kit's name, left out of the row names: "Berlin 512".
    pub kit_name_removed: fn(&str) -> String,

    // Saved patterns.
    pub resize_tip: &'static str,
    pub save_pattern: &'static str,
    pub replace_pattern: &'static str,
    pub pattern_name: &'static str,
    pub save_pattern_tip: &'static str,
    pub pattern_list_tip: &'static str,
    pub pattern_step_tip: &'static str,
    pub only_favorites: &'static str,
    pub only_favorites_tip: &'static str,
    pub no_favorite_patterns: &'static str,
    pub favorite_needs_pattern: &'static str,
    pub no_drum_patterns: &'static str,
    pub no_synth_patterns: &'static str,
    pub pattern_needs_name: &'static str,
    /// Name.
    pub pattern_name_taken: fn(&str) -> String,
    /// Name and folder.
    pub pattern_saved: fn(&str, &str) -> String,
    pub not_a_pattern: &'static str,
    pub undo_load: fn(&str) -> String,

    // MIDI import.
    pub import: &'static str,
    pub import_summary: fn(&str, usize) -> String,
    pub import_length: fn(usize) -> String,
    pub dropped_note: fn(&str, &str, usize) -> String,
    pub dropped: fn(&str) -> String,
    pub no_files: &'static str,
    pub mode: &'static str,
    pub choose_file: &'static str,
    pub file_bars: fn(usize) -> String,
    pub file_length: fn(&str) -> String,
    pub time_signature_warning: fn(&str) -> String,
    pub from_bar: &'static str,
    pub bar_count: &'static str,
    pub spread: &'static str,
    pub match_kit: &'static str,
    pub match_kit_tooltip: &'static str,
    pub guess: fn(&str, &str) -> String,
    pub hits_in: fn(usize, &str) -> String,
    /// "bar 3" / "bars 3–4".
    pub bar_range: fn(usize, usize) -> String,
    pub spread_to: fn(&str, &str) -> String,
    pub to_pattern: fn(&str) -> String,
    pub import_button: &'static str,
    pub cancel: &'static str,
    pub imported: fn(&str, &str) -> String,
    pub imported_to: fn(&str) -> String,
    pub could_not_open_file: fn(&str) -> String,
    pub file_too_big: &'static str,
    pub could_not_read_file: fn(&str) -> String,
    pub could_not_read_folder: fn(&str) -> String,
    pub could_not_read_midi: fn(&str) -> String,
    pub midi_no_timing: &'static str,
    pub midi_smpte: &'static str,
    pub midi_no_notes: &'static str,
    pub guess_uncertain: &'static str,
    pub drumany_export: &'static str,
    pub why_same_rows: &'static str,
    pub why_main_snare_37: &'static str,
    pub why_often_37: &'static str,
    pub why_37_39: &'static str,
    pub why_backbeat: fn(u8) -> String,
    pub why_steady: fn(u8) -> String,
    pub why_outside: fn(&str) -> String,
    pub why_typical_gm: fn(&str) -> String,

    // Favorites (import browser).
    pub favorites: &'static str,
    pub favorites_title: &'static str,
    pub no_favorites: &'static str,
    pub favorite_add: &'static str,
    pub favorite_remove: &'static str,
    pub favorite_missing: &'static str,

    // MIDI export.
    pub export: &'static str,
    pub export_panel: &'static str,
    pub file_name: &'static str,
    pub export_what: &'static str,
    pub export_shown: fn(&str) -> String,
    pub export_notes: &'static str,
    pub export_notes_rows: &'static str,
    pub export_swing: &'static str,
    pub swing_straight: &'static str,
    pub swing_baked: &'static str,
    /// "Pattern B: 2 bars at 1/16".
    pub export_one: fn(&str, usize, &str) -> String,
    /// "A–H: 16 bars, 2 for each pattern in turn".
    pub export_all: fn(usize) -> String,
    pub export_left_out: &'static str,
    pub file_exists: &'static str,
    pub no_file_name: &'static str,
    pub export_button: &'static str,
    pub replace_button: &'static str,
    pub exported: fn(&str) -> String,
    /// The same, when the pattern has pan.
    pub exported_no_pan: fn(&str) -> String,
    pub could_not_write_file: fn(&str) -> String,
}

pub static EN: Text = Text {
    pattern_panel: "PATTERN",
    midi_panel: "MIDI",
    grid_panel: "GRID",
    import_panel: "MIDI IMPORT",
    groove_panel: "GROOVE",

    playing_none: "Playing –",
    playing: |p| format!("Playing {p}"),
    length: "Length",
    rate: "Rate",
    bars: "Bars",
    follow: "Follow",
    in_chain: "In chain",
    auto_advance: "Auto-Advance",
    follow_playback: "Follow playback",
    copy: "Copy",
    paste: "Paste",
    clear: "Clear",

    midi_control: "MIDI control",
    quantize_bar: "Bar",
    quantize_step: "Step",
    quantize_immediate: "Immediate",
    base_note: "Start note",
    reset: "Reset",
    reset_note: "Reset note",
    reset_note_off: "Off",
    pass_through: "Pass through",

    accent_lane: "Accent",
    note_heading: "Note",
    accent_note_heading: "Acc",
    grid_tooltip: "Click: step on/off. Drag: draw or erase (the first step decides), across \
rows too.\nCtrl+click/drag (Cmd+click/drag on macOS): the row's own \
accent.\nShift+click: the row ends here (row length).\n\
Right-click: ratchets 1–4.",
    note_tooltip: "The row's note. Scroll or drag to change, double-click to reset.",
    accent_note_tooltip: "Accent note: played instead of the row's note on accent steps. \
– = none. Scroll or drag to change, double-click to remove.",
    family_colours: "Colours",
    pattern_drag_tip: "Drag onto Bitwig's timeline or a launcher slot: a MIDI clip of this \
        pattern.",
    drag_all: "A–H",
    drag_all_tip: "Drag onto Bitwig's timeline or a launcher slot: A–H as one MIDI clip, 2 bars \
        for each pattern in turn.",
    drop_hint: "Drop to import",
    drop_not_midi_hint: "Only .mid files can be imported",
    drop_not_midi: |name| format!("Not a .mid file, nothing imported: {name}"),
    drop_ignored: |n| {
        if n == 1 {
            "Took the first file; 1 other was ignored".into()
        } else {
            format!("Took the first file; {n} others were ignored")
        }
    },
    family_colours_tip: "Drum family colours: lit steps in family colours or all orange, and \
                         your own colour per family. For every Drumany.",
    colours_steps: "Steps in family colours",
    colours_steps_tip: "Lit steps in their row's family colour, as the strip by the row name. \
                        Off: all orange.",
    family_names: [
        "Kick",
        "Snare, clap",
        "Hi-hat",
        "Tom",
        "Cymbal, ride",
        "Percussion",
        "Other",
    ],
    colour_pick_tip: "Click to pick this family's colour, for its strips and lit steps.",
    colours_reset: "Reset",
    colours_reset_tip: "Every family back to Drumany's own colours.",
    channel_tooltip: "MIDI channel of the row (all patterns), 1–16. Scroll or drag to change, \
                      double-click for channel 1.",
    row_length_tooltip: "Row length. – = follows the pattern. Scroll to change, double-click to \
reset, Shift+click on a step sets the end.",
    blank_row_tooltip: "Empty row: plays nothing. Double-click and give it a name to use it.",
    no_pad_tooltip: "No pad: the kit has no pad for this row. It has steps, so it was kept, on a \
note no pad uses; give it a note or a name that is in the kit.",
    language_tooltip: "Language: English / Swedish (for every Drumany)",
    help_tooltip: "Show help tips",
    knob_tips: [
        "A cap on every pattern's length: each plays its own length or this, whichever is \
         shorter. 32 = no cap.",
        "Step length of the patterns set to Follow, as a note value: 1/16 = 16ths, 1/8T = 8th \
         triplets. A change starts at the next bar.",
        "Velocity of ordinary steps.",
        "Velocity of accented steps.",
        "Delays every second step. 50 % = straight, 66.7 % = triplet feel, 75 % = dotted.",
        "Every note's length, in percent of a step: 90 % as always, lower for shorter, tighter \
         notes. It scales the steps' own note lengths (G) too.",
        "Small random differences per hit in velocity and timing (never early).",
        "A slow, shared wave in velocity and timing over about two bars.",
        "Leaves out steps and adds ghost notes on the snare and hi-hat rows. Accented steps are \
         never left out.",
        "The dice for Humanize, Drift and Chaos: the same Seed always plays the same way.",
    ],
    knob_use: "Drag up/down (Shift: fine), scroll, double-click to reset.",
    stepper_use: "On the value: drag up/down (Shift: slower) or scroll; double-click to type \
                  one (Enter keeps it, Esc cancels).",
    mute_tip: "Mute the row (in every pattern).",
    solo_tip: "Solo: when any row is soloed, only soloed rows play (in every pattern).",
    velocity_tip: "Open the row's velocity lane: click to set a step's velocity, drag to draw \
                   across the steps. Ctrl+drag (Cmd+drag on macOS): a straight line, set on \
                   release.",
    velocity_lane_grip_tip: "Drag to make the lane higher or lower.",
    import_synth: "Synth: the file's notes as they are, the highest at the top.",
    column_names: [
        "M  Mute",
        "S  Solo",
        "V  Velocity",
        "G  Note length",
        "P  Pan",
        "Play: hear the row",
        "Note",
        "Acc  Accent note",
        "L  Row length",
        "Ch  MIDI channel",
    ],
    columns_button: "Columns",
    columns_tip: "Choose which row controls are shown. Hidden ones give the steps more room. M \
                  and S always stay. For every Drumany.",
    column_headings_tip: "Right-click: choose which columns are shown.",
    accent_lane_tip: "Accent on this lane is for every row that plays on the step. For a single \
                      row, Ctrl+click (Cmd+click on macOS) its step: a light frame marks the \
                      row's own accent.",
    mode_drums: "Drums",
    mode_synth: "Synth",
    mode_tip: "Drums: the rows are drum sounds. Synth: the rows are notes of a scale, for a \
               bass line or a melody. Switching changes only the rows' notes, never the \
               patterns.",
    synth_row_tip: "The row's note (set the root and scale above the grid, or the Note box). \
                    Right-click: the row menu.",
    root_tip: "The scale's root note, the lowest row: − and + move it a semitone. The rows are \
               filled again.",
    scales: [
        "Chromatic",
        "Major",
        "Minor",
        "Dorian",
        "Pent. major",
        "Pent. minor",
        "Blues",
    ],
    scale_tip: "The scale the 16 rows are filled with, from the root up, the highest at the top.",
    octave_down: "Oct −",
    octave_up: "Oct +",
    octave_tip: "Every row an octave down or up, notes you set by hand too.",
    undo_mode: "Drums / Synth",
    undo_scale: "Scale",
    undo_octave: "Octave",
    note_length_tip:
        "Open the row's note length lane (gate): how long each step's note sounds, 5 % to 8 \
               steps. Click or drag to draw, Ctrl+drag (Cmd+drag on macOS) for a straight line, \
               double-click for the default (90 %).",
    pan_tip:
        "Open the row's pan lane: each step's place from left (L100) to right (R100). Up is right, \
              down is left. Click or drag to draw, Ctrl+drag for a straight line, double-click for \
              the middle (C).",
    gate_steps: |steps| {
        let text = format!("{steps:.1}");
        let text = text.strip_suffix(".0").unwrap_or(&text);
        if text == "1" {
            "1 step".to_owned()
        } else {
            format!("{text} steps")
        }
    },
    power_tip: "Drumany on/off (the same as Bitwig's on/off button for the device). Off: Drumany \
                plays nothing of its own and lets every incoming note through, so a clip on \
                the track plays alone.",
    drag_out_still_plays: "Drumany still plays – turn it off to hear only the clip.",
    drag_out_no_pan_still_plays: "The clip has no pan. Drumany still plays – turn it off.",
    drag_out_no_pan: "The clip has no pan: MIDI files can't carry it.",
    preview_tip: "Hear the row: plays its note once, at Velocity Normal, also when stopped or \
                  muted.",
    get_pad_names_tip: "Name every row after the pad on its note, in the Drum Machine on the \
                        selected track. Needs Drumany Helper.",
    match_by_name_tip: "Make the rows mirror the kit: each row gets the note of the pad with its \
                        name, keeping its steps. Needs Drumany Helper.",
    pattern_length_tip: "How many steps the shown pattern has.",
    pattern_rate_tip: "The shown pattern's speed. Follow: the Rate knob in GROOVE.",
    bars_tip: "How many bars the pattern plays in the Auto-Advance chain.",
    in_chain_tip: "Include the shown pattern in the Auto-Advance chain.",
    auto_advance_tip: "Play the patterns that are In chain in order, A to H, each for its Bars.",
    follow_tip: "When the playing pattern changes, show it.",
    copy_tip: "Copy the shown pattern.",
    paste_tip: "Paste over the shown pattern.",
    clear_tip: "Clear every step of the shown pattern.",
    midi_control_tip: "Notes into Drumany choose the pattern: the notes shown under A–H.",
    gate_tip: "Gate: a pattern plays while its note is held.",
    latch_tip: "Latch: a note switches to its pattern, which plays until the next note.",
    quantize_tip: "When a switch takes effect: at the next bar, the next step, or at once.",
    base_note_tip: "The note for pattern A; the others follow it.",
    play_transport_tip: "Play with Bitwig's transport, as always.",
    play_free_tip: "Play with Bitwig's transport, or on its own with Run while Bitwig is stopped.",
    tempo_tip: "The tempo Drumany gets from Bitwig. In Free, Run plays in it.",
    play_note_tip:
        "Play while a MIDI note is held, from step 1 each time, whether Bitwig plays or \
                    not. Any note but the ones for A–H and the Reset note. In Synth mode the note \
                    transposes the pattern: the scale's root plays it as written. A new key while \
                    it plays takes over at the next step, without starting over.",
    run_tip: "Start Drumany on its own from step 1, in Bitwig's tempo, and stop it again. When \
              Bitwig starts, Drumany follows it, and stops when Bitwig stops. Also as the \
              parameter Run.",
    run_host_tip: "Bitwig is playing, and Drumany follows it. Run is for when Bitwig is stopped.",
    hold_tip:
        "Keep the pattern playing after you let the key go. A new key takes over at the next \
               step, without starting over. Turn Hold off to stop. Also as the parameter Hold.",
    note_sync_tip: "Play in time with Bitwig: the first key waits for the next step on Bitwig's \
                    grid (or starts at once, if it's just a little late), and the last step rings \
                    out after you let go. Off, the pattern starts exactly with the key. While \
                    Bitwig is stopped there is no grid to follow.",
    reset_tip: "Reset to step 1: every row starts over at the next step, in time. Only while \
                Drumany plays. Also as the parameter Reset to step 1 and the Reset note in MIDI.",
    reset_note_tip: "A MIDI note that does the same as Reset: every row starts over at the next \
                     step. It works without MIDI control too, and isn't passed on. It can't be \
                     one of the notes for A–H.",
    pass_through_tip: "Let other incoming notes through to the Drum Machine.",
    import_tip: "Open the MIDI file browser.",
    export_tip: "Save the shown pattern, or A–H, as a MIDI file.",

    get_pad_names: "Get pad names",
    match_by_name: "Match by name",
    undo_tooltip: |what| format!("Undo: {what}"),
    redo_tooltip: |what| format!("Redo: {what}"),
    nothing_to_undo: "Nothing to undo",
    nothing_to_redo: "Nothing to redo",
    undo_steps: |p| format!("Steps {p}"),
    undo_accents: |p| format!("Accent {p}"),
    undo_ratchets: |p| format!("Ratchets {p}"),
    undo_velocity: |p| format!("Velocity {p}"),
    undo_gate: |p| format!("Note length {p}"),
    undo_pan: |p| format!("Pan {p}"),
    undo_length: |p| format!("Length {p}"),
    undo_rate: |p| format!("Rate {p}"),
    undo_bars: |p| format!("Bars {p}"),
    undo_in_chain: |p| format!("In chain {p}"),
    undo_pattern: |p| format!("Pattern {p}"),
    undo_patterns: "Patterns",
    undo_rows: "Rows",
    undo_name: |row| format!("Name: {row}"),
    undo_note: |row| format!("Note: {row}"),
    undo_accent_note: |row| format!("Acc: {row}"),
    undo_channel: |row| format!("Ch: {row}"),
    undo_row_length: |row| format!("L: {row}"),
    undo_mute: |row| format!("Mute: {row}"),
    undo_solo: |row| format!("Solo: {row}"),
    undo_paste: |p| format!("Paste {p}"),
    undo_clear: |p| format!("Clear {p}"),
    row_name_tip: "Double-click to rename. Right-click for the row menu: copy, paste, move, fill \
        or clear this row's steps in the shown pattern.",
    row_copy: "Copy steps",
    row_paste: "Paste steps",
    row_move: "Move steps to row…",
    row_clear: "Clear row",
    row_fill: "Fill every…",
    row_fill_every: |n| format!("{} step", english_ordinal(n)),
    undo_fill_row: |n, row| format!("Fill every {} step: {row}", english_ordinal(n)),
    draw_every: "Draw",
    draw_every_tip: "Dragging to draw lights every Nth step, counted from where the drag \
        starts (Ctrl-drag for row accents too). 1 = every step. Erasing takes every step.",
    undo_paste_row: |row| format!("Paste steps: {row}"),
    undo_move_row: |a, b| format!("Move steps: {a}, {b}"),
    undo_clear_row: |row| format!("Clear row: {row}"),
    undo_import_file: |file| format!("Import {file}"),
    asking_bitwig: "Asking Bitwig ...",
    could_not_ask: |e| format!("Could not ask Bitwig: {e}"),
    no_reply: "No reply. Add Drumany Helper in Bitwig: Settings > Controllers > Add controller \
> Drumany",
    no_reply_tooltip: "Drumany got no reply from Bitwig within half a second.\n\n\
Drumany Helper must be added in Bitwig: Settings > Controllers > Add controller > Drumany > \
Drumany Helper.\nThe script goes in ~/Bitwig Studio/Controller Scripts/DrumanyHelper/.",
    not_matched_after_import: |why| format!("The import was not matched to the kit: {why}"),
    helper_not_answering: "Drumany Helper is not responding",
    bad_reply: |e| format!("Unexpected reply from Drumany Helper: {e}"),
    network_error: |e| format!("Network error: {e}"),
    import_matched: "Import matched to the kit. ",
    from_track: |track| format!("From track: {track}"),
    no_track: "No track selected in Bitwig",
    no_drum_machine: "no Drum Machine",
    got_pad_names_count: |n| format!("Pad names applied to {}", count(n, "row", "rows")),
    matched_count: |n| format!("{n} matched"),
    merged_count: |n| format!("{n} merged"),
    added_count: |n| format!("{n} new from kit"),
    accent_notes_count: |n| count(n, "accent note", "accent notes"),
    no_pad_count: |n| format!("{n} with no pad"),
    got_pad_names_title: "Got pad names",
    matched_title: "Matched",
    merged_title: "Merged (steps moved to the first row)",
    cleared_title: "Empty rows removed",
    added_title: "New rows from the kit",
    accent_notes_title: "Accent notes",
    no_pad_title: "No pad (has steps, kept in red)",
    kit_name_removed: |kit| format!("Kit name left out of the row names: {kit}"),

    resize_tip: "Drag to resize the window. Double-click for the normal size.",
    save_pattern: "Save",
    replace_pattern: "Replace?",
    pattern_name: "Name",
    save_pattern_tip:
        "Save the shown pattern to a file of its own, to load in any pattern and any \
                       project: steps, accents, ratchets, velocities, note lengths, lengths and \
                       Rate. Not the rows' notes and names.",
    pattern_list_tip: "Saved patterns: click for the list, and on one to load it into the shown \
                       pattern. Undo takes it back. A star after the name: changed since.",
    pattern_step_tip:
        "Load the saved pattern before or after this one into the shown pattern. While \
                       it plays, it changes at the next bar. Undo goes back to what you had before \
                       browsing.",
    only_favorites: "Only favorites",
    only_favorites_tip: "Show only the patterns with a star, here and for the arrows beside the \
                         name.",
    no_favorite_patterns: "No favorites yet: click a star",
    favorite_needs_pattern: "Save or load a pattern first",
    no_drum_patterns: "No saved drum patterns yet",
    no_synth_patterns: "No saved synth patterns yet",
    pattern_needs_name: "Type a name, then Enter",
    pattern_name_taken: |name| format!("{name} is already saved. Once more replaces it"),
    pattern_saved: |name, dir| format!("Saved {name} in {dir}"),
    not_a_pattern: "Not a pattern saved by Drumany",
    undo_load: |name| format!("Load {name}"),
    import: "Import",
    import_summary: |mode, rows| format!("{mode}, {}", count(rows, "row", "rows")),
    import_length: |length| format!(", length {length}"),
    dropped_note: |note, name, hits| format!("{note} {name} ({})", count(hits, "hit", "hits")),
    dropped: |notes| format!("Dropped (more than 16 rows): {notes}"),
    no_files: "No folders or .mid files here",
    mode: "Mode",
    choose_file: "Choose a .mid file in the list.",
    file_bars: |bars| count(bars, "bar", "bars"),
    file_length: |length| format!("Length: {length} (4/4)"),
    time_signature_warning: |signature| {
        format!(
            "Note: the file is in {signature}. It is read as 4/4, so the bars don't match the \
             file's."
        )
    },
    from_bar: "From bar",
    bar_count: "Bars",
    spread: "Split across patterns",
    match_kit: "Match to kit",
    match_kit_tooltip: "After the import: match the rows to the Drum Machine on the track \
selected in Bitwig, as \"Match by name\". Only if Drumany Helper answers. \"Undo import\" undoes \
both.",
    guess: |mode, why| format!("Detected: {mode} – {why}"),
    hits_in: |hits, bars| format!("{} in {bars}", count(hits, "hit", "hits")),
    bar_range: |from, to| {
        if from == to {
            format!("bar {from}")
        } else {
            format!("bars {from}–{to}")
        }
    },
    spread_to: |patterns, parts| format!("Split across {patterns}, bars: {parts}"),
    to_pattern: |p| format!("To pattern {p}"),
    import_button: "Import",
    cancel: "Cancel",
    imported: |file, bars| format!("Imported {file} {bars}"),
    imported_to: |patterns| format!(" to {patterns}"),
    could_not_open_file: |e| format!("Could not open the file: {e}"),
    file_too_big: "The file is too big to be a drum pattern",
    could_not_read_file: |e| format!("Could not read the file: {e}"),
    could_not_read_folder: |e| format!("Could not read the folder: {e}"),
    could_not_read_midi: |e| format!("Could not read the MIDI file: {e}"),
    midi_no_timing: "The MIDI file has no time resolution",
    midi_smpte: "The MIDI file uses SMPTE time, not bars and beats",
    midi_no_notes: "The MIDI file has no notes",
    guess_uncertain: "Uncertain – choose Bitwig or General MIDI",
    drumany_export: "Drumany export detected",
    why_same_rows: "both layouts give the same rows",
    why_main_snare_37: "37 used as main snare",
    why_often_37: "37 played often",
    why_37_39: "37 and 39 together",
    why_backbeat: |note| format!("{note} on beats 2 and 4, as a snare"),
    why_steady: |note| format!("{note} played steadily, as a hi-hat"),
    why_outside: |notes| format!("notes outside 36–51 ({notes})"),
    why_typical_gm: |notes| format!("{notes} as in General MIDI"),

    favorites: "Favorites",
    favorites_title: "Favorites from every folder",
    no_favorites: "No favorites yet: click the star next to a .mid file.",
    favorite_add: "Add to favorites",
    favorite_remove: "Remove from favorites",
    favorite_missing: "The file is no longer there",

    export: "Export",
    export_panel: "MIDI EXPORT",
    file_name: "File name",
    export_what: "Patterns",
    export_shown: |p| format!("Pattern {p}"),
    export_notes: "Notes",
    export_notes_rows: "As the rows",
    export_swing: "Swing",
    swing_straight: "Straight",
    swing_baked: "Baked in",
    export_one: |p, bars, rate| format!("Pattern {p}: {} at {rate}", count(bars, "bar", "bars")),
    export_all: |bars| format!("A–H: {bars} bars, 2 for each pattern in turn"),
    export_left_out: "Straight from the grid: no Humanize, Drift or Chaos. Muted rows are left \
out.",
    file_exists: "A file with this name exists: it will be replaced.",
    no_file_name: "Type a file name.",
    export_button: "Export",
    replace_button: "Replace",
    exported: |name| format!("Exported {name}"),
    exported_no_pan: |name| format!("Exported {name} – pan only comes back in Drumany"),
    could_not_write_file: |e| format!("Could not save the file: {e}"),
};

pub static SV: Text = Text {
    pattern_panel: "MÖNSTER",
    midi_panel: "MIDI",
    grid_panel: "RUTNÄT",
    import_panel: "MIDI-IMPORT",
    groove_panel: "GROOVE",

    playing_none: "Spelar –",
    playing: |p| format!("Spelar {p}"),
    length: "Längd",
    rate: "Rate",
    bars: "Takter",
    follow: "Följ",
    in_chain: "Med i kedjan",
    auto_advance: "Auto-Advance",
    follow_playback: "Följ uppspelning",
    copy: "Kopiera",
    paste: "Klistra in",
    clear: "Rensa",

    midi_control: "MIDI-styrning",
    quantize_bar: "Takt",
    quantize_step: "Steg",
    quantize_immediate: "Direkt",
    base_note: "Startnot",
    reset: "Reset",
    reset_note: "Resetnot",
    reset_note_off: "Av",
    pass_through: "Släpp igenom",

    accent_lane: "Accent",
    note_heading: "Not",
    accent_note_heading: "Acc",
    grid_tooltip: "Klick: steg på/av. Dra: rita eller sudda (det första steget avgör), över \
flera rader också.\nCtrl+klick/dra (Cmd+klick/dra på macOS): radens egen \
accent.\nShift+klick: raden slutar här \
(radlängd).\nHögerklick: upprepningar 1–4.",
    note_tooltip: "Radens not. Mushjul eller dra ändrar, dubbelklick återställer.",
    accent_note_tooltip: "Accent-not: spelas i stället för radens not på accentsteg. – = ingen. \
Mushjul eller dra ändrar, dubbelklick tar bort.",
    family_colours: "Färger",
    pattern_drag_tip: "Dra till Bitwigs tidslinje eller en launcher-slot: ett MIDI-klipp med \
        mönstret.",
    drag_all: "A–H",
    drag_all_tip: "Dra till Bitwigs tidslinje eller en launcher-slot: A–H som ett MIDI-klipp, 2 \
        takter per mönster i följd.",
    drop_hint: "Släpp för att importera",
    drop_not_midi_hint: "Bara .mid-filer kan importeras",
    drop_not_midi: |name| format!("Ingen .mid-fil, inget importerat: {name}"),
    drop_ignored: |n| {
        if n == 1 {
            "Tog den första filen; 1 till ignorerades".into()
        } else {
            format!("Tog den första filen; {n} till ignorerades")
        }
    },
    family_colours_tip: "Trumfamiljernas färger: tända steg i familjens färg eller alla orange, \
                         och en egen färg per familj. För alla Drumany.",
    colours_steps: "Steg i familjefärger",
    colours_steps_tip: "Tända steg i radens familjefärg, som remsan vid radnamnet. Av: alla \
                        orange.",
    family_names: [
        "Kick",
        "Virvel, klapp",
        "Hihat",
        "Tom",
        "Cymbal, ride",
        "Slagverk",
        "Övrigt",
    ],
    colour_pick_tip: "Klicka för att välja familjens färg, för dess remsor och tända steg.",
    colours_reset: "Återställ",
    colours_reset_tip: "Alla familjer tillbaka till Drumanys egna färger.",
    channel_tooltip: "Radens MIDI-kanal (alla mönster), 1–16. Mushjul eller dra ändrar, \
                      dubbelklick ger kanal 1.",
    row_length_tooltip: "Radlängd. – = följer mönstret. Mushjul ändrar, dubbelklick återställer, \
Shift+klick på ett steg sätter slutet.",
    blank_row_tooltip: "Tom rad: spelar inget. Dubbelklicka och ge den ett namn för att använda \
den.",
    no_pad_tooltip: "Ingen pad: kitet har ingen pad för den här raden. Den har steg och fick \
därför stå kvar, på en not som ingen pad använder; ge den en not eller ett namn som finns i \
kitet.",
    language_tooltip: "Språk: engelska / svenska (för alla Drumany)",
    help_tooltip: "Visa hjälptips",
    knob_tips: [
        "Ett tak för alla mönsters längd: varje mönster spelar sin egen längd eller denna, den \
         som är kortast. 32 = inget tak.",
        "Steglängd för mönster som står på Följ, som notvärde: 1/16 = sextondelar, 1/8T = \
         åttondelstrioler. En ändring börjar vid nästa takt.",
        "Velocity för vanliga steg.",
        "Velocity för accentsteg.",
        "Fördröjer vartannat steg. 50 % = rakt, 66,7 % = triolkänsla, 75 % = punkterat.",
        "Alla toners längd, i procent av ett steg: 90 % som alltid, lägre för kortare, tajtare \
         toner. Den skalar stegens egna notlängder (G) också.",
        "Små slumpvisa skillnader per slag i velocity och timing (aldrig för tidigt).",
        "En långsam, gemensam våg i velocity och timing över ungefär två takter.",
        "Utelämnar steg och lägger till spökslag på virvel- och hihat-raderna. Accentsteg \
         utelämnas aldrig.",
        "Tärningen för Humanize, Drift och Chaos: samma Seed spelar alltid likadant.",
    ],
    knob_use: "Dra upp/ner (Shift: fint), mushjul, dubbelklick återställer.",
    stepper_use: "På värdet: dra upp/ner (Shift: långsammare) eller mushjul; dubbelklicka för \
                  att skriva in ett (Enter sparar, Esc avbryter).",
    mute_tip: "Tysta raden (i alla mönster).",
    solo_tip: "Solo: när någon rad är solo spelar bara solo-raderna (i alla mönster).",
    velocity_tip: "Öppna radens velocity-fält: klicka för att ställa ett stegs velocity, dra för \
                   att rita över stegen. Ctrl+dra (Cmd+dra på macOS): en rak linje, som sätts \
                   när du släpper.",
    velocity_lane_grip_tip: "Dra för att göra fältet högre eller lägre.",
    import_synth: "Synth: filens toner som de är, den högsta överst.",
    column_names: [
        "M  Tysta",
        "S  Solo",
        "V  Velocity",
        "G  Notlängd",
        "P  Panorering",
        "Spela: lyssna på raden",
        "Note  Ton",
        "Acc  Accentton",
        "L  Radlängd",
        "Ch  MIDI-kanal",
    ],
    columns_button: "Kolumner",
    columns_tip: "Välj vilka radkontroller som visas. Dolda ger stegen mer plats. M och S finns \
                  alltid kvar. För alla Drumany.",
    column_headings_tip: "Högerklick: välj vilka kolumner som visas.",
    accent_lane_tip: "Accent i det här fältet gäller alla rader som spelar på steget. För en \
                      enskild rad: Ctrl+klicka (Cmd+klick på macOS) radens steg, en ljus ram \
                      visar radens egen accent.",
    mode_drums: "Trummor",
    mode_synth: "Synth",
    mode_tip: "Trummor: raderna är trumljud. Synth: raderna är toner i en skala, för en basgång \
               eller en melodi. Ett byte ändrar bara radernas toner, aldrig mönstren.",
    synth_row_tip: "Radens ton (ställ grundton och skala ovanför rutnätet, eller Note-rutan). \
                    Högerklick: radmenyn.",
    root_tip: "Skalans grundton, den lägsta raden: − och + flyttar den ett halvtonsteg. Raderna \
               fylls på nytt.",
    scales: [
        "Kromatisk",
        "Dur",
        "Moll",
        "Dorisk",
        "Pent. dur",
        "Pent. moll",
        "Blues",
    ],
    scale_tip: "Skalan som de 16 raderna fylls med, från grundtonen och uppåt, den högsta överst.",
    octave_down: "Okt −",
    octave_up: "Okt +",
    octave_tip: "Alla rader en oktav ned eller upp, även toner du ställt för hand.",
    undo_mode: "Trummor / Synth",
    undo_scale: "Skala",
    undo_octave: "Oktav",
    note_length_tip:
        "Öppna radens notlängdsfält (gate): hur länge varje stegs ton klingar, 5 % till 8 \
               steg. Klicka eller dra för att rita, Ctrl+dra (Cmd+dra på macOS) för en rak \
               linje, dubbelklicka för standard (90 %).",
    pan_tip:
        "Öppna radens panoreringsfält: varje stegs plats från vänster (L100) till höger (R100). \
              Uppåt är höger, nedåt är vänster. Klicka eller dra för att rita, Ctrl+dra för en rak \
              linje, dubbelklicka för mitten (C).",
    gate_steps: |steps| {
        let text = format!("{steps:.1}").replace('.', ",");
        let text = text.strip_suffix(",0").unwrap_or(&text);
        format!("{text} steg")
    },
    power_tip: "Drumany av/på (samma som Bitwigs av/på-knapp för enheten). Av: Drumany spelar \
                inget eget och släpper igenom alla inkommande noter, så att ett klipp på spåret \
                spelar ensamt.",
    drag_out_still_plays: "Drumany spelar än – stäng av den för att bara höra klippet.",
    drag_out_no_pan_still_plays: "Klippet saknar panorering. Drumany spelar än – stäng av den.",
    drag_out_no_pan: "Klippet saknar panorering: MIDI-filer har ingen.",
    preview_tip: "Lyssna på raden: spelar dess not en gång, med Velocity Normal, även när \
                  transporten står still eller raden är tystad (M).",
    get_pad_names_tip: "Ge varje rad namnet på paden på dess not, i Drum Machine på det \
                        markerade spåret. Kräver Drumany Helper.",
    match_by_name_tip: "Låt raderna spegla kitet: varje rad får noten för paden med dess namn \
                        och behåller sina steg. Kräver Drumany Helper.",
    pattern_length_tip: "Hur många steg det visade mönstret har.",
    pattern_rate_tip: "Det visade mönstrets hastighet. Följ: Rate-ratten i GROOVE.",
    bars_tip: "Hur många takter mönstret spelar i Auto-Advance-kedjan.",
    in_chain_tip: "Ta med det visade mönstret i Auto-Advance-kedjan.",
    auto_advance_tip: "Spela mönstren som är Med i kedjan i ordning, A till H, vart och ett i \
                       sina takter.",
    follow_tip: "Visa mönstret som spelas när det byts.",
    copy_tip: "Kopiera det visade mönstret.",
    paste_tip: "Klistra in över det visade mönstret.",
    clear_tip: "Töm alla steg i det visade mönstret.",
    midi_control_tip: "Noter in till Drumany väljer mönster: noterna under A–H.",
    gate_tip: "Gate: ett mönster spelar medan dess not hålls.",
    latch_tip: "Latch: en not byter till sitt mönster, som spelar tills nästa not kommer.",
    quantize_tip: "När ett byte sker: vid nästa takt, nästa steg eller direkt.",
    base_note_tip: "Noten för mönster A; de andra följer efter.",
    play_transport_tip: "Spela med Bitwigs transport, som alltid.",
    play_free_tip: "Spela med Bitwigs transport, eller på egen hand med Run när Bitwig står still.",
    tempo_tip: "Tempot som Drumany får från Bitwig. I Free spelar Run i det.",
    play_note_tip: "Spela medan en MIDI-not hålls nere, från steg 1 varje gång, vare sig Bitwig \
                    spelar eller inte. Alla noter utom de för A–H och Resetnoten. I Synth-läge \
                    transponerar noten mönstret: skalans grundton spelar det som det är skrivet. \
                    En ny tangent medan det spelar tar över vid nästa steg, utan omstart.",
    run_tip: "Starta Drumany på egen hand från steg 1, i Bitwigs tempo, och stoppa den igen. När \
              Bitwig startar följer Drumany med, och stoppar när Bitwig stoppar. Finns också \
              som parametern Run.",
    run_host_tip: "Bitwig spelar, och Drumany följer med. Run är till för när Bitwig står still.",
    hold_tip: "Låt mönstret spela vidare när du släpper tangenten. En ny tangent tar över vid \
               nästa steg, utan omstart. Slå av Hold för att stoppa. Finns också som parametern \
               Hold.",
    note_sync_tip:
        "Spela i takt med Bitwig: den första tangenten väntar till nästa steg i Bitwigs \
                    rutnät (eller startar direkt om den bara är lite sen), och det sista steget \
                    klingar ut när du släpper. Av startar mönstret exakt med tangenten. När Bitwig \
                    står still finns inget rutnät att följa.",
    reset_tip: "Börja om från steg 1: alla rader börjar om vid nästa steg, i takt. Bara medan \
                Drumany spelar. Finns också som parametern Reset to step 1 och som Resetnot \
                under MIDI.",
    reset_note_tip: "En MIDI-not som gör samma sak som Reset: alla rader börjar om vid nästa \
                     steg. Den fungerar även utan MIDI control och släpps inte igenom. Den kan \
                     inte vara någon av noterna för A–H.",
    pass_through_tip: "Släpp igenom andra inkommande noter till Drum Machine.",
    import_tip: "Öppna MIDI-filbläddraren.",
    export_tip: "Spara det visade mönstret, eller A–H, som MIDI-fil.",

    get_pad_names: "Hämta padnamn",
    match_by_name: "Matcha efter namn",
    undo_tooltip: |what| format!("Ångra: {what}"),
    redo_tooltip: |what| format!("Gör om: {what}"),
    nothing_to_undo: "Inget att ångra",
    nothing_to_redo: "Inget att göra om",
    undo_steps: |p| format!("Steg {p}"),
    undo_accents: |p| format!("Accent {p}"),
    undo_ratchets: |p| format!("Upprepningar {p}"),
    undo_velocity: |p| format!("Velocity {p}"),
    undo_gate: |p| format!("Notlängd {p}"),
    undo_pan: |p| format!("Panorering {p}"),
    undo_length: |p| format!("Längd {p}"),
    undo_rate: |p| format!("Rate {p}"),
    undo_bars: |p| format!("Takter {p}"),
    undo_in_chain: |p| format!("Med i kedjan {p}"),
    undo_pattern: |p| format!("Mönster {p}"),
    undo_patterns: "Mönster",
    undo_rows: "Rader",
    undo_name: |row| format!("Namn: {row}"),
    undo_note: |row| format!("Not: {row}"),
    undo_accent_note: |row| format!("Acc: {row}"),
    undo_channel: |row| format!("Ch: {row}"),
    undo_row_length: |row| format!("L: {row}"),
    undo_mute: |row| format!("Tysta: {row}"),
    undo_solo: |row| format!("Solo: {row}"),
    undo_paste: |p| format!("Klistra in {p}"),
    undo_clear: |p| format!("Rensa {p}"),
    row_name_tip: "Dubbelklicka för att byta namn. Högerklicka för radmenyn: kopiera, klistra \
        in, flytta, fyll eller rensa radens steg i det visade mönstret.",
    row_copy: "Kopiera steg",
    row_paste: "Klistra in steg",
    row_move: "Flytta steg till rad…",
    row_clear: "Rensa rad",
    row_fill: "Fyll vart…",
    row_fill_every: |n| format!("{} steg", swedish_ordinal(n)),
    undo_fill_row: |n, row| format!("Fyll vart {} steg: {row}", swedish_ordinal(n)),
    draw_every: "Rita",
    draw_every_tip: "Att dra för att rita tänder vart N:e steg, räknat från där draget börjar \
        (även Ctrl-drag för radaccenter). 1 = alla steg. Att sudda tar alla steg.",
    undo_paste_row: |row| format!("Klistra in steg: {row}"),
    undo_move_row: |a, b| format!("Flytta steg: {a}, {b}"),
    undo_clear_row: |row| format!("Rensa rad: {row}"),
    undo_import_file: |file| format!("Import {file}"),
    asking_bitwig: "Frågar Bitwig ...",
    could_not_ask: |e| format!("Kunde inte fråga Bitwig: {e}"),
    no_reply: "Inget svar. Lägg till Drumany Helper i Bitwig: Settings > Controllers > Add \
controller > Drumany",
    no_reply_tooltip: "Drumany fick inget svar från Bitwig inom en halv sekund.\n\n\
Drumany Helper måste vara tillagd i Bitwig: Settings > Controllers > Add controller > Drumany > \
Drumany Helper.\nSkriptet ska ligga i ~/Bitwig Studio/Controller Scripts/DrumanyHelper/.",
    not_matched_after_import: |why| format!("Importen matchades inte mot kitet: {why}"),
    helper_not_answering: "Drumany Helper svarar inte",
    bad_reply: |e| format!("Obegripligt svar från Bitwig: {e}"),
    network_error: |e| format!("Nätverksfel: {e}"),
    import_matched: "Import matchad mot kitet. ",
    from_track: |track| format!("Från spår: {track}"),
    no_track: "Inget spår markerat i Bitwig",
    no_drum_machine: "ingen Drum Machine",
    got_pad_names_count: |n| count(n, "rad fick padnamn", "rader fick padnamn"),
    matched_count: |n| count(n, "matchad", "matchade"),
    merged_count: |n| count(n, "ihopslagen", "ihopslagna"),
    added_count: |n| count(n, "ny från kitet", "nya från kitet"),
    accent_notes_count: |n| count(n, "accent-not", "accent-noter"),
    no_pad_count: |n| format!("{n} utan pad"),
    got_pad_names_title: "Fick padnamn",
    matched_title: "Matchade",
    merged_title: "Ihopslagna (stegen till den första)",
    cleared_title: "Tomma rader borttagna",
    added_title: "Nya rader från kitet",
    accent_notes_title: "Accent-noter",
    no_pad_title: "Ingen pad (har steg, står kvar i rött)",
    kit_name_removed: |kit| format!("Kitnamnet utelämnat i radnamnen: {kit}"),

    resize_tip: "Dra för att ändra fönstrets storlek. Dubbelklicka för normal storlek.",
    save_pattern: "Spara",
    replace_pattern: "Ersätt?",
    pattern_name: "Namn",
    save_pattern_tip: "Spara det visade mönstret i en egen fil, att läsa in i vilket mönster och \
                       projekt som helst: steg, accenter, ratchets, velocity, notlängder, längder \
                       och Rate. Inte radernas noter och namn.",
    pattern_list_tip:
        "Sparade mönster: klicka för listan, och på ett av dem för att läsa in det i \
                       det visade mönstret. Ångra tar tillbaka det. En stjärna efter namnet: \
                       ändrat sedan dess.",
    pattern_step_tip: "Läs in det sparade mönstret före eller efter i det visade mönstret. Medan \
                       det spelar byts det på nästa takt. Ångra går tillbaka till det du hade \
                       innan du bläddrade.",
    only_favorites: "Bara favoriter",
    only_favorites_tip: "Visa bara mönstren med stjärna, här och för pilarna vid namnet.",
    no_favorite_patterns: "Inga favoriter än: klicka på en stjärna",
    favorite_needs_pattern: "Spara eller läs in ett mönster först",
    no_drum_patterns: "Inga sparade trummönster än",
    no_synth_patterns: "Inga sparade synthmönster än",
    pattern_needs_name: "Skriv ett namn och tryck Enter",
    pattern_name_taken: |name| format!("{name} finns redan. En gång till ersätter det"),
    pattern_saved: |name, dir| format!("Sparade {name} i {dir}"),
    not_a_pattern: "Inte ett mönster sparat av Drumany",
    undo_load: |name| format!("Läs in {name}"),
    import: "Import",
    import_summary: |mode, rows| format!("{mode}, {}", count(rows, "rad", "rader")),
    import_length: |length| format!(", längd {length}"),
    dropped_note: |note, name, hits| format!("{note} {name} ({hits} slag)"),
    dropped: |notes| format!("Föll bort (fler än 16 rader): {notes}"),
    no_files: "Inga mappar eller .mid-filer här",
    mode: "Läge",
    choose_file: "Välj en .mid-fil i listan.",
    file_bars: |bars| count(bars, "takt", "takter"),
    file_length: |length| format!("Längd: {length} (4/4)"),
    time_signature_warning: |signature| {
        format!(
            "Obs: filen har taktart {signature}. Den läses som 4/4, så takterna stämmer inte \
             med filens."
        )
    },
    from_bar: "Från takt",
    bar_count: "Antal takter",
    spread: "Fördela över mönster",
    match_kit: "Matcha mot kitet",
    match_kit_tooltip: "Efter importen: matcha raderna mot Drum Machine på spåret som är markerat \
i Bitwig, som \"Matcha efter namn\". Bara om Drumany Helper svarar. \"Ångra import\" ångrar båda.",
    guess: |mode, why| format!("Hittat: {mode} – {why}"),
    hits_in: |hits, bars| format!("{hits} slag i {bars}"),
    bar_range: |from, to| {
        if from == to {
            format!("takt {from}")
        } else {
            format!("takt {from}–{to}")
        }
    },
    spread_to: |patterns, parts| format!("Fördelas på {patterns}, takt: {parts}"),
    to_pattern: |p| format!("Till mönster {p}"),
    import_button: "Importera",
    cancel: "Avbryt",
    imported: |file, bars| format!("Importerat {file} {bars}"),
    imported_to: |patterns| format!(" till {patterns}"),
    could_not_open_file: |e| format!("Kunde inte öppna filen: {e}"),
    file_too_big: "Filen är för stor för att vara ett trummönster",
    could_not_read_file: |e| format!("Kunde inte läsa filen: {e}"),
    could_not_read_folder: |e| format!("Kunde inte läsa mappen: {e}"),
    could_not_read_midi: |e| format!("Kunde inte läsa MIDI-filen: {e}"),
    midi_no_timing: "MIDI-filen saknar tidsupplösning",
    midi_smpte: "MIDI-filen använder SMPTE-tid, inte takt och slag",
    midi_no_notes: "MIDI-filen innehåller inga noter",
    guess_uncertain: "Osäkert – välj Bitwig eller General MIDI",
    drumany_export: "Export från Drumany hittad",
    why_same_rows: "båda ger samma rader",
    why_main_snare_37: "37 används som virvel",
    why_often_37: "37 spelas ofta",
    why_37_39: "37 och 39 tillsammans",
    why_backbeat: |note| format!("{note} på slag 2 och 4, som en virvel"),
    why_steady: |note| format!("{note} spelas jämnt, som en hihat"),
    why_outside: |notes| format!("noter utanför 36–51 ({notes})"),
    why_typical_gm: |notes| format!("{notes} som i General MIDI"),

    favorites: "Favoriter",
    favorites_title: "Favoriter från alla mappar",
    no_favorites: "Inga favoriter än: klicka på stjärnan vid en .mid-fil.",
    favorite_add: "Lägg till i favoriter",
    favorite_remove: "Ta bort från favoriter",
    favorite_missing: "Filen finns inte längre",

    export: "Export",
    export_panel: "MIDI-EXPORT",
    file_name: "Filnamn",
    export_what: "Mönster",
    export_shown: |p| format!("Mönster {p}"),
    export_notes: "Noter",
    export_notes_rows: "Som raderna",
    export_swing: "Swing",
    swing_straight: "Rak",
    swing_baked: "Inbakad",
    export_one: |p, bars, rate| format!("Mönster {p}: {} i {rate}", count(bars, "takt", "takter")),
    export_all: |bars| format!("A–H: {bars} takter, 2 per mönster i följd"),
    export_left_out: "Rakt från rutnätet: utan Humanize, Drift och Chaos. Tystade rader tas inte \
med.",
    file_exists: "Det finns en fil med det namnet: den ersätts.",
    no_file_name: "Skriv ett filnamn.",
    export_button: "Exportera",
    replace_button: "Ersätt",
    exported: |name| format!("Exporterade {name}"),
    exported_no_pan: |name| format!("Exporterade {name} – panorering läses bara av Drumany"),
    could_not_write_file: |e| format!("Kunde inte spara filen: {e}"),
};

/// "2nd", "3rd", "4th", "11th", "21st" …
fn english_ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// "2:a", "3:e", "4:e", "21:a" …
fn swedish_ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11 | 12) => "e",
        (1 | 2, _) => "a",
        _ => "e",
    };
    format!("{n}:{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_english_is_the_default() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
        }
        assert_eq!(Lang::from_code("sv"), Some(Lang::Sv));
        assert_eq!(Lang::from_code("fi"), None);
        assert_eq!(lang(), Lang::En);
        assert_eq!(t().grid_panel, "GRID");
    }

    #[test]
    fn plurals_and_bar_ranges() {
        assert_eq!((EN.file_bars)(1), "1 bar");
        assert_eq!((EN.file_bars)(4), "4 bars");
        assert_eq!((SV.file_bars)(4), "4 takter");
        assert_eq!((EN.bar_range)(3, 3), "bar 3");
        assert_eq!((EN.bar_range)(3, 4), "bars 3–4");
        assert_eq!((SV.bar_range)(3, 4), "takt 3–4");
        assert_eq!((EN.hits_in)(1, "bar 2"), "1 hit in bar 2");
        assert_eq!((SV.matched_count)(1), "1 matchad");
    }
}
