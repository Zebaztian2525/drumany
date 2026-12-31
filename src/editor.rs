//! Step-grid editor: accent lane + 16 rows × 32 steps (two bars), mute/solo/velocity buttons, an
//! editable name and a MIDI note per row, a per-step velocity lane under one row at a time, a
//! playhead column and a row of knobs (length, velocities, swing | humanize, drift, chaos, seed). Above the grid: the
//! pattern row A–H (see [`crate::pattern_bar`]) and MIDI import (see [`crate::import_panel`]),
//! whose browser panel takes the grid's place while open. The grid shows one pattern at a time.
//!
//! The window can be resized from its bottom-right corner. Everything is laid out for
//! [`WIDTH`] × [`HEIGHT`] and scaled with the window: the cells fill the space, and sizes, gaps
//! and text follow the smaller of the width and height ratios.

use crate::columns::{Column, Columns};
use crate::export_panel;
use crate::history::{self, History};
use crate::i18n::{self, t, Lang};
use crate::import_panel::{self, ImportUi, TOOLBAR_HEIGHT};
use crate::knob::{self, knob};
use crate::midi_export::Which;
use crate::pad_names::{self, PadsUi};
use crate::pattern::{
    note_name, Pattern, Slot, DEFAULT_GATE, DEFAULT_NOTES, MAX_CHANNEL, MAX_GATE, MAX_NAME_CHARS,
    MAX_PAN, MIN_GATE, NUM_ROWS, NUM_STEPS,
};
use crate::pattern_bar::{self, PatternBarUi};
use crate::pattern_library::LibraryUi;
use crate::play_mode::{PlayMode, Running};
use crate::DrumanyParams;
use nih_plug::prelude::{Editor, ParamSetter};
use nih_plug_egui::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, Vec2,
};
use nih_plug_egui::resizable_window::ResizableWindow;
use nih_plug_egui::{create_egui_editor, EguiState};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

/// Start size, and the size every layout constant below is designed for (scale 1).
pub const WIDTH: u32 = 1240;
pub const HEIGHT: u32 = 800;
/// The corner can't drag the window smaller than this.
const MIN_WIDTH: f32 = 800.0;
const MIN_HEIGHT: f32 = 520.0;

use crate::theme::{
    Family, ACCENT_ON, BLUE, BORDER, BUTTON_HOVER, MUTE_ON, PANEL, SOLO_ON, VELOCITY_BAR,
};
pub(crate) use crate::theme::{BACKGROUND, BUTTON_OFF, STEP_OFF, STEP_OFF_ALT, STEP_ON, TEXT};
/// Ratchet ticks: dark on a lit step, dim text colour on an unlit one.
const RATCHET_TICK_ON: Color32 = BACKGROUND;
const RATCHET_TICK_OFF: Color32 = crate::theme::DIM_TEXT;
const RATCHET_TICK_WIDTH: f32 = 2.0;
const RATCHET_TICK_GAP: f32 = 3.0;
/// Tick height as a fraction of the cell height.
const RATCHET_TICK_HEIGHT: f32 = 0.4;
/// Steps beyond the pattern length are drawn at this opacity over the background.
const OUT_OF_LENGTH_ALPHA: f32 = 0.35;
/// Velocity bar of a step that follows the global Velocity Normal.
const FOLLOW_GLOBAL_ALPHA: f32 = 0.35;
/// Velocity bar of a step that is off.
const STEP_OFF_BAR_ALPHA: f32 = 0.45;
/// Height of the velocity lane, in drum-row heights: what it starts at, and the least and most
/// that dragging its bottom edge sets. The height is kept in `config.json`.
pub(crate) const VELOCITY_LANE_ROWS: f32 = 3.0;
const MIN_VELOCITY_LANE_ROWS: f32 = 1.5;
const MAX_VELOCITY_LANE_ROWS: f32 = 8.0;
/// While the velocity lane is open the drum rows shrink to make room, but never below this
/// (pixels): a lane that would need more room is as high as fits (in the smallest window, about
/// three rows).
const MIN_ROW_HEIGHT: f32 = 13.0;
/// The highest a row gets (at scale 1; the start size has 21): in a tall, narrow window the rest is
/// left empty below the rows.
const MAX_ROW_HEIGHT: f32 = 32.0;
/// The grip on the velocity lane's bottom edge: how far it reaches up into the lane (points).
const LANE_GRIP_INTO: f32 = 3.0;
const CORNER_RADIUS: u8 = 3;

const MARGIN: f32 = 12.0;
/// Space between panels.
const PANEL_GAP: f32 = 8.0;
/// A panel's title strip, above its content.
const PANEL_HEADER: f32 = 22.0;
/// Space inside a panel around its content (sides and bottom).
const PANEL_PADDING: f32 = 10.0;
const PANEL_RADIUS: u8 = 6;
const PANEL_TITLE_FONT_SIZE: f32 = 12.0;
/// The EN / SV buttons in the top right corner.
const LANGUAGE_BUTTON_WIDTH: f32 = 24.0;
/// Room on each side of "Colours" in the GRID title strip.
const FAMILY_COLOURS_PADDING: f32 = 8.0;
/// Between the "?" (help tips) button and EN.
const HELP_BUTTON_GAP: f32 = 8.0;
const LANGUAGE_BUTTON_HEIGHT: f32 = 15.0;
/// The bold font family of the panel titles (Open Sans Bold, see `assets/fonts`).
const BOLD: &str = "bold";
/// Room for the family strip left of a row name, and the space after it.
const FAMILY_STRIP_WIDTH: f32 = 3.0;
const FAMILY_STRIP_GAP: f32 = 6.0;
/// The family strip's height, as a fraction of the row height.
const FAMILY_STRIP_HEIGHT: f32 = 0.7;
/// Room for the family strip and a row name of about 20 characters, such as "Hi-Hat Closed Tight"
/// (plus [`NAME_PADDING`]). Longer (wider) names end in "…" and are shown whole in a tooltip.
const NAME_WIDTH: f32 = 150.0 + FAMILY_STRIP_WIDTH + FAMILY_STRIP_GAP;
const BUTTON_SIZE: f32 = 20.0;
const BUTTON_GAP: f32 = 4.0;
/// The Draw setting's strides, and room around it in the GRID title strip.
const DRAW_EVERY: [usize; 4] = [1, 2, 3, 4];
const DRAW_EVERY_GAP: f32 = 12.0;
const DRAW_LABEL_GAP: f32 = 5.0;
/// The row's MIDI note, right of the V button.
const NOTE_WIDTH: f32 = 32.0;
/// The frame around a step with its row's own accent.
const ROW_ACCENT_FRAME: f32 = 1.5;
const ROW_ACCENT_COLOR: Color32 = crate::theme::ROW_ACCENT;
/// The row's accent note, right of the note.
const ACCENT_NOTE_WIDTH: f32 = 32.0;
/// The row's own length, right of the accent note.
const ROW_LENGTH_WIDTH: f32 = 22.0;
/// Pixels of vertical drag per step on the row length display.
const ROW_LENGTH_DRAG_PIXELS: f32 = 8.0;
/// The MIDI channel box ("Ch", 1–16) after L, and the drag per channel.
const CHANNEL_WIDTH: f32 = 22.0;
const CHANNEL_DRAG_PIXELS: f32 = 8.0;
/// Pixels of vertical drag per semitone on the note display.
const NOTE_DRAG_PIXELS: f32 = 8.0;
/// Space between the note display and the grid.
const BUTTONS_TO_GRID: f32 = 14.0;
const CELL_GAP: f32 = 4.0;
/// Extra space between groups of four steps.
const GROUP_GAP: f32 = 8.0;
/// Further space between the two bars (steps 16 and 17).
const BAR_GAP: f32 = 12.0;
const STEPS_PER_BAR: usize = 16;
/// Extra space between the accent lane and the drum rows.
const ACCENT_GAP: f32 = 8.0;
const CONTROLS_HEIGHT: f32 = knob::HEIGHT;
/// Extra space between the two groups of four knobs.
const KNOB_GROUP_GAP: f32 = 40.0;
pub(crate) const FONT_SIZE: f32 = 13.0;
pub(crate) const BUTTON_FONT_SIZE: f32 = 11.0;
const VALUE_FONT_SIZE: f32 = 11.0;
/// Space between the import status text and the MIDI settings.
const MIDI_SETTINGS_GAP: f32 = 16.0;
/// Half the width kept for the MIDI panel's title; the status is left of it.
const MIDI_TITLE_ROOM: f32 = 24.0;
/// The A–H drag handle: room on each side, the grip's dots (two columns, spacing, radius) and the
/// room between the grip and "A–H".
const DRAG_HANDLE_PADDING: f32 = 6.0;
const DRAG_GRIP_COLUMNS: usize = 2;
const DRAG_GRIP_SPACING: f32 = 4.0;
const DRAG_GRIP_DOT: f32 = 1.0;
const DRAG_GRIP_GAP: f32 = 4.0;
/// The on/off button's power symbol: its radius and line width, and the gap left open at the
/// top of the ring (radians either side of straight up).
const POWER_RADIUS: f32 = 4.2;
const POWER_LINE: f32 = 1.4;
const POWER_OPEN: f32 = 0.7;
/// The frame around the window while a file is dragged over it: inset and width.
const DROP_FRAME_INSET: f32 = 2.0;
const DROP_FRAME_WIDTH: f32 = 2.0;
/// "Drop to import": text size and the room around it.
const DROP_HINT_FONT_SIZE: f32 = 15.0;
const DROP_HINT_PADDING_X: f32 = 18.0;
const DROP_HINT_PADDING_Y: f32 = 10.0;
/// The row menu's least width (points).
const ROW_MENU_WIDTH: f32 = 150.0;
/// Space between a row name and its M button.
const NAME_PADDING: f32 = 6.0;
/// The ▶ button lit while its note sounds.
const PREVIEW_ON: Color32 = crate::theme::VELOCITY_BAR;
/// The ▶ over the column, among the headings M S V (points high: about their capitals).
const PREVIEW_HEADING: f32 = 8.0;
/// The ▶ mark's height, as a share of its button's.
const PREVIEW_MARK: f32 = 0.42;
/// A straight line in the velocity lane: its colour, width and the dots at its ends (points).
const VELOCITY_LINE: Color32 = crate::theme::KNOB_POINTER;
/// Synth mode's lit steps: the plain step colour, the same on every row (no drum families).
const SYNTH_STEP: Color32 = crate::theme::STEP_ON;
/// Synth mode's name column: a piano key and a short note name (plus [`NAME_PADDING`]).
const SYNTH_NAME_WIDTH: f32 = 84.0;
/// Inner padding of the mode and synth buttons, and the gap between the root, scale and octave
/// groups (points).
const MODE_PADDING: f32 = 6.0;
const SYNTH_GROUP_GAP: f32 = 10.0;
/// Synth mode's piano keys in the name column: width (points), height (part of a row), a black
/// key's width (part of a white one), the gap to the note name, and the colours.
const PIANO_KEY_WIDTH: f32 = 30.0;
const PIANO_KEY_HEIGHT: f32 = 0.9;
const PIANO_BLACK_KEY: f32 = 0.62;
const PIANO_KEY_GAP: f32 = 8.0;
const PIANO_WHITE: Color32 = Color32::from_rgb(0xc8, 0xc8, 0xc8);
const PIANO_BLACK: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
/// Note length bars in the gate lane: Bitwig's blue, as for G (and the V and G buttons).
const GATE_BAR: Color32 = BLUE;
/// A pan bar in the middle is this high (points), and a pan this close to the middle is the middle.
const PAN_BAR_MIN: f32 = 3.0;
const PAN_SNAP: i8 = 4;
const VELOCITY_LINE_WIDTH: f32 = 2.0;
const VELOCITY_LINE_DOT: f32 = 2.5;

/// GUI-only state, not saved with the plugin.
pub(crate) struct EditorUi {
    patterns: PatternBarUi,
    /// The row whose velocity or gate lane is open. One at a time; the lane takes room from the
    /// other rows.
    lane_row: Option<usize>,
    /// Which lane is open on `lane_row`.
    lane_kind: LaneKind,
    name_edit: Option<NameEdit>,
    /// The row menu's Copy steps, for Paste steps (in any row, any pattern).
    row_clipboard: Option<crate::pattern::RowSteps>,
    /// The colours panel (see [`crate::colours_panel`]) is open.
    colours_open: bool,
    /// Draw 1–4 in the GRID strip: a drawing drag lights every this many steps. Not saved.
    draw_every: usize,
    import: ImportUi,
    /// Saved patterns: Save and the name box in the MIDI panel.
    library: LibraryUi,
    /// Pad names from Bitwig.
    pads: PadsUi,
    /// A drag drawing or erasing steps, while the left button is down.
    paint: Option<Paint>,
    /// Modifier keys as they were when the left button last went down. Clicks read these, not
    /// the live state: on X11, baseview reports the left button itself as Alt in every release
    /// and drag event (it maps `KeyButMask::BUTTON1` to Alt), so the live state can't be trusted
    /// for Alt, and a press is the moment a click's modifiers mean something anyway. Nothing in
    /// Drumany uses Alt, and this is the same on every platform: only X11 needs it.
    press_modifiers: egui::Modifiers,
    /// Undo / Redo.
    history: History,
    /// The row whose ▶ was clicked last, and when (egui time): lit while its note sounds.
    preview_flash: Option<(usize, f64)>,
    /// A straight line being drawn in the velocity lane (Ctrl/⌘ + drag).
    velocity_line: Option<VelocityLine>,
    /// A plain drag drawing freely in the velocity lane: where the pointer was last frame.
    velocity_free: Option<Pos2>,
    /// The velocity lane's height in row heights, as last set by dragging its bottom edge (the
    /// lane is lower if the window has no room for it).
    velocity_lane_rows: f32,
    /// The row control columns shown (see [`crate::columns`]), from `config.json`.
    columns: Columns,
}

/// A straight line in the open velocity lane, from where the Ctrl/⌘ + drag started to the
/// pointer. On release every step along it gets the velocity on the line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct VelocityLine {
    start: Pos2,
    end: Pos2,
}

/// What the row menu (right-click on a row name) asks for, on the shown pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowAction {
    Copy,
    Paste,
    /// Trade steps with this row.
    MoveTo(usize),
    /// Only every this many steps on.
    Fill(usize),
    Clear,
}

/// The row menu's Fill entries: every 2nd, 3rd, 4th and 8th step.
const FILL_EVERY: [usize; 4] = [2, 3, 4, 8];

/// A row name being edited.
struct NameEdit {
    row: usize,
    text: String,
    focus_requested: bool,
}

pub fn create(
    params: Arc<DrumanyParams>,
    playhead: Arc<AtomicI64>,
    egui_state: Arc<EguiState>,
) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        egui_state.clone(),
        EditorUi {
            patterns: PatternBarUi::new(&params.pattern),
            lane_row: None,
            lane_kind: LaneKind::Velocity,
            name_edit: None,
            row_clipboard: None,
            colours_open: false,
            draw_every: 1,
            import: ImportUi::default(),
            library: LibraryUi::default(),
            pads: PadsUi::default(),
            paint: None,
            press_modifiers: egui::Modifiers::NONE,
            history: History::default(),
            preview_flash: None,
            velocity_line: None,
            velocity_free: None,
            velocity_lane_rows: crate::config::velocity_lane_rows().unwrap_or(VELOCITY_LANE_ROWS),
            columns: Columns::load(),
        },
        |ctx, _| {
            // The language every Drumany uses, from the config file.
            i18n::load();
            crate::help::load();
            crate::family_colours::load();
            crate::drag_out::clean_up();
            ctx.set_visuals(visuals());
            ctx.set_fonts(fonts());
        },
        move |ctx, setter, editor_ui| {
            let counter = playhead.load(Ordering::Relaxed);
            let playhead = (counter != crate::PLAYHEAD_STOPPED).then_some(counter);
            redraw_on_change(ctx, &params.pattern, playhead.is_some());

            window().show(ctx, &egui_state, |ui| {
                draw_editor(ui, &params, setter, playhead, editor_ui);
            });
            if let Some(corner) = ctx.read_response(ResizableWindow::corner_id(WINDOW_ID)) {
                crate::help::tip(corner, t().resize_tip);
            }

            // Keep the playhead moving while the transport runs.
            if playhead.is_some() {
                ctx.request_repaint();
            }
        },
    )
}

const WINDOW_ID: &str = "drumany-window";

/// The window, resized by dragging its corner; a double-click there gives the start size.
fn window() -> ResizableWindow {
    ResizableWindow::new(WINDOW_ID)
        .min_size(Vec2::new(MIN_WIDTH, MIN_HEIGHT))
        .default_size(Vec2::new(WIDTH as f32, HEIGHT as f32))
}

/// The window is only redrawn when asked to (or on input): ask when what the audio thread tells
/// has changed, such as the tempo while Bitwig is stopped.
fn redraw_on_change(ctx: &egui::Context, pattern: &Pattern, playing: bool) {
    let now = (
        pattern.tempo().map(f32::to_bits),
        pattern.running().to_u8(),
        playing,
    );
    let id = Id::new("told-by-audio-thread");
    if ctx.data(|data| data.get_temp(id)) != Some(now) {
        ctx.data_mut(|data| data.insert_temp(id, now));
        ctx.request_repaint();
    }
}

/// The host's tempo as shown: "120.00 BPM", or "– BPM" before the host has told one.
fn tempo_text(tempo: Option<f32>) -> String {
    tempo.map_or_else(|| "– BPM".to_owned(), |tempo| format!("{tempo:.2} BPM"))
}

/// The whole editor in the window's `ui`: panels, grid (or import browser) and knobs.
pub(crate) fn draw_editor(
    ui: &mut egui::Ui,
    params: &Arc<DrumanyParams>,
    setter: &ParamSetter,
    playhead: Option<i64>,
    editor_ui: &mut EditorUi,
) {
    ui.input(|i| {
        for event in &i.events {
            if let egui::Event::PointerButton {
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers,
                ..
            } = event
            {
                editor_ui.press_modifiers = *modifiers;
            }
        }
    });
    if playhead.is_none() {
        // No bar comes: a saved pattern waiting for one is loaded now.
        if let Some(p) = params.pattern.waiting_load() {
            params.pattern.land_load(p);
        }
    }
    editor_ui.history.begin(&params.pattern);
    shortcuts(ui, &params.pattern, &mut editor_ui.history);
    // Files dropped on the window: a .mid opens in the import panel.
    let dropped: Vec<std::path::PathBuf> = ui.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .filter_map(|f| f.path.clone())
            .collect()
    });
    if !dropped.is_empty() {
        editor_ui.import.open_dropped(&dropped);
    }
    let window = ui.max_rect();
    let s = (window.width() / WIDTH as f32).min(window.height() / HEIGHT as f32);
    ui.painter().rect_filled(window, 0.0, BACKGROUND);
    let area = window.shrink(MARGIN * s);
    // Panels from the top: PATTERN, MIDI, the grid (takes what's left), GROOVE.
    let panel_height = |content: f32| (PANEL_HEADER + content + PANEL_PADDING) * s;
    let pattern_panel =
        area.with_max_y(area.top() + panel_height(TOOLBAR_HEIGHT + pattern_bar::NOTE_LABEL_HEIGHT));
    let midi_panel = Rect::from_min_size(
        Pos2::new(area.left(), pattern_panel.bottom() + PANEL_GAP * s),
        Vec2::new(area.width(), panel_height(TOOLBAR_HEIGHT)),
    );
    let groove_panel = area.with_min_y(area.bottom() - panel_height(CONTROLS_HEIGHT));
    let grid_panel = Rect::from_min_max(
        Pos2::new(area.left(), midi_panel.bottom() + PANEL_GAP * s),
        Pos2::new(area.right(), groove_panel.top() - PANEL_GAP * s),
    );

    editor_ui.patterns.follow(&params.pattern);
    let patterns = panel(ui, pattern_panel, s, t().pattern_panel);
    language_buttons(ui, pattern_panel, s);
    mode_buttons(
        ui,
        pattern_panel,
        s,
        &params.pattern,
        &mut editor_ui.colours_open,
    );
    // (The A–H control notes go under the buttons, in the room below them.)
    let mut drag = pattern_bar::draw(
        ui,
        patterns.with_max_y(patterns.top() + TOOLBAR_HEIGHT * s),
        s,
        &params.pattern,
        playhead.is_some(),
        &mut editor_ui.patterns,
        &mut editor_ui.history,
    )
    .map(Which::Pattern);
    let handle_left = power_button(ui, pattern_panel, s, params, setter);
    let mut reset_left = handle_left;
    if crate::drag_out::supported() {
        let (dragged, right) = drag_all_handle(
            ui,
            pattern_panel,
            handle_left,
            s,
            &mut editor_ui.patterns.drag_started,
        );
        if dragged {
            drag = Some(Which::All);
        }
        reset_left = right + BUTTON_GAP * s;
    }
    let play_left = reset_button(ui, pattern_panel, reset_left, s, &params.pattern);
    play_mode_buttons(
        ui,
        pattern_panel,
        play_left + HELP_BUTTON_GAP * s,
        s,
        params,
        setter,
    );
    // A pattern dragged out: its MIDI file, onto Bitwig. While Drumany plays, the clip doubles
    // its notes: say how to hear only the clip.
    if let Some(which) = drag {
        match crate::drag_out::start(ui.ctx(), params, which) {
            Err(error) => editor_ui.import.set_status(error),
            Ok(()) => {
                let pan = crate::midi_export::has_pan(params, which);
                let text = match (params.bypass.value(), pan) {
                    (false, false) => t().drag_out_still_plays,
                    (false, true) => t().drag_out_no_pan_still_plays,
                    (true, true) => t().drag_out_no_pan,
                    (true, false) => "",
                };
                if !text.is_empty() {
                    editor_ui.import.set_status(text.to_owned());
                }
            }
        }
    }

    // MIDI import on the left, MIDI control on the right.
    let midi = panel(ui, midi_panel, s, t().midi_panel);
    let midi_left = pattern_bar::draw_midi_settings(ui, midi, s, &params.pattern);
    let buttons = import_panel::draw_toolbar(
        ui,
        midi.with_max_x(midi_left - MIDI_SETTINGS_GAP * s),
        s,
        editor_ui.patterns.shown,
        &mut editor_ui.import,
    );
    // Between them the saved patterns.
    let room = Rect::from_min_max(
        Pos2::new(buttons + MIDI_SETTINGS_GAP * s, midi.top()),
        Pos2::new(midi_left - MIDI_SETTINGS_GAP * s, midi.bottom()),
    );
    let shown = editor_ui.patterns.shown;
    let told = crate::pattern_library::draw(
        ui,
        room,
        s,
        &params.pattern,
        shown,
        playhead.is_some(),
        &mut editor_ui.library,
        &mut editor_ui.history,
    );
    if let Some(told) = told {
        editor_ui.import.set_status(told);
    }
    // What the last import, export or save did, in the title strip, left of the title.
    let status = Rect::from_min_max(
        Pos2::new(midi.left(), midi_panel.top()),
        Pos2::new(midi_panel.center().x - MIDI_TITLE_ROOM * s, midi.top()),
    );
    import_panel::draw_status(ui, status, s, &editor_ui.import);

    // An answer from Bitwig, whatever is shown; after an import, the match to the kit.
    if editor_ui.import.take_imported() && editor_ui.import.match_kit && !params.pattern.is_synth()
    {
        editor_ui.pads.match_after_import();
    }
    pad_names::poll(ui.ctx(), &params.pattern, &mut editor_ui.pads);

    if editor_ui.import.is_open() {
        let grid_area = panel(ui, grid_panel, s, t().import_panel);
        import_panel::draw_panel(
            ui,
            grid_area,
            s,
            params,
            editor_ui.patterns.shown,
            &mut editor_ui.import,
        );
    } else if let Some(dialog) = editor_ui.import.export.as_mut() {
        let grid_area = panel(ui, grid_panel, s, t().export_panel);
        let outcome =
            export_panel::draw(ui, grid_area, s, params, editor_ui.patterns.shown, dialog);
        editor_ui.import.export_done(outcome);
    } else {
        let grid_area = panel(ui, grid_panel, s, t().grid_panel);
        // Pad names from Bitwig, in the title strip.
        let strip = Rect::from_min_max(
            Pos2::new(grid_area.left(), grid_panel.top()),
            Pos2::new(grid_area.right(), grid_area.top()),
        );
        // Synth mode: the scale instead of the pad names, and no family colours.
        let synth = params.pattern.is_synth();
        let colours = if synth {
            Rect::from_min_size(strip.right_center(), Vec2::ZERO)
        } else {
            family_colours_button(ui, strip, s, &mut editor_ui.colours_open)
        };
        let draw_left = draw_every_buttons(
            ui,
            strip,
            s,
            colours.left() - DRAW_EVERY_GAP * s,
            &mut editor_ui.draw_every,
        );
        let columns_left = columns_button(
            ui,
            strip,
            s,
            draw_left - DRAW_EVERY_GAP * s,
            editor_ui,
            synth,
        );
        if synth {
            synth_controls(ui, strip, s, &params.pattern);
        } else {
            pad_names::draw(
                ui,
                strip,
                s,
                columns_left - DRAW_EVERY_GAP * s,
                &mut editor_ui.pads,
            );
        }
        draw_grid(ui, grid_area, s, params, playhead, editor_ui);
        if !synth {
            crate::colours_panel::show(ui, s, colours, &mut editor_ui.colours_open);
        }
    }
    let controls = panel(ui, groove_panel, s, t().groove_panel);
    draw_controls(ui, controls, s, params, setter);
    drop_hint(ui, window, s);

    // What changed this frame (or, when the button goes up, this drag) is a step in the history.
    let input = ui.input(|i| history::FrameInput {
        pointer_down: i.pointer.primary_down(),
        wheel: i
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::MouseWheel { .. })),
        time: i.time,
    });
    editor_ui.history.end(&params.pattern, input);
}

/// Ctrl+Z: Undo; Ctrl+Shift+Z or Ctrl+Y: Redo (Cmd on macOS), when the window gets the keys and
/// no text field has them.
fn shortcuts(ui: &egui::Ui, pattern: &crate::pattern::Pattern, history: &mut History) {
    if ui.ctx().wants_keyboard_input() {
        return;
    }
    use egui::{Key, Modifiers};
    let (redo, undo) = ui.input_mut(|i| {
        let redo = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            || i.consume_key(Modifiers::COMMAND, Key::Y);
        let undo = !redo && i.consume_key(Modifiers::COMMAND, Key::Z);
        (redo, undo)
    });
    if undo {
        history.undo(pattern);
    } else if redo {
        history.redo(pattern);
    }
    if undo || redo {
        history.rebase(pattern);
    }
}

/// "EN" and "SV" in the top right corner (the right end of `panel`'s title strip): the language,
/// for every Drumany. The one in use is lit. Left of them, "?": help tips on (lit) or off.
fn language_buttons(ui: &egui::Ui, panel: Rect, s: f32) {
    let (width, height) = (LANGUAGE_BUTTON_WIDTH * s, LANGUAGE_BUTTON_HEIGHT * s);
    let mut x = panel.right() - PANEL_PADDING * s - 2.0 * width - BUTTON_GAP * s;
    let y = panel.top() + (PANEL_HEADER * s - height) / 2.0;
    let help = Rect::from_min_size(
        Pos2::new(x - HELP_BUTTON_GAP * s - height, y),
        Vec2::splat(height),
    );
    let on = crate::help::on();
    if crate::widgets::text_button(ui, s, "help-tips", help, "?", on, true) {
        crate::help::set(!on);
    }
    // Always shown: it is how to get the help tips back.
    ui.interact(help, Id::new("help-tips-tip"), Sense::hover())
        .on_hover_text(t().help_tooltip);
    for lang in Lang::ALL {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, height));
        if crate::widgets::text_button(
            ui,
            s,
            ("language", lang.code()),
            rect,
            lang.code(),
            i18n::lang() == lang,
            true,
        ) {
            i18n::set_lang(lang);
        }
        crate::help::tip_at(ui, rect, ("language", lang.code()), t().language_tooltip);
        x += width + BUTTON_GAP * s;
    }
}

