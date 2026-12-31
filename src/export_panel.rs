//! The MIDI export dialog: opened with "Export" next to "Import", drawn in place of the grid like
//! the import browser. A folder list on the left (click a .mid file to take its name), and on the
//! right the file name, what to export (the shown pattern or A–H), the notes (as the rows or
//! General MIDI) and the swing (straight or baked in). The file itself is made by
//! [`crate::midi_export`].
//!
//! GUI thread only.

use crate::config;
use crate::editor::{corner_radius, BACKGROUND, FONT_SIZE, STEP_OFF, TEXT};
use crate::i18n::t;
use crate::import_panel::{file_name, list_dir, Entry};
use crate::midi_export::{self, Layout, Options, Settings, Which};
use crate::pattern::PATTERN_NAMES;
use crate::theme::{PANEL, WARNING_TEXT};
use crate::widgets::{text_button, DIM_TEXT};
use crate::DrumanyParams;
use nih_plug_egui::egui::{
    self, Align2, Color32, FontId, Id, Key, Pos2, Rect, Sense, UiBuilder, Vec2,
};
use std::path::{Path, PathBuf};

const PANEL_PADDING: f32 = 12.0;
const SIDE_WIDTH: f32 = 320.0;
const LIST_ROW_HEIGHT: f32 = 20.0;
const CONTROL_HEIGHT: f32 = 22.0;
/// The longest file name that can be typed.
const MAX_FILE_NAME_CHARS: usize = 120;

/// The open export dialog.
pub struct ExportDialog {
    dir: PathBuf,
    entries: Vec<Entry>,
    list_error: Option<String>,
    file_name: String,
    /// The name was made by the dialog (not typed), so it follows the choice of patterns.
    default_name: bool,
    all: bool,
    layout: Layout,
    swing: bool,
    /// Why the last try didn't save.
    error: Option<String>,
}

/// What the dialog did this frame.
pub enum Outcome {
    Open,
    Closed,
    /// Saved: the file name, for the status line.
    Exported {
        name: String,
        /// It has pan, which only Drumany reads back.
        pan: bool,
    },
}

impl ExportDialog {
    /// Open in the last export folder (or the last import folder, or home).
    pub fn open(shown: usize) -> Self {
        let dir = config::last_export_dir()
            .or_else(config::last_import_dir)
            .unwrap_or_else(config::home_dir);
        let mut dialog = Self {
            dir: PathBuf::new(),
            entries: Vec::new(),
            list_error: None,
            file_name: String::new(),
            default_name: true,
            all: false,
            layout: Layout::Rows,
            swing: true,
            error: None,
        };
        dialog.name_for(shown);
        dialog.go_to(dir);
        dialog
    }

    /// Tests: open on a made-up folder, without touching the disk.
    #[cfg(test)]
    pub fn open_for_test(shown: usize, file_exists: bool) -> Self {
        // With a file that exists (one of the test MIDI files): "Replace" and its warning.
        let dir = if file_exists {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/midi")
        } else {
            PathBuf::from("/Drums/Exports")
        };
        let mut dialog = Self::open_at(dir, shown);
        dialog.entries = ["Grooves", "a very long name of an older export.mid"]
            .into_iter()
            .map(|name| Entry {
                name: name.into(),
                is_dir: !name.ends_with(".mid"),
            })
            .collect();
        if file_exists {
            dialog.file_name = "gm-1bar.mid".into();
            dialog.default_name = false;
            dialog.all = true;
            dialog.layout = Layout::Gm;
            dialog.error = Some((t().could_not_write_file)(
                "Permission denied (os error 13)",
            ));
        }
        dialog
    }

    /// The manual's picture: a made-up folder with a few earlier exports, pattern A.
    #[cfg(test)]
    pub fn open_example_for_test() -> Self {
        let mut dialog = Self::open_at(PathBuf::from("~/Music/Drum exports"), 0);
        dialog.entries = [
            ("Songs", true),
            ("Drumany A-H.mid", false),
            ("verse groove.mid", false),
        ]
        .into_iter()
        .map(|(name, is_dir)| Entry {
            name: name.into(),
            is_dir,
        })
        .collect();
        dialog.file_name = "chorus groove".into();
        dialog.default_name = false;
        dialog
    }