/// Drumany's on/off button, at the far left of the PATTERN title strip: a power symbol, lit in
/// the accent colour while Drumany plays, dimmed while it is off. It is the Bypass parameter, so
/// Bitwig's own on/off button for the device shows and sets the same (and it can be automated).
/// Returns where the next thing in the strip may start.
fn power_button(
    ui: &egui::Ui,
    panel: Rect,
    s: f32,
    params: &DrumanyParams,
    setter: &ParamSetter,
) -> f32 {
    let size = LANGUAGE_BUTTON_HEIGHT * s;
    let rect = Rect::from_min_size(
        Pos2::new(
            panel.left() + PANEL_PADDING * s,
            panel.top() + (PANEL_HEADER * s - size) / 2.0,
        ),
        Vec2::splat(size),
    );
    let response = ui.interact(rect, Id::new("power"), Sense::click());
    let on = !params.bypass.value();
    if response.clicked() {
        setter.begin_set_parameter(&params.bypass);
        setter.set_parameter(&params.bypass, on);
        setter.end_set_parameter(&params.bypass);
    }
    crate::help::tip(response.clone(), t().power_tip);
    let (fill, symbol) = match (on, response.hovered()) {
        (true, _) => (crate::theme::ORANGE, crate::theme::BACKGROUND),
        (false, true) => (BUTTON_HOVER, TEXT),
        (false, false) => (crate::theme::BUTTON_OFF, crate::widgets::DIM_TEXT),
    };
    let painter = ui.painter();
    painter.rect_filled(rect, corner_radius(s), fill);
    paint_power_symbol(painter, rect.center(), s, symbol);
    // (Drawn, not a letter of the font: logged by name for the layout test.)
    crate::widgets::log_text("Power", rect, rect, true);
    rect.right() + BUTTON_GAP * s
}

/// ⏻: a ring open at the top, and a line down into the opening.
fn paint_power_symbol(painter: &egui::Painter, center: Pos2, s: f32, color: Color32) {
    let radius = POWER_RADIUS * s;
    let stroke = Stroke::new(POWER_LINE * s, color);
    // Angles from straight up, clockwise.
    let at = |angle: f32| center + radius * Vec2::new(angle.sin(), -angle.cos());
    const SEGMENTS: usize = 24;
    let sweep = std::f32::consts::TAU - 2.0 * POWER_OPEN;
    let ring = (0..=SEGMENTS)
        .map(|i| at(POWER_OPEN + sweep * i as f32 / SEGMENTS as f32))
        .collect();
    painter.add(egui::Shape::line(ring, stroke));
    painter.line_segment(
        [
            center + Vec2::new(0.0, -radius - 0.6 * s),
            center + Vec2::new(0.0, -0.1 * radius),
        ],
        stroke,
    );
}

/// "Reset" in the PATTERN title strip: the playing pattern starts over from step 1 at the next
/// step. Returns its right edge.
fn reset_button(ui: &egui::Ui, panel: Rect, left: f32, s: f32, pattern: &Pattern) -> f32 {
    let height = LANGUAGE_BUTTON_HEIGHT * s;
    let width = crate::widgets::text_width(ui, s, t().reset) + 2.0 * DRAG_HANDLE_PADDING * s;
    let rect = Rect::from_min_size(
        Pos2::new(left, panel.top() + (PANEL_HEADER * s - height) / 2.0),
        Vec2::new(width, height),
    );
    if crate::widgets::text_button(ui, s, "reset", rect, t().reset, false, true) {
        pattern.request_reset();
    }
    crate::help::tip_at(ui, rect, "reset", t().reset_tip);
    rect.right()
}

/// "Transport", "Free" and "Note" from `left` in the PATTERN title strip, the one in use lit, then
/// the host's tempo, and in Free the Run button: "Run", or "Stop" (lit) while Drumany runs on its
/// own clock. Dimmed while Bitwig plays, as Drumany then follows it. In Note the Hold
/// button comes right after the modes, and in synth mode Sync.
fn play_mode_buttons(
    ui: &egui::Ui,
    panel: Rect,
    left: f32,
    s: f32,
    params: &DrumanyParams,
    setter: &ParamSetter,
) {
    let pattern = &params.pattern;
    let height = LANGUAGE_BUTTON_HEIGHT * s;
    let y = panel.top() + (PANEL_HEADER * s - height) / 2.0;
    let width = |label: &str| crate::widgets::text_width(ui, s, label) + 2.0 * MODE_PADDING * s;
    let set_run = |on: bool| {
        setter.begin_set_parameter(&params.run);
        setter.set_parameter(&params.run, on);
        setter.end_set_parameter(&params.run);
    };
    let mode = pattern.play_mode();
    let mut x = left;
    for m in PlayMode::ALL {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width(m.label()), height));
        let id = ("play-mode", m.key());
        if crate::widgets::text_button(ui, s, id, rect, m.label(), mode == m, true) && mode != m {
            pattern.set_play_mode(m);
            if m != PlayMode::Free && params.run.value() {
                set_run(false);
            }
        }
        let tip = match m {
            PlayMode::Transport => t().play_transport_tip,
            PlayMode::Free => t().play_free_tip,
            PlayMode::Note => t().play_note_tip,
        };
        crate::help::tip_at(ui, rect, id, tip);
        x = rect.right() + BUTTON_GAP * s;
    }

    if mode == PlayMode::Note {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width("Hold"), height));
        let on = params.hold.value();
        if crate::widgets::text_button(ui, s, "hold", rect, "Hold", on, true) {
            setter.begin_set_parameter(&params.hold);
            setter.set_parameter(&params.hold, !on);
            setter.end_set_parameter(&params.hold);
        }
        crate::help::tip_at(ui, rect, "hold", t().hold_tip);
        x = rect.right() + BUTTON_GAP * s;
        if pattern.is_synth() {
            let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width("Sync"), height));
            let on = pattern.note_sync();
            if crate::widgets::text_button(ui, s, "note-sync", rect, "Sync", on, true) {
                pattern.set_note_sync(!on);
            }
            crate::help::tip_at(ui, rect, "note-sync", t().note_sync_tip);
            x = rect.right() + BUTTON_GAP * s;
        }
    }

    // The host's tempo, only to look at: no box around it. Room for the widest, so Run stays put.
    let text = tempo_text(pattern.tempo());
    let widest = crate::widgets::text_width(ui, s, &tempo_text(Some(888.88)));
    let room = Rect::from_min_size(
        Pos2::new(x + MODE_PADDING * s, y),
        Vec2::new(widest + 1.0, height),
    );
    let drawn = ui.painter().text(
        room.left_center(),
        Align2::LEFT_CENTER,
        &text,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        TEXT,
    );
    crate::widgets::log_text(&text, room, drawn, false);
    crate::help::tip_at(ui, room, "tempo", t().tempo_tip);
    x = room.right() + MODE_PADDING * s;

    if mode != PlayMode::Free {
        return;
    }
    let running = pattern.running();
    let own = running == Running::Own;
    let label = if own { "Stop" } else { "Run" };
    let size = Vec2::new(width("Run").max(width("Stop")), height);
    let rect = Rect::from_min_size(Pos2::new(x, y), size);
    let enabled = running != Running::Host;
    if crate::widgets::text_button(ui, s, "run", rect, label, own, enabled) {
        if !own {
            pattern.request_run();
        }
        set_run(!own);
    }
    let tip = if enabled {
        t().run_tip
    } else {
        t().run_host_tip
    };
    crate::help::tip_at(ui, rect, "run", tip);
}

/// The handle at the left of the PATTERN title strip: a grip and "A–H", dragged onto Bitwig for
/// every pattern as one MIDI clip (Linux, Windows). Returns whether a press on it has just become a
/// drag, and its right edge.
fn drag_all_handle(
    ui: &egui::Ui,
    panel: Rect,
    left: f32,
    s: f32,
    started: &mut bool,
) -> (bool, f32) {
    let height = LANGUAGE_BUTTON_HEIGHT * s;
    let text = t().drag_all;
    let grip = DRAG_GRIP_COLUMNS as f32 * DRAG_GRIP_SPACING * s;
    let text_width = crate::widgets::text_width(ui, s, text);
    let width =
        DRAG_HANDLE_PADDING * s + grip + DRAG_GRIP_GAP * s + text_width + DRAG_HANDLE_PADDING * s;
    let rect = Rect::from_min_size(
        Pos2::new(left, panel.top() + (PANEL_HEADER * s - height) / 2.0),
        Vec2::new(width, height),
    );
    let response = ui.interact(rect, Id::new("drag-all"), Sense::click_and_drag());
    let response = crate::help::tip(response, t().drag_all_tip);
    if response.hovered() || response.is_pointer_button_down_on() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    let painter = ui.painter();
    let fill = if response.hovered() {
        BUTTON_HOVER
    } else {
        crate::theme::BUTTON_OFF
    };
    painter.rect_filled(rect, corner_radius(s), fill);
    // Two columns of three dots.
    let grip_left = rect.left() + DRAG_HANDLE_PADDING * s;
    for column in 0..DRAG_GRIP_COLUMNS {
        for row in -1..=1 {
            painter.circle_filled(
                Pos2::new(
                    grip_left + (column as f32 + 0.5) * DRAG_GRIP_SPACING * s,
                    rect.center().y + row as f32 * DRAG_GRIP_SPACING * s,
                ),
                DRAG_GRIP_DOT * s,
                crate::widgets::DIM_TEXT,
            );
        }
    }
    let text_left = grip_left + grip + DRAG_GRIP_GAP * s;
    let drawn = painter.text(
        Pos2::new(text_left, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        TEXT,
    );
    crate::widgets::log_text(
        text,
        rect.with_min_x(text_left)
            .with_max_x(text_left + text_width + 1.0),
        drawn,
        true,
    );
    (
        crate::drag_out::starts(ui, &response, started),
        rect.right(),
    )
}

/// "Draw 1 2 3 4" in the GRID title strip, ending at `right`: the drawing stride for drags,
/// the one in use lit. Returns its left edge.
fn draw_every_buttons(ui: &egui::Ui, strip: Rect, s: f32, right: f32, every: &mut usize) -> f32 {
    let height = LANGUAGE_BUTTON_HEIGHT * s;
    let y = strip.center().y - height / 2.0;
    let mut x = right - DRAW_EVERY.len() as f32 * (height + BUTTON_GAP * s) + BUTTON_GAP * s;
    let buttons_left = x;
    for n in DRAW_EVERY {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(height));
        if crate::widgets::text_button(
            ui,
            s,
            ("draw-every", n),
            rect,
            &n.to_string(),
            *every == n,
            true,
        ) {
            *every = n;
        }
        x += height + BUTTON_GAP * s;
    }
    let label = t().draw_every;
    let label_width = crate::widgets::text_width(ui, s, label);
    let label_left = buttons_left - DRAW_LABEL_GAP * s - label_width;
    let room = Rect::from_min_max(
        Pos2::new(label_left, y),
        Pos2::new(buttons_left - DRAW_LABEL_GAP * s, y + height),
    );
    let drawn = ui.painter().text(
        Pos2::new(room.left(), strip.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        TEXT,
    );
    crate::widgets::log_text(label, room, drawn, false);
    let all = Rect::from_min_max(room.min, Pos2::new(right, y + height));
    crate::help::tip_at(ui, all, "draw-every", t().draw_every_tip);
    label_left
}

/// "Colours" at the right end of the GRID title strip: opens and closes the colours panel (lit
/// while open). Returns where it is.
/// "Drums" and "Synth" in the PATTERN title strip, left of the help button: the mode, lit. A
/// switch is one Undo step; it changes the rows' notes, never the patterns (see
/// [`Pattern::set_synth`]).
fn mode_buttons(ui: &egui::Ui, panel: Rect, s: f32, pattern: &Pattern, colours_open: &mut bool) {
    let height = LANGUAGE_BUTTON_HEIGHT * s;
    let help_left = panel.right()
        - PANEL_PADDING * s
        - 2.0 * LANGUAGE_BUTTON_WIDTH * s
        - BUTTON_GAP * s
        - HELP_BUTTON_GAP * s
        - height;
    let y = panel.top() + (PANEL_HEADER * s - height) / 2.0;
    let labels = [(false, t().mode_drums), (true, t().mode_synth)];
    let width = |label: &str| crate::widgets::text_width(ui, s, label) + 2.0 * MODE_PADDING * s;
    let mut x = help_left
        - HELP_BUTTON_GAP * s
        - labels.iter().map(|(_, label)| width(label)).sum::<f32>()
        - BUTTON_GAP * s;
    for (synth, label) in labels {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width(label), height));
        let id = ("mode", synth);
        if crate::widgets::text_button(ui, s, id, rect, label, pattern.is_synth() == synth, true)
            && pattern.is_synth() != synth
        {
            pattern.set_synth(synth);
            *colours_open = false;
            crate::history::label(t().undo_mode.to_owned());
        }
        crate::help::tip_at(ui, rect, id, t().mode_tip);
        x = rect.right() + BUTTON_GAP * s;
    }
}

/// Synth mode's scale, at the left of the GRID title strip: the root note (− C2 +), the scale
/// (− Major +) and Oct − / Oct +. Each change fills the rows again (the octave buttons move
/// them), one Undo step.
fn synth_controls(ui: &egui::Ui, strip: Rect, s: f32, pattern: &Pattern) {
    let height = LANGUAGE_BUTTON_HEIGHT * s;
    let y = strip.center().y - height / 2.0;
    let mut x = strip.left();
    let mut next = |width: f32, gap: f32| {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, height));
        x = rect.right() + gap;
        rect
    };
    let small = height;
    let padded = |text: &str| crate::widgets::text_width(ui, s, text) + 2.0 * MODE_PADDING * s;
    let (root, scale) = (pattern.synth_root(), pattern.synth_scale());

    // A value between − and +.
    let value = |rect: Rect, text: &str| {
        ui.painter().rect_filled(rect, corner_radius(s), STEP_OFF);
        let drawn = ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(BUTTON_FONT_SIZE * s),
            TEXT,
        );
        crate::widgets::log_text(text, rect, drawn, true);
    };
    let root_width = ["C#-2", "G#8"].map(padded).into_iter().fold(0.0, f32::max);
    let scale_width = t().scales.map(padded).into_iter().fold(0.0, f32::max);
    let gap = BUTTON_GAP * s;
    let group = SYNTH_GROUP_GAP * s;
    let (root_down, root_box, root_up) =
        (next(small, gap), next(root_width, gap), next(small, group));
    let (scale_down, scale_box, scale_up) =
        (next(small, gap), next(scale_width, gap), next(small, group));
    let octave_down = next(padded(t().octave_down), gap);
    let octave_up = next(padded(t().octave_up), gap);

    let button = |id: &str, rect: Rect, text: &str| {
        crate::widgets::text_button(ui, s, id, rect, text, false, true)
    };
    if button("synth-root-down", root_down, "−") && root > 0 {
        pattern.set_scale(root - 1, scale);
        crate::history::label(t().undo_scale.to_owned());
    }
    value(root_box, &note_name(root));
    if button("synth-root-up", root_up, "+") && root < crate::synth::max_root(scale) {
        pattern.set_scale(root + 1, scale);
        crate::history::label(t().undo_scale.to_owned());
    }
    let index = scale.index();
    let count = crate::synth::Scale::ALL.len();
    if button("synth-scale-down", scale_down, "−") {
        pattern.set_scale(
            root,
            crate::synth::Scale::from_index((index + count - 1) % count),
        );
        crate::history::label(t().undo_scale.to_owned());
    }
    value(scale_box, t().scales[index]);
    if button("synth-scale-up", scale_up, "+") {
        pattern.set_scale(root, crate::synth::Scale::from_index((index + 1) % count));
        crate::history::label(t().undo_scale.to_owned());
    }
    for (id, rect, text, up) in [
        ("synth-octave-down", octave_down, t().octave_down, false),
        ("synth-octave-up", octave_up, t().octave_up, true),
    ] {
        if button(id, rect, text) && pattern.shift_octave(up) {
            crate::history::label(t().undo_octave.to_owned());
        }
        crate::help::tip_at(ui, rect, id, t().octave_tip);
    }
    for rect in [root_down, root_box, root_up] {
        crate::help::tip_at(ui, rect, ("synth-root", rect.left() as i32), t().root_tip);
    }
    for rect in [scale_down, scale_box, scale_up] {
        crate::help::tip_at(ui, rect, ("synth-scale", rect.left() as i32), t().scale_tip);
    }
}

fn family_colours_button(ui: &egui::Ui, strip: Rect, s: f32, open: &mut bool) -> Rect {
    let height = LANGUAGE_BUTTON_HEIGHT * s;
    let text = t().family_colours;
    let width = crate::widgets::text_width(ui, s, text) + 2.0 * FAMILY_COLOURS_PADDING * s;
    let rect = Rect::from_min_size(
        Pos2::new(strip.right() - width, strip.center().y - height / 2.0),
        Vec2::new(width, height),
    );
    if crate::widgets::text_button(ui, s, "family-colours", rect, text, *open, true) {
        *open = !*open;
    }
    crate::help::tip_at(ui, rect, "family-colours", t().family_colours_tip);
    rect
}

/// While files are dragged over the window: a frame around it and "Drop to import" in the middle
/// (in the warning colour, "Only .mid files…", when the first file isn't one).
fn drop_hint(ui: &egui::Ui, window: Rect, s: f32) {
    let first = ui.input(|i| i.raw.hovered_files.first().map(|f| f.path.clone()));
    let Some(first) = first else {
        return;
    };
    let midi = first.as_deref().is_none_or(import_panel::is_midi_file);
    let (text, color) = if midi {
        (t().drop_hint, BLUE)
    } else {
        (t().drop_not_midi_hint, crate::theme::WARNING_TEXT)
    };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        Id::new("drop-hint"),
    ));
    let radius = CornerRadius::same((PANEL_RADIUS as f32 * s).round() as u8);
    painter.rect_stroke(
        window.shrink(DROP_FRAME_INSET * s),
        radius,
        Stroke::new(DROP_FRAME_WIDTH * s, color),
        egui::StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(DROP_HINT_FONT_SIZE * s),
        color,
    );
    let label = Rect::from_center_size(
        window.center(),
        galley.size() + Vec2::new(2.0 * DROP_HINT_PADDING_X, 2.0 * DROP_HINT_PADDING_Y) * s,
    );
    painter.rect(
        label,
        radius,
        PANEL,
        Stroke::new(1.0_f32, color),
        egui::StrokeKind::Inside,
    );
    painter.galley(label.center() - galley.size() / 2.0, galley, color);
}

/// A rounded panel with a thin frame and its title centred at the top, in the Masterbus UI style.
/// Returns the room for its content.
fn panel(ui: &egui::Ui, rect: Rect, s: f32, title: &str) -> Rect {
    let radius = CornerRadius::same((PANEL_RADIUS as f32 * s).round() as u8);
    let painter = ui.painter();
    painter.rect(
        rect,
        radius,
        PANEL,
        Stroke::new(1.0_f32, BORDER),
        egui::StrokeKind::Inside,
    );
    let drawn = painter.text(
        Pos2::new(rect.center().x, rect.top() + PANEL_HEADER * s / 2.0),
        Align2::CENTER_CENTER,
        title,
        FontId::new(
            PANEL_TITLE_FONT_SIZE * s,
            egui::FontFamily::Name(BOLD.into()),
        ),
        TEXT,
    );
    crate::widgets::log_text(
        title,
        rect.with_max_y(rect.top() + PANEL_HEADER * s),
        drawn,
        false,
    );
    Rect::from_min_max(
        Pos2::new(
            rect.left() + PANEL_PADDING * s,
            rect.top() + PANEL_HEADER * s,
        ),
        Pos2::new(
            rect.right() - PANEL_PADDING * s,
            rect.bottom() - PANEL_PADDING * s,
        ),
    )
}

/// Open Sans for everything (egui's own fonts are not built in): Regular for the proportional
/// and monospace families, Bold as the [`BOLD`] family for the panel titles.
fn fonts() -> egui::FontDefinitions {
    const REGULAR: &str = "Open Sans";
    let mut fonts = egui::FontDefinitions::empty();
    for (name, bytes) in [
        (
            REGULAR,
            &include_bytes!("../assets/fonts/OpenSans-Regular.ttf")[..],
        ),
        (
            BOLD,
            &include_bytes!("../assets/fonts/OpenSans-Bold.ttf")[..],
        ),
    ] {
        fonts.font_data.insert(
            name.to_owned(),
            Arc::new(egui::FontData::from_static(bytes)),
        );
    }
    for (family, font) in [
        (egui::FontFamily::Proportional, REGULAR),
        (egui::FontFamily::Monospace, REGULAR),
        (egui::FontFamily::Name(BOLD.into()), BOLD),
    ] {
        fonts.families.insert(family, vec![font.to_owned()]);
    }
    fonts
}

/// Flat dark look for the egui widgets (the name text field): no shadows, no strokes, 3 px corners.
fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    let radius = CornerRadius::same(CORNER_RADIUS);
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = BACKGROUND;
    visuals.extreme_bg_color = BACKGROUND;
    visuals.text_cursor.stroke = Stroke::new(1.5_f32, BLUE);
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = STEP_ON;
    visuals.selection.stroke = Stroke::NONE;
    for (widget, fill) in [
        (&mut visuals.widgets.noninteractive, BACKGROUND),
        (&mut visuals.widgets.inactive, STEP_OFF),
        (&mut visuals.widgets.hovered, BUTTON_HOVER),
        (&mut visuals.widgets.active, BUTTON_HOVER),
        (&mut visuals.widgets.open, BUTTON_HOVER),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::NONE;
        widget.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widget.corner_radius = radius;
        widget.expansion = 0.0;
    }
    visuals
}

fn draw_grid(
    ui: &mut egui::Ui,
    area: Rect,
    s: f32,
    params: &DrumanyParams,
    playhead: Option<i64>,
    editor_ui: &mut EditorUi,
) {
    let pattern = &params.pattern;
    let shown = editor_ui.patterns.shown;
    let slot = pattern.slot(shown);
    // Steps past the played length (own length, capped by Length) are drawn faded: the
    // pattern's length on the accent lane, each row's own length on its row.
    let cap = params.length.value().max(1) as usize;
    let length = slot.played_length(cap);
    // The playhead belongs to the playing pattern (none while MIDI control keeps it quiet).
    // Each row shows its own step: steps since the pattern started, mod the row's length.
    let playhead = playhead.filter(|_| shown == pattern.playing() && !pattern.is_silent());
    let current = |length: usize| playhead.map(|c| c.rem_euclid(length as i64) as usize);
    let radius = corner_radius(s);
    let (cell_gap, group_gap, bar_gap) = (CELL_GAP * s, GROUP_GAP * s, BAR_GAP * s);
    let synth = pattern.is_synth();
    // Synth mode's name column is a piano key and a short note name: narrower.
    let name_width = if synth { SYNTH_NAME_WIDTH } else { NAME_WIDTH } * s;
    let (button_size_max, button_gap) = (BUTTON_SIZE * s, BUTTON_GAP * s);

    // The row controls the user shows (synth mode has no Acc column), left to right: each one's
    // left edge. The cells fill the space left over.
    let mut column_x: [Option<f32>; 10] = [None; 10];
    let mut x = area.left() + name_width;
    for column in Column::ALL {
        if editor_ui.columns.is_drawn(column, synth) {
            column_x[column.index()] = Some(x);
            x += column_width(column, s) + button_gap;
        }
    }
    let controls = Rect::from_min_max(
        Pos2::new(area.left() + name_width, area.top()),
        Pos2::new(x - button_gap, area.bottom()),
    );
    let grid_left = controls.right() + BUTTONS_TO_GRID * s;
    let groups = (NUM_STEPS / 4) as f32;
    let bars = (NUM_STEPS / STEPS_PER_BAR) as f32;
    let cell_w = (area.right()
        - grid_left
        - (NUM_STEPS as f32 - 1.0) * cell_gap
        - (groups - 1.0) * group_gap
        - (bars - 1.0) * bar_gap)
        / NUM_STEPS as f32;
    // One accent lane + the drum rows (+ the velocity lane, which takes room from the others).
    let lanes = NUM_ROWS as f32 + 1.0;
    let velocity_gaps = if editor_ui.lane_row.is_some() {
        1.0
    } else {
        0.0
    };
    // The height the rows and the lane share.
    let shared = area.height() - (lanes - 1.0 + velocity_gaps) * cell_gap - ACCENT_GAP * s;
    let velocity_lanes = match editor_ui.lane_row {
        Some(_) => velocity_lane_rows(editor_ui.velocity_lane_rows, shared, lanes),
        None => 0.0,
    };
    let cell_h = (shared / (lanes + velocity_lanes)).min(MAX_ROW_HEIGHT * s);
    let velocity_lane_h = cell_h * velocity_lanes;
    #[cfg(test)]
    GRID_LAYOUT.with(|layout| {
        layout.set(Some(GridLayout {
            cell_h,
            velocity_lane_h,
            area,
        }))
    });
    let button_size = button_size_max.min(cell_h);

    let step_x = |step: usize| {
        grid_left
            + step as f32 * (cell_w + cell_gap)
            + (step / 4) as f32 * group_gap
            + (step / STEPS_PER_BAR) as f32 * bar_gap
    };
    let step_rect = |lane_top: f32, step: usize| {
        Rect::from_min_size(Pos2::new(step_x(step), lane_top), Vec2::new(cell_w, cell_h))
    };
    // A step, faded past `length`. The lane's `current` step (the playhead) is discreet: an
    // empty step a little lighter, a lit one with a thin grey frame (see `theme`).
    let paint_step = |ui: &egui::Ui,
                      rect: Rect,
                      step: usize,
                      fill: Color32,
                      on: bool,
                      length: usize,
                      current: Option<usize>| {
        let playing = current == Some(step);
        let fill = dim_if_outside(fill, step, length);
        let fill = if playing && !on {
            crate::theme::playhead_fill(fill)
        } else {
            fill
        };
        ui.painter().rect_filled(rect, radius, fill);
        if playing && on {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(
                    crate::theme::PLAYHEAD_FRAME_WIDTH * s,
                    crate::theme::PLAYHEAD_FRAME,
                ),
                egui::StrokeKind::Inside,
            );
        }
    };

    // Accent lane.
    let accent_top = area.top();
    let center_y = accent_top + cell_h / 2.0;
    let accent_label_x = area.left()
        + if synth {
            0.0
        } else {
            FAMILY_STRIP_WIDTH + FAMILY_STRIP_GAP
        } * s;
    label(ui, accent_label_x, center_y, s, t().accent_lane);
    let accent_label = Rect::from_min_max(
        Pos2::new(area.left(), accent_top),
        Pos2::new(
            area.left() + name_width - NAME_PADDING * s,
            accent_top + cell_h,
        ),
    );
    crate::help::tip_at(ui, accent_label, "accent-label", t().accent_lane_tip);
    // Headings over the row controls, on the accent lane's line (it has no controls).
    // Right-click: the column menu.
    for column in Column::ALL {
        let Some(x) = column_x[column.index()] else {
            continue;
        };
        let center_x = x + column_width(column, s) / 2.0;
        if column == Column::Preview {
            let heading = Rect::from_center_size(
                Pos2::new(center_x, center_y),
                Vec2::splat(PREVIEW_HEADING * s),
            );
            paint_play_triangle(ui, heading, crate::theme::DIM_TEXT);
            continue;
        }
        let text = column_heading(column);
        let drawn = ui.painter().text(
            Pos2::new(center_x, center_y),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(BUTTON_FONT_SIZE * s),
            crate::theme::DIM_TEXT,
        );
        let room = Rect::from_min_size(
            Pos2::new(x, accent_top),
            Vec2::new(column_width(column, s), cell_h),
        );
        crate::widgets::log_text(text, room, drawn, true);
    }
    let headings = Rect::from_min_max(
        Pos2::new(controls.left(), accent_top),
        Pos2::new(controls.right(), accent_top + cell_h),
    );
    let response = ui.interact(headings, Id::new("column-headings"), Sense::click());
    let mut columns = editor_ui.columns;
    response.context_menu(|ui| {
        if crate::columns::menu(ui, &mut columns, synth) {
            ui.ctx().request_repaint();
        }
    });
    crate::help::tip(response, t().column_headings_tip);
    set_columns(editor_ui, columns);
    // Every step cell, for drawing by dragging (see `paint_by_drag`).
    let mut cells: Vec<(Lane, usize, Rect)> = Vec::with_capacity((NUM_ROWS + 1) * NUM_STEPS);
    for step in 0..NUM_STEPS {
        let rect = step_rect(accent_top, step);
        // Click and drag: see `paint_by_drag`.
        crate::help::tip(
            ui.interact(rect, Id::new(("accent", step)), Sense::click()),
            t().grid_tooltip,
        );
        cells.push((Lane::Accent, step, rect));
        let on = slot.is_accent(step);
        let fill = if on { ACCENT_ON } else { base_fill(step) };
        paint_step(ui, rect, step, fill, on, length, current(length));
    }

    // Drum rows.
    let mut y = accent_top + cell_h + cell_gap + ACCENT_GAP * s;
    for row in 0..NUM_ROWS {
        let name_rect = Rect::from_min_size(
            Pos2::new(area.left(), y),
            Vec2::new(name_width - NAME_PADDING * s, cell_h),
        );
        let no_pad = !synth && editor_ui.pads.is_no_pad(pattern, row);
        let action = row_name(
            ui,
            name_rect,
            s,
            pattern,
            row,
            no_pad,
            editor_ui.row_clipboard.is_some(),
            &mut editor_ui.name_edit,
        );
        if let Some(action) = action {
            row_action(
                pattern,
                editor_ui.patterns.shown,
                row,
                action,
                &mut editor_ui.row_clipboard,
            );
        }

        let at = |column: Column| column_x[column.index()];
        let (mute_x, solo_x) = (
            at(Column::Mute).unwrap_or_default(),
            at(Column::Solo).unwrap_or_default(),
        );
        let button_y = y + (cell_h - button_size) / 2.0;
        let button = |x: f32| Rect::from_min_size(Pos2::new(x, button_y), Vec2::splat(button_size));
        let wide = |x: f32, column: Column| {
            Rect::from_min_size(
                Pos2::new(x, button_y),
                Vec2::new(column_width(column, s), button_size),
            )
        };
        if toggle_button(
            ui,
            s,
            ("mute", row),
            button(mute_x),
            "M",
            pattern.is_muted(row),
            MUTE_ON,
        ) {
            pattern.set_muted(row, !pattern.is_muted(row));
        }
        crate::help::tip_at(ui, button(mute_x), ("mute", row), t().mute_tip);
        if toggle_button(
            ui,
            s,
            ("solo", row),
            button(solo_x),
            "S",
            pattern.is_soloed(row),
            SOLO_ON,
        ) {
            pattern.set_soloed(row, !pattern.is_soloed(row));
        }
        crate::help::tip_at(ui, button(solo_x), ("solo", row), t().solo_tip);
        for (kind, x, id, text, tip) in [
            (
                LaneKind::Velocity,
                at(Column::Velocity),
                "vel",
                "V",
                t().velocity_tip,
            ),
            (
                LaneKind::Gate,
                at(Column::Gate),
                "gate-button",
                "G",
                t().note_length_tip,
            ),
            (
                LaneKind::Pan,
                at(Column::Pan),
                "pan-button",
                "P",
                t().pan_tip,
            ),
        ] {
            let Some(x) = x else {
                continue;
            };
            let open = editor_ui.lane_row == Some(row) && editor_ui.lane_kind == kind;
            if toggle_button(ui, s, (id, row), button(x), text, open, BLUE) {
                // One lane at a time: G on a row with V open switches it over.
                editor_ui.lane_row = if open { None } else { Some(row) };
                editor_ui.lane_kind = kind;
            }
            crate::help::tip_at(ui, button(x), (id, row), tip);
        }
        if let Some(preview_x) = at(Column::Preview) {
            let now = ui.input(|i| i.time);
            let sounding = editor_ui
                .preview_flash
                .is_some_and(|(r, at)| r == row && now - at < crate::PREVIEW_SECONDS as f64);
            if preview_button(ui, s, row, button(preview_x), sounding) {
                pattern.request_preview(row);
                editor_ui.preview_flash = Some((row, now));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f32(
                        crate::PREVIEW_SECONDS,
                    ));
            }
            crate::help::tip_at(ui, button(preview_x), ("preview", row), t().preview_tip);
        }
        if let Some(x) = at(Column::Note) {
            note_display(ui, wide(x, Column::Note), s, pattern, row);
        }
        if let Some(x) = at(Column::AccentNote) {
            accent_note_display(ui, wide(x, Column::AccentNote), s, pattern, row);
        }
        if let Some(x) = at(Column::Length) {
            row_length_display(ui, wide(x, Column::Length), s, slot, row);
        }
        if let Some(x) = at(Column::Channel) {
            channel_display(ui, wide(x, Column::Channel), s, pattern, row);
        }
        let row_length = slot.played_row_length(row, cap);
        let row_current = current(row_length);
        // Lit steps: orange, or (an option) the row's family colour, as its strip.
        let lit = if synth {
            SYNTH_STEP
        } else {
            crate::family_colours::lit_step(&pattern.name(row))
        };

        for step in 0..NUM_STEPS {
            let rect = step_rect(y, step);
            // Left click or drag: on/off (Ctrl: the row accent), see `paint_by_drag`. Shift +
            // click: the row ends on this step. Right click: ratchet 1 → 2 → 3 → 4 → 1.
            let response = ui.interact(rect, Id::new(("step", row, step)), Sense::click());
            cells.push((Lane::Row(row), step, rect));
            if response.clicked() && editor_ui.press_modifiers.shift {
                slot.set_row_length(row, step + 1);
            }
            if response.secondary_clicked() {
                slot.cycle_ratchet(row, step);
            }
            crate::help::tip(response, t().grid_tooltip);
            let on = slot.is_on(row, step);
            let fill = if on { lit } else { base_fill(step) };
            paint_step(ui, rect, step, fill, on, row_length, row_current);
            if slot.is_row_accent(row, step) {
                // The row's own accent: a light frame in the accent colour.
                ui.painter().rect_stroke(
                    rect.shrink(ROW_ACCENT_FRAME * s / 2.0),
                    radius,
                    Stroke::new(
                        ROW_ACCENT_FRAME * s,
                        dim_if_outside(ROW_ACCENT_COLOR, step, row_length),
                    ),
                    egui::StrokeKind::Middle,
                );
            }

            let hits = slot.ratchet(row, step);
            if hits > 1 {
                let color = if on {
                    RATCHET_TICK_ON
                } else {
                    RATCHET_TICK_OFF
                };
                paint_ratchet_ticks(ui, rect, s, hits, dim_if_outside(color, step, row_length));
            }
        }
        y += cell_h + cell_gap;

        if editor_ui.lane_row == Some(row) {
            let kind = editor_ui.lane_kind;
            let normal = params.velocity_normal.value() as u8;
            let lane = Rect::from_min_max(
                Pos2::new(step_x(0), y),
                Pos2::new(step_x(NUM_STEPS - 1) + cell_w, y + velocity_lane_h),
            );
            let centers: [f32; NUM_STEPS] = std::array::from_fn(|step| step_x(step) + cell_w / 2.0);
            let grip = velocity_lane_grip(ui, lane, cell_gap, shared, lanes, editor_ui);
            let drawing = follow_lane_drag(ui, kind, lane, grip, &centers, slot, row, editor_ui);
            let line = match drawing {
                LaneDrag::Line(line) => Some(line),
                _ => None,
            };
            for step in 0..NUM_STEPS {
                let column = Rect::from_min_size(
                    Pos2::new(step_x(step), y),
                    Vec2::new(cell_w, velocity_lane_h),
                );
                lane_bar(
                    ui, kind, column, s, slot, row, step, normal, row_length, drawing,
                );
            }
            if kind == LaneKind::Gate {
                paint_one_step_mark(ui, s, lane);
            }
            if kind == LaneKind::Pan {
                paint_pan_sides(ui, s, lane);
            }
            if let Some(line) = line {
                paint_lane_line(ui, kind, s, lane, line);
            }
            y += velocity_lane_h + cell_gap;
        }
    }

    let spacing = cell_w.min(cell_h) / 3.0;
    if paint_by_drag(
        ui,
        &cells,
        slot,
        spacing,
        editor_ui.draw_every,
        &mut editor_ui.paint,
    ) {
        ui.ctx().request_repaint();
    }
}

/// A row control column's width (points × `s`).
fn column_width(column: Column, s: f32) -> f32 {
    s * match column {
        Column::Note => NOTE_WIDTH,
        Column::AccentNote => ACCENT_NOTE_WIDTH,
        Column::Length => ROW_LENGTH_WIDTH,
        Column::Channel => CHANNEL_WIDTH,
        _ => BUTTON_SIZE,
    }
}

/// A column's heading over the row controls (▶ is painted).
fn column_heading(column: Column) -> &'static str {
    match column {
        Column::Mute => "M",
        Column::Solo => "S",
        Column::Velocity => "V",
        Column::Gate => "G",
        Column::Pan => "P",
        Column::Preview => "",
        Column::Note => t().note_heading,
        Column::AccentNote => t().accent_note_heading,
        Column::Length => "L",
        Column::Channel => "Ch",
    }
}

/// The columns as the menu left them: saved in `config.json` when they changed. A lane whose
/// button (V, G or P) was hidden closes.
fn set_columns(editor_ui: &mut EditorUi, columns: Columns) {
    if columns == editor_ui.columns {
        return;
    }
    editor_ui.columns = columns;
    let button = match editor_ui.lane_kind {
        LaneKind::Velocity => Column::Velocity,
        LaneKind::Gate => Column::Gate,
        LaneKind::Pan => Column::Pan,
    };
    if !columns.is_shown(button) {
        editor_ui.lane_row = None;
    }
    #[cfg(not(test))]
    crate::config::set_hidden_columns(&columns.hidden_keys());
}

/// "Columns" in the GRID title strip, right-aligned at `right`: opens the column menu below it.
/// Returns its left edge.
fn columns_button(
    ui: &egui::Ui,
    strip: Rect,
    s: f32,
    right: f32,
    editor_ui: &mut EditorUi,
    synth: bool,
) -> f32 {
    let height = LANGUAGE_BUTTON_HEIGHT * s;
    let text = t().columns_button;
    let width = crate::widgets::text_width(ui, s, text) + 2.0 * MODE_PADDING * s;
    let rect = Rect::from_min_size(
        Pos2::new(right - width, strip.center().y - height / 2.0),
        Vec2::new(width, height),
    );
    let menu = Id::new("columns-menu");
    let open = ui.memory(|mem| mem.is_popup_open(menu));
    let clicked = crate::widgets::text_button(ui, s, "columns-button", rect, text, open, true);
    crate::help::tip_at(ui, rect, "columns-button", t().columns_tip);
    if clicked {
        ui.memory_mut(|mem| mem.toggle_popup(menu));
    }
    if ui.memory(|mem| mem.is_popup_open(menu)) {
        let mut columns = editor_ui.columns;
        let area = egui::Area::new(menu)
            .order(egui::Order::Foreground)
            .fade_in(false)
            .fixed_pos(rect.left_bottom() + Vec2::new(0.0, 2.0 * s))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    crate::columns::menu(ui, &mut columns, synth);
                });
            })
            .response;
        if !clicked && (ui.input(|i| i.key_pressed(egui::Key::Escape)) || area.clicked_elsewhere())
        {
            ui.memory_mut(|mem| mem.close_popup());
        }
        set_columns(editor_ui, columns);
    }
    rect.left()
}

/// The accent lane or a drum row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lane {
    Accent,
    Row(usize),
}

/// A drag that draws or erases steps.
#[derive(Debug, Clone)]
pub(crate) struct Paint {
    /// Started on the accent lane: only accent-lane cells change. Otherwise only drum rows.
    accent_lane: bool,
    /// Ctrl: the row accents rather than the steps.
    row_accent: bool,
    /// Draw (on) or erase (off): the opposite of what the first cell was.
    on: bool,
    /// Cells already changed: each at most once per drag.
    done: Vec<(Lane, usize)>,
    /// Where the pointer was last.
    last: Pos2,
    /// The step the drag started on, and the drawing stride: drawing lights only every
    /// `every`th step counted from `start` (erasing takes every step).
    start: usize,
    every: usize,
}

impl Paint {
    fn is_on(&self, slot: &Slot, lane: Lane, step: usize) -> bool {
        match lane {
            Lane::Accent => slot.is_accent(step),
            Lane::Row(row) if self.row_accent => slot.is_row_accent(row, step),
            Lane::Row(row) => slot.is_on(row, step),
        }
    }

    /// Change the cell, unless it was changed already in this drag or is in the other kind of
    /// lane. True if it changed.
    fn apply(&mut self, slot: &Slot, lane: Lane, step: usize) -> bool {
        if (lane == Lane::Accent) != self.accent_lane || self.done.contains(&(lane, step)) {
            return false;
        }
        let off_stride = (step as i64 - self.start as i64).rem_euclid(self.every.max(1) as i64);
        if self.on && off_stride != 0 {
            return false;
        }
        self.done.push((lane, step));
        let changed = self.is_on(slot, lane, step) != self.on;
        match lane {
            Lane::Accent => slot.set_accent(step, self.on),
            Lane::Row(row) if self.row_accent => slot.set_row_accent(row, step, self.on),
            Lane::Row(row) => slot.set_step(row, step, self.on),
        }
        changed
    }
}

/// Left button down on a step and drag: the first cell decides draw (it was off) or erase (it
/// was on), and every cell the pointer passes gets the same, once, across rows too. The path is
/// followed in short pieces (`spacing`), so a fast drag skips nothing. Ctrl (read from the press,
/// as Shift): the row accents. A plain click is a drag that goes nowhere. Drawing lights only
/// every `every`th step from the first (the Draw setting). True if a cell changed.
fn paint_by_drag(
    ui: &egui::Ui,
    cells: &[(Lane, usize, Rect)],
    slot: &Slot,
    spacing: f32,
    every: usize,
    paint: &mut Option<Paint>,
) -> bool {
    let (events, down) = ui.input(|i| (i.events.clone(), i.pointer.primary_down()));
    // A press on something in front of the grid (the colours panel, a colour picker, a menu) is
    // that thing's, not a step's.
    let in_front = |pos: Pos2| {
        ui.ctx()
            .layer_id_at(pos)
            .is_some_and(|layer| layer != ui.layer_id())
    };
    let cell_at = |pos: Pos2| {
        cells
            .iter()
            .find(|(_, _, rect)| rect.contains(pos))
            .map(|&(lane, step, _)| (lane, step))
    };
    let mut changed = false;
    for event in events {
        match event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers,
            } => {
                *paint = None;
                // Shift + click sets the row length instead.
                let Some((lane, step)) =
                    cell_at(pos).filter(|_| !modifiers.shift && !in_front(pos))
                else {
                    continue;
                };
                let mut new = Paint {
                    accent_lane: lane == Lane::Accent,
                    // `command`: Ctrl on Linux and Windows, Cmd on macOS, where Ctrl+click is a
                    // right-click. (Taken from the press itself, which carries the modifiers;
                    // see vendor/egui-baseview for Cmd.)
                    row_accent: modifiers.command,
                    on: false,
                    done: Vec::new(),
                    last: pos,
                    start: step,
                    every,
                };
                new.on = !new.is_on(slot, lane, step);
                changed |= new.apply(slot, lane, step);
                *paint = Some(new);
            }
            egui::Event::PointerMoved(pos) => {
                if let Some(paint) = paint.as_mut() {
                    let pieces = (paint.last.distance(pos) / spacing).ceil().max(1.0) as usize;
                    for k in 1..=pieces {
                        let at = paint.last.lerp(pos, k as f32 / pieces as f32);
                        if let Some((lane, step)) = cell_at(at) {
                            changed |= paint.apply(slot, lane, step);
                        }
                    }
                    paint.last = pos;
                }
            }
            egui::Event::PointerButton {
                button: egui::PointerButton::Primary,
                pressed: false,
                ..
            }
            | egui::Event::PointerGone => *paint = None,
            _ => {}
        }
    }
    if !down {
        *paint = None;
    }
    changed
}

fn base_fill(step: usize) -> Color32 {
    if (step / 4) % 2 == 1 {
        STEP_OFF_ALT
    } else {
        STEP_OFF
    }
}

pub(crate) fn corner_radius(s: f32) -> CornerRadius {
    CornerRadius::same((CORNER_RADIUS as f32 * s).round() as u8)
}

/// Steps beyond the pattern length are drawn faded.
fn dim_if_outside(color: Color32, step: usize, length: usize) -> Color32 {
    if step < length {
        color
    } else {
        color.gamma_multiply(OUT_OF_LENGTH_ALPHA)
    }
}

/// The velocity lane's height in row heights: `wanted`, within its limits and as much as leaves
/// every row [`MIN_ROW_HEIGHT`] of the `shared` height (with `lanes` rows, the accent lane
/// included).
fn velocity_lane_rows(wanted: f32, shared: f32, lanes: f32) -> f32 {
    let fits = shared / MIN_ROW_HEIGHT - lanes;
    wanted
        .clamp(MIN_VELOCITY_LANE_ROWS, MAX_VELOCITY_LANE_ROWS)
        .min(fits)
        .max(1.0)
}

/// The grid's sizes in the last frame drawn, for tests.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
struct GridLayout {
    cell_h: f32,
    velocity_lane_h: f32,
    area: Rect,
}

#[cfg(test)]
thread_local! {
    static GRID_LAYOUT: std::cell::Cell<Option<GridLayout>> = const { std::cell::Cell::new(None) };
}

/// The grip on the velocity lane's bottom edge: dragging it sets the lane's height (and the
/// rows shrink or grow to match). Saved in `config.json` on release. `shared` and `lanes` as
/// for [`velocity_lane_rows`]; returns the grip's rect, where a press doesn't draw velocities.
fn velocity_lane_grip(
    ui: &egui::Ui,
    lane: Rect,
    cell_gap: f32,
    shared: f32,
    lanes: f32,
    editor_ui: &mut EditorUi,
) -> Rect {
    let grip = Rect::from_min_max(
        Pos2::new(
            lane.left(),
            lane.bottom() - LANE_GRIP_INTO * (cell_gap / CELL_GAP),
        ),
        Pos2::new(lane.right(), lane.bottom() + cell_gap),
    );
    let response = ui
        .interact(grip, Id::new("velocity-lane-grip"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeVertical);
    if response.hovered() || response.dragged() {
        ui.painter().line_segment(
            [
                Pos2::new(lane.left(), lane.bottom() + cell_gap / 2.0),
                Pos2::new(lane.right(), lane.bottom() + cell_gap / 2.0),
            ],
            Stroke::new(1.0_f32, crate::theme::DIM_TEXT),
        );
    }
    if response.dragged() {
        if let Some(pointer) = response.interact_pointer_pos() {
            // The lane's height h is rows · shared / (lanes + rows), so rows = lanes · h /
            // (shared − h).
            let h = (pointer.y - lane.top()).clamp(1.0, shared - 1.0);
            let rows = lanes * h / (shared - h);
            editor_ui.velocity_lane_rows = velocity_lane_rows(rows, shared, lanes);
        }
    }
    if response.drag_stopped() {
        #[cfg(not(test))]
        crate::config::set_velocity_lane_rows(editor_ui.velocity_lane_rows);
    }
    crate::help::tip(response, t().velocity_lane_grip_tip);
    grip
}

/// The velocity at `y` in the velocity lane `lane`: the bottom is 1, the top 127.
fn velocity_at(lane: Rect, y: f32) -> u8 {
    let fraction = (lane.bottom() - y) / lane.height();
    (fraction * 127.0).round().clamp(1.0, 127.0) as u8
}

/// Which lane is open under a row: velocity (V), note length (G) or pan (P).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LaneKind {
    Velocity,
    Gate,
    Pan,
}

/// The pan lane's scale: right (100) at the top, left (−100) at the bottom.
fn pan_height(pan: i8) -> f32 {
    0.5 + pan as f32 / (2.0 * MAX_PAN as f32)
}

/// The pan at `y` in the pan lane `lane`. Close to the middle is the middle.
fn pan_at(lane: Rect, y: f32) -> i8 {
    let fraction = ((lane.bottom() - y) / lane.height()).clamp(0.0, 1.0);
    let pan = ((2.0 * fraction - 1.0) * MAX_PAN as f32).round() as i8;
    if pan.abs() <= PAN_SNAP {
        0
    } else {
        pan
    }
}

/// A pan as shown: "L40", "C" and "R40".
fn pan_label(pan: i8) -> String {
    match pan {
        0 => "C".to_owned(),
        ..=-1 => format!("L{}", -(pan as i32)),
        _ => format!("R{pan}"),
    }
}

/// The gate lane's scale: the bottom is [`MIN_GATE`] %, the top [`MAX_GATE`] %, evenly by ratio
/// (so short notes get as much room as long ones, and one step sits a little above the middle).
fn gate_height(gate: u16) -> f32 {
    let (min, max) = (MIN_GATE as f32, MAX_GATE as f32);
    ((gate as f32).clamp(min, max) / min).ln() / (max / min).ln()
}

/// The gate at `y` in the gate lane `lane`: whole percents below one step, tenths of a step
/// above.
fn gate_at(lane: Rect, y: f32) -> u16 {
    let fraction = ((lane.bottom() - y) / lane.height()).clamp(0.0, 1.0);
    let (min, max) = (MIN_GATE as f32, MAX_GATE as f32);
    let percent = min * (max / min).powf(fraction);
    let rounded = if percent < 100.0 {
        percent.round()
    } else {
        (percent / 10.0).round() * 10.0
    };
    rounded.clamp(min, max) as u16
}

/// A gate as shown: "45 %" under one step, "1 step" and "2.5 steps" from there.
fn gate_label(gate: u16) -> String {
    if gate < 100 {
        format!("{gate} %")
    } else {
        (t().gate_steps)(gate as f32 / 100.0)
    }
}

/// The steps a straight line from `start` to `end` in a lane sets, with the line's height over
/// each: from the step nearest the start to the one nearest the end (by the columns' `centers`),
/// each at the line's height above its centre (a centre past an end takes that end's height).
fn lane_line_steps(centers: &[f32; NUM_STEPS], start: Pos2, end: Pos2) -> Vec<(usize, f32)> {
    let nearest = |x: f32| {
        (0..NUM_STEPS)
            .min_by(|&a, &b| (centers[a] - x).abs().total_cmp(&(centers[b] - x).abs()))
            .unwrap()
    };
    let (first, last) = (nearest(start.x), nearest(end.x));
    let (from, to) = (first.min(last), first.max(last));
    (from..=to)
        .map(|step| {
            let along = if end.x == start.x {
                1.0
            } else {
                ((centers[step] - start.x) / (end.x - start.x)).clamp(0.0, 1.0)
            };
            (step, start.y + along * (end.y - start.y))
        })
        .collect()
}

/// [`lane_line_steps`] in the velocity lane `lane`, with the velocities (for tests).
#[cfg(test)]
fn velocity_line_steps(
    lane: Rect,
    centers: &[f32; NUM_STEPS],
    start: Pos2,
    end: Pos2,
) -> Vec<(usize, u8)> {
    lane_line_steps(centers, start, end)
        .into_iter()
        .map(|(step, y)| (step, velocity_at(lane, y)))
        .collect()
}

/// Set `row`'s `step` from height `y` in the lane `lane` of `kind`.
fn set_from_lane(kind: LaneKind, lane: Rect, slot: &Slot, row: usize, step: usize, y: f32) {
    match kind {
        LaneKind::Velocity => slot.set_step_velocity(row, step, velocity_at(lane, y)),
        LaneKind::Gate => slot.set_step_gate(row, step, gate_at(lane, y)),
        LaneKind::Pan => slot.set_step_pan(row, step, pan_at(lane, y)),
    }
}

/// The value at height `y` in the lane `lane` of `kind`, as shown.
fn lane_label(kind: LaneKind, lane: Rect, y: f32) -> String {
    match kind {
        LaneKind::Velocity => velocity_at(lane, y).to_string(),
        LaneKind::Gate => gate_label(gate_at(lane, y)),
        LaneKind::Pan => pan_label(pan_at(lane, y)),
    }
}

/// What a drag in the lane is doing, for drawing it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum LaneDrag {
    None,
    /// A plain drag drawing freely, now at this step.
    Free(usize),
    /// Ctrl/⌘ + drag: a straight line, set on release.
    Line(VelocityLine),
}

/// Drags in the lane `lane` (velocity or gate, `kind`) of `row`, started by a press in it:
/// - plain: draws freely. Every bar the pointer passes gets the pointer's height; between two
///   frames the pointer's path is followed as a straight line, so a fast drag skips no bar.
/// - Ctrl/⌘: a straight line from the press to the pointer, applied on release.
///
/// Either is one Undo step, as a drag is.
#[allow(clippy::too_many_arguments)]
fn follow_lane_drag(
    ui: &egui::Ui,
    kind: LaneKind,
    lane: Rect,
    grip: Rect,
    centers: &[f32; NUM_STEPS],
    slot: &Slot,
    row: usize,
    editor_ui: &mut EditorUi,
) -> LaneDrag {
    let (pressed, down, origin, latest) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.latest_pos(),
        )
    });
    let set_along = |from: Pos2, to: Pos2| {
        for (step, y) in lane_line_steps(centers, from, to) {
            set_from_lane(kind, lane, slot, row, step, y);
        }
    };
    if pressed {
        if let Some(origin) = origin.filter(|o| lane.contains(*o) && !grip.contains(*o)) {
            if editor_ui.press_modifiers.command {
                editor_ui.velocity_line = Some(VelocityLine {
                    start: origin,
                    end: origin,
                });
            } else {
                set_along(origin, origin);
                editor_ui.velocity_free = Some(origin);
            }
        }
    }

    if let Some(last) = editor_ui.velocity_free {
        let now = latest.unwrap_or(last);
        if now != last {
            set_along(last, now);
        }
        if down {
            editor_ui.velocity_free = Some(now);
            let (step, _) = lane_line_steps(centers, now, now)[0];
            return LaneDrag::Free(step);
        }
        editor_ui.velocity_free = None;
        return LaneDrag::None;
    }

    let Some(mut line) = editor_ui.velocity_line else {
        return LaneDrag::None;
    };
    if let Some(pointer) = latest {
        line.end = pointer;
    }
    if down {
        editor_ui.velocity_line = Some(line);
        return LaneDrag::Line(line);
    }
    editor_ui.velocity_line = None;
    set_along(line.start, line.end);
    LaneDrag::None
}