    #[cfg(test)]
    fn open_at(dir: PathBuf, shown: usize) -> Self {
        let mut dialog = Self {
            dir,
            entries: Vec::new(),
            list_error: None,
            file_name: String::new(),
            default_name: true,
            all: false,
            layout: Layout::Rows,
            swing: true,
            error: None,
        };
        dialog.name_for(shown);
        dialog
    }

    /// "Drumany B.mid" or "Drumany A-H.mid", unless a name was typed.
    fn name_for(&mut self, shown: usize) {
        if self.default_name {
            self.file_name = if self.all {
                "Drumany A-H.mid".to_owned()
            } else {
                format!("Drumany {}.mid", PATTERN_NAMES[shown])
            };
        }
    }

    fn go_to(&mut self, dir: PathBuf) {
        match list_dir(&dir) {
            Ok(entries) => {
                self.entries = entries;
                self.list_error = None;
            }
            Err(error) => {
                self.entries.clear();
                self.list_error = Some(error);
            }
        }
        self.dir = dir;
    }

    /// The file to write: the typed name in the folder, with ".mid" added if it has no MIDI
    /// extension. None for an empty name or one with a folder in it.
    fn target(&self) -> Option<PathBuf> {
        let name = self.file_name.trim();
        if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
            return None;
        }
        let name = if crate::import_panel::is_midi_file(Path::new(name)) {
            name.to_owned()
        } else {
            format!("{name}.mid")
        };
        Some(self.dir.join(name))
    }

    fn options(&self, shown: usize) -> Options {
        Options {
            which: if self.all {
                Which::All
            } else {
                Which::Pattern(shown)
            },
            layout: self.layout,
            swing: self.swing,
        }
    }

    /// Write the file. Returns its name, or keeps the error to show.
    fn export(&mut self, params: &DrumanyParams, shown: usize) -> Option<String> {
        let target = self.target()?;
        let bytes = midi_export::write(&params.pattern, &Settings::of(params), self.options(shown));
        match std::fs::write(&target, bytes) {
            Ok(()) => {
                config::set_last_export_dir(&self.dir);
                Some(file_name(&target))
            }
            Err(e) => {
                self.error = Some((t().could_not_write_file)(&e.to_string()));
                None
            }
        }
    }
}

/// The dialog, drawn in place of the grid.
pub fn draw(
    ui: &mut egui::Ui,
    rect: Rect,
    s: f32,
    params: &DrumanyParams,
    shown: usize,
    dialog: &mut ExportDialog,
) -> Outcome {
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return Outcome::Closed;
    }
    dialog.name_for(shown);
    ui.interact(rect, Id::new("export-panel"), Sense::click());
    ui.painter().rect_filled(rect, corner_radius(s), PANEL);

    let inner = rect.shrink(PANEL_PADDING * s);
    let line_h = LIST_ROW_HEIGHT * s;
    let gap = PANEL_PADDING * s;
    let side = Rect::from_min_max(
        Pos2::new(inner.right() - SIDE_WIDTH * s, inner.top()),
        inner.max,
    );
    let list_column = inner.with_max_x(side.left() - gap);

    // The folder, and its folders and .mid files.
    let header = list_column.with_max_y(list_column.top() + line_h);
    ui.painter().with_clip_rect(header).text(
        Pos2::new(header.left(), header.center().y),
        Align2::LEFT_CENTER,
        dialog.dir.display().to_string(),
        FontId::proportional(FONT_SIZE * s),
        DIM_TEXT,
    );
    let list = list_column.with_min_y(header.bottom() + 4.0 * s);
    ui.painter().rect_filled(list, corner_radius(s), BACKGROUND);
    let mut go_to: Option<PathBuf> = None;
    let mut take_name: Option<String> = None;
    ui.scope_builder(UiBuilder::new().max_rect(list.shrink(2.0 * s)), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let width = ui.available_width();
                let row = |ui: &mut egui::Ui, text: &str, color: Color32| {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(width, line_h), Sense::click());
                    if response.hovered() {
                        ui.painter().rect_filled(rect, corner_radius(s), STEP_OFF);
                    }
                    ui.painter().with_clip_rect(rect).text(
                        Pos2::new(rect.left() + 6.0 * s, rect.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        FontId::proportional(FONT_SIZE * s),
                        color,
                    );
                    response
                };
                if let Some(parent) = dialog.dir.parent() {
                    if row(ui, "..", TEXT).clicked() {
                        go_to = Some(parent.to_path_buf());
                    }
                }
                if let Some(error) = &dialog.list_error {
                    row(ui, error, DIM_TEXT);
                }
                for entry in &dialog.entries {
                    if entry.is_dir {
                        if row(ui, &format!("{}/", entry.name), TEXT).clicked() {
                            go_to = Some(dialog.dir.join(&entry.name));
                        }
                    } else if row(ui, &entry.name, DIM_TEXT).clicked() {
                        take_name = Some(entry.name.clone());
                    }
                }
                if dialog.list_error.is_none() && dialog.entries.is_empty() {
                    row(ui, t().no_files, DIM_TEXT);
                }
            });
    });
    if let Some(dir) = go_to {
        dialog.go_to(dir);
    }
    if let Some(name) = take_name {
        dialog.file_name = name;
        dialog.default_name = false;
        dialog.error = None;
    }

    // Right: the name and the choices.
    let mut y = side.top();
    let label = |ui: &egui::Ui, y: f32, text: &str| {
        let drawn = ui.painter().text(
            Pos2::new(side.left(), y + line_h / 2.0),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(FONT_SIZE * s),
            TEXT,
        );
        let room = Rect::from_min_size(Pos2::new(side.left(), y), Vec2::new(side.width(), line_h));
        crate::widgets::log_text(text, room, drawn, false);
    };
    label(ui, y, t().file_name);
    y += line_h + 2.0 * s;
    let field = Rect::from_min_size(
        Pos2::new(side.left(), y),
        Vec2::new(side.width(), CONTROL_HEIGHT * s),
    );
    let before = dialog.file_name.clone();
    let response = ui.put(
        field,
        egui::TextEdit::singleline(&mut dialog.file_name)
            .id(Id::new("export-file-name"))
            .char_limit(MAX_FILE_NAME_CHARS)
            .font(FontId::proportional(FONT_SIZE * s))
            .text_color(TEXT)
            .background_color(BACKGROUND)
            .margin(Vec2::new(4.0, 2.0) * s),
    );
    if dialog.file_name != before {
        dialog.default_name = false;
        dialog.error = None;
    }
    let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    y += (CONTROL_HEIGHT + 12.0) * s;

    // Two buttons side by side under a label; returns the one clicked.
    let half = (side.width() - 6.0 * s) / 2.0;
    let choice =
        |ui: &egui::Ui, y: &mut f32, title: &str, id: &str, options: [&str; 2], on: usize| {
            label(ui, *y, title);
            *y += line_h + 2.0 * s;
            let mut clicked = None;
            for (i, text) in options.into_iter().enumerate() {
                let rect = Rect::from_min_size(
                    Pos2::new(side.left() + i as f32 * (half + 6.0 * s), *y),
                    Vec2::new(half, CONTROL_HEIGHT * s),
                );
                if text_button(ui, s, (id, i), rect, text, on == i, true) {
                    clicked = Some(i);
                }
            }
            *y += (CONTROL_HEIGHT + 10.0) * s;
            clicked
        };
    let shown_name = (t().export_shown)(PATTERN_NAMES[shown]);
    if let Some(i) = choice(
        ui,
        &mut y,
        t().export_what,
        "export-which",
        [&shown_name, "A–H"],
        dialog.all as usize,
    ) {
        dialog.all = i == 1;
        dialog.name_for(shown);
    }
    let layout = (dialog.layout == Layout::Gm) as usize;
    if let Some(i) = choice(
        ui,
        &mut y,
        t().export_notes,
        "export-notes",
        [t().export_notes_rows, "General MIDI"],
        layout,
    ) {
        dialog.layout = if i == 1 { Layout::Gm } else { Layout::Rows };
    }
    if let Some(i) = choice(
        ui,
        &mut y,
        t().export_swing,
        "export-swing",
        [t().swing_straight, t().swing_baked],
        dialog.swing as usize,
    ) {
        dialog.swing = i == 1;
    }

    // What the file will hold, and anything to know before saving.
    let width = side.width();
    let text_at = |ui: &egui::Ui, y: f32, text: String, color: Color32| {
        let galley = ui
            .painter()
            .layout(text, FontId::proportional(FONT_SIZE * s), color, width);
        let bottom = y + galley.size().y;
        ui.painter()
            .galley(Pos2::new(side.left(), y), galley, color);
        bottom + 4.0 * s
    };
    let settings = Settings::of(params);
    let summary = if dialog.all {
        (t().export_all)(midi_export::bars(&params.pattern, &settings, Which::All))
    } else {
        let rate = params.pattern.slot(shown).effective_rate(settings.rate);
        (t().export_one)(
            PATTERN_NAMES[shown],
            midi_export::bars(&params.pattern, &settings, Which::Pattern(shown)),
            crate::rate::label(rate),
        )
    };
    y = text_at(ui, y, summary, TEXT);
    y = text_at(ui, y, t().export_left_out.into(), DIM_TEXT);
    let target = dialog.target();
    let exists = target.as_ref().is_some_and(|path| path.exists());
    match &target {
        None => y = text_at(ui, y, t().no_file_name.into(), WARNING_TEXT),
        Some(_) if exists => y = text_at(ui, y, t().file_exists.into(), WARNING_TEXT),
        Some(_) => {}
    }
    if let Some(error) = &dialog.error {
        text_at(ui, y, error.clone(), WARNING_TEXT);
    }

    // Export (or Replace) and Cancel at the bottom.
    let button_y = side.bottom() - CONTROL_HEIGHT * s;
    let export_rect = Rect::from_min_size(
        Pos2::new(side.left(), button_y),
        Vec2::new(half, CONTROL_HEIGHT * s),
    );
    let cancel_rect = export_rect.translate(Vec2::new(half + 6.0 * s, 0.0));
    let export_text = if exists {
        t().replace_button
    } else {
        t().export_button
    };
    let can_export = target.is_some();
    if text_button(
        ui,
        s,
        "export-go",
        export_rect,
        export_text,
        false,
        can_export,
    ) || (enter && can_export)
    {
        if let Some(name) = dialog.export(params, shown) {
            let pan = midi_export::has_pan(params, dialog.options(shown).which);
            return Outcome::Exported { name, pan };
        }
    }
    if text_button(ui, s, "export-cancel", cancel_rect, t().cancel, false, true) {
        return Outcome::Closed;
    }
    Outcome::Open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_name_gets_mid_and_never_a_folder() {
        let mut dialog = ExportDialog::open_at(PathBuf::from("/x"), 1);
        assert_eq!(dialog.file_name, "Drumany B.mid");
        assert_eq!(dialog.target(), Some(PathBuf::from("/x/Drumany B.mid")));
        dialog.all = true;
        dialog.name_for(1);
        assert_eq!(dialog.file_name, "Drumany A-H.mid");
        for (typed, target) in [
            ("groove", Some("/x/groove.mid")),
            ("groove.MID", Some("/x/groove.MID")),
            ("song.midi", Some("/x/song.midi")),
            ("v1.2", Some("/x/v1.2.mid")),
            ("  ", None),
            ("../up.mid", None),
            ("a\\b.mid", None),
        ] {
            dialog.file_name = typed.into();
            assert_eq!(dialog.target(), target.map(PathBuf::from), "{typed:?}");
        }
        // A typed name stays when the choice changes.
        dialog.file_name = "mine.mid".into();
        dialog.default_name = false;
        dialog.all = false;
        dialog.name_for(1);
        assert_eq!(dialog.file_name, "mine.mid");
    }

    #[test]
    fn exporting_writes_a_file_that_reads_back() {
        let dir = std::env::temp_dir().join(format!("drumany-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let params = DrumanyParams::default();
        let mut dialog = ExportDialog::open_at(dir.clone(), 0);
        dialog.file_name = "test".into();
        assert_eq!(dialog.export(&params, 0).as_deref(), Some("test.mid"));
        let bytes = std::fs::read(dir.join("test.mid")).unwrap();
        let file = crate::midi_import::read(&bytes).unwrap();
        assert_eq!(file.bars, 1);
        // A folder that isn't there: the error is kept to show.
        let mut missing = ExportDialog::open_at(dir.join("not here"), 0);
        assert_eq!(missing.export(&params, 0), None);
        assert!(missing.error.is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