/// The line being drawn, and the value at its end.
fn paint_lane_line(ui: &egui::Ui, kind: LaneKind, s: f32, lane: Rect, line: VelocityLine) {
    let painter = ui.painter();
    let clamp = |p: Pos2| {
        Pos2::new(
            p.x.clamp(lane.left(), lane.right()),
            p.y.clamp(lane.top(), lane.bottom()),
        )
    };
    let (start, end) = (clamp(line.start), clamp(line.end));
    painter.line_segment(
        [start, end],
        Stroke::new(VELOCITY_LINE_WIDTH * s, VELOCITY_LINE),
    );
    painter.circle_filled(start, VELOCITY_LINE_DOT * s, VELOCITY_LINE);
    painter.circle_filled(end, VELOCITY_LINE_DOT * s, VELOCITY_LINE);
    let above = end.y - lane.top() > VALUE_FONT_SIZE * s + 4.0 * s;
    painter.text(
        end + Vec2::new(0.0, if above { -4.0 * s } else { 4.0 * s }),
        if above {
            Align2::CENTER_BOTTOM
        } else {
            Align2::CENTER_TOP
        },
        lane_label(kind, lane, end.y),
        FontId::proportional(VALUE_FONT_SIZE * s),
        TEXT,
    );
}

/// A faint line across the gate lane at one step's length (100 %).
fn paint_one_step_mark(ui: &egui::Ui, s: f32, lane: Rect) {
    let y = lane.bottom() - lane.height() * gate_height(100);
    ui.painter().line_segment(
        [Pos2::new(lane.left(), y), Pos2::new(lane.right(), y)],
        Stroke::new(1.0 * s, crate::theme::DIM_TEXT.gamma_multiply(0.5)),
    );
}

/// The pan lane's middle line, and "R" and "L" beside its top and bottom.
fn paint_pan_sides(ui: &egui::Ui, s: f32, lane: Rect) {
    let color = crate::theme::DIM_TEXT;
    let y = lane.center().y;
    ui.painter().line_segment(
        [Pos2::new(lane.left(), y), Pos2::new(lane.right(), y)],
        Stroke::new(1.0 * s, color.gamma_multiply(0.5)),
    );
    let x = lane.left() - 4.0 * s;
    for (y, align, text) in [
        (lane.top(), Align2::RIGHT_TOP, "R"),
        (lane.bottom(), Align2::RIGHT_BOTTOM, "L"),
    ] {
        let font = FontId::proportional(VALUE_FONT_SIZE * s);
        ui.painter().text(Pos2::new(x, y), align, text, font, color);
    }
}

/// One step's bar in the lane of `kind`: its velocity, its note length or (from the middle) its pan. While it follows the
/// default (0: Velocity Normal, or 90 %), faded at that height. Double click returns it to that.
/// Clicks and drags that set it are the lane's (see [`follow_lane_drag`]); `drawing` says what
/// the lane's drag does, so the bar under a free drag shows its value and a straight line leaves
/// double clicks alone.
#[allow(clippy::too_many_arguments)]
fn lane_bar(
    ui: &egui::Ui,
    kind: LaneKind,
    column: Rect,
    s: f32,
    slot: &Slot,
    row: usize,
    step: usize,
    normal: u8,
    length: usize,
    drawing: LaneDrag,
) {
    let id = match kind {
        LaneKind::Velocity => Id::new(("velocity", row, step)),
        LaneKind::Gate => Id::new(("gate", row, step)),
        LaneKind::Pan => Id::new(("pan", row, step)),
    };
    let response = ui.interact(column, id, Sense::click_and_drag());
    let editing = drawing == LaneDrag::Free(step);
    if !matches!(drawing, LaneDrag::Line(_)) && response.double_clicked() {
        match kind {
            LaneKind::Velocity => slot.set_step_velocity(row, step, 0),
            LaneKind::Gate => slot.set_step_gate(row, step, 0),
            LaneKind::Pan => slot.set_step_pan(row, step, 0),
        }
    }

    // (Height 0–1, follows the default, the value as shown.)
    let (height, follows_global, label) = match kind {
        LaneKind::Velocity => {
            let velocity = slot.step_velocity(row, step);
            let shown = if velocity == 0 { normal } else { velocity };
            (shown as f32 / 127.0, velocity == 0, velocity.to_string())
        }
        LaneKind::Gate => {
            let gate = slot.step_gate(row, step);
            let shown = if gate == 0 { DEFAULT_GATE } else { gate };
            (gate_height(shown), gate == 0, gate_label(shown))
        }
        LaneKind::Pan => {
            let pan = slot.step_pan(row, step);
            (pan_height(pan), pan == 0, pan_label(pan))
        }
    };

    let painter = ui.painter();
    let radius = corner_radius(s);
    painter.rect_filled(
        column,
        radius,
        dim_if_outside(base_fill(step), step, length),
    );

    let mut color = match kind {
        LaneKind::Velocity => VELOCITY_BAR,
        LaneKind::Gate => GATE_BAR,
        LaneKind::Pan => crate::theme::PAN_BAR,
    };
    if follows_global {
        color = color.gamma_multiply(FOLLOW_GLOBAL_ALPHA);
    }
    if !slot.is_on(row, step) {
        color = color.gamma_multiply(STEP_OFF_BAR_ALPHA);
    }
    let y = column.bottom() - column.height() * height;
    let bar = if kind == LaneKind::Pan {
        // From the middle, up or down; in the middle a thin one.
        let middle = column.center().y;
        let half = PAN_BAR_MIN * s / 2.0;
        Rect::from_min_max(
            Pos2::new(column.left(), y.min(middle - half)),
            Pos2::new(column.right(), y.max(middle + half)),
        )
    } else {
        Rect::from_min_max(Pos2::new(column.left(), y), column.max)
    };
    painter.rect_filled(bar, radius, dim_if_outside(color, step, length));

    // The value while dragging: dark on the bar if the bar reaches the text, otherwise light.
    if editing {
        let text_pos = Pos2::new(column.center().x, column.top() + 2.0 * s);
        let on_bar = bar.top() < text_pos.y + VALUE_FONT_SIZE * s;
        painter.text(
            text_pos,
            Align2::CENTER_TOP,
            label,
            FontId::proportional(VALUE_FONT_SIZE * s),
            if on_bar { BACKGROUND } else { TEXT },
        );
    }
}

/// Row name. Double click → text field; Enter saves, Esc (or clicking elsewhere) cancels.
/// Do what the row menu asked for, in pattern `shown`: one Undo step each.
fn row_action(
    pattern: &Pattern,
    shown: usize,
    row: usize,
    action: RowAction,
    clipboard: &mut Option<crate::pattern::RowSteps>,
) {
    let slot = pattern.slot(shown);
    let name = |row: usize| shown_name(&pattern.name(row));
    match action {
        RowAction::Copy => *clipboard = Some(slot.row(row)),
        RowAction::Paste => {
            if let Some(steps) = clipboard {
                slot.set_row(row, steps);
                crate::history::label((t().undo_paste_row)(&name(row)));
            }
        }
        RowAction::MoveTo(other) => {
            slot.swap_rows(row, other);
            crate::history::label((t().undo_move_row)(&name(row), &name(other)));
        }
        RowAction::Fill(every) => {
            slot.fill_row(row, every);
            crate::history::label((t().undo_fill_row)(every, &name(row)));
        }
        RowAction::Clear => {
            slot.clear_row(row);
            crate::history::label((t().undo_clear_row)(&name(row)));
        }
    }
}

/// A row name as shown: "–" for a blank one.
fn shown_name(name: &str) -> String {
    if name.trim().is_empty() {
        "–".to_owned()
    } else {
        name.to_owned()
    }
}

/// The row's name (double-click: rename) with its family strip, and its menu (right-click).
/// Returns what the menu asked for.
#[allow(clippy::too_many_arguments)]
fn row_name(
    ui: &mut egui::Ui,
    rect: Rect,
    s: f32,
    pattern: &Pattern,
    row: usize,
    no_pad: bool,
    can_paste: bool,
    name_edit: &mut Option<NameEdit>,
) -> Option<RowAction> {
    if pattern.is_synth() {
        return synth_row_key(ui, rect, s, pattern, row, can_paste);
    }
    // The family strip, then the name.
    let name = pattern.name(row);
    let strip_h = rect.height() * FAMILY_STRIP_HEIGHT;
    let strip = Rect::from_min_size(
        Pos2::new(rect.left(), rect.center().y - strip_h / 2.0),
        Vec2::new(FAMILY_STRIP_WIDTH * s, strip_h),
    );
    ui.painter().rect_filled(
        strip,
        CornerRadius::same(1),
        crate::family_colours::strip(Family::of(&name)),
    );
    let rect = rect.with_min_x(strip.right() + FAMILY_STRIP_GAP * s);

    if let Some(edit) = name_edit.as_mut().filter(|edit| edit.row == row) {
        let response = ui.put(
            rect,
            egui::TextEdit::singleline(&mut edit.text)
                .char_limit(MAX_NAME_CHARS)
                .font(FontId::proportional(FONT_SIZE * s))
                .text_color(TEXT)
                .background_color(STEP_OFF)
                .margin(Vec2::new(4.0, 2.0) * s),
        );
        if !edit.focus_requested {
            response.request_focus();
            edit.focus_requested = true;
        }
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if escape {
            *name_edit = None;
        } else if enter {
            pattern.set_name(row, edit.text.trim());
            *name_edit = None;
        } else if response.lost_focus() {
            *name_edit = None;
        }
        return None;
    }

    // A blank row: "–", dimmed. A row the kit has no pad for: red.
    let blank = name.trim().is_empty();
    let (shown, color) = if blank {
        ("–", crate::theme::DIM_TEXT)
    } else if no_pad {
        (name.as_str(), crate::theme::NO_PAD_TEXT)
    } else {
        (name.as_str(), TEXT)
    };
    let font = FontId::proportional(FONT_SIZE * s);
    let (shown, cut) = fit_with_ellipsis(ui, shown, &font, rect.width());
    let drawn = ui.painter().text(
        Pos2::new(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        &shown,
        font,
        color,
    );
    crate::widgets::log_text(&shown, rect, drawn, false);
    let response = ui.interact(rect, Id::new(("name", row)), Sense::click());
    let action = row_menu(&response, pattern, row, can_paste);
    if response.double_clicked() {
        *name_edit = Some(NameEdit {
            row,
            text: name,
            focus_requested: false,
        });
    } else if blank {
        crate::help::tip(response, t().blank_row_tooltip);
    } else if no_pad {
        // The name is information, what "no pad" means is help.
        if crate::help::on() {
            response.on_hover_text(format!("{name}\n\n{}", t().no_pad_tooltip));
        } else {
            response.on_hover_text(name);
        }
    } else if cut {
        // Shortened: the whole name on hover, and the help.
        crate::help::tip(response.on_hover_text(name), t().row_name_tip);
    } else {
        crate::help::tip(response, t().row_name_tip);
    }
    action
}

/// Synth mode's name column: a piano key for the row's note (white or black, like a piano
/// roll's keyboard) and the note's name. Right-click: the row menu; the note is the Note box's.
fn synth_row_key(
    ui: &mut egui::Ui,
    rect: Rect,
    s: f32,
    pattern: &Pattern,
    row: usize,
    can_paste: bool,
) -> Option<RowAction> {
    let note = pattern.note(row);
    let black = crate::synth::is_black_key(note);
    let key_h = rect.height() * PIANO_KEY_HEIGHT;
    let full = Rect::from_min_size(
        Pos2::new(rect.left(), rect.center().y - key_h / 2.0),
        Vec2::new(PIANO_KEY_WIDTH * s, key_h),
    );
    let key = if black {
        full.with_max_x(full.left() + full.width() * PIANO_BLACK_KEY)
    } else {
        full
    };
    let painter = ui.painter();
    painter.rect_filled(
        key,
        CornerRadius::same(2),
        if black { PIANO_BLACK } else { PIANO_WHITE },
    );
    let text = note_name(note);
    let font = FontId::proportional(FONT_SIZE * s);
    let text_rect = rect.with_min_x(full.right() + PIANO_KEY_GAP * s);
    let drawn = painter.text(
        Pos2::new(text_rect.left(), text_rect.center().y),
        Align2::LEFT_CENTER,
        &text,
        font,
        TEXT,
    );
    crate::widgets::log_text(&text, text_rect, drawn, false);
    let response = ui.interact(rect, Id::new(("name", row)), Sense::click());
    let action = row_menu(&response, pattern, row, can_paste);
    crate::help::tip(response, t().synth_row_tip);
    action
}

#[cfg(test)]
thread_local! {
    /// Tests: the row whose menu was drawn last.
    static ROW_MENU_SHOWN: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// The row menu, on a right-click on the row's name.
fn row_menu(
    response: &egui::Response,
    pattern: &Pattern,
    row: usize,
    can_paste: bool,
) -> Option<RowAction> {
    let mut action = None;
    response.context_menu(|ui| {
        #[cfg(test)]
        ROW_MENU_SHOWN.set(Some(row));
        ui.set_min_width(ROW_MENU_WIDTH);
        if ui.button(t().row_copy).clicked() {
            action = Some(RowAction::Copy);
            ui.close_menu();
        }
        if ui
            .add_enabled(can_paste, egui::Button::new(t().row_paste))
            .clicked()
        {
            action = Some(RowAction::Paste);
            ui.close_menu();
        }
        ui.menu_button(t().row_move, |ui| {
            for other in (0..NUM_ROWS).filter(|&other| other != row) {
                let label = format!("{}  {}", other + 1, shown_name(&pattern.name(other)));
                if ui.button(label).clicked() {
                    action = Some(RowAction::MoveTo(other));
                    ui.close_menu();
                }
            }
        });
        ui.menu_button(t().row_fill, |ui| {
            for every in FILL_EVERY {
                if ui.button((t().row_fill_every)(every)).clicked() {
                    action = Some(RowAction::Fill(every));
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        if ui.button(t().row_clear).clicked() {
            action = Some(RowAction::Clear);
            ui.close_menu();
        }
    });
    action
}

/// `text` as it fits in `width`: whole, or as much as fits followed by "…" (true when cut).
pub(crate) fn fit_with_ellipsis(
    ui: &egui::Ui,
    text: &str,
    font: &FontId,
    width: f32,
) -> (String, bool) {
    let fits = |text: &str| {
        ui.fonts(|fonts| {
            fonts
                .layout_no_wrap(text.to_owned(), font.clone(), TEXT)
                .size()
                .x
        }) <= width
    };
    if fits(text) {
        return (text.to_owned(), false);
    }
    let chars: Vec<char> = text.chars().collect();
    // The longest start that fits with "…" after it (no space before the "…").
    let shortened = (0..chars.len())
        .rev()
        .map(|n| format!("{}…", chars[..n].iter().collect::<String>().trim_end()))
        .find(|candidate| fits(candidate))
        .unwrap_or_else(|| "…".to_owned());
    (shortened, true)
}

/// The row's own length: "–" while it follows the pattern's length, otherwise the number. Wheel
/// or drag up/down changes it (1–32; from "–" it starts at the pattern's length), double click
/// returns it to "–". Shift + click on a step sets it too.
fn row_length_display(ui: &egui::Ui, rect: Rect, s: f32, slot: &Slot, row: usize) {
    let id = Id::new(("row-length", row));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let own = slot.row_length(row);
    let shown = if own == 0 { slot.length() } else { own };

    if response.double_clicked() {
        slot.set_row_length(row, 0);
    } else {
        if response.drag_started() {
            ui.memory_mut(|m| m.data.insert_temp(id, shown as f32));
        }
        if response.dragged() {
            let position: f32 = ui.memory(|m| m.data.get_temp(id)).unwrap_or(shown as f32);
            let position = (position - response.drag_delta().y / (ROW_LENGTH_DRAG_PIXELS * s))
                .clamp(1.0, NUM_STEPS as f32);
            ui.memory_mut(|m| m.data.insert_temp(id, position));
            slot.set_row_length(row, position.round() as usize);
        }
        if response.drag_stopped() {
            ui.memory_mut(|m| m.data.remove::<f32>(id));
        }
        if response.hovered() && !response.dragged() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll > 0.0 {
                slot.set_row_length(row, (shown + 1).min(NUM_STEPS));
            } else if scroll < 0.0 {
                slot.set_row_length(row, shown.saturating_sub(1).max(1));
            }
        }
    }

    let fill = if response.hovered() || response.dragged() {
        BUTTON_HOVER
    } else {
        BUTTON_OFF
    };
    let own = slot.row_length(row);
    let painter = ui.painter();
    painter.rect_filled(rect, corner_radius(s), fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        if own == 0 {
            "–".to_owned()
        } else {
            own.to_string()
        },
        FontId::proportional(BUTTON_FONT_SIZE * s),
        if own == 0 {
            crate::theme::DIM_TEXT
        } else {
            TEXT
        },
    );
    crate::help::tip(response, t().row_length_tooltip);
}

/// The row's MIDI channel, 1–16 (all patterns). Wheel or drag up/down changes it, double-click
/// returns it to 1. Channel 1 is dimmed, like the other defaults. The audio thread reads it at the
/// next hit; a sounding note gets its NoteOff on the channel it went out on.
fn channel_display(ui: &egui::Ui, rect: Rect, s: f32, pattern: &Pattern, row: usize) {
    let id = Id::new(("channel", row));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let channel = pattern.channel(row);
    if response.double_clicked() {
        pattern.set_channel(row, 0);
    } else {
        if response.drag_started() {
            ui.memory_mut(|m| m.data.insert_temp(id, channel as f32));
        }
        if response.dragged() {
            let position: f32 = ui.memory(|m| m.data.get_temp(id)).unwrap_or(channel as f32);
            let position = (position - response.drag_delta().y / (CHANNEL_DRAG_PIXELS * s))
                .clamp(0.0, MAX_CHANNEL as f32);
            ui.memory_mut(|m| m.data.insert_temp(id, position));
            pattern.set_channel(row, position.round() as u8);
        }
        if response.drag_stopped() {
            ui.memory_mut(|m| m.data.remove::<f32>(id));
        }
        if response.hovered() && !response.dragged() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll > 0.0 {
                pattern.set_channel(row, (channel + 1).min(MAX_CHANNEL));
            } else if scroll < 0.0 {
                pattern.set_channel(row, channel.saturating_sub(1));
            }
        }
    }
    let fill = if response.hovered() || response.dragged() {
        BUTTON_HOVER
    } else {
        BUTTON_OFF
    };
    let channel = pattern.channel(row);
    let painter = ui.painter();
    painter.rect_filled(rect, corner_radius(s), fill);
    let text = (channel + 1).to_string();
    let drawn = painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        &text,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        if channel == 0 {
            crate::theme::DIM_TEXT
        } else {
            TEXT
        },
    );
    crate::widgets::log_text(&text, rect, drawn, true);
    crate::help::tip(response, t().channel_tooltip);
}

/// The row's MIDI note, e.g. "D#1". Wheel or drag up/down changes it (0–127), double click returns
/// it to the row's default. The audio thread reads the new note at the next hit; a note already
/// sounding still gets its NoteOff on the note it was sent with.
fn note_display(ui: &egui::Ui, rect: Rect, s: f32, pattern: &Pattern, row: usize) {
    let response = note_box(
        ui,
        rect,
        s,
        Id::new(("note", row)),
        Some(pattern.note(row)),
        pattern.note(row),
        |note| pattern.set_note(row, note.unwrap_or(DEFAULT_NOTES[row])),
    );
    crate::help::tip(response, t().note_tooltip);
}

/// The row's accent note: "–" (none) or its name. Wheel or drag sets it (from "–" it starts at
/// the row's note), double click takes it away.
fn accent_note_display(ui: &egui::Ui, rect: Rect, s: f32, pattern: &Pattern, row: usize) {
    let response = note_box(
        ui,
        rect,
        s,
        Id::new(("accent-note", row)),
        pattern.accent_note(row),
        pattern.note(row),
        |note| pattern.set_accent_note(row, note),
    );
    crate::help::tip(response, t().accent_note_tooltip);
}

/// A note box: `value` ("–" when None), changed by drag (a semitone per few pixels) or wheel (a
/// semitone per notch), starting from `start` when None; double click sets None.
fn note_box(
    ui: &egui::Ui,
    rect: Rect,
    s: f32,
    id: Id,
    value: Option<u8>,
    start: u8,
    set: impl Fn(Option<u8>),
) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let note = value.unwrap_or(start);
    let mut shown = value;

    if response.double_clicked() {
        set(None);
        shown = None;
    } else {
        // Drag: keep an unrounded position so slow drags still move, one semitone per few pixels.
        if response.drag_started() {
            ui.memory_mut(|m| m.data.insert_temp(id, note as f32));
        }
        if response.dragged() {
            let position: f32 = ui.memory(|m| m.data.get_temp(id)).unwrap_or(note as f32);
            let position =
                (position - response.drag_delta().y / (NOTE_DRAG_PIXELS * s)).clamp(0.0, 127.0);
            ui.memory_mut(|m| m.data.insert_temp(id, position));
            shown = Some(position.round() as u8);
            set(shown);
        }
        if response.drag_stopped() {
            ui.memory_mut(|m| m.data.remove::<f32>(id));
        }

        // Mouse wheel: one semitone per notch (from "–": the start note itself).
        if response.hovered() && !response.dragged() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            let step = |up: bool| match value {
                None => note,
                Some(n) if up => n.saturating_add(1).min(127),
                Some(n) => n.saturating_sub(1),
            };
            if scroll != 0.0 {
                shown = Some(step(scroll > 0.0));
                set(shown);
            }
        }
    }

    let fill = if response.hovered() || response.dragged() {
        BUTTON_HOVER
    } else {
        BUTTON_OFF
    };
    let painter = ui.painter();
    painter.rect_filled(rect, corner_radius(s), fill);
    let (text, color) = match shown {
        Some(note) => (note_name(note), TEXT),
        None => ("–".to_owned(), crate::theme::DIM_TEXT),
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        color,
    );
    response
}

/// `hits` short vertical lines centred in the cell.
fn paint_ratchet_ticks(ui: &egui::Ui, cell: Rect, s: f32, hits: u8, color: Color32) {
    let height = cell.height() * RATCHET_TICK_HEIGHT;
    let (tick_w, tick_gap) = (RATCHET_TICK_WIDTH * s, RATCHET_TICK_GAP * s);
    let total_width = hits as f32 * tick_w + (hits as f32 - 1.0) * tick_gap;
    let left = cell.center().x - total_width / 2.0;
    let top = cell.center().y - height / 2.0;
    for i in 0..hits {
        let x = left + i as f32 * (tick_w + tick_gap);
        let tick = Rect::from_min_size(Pos2::new(x, top), Vec2::new(tick_w, height));
        ui.painter().rect_filled(tick, CornerRadius::same(1), color);
    }
}

fn label(ui: &egui::Ui, x: f32, center_y: f32, s: f32, text: &str) {
    ui.painter().text(
        Pos2::new(x, center_y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(FONT_SIZE * s),
        TEXT,
    );
}

/// Small square M/S/V button. Returns true when clicked.
/// A row's ▶ button: a click plays the row's note once. Lit while it sounds. Returns the click.
fn preview_button(ui: &egui::Ui, s: f32, row: usize, rect: Rect, sounding: bool) -> bool {
    let clicked = ui
        .interact(rect, Id::new(("preview", row)), Sense::click())
        .clicked();
    let (fill, mark) = if sounding {
        (PREVIEW_ON, BACKGROUND)
    } else {
        (BUTTON_OFF, TEXT)
    };
    ui.painter().rect_filled(rect, corner_radius(s), fill);
    let size = rect.height().min(rect.width()) * PREVIEW_MARK;
    paint_play_triangle(
        ui,
        Rect::from_center_size(rect.center(), Vec2::splat(size)),
        mark,
    );
    clicked
}

/// A ▶ in `rect` (drawn rather than a glyph: Open Sans has none), its centre of mass in the
/// middle.
fn paint_play_triangle(ui: &egui::Ui, rect: Rect, color: Color32) {
    let h = rect.height();
    let w = h * 0.87;
    let left = rect.center().x - w / 3.0;
    let points = vec![
        Pos2::new(left, rect.center().y - h / 2.0),
        Pos2::new(left + w, rect.center().y),
        Pos2::new(left, rect.center().y + h / 2.0),
    ];
    ui.painter()
        .add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

fn toggle_button(
    ui: &egui::Ui,
    s: f32,
    id: impl std::hash::Hash,
    rect: Rect,
    text: &str,
    active: bool,
    active_fill: Color32,
) -> bool {
    let clicked = ui.interact(rect, Id::new(id), Sense::click()).clicked();
    let (fill, text_color) = if active {
        (active_fill, BACKGROUND)
    } else {
        (BUTTON_OFF, TEXT)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, corner_radius(s), fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        text_color,
    );
    clicked
}

fn draw_controls(
    ui: &mut egui::Ui,
    area: Rect,
    s: f32,
    params: &DrumanyParams,
    setter: &ParamSetter,
) {
    // Ten equal columns sized from the window: timing, velocity and note length (six), then
    // randomness (four).
    const COLUMNS: usize = 10;
    const FIRST_GROUP: usize = 6;
    let column_w = (area.width() - KNOB_GROUP_GAP * s) / COLUMNS as f32;
    let cell = |column: usize| {
        let group_gap = if column >= FIRST_GROUP {
            KNOB_GROUP_GAP * s
        } else {
            0.0
        };
        Rect::from_min_size(
            Pos2::new(
                area.left() + column as f32 * column_w + group_gap,
                area.top(),
            ),
            Vec2::new(column_w, area.height()),
        )
    };

    // Help tips: what each knob does and how knobs are used.
    for i in 0..COLUMNS {
        let tip = format!("{}\n\n{}", t().knob_tips[i], t().knob_use);
        crate::help::tip_at(ui, cell(i), ("knob", i), tip);
    }
    knob(ui, cell(0), s, "Length", &params.length, setter);
    knob(ui, cell(1), s, "Rate", &params.rate, setter);
    knob(ui, cell(2), s, "Velocity", &params.velocity_normal, setter);
    knob(ui, cell(3), s, "Accent", &params.velocity_accent, setter);
    knob(ui, cell(4), s, "Swing", &params.swing, setter);
    knob(ui, cell(5), s, "Gate", &params.gate, setter);
    knob(ui, cell(6), s, "Humanize", &params.humanize, setter);
    knob(ui, cell(7), s, "Drift", &params.drift, setter);
    knob(ui, cell(8), s, "Chaos", &params.chaos, setter);
    knob(ui, cell(9), s, "Seed", &params.seed, setter);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi_import::gm_name;
    use crate::pattern::DEFAULT_NAMES;

    fn text_width(ctx: &egui::Context, text: &str) -> f32 {
        ctx.fonts(|fonts| {
            fonts
                .layout_no_wrap(text.into(), FontId::proportional(FONT_SIZE), TEXT)
                .size()
                .x
        })
    }

    /// Renders the editor to `target/preview/` (PPM): start size, start size with a velocity lane
    /// open, the smallest size, and the smallest size with the import panel open; in English,
    /// and the first and last two in Swedish (`-sv`). For looking at, not checking: run with
    /// `--ignored`.
    /// The Undo and Redo arrows, 8 times their size at the start size: usable (top) and dimmed
    /// (bottom), beside EN / SV at the same scale; then the PATTERN bar at 1:1. In
    /// `target/preview/history-icons.ppm`. Run with `--ignored`.
    #[test]
    #[ignore]
    fn render_history_icons() {
        let scale = 8.0;
        let size = Vec2::new(LANGUAGE_BUTTON_WIDTH, LANGUAGE_BUTTON_HEIGHT) * scale;
        let gap = 4.0 * scale;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/preview");
        std::fs::create_dir_all(&dir).unwrap();
        let (width, height) = (
            (4.0 * size.x + 5.0 * gap) as u32,
            (2.0 * size.y + 3.0 * gap + 60.0) as u32,
        );
        let params = Arc::new(DrumanyParams::default());
        let mut history = History::default();
        crate::preview::render(
            width,
            height,
            visuals(),
            fonts(),
            &dir.join("history-icons.ppm"),
            |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, PANEL);
                for (line, enabled) in [(0.0, true), (1.0, false)] {
                    let y = gap + line * (size.y + gap);
                    for (i, redo) in [(0.0, false), (1.0, true)] {
                        let rect =
                            Rect::from_min_size(Pos2::new(gap + i * (size.x + gap), y), size);
                        crate::widgets::arrow_button(
                            ui,
                            scale,
                            ("big", i as u8, line as u8),
                            rect,
                            redo,
                            enabled,
                        );
                    }
                    for (i, code) in [(2.0, "EN"), (3.0, "SV")] {
                        let rect =
                            Rect::from_min_size(Pos2::new(gap + i * (size.x + gap), y), size);
                        crate::widgets::text_button(
                            ui,
                            scale,
                            ("big-lang", code, line as u8),
                            rect,
                            code,
                            code == "EN",
                            true,
                        );
                    }
                }
                // At 1:1, in the PATTERN bar as in the window.
                let bar = Rect::from_min_size(
                    Pos2::new(0.0, height as f32 - 50.0),
                    Vec2::new(width as f32, TOOLBAR_HEIGHT),
                );
                let mut patterns = PatternBarUi::new(&params.pattern);
                crate::pattern_bar::draw(
                    ui,
                    bar,
                    1.0,
                    &params.pattern,
                    false,
                    &mut patterns,
                    &mut history,
                );
            },
        );
    }

    #[test]
    #[ignore]
    fn render_editor_preview() {
        let params = Arc::new(DrumanyParams::default());
        // Rows of their own length, to see them drift apart: with the playhead on step 5 (the
        // transport running), the rows of 3 and 6 are on their steps 2 and 5.
        params.pattern.slot(0).set_row_length(2, 3);
        params.pattern.slot(0).set_row_length(1, 6);
        // A row the kit has no pad for (red after the match), with a step.
        params.pattern.set_name(6, "Cowbell");
        params.pattern.slot(0).set_step(6, 3, true);
        // Row accents on Snare (steps 4 and 12 are on in A).
        params.pattern.slot(0).set_row_accent(1, 4, true);
        params.pattern.slot(0).set_row_accent(1, 10, true);
        // Kick with an accent note.
        params.pattern.set_accent_note(0, Some(50));
        // B with its own Rate: "16T" in the corner of its button.
        params.pattern.slot(1).set_rate(crate::rate::parse("1/16T"));
        let host = crate::preview::NoHost;
        let setter = ParamSetter::new(&host);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/preview");
        let (min_w, min_h) = (MIN_WIDTH as u32, MIN_HEIGHT as u32);
        for (file, lang, width, height, lane_row, import_open) in [
            ("start.ppm", Lang::En, WIDTH, HEIGHT, None, false),
            ("velocity.ppm", Lang::En, WIDTH, HEIGHT, Some(1), false),
            ("min.ppm", Lang::En, min_w, min_h, None, false),
            ("import.ppm", Lang::En, min_w, min_h, None, true),
            ("start-sv.ppm", Lang::Sv, WIDTH, HEIGHT, None, false),
            ("min-sv.ppm", Lang::Sv, min_w, min_h, None, false),
            ("import-sv.ppm", Lang::Sv, min_w, min_h, None, true),
        ] {
            i18n::set_lang(lang);
            let mut import = ImportUi::default();
            if import_open {
                import.open_for_test(true);
            }
            let mut editor_ui = EditorUi {
                patterns: PatternBarUi::new(&params.pattern),
                lane_row,
                lane_kind: LaneKind::Velocity,
                name_edit: None,
                row_clipboard: None,
                colours_open: false,
                draw_every: 1,
                import,
                library: LibraryUi::default(),
                // The longest message: no reply from Bitwig (start size); a match (smallest).
                pads: PadsUi::preview(lane_row.is_none() && width == WIDTH, &params.pattern),
                paint: None,
                press_modifiers: egui::Modifiers::NONE,
                history: History::default(),
                preview_flash: None,
                velocity_line: None,
                velocity_free: None,
                velocity_lane_rows: VELOCITY_LANE_ROWS,
                columns: Columns::default(),
            };
            crate::preview::render(width, height, visuals(), fonts(), &dir.join(file), |ui| {
                draw_editor(ui, &params, &setter, Some(4), &mut editor_ui)
            });
        }
        // The colours panel at the smallest size, family colours on and an own colour for toms.
        crate::family_colours::set(true);
        crate::family_colours::set_own(
            crate::theme::Family::Tom,
            Some(egui::Color32::from_rgb(0x2a, 0x9d, 0xd8)),
        );
        for (file, lang) in [("colours.ppm", Lang::En), ("colours-sv.ppm", Lang::Sv)] {
            i18n::set_lang(lang);
            let mut import = ImportUi::default();
            import.close_for_test();
            let mut editor_ui = EditorUi {
                patterns: PatternBarUi::new(&params.pattern),
                lane_row: None,
                lane_kind: LaneKind::Velocity,
                name_edit: None,
                row_clipboard: None,
                colours_open: true,
                draw_every: 1,
                import,
                library: LibraryUi::default(),
                pads: PadsUi::default(),
                paint: None,
                press_modifiers: egui::Modifiers::NONE,
                history: History::default(),
                preview_flash: None,
                velocity_line: None,
                velocity_free: None,
                velocity_lane_rows: VELOCITY_LANE_ROWS,
                columns: Columns::default(),
            };
            crate::preview::render(min_w, min_h, visuals(), fonts(), &dir.join(file), |ui| {
                draw_editor(ui, &params, &setter, Some(4), &mut editor_ui)
            });
        }
        crate::family_colours::reset();
        crate::family_colours::set(false);
        // A file dragged over the window: a .mid file, and one that isn't (with the message
        // after the last drop: one that wasn't a .mid file, or the first of several).
        for (file, lang, hovering, last_drop) in [
            ("drop.ppm", Lang::En, "beat.mid", &["/x/loop.wav"][..]),
            ("drop-sv.ppm", Lang::Sv, "beat.mid", &["/x/loop.wav"]),
            (
                "drop-wav.ppm",
                Lang::En,
                "loop.wav",
                &["/x/a.mid", "/x/b.mid", "/x/c.mid"],
            ),
            (
                "drop-wav-sv.ppm",
                Lang::Sv,
                "loop.wav",
                &["/x/a.mid", "/x/b.mid", "/x/c.mid"],
            ),
        ] {
            i18n::set_lang(lang);
            let mut import = ImportUi::default();
            let paths: Vec<std::path::PathBuf> = last_drop.iter().map(Into::into).collect();
            import.open_dropped(&paths);
            import.close_for_test();
            let mut editor_ui = EditorUi {
                patterns: PatternBarUi::new(&params.pattern),
                lane_row: None,
                lane_kind: LaneKind::Velocity,
                name_edit: None,
                row_clipboard: None,
                colours_open: false,
                draw_every: 1,
                import,
                library: LibraryUi::default(),
                pads: PadsUi::default(),
                paint: None,
                press_modifiers: egui::Modifiers::NONE,
                history: History::default(),
                preview_flash: None,
                velocity_line: None,
                velocity_free: None,
                velocity_lane_rows: VELOCITY_LANE_ROWS,
                columns: Columns::default(),
            };
            crate::preview::render_hovering(
                min_w,
                min_h,
                visuals(),
                fonts(),
                &dir.join(file),
                &[hovering],
                |ui| draw_editor(ui, &params, &setter, Some(4), &mut editor_ui),
            );
        }
    }

    /// Every text at the smallest size, in `lang`, with the most shown: MIDI control on (the
    /// MIDI row and "Playing"), a match status with Undo, the import panel open on a file with
    /// every message, "Undo import". Panel titles, labels and the texts in buttons.
    /// `import`: the import panel closed (None), or open, spreading over patterns or not.
    /// What the grid panel shows in a layout test.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Shown {
        Grid,
        /// The grid, with a name being typed for Save that is taken.
        Saving,
        /// The import browser, spread across patterns or not.
        Import(bool),
        Favorites,
        /// The export dialog, with a file that exists or not.
        Export(bool),
        /// The import browser on a file Auto can't place (false) or a Drumany export (true).
        ImportFile(bool),
        /// The grid with the colours panel open.
        Colours,
        /// The grid with the last row's velocity lane open, as high as it may be set.
        Velocity,
        /// The same with its gate lane open.
        Gate,
        /// And with its pan lane.
        Pan,
        /// Synth mode, at its widest scale name, with the last row's gate lane open.
        Synth,
        /// The import browser in synth mode, on a file.
        SynthImport,
        /// The grid with only M, S, Note and L shown, in drum or synth mode (true).
        FewColumns(bool),
    }

    /// Only M, S, Note and L.
    fn few_columns() -> Columns {
        let mut columns = Columns::default();
        for column in Column::ALL {
            columns.set(column, matches!(column, Column::Note | Column::Length));
        }
        columns
    }

    const EVERY_PANEL: [Shown; 17] = [
        Shown::Grid,
        Shown::Saving,
        Shown::FewColumns(false),
        Shown::FewColumns(true),
        Shown::Synth,
        Shown::SynthImport,
        Shown::Velocity,
        Shown::Gate,
        Shown::Pan,
        Shown::Colours,
        Shown::Import(false),
        Shown::Import(true),
        Shown::Favorites,
        Shown::Export(false),
        Shown::Export(true),
        Shown::ImportFile(false),
        Shown::ImportFile(true),
    ];

    fn texts_at_smallest_size(lang: Lang, shown: Shown) -> Vec<crate::widgets::layout::Drawn> {
        i18n::set_lang(lang);
        let params = Arc::new(DrumanyParams::default());
        params.pattern.set_midi_control(true);
        params.pattern.set_play_mode(PlayMode::Free);
        params.pattern.set_running(Running::Own);
        params.pattern.set_tempo(666.66);
        // Its widest Rate, in the stepper and in A's corner.
        params.pattern.slot(0).set_rate(crate::rate::parse("1/32T"));
        if matches!(shown, Shown::SynthImport | Shown::FewColumns(true)) {
            params.pattern.set_synth(true);
        }
        if shown == Shown::Synth {
            params.pattern.set_synth(true);
            params.pattern.set_play_mode(PlayMode::Note);
            // The longest note names (C#-2 … and a sharp on every key) and scale name.
            let widest = crate::synth::Scale::ALL
                .into_iter()
                .max_by(|a, b| {
                    let len = |s: &crate::synth::Scale| t().scales[s.index()].len();
                    len(a).cmp(&len(b))
                })
                .unwrap();
            params.pattern.set_scale(1, widest);
            params.pattern.set_note(0, 1);
        }
        let mut import_ui = ImportUi::default();
        import_ui.open_for_test(matches!(shown, Shown::Import(true)));
        match shown {
            Shown::Import(_) => {}
            Shown::ImportFile(tagged) => import_ui.open_file_for_test(tagged),
            Shown::SynthImport => import_ui.open_file_for_test(false),
            Shown::Grid
            | Shown::Saving
            | Shown::Colours
            | Shown::Velocity
            | Shown::Gate
            | Shown::Pan
            | Shown::Synth
            | Shown::FewColumns(_) => {
                import_ui.close_for_test();
                // The longest status, the tip after a drag out.
                let texts = [t().drag_out_still_plays, t().drag_out_no_pan_still_plays];
                let longest = texts.into_iter().max_by_key(|text| text.chars().count());
                import_ui.set_status(longest.unwrap().to_owned());
            }
            Shown::Favorites => import_ui.open_favorites_for_test(),
            Shown::Export(exists) => {
                import_ui.close_for_test();
                import_ui.export =
                    Some(crate::export_panel::ExportDialog::open_for_test(0, exists));
            }
        }
        let import = import_ui;
        let mut editor_ui = EditorUi {
            patterns: PatternBarUi::new(&params.pattern),
            lane_row: matches!(
                shown,
                Shown::Velocity | Shown::Gate | Shown::Pan | Shown::Synth
            )
            .then_some(NUM_ROWS - 1),
            lane_kind: match shown {
                Shown::Gate | Shown::Synth => LaneKind::Gate,
                Shown::Pan => LaneKind::Pan,
                _ => LaneKind::Velocity,
            },
            name_edit: None,
            row_clipboard: None,
            colours_open: matches!(shown, Shown::Colours),
            draw_every: 1,
            import,
            library: LibraryUi::for_test(&params.pattern, shown == Shown::Saving),
            pads: PadsUi::preview(false, &params.pattern),
            paint: None,
            press_modifiers: egui::Modifiers::NONE,
            history: History::default(),
            preview_flash: None,
            velocity_line: None,
            velocity_free: None,
            velocity_lane_rows: MAX_VELOCITY_LANE_ROWS,
            columns: match shown {
                Shown::FewColumns(_) => few_columns(),
                _ => Columns::default(),
            },
        };
        // Names of 32 characters, too wide: they end in "…" (after the match above).
        params
            .pattern
            .set_name(6, "Hi-Hat Berlin 512 Closed Tight 2");
        params
            .pattern
            .set_name(7, "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW");
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        ctx.set_visuals(visuals());
        let host = crate::preview::NoHost;
        let setter = ParamSetter::new(&host);
        let mut texts = Vec::new();
        // Twice: fonts are ready from the second frame on.
        for _ in 0..2 {
            crate::widgets::layout::take();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(MIN_WIDTH, MIN_HEIGHT),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        draw_editor(ui, &params, &setter, Some(3), &mut editor_ui)
                    });
            });
            texts = crate::widgets::layout::take();
        }
        i18n::set_lang(Lang::En);
        texts
    }

    #[test]
    fn pattern_letters_keep_clear_of_their_rate_label() {
        for rate in 0..crate::rate::RATES as i32 {
            for (width, height) in [(MIN_WIDTH, MIN_HEIGHT), (WIDTH as f32, HEIGHT as f32)] {
                let (ctx, params, mut editor_ui) = empty_editor();
                for p in 0..crate::pattern::NUM_PATTERNS {
                    params.pattern.slot(p).set_rate(Some(rate));
                }
                let host = crate::preview::NoHost;
                let setter = ParamSetter::new(&host);
                let mut drawn = Vec::new();
                // Twice: fonts are ready from the second frame on.
                for _ in 0..2 {
                    crate::pattern_bar::layout::take();
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(width, height),
                        )),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                draw_editor(ui, &params, &setter, None, &mut editor_ui)
                            });
                    });
                    drawn = crate::pattern_bar::layout::take();
                }
                assert_eq!(drawn.len(), crate::pattern::NUM_PATTERNS);
                for (letter, label) in drawn {
                    assert!(
                        letter.right() + 1.5 <= label.left(),
                        "{} at {width}: {letter:?} {label:?}",
                        crate::rate::label(rate)
                    );
                }
            }
        }
    }

    #[test]
    fn the_velocity_lane_is_three_rows_high_and_as_high_as_fits_in_the_smallest_window() {
        let (ctx, params, mut ui) = empty_editor();
        let host = crate::preview::NoHost;
        let setter = ParamSetter::new(&host);
        ui.lane_row = Some(NUM_ROWS - 1);
        let mut layout_at = |width: f32, height: f32, rows: f32| {
            ui.velocity_lane_rows = rows;
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui_| draw_editor(ui_, &params, &setter, None, &mut ui));
                });
            }
            let layout = GRID_LAYOUT.with(|layout| layout.get()).expect("grid drawn");
            let lane = ctx
                .read_response(Id::new(("velocity", NUM_ROWS - 1, 0)))
                .expect("lane drawn")
                .rect;
            (layout, lane)
        };
        // The start size: three rows, and the rows only a little lower.
        let (layout, lane) = layout_at(WIDTH as f32, HEIGHT as f32, VELOCITY_LANE_ROWS);
        assert!((layout.velocity_lane_h / layout.cell_h - 3.0).abs() < 0.01);
        assert!(
            lane.bottom() <= layout.area.bottom() + 0.5,
            "{lane:?} {layout:?}"
        );
        // The smallest window: still three rows (it fits), the rows no lower than allowed.
        let (layout, lane) = layout_at(MIN_WIDTH, MIN_HEIGHT, VELOCITY_LANE_ROWS);
        assert!(
            (layout.velocity_lane_h / layout.cell_h - 3.0).abs() < 0.01,
            "{layout:?}"
        );
        assert!(layout.cell_h >= MIN_ROW_HEIGHT - 0.01, "{layout:?}");
        assert!(lane.bottom() <= layout.area.bottom() + 0.5);
        // Set as high as it goes: in the smallest window only as high as fits.
        let (layout, lane) = layout_at(MIN_WIDTH, MIN_HEIGHT, MAX_VELOCITY_LANE_ROWS);
        assert!((layout.cell_h - MIN_ROW_HEIGHT).abs() < 0.01, "{layout:?}");
        assert!(layout.velocity_lane_h / layout.cell_h < MAX_VELOCITY_LANE_ROWS);
        assert!(lane.bottom() <= layout.area.bottom() + 0.5);
        // Tall and narrow: the rows don't stretch, with or without a lane open.
        let (layout, lane) = layout_at(MIN_WIDTH, 1300.0, VELOCITY_LANE_ROWS);
        let scale = MIN_WIDTH / WIDTH as f32;
        assert!((layout.cell_h - MAX_ROW_HEIGHT * scale).abs() < 0.01);
        assert!((layout.velocity_lane_h / layout.cell_h - 3.0).abs() < 0.01);
        assert!(lane.bottom() < layout.area.bottom());
        // In the start size it has room.
        let (layout, _) = layout_at(WIDTH as f32, HEIGHT as f32, MAX_VELOCITY_LANE_ROWS);
        assert!((layout.velocity_lane_h / layout.cell_h - MAX_VELOCITY_LANE_ROWS).abs() < 0.01);
        assert!(layout.cell_h >= MIN_ROW_HEIGHT);
    }

    #[test]
    fn dragging_the_velocity_lanes_bottom_edge_sets_its_height_without_drawing() {
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let none = egui::Modifiers::NONE;
        click(&ctx, &params, &mut ui, Id::new(("vel", 4)), none, none);
        frame(&ctx, &params, &mut ui, vec![], none);
        let lane_h = |ctx: &egui::Context| {
            ctx.read_response(Id::new(("velocity", 4, 0)))
                .expect("lane drawn")
                .rect
                .height()
        };
        let before = lane_h(&ctx);
        // Down by 40 points: higher.
        press_move_release(
            &ctx,
            &params,
            &mut ui,
            Id::new("velocity-lane-grip"),
            &[Vec2::new(0.0, 20.0), Vec2::new(0.0, 40.0)],
        );
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(
            ui.velocity_lane_rows > VELOCITY_LANE_ROWS,
            "{}",
            ui.velocity_lane_rows
        );
        assert!(
            lane_h(&ctx) > before + 30.0,
            "{} → {}",
            before,
            lane_h(&ctx)
        );
        assert!(
            (0..NUM_STEPS).all(|step| slot.step_velocity(4, step) == 0),
            "the grip doesn't draw"
        );
        // Far up: down to the least height.
        press_move_release(
            &ctx,
            &params,
            &mut ui,
            Id::new("velocity-lane-grip"),
            &[Vec2::new(0.0, -400.0)],
        );
        assert_eq!(ui.velocity_lane_rows, MIN_VELOCITY_LANE_ROWS);
        assert!((0..NUM_STEPS).all(|step| slot.step_velocity(4, step) == 0));
    }

    #[test]
    fn the_power_button_switches_drumany_off_through_the_bypass_parameter() {
        let (ctx, params, mut ui) = empty_editor();
        assert!(!params.bypass.value());
        crate::preview::SET.with(|set| set.borrow_mut().clear());
        let none = egui::Modifiers::NONE;
        click(&ctx, &params, &mut ui, Id::new("power"), none, none);
        let set = crate::preview::SET.with(|set| set.take());
        assert_eq!(set, [("Bypass".to_owned(), 1.0)]);
        use nih_plug::prelude::{Param, ParamFlags};
        assert!(
            params.bypass.flags().contains(ParamFlags::BYPASS),
            "Bitwig's own on/off"
        );
    }

    #[test]
    fn every_text_fits_at_the_smallest_size_in_both_languages() {
        for lang in Lang::ALL {
            for shown in EVERY_PANEL {
                let texts = texts_at_smallest_size(lang, shown);
                assert!(texts.len() > 30, "{lang:?}: only {} texts", texts.len());
                // Each text inside its room (a button, a value box, a label's space).
                for text in &texts {
                    assert!(
                        text.drawn.min.x >= text.room.min.x - 0.5
                            && text.drawn.max.x <= text.room.max.x + 0.5,
                        "{lang:?}: {:?} doesn't fit: {:?} in {:?}",
                        text.text,
                        text.drawn,
                        text.room,
                    );
                }
                // Nothing on top of anything else: buttons, and the text of labels and titles.
                let boxes: Vec<_> = texts
                    .iter()
                    .map(|t| (&t.text, if t.button { t.room } else { t.drawn }))
                    .collect();
                for (i, (a, a_box)) in boxes.iter().enumerate() {
                    for (b, b_box) in &boxes[i + 1..] {
                        let overlap = a_box.intersect(*b_box);
                        assert!(
                            overlap.width() <= 0.5 || overlap.height() <= 0.5,
                            "{lang:?}: {a:?} {a_box:?} and {b:?} {b_box:?} overlap",
                        );
                    }
                }
                // Everything inside the window.
                for (text, rect) in &boxes {
                    assert!(
                        rect.max.x <= MIN_WIDTH + 0.5 && rect.max.y <= MIN_HEIGHT + 0.5,
                        "{lang:?}: {text:?} outside the window: {rect:?}",
                    );
                }
            }
        }
    }

    #[test]
    fn the_font_has_every_letter_of_the_texts() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let font = FontId::proportional(FONT_SIZE);
        let missing = |text: &str| -> Vec<char> {
            ctx.fonts(|fonts| {
                text.chars()
                    .filter(|&c| !c.is_whitespace())
                    // egui uses "?" as its replacement glyph when the font has no "◻", so it
                    // reports "?" itself as missing; Open Sans has it.
                    .filter(|&c| c != '?')
                    .filter(|c| !fonts.has_glyphs(&font, &c.to_string()))
                    .collect()
            })
        };
        for lang in Lang::ALL {
            for shown in EVERY_PANEL {
                for text in texts_at_smallest_size(lang, shown) {
                    assert!(missing(&text.text).is_empty(), "{lang:?}: {:?}", text.text);
                }
            }
        }
    }

    #[test]
    fn open_sans_has_the_special_characters_we_use() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        // Every character of the texts (both languages) and the symbols drawn elsewhere.
        let mut wanted: Vec<char> = include_str!("i18n.rs")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .flat_map(str::chars)
            .chain("–…×½¼åäöÅÄÖ".chars())
            .filter(|c| !c.is_ascii())
            .collect();
        wanted.sort();
        wanted.dedup();
        assert!(wanted.contains(&'ä'), "the texts were read");
        for font in [
            FontId::proportional(FONT_SIZE),
            FontId::new(FONT_SIZE, egui::FontFamily::Name(BOLD.into())),
        ] {
            let missing: Vec<char> = ctx.fonts(|fonts| {
                wanted
                    .iter()
                    .copied()
                    .filter(|c| !fonts.has_glyphs(&font, &c.to_string()))
                    .collect()
            });
            assert!(missing.is_empty(), "{font:?}: {missing:?}");
        }
    }

    #[test]
    fn the_texts_follow_the_language() {
        let both = |lang| {
            let mut texts = Vec::new();
            for shown in EVERY_PANEL {
                texts.extend(texts_at_smallest_size(lang, shown));
            }
            texts
        };
        let (english, swedish) = (both(Lang::En), both(Lang::Sv));
        let has = |texts: &[crate::widgets::layout::Drawn], text: &str| {
            texts.iter().any(|t| t.text == text)
        };
        for text in [
            "PATTERN",
            "GRID",
            "Copy",
            "Get pad names",
            "Colours",
            "Cancel",
            "Favorites",
            "Favorites from every folder",
            "MIDI EXPORT",
            "File name",
            "Pattern A",
            "As the rows",
            "Baked in",
            "Replace",
        ] {
            assert!(has(&english, text) && !has(&swedish, text), "{text}");
        }
        for text in [
            "MÖNSTER",
            "RUTNÄT",
            "Kopiera",
            "Hämta padnamn",
            "Färger",
            "Avbryt",
            "Favoriter",
            "Favoriter från alla mappar",
            "MIDI-EXPORT",
            "Filnamn",
            "Mönster A",
            "Som raderna",
            "Inbakad",
            "Ersätt",
            "Exportera",
        ] {
            assert!(has(&swedish, text) && !has(&english, text), "{text}");
        }
        // The same in both.
        for text in [
            "GROOVE",
            "EN",
            "SV",
            "Gate",
            "Auto-Advance",
            "General MIDI",
            "Export",
            "A–H",
        ] {
            assert!(has(&english, text) && has(&swedish, text), "{text}");
        }
    }

    /// The pictures in `docs/MANUAL.md`, as PPM in `target/manual/` (cropped and turned into PNG
    /// in `docs/images/`): a neutral example beat at the start size with the transport running
    /// (the playhead on step 5), the same with a velocity lane open, and the import panel open.
    /// Also `readme.ppm`, the overview at the top of the README and the manual
    /// (`docs/images/overview.png`, uncropped): see [`render_readme_overview`].
    /// Run with `--ignored`.
    #[test]
    #[ignore]
    fn render_manual_images() {
        i18n::set_lang(Lang::En);
        let params = Arc::new(DrumanyParams::default());
        let pattern = &params.pattern;
        pattern.set_tempo(120.0);
        let names = [
            "Kick",
            "Snare",
            "HH Closed",
            "HH Open",
            "Rim",
            "Clap",
            "Tom Low",
            "Tom High",
            "Crash",
            "Ride",
            "Shaker",
            "Cowbell",
            "",
            "",
            "",
            "",
        ]
        .map(String::from);
        pattern.set_rows(&std::array::from_fn(|row| 36 + row as u8), &names);
        let a = pattern.slot(0);
        a.clear();
        for step in [0, 6, 8, 10] {
            a.set_step(0, step, true);
        }
        for step in [4, 12] {
            a.set_step(1, step, true);
        }
        for step in (0..16).step_by(2) {
            a.set_step(2, step, true);
        }
        a.set_step(3, 14, true);
        a.set_step(2, 14, false);
        a.set_step(4, 15, true);
        a.set_ratchet(1, 12, 1);
        a.set_step(5, 15, true);
        a.set_ratchet(5, 15, 3);
        a.set_step(10, 3, true);
        a.set_step(10, 7, true);
        a.set_step(10, 11, true);
        // Accent lane on the beats; Snare's own accent on its second hit.
        for step in [0, 8] {
            a.set_accent(step, true);
        }
        a.set_row_accent(1, 12, true);
        // A long kick (an 808) and a short one, for the gate lane.
        a.set_step_gate(0, 0, 400);
        a.set_step_gate(0, 6, 150);
        a.set_step_gate(0, 10, 40);
        // Hi-hats from side to side.
        for (step, pan) in [(0, -80), (2, 45), (4, -45), (6, 80), (10, -60), (12, 30)] {
            a.set_step_pan(2, step, pan);
        }
        // Softer hi-hats off the beat.
        for step in [2, 6, 10] {
            a.set_step_velocity(2, step, 70);
        }
        // Shaker: a row of its own length (12 against 16).
        a.set_row_length(10, 12);
        pattern.set_accent_note(1, Some(50));
        // B: a fill at double speed (1/32), in the chain with A.
        pattern.slot(1).set_rate(crate::rate::parse("1/32"));
        pattern.slot(1).set_step(0, 0, true);
        a.set_in_chain(true);
        pattern.slot(1).set_in_chain(true);
        pattern.set_midi_control(true);

        let host = crate::preview::NoHost;
        let setter = ParamSetter::new(&host);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/manual");
        for (file, lane_row, panel) in [
            ("overview.ppm", None, ""),
            ("velocity.ppm", Some(2), ""),
            ("gate.ppm", Some(0), "gate"),
            ("pan.ppm", Some(2), "pan"),
            ("import.ppm", None, "import"),
            ("export.ppm", None, "export"),
            ("favorites.ppm", None, "favorites"),
            ("colours.ppm", None, "colours"),
        ] {
            // The colours panel: family colours on, an own (lighter) blue for cymbals.
            crate::family_colours::set(panel == "colours");
            crate::family_colours::set_own(
                crate::theme::Family::Cymbal,
                (panel == "colours").then(|| egui::Color32::from_rgb(0x3f, 0xb0, 0xe0)),
            );
            let mut import = ImportUi::default();
            if panel == "import" {
                import.open_example_for_test();
            }
            if panel == "favorites" {
                import.open_favorites_example_for_test();
            }
            if panel == "export" {
                import.export = Some(crate::export_panel::ExportDialog::open_example_for_test());
            }
            let mut editor_ui = EditorUi {
                patterns: PatternBarUi::new(pattern),
                lane_row,
                lane_kind: match panel {
                    "gate" => LaneKind::Gate,
                    "pan" => LaneKind::Pan,
                    _ => LaneKind::Velocity,
                },
                name_edit: None,
                row_clipboard: None,
                colours_open: panel == "colours",
                draw_every: 1,
                import,
                library: LibraryUi::example_for_test(pattern),
                pads: PadsUi::default(),
                paint: None,
                press_modifiers: egui::Modifiers::NONE,
                history: History::default(),
                preview_flash: None,
                velocity_line: None,
                velocity_free: None,
                velocity_lane_rows: VELOCITY_LANE_ROWS,
                columns: Columns::default(),
            };
            crate::preview::render(WIDTH, HEIGHT, visuals(), fonts(), &dir.join(file), |ui| {
                draw_editor(ui, &params, &setter, Some(4), &mut editor_ui)
            });
        }
        render_readme_overview(&dir.join("readme.ppm"));
        render_synth(&dir.join("synth.ppm"));
    }

    /// Synth mode for the manual: G minor from G1, a bass line with long and short notes, and its
    /// note length lane open.
    fn render_synth(path: &std::path::Path) {
        let params = Arc::new(DrumanyParams::default());
        let pattern = &params.pattern;
        pattern.set_tempo(120.0);
        pattern.set_synth(true);
        pattern.set_scale(43, crate::synth::Scale::Minor);
        let a = pattern.slot(0);
        a.clear();
        a.set_length(16);
        // (row, step, gate): row 15 is the root G1, row 8 an octave up (G2).
        for (row, step, gate) in [
            (15, 0, 180),
            (15, 3, 40),
            (8, 4, 40),
            (15, 6, 60),
            (13, 8, 150),
            (12, 10, 40),
            (11, 11, 40),
            (10, 12, 200),
            (12, 14, 60),
            (8, 15, 30),
        ] {
            a.set_step(row, step, true);
            a.set_step_gate(row, step, gate);
        }
        a.set_accent(0, true);
        a.set_accent(8, true);
        let host = crate::preview::NoHost;
        let setter = ParamSetter::new(&host);
        let mut editor_ui = EditorUi {
            patterns: PatternBarUi::new(pattern),
            lane_row: Some(15),
            lane_kind: LaneKind::Gate,
            name_edit: None,
            row_clipboard: None,
            colours_open: false,
            draw_every: 1,
            import: ImportUi::default(),
            library: LibraryUi::default(),
            pads: PadsUi::default(),
            paint: None,
            press_modifiers: egui::Modifiers::NONE,
            history: History::default(),
            preview_flash: None,
            velocity_line: None,
            velocity_free: None,
            velocity_lane_rows: VELOCITY_LANE_ROWS,
            columns: Columns::default(),
        };
        crate::preview::render(WIDTH, HEIGHT, visuals(), fonts(), path, |ui| {
            draw_editor(ui, &params, &setter, Some(4), &mut editor_ui)
        });
    }

    /// The overview picture for the README and the top of the manual: family colours on, and a
    /// two-bar groove in which every family plays (kick, snare and clap, hi-hats, toms, crash and
    /// ride, shaker and cowbell), with accents, a row accent, ratchets, a row of its own length and
    /// the hi-hats' velocity lane open (a crescendo). Its own pattern, so the other pictures stay
    /// as they are.
    fn render_readme_overview(path: &std::path::Path) {
        // Note mode with Hold on, so the button shows.
        let params = Arc::new(DrumanyParams {
            hold: nih_plug::prelude::BoolParam::new("Hold", true),
            ..Default::default()
        });
        let pattern = &params.pattern;
        pattern.set_play_mode(PlayMode::Note);
        pattern.set_tempo(120.0);
        let names = [
            "Kick",
            "Snare",
            "HH Closed",
            "HH Open",
            "Rim",
            "Clap",
            "Tom Low",
            "Tom High",
            "Crash",
            "Ride",
            "Shaker",
            "Cowbell",
            "",
            "",
            "",
            "",
        ]
        .map(String::from);
        pattern.set_rows(&std::array::from_fn(|row| 36 + row as u8), &names);
        let a = pattern.slot(0);
        a.clear();
        a.set_length(32);
        let on = |row: usize, steps: &[usize]| {
            for &step in steps {
                a.set_step(row, step, true);
            }
        };
        on(0, &[0, 6, 10, 16, 22, 26]);
        on(1, &[4, 12, 20, 28, 30]);
        let hats: Vec<usize> = (0..32)
            .step_by(2)
            .filter(|s| ![14, 30].contains(s))
            .collect();
        on(2, &hats);
        on(3, &[14, 30]);
        on(4, &[7, 23]);
        on(5, &[12, 28]);
        on(6, &[27, 29]);
        on(7, &[24, 25]);
        on(8, &[0]);
        on(9, &[17, 19, 21]);
        on(10, &[1, 3, 5, 7, 9, 11]);
        on(11, &[10, 26]);
        // A snare roll at the end, the clap doubled, the shaker on 12 against 16.
        a.set_ratchet(1, 30, 3);
        a.set_ratchet(5, 28, 2);
        a.set_row_length(10, 12);
        // Accents on the beats, and the snare's own on its last backbeat.
        for step in [0, 8, 16, 24] {
            a.set_accent(step, true);
        }
        a.set_row_accent(1, 28, true);
        // B–D aren't empty either: a few steps each, so their buttons aren't dimmed.
        for p in 1..4 {
            let slot = pattern.slot(p);
            slot.clear();
            for step in [0, 4, 8, 12] {
                slot.set_step(0, step + p % 2 * 2, true);
            }
            slot.set_step(1, 4, true);
            slot.set_step(1, 12, true);
        }
        // The hi-hats swell over the two bars.
        for (i, &step) in hats.iter().enumerate() {
            a.set_step_velocity(2, step, 40 + (i * 80 / (hats.len() - 1)) as u8);
        }

        crate::family_colours::set(true);
        crate::family_colours::set_own(crate::theme::Family::Cymbal, None);
        let host = crate::preview::NoHost;
        let setter = ParamSetter::new(&host);
        let mut editor_ui = EditorUi {
            patterns: PatternBarUi::new(pattern),
            lane_row: Some(2),
            lane_kind: LaneKind::Velocity,
            name_edit: None,
            row_clipboard: None,
            colours_open: false,
            draw_every: 1,
            import: ImportUi::default(),
            library: LibraryUi::example_for_test(pattern),
            pads: PadsUi::default(),
            paint: None,
            press_modifiers: egui::Modifiers::NONE,
            history: History::default(),
            preview_flash: None,
            velocity_line: None,
            velocity_free: None,
            velocity_lane_rows: VELOCITY_LANE_ROWS,
            columns: Columns::default(),
        };
        crate::preview::render(WIDTH, HEIGHT, visuals(), fonts(), path, |ui| {
            draw_editor(ui, &params, &setter, Some(4), &mut editor_ui)
        });
        crate::family_colours::set(false);
    }

    /// One editor frame at the start size with these input events and live modifiers.
    fn frame(
        ctx: &egui::Context,
        params: &Arc<DrumanyParams>,
        editor_ui: &mut EditorUi,
        events: Vec<egui::Event>,
        modifiers: egui::Modifiers,
    ) {
        let host = crate::preview::NoHost;
        let setter = ParamSetter::new(&host);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(WIDTH as f32, HEIGHT as f32),
            )),
            events,
            modifiers,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    draw_editor(ui, params, &setter, Some(3), editor_ui)
                });
        });
    }

    /// A frame at `time` seconds with the pointer at `pos` (moved there when `moved`).
    fn frame_at(
        ctx: &egui::Context,
        params: &Arc<DrumanyParams>,
        editor_ui: &mut EditorUi,
        pos: Pos2,
        moved: bool,
        time: f64,
    ) {
        let host = crate::preview::NoHost;
        let setter = ParamSetter::new(&host);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(WIDTH as f32, HEIGHT as f32),
            )),
            events: if moved {
                vec![egui::Event::PointerMoved(pos)]
            } else {
                vec![]
            },
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    draw_editor(ui, params, &setter, Some(3), editor_ui)
                });
        });
    }

    #[test]
    fn help_tips_wait_a_while_and_the_question_mark_turns_them_off() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let none = egui::Modifiers::NONE;
        assert!(crate::help::on(), "on by default");
        crate::help::take_shown();
        // Resting on a step: nothing at first, the grid's help after 0.8 s.
        let step = cell(&ctx, Lane::Row(1), 5);
        frame_at(&ctx, &params, &mut ui, step, true, 10.0);
        frame_at(&ctx, &params, &mut ui, step, false, 10.5);
        assert!(
            crate::help::take_shown().is_empty(),
            "not after half a second"
        );
        frame_at(&ctx, &params, &mut ui, step, false, 10.9);
        assert_eq!(
            crate::help::take_shown().last().map(String::as_str),
            Some(t().grid_tooltip)
        );

        // "?" turns them off, and on again.
        click(&ctx, &params, &mut ui, Id::new("help-tips"), none, none);
        assert!(!crate::help::on());
        crate::help::take_shown();
        frame_at(&ctx, &params, &mut ui, step, true, 20.0);
        frame_at(&ctx, &params, &mut ui, step, false, 22.0);
        assert!(crate::help::take_shown().is_empty());
        click(&ctx, &params, &mut ui, Id::new("help-tips"), none, none);
        assert!(crate::help::on());
    }

    /// Click `id`'s centre: press with `press` held, release with `release` held (live state too).
    fn click(
        ctx: &egui::Context,
        params: &Arc<DrumanyParams>,
        editor_ui: &mut EditorUi,
        id: Id,
        press: egui::Modifiers,
        release: egui::Modifiers,
    ) {
        let pos = ctx.read_response(id).expect("widget drawn").rect.center();
        let button = |pressed, modifiers| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let events = vec![egui::Event::PointerMoved(pos), button(true, press)];
        frame(ctx, params, editor_ui, events, press);
        frame(
            ctx,
            params,
            editor_ui,
            vec![button(false, release)],
            release,
        );
        frame(ctx, params, editor_ui, vec![], release);
    }

    /// A press on `id`'s centre, moves by each offset in turn (one frame each), then a release.
    fn press_move_release(
        ctx: &egui::Context,
        params: &Arc<DrumanyParams>,
        editor_ui: &mut EditorUi,
        id: Id,
        moves: &[Vec2],
    ) {
        let none = egui::Modifiers::NONE;
        let start = ctx.read_response(id).expect("widget drawn").rect.center();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: none,
        };
        let events = vec![egui::Event::PointerMoved(start), button(start, true)];
        frame(ctx, params, editor_ui, events, none);
        let mut pos = start;
        for offset in moves {
            pos = start + *offset;
            frame(
                ctx,
                params,
                editor_ui,
                vec![egui::Event::PointerMoved(pos)],
                none,
            );
        }
        frame(ctx, params, editor_ui, vec![button(pos, false)], none);
        frame(ctx, params, editor_ui, vec![], none);
    }

    #[test]
    fn a_pattern_button_dragged_past_the_click_distance_drags_its_midi_file() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        crate::drag_out::take_started();
        let file = |name: &str| crate::drag_out::folder().join(name);
        let c = Id::new(("pattern", 2));

        // A little movement: still a click, which shows C.
        press_move_release(&ctx, &params, &mut ui, c, &[Vec2::new(3.0, 2.0)]);
        assert!(crate::drag_out::take_started().is_empty());
        assert_eq!(ui.patterns.shown, 2);

        // Further: one drag of "Drumany D.mid", however far it goes on; no click.
        let d = Id::new(("pattern", 3));
        let moves = [3.0, 8.0, 40.0, 300.0].map(|x| Vec2::new(x, 0.0));
        press_move_release(&ctx, &params, &mut ui, d, &moves);
        assert_eq!(crate::drag_out::take_started(), [file("Drumany D.mid")]);
        assert!(file("Drumany D.mid").is_file());
        assert_eq!(ui.patterns.shown, 2, "a drag doesn't show D");

        let status = |ui: &EditorUi| ui.import.chosen_for_test().1;
        let en = i18n::t();
        assert_eq!(status(&ui).as_deref(), Some(en.drag_out_still_plays));

        // The handle: A–H in one file.
        let moves = [Vec2::new(0.0, 20.0)];
        press_move_release(&ctx, &params, &mut ui, Id::new("drag-all"), &moves);
        assert_eq!(crate::drag_out::take_started(), [file("Drumany A–H.mid")]);
        assert_eq!(status(&ui).as_deref(), Some(en.drag_out_still_plays));

        // With pan on a step that plays, the status line says the clip has none.
        let slot = params.pattern.slot(3);
        slot.set_step_pan(0, 0, 50);
        press_move_release(&ctx, &params, &mut ui, d, &[Vec2::new(20.0, 0.0)]);
        assert_eq!(status(&ui).as_deref(), Some(en.drag_out_still_plays));
        slot.set_step(0, 0, true);
        press_move_release(&ctx, &params, &mut ui, d, &[Vec2::new(20.0, 0.0)]);
        assert_eq!(status(&ui).as_deref(), Some(en.drag_out_no_pan_still_plays));
        crate::drag_out::take_started();

        // A plain click again: only a click.
        let none = egui::Modifiers::NONE;
        click(&ctx, &params, &mut ui, Id::new(("pattern", 5)), none, none);
        assert!(crate::drag_out::take_started().is_empty());
        assert_eq!(ui.patterns.shown, 5);
        let _ = std::fs::remove_dir_all(crate::drag_out::folder());
    }

    #[test]
    fn number_boxes_drag_scroll_and_take_a_typed_value() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let none = egui::Modifiers::NONE;
        let shift = egui::Modifiers::SHIFT;
        let value = |id: &str| {
            ctx.read_response(Id::new((id, "value")))
                .unwrap()
                .rect
                .center()
        };
        let length = value("pattern-length");
        slot.set_length(16);
        frame(&ctx, &params, &mut ui, vec![], none);
        let steps = ui.history.len().0;

        // Drag up 21 px in 3 px moves: about 3 steps, one step in the history.
        let up: Vec<Pos2> = (0..=7)
            .map(|i| length - Vec2::new(0.0, 3.0 * i as f32))
            .collect();
        drag(&ctx, &params, &mut ui, &up, none, 1);
        assert_eq!(slot.length(), 19);
        assert_eq!(ui.history.len().0, steps + 1);
        assert_eq!(ui.history.undo_label(), Some("Length A"));
        // With Shift the same drag goes down only one step.
        let down: Vec<Pos2> = (0..=7)
            .map(|i| length + Vec2::new(0.0, 3.0 * i as f32))
            .collect();
        drag(&ctx, &params, &mut ui, &down, shift, 1);
        assert_eq!(slot.length(), 18);

        // The wheel, as before.
        let wheel = |delta: f32| {
            vec![
                egui::Event::PointerMoved(length),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: Vec2::new(0.0, delta),
                    modifiers: none,
                },
            ]
        };
        frame(&ctx, &params, &mut ui, wheel(1.0), none);
        assert_eq!(slot.length(), 19);

        // Double-click and type: Enter keeps it, clamped to the range.
        let type_in = |ui: &mut EditorUi, id: &str, text: &str, key: egui::Key| {
            let id = Id::new((id, "value"));
            // Clear of the last double-click (frames are 1/60 s apart).
            for _ in 0..30 {
                frame(&ctx, &params, ui, vec![], none);
            }
            click(&ctx, &params, ui, id, none, none);
            click(&ctx, &params, ui, id, none, none);
            let events = vec![
                egui::Event::Text(text.into()),
                egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: none,
                },
            ];
            frame(&ctx, &params, ui, events, none);
            frame(&ctx, &params, ui, vec![], none);
        };
        type_in(&mut ui, "pattern-length", "12", egui::Key::Enter);
        assert_eq!(slot.length(), 12);
        type_in(&mut ui, "pattern-length", "99", egui::Key::Enter);
        assert_eq!(slot.length(), NUM_STEPS);
        // Esc drops it.
        type_in(&mut ui, "pattern-length", "5", egui::Key::Escape);
        assert_eq!(slot.length(), NUM_STEPS);
        // Something it can't read changes nothing.
        type_in(&mut ui, "pattern-bars", "lots", egui::Key::Enter);
        assert_eq!(slot.bars(), 4);
        type_in(&mut ui, "pattern-bars", "8", egui::Key::Enter);
        assert_eq!(slot.bars(), 8);
        type_in(&mut ui, "pattern-rate", "1/8T", egui::Key::Enter);
        assert_eq!(slot.rate().map(crate::rate::label), Some("1/8T"));
        type_in(&mut ui, "pattern-rate", "32", egui::Key::Enter);
        assert_eq!(slot.rate().map(crate::rate::label), Some("1/32"));
        type_in(&mut ui, "pattern-rate", "follow", egui::Key::Enter);
        assert_eq!(slot.rate(), None);
        type_in(&mut ui, "midi-base-note", "C1", egui::Key::Enter);
        assert_eq!(params.pattern.midi_base_note(), 36);
        // A typed value is one step in the history too.
        assert_eq!(ui.history.undo_label(), Some("Rate A"));
    }

    #[test]
    fn the_tempo_is_shown_and_a_new_one_redraws_the_window() {
        assert_eq!(tempo_text(None), "– BPM");
        assert_eq!(tempo_text(Some(120.0)), "120.00 BPM");
        assert_eq!(tempo_text(Some(87.654)), "87.65 BPM");

        // Whether a frame (with nothing else going on) asks for another one at once.
        let ctx = egui::Context::default();
        let pattern = Pattern::default();
        let redraws = || {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                redraw_on_change(ctx, &pattern, false)
            });
            output.viewport_output[&egui::ViewportId::ROOT]
                .repaint_delay
                .is_zero()
        };
        for _ in 0..4 {
            redraws();
        }
        assert!(!redraws());
        pattern.set_tempo(121.0);
        assert!(redraws());
        for _ in 0..3 {
            redraws();
        }
        assert!(!redraws());
        pattern.set_running(Running::Own);
        assert!(redraws());
    }

    #[test]
    fn the_play_mode_buttons_and_run() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let pattern = &params.pattern;
        let none = egui::Modifiers::NONE;
        let run = Id::new("run");
        let set = || crate::preview::SET.with(|set| std::mem::take(&mut *set.borrow_mut()));
        assert!(ctx.read_response(run).is_none(), "no Run in Transport");
        click(
            &ctx,
            &params,
            &mut ui,
            Id::new(("play-mode", "free")),
            none,
            none,
        );
        assert_eq!(pattern.play_mode(), PlayMode::Free);
        frame(&ctx, &params, &mut ui, vec![], none);

        set();
        click(&ctx, &params, &mut ui, run, none, none);
        assert_eq!(set(), [("Run".to_owned(), 1.0)]);
        assert!(pattern.take_run());
        // Running: the same button stops.
        pattern.set_running(Running::Own);
        frame(&ctx, &params, &mut ui, vec![], none);
        click(&ctx, &params, &mut ui, run, none, none);
        assert!(!pattern.take_run());
        // While Bitwig plays it does nothing.
        pattern.set_running(Running::Host);
        frame(&ctx, &params, &mut ui, vec![], none);
        set();
        click(&ctx, &params, &mut ui, run, none, none);
        assert!(set().is_empty() && !pattern.take_run());

        // Note has Hold instead.
        let hold = Id::new("hold");
        assert!(ctx.read_response(hold).is_none(), "no Hold in Free");
        click(
            &ctx,
            &params,
            &mut ui,
            Id::new(("play-mode", "note")),
            none,
            none,
        );
        assert_eq!(pattern.play_mode(), PlayMode::Note);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(ctx.read_response(run).is_none(), "no Run in Note");
        set();
        click(&ctx, &params, &mut ui, hold, none, none);
        assert_eq!(set(), [("Hold".to_owned(), 1.0)]);
        // Sync only in synth mode.
        let sync = Id::new("note-sync");
        assert!(ctx.read_response(sync).is_none(), "no Sync for drums");
        pattern.set_synth(true);
        frame(&ctx, &params, &mut ui, vec![], none);
        for on in [true, false] {
            click(&ctx, &params, &mut ui, sync, none, none);
            assert_eq!(pattern.note_sync(), on);
        }
        pattern.set_synth(false);
        frame(&ctx, &params, &mut ui, vec![], none);
        click(
            &ctx,
            &params,
            &mut ui,
            Id::new(("play-mode", "transport")),
            none,
            none,
        );
        assert_eq!(pattern.play_mode(), PlayMode::Transport);
    }

    #[test]
    fn the_reset_button_and_the_reset_note_box() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let pattern = &params.pattern;
        let none = egui::Modifiers::NONE;
        assert!(!pattern.take_reset());
        click(&ctx, &params, &mut ui, Id::new("reset"), none, none);
        assert!(pattern.take_reset());
        assert!(!pattern.take_reset());

        // Off, then + gives the first note after the control notes; − steps over them.
        let plus = Id::new(("midi-reset-note", "+"));
        let minus = Id::new(("midi-reset-note", "-"));
        assert_eq!(pattern.reset_note(), None);
        click(&ctx, &params, &mut ui, plus, none, none);
        assert_eq!(pattern.reset_note(), Some(8));
        click(&ctx, &params, &mut ui, plus, none, none);
        assert_eq!(pattern.reset_note(), Some(9));
        click(&ctx, &params, &mut ui, minus, none, none);
        click(&ctx, &params, &mut ui, minus, none, none);
        assert_eq!(pattern.reset_note(), None);
        pattern.set_midi_base_note(36);
        click(&ctx, &params, &mut ui, plus, none, none);
        assert_eq!(pattern.reset_note(), Some(44));
        click(&ctx, &params, &mut ui, minus, none, none);
        assert_eq!(pattern.reset_note(), Some(35));
        click(&ctx, &params, &mut ui, plus, none, none);
        assert_eq!(pattern.reset_note(), Some(44));
    }

    #[test]
    fn the_channel_box_scrolls_drags_and_resets_and_each_change_is_a_step() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let pattern = &params.pattern;
        let none = egui::Modifiers::NONE;
        let id = Id::new(("channel", 1));
        let center = ctx.read_response(id).expect("Ch drawn").rect.center();
        // The wheel: up one.
        let wheel = vec![
            egui::Event::PointerMoved(center),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: Vec2::new(0.0, 1.0),
                modifiers: none,
            },
        ];
        frame(&ctx, &params, &mut ui, wheel, none);
        frame(&ctx, &params, &mut ui, vec![egui::Event::PointerGone], none);
        assert_eq!(pattern.channel(1), 1);
        assert_eq!(ui.history.undo_label(), Some("Ch: Snare"));
        // Dragging far up: channel 16 at most, one step.
        let steps = ui.history.len().0;
        let up: Vec<Pos2> = (0..40)
            .map(|i| center - Vec2::new(0.0, 8.0 * i as f32))
            .collect();
        drag(&ctx, &params, &mut ui, &up, none, 4);
        assert_eq!(pattern.channel(1), MAX_CHANNEL);
        assert_eq!(ui.history.len().0, steps + 1);
        // Double-click: back to 1.
        for _ in 0..30 {
            frame(&ctx, &params, &mut ui, vec![], none);
        }
        click(&ctx, &params, &mut ui, id, none, none);
        click(&ctx, &params, &mut ui, id, none, none);
        assert_eq!(pattern.channel(1), 0);
        // Undo goes back to 16.
        ui.history.undo(pattern);
        assert_eq!(pattern.channel(1), MAX_CHANNEL);
    }

    /// One frame in which `files` are dropped on the window.
    fn drop_files(
        ctx: &egui::Context,
        params: &Arc<DrumanyParams>,
        editor_ui: &mut EditorUi,
        files: &[std::path::PathBuf],
    ) {
        let host = crate::preview::NoHost;
        let setter = ParamSetter::new(&host);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(WIDTH as f32, HEIGHT as f32),
            )),
            dropped_files: files
                .iter()
                .map(|path| egui::DroppedFile {
                    path: Some(path.clone()),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    draw_editor(ui, params, &setter, Some(3), editor_ui)
                });
        });
    }

    #[test]
    fn a_dropped_mid_file_opens_in_the_import_panel_and_imports_as_one_undo_step() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let none = egui::Modifiers::NONE;
        let midi = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/midi");
        let beat = midi.join("gm-1bar.mid");

        // Something else first: only a message, the grid stays.
        drop_files(&ctx, &params, &mut ui, &[midi.join("loop.wav")]);
        assert!(!ui.import.is_open());
        assert_eq!(
            ui.import.chosen_for_test(),
            (
                None,
                Some("Not a .mid file, nothing imported: loop.wav".into())
            )
        );

        // Three files: the first opens, chosen, in its folder; the others are left out.
        drop_files(
            &ctx,
            &params,
            &mut ui,
            &[beat.clone(), midi.join("waltz-3-4.mid"), midi.join("a.wav")],
        );
        assert!(ui.import.is_open());
        assert_eq!(
            ui.import.chosen_for_test(),
            (
                Some(beat.clone()),
                Some("Took the first file; 2 others were ignored".into())
            )
        );
        assert_eq!(crate::config::last_import_dir(), Some(midi.clone()));

        // "Import", as after choosing it in the panel: one Undo step.
        let before = crate::history::Snapshot::of(&params.pattern);
        frame(&ctx, &params, &mut ui, vec![], none);
        click(&ctx, &params, &mut ui, Id::new("import-go"), none, none);
        assert!(!ui.import.is_open());
        assert_ne!(
            crate::history::Snapshot::of(&params.pattern),
            before,
            "imported"
        );
        assert_eq!(ui.history.undo_label(), Some("Import gm-1bar.mid"));
        ui.history.undo(&params.pattern);
        assert_eq!(crate::history::Snapshot::of(&params.pattern), before);

        // A single .mid file: no message about others.
        drop_files(&ctx, &params, &mut ui, std::slice::from_ref(&beat));
        assert_eq!(ui.import.chosen_for_test(), (Some(beat), None));
    }

    #[test]
    fn row_menu_actions_are_one_undo_step_each_on_the_shown_pattern() {
        use crate::history::FrameInput;
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let pattern = &params.pattern;
        ui.patterns.shown = 1;
        let slot = pattern.slot(1);
        slot.clear();
        slot.set_step(0, 4, true);
        slot.set_step_velocity(0, 4, 77);
        let mut history = crate::history::History::default();
        let mut run = |action: RowAction, row: usize, clipboard: &mut Option<_>| {
            history.begin(pattern);
            row_action(pattern, 1, row, action, clipboard);
            history.end(pattern, FrameInput::default());
        };
        let mut clipboard = None;

        // Copy changes nothing; Paste puts the steps in row 2.
        run(RowAction::Copy, 0, &mut clipboard);
        run(RowAction::Paste, 2, &mut clipboard);
        assert!(slot.is_on(2, 4) && slot.step_velocity(2, 4) == 77);
        assert!(
            pattern.slot(0).row_steps(2) != slot.row_steps(2),
            "only the shown pattern"
        );
        // Move: rows 2 and 5 trade; Clear empties row 0.
        run(RowAction::MoveTo(5), 2, &mut clipboard);
        assert!(slot.is_on(5, 4) && !slot.is_on(2, 4));
        run(RowAction::Clear, 0, &mut clipboard);
        assert_eq!(slot.row_steps(0), 0);

        assert_eq!(history.len(), (3, 0), "Copy isn't a change");
        let names = pattern.names();
        assert_eq!(
            history.undo_label(),
            Some(format!("Clear row: {}", names[0]).as_str())
        );
        history.undo(pattern);
        assert_eq!(
            history.undo_label(),
            Some(format!("Move steps: {}, {}", names[2], names[5]).as_str())
        );
        history.undo(pattern);
        assert!(slot.is_on(2, 4) && !slot.is_on(5, 4));
        history.undo(pattern);
        assert_eq!(slot.row_steps(2), 0);

        // A right-click on a name opens the menu.
        let name = ctx
            .read_response(Id::new(("name", 3)))
            .unwrap()
            .rect
            .center();
        let right = |pressed| egui::Event::PointerButton {
            pos: name,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let none = egui::Modifiers::NONE;
        frame(
            &ctx,
            &params,
            &mut ui,
            vec![egui::Event::PointerMoved(name), right(true)],
            none,
        );
        frame(&ctx, &params, &mut ui, vec![right(false)], none);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert_eq!(ROW_MENU_SHOWN.take(), Some(3), "the row menu is open");
    }

    #[test]
    fn the_column_headings_and_the_columns_button_open_the_menu_and_hidden_columns_give_the_steps_room(
    ) {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let none = egui::Modifiers::NONE;
        let left = |ctx: &egui::Context, id: Id| ctx.read_response(id).map(|r| r.rect.left());
        let step_left = left(&ctx, Id::new(("step", 0, 0))).unwrap();

        // Right-click on the headings.
        crate::columns::MENU_SHOWN.set(false);
        let at = ctx
            .read_response(Id::new("column-headings"))
            .unwrap()
            .rect
            .center();
        let right = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: none,
        };
        let moved = egui::Event::PointerMoved(at);
        frame(&ctx, &params, &mut ui, vec![moved, right(true)], none);
        frame(&ctx, &params, &mut ui, vec![right(false)], none);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(
            crate::columns::MENU_SHOWN.take(),
            "the menu from the headings"
        );
        let esc = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: none,
        };
        frame(&ctx, &params, &mut ui, vec![esc.clone()], none);
        frame(&ctx, &params, &mut ui, vec![], none);
        crate::columns::MENU_SHOWN.set(false);

        // The Columns button.
        click(
            &ctx,
            &params,
            &mut ui,
            Id::new("columns-button"),
            none,
            none,
        );
        assert!(crate::columns::MENU_SHOWN.take(), "the menu from Columns");
        frame(&ctx, &params, &mut ui, vec![esc], none);
        crate::columns::MENU_SHOWN.set(false);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(!crate::columns::MENU_SHOWN.take(), "Esc closes it");

        // Hiding V closes an open velocity lane; the steps start further left.
        ui.lane_row = Some(0);
        ui.lane_kind = LaneKind::Velocity;
        let mut columns = ui.columns;
        for column in [Column::Velocity, Column::Channel, Column::Mute] {
            columns.set(column, false);
        }
        set_columns(&mut ui, columns);
        assert_eq!(ui.lane_row, None);
        frame(&ctx, &params, &mut ui, vec![], none);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(left(&ctx, Id::new(("vel", 0))).is_none());
        assert!(left(&ctx, Id::new(("mute", 0))).is_some(), "M stays");
        let wider = left(&ctx, Id::new(("step", 0, 0))).unwrap();
        assert!(wider < step_left - 40.0, "{wider} {step_left}");

        // Synth mode: the narrower name column moves the steps further.
        params.pattern.set_synth(true);
        frame(&ctx, &params, &mut ui, vec![], none);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(left(&ctx, Id::new(("step", 0, 0))).unwrap() < wider - 60.0);
    }

    #[test]
    fn colours_opens_a_panel_that_turns_family_colours_on_and_closes_with_esc_or_outside() {
        let (ctx, params, mut ui) = empty_editor();
        let none = egui::Modifiers::NONE;
        let id = |name: &str| Id::new(name);
        assert!(!crate::family_colours::on(), "off by default");
        click(&ctx, &params, &mut ui, id("family-colours"), none, none);
        assert!(ui.colours_open, "Colours opens the panel");
        assert!(
            !crate::family_colours::on(),
            "and changes nothing by itself"
        );
        // On and off in the panel. Clicks there land on the panel, never on a step under it.
        let slot = params.pattern.slot(0);
        let before = slot.snapshot();
        click(&ctx, &params, &mut ui, id("colours-steps"), none, none);
        assert!(crate::family_colours::on() && ui.colours_open);
        click(&ctx, &params, &mut ui, id("colours-steps"), none, none);
        assert!(!crate::family_colours::on());
        click(&ctx, &params, &mut ui, id("colours-reset"), none, none);
        assert_eq!(slot.snapshot(), before, "no step under the panel changed");

        // Esc closes it, Colours opens it again, a press outside closes it.
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: none,
        };
        frame(&ctx, &params, &mut ui, vec![key(egui::Key::Escape)], none);
        assert!(!ui.colours_open);
        click(&ctx, &params, &mut ui, id("family-colours"), none, none);
        assert!(ui.colours_open);
        let outside = Pos2::new(20.0, HEIGHT as f32 - 20.0);
        let press = egui::Event::PointerButton {
            pos: outside,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: none,
        };
        frame(
            &ctx,
            &params,
            &mut ui,
            vec![egui::Event::PointerMoved(outside), press],
            none,
        );
        assert!(!ui.colours_open);
        // And Colours closes it too.
        click(&ctx, &params, &mut ui, id("family-colours"), none, none);
        click(&ctx, &params, &mut ui, id("family-colours"), none, none);
        assert!(!ui.colours_open);
    }

    #[test]
    fn a_swatch_opens_a_picker_and_esc_closes_the_picker_before_the_panel() {
        use crate::theme::Family;
        let (ctx, params, mut ui) = empty_editor();
        let none = egui::Modifiers::NONE;
        ui.colours_open = true;
        // An egui Area takes the pointer from its second frame on.
        frame(&ctx, &params, &mut ui, vec![], none);
        frame(&ctx, &params, &mut ui, vec![], none);
        let swatch = crate::colours_panel::swatch_id(Family::Tom);
        click(&ctx, &params, &mut ui, swatch, none, none);
        let picker = swatch.with("picker");
        assert!(ctx.memory(|mem| mem.is_popup_open(picker)));
        // The picker lies over the steps: a press in it is the picker's, and no step under it
        // changes. Presses a little apart along its bottom edge, so some land on a step's cell.
        frame(&ctx, &params, &mut ui, vec![], none);
        let area = ctx
            .memory(|mem| mem.area_rect(picker))
            .expect("picker shown");
        let slot = params.pattern.slot(0);
        let before = slot.snapshot();
        for k in 0..4 {
            let inside = area.left_bottom() + Vec2::new(3.0 + 7.0 * k as f32, -3.0);
            let button = |pressed| egui::Event::PointerButton {
                pos: inside,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: none,
            };
            frame(
                &ctx,
                &params,
                &mut ui,
                vec![egui::Event::PointerMoved(inside), button(true)],
                none,
            );
            frame(&ctx, &params, &mut ui, vec![button(false)], none);
        }
        assert_eq!(slot.snapshot(), before);
        assert!(ctx.memory(|mem| mem.is_popup_open(picker)));
        let esc = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: none,
        };
        frame(&ctx, &params, &mut ui, vec![esc.clone()], none);
        assert!(!ctx.memory(|mem| mem.is_popup_open(picker)));
        assert!(ui.colours_open, "the first Esc only closes the picker");
        frame(&ctx, &params, &mut ui, vec![esc], none);
        assert!(!ui.colours_open);
    }

    #[test]
    fn a_click_toggles_a_step_and_shift_click_ends_the_row_there() {
        let params = Arc::new(DrumanyParams::default());
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let mut editor_ui = EditorUi {
            patterns: PatternBarUi::new(&params.pattern),
            lane_row: None,
            lane_kind: LaneKind::Velocity,
            name_edit: None,
            row_clipboard: None,
            colours_open: false,
            draw_every: 1,
            import: ImportUi::default(),
            library: LibraryUi::default(),
            pads: PadsUi::default(),
            paint: None,
            press_modifiers: egui::Modifiers::NONE,
            history: History::default(),
            preview_flash: None,
            velocity_line: None,
            velocity_free: None,
            velocity_lane_rows: VELOCITY_LANE_ROWS,
            columns: Columns::default(),
        };
        frame(&ctx, &params, &mut editor_ui, vec![], egui::Modifiers::NONE);
        let slot = params.pattern.slot(0);
        let step = |row: usize, step: usize| Id::new(("step", row, step));
        let none = egui::Modifiers::NONE;
        // On X11, baseview reports the left button as Alt on release (and Alt may stick when
        // the window manager takes the key). A plain click still toggles the step.
        let alt = egui::Modifiers::ALT;
        assert!(!slot.is_on(0, 1));
        click(&ctx, &params, &mut editor_ui, step(0, 1), none, alt);
        assert!(slot.is_on(0, 1));
        assert_eq!(slot.row_length(0), 0);
        click(&ctx, &params, &mut editor_ui, step(0, 1), alt, alt);
        assert!(!slot.is_on(0, 1));
        assert_eq!(slot.row_length(0), 0);

        // Shift + click: row 2 ends on step 5 (length 6); the step itself is left alone.
        let shift = egui::Modifiers::SHIFT;
        let was_on = slot.is_on(2, 5);
        click(&ctx, &params, &mut editor_ui, step(2, 5), shift, shift);
        assert_eq!((slot.row_length(2), slot.is_on(2, 5)), (6, was_on));
        // Shift let go before the release still counts: it was held when the click began.
        click(&ctx, &params, &mut editor_ui, step(2, 3), shift, none);
        assert_eq!(slot.row_length(2), 4);
        // And after it, plain clicks toggle again, on that row and the others.
        click(&ctx, &params, &mut editor_ui, step(2, 1), none, none);
        assert!(slot.is_on(2, 1));
        click(&ctx, &params, &mut editor_ui, step(5, 9), none, alt);
        assert!(slot.is_on(5, 9));
        assert_eq!(slot.row_length(5), 0);
    }

    /// An editor on a fresh plugin with pattern A empty, after one frame.
    fn empty_editor() -> (egui::Context, Arc<DrumanyParams>, EditorUi) {
        let params = Arc::new(DrumanyParams::default());
        params.pattern.slot(0).clear();
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let mut editor_ui = EditorUi {
            patterns: PatternBarUi::new(&params.pattern),
            lane_row: None,
            lane_kind: LaneKind::Velocity,
            name_edit: None,
            row_clipboard: None,
            colours_open: false,
            draw_every: 1,
            import: ImportUi::default(),
            library: LibraryUi::default(),
            pads: PadsUi::default(),
            paint: None,
            press_modifiers: egui::Modifiers::NONE,
            history: History::default(),
            preview_flash: None,
            velocity_line: None,
            velocity_free: None,
            velocity_lane_rows: VELOCITY_LANE_ROWS,
            columns: Columns::default(),
        };
        frame(&ctx, &params, &mut editor_ui, vec![], egui::Modifiers::NONE);
        (ctx, params, editor_ui)
    }

    fn cell(ctx: &egui::Context, lane: Lane, step: usize) -> Pos2 {
        let id = match lane {
            Lane::Accent => Id::new(("accent", step)),
            Lane::Row(row) => Id::new(("step", row, step)),
        };
        ctx.read_response(id).expect("cell drawn").rect.center()
    }

    /// Press at the first point, move through the others (`per_frame` moves a frame; the pointer
    /// jumps straight from point to point), release.
    fn drag(
        ctx: &egui::Context,
        params: &Arc<DrumanyParams>,
        editor_ui: &mut EditorUi,
        points: &[Pos2],
        modifiers: egui::Modifiers,
        per_frame: usize,
    ) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let first = points[0];
        frame(
            ctx,
            params,
            editor_ui,
            vec![egui::Event::PointerMoved(first), button(first, true)],
            modifiers,
        );
        for chunk in points[1..].chunks(per_frame) {
            let moves = chunk
                .iter()
                .map(|&p| egui::Event::PointerMoved(p))
                .collect();
            frame(ctx, params, editor_ui, moves, modifiers);
        }
        let last = *points.last().unwrap();
        frame(ctx, params, editor_ui, vec![button(last, false)], modifiers);
        frame(ctx, params, editor_ui, vec![], egui::Modifiers::NONE);
    }

    fn on_steps(slot: &Slot, row: usize) -> Vec<usize> {
        (0..NUM_STEPS)
            .filter(|&step| slot.is_on(row, step))
            .collect()
    }

    #[test]
    fn dragging_draws_from_an_off_step_and_erases_from_an_on_step() {
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let none = egui::Modifiers::NONE;
        let row = |step| cell(&ctx, Lane::Row(4), step);
        // Draw steps 1–6, one cell per frame.
        let points: Vec<Pos2> = (1..=6).map(row).collect();
        drag(&ctx, &params, &mut ui, &points, none, 1);
        assert_eq!(on_steps(slot, 4), [1, 2, 3, 4, 5, 6]);
        // From an on step: erase 3–5, back and forth; each step changes once, so 4 stays off.
        let points = [row(3), row(5), row(3), row(4)];
        drag(&ctx, &params, &mut ui, &points, none, 1);
        assert_eq!(on_steps(slot, 4), [1, 2, 6]);
        // Drawing over a step that is already on leaves it on.
        drag(&ctx, &params, &mut ui, &[row(0), row(2)], none, 1);
        assert_eq!(on_steps(slot, 4), [0, 1, 2, 6]);
    }

    #[test]
    fn a_fast_drag_skips_no_step_and_a_drag_goes_across_rows() {
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let none = egui::Modifiers::NONE;
        // From step 0 to step 31 in a single move.
        drag(
            &ctx,
            &params,
            &mut ui,
            &[cell(&ctx, Lane::Row(1), 0), cell(&ctx, Lane::Row(1), 31)],
            none,
            1,
        );
        assert_eq!(on_steps(slot, 1), (0..32).collect::<Vec<_>>());
        // Down step 7 from row 3 to row 12 in one move: every row in between.
        drag(
            &ctx,
            &params,
            &mut ui,
            &[cell(&ctx, Lane::Row(3), 7), cell(&ctx, Lane::Row(12), 7)],
            none,
            1,
        );
        for row in 3..=12 {
            assert_eq!(on_steps(slot, row), [7], "row {row}");
        }
        // Several moves in one frame.
        let points: Vec<Pos2> = [0, 9, 3, 15].map(|s| cell(&ctx, Lane::Row(14), s)).to_vec();
        drag(&ctx, &params, &mut ui, &points, none, 3);
        assert_eq!(on_steps(slot, 14), (0..16).collect::<Vec<_>>());
    }

    #[test]
    fn dragging_on_the_accent_lane_draws_accents_and_leaves_the_rows() {
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let points = [
            cell(&ctx, Lane::Accent, 2),
            cell(&ctx, Lane::Accent, 5),
            // Down into the drum rows: they stay as they are.
            cell(&ctx, Lane::Row(2), 5),
        ];
        drag(&ctx, &params, &mut ui, &points, egui::Modifiers::NONE, 1);
        let accents: Vec<usize> = (0..NUM_STEPS).filter(|&s| slot.is_accent(s)).collect();
        assert_eq!(accents, [2, 3, 4, 5]);
        assert!((0..NUM_ROWS).all(|row| slot.row_steps(row) == 0));
        // And a drag started on a row leaves the accent lane alone.
        let points = [cell(&ctx, Lane::Row(0), 9), cell(&ctx, Lane::Accent, 9)];
        drag(&ctx, &params, &mut ui, &points, egui::Modifiers::NONE, 1);
        assert!(!slot.is_accent(9) && slot.is_on(0, 9));
    }

    #[test]
    fn draw_2_lights_every_2nd_step_from_the_drag_start_and_erasing_takes_them_all() {
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let none = egui::Modifiers::NONE;
        assert_eq!(ui.draw_every, 1, "every step by default");
        click(
            &ctx,
            &params,
            &mut ui,
            Id::new(("draw-every", 2)),
            none,
            none,
        );
        assert_eq!(ui.draw_every, 2);
        // From step 3 to 9 and back to 1: 3, 5, 7, 9 and (backwards from 3) 1.
        let mut points: Vec<Pos2> = (3..=9).map(|step| cell(&ctx, Lane::Row(1), step)).collect();
        points.extend((1..=8).rev().map(|step| cell(&ctx, Lane::Row(1), step)));
        drag(&ctx, &params, &mut ui, &points, none, 1);
        assert_eq!(on_steps(slot, 1), [1, 3, 5, 7, 9]);
        // Across rows: the same columns, counted from where it started.
        let points = [
            cell(&ctx, Lane::Row(2), 4),
            cell(&ctx, Lane::Row(2), 6),
            cell(&ctx, Lane::Row(3), 7),
        ];
        drag(&ctx, &params, &mut ui, &points, none, 1);
        assert_eq!(on_steps(slot, 2), [4, 6]);
        assert_eq!(on_steps(slot, 3), [] as [usize; 0]);
        // Ctrl-drag: row accents on every 2nd step too (on steps that are on).
        let points: Vec<Pos2> = (1..=5).map(|step| cell(&ctx, Lane::Row(1), step)).collect();
        drag(&ctx, &params, &mut ui, &points, egui::Modifiers::COMMAND, 1);
        let accented: Vec<usize> = (0..NUM_STEPS)
            .filter(|&s| slot.is_row_accent(1, s))
            .collect();
        assert_eq!(accented, [1, 3, 5]);
        // Erasing (started on a lit step) takes every step it passes.
        let points: Vec<Pos2> = (1..=9).map(|step| cell(&ctx, Lane::Row(1), step)).collect();
        drag(&ctx, &params, &mut ui, &points, none, 1);
        assert_eq!(on_steps(slot, 1), [] as [usize; 0]);
        // The accent lane draws every 2nd too.
        let points: Vec<Pos2> = (0..=4).map(|step| cell(&ctx, Lane::Accent, step)).collect();
        drag(&ctx, &params, &mut ui, &points, none, 1);
        let accents: Vec<usize> = (0..NUM_STEPS).filter(|&s| slot.is_accent(s)).collect();
        assert_eq!(accents, [0, 2, 4]);
    }

    #[test]
    fn a_rows_play_button_asks_for_its_note_without_changing_anything() {
        let (ctx, params, mut ui) = empty_editor();
        let none = egui::Modifiers::NONE;
        params.pattern.set_muted(3, true);
        let before = crate::history::Snapshot::of(&params.pattern);
        params.pattern.take_previews();
        click(&ctx, &params, &mut ui, Id::new(("preview", 3)), none, none);
        assert_eq!(
            params.pattern.take_previews(),
            1 << 3,
            "row 3, muted or not"
        );
        assert_eq!(params.pattern.take_previews(), 0, "taken once");
        assert_eq!(
            ui.preview_flash.map(|(row, _)| row),
            Some(3),
            "lit while it sounds"
        );
        assert_eq!(crate::history::Snapshot::of(&params.pattern), before);
        assert_eq!(ui.history.undo_label(), None, "no Undo step");
    }

    #[test]
    fn velocity_line_steps_follow_the_line_between_the_nearest_columns() {
        // A lane 127 points high, so y and velocity are 127 apart; columns every 10 points.
        let lane = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(320.0, 127.0));
        let centers: [f32; NUM_STEPS] = std::array::from_fn(|step| 5.0 + 10.0 * step as f32);
        let up = velocity_line_steps(lane, &centers, Pos2::new(5.0, 117.0), Pos2::new(95.0, 27.0));
        let expected: Vec<(usize, u8)> = (0..10).map(|k| (k, 10 + 10 * k as u8)).collect();
        assert_eq!(up, expected);
        // Drawn right to left: the same steps.
        let down =
            velocity_line_steps(lane, &centers, Pos2::new(95.0, 27.0), Pos2::new(5.0, 117.0));
        assert_eq!(down, expected);
        // Ends between centres: the end columns take the ends' heights; outside the lane, 1–127.
        let short = velocity_line_steps(
            lane,
            &centers,
            Pos2::new(13.0, 200.0),
            Pos2::new(27.0, -50.0),
        );
        assert_eq!(short, [(1, 1), (2, 127)]);
        // Not moved: just that step.
        let dot = velocity_line_steps(lane, &centers, Pos2::new(44.0, 63.5), Pos2::new(44.0, 63.5));
        assert_eq!(dot, [(4, 64)]);
    }

    #[test]
    fn ctrl_drag_in_the_velocity_lane_draws_a_straight_line_set_on_release_as_one_undo_step() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let none = egui::Modifiers::NONE;
        click(&ctx, &params, &mut ui, Id::new(("vel", 2)), none, none);
        assert_eq!(ui.lane_row, Some(2));
        // The lane settles in the frame after it opens.
        frame(&ctx, &params, &mut ui, vec![], none);
        let settled = ctx.read_response(Id::new(("velocity", 2, 0))).unwrap().rect;
        frame(&ctx, &params, &mut ui, vec![], none);
        assert_eq!(
            ctx.read_response(Id::new(("velocity", 2, 0))).unwrap().rect,
            settled
        );
        let bar = |step: usize| {
            ctx.read_response(Id::new(("velocity", 2, step)))
                .expect("velocity bar drawn")
                .rect
        };
        let at = |step: usize, velocity: f32| {
            let rect = bar(step);
            Pos2::new(
                rect.center().x,
                rect.bottom() - rect.height() * velocity / 127.0,
            )
        };
        let ctrl = egui::Modifiers::COMMAND;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: ctrl,
        };
        let (start, end) = (at(4, 20.0), at(12, 120.0));
        frame(
            &ctx,
            &params,
            &mut ui,
            vec![egui::Event::PointerMoved(start), button(start, true)],
            ctrl,
        );
        frame(
            &ctx,
            &params,
            &mut ui,
            vec![egui::Event::PointerMoved(at(8, 100.0))],
            ctrl,
        );
        frame(
            &ctx,
            &params,
            &mut ui,
            vec![egui::Event::PointerMoved(end)],
            ctrl,
        );
        assert!(ui.velocity_line.is_some(), "shown while dragging");
        assert!(
            (0..NUM_STEPS).all(|step| slot.step_velocity(2, step) == 0),
            "nothing set before the release"
        );
        frame(&ctx, &params, &mut ui, vec![button(end, false)], ctrl);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(ui.velocity_line.is_none());
        let set: Vec<(usize, u8)> = (0..NUM_STEPS)
            .filter(|&step| slot.step_velocity(2, step) != 0)
            .map(|step| (step, slot.step_velocity(2, step)))
            .collect();
        assert_eq!(set.first().map(|&(step, _)| step), Some(4));
        assert_eq!(set.last().map(|&(step, _)| step), Some(12));
        assert_eq!(set.len(), 9);
        assert!(
            set[0].1.abs_diff(20) <= 1 && set[8].1.abs_diff(120) <= 1,
            "{set:?}"
        );
        assert!(
            set.windows(2).all(|w| w[1].1 > w[0].1),
            "rising evenly: {set:?}"
        );
        // One Undo step takes the whole line back.
        assert_eq!(ui.history.undo_label(), Some("Velocity A"));
        ui.history.undo(&params.pattern);
        assert!((0..NUM_STEPS).all(|step| slot.step_velocity(2, step) == 0));
    }

    #[test]
    fn synth_mode_switches_with_its_button_fills_the_rows_and_undo_takes_each_step_back() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let pattern = &params.pattern;
        let none = egui::Modifiers::NONE;
        let drums = pattern.notes();
        let steps = pattern.slot(0).snapshot();

        click(&ctx, &params, &mut ui, Id::new(("mode", true)), none, none);
        assert!(pattern.is_synth());
        assert_eq!(pattern.note(NUM_ROWS - 1), crate::synth::DEFAULT_ROOT);
        assert_eq!(pattern.slot(0).snapshot(), steps, "the pattern stays");
        assert_eq!(ui.history.undo_label(), Some(t().undo_mode));
        frame(&ctx, &params, &mut ui, vec![], none);
        // Get pad names and Colours are gone; the scale is there.
        assert!(ctx.read_response(Id::new("pads-names")).is_none());
        assert!(ctx.read_response(Id::new("family-colours")).is_none());

        // Root up, the next scale, an octave up: each one Undo step.
        click(&ctx, &params, &mut ui, Id::new("synth-root-up"), none, none);
        assert_eq!(pattern.note(NUM_ROWS - 1), crate::synth::DEFAULT_ROOT + 1);
        click(
            &ctx,
            &params,
            &mut ui,
            Id::new("synth-scale-up"),
            none,
            none,
        );
        assert_eq!(pattern.synth_scale(), crate::synth::Scale::Minor);
        click(
            &ctx,
            &params,
            &mut ui,
            Id::new("synth-octave-up"),
            none,
            none,
        );
        assert_eq!(pattern.note(NUM_ROWS - 1), crate::synth::DEFAULT_ROOT + 13);
        assert_eq!(ui.history.undo_label(), Some(t().undo_octave));
        ui.history.undo(pattern);
        assert_eq!(pattern.note(NUM_ROWS - 1), crate::synth::DEFAULT_ROOT + 1);
        assert_eq!(ui.history.undo_label(), Some(t().undo_scale));
        ui.history.undo(pattern);
        ui.history.undo(pattern);
        assert_eq!(pattern.note(NUM_ROWS - 1), crate::synth::DEFAULT_ROOT);
        // Undo the switch: drum mode, its own notes.
        ui.history.undo(pattern);
        assert!(!pattern.is_synth());
        assert_eq!(pattern.notes(), drums);

        // Drums again by its button, after Synth: the drum notes back.
        frame(&ctx, &params, &mut ui, vec![], none);
        click(&ctx, &params, &mut ui, Id::new(("mode", true)), none, none);
        click(&ctx, &params, &mut ui, Id::new(("mode", false)), none, none);
        assert!(!pattern.is_synth());
        assert_eq!(pattern.notes(), drums);
    }

    #[test]
    fn gate_values_map_evenly_by_ratio_and_read_as_percents_and_steps() {
        let lane = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
        let y_of = |gate: u16| lane.bottom() - lane.height() * gate_height(gate);
        assert_eq!(gate_at(lane, lane.bottom()), MIN_GATE);
        assert_eq!(gate_at(lane, lane.top()), MAX_GATE);
        for gate in [5, 12, 45, 90, 100, 250, 800] {
            assert_eq!(gate_at(lane, y_of(gate)), gate, "{gate}");
        }
        // Whole percents under a step, tenths of a step over.
        assert_eq!(gate_at(lane, y_of(253)), 250);
        i18n::set_lang(Lang::En);
        assert_eq!(gate_label(45), "45 %");
        assert_eq!(gate_label(100), "1 step");
        assert_eq!(gate_label(250), "2.5 steps");
        assert_eq!(gate_label(800), "8 steps");
        i18n::set_lang(Lang::Sv);
        assert_eq!(gate_label(250), "2,5 steg");
        i18n::set_lang(Lang::En);
    }

    #[test]
    fn pan_values_go_from_left_at_the_bottom_to_right_at_the_top() {
        let lane = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
        for pan in [-100, -40, 0, 6, 100] {
            assert_eq!(
                pan_at(lane, lane.bottom() - lane.height() * pan_height(pan)),
                pan
            );
        }
        // Outside the lane, and close to the middle.
        assert_eq!(pan_at(lane, 500.0), -100);
        assert_eq!(pan_at(lane, -500.0), 100);
        assert_eq!((pan_at(lane, 48.5), pan_at(lane, 51.5)), (0, 0));
        assert_eq!(
            [-100, -7, 0, 7, 100].map(pan_label),
            ["L100", "L7", "C", "R7", "R100"]
        );
    }

    #[test]
    fn p_opens_the_pan_lane_in_place_of_g_and_it_draws_lines_and_resets_like_the_others() {
        i18n::set_lang(Lang::En);
        for synth in [false, true] {
            let (ctx, params, mut ui) = empty_editor();
            params.pattern.set_synth(synth);
            let slot = params.pattern.slot(0);
            let none = egui::Modifiers::NONE;
            for button in ["gate-button", "pan-button"] {
                click(&ctx, &params, &mut ui, Id::new((button, 3)), none, none);
                // (The lane settles a frame after it opens.)
                frame(&ctx, &params, &mut ui, vec![], none);
                frame(&ctx, &params, &mut ui, vec![], none);
            }
            assert_eq!((ui.lane_row, ui.lane_kind), (Some(3), LaneKind::Pan));
            assert!(ctx.read_response(Id::new(("gate", 3, 0))).is_none());
            let at = |step: usize, pan: i8| {
                let rect = ctx
                    .read_response(Id::new(("pan", 3, step)))
                    .expect("pan bar drawn")
                    .rect;
                let y = rect.bottom() - rect.height() * pan_height(pan);
                Pos2::new(rect.center().x, y)
            };
            let near = |step: usize, pan: i8| {
                let got = slot.step_pan(3, step);
                assert!((got - pan).abs() <= 4, "step {step}: {got}, not {pan}");
            };

            // A free drag sets each bar it passes, one Undo step.
            let path = [at(4, -70), at(5, 50), at(6, 90)];
            drag(&ctx, &params, &mut ui, &path, none, 1);
            near(4, -70);
            near(5, 50);
            near(6, 90);
            assert_eq!(ui.history.undo_label(), Some("Pan A"));
            ui.history.undo(&params.pattern);
            assert!((0..NUM_STEPS).all(|step| slot.step_pan(3, step) == 0));

            // Ctrl+drag: a straight line from left to right.
            frame(&ctx, &params, &mut ui, vec![], none);
            let ctrl = egui::Modifiers::COMMAND;
            let path = [at(8, -80), at(10, 80)];
            drag(&ctx, &params, &mut ui, &path, ctrl, 4);
            near(8, -80);
            near(9, 0);
            near(10, 80);

            // A double-click on a bar: back to the middle.
            for _ in 0..30 {
                frame(&ctx, &params, &mut ui, vec![], none);
            }
            let bar = Id::new(("pan", 3, 10));
            click(&ctx, &params, &mut ui, bar, none, none);
            click(&ctx, &params, &mut ui, bar, none, none);
            assert_eq!(slot.step_pan(3, 10), 0);
            assert_ne!(slot.step_pan(3, 8), 0);

            // P again closes it.
            frame(&ctx, &params, &mut ui, vec![], none);
            let button = Id::new(("pan-button", 3));
            click(&ctx, &params, &mut ui, button, none, none);
            assert_eq!(ui.lane_row, None);
        }
    }

    #[test]
    fn g_opens_the_gate_lane_in_place_of_v_and_it_draws_lines_and_resets_like_velocity() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let none = egui::Modifiers::NONE;
        // V, then G on the same row: the gate lane in place of the velocity lane.
        click(&ctx, &params, &mut ui, Id::new(("vel", 3)), none, none);
        // (The lane settles a frame after it opens.)
        frame(&ctx, &params, &mut ui, vec![], none);
        frame(&ctx, &params, &mut ui, vec![], none);
        click(
            &ctx,
            &params,
            &mut ui,
            Id::new(("gate-button", 3)),
            none,
            none,
        );
        assert_eq!((ui.lane_row, ui.lane_kind), (Some(3), LaneKind::Gate));
        frame(&ctx, &params, &mut ui, vec![], none);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(ctx.read_response(Id::new(("gate", 3, 0))).is_some());
        assert!(ctx.read_response(Id::new(("velocity", 3, 0))).is_none());
        let at = |step: usize, gate: u16| {
            let rect = ctx
                .read_response(Id::new(("gate", 3, step)))
                .expect("gate bar drawn")
                .rect;
            Pos2::new(
                rect.center().x,
                rect.bottom() - rect.height() * gate_height(gate),
            )
        };
        let near = |step: usize, gate: u16| {
            let got = slot.step_gate(3, step) as f32;
            assert!(
                (got / gate as f32).ln().abs() < 0.08,
                "step {step}: {got}, not {gate}"
            );
        };

        // A free drag sets each bar it passes, one Undo step.
        drag(
            &ctx,
            &params,
            &mut ui,
            &[at(4, 30), at(5, 200), at(6, 600)],
            none,
            1,
        );
        near(4, 30);
        near(5, 200);
        near(6, 600);
        assert_eq!(slot.step_velocity(3, 5), 0, "the velocities stay");
        assert_eq!(ui.history.undo_label(), Some("Note length A"));
        ui.history.undo(&params.pattern);
        assert!((0..NUM_STEPS).all(|step| slot.step_gate(3, step) == 0));

        // Ctrl+drag: a straight line, set on release.
        frame(&ctx, &params, &mut ui, vec![], none);
        let ctrl = egui::Modifiers::COMMAND;
        drag(&ctx, &params, &mut ui, &[at(8, 10), at(12, 400)], ctrl, 4);
        near(8, 10);
        near(12, 400);
        let line: Vec<u16> = (8..=12).map(|step| slot.step_gate(3, step)).collect();
        assert!(line.windows(2).all(|w| w[1] > w[0]), "rising: {line:?}");
        assert_eq!(slot.step_gate(3, 13), 0);

        // A double-click on a bar: back to the default.
        for _ in 0..30 {
            frame(&ctx, &params, &mut ui, vec![], none);
        }
        let bar = Id::new(("gate", 3, 10));
        click(&ctx, &params, &mut ui, bar, none, none);
        click(&ctx, &params, &mut ui, bar, none, none);
        assert_eq!(slot.step_gate(3, 10), 0);
        assert_ne!(slot.step_gate(3, 11), 0);

        // G again closes it.
        frame(&ctx, &params, &mut ui, vec![], none);
        click(
            &ctx,
            &params,
            &mut ui,
            Id::new(("gate-button", 3)),
            none,
            none,
        );
        assert_eq!(ui.lane_row, None);
    }

    #[test]
    fn a_plain_drag_in_the_velocity_lane_draws_freely_and_skips_no_bar_as_one_undo_step() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let none = egui::Modifiers::NONE;
        click(&ctx, &params, &mut ui, Id::new(("vel", 2)), none, none);
        frame(&ctx, &params, &mut ui, vec![], none);
        let at = |step: usize, velocity: f32| {
            let rect = ctx
                .read_response(Id::new(("velocity", 2, step)))
                .expect("velocity bar drawn")
                .rect;
            Pos2::new(
                rect.center().x,
                rect.bottom() - rect.height() * velocity / 127.0,
            )
        };
        let near = |step: usize, velocity: u8| {
            let got = slot.step_velocity(2, step);
            assert!(
                got.abs_diff(velocity) <= 1,
                "step {step}: {got}, not {velocity}"
            );
        };
        // Bar by bar: each gets the pointer's height, and the first keeps its own.
        drag(
            &ctx,
            &params,
            &mut ui,
            &[at(20, 50.0), at(21, 90.0), at(22, 30.0)],
            none,
            1,
        );
        near(20, 50);
        near(21, 90);
        near(22, 30);
        assert_eq!(ui.history.undo_label(), Some("Velocity A"));
        ui.history.undo(&params.pattern);
        assert!(
            (0..NUM_STEPS).all(|step| slot.step_velocity(2, step) == 0),
            "one step"
        );

        // A fast drag: from step 2 to step 10 in one frame sets every bar between, along the way.
        frame(&ctx, &params, &mut ui, vec![], none);
        drag(
            &ctx,
            &params,
            &mut ui,
            &[at(2, 10.0), at(10, 90.0)],
            none,
            1,
        );
        // Along the pointer's path (the gaps between groups of four make it not quite even).
        near(2, 10);
        near(10, 90);
        let between: Vec<u8> = (2..=10).map(|step| slot.step_velocity(2, step)).collect();
        assert!(
            between.windows(2).all(|w| w[1] > w[0]),
            "rising: {between:?}"
        );
        assert_eq!(slot.step_velocity(2, 1), 0);
        assert_eq!(slot.step_velocity(2, 11), 0);
        assert!(ui.velocity_free.is_none() && ui.velocity_line.is_none());
        ui.history.undo(&params.pattern);
        assert!(
            (0..NUM_STEPS).all(|step| slot.step_velocity(2, step) == 0),
            "one step"
        );
    }

    #[test]
    fn fill_every_nth_replaces_the_row_in_its_length_as_one_undo_step() {
        use crate::history::FrameInput;
        i18n::set_lang(Lang::En);
        let pattern = Pattern::default();
        pattern.set_name(0, "Kick");
        let slot = pattern.slot(2);
        slot.clear();
        slot.set_length(16);
        slot.set_step(0, 1, true);
        slot.set_step_velocity(0, 1, 40);
        let mut history = crate::history::History::default();
        let mut clipboard = None;
        let mut run = |action, row| {
            history.begin(&pattern);
            row_action(&pattern, 2, row, action, &mut clipboard);
            history.end(&pattern, FrameInput::default());
        };
        run(RowAction::Fill(4), 0);
        assert_eq!(on_steps(slot, 0), [0, 4, 8, 12]);
        assert_eq!(
            slot.step_velocity(0, 1),
            0,
            "the old step is gone, velocity and all"
        );
        // A row of its own length: within it.
        slot.set_row_length(5, 7);
        run(RowAction::Fill(3), 5);
        assert_eq!(on_steps(slot, 5), [0, 3, 6]);
        assert_eq!(slot.row_length(5), 7);
        assert_eq!(history.len(), (2, 0));
        assert_eq!(history.undo_label(), Some("Fill every 3rd step: Pad 6"));
        history.undo(&pattern);
        assert_eq!(history.undo_label(), Some("Fill every 4th step: Kick"));
        history.undo(&pattern);
        assert_eq!(on_steps(slot, 0), [1]);
        assert_eq!(slot.step_velocity(0, 1), 40);
        i18n::set_lang(Lang::Sv);
        assert_eq!((t().undo_fill_row)(2, "BD"), "Fyll vart 2:a steg: BD");
        assert_eq!((t().row_fill_every)(8), "8:e steg");
        i18n::set_lang(Lang::En);
        assert_eq!((t().row_fill_every)(2), "2nd step");
    }

    #[test]
    fn a_drag_in_the_grid_is_one_step_and_the_buttons_and_keys_undo_and_redo_it() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let none = egui::Modifiers::NONE;
        let before = history::Snapshot::of(&params.pattern);
        // Draw six steps, one cell a frame: one step in the history.
        let points: Vec<Pos2> = (1..=6).map(|step| cell(&ctx, Lane::Row(4), step)).collect();
        drag(&ctx, &params, &mut ui, &points, none, 1);
        assert_eq!(on_steps(slot, 4), [1, 2, 3, 4, 5, 6]);
        let drawn = history::Snapshot::of(&params.pattern);
        assert_eq!(ui.history.len(), (1, 0));
        assert_eq!(ui.history.undo_label(), Some("Steps A"));

        // The Undo button (its tooltip says what), then Redo.
        click(&ctx, &params, &mut ui, Id::new("history-undo"), none, none);
        assert_eq!(history::Snapshot::of(&params.pattern), before);
        assert_eq!(ui.history.len(), (0, 1), "Undo itself is no new step");
        click(&ctx, &params, &mut ui, Id::new("history-redo"), none, none);
        assert_eq!(history::Snapshot::of(&params.pattern), drawn);

        // Keys: Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y (Cmd on macOS).
        let key = |modifiers| egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let command = egui::Modifiers::COMMAND;
        frame(&ctx, &params, &mut ui, vec![key(command)], command);
        assert_eq!(history::Snapshot::of(&params.pattern), before);
        let shift = command | egui::Modifiers::SHIFT;
        frame(&ctx, &params, &mut ui, vec![key(shift)], shift);
        assert_eq!(history::Snapshot::of(&params.pattern), drawn);
        frame(&ctx, &params, &mut ui, vec![key(command)], command);
        let y = egui::Event::Key {
            key: egui::Key::Y,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: command,
        };
        frame(&ctx, &params, &mut ui, vec![y], command);
        assert_eq!(history::Snapshot::of(&params.pattern), drawn);

        // Undo, then something new: nothing left to redo.
        frame(&ctx, &params, &mut ui, vec![key(command)], command);
        drag(
            &ctx,
            &params,
            &mut ui,
            &[cell(&ctx, Lane::Accent, 3)],
            none,
            1,
        );
        assert_eq!(ui.history.len(), (1, 0));
        assert_eq!(ui.history.undo_label(), Some("Accent A"));
        assert_eq!(ui.history.redo_label(), None);
    }

    #[test]
    fn pattern_buttons_and_row_controls_are_steps_too() {
        i18n::set_lang(Lang::En);
        let (ctx, params, mut ui) = empty_editor();
        let none = egui::Modifiers::NONE;
        let before = history::Snapshot::of(&params.pattern);
        drag(
            &ctx,
            &params,
            &mut ui,
            &[cell(&ctx, Lane::Row(0), 0)],
            none,
            1,
        );
        for (id, label) in [
            ("pattern-copy", None),
            ("pattern-clear", Some("Clear A")),
            ("pattern-paste", Some("Paste A")),
            ("pattern-chain", Some("In chain A")),
        ] {
            let steps = ui.history.len().0;
            click(&ctx, &params, &mut ui, Id::new(id), none, none);
            match label {
                // Copy changes nothing: no step.
                None => assert_eq!(ui.history.len().0, steps, "{id}"),
                Some(label) => assert_eq!(ui.history.undo_label(), Some(label), "{id}"),
            }
        }
        for _ in 0..4 {
            frame(
                &ctx,
                &params,
                &mut ui,
                vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                }],
                egui::Modifiers::COMMAND,
            );
        }
        assert_eq!(history::Snapshot::of(&params.pattern), before);
    }

    #[test]
    fn ctrl_click_and_drag_set_row_accents() {
        let (ctx, params, mut ui) = empty_editor();
        let slot = params.pattern.slot(0);
        let ctrl = egui::Modifiers::COMMAND;
        let none = egui::Modifiers::NONE;
        let at = |step| cell(&ctx, Lane::Row(2), step);
        // Ctrl+click on an off step: on, with its accent.
        drag(&ctx, &params, &mut ui, &[at(4)], ctrl, 1);
        assert!(slot.is_on(2, 4) && slot.is_row_accent(2, 4));
        // Again: the accent goes, the step stays.
        drag(&ctx, &params, &mut ui, &[at(4)], ctrl, 1);
        assert!(slot.is_on(2, 4) && !slot.is_row_accent(2, 4));
        // Ctrl+drag draws accents over steps 4–7, the off ones going on.
        drag(&ctx, &params, &mut ui, &[at(4), at(7)], ctrl, 1);
        assert!((4..=7).all(|s| slot.is_on(2, s) && slot.is_row_accent(2, s)));
        assert!(!slot.is_accent(4), "not the accent lane");
        // Ctrl+drag from an accented step erases accents only.
        drag(&ctx, &params, &mut ui, &[at(6), at(7)], ctrl, 1);
        assert!(slot.is_on(2, 6) && !slot.is_row_accent(2, 6) && slot.is_row_accent(2, 5));
        // A plain click turns a step off, and its accent with it.
        drag(&ctx, &params, &mut ui, &[at(5)], none, 1);
        assert!(!slot.is_on(2, 5) && !slot.is_row_accent(2, 5));
        drag(&ctx, &params, &mut ui, &[at(5)], none, 1);
        assert!(slot.is_on(2, 5) && !slot.is_row_accent(2, 5));
    }

    #[test]
    fn too_long_row_names_end_in_an_ellipsis() {
        for lang in Lang::ALL {
            let texts = texts_at_smallest_size(lang, Shown::Grid);
            let shown: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
            assert!(
                shown
                    .iter()
                    .any(|t| t.starts_with("Hi-Hat Berlin 512") && t.ends_with('…')),
                "{shown:?}"
            );
            assert!(shown
                .iter()
                .any(|t| t.starts_with("WWW") && t.ends_with('…')));
            assert!(shown.contains(&"Crash"), "short names stay whole");
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let font = FontId::proportional(FONT_SIZE);
                assert_eq!(
                    fit_with_ellipsis(ui, "Kick", &font, 100.0),
                    ("Kick".to_owned(), false)
                );
                // No space before the "…".
                let (cut, was_cut) = fit_with_ellipsis(ui, "Snare Center Hard", &font, 60.0);
                assert!(
                    was_cut && cut.ends_with('…') && !cut.ends_with(" …"),
                    "{cut}"
                );
                assert_eq!(fit_with_ellipsis(ui, "Snare", &font, 1.0).0, "…");
            });
        });
    }

    #[test]
    fn row_names_fit_the_name_column() {
        let ctx = egui::Context::default();
        ctx.begin_pass(egui::RawInput::default());
        let room = NAME_WIDTH - NAME_PADDING - FAMILY_STRIP_WIDTH - FAMILY_STRIP_GAP;
        let names = (35..=81)
            .map(gm_name)
            .chain(DEFAULT_NAMES.map(String::from))
            // Ordinary names of up to 20 characters, such as a kit's pads without the kit name.
            .chain(
                [
                    "Snare Rimshot 02",
                    "Kick Sub Layer B",
                    "Hi-Hat Closed Tight",
                    "Hi-Hat Pedal Loose",
                    "Snare Center Hard 2",
                ]
                .map(String::from),
            );
        for name in names {
            let width = text_width(&ctx, &name);
            assert!(width <= room, "{name:?} is {width} px, room for {room}");
        }
    }

    /// Save with a typed name, change the pattern, and load it back from the list, with clicks.
    #[test]
    fn save_a_pattern_and_load_it_from_the_list() {
        let dir = crate::pattern_library::tests::test_folder("clicks");
        let (ctx, params, mut ui) = empty_editor();
        let none = egui::Modifiers::NONE;
        let slot = params.pattern.slot(0);
        slot.set_step(3, 4, true);
        slot.set_ratchet(3, 4, 2);
        let saved = slot.snapshot();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: none,
        };
        let click = |ui: &mut EditorUi, id: &str| click(&ctx, &params, ui, Id::new(id), none, none);

        // Esc saves nothing.
        click(&mut ui, "pattern-save");
        let typed = vec![egui::Event::Text("No".into()), key(egui::Key::Escape)];
        frame(&ctx, &params, &mut ui, typed, none);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(!dir.exists());

        click(&mut ui, "pattern-save");
        let typed = vec![egui::Event::Text("Groove".into()), key(egui::Key::Enter)];
        frame(&ctx, &params, &mut ui, typed, none);
        frame(&ctx, &params, &mut ui, vec![], none);
        assert!(dir.join("Groove.drumany").is_file());
        assert_eq!(slot.snapshot(), saved);
        assert_eq!(ui.history.undo_label(), None, "saving is no change");

        slot.clear();
        slot.set_step(0, 0, true);
        frame(&ctx, &params, &mut ui, vec![], none);
        let changed = slot.snapshot();
        click(&mut ui, "pattern-name");
        assert_eq!(slot.snapshot(), changed);
        let row = Id::new(("pattern-row", "Groove"));
        super::tests::click(&ctx, &params, &mut ui, row, none, none);
        // It plays (see `frame`), so it waits for the bar.
        assert_eq!(slot.snapshot(), changed);
        assert!(params.pattern.land_load(0));
        frame(&ctx, &params, &mut ui, vec![], none);
        assert_eq!(
            slot.snapshot(),
            saved,
            "loaded, and no step under the list changed"
        );
        assert!(!ctx.memory(|mem| mem.any_popup_open()));
        assert_eq!(ui.history.undo_label(), Some("Load Groove"));
        ui.history.undo(&params.pattern);
        assert_eq!(slot.snapshot(), changed);
        ui.history.redo(&params.pattern);
        assert_eq!(slot.snapshot(), saved);

        // ▶ with another pattern shown than the one that plays: at once.
        ui.patterns.shown = 2;
        click(&mut ui, "pattern-next");
        assert_eq!(params.pattern.slot(2).snapshot().steps, saved.steps);
        assert_eq!(params.pattern.waiting_load(), None);
        click(&mut ui, "pattern-previous");
        assert_eq!(params.pattern.slot(2).snapshot().steps, saved.steps);

        // The star beside the name, then the one in the list, which loads nothing and leaves the
        // list open.
        let favorites = crate::config::favorite_patterns;
        click(&mut ui, "pattern-favorite");
        assert_eq!(favorites(), ["Groove"]);
        ui.patterns.shown = 3;
        let empty = params.pattern.slot(3).snapshot();
        click(&mut ui, "pattern-favorite");
        assert_eq!(favorites(), ["Groove"], "none loaded in D");
        click(&mut ui, "pattern-name");
        click(&mut ui, "pattern-only-favorites");
        let star = Id::new(("pattern-row-star", "Groove"));
        super::tests::click(&ctx, &params, &mut ui, star, none, none);
        assert!(favorites().is_empty());
        assert_eq!(params.pattern.slot(3).snapshot(), empty);
        assert!(ctx.memory(|mem| mem.any_popup_open()));
    }

    /// Runs frames of the window's corner, with the pointer in the window at `at` (and pressed or
    /// not) and `place` on the screen. The size asked for in the end.
    fn corner_frames(
        size: (u32, u32),
        frames: &[(Pos2, bool, Option<egui_baseview::ScreenPlace>)],
    ) -> Option<(u32, u32)> {
        let state = EguiState::from_size(size.0, size.1);
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let mut down = false;
        for (i, &(at, pressed, place)) in frames.iter().enumerate() {
            let mut events = vec![egui::Event::PointerMoved(at)];
            if pressed != down {
                events.push(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                down = pressed;
            }
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(size.0 as f32, size.1 as f32),
                )),
                time: Some(i as f64 * 0.05),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui_baseview::set_screen_place(ctx, place);
                window().show(ctx, &state, |_| ());
            });
        }
        state.requested_size()
    }

    fn place(x: f32, y: f32, room: Vec2) -> Option<egui_baseview::ScreenPlace> {
        Some(egui_baseview::ScreenPlace {
            pointer: Pos2::new(x, y),
            room,
        })
    }

    #[test]
    fn the_corner_follows_the_pointer_on_the_screen() {
        let room = Vec2::new(1900.0, 1000.0);
        let corner = Pos2::new(995.0, 695.0);
        // The window moves up under the pointer as it grows: its place in the window says 900
        // more, on the screen it moved 60 right and 40 down.
        let frames = [
            (corner, false, place(500.0, -300.0, room)),
            (corner, true, place(500.0, -300.0, room)),
            (Pos2::new(1055.0, 1600.0), true, place(560.0, -260.0, room)),
        ];
        assert_eq!(corner_frames((1000, 700), &frames), Some((1060, 740)));
        // Never larger than the screen, nor smaller than the smallest size.
        for (by, wanted) in [(3000.0, (1900, 1000)), (-3000.0, (800, 520))] {
            let mut frames = frames;
            frames[2].2 = place(500.0 + by, -300.0 + by, room);
            assert_eq!(corner_frames((1000, 700), &frames), Some(wanted));
        }
        // A press alone changes nothing.
        assert_eq!(corner_frames((1000, 700), &frames[..2]), None);

        // Elsewhere than on macOS it follows the pointer in the window, as before.
        let frames = [
            (corner, false, None),
            (corner, true, None),
            (Pos2::new(1054.0, 734.0), true, None),
        ];
        assert_eq!(corner_frames((1000, 700), &frames), Some((1060, 740)));
    }

    #[test]
    fn a_double_click_on_the_corner_gives_the_start_size_that_fits() {
        let corner = Pos2::new(895.0, 1295.0);
        for (room, wanted) in [
            (None, (WIDTH, HEIGHT)),
            (Some(Vec2::new(1900.0, 1400.0)), (WIDTH, HEIGHT)),
            (Some(Vec2::new(1100.0, 1400.0)), (1100, HEIGHT)),
        ] {
            let place = room.and_then(|room| place(0.0, 0.0, room));
            let frames = [false, true, false, true, false].map(|down| (corner, down, place));
            assert_eq!(corner_frames((900, 1300), &frames[..3]), None);
            assert_eq!(corner_frames((900, 1300), &frames), Some(wanted));
        }
    }

    #[test]
    fn a_window_too_large_for_the_screen_is_made_to_fit() {
        let away = Pos2::new(100.0, 100.0);
        let frames = [(away, false, place(0.0, 0.0, Vec2::new(1440.5, 860.0)))];
        assert_eq!(corner_frames((1240, 2400), &frames), Some((1240, 860)));
        assert_eq!(corner_frames((1240, 800), &frames), None);
        assert_eq!(corner_frames((1240, 2400), &[(away, false, None)]), None);
    }
}
