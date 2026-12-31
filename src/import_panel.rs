//! The MIDI import browser: an "Import" button above the grid that opens a panel over it with
//! folders and .mid files, a mapping mode (Auto / Bitwig / General MIDI), which bars to take (from
//! bar N, one or two bars) and a preview of what the import will do. An import (with the match to
//! the kit after it) is one step in the editor's Undo history ([`crate::history`]).
//!
//! A .mid file dropped on the window opens the same panel with that file chosen
//! ([`ImportUi::open_dropped`]).
//!
//! Everything here runs on the GUI thread: files are read and parsed here, and the result is
//! written to the pattern through its normal lock-free setters.

use crate::config;
use crate::editor::{corner_radius, BACKGROUND, BUTTON_FONT_SIZE, FONT_SIZE, STEP_OFF, TEXT};
use crate::export_panel::{ExportDialog, Outcome};
use crate::i18n::t;
use crate::midi_import::{self, guess_mode, BarRange, Guess, Imported, MidiFile, Mode};
use crate::pattern::{NUM_PATTERNS, PATTERN_NAMES};
use crate::widgets::{star_toggle, text_button, text_width, DIM_TEXT};
use crate::DrumanyParams;
use nih_plug_egui::egui::{
    self, Align2, Color32, FontId, Id, Key, Pos2, Rect, Sense, UiBuilder, Vec2,
};
use std::path::{Path, PathBuf};

/// Height of the import toolbar.
pub const TOOLBAR_HEIGHT: f32 = 22.0;
const IMPORT_BUTTON_WIDTH: f32 = 70.0;
/// The panel sits inside the editor's import panel frame: same surface.
const PANEL_FILL: Color32 = crate::theme::PANEL;
use crate::theme::WARNING_TEXT;
/// Width of "From bar" / "Bars" before their controls, and of the bar number.
const RANGE_LABEL_WIDTH: f32 = 100.0;
const RANGE_VALUE_WIDTH: f32 = 56.0;
const DISTRIBUTE_BUTTON_WIDTH: f32 = 150.0;
const PANEL_PADDING: f32 = 12.0;
/// Room on each side of the "Favorites" text in its button.
const FAVORITES_BUTTON_PADDING: f32 = 10.0;
const SIDE_WIDTH: f32 = 320.0;
const LIST_ROW_HEIGHT: f32 = 20.0;
const MODE_BUTTON_HEIGHT: f32 = 22.0;
/// Files bigger than this aren't read (a drum loop is a few kB).
const MAX_FILE_BYTES: u64 = 4 << 20;

/// GUI-only import state, not saved with the plugin.
pub struct ImportUi {
    mode: Mode,
    browser: Option<Browser>,
    /// Import into the shown pattern and the ones after it, the chosen number of bars each.
    distribute: bool,
    /// "Match to kit": after an import, match the rows to the Drum Machine in Bitwig if
    /// Drumany Helper answers.
    pub match_kit: bool,
    /// An import just happened (the editor starts the match to the kit).
    imported: bool,
    /// What the last import, export or saved pattern did, shown in the MIDI title strip.
    status: Option<String>,
    /// The export dialog, when open (never together with the import browser).
    pub export: Option<ExportDialog>,
}

impl Default for ImportUi {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            browser: None,
            distribute: false,
            match_kit: true,
            imported: false,
            status: None,
            export: None,
        }
    }
}

impl ImportUi {
    pub fn is_open(&self) -> bool {
        self.browser.is_some()
    }

    /// Tell the toolbar what the export dialog did.
    pub fn export_done(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Open => {}
            Outcome::Closed => self.export = None,
            Outcome::Exported { name, pan } => {
                self.export = None;
                let text = if pan {
                    t().exported_no_pan
                } else {
                    t().exported
                };
                self.status = Some(text(&name));
            }
        }
    }

    /// Tests: the panel open on a 4-bar file in 3/4 with the longest texts (Auto's guess,
    /// spread over patterns, a time signature warning), and a status.
    #[cfg(test)]
    pub fn open_for_test(&mut self, distribute: bool) {
        use crate::midi_import::Hit;
        let file = MidiFile {
            hits: (0..64)
                .map(|i| Hit {
                    pos: i as f64 / 4.0,
                    note: [36, 38, 42, 61][i % 4],
                    velocity: 100,
                    length: None,
                })
                .collect(),
            bars: 16,
            other_time_signatures: vec![(3, 4), (7, 8)],
            tag: None,
        };
        self.distribute = distribute;
        self.status = Some((t().imported)("a long file name.mid", "bars 1–2"));
        self.browser = Some(Browser {
            dir: PathBuf::new(),
            entries: ["Some folder", "a very long file name of a drum beat.mid"]
                .into_iter()
                .map(|name| Entry {
                    name: name.into(),
                    is_dir: !name.ends_with(".mid"),
                })
                .collect(),
            list_error: None,
            favorites: Vec::new(),
            show_favorites: false,
            selected: Some(Selected {
                path: PathBuf::from("a long file name.mid"),
                file: Ok(file),
                range: BarRange { from: 3, count: 2 },
                preview_for: None,
                preview: None,
            }),
        });
    }

    /// The manual's picture: the panel open on a 4-bar General MIDI groove in 4/4.
    #[cfg(test)]
    pub fn open_example_for_test(&mut self) {
        use crate::midi_import::Hit;
        let mut hits = Vec::new();
        for bar in 0..4 {
            let at = |sixteenth: f64| (bar * 16) as f64 + sixteenth;
            for (sixteenths, note, velocity) in [
                (&[0.0, 6.0, 10.0][..], 36, 110),
                (&[4.0, 12.0][..], 38, 115),
                (&[0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0][..], 42, 80),
                (&[14.0][..], 46, 90),
                (&[15.0][..], 37, 70),
            ] {
                for &sixteenth in sixteenths {
                    hits.push(Hit {
                        pos: at(sixteenth),
                        note,
                        velocity,
                        length: None,
                    });
                }
            }
        }
        hits.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        let file = MidiFile {
            hits,
            bars: 4,
            other_time_signatures: Vec::new(),
            tag: None,
        };
        self.browser = Some(Browser {
            dir: PathBuf::new(),
            entries: [
                ("Funk", true),
                ("Rock", true),
                ("funk-groove-01.mid", false),
                ("half-time-shuffle.mid", false),
            ]
            .into_iter()
            .map(|(name, is_dir)| Entry {
                name: name.into(),
                is_dir,
            })
            .collect(),
            list_error: None,
            favorites: Vec::new(),
            show_favorites: false,
            selected: Some(Selected {
                path: PathBuf::from("funk-groove-01.mid"),
                file: Ok(file),
                range: BarRange::default(),
                preview_for: None,
                preview: None,
            }),
        });
    }

    /// Tests: the open file as one Auto can't place (`tagged`: false) or a Drumany export.
    #[cfg(test)]
    pub fn open_file_for_test(&mut self, tagged: bool) {
        use crate::midi_import::Hit;
        let browser = self.browser.as_mut().expect("opened");
        let selected = browser.selected.as_mut().expect("a file");
        let hits = [(0.0, 36), (3.0, 38), (7.0, 42)]
            .map(|(pos, note)| Hit {
                pos,
                note,
                velocity: 100,
                length: None,
            })
            .to_vec();
        let tag = tagged.then(|| crate::export_tag::Tag {
            version: "0.1.0".into(),
            gm: false,
            swing: 0,
            gate: crate::pattern::DEFAULT_GATE,
            rows: (0..crate::pattern::NUM_ROWS)
                .map(|row| crate::export_tag::TagRow {
                    note: 36 + row as u8,
                    accent: None,
                    file_note: 36 + row as u8,
                    channel: 0,
                    name: crate::pattern::DEFAULT_NAMES[row].into(),
                })
                .collect(),
            pans: Default::default(),
        });
        selected.file = Ok(MidiFile {
            hits,
            bars: 1,
            other_time_signatures: Vec::new(),
            tag,
        });
        selected.range = BarRange::default();
        selected.preview_for = None;
        selected.preview = None;
        self.mode = Mode::Auto;
    }

    /// Tests: the browser showing the favorites: one file that exists, one that is gone.
    #[cfg(test)]
    pub fn open_favorites_for_test(&mut self) {
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/midi/gm-1bar.mid");
        self.browser = Some(Browser {
            favorites: vec![
                here,
                PathBuf::from("/Music/Drum loops/Old/a groove that was moved away.mid"),
            ],
            show_favorites: true,
            ..Browser::empty()
        });
    }

    /// The manual's picture: three favorites from two folders, one of them moved away, the first
    /// one previewed.
    #[cfg(test)]
    pub fn open_favorites_example_for_test(&mut self) {
        self.open_example_for_test();
        let browser = self.browser.as_mut().expect("just opened");
        let example = PathBuf::from("/Music/Drum loops/funk-groove-01.mid");
        browser.selected.as_mut().expect("an example").path = example.clone();
        let shuffle = PathBuf::from("/Music/Drum loops/Breaks/half-time shuffle.mid");
        PRETEND_EXISTING.with(|files| *files.borrow_mut() = vec![example.clone(), shuffle.clone()]);
        browser.favorites = vec![
            example,
            shuffle,
            PathBuf::from("/Music/Old loops/a groove that was moved away.mid"),
        ];
        browser.show_favorites = true;
    }

    /// Tests: close the panel (the toolbar keeps the status).
    #[cfg(test)]
    pub fn close_for_test(&mut self) {
        self.browser = None;
    }

    /// Files dropped on the window: the first one opens in the panel, chosen and previewed, as if
    /// picked after "Import". Not a .mid file: only a message.
    pub fn open_dropped(&mut self, paths: &[PathBuf]) {
        match drop_action(paths) {
            DropAction::Nothing => {}
            DropAction::NotMidi(name) => self.status = Some((t().drop_not_midi)(&name)),
            DropAction::Import { path, ignored } => {
                let mut browser =
                    Browser::open(path.parent().map(Path::to_path_buf).unwrap_or_default());
                browser.selected = Some(Selected::load(path));
                self.browser = Some(browser);
                self.export = None;
                self.status = (ignored > 0).then(|| (t().drop_ignored)(ignored));
            }
        }
    }

    /// Show `text` next to Import and Export (what went wrong elsewhere, such as a drag).
    pub fn set_status(&mut self, text: String) {
        self.status = Some(text);
    }

    /// Tests: the file chosen in the open panel, and the toolbar's message.
    #[cfg(test)]
    pub fn chosen_for_test(&self) -> (Option<PathBuf>, Option<String>) {
        let chosen = self
            .browser
            .as_ref()
            .and_then(|browser| browser.selected.as_ref())
            .map(|selected| selected.path.clone());
        (chosen, self.status.clone())
    }

    /// Did an import just happen? Once per import.
    pub fn take_imported(&mut self) -> bool {
        std::mem::take(&mut self.imported)
    }
}

struct Browser {
    dir: PathBuf,
    entries: Vec<Entry>,
    list_error: Option<String>,
    selected: Option<Selected>,
    /// The favorite files (full paths, from the config file), in the order they were starred.
    favorites: Vec<PathBuf>,
    /// The list shows the favorites from every folder instead of `dir`.
    show_favorites: bool,
}

/// A folder or .mid file in a folder list.
pub(crate) struct Entry {
    pub name: String,
    pub is_dir: bool,
}

/// The folders and .mid files in `dir` (not hidden ones), folders first, by name.
pub(crate) fn list_dir(dir: &Path) -> Result<Vec<Entry>, String> {
    let read = std::fs::read_dir(dir).map_err(|e| (t().could_not_read_folder)(&e.to_string()))?;
    let mut entries = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        // Follows symlinks, so a link to a folder is a folder.
        let path = entry.path();
        if path.is_dir() {
            entries.push(Entry { name, is_dir: true });
        } else if is_midi_file(&path) {
            entries.push(Entry {
                name,
                is_dir: false,
            });
        }
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

struct Selected {
    path: PathBuf,
    file: Result<MidiFile, String>,
    /// Bars to import. Back to the default (bar 1, two bars) for every new file.
    range: BarRange,
    /// What `preview` was built for; rebuilt when any of it changes.
    preview_for: Option<PreviewKey>,
    preview: Option<Imported>,
}

/// Mode, range, "Split across patterns" and the first pattern.
type PreviewKey = (Mode, BarRange, bool, usize);

impl Selected {
    fn load(path: PathBuf) -> Self {
        let file = read_file(&path).and_then(|bytes| midi_import::read(&bytes));
        Self {
            path,
            file,
            range: BarRange::default(),
            preview_for: None,
            preview: None,
        }
    }
}

/// The ranges to import: one, or (distributing) one per pattern from `first` on.
fn import_ranges(range: BarRange, bars: usize, distribute: bool, first: usize) -> Vec<BarRange> {
    if distribute {
        midi_import::distribute(range, bars, NUM_PATTERNS - first)
    } else {
        vec![range.clamped(bars)]
    }
}

/// "B" or "B–E".
fn pattern_span(first: usize, count: usize) -> String {
    if count <= 1 {
        PATTERN_NAMES[first].to_owned()
    } else {
        format!(
            "{}–{}",
            PATTERN_NAMES[first],
            PATTERN_NAMES[(first + count - 1).min(NUM_PATTERNS - 1)]
        )
    }
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| (t().could_not_open_file)(&e.to_string()))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err(t().file_too_big.into());
    }
    std::fs::read(path).map_err(|e| (t().could_not_read_file)(&e.to_string()))
}

impl Browser {
    fn open(dir: PathBuf) -> Self {
        let mut browser = Self::empty();
        browser.favorites = config::favorites();
        browser.go_to(dir);
        browser
    }

    fn empty() -> Self {
        Self {
            dir: PathBuf::new(),
            entries: Vec::new(),
            list_error: None,
            selected: None,
            favorites: Vec::new(),
            show_favorites: false,
        }
    }

    fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.iter().any(|favorite| favorite == path)
    }

    /// Star or unstar `path`, and save the favorites.
    fn toggle_favorite(&mut self, path: &Path) {
        if self.is_favorite(path) {
            self.favorites.retain(|favorite| favorite != path);
        } else {
            self.favorites.push(path.to_path_buf());
        }
        config::set_favorites(&self.favorites);
    }

    /// The favorites as shown: by file name, then folder.
    fn sorted_favorites(&self) -> Vec<PathBuf> {
        let mut favorites = self.favorites.clone();
        favorites.sort_by_key(|path| (file_name(path).to_lowercase(), path.clone()));
        favorites
    }

    /// Show `dir` (re-read from disk) and remember it as the last used folder.
    fn go_to(&mut self, dir: PathBuf) {
        self.selected = None;
        self.list_error = None;
        match list_dir(&dir) {
            Ok(entries) => {
                self.entries = entries;
                config::set_last_import_dir(&dir);
            }
            Err(error) => {
                self.entries.clear();
                self.list_error = Some(error);
            }
        }
        self.dir = dir;
    }
}

/// Is `path` (still) a file?
fn file_exists(path: &Path) -> bool {
    #[cfg(test)]
    if PRETEND_EXISTING.with(|files| files.borrow().iter().any(|file| file == path)) {
        return true;
    }
    path.is_file()
}

#[cfg(test)]
thread_local! {
    /// Tests: made-up files that count as there (for the manual's picture).
    static PRETEND_EXISTING: std::cell::RefCell<Vec<PathBuf>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

/// A folder for showing: under the home folder as "~/…".
fn short_dir(dir: &Path) -> String {
    match dir.strip_prefix(config::home_dir()) {
        Ok(rest) if !rest.as_os_str().is_empty() => {
            format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display())
        }
        _ => dir.display().to_string(),
    }
}

/// What dropping `paths` on the window does.
#[derive(Debug, PartialEq)]
pub(crate) enum DropAction {
    /// Nothing was dropped.
    Nothing,
    /// The first file isn't a .mid file (its name).
    NotMidi(String),
    /// Open the first file; `ignored` others came with it.
    Import { path: PathBuf, ignored: usize },
}

/// The first file is the one: a .mid file opens, anything else only gets a message.
pub(crate) fn drop_action(paths: &[PathBuf]) -> DropAction {
    match paths {
        [] => DropAction::Nothing,
        [first, ..] if is_midi_file(first) => DropAction::Import {
            path: first.clone(),
            ignored: paths.len() - 1,
        },
        [first, ..] => DropAction::NotMidi(file_name(first)),
    }
}

pub(crate) fn is_midi_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi"))
}

/// Wrapped text starting at `pos`; returns the y below it.
fn paragraph(ui: &egui::Ui, pos: Pos2, width: f32, s: f32, text: String, color: Color32) -> f32 {
    let galley = ui
        .painter()
        .layout(text, FontId::proportional(FONT_SIZE * s), color, width);
    let bottom = pos.y + galley.size().y;
    ui.painter().galley(pos, galley, color);
    bottom
}

/// "Import", "Export" and what the last of them did.
pub fn draw_toolbar(ui: &egui::Ui, rect: Rect, s: f32, shown: usize, import: &mut ImportUi) -> f32 {
    let button = |x: f32, width: f32| {
        Rect::from_min_size(
            Pos2::new(x, rect.top()),
            Vec2::new(width * s, rect.height()),
        )
    };
    let mut x = rect.left();
    if text_button(
        ui,
        s,
        "import",
        button(x, IMPORT_BUTTON_WIDTH),
        t().import,
        import.is_open(),
        true,
    ) {
        import.browser = match import.browser {
            Some(_) => None,
            None => Some(Browser::open(
                config::last_import_dir().unwrap_or_else(config::home_dir),
            )),
        };
        import.export = None;
    }
    crate::help::tip_at(ui, button(x, IMPORT_BUTTON_WIDTH), "import", t().import_tip);
    x += (IMPORT_BUTTON_WIDTH + 6.0) * s;
    if text_button(
        ui,
        s,
        "export",
        button(x, IMPORT_BUTTON_WIDTH),
        t().export,
        import.export.is_some(),
        true,
    ) {
        import.export = match import.export {
            Some(_) => None,
            None => Some(ExportDialog::open(shown)),
        };
        import.browser = None;
    }
    crate::help::tip_at(ui, button(x, IMPORT_BUTTON_WIDTH), "export", t().export_tip);
    x + IMPORT_BUTTON_WIDTH * s
}

/// What the last import, export or saved pattern did, in `area`.
pub fn draw_status(ui: &egui::Ui, area: Rect, s: f32, import: &ImportUi) {
    let Some(status) = &import.status else { return };
    let drawn = ui.painter().with_clip_rect(area).text(
        area.left_center(),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(BUTTON_FONT_SIZE * s),
        DIM_TEXT,
    );
    crate::widgets::log_text(status, area, drawn, false);
}

/// "General MIDI, 4 rows, length 32" (one pattern) or "General MIDI, 6 rows" (several), for the
/// preview and the toolbar.
fn summary(imported: &Imported) -> String {
    let mut text = (t().import_summary)(imported.mode.label(), imported.used_rows);
    if let [slot] = imported.patterns.as_slice() {
        text += &(t().import_length)(slot.length as usize);
    }
    text
}

fn dropped_text(imported: &Imported) -> Option<String> {
    if imported.dropped.is_empty() {
        return None;
    }
    let notes: Vec<String> = imported
        .dropped
        .iter()
        .map(|d| (t().dropped_note)(&d.note.to_string(), &d.name, d.hits))
        .collect();
    Some((t().dropped)(&notes.join(", ")))
}

/// The browser panel, drawn in place of the grid.
pub fn draw_panel(
    ui: &mut egui::Ui,
    rect: Rect,
    s: f32,
    params: &DrumanyParams,
    shown: usize,
    import: &mut ImportUi,
) {
    let Some(browser) = import.browser.as_mut() else {
        return;
    };
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        import.browser = None;
        return;
    }
    // Swallow clicks on the panel's empty parts.
    ui.interact(rect, Id::new("import-panel"), Sense::click());
    ui.painter().rect_filled(rect, corner_radius(s), PANEL_FILL);

    let inner = rect.shrink(PANEL_PADDING * s);
    let line_h = LIST_ROW_HEIGHT * s;
    let gap = PANEL_PADDING * s;
    let side = Rect::from_min_max(
        Pos2::new(inner.right() - SIDE_WIDTH * s, inner.top()),
        inner.max,
    );
    let list_column = inner.with_max_x(side.left() - gap);

    // Header: the folder (or "Favorites"), and the Favorites button at its right.
    let header = list_column.with_max_y(list_column.top() + line_h);
    let favorites_w = text_width(ui, s, t().favorites) + 2.0 * FAVORITES_BUTTON_PADDING * s;
    let favorites_rect = Rect::from_min_max(
        Pos2::new(header.right() - favorites_w, header.top()),
        header.max,
    );
    if text_button(
        ui,
        s,
        "import-favorites",
        favorites_rect,
        t().favorites,
        browser.show_favorites,
        true,
    ) {
        browser.show_favorites = !browser.show_favorites;
    }
    let title_area = header.with_max_x(favorites_rect.left() - 6.0 * s);
    let title = if browser.show_favorites {
        t().favorites_title.to_owned()
    } else {
        browser.dir.display().to_string()
    };
    let drawn = ui.painter().with_clip_rect(title_area).text(
        Pos2::new(title_area.left(), title_area.center().y),
        Align2::LEFT_CENTER,
        &title,
        FontId::proportional(FONT_SIZE * s),
        DIM_TEXT,
    );
    if browser.show_favorites {
        crate::widgets::log_text(&title, title_area, drawn, false);
    }

    // The list: the folder's folders and .mid files, or the favorites.
    let list = list_column.with_min_y(header.bottom() + 4.0 * s);
    ui.painter().rect_filled(list, corner_radius(s), BACKGROUND);
    let mut go_to: Option<PathBuf> = None;
    let mut select: Option<PathBuf> = None;
    let mut toggle: Option<PathBuf> = None;
    let mut import_now = false;
    ui.scope_builder(UiBuilder::new().max_rect(list.shrink(2.0 * s)), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let width = ui.available_width();
                // One row: `text` (and dimmed `after` it), room at the right for a star.
                let row = |ui: &mut egui::Ui,
                           text: &str,
                           after: Option<&str>,
                           is_selected: bool,
                           color: Color32| {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(width, line_h), Sense::click());
                    let fill = if is_selected {
                        Some(crate::theme::SELECTED_ROW)
                    } else if response.hovered() {
                        Some(STEP_OFF)
                    } else {
                        None
                    };
                    if let Some(fill) = fill {
                        ui.painter().rect_filled(rect, corner_radius(s), fill);
                    }
                    let clip = rect.with_max_x(rect.right() - line_h - 4.0 * s);
                    let drawn = ui.painter().with_clip_rect(clip).text(
                        Pos2::new(rect.left() + 6.0 * s, rect.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        FontId::proportional(FONT_SIZE * s),
                        color,
                    );
                    if let Some(after) = after {
                        ui.painter().with_clip_rect(clip).text(
                            Pos2::new(drawn.right() + 10.0 * s, rect.center().y),
                            Align2::LEFT_CENTER,
                            after,
                            FontId::proportional(BUTTON_FONT_SIZE * s),
                            DIM_TEXT,
                        );
                    }
                    let trailing =
                        Rect::from_min_size(rect.right_top() - Vec2::new(line_h, 0.0), rect.size())
                            .with_max_x(rect.right());
                    (response, trailing)
                };
                let is_selected = |path: &Path| {
                    browser
                        .selected
                        .as_ref()
                        .is_some_and(|sel| sel.path == path)
                };

                if browser.show_favorites {
                    let favorites = browser.sorted_favorites();
                    for path in &favorites {
                        let exists = file_exists(path);
                        let folder = path.parent().map_or_else(String::new, short_dir);
                        let color = if exists { TEXT } else { DIM_TEXT };
                        let (response, trailing) = row(
                            ui,
                            &file_name(path),
                            Some(&folder),
                            is_selected(path),
                            color,
                        );
                        if exists {
                            let star = crate::help::tip(
                                star_toggle(ui, s, ("favorite", path), trailing, true),
                                t().favorite_remove,
                            );
                            if star.clicked() {
                                toggle = Some(path.clone());
                            }
                            if response.clicked() {
                                select = Some(path.clone());
                            }
                            if response.double_clicked() {
                                select = Some(path.clone());
                                import_now = true;
                            }
                        } else {
                            response.on_hover_text(t().favorite_missing);
                            if text_button(
                                ui,
                                s,
                                ("favorite-remove", path),
                                trailing.shrink(2.0 * s),
                                "×",
                                false,
                                true,
                            ) {
                                toggle = Some(path.clone());
                            }
                        }
                    }
                    if favorites.is_empty() {
                        row(ui, t().no_favorites, None, false, DIM_TEXT);
                    }
                } else {
                    if let Some(parent) = browser.dir.parent() {
                        if row(ui, "..", None, false, TEXT).0.clicked() {
                            go_to = Some(parent.to_path_buf());
                        }
                    }
                    if let Some(error) = &browser.list_error {
                        row(ui, error, None, false, DIM_TEXT);
                    }
                    for entry in &browser.entries {
                        let path = browser.dir.join(&entry.name);
                        if entry.is_dir {
                            let name = format!("{}/", entry.name);
                            if row(ui, &name, None, false, TEXT).0.clicked() {
                                go_to = Some(path);
                            }
                        } else {
                            let (response, trailing) =
                                row(ui, &entry.name, None, is_selected(&path), TEXT);
                            let on = browser.is_favorite(&path);
                            let tip = if on {
                                t().favorite_remove
                            } else {
                                t().favorite_add
                            };
                            let star = crate::help::tip(
                                star_toggle(ui, s, ("favorite", &path), trailing, on),
                                tip,
                            )
                            .clicked();
                            if star {
                                toggle = Some(path.clone());
                            } else if response.clicked() {
                                select = Some(path.clone());
                            }
                            if response.double_clicked() && !star {
                                select = Some(path);
                                import_now = true;
                            }
                        }
                    }
                    if browser.list_error.is_none() && browser.entries.is_empty() {
                        row(ui, t().no_files, None, false, DIM_TEXT);
                    }
                }
            });
    });
    if let Some(path) = toggle {
        browser.toggle_favorite(&path);
    }
    if let Some(dir) = go_to {
        browser.go_to(dir);
    }
    if let Some(path) = select {
        let already = browser
            .selected
            .as_ref()
            .is_some_and(|sel| sel.path == path);
        if !already {
            browser.selected = Some(Selected::load(path));
        }
    }

    // Side column: mode, preview, buttons.
    let mut y = side.top();
    // A label at the left of the side panel, with `width` of room before what follows it.
    let label = |ui: &egui::Ui, y: f32, text: &str, width: f32| {
        let drawn = ui.painter().text(
            Pos2::new(side.left(), y + line_h / 2.0),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(FONT_SIZE * s),
            TEXT,
        );
        let room = Rect::from_min_size(Pos2::new(side.left(), y), Vec2::new(width, line_h));
        crate::widgets::log_text(text, room, drawn, false);
    };
    // Synth mode: the notes as they are, no choice of layout.
    let synth = params.pattern.is_synth();
    label(ui, y, t().mode, side.width());
    y += line_h + 2.0 * s;
    let mode_w = (side.width() - 2.0 * 6.0 * s) / 3.0;
    if synth {
        y = paragraph(
            ui,
            Pos2::new(side.left(), y),
            side.width(),
            s,
            t().import_synth.into(),
            TEXT,
        ) - (MODE_BUTTON_HEIGHT + 12.0) * s
            + 6.0 * s;
    }
    for (i, option) in Mode::ALL.into_iter().enumerate().filter(|_| !synth) {
        let rect = Rect::from_min_size(
            Pos2::new(side.left() + i as f32 * (mode_w + 6.0 * s), y),
            Vec2::new(mode_w, MODE_BUTTON_HEIGHT * s),
        );
        if text_button(
            ui,
            s,
            ("import-mode", i),
            rect,
            option.label(),
            import.mode == option,
            true,
        ) {
            import.mode = option;
        }
    }
    y += (MODE_BUTTON_HEIGHT + 12.0) * s;

    let mode = if synth { Mode::Synth } else { import.mode };
    let width = side.width();
    let mut can_import = false;
    let text_at = |ui: &egui::Ui, y: f32, text: String, color: Color32| {
        paragraph(ui, Pos2::new(side.left(), y), width, s, text, color)
    };
    match browser.selected.as_mut() {
        None => {
            text_at(ui, y, t().choose_file.into(), DIM_TEXT);
        }
        Some(selected) => {
            let name = file_name(&selected.path);
            y = text_at(ui, y, name, TEXT) + 6.0 * s;
            match &selected.file {
                Err(error) => {
                    text_at(ui, y, error.clone(), DIM_TEXT);
                }
                Ok(file) => {
                    // Auto on a file without Drumany's label: the guess, which may be "can't
                    // tell" (then nothing is imported until Bitwig or General MIDI is chosen).
                    let guess =
                        (mode == Mode::Auto && file.tag.is_none()).then(|| guess_mode(&file.hits));
                    let uncertain = guess.as_ref().is_some_and(|guess| guess.mode.is_none());
                    can_import = !uncertain;
                    let bars = file.bars;
                    let length = (t().file_bars)(bars);
                    y = text_at(ui, y, (t().file_length)(&length), TEXT) + 4.0 * s;
                    if !file.other_time_signatures.is_empty() {
                        let signatures: Vec<String> = file
                            .other_time_signatures
                            .iter()
                            .map(|(n, d)| format!("{n}/{d}"))
                            .collect();
                        y = text_at(
                            ui,
                            y,
                            (t().time_signature_warning)(&signatures.join(", ")),
                            WARNING_TEXT,
                        ) + 4.0 * s;
                    }

                    // Range: from bar (− value +, wheel on the value) and number of bars.
                    y += 4.0 * s;
                    let mut range = selected.range.clamped(bars);
                    let control_h = MODE_BUTTON_HEIGHT * s;
                    let label_w = RANGE_LABEL_WIDTH * s;
                    let small = Vec2::new(control_h, control_h);
                    label(ui, y, t().from_bar, RANGE_LABEL_WIDTH * s);
                    let minus = Rect::from_min_size(Pos2::new(side.left() + label_w, y), small);
                    let value = Rect::from_min_size(
                        minus.right_top() + Vec2::new(4.0 * s, 0.0),
                        Vec2::new(RANGE_VALUE_WIDTH * s, control_h),
                    );
                    let plus =
                        Rect::from_min_size(value.right_top() + Vec2::new(4.0 * s, 0.0), small);
                    if text_button(ui, s, "import-from-down", minus, "-", false, range.from > 1) {
                        range.from -= 1;
                    }
                    let value_response =
                        ui.interact(value, Id::new("import-from-value"), Sense::hover());
                    if value_response.hovered() {
                        let scroll = ui.input(|i| i.raw_scroll_delta.y);
                        if scroll > 0.0 {
                            range.from += 1;
                        } else if scroll < 0.0 {
                            range.from = range.from.saturating_sub(1);
                        }
                    }
                    ui.painter()
                        .rect_filled(value, corner_radius(s), BACKGROUND);
                    ui.painter().text(
                        value.center(),
                        Align2::CENTER_CENTER,
                        format!("{} / {bars}", range.from),
                        FontId::proportional(BUTTON_FONT_SIZE * s),
                        TEXT,
                    );
                    if text_button(ui, s, "import-from-up", plus, "+", false, range.from < bars) {
                        range.from += 1;
                    }
                    y += control_h + 6.0 * s;

                    label(ui, y, t().bar_count, RANGE_LABEL_WIDTH * s);
                    for count in 1..=2 {
                        let rect = Rect::from_min_size(
                            Pos2::new(
                                side.left() + label_w + (count - 1) as f32 * (control_h + 4.0 * s),
                                y,
                            ),
                            small,
                        );
                        let enabled = count == 1 || range.from < bars;
                        if text_button(
                            ui,
                            s,
                            ("import-count", count),
                            rect,
                            &count.to_string(),
                            range.count == count,
                            enabled,
                        ) {
                            range.count = count;
                        }
                    }
                    y += control_h + 6.0 * s;
                    let distribute_rect = Rect::from_min_size(
                        Pos2::new(side.left() + label_w, y),
                        Vec2::new(DISTRIBUTE_BUTTON_WIDTH * s, control_h),
                    );
                    if text_button(
                        ui,
                        s,
                        "import-distribute",
                        distribute_rect,
                        t().spread,
                        import.distribute,
                        true,
                    ) {
                        import.distribute = !import.distribute;
                    }
                    y += control_h + 6.0 * s;
                    let match_rect = distribute_rect.translate(Vec2::new(0.0, control_h + 6.0 * s));
                    // (Synth mode has no kit to match.)
                    if !synth
                        && text_button(
                            ui,
                            s,
                            "import-match-kit",
                            match_rect,
                            t().match_kit,
                            import.match_kit,
                            true,
                        )
                    {
                        import.match_kit = !import.match_kit;
                    }
                    if !synth {
                        crate::help::tip_at(
                            ui,
                            match_rect,
                            "import-match-kit",
                            t().match_kit_tooltip,
                        );
                        y += control_h + 12.0 * s;
                    }
                    selected.range = range.clamped(bars);
                    let key = (mode, selected.range, import.distribute, shown);
                    if selected.preview_for != Some(key) {
                        let ranges = import_ranges(selected.range, bars, import.distribute, shown);
                        selected.preview_for = Some(key);
                        selected.preview = Some(midi_import::build(file, mode, &ranges));
                    }

                    if mode == Mode::Auto && file.tag.is_some() {
                        y = text_at(ui, y, t().drumany_export.into(), TEXT) + 4.0 * s;
                    }
                    match &guess {
                        Some(Guess {
                            mode: Some(guessed),
                            why,
                        }) => {
                            let text = (t().guess)(guessed.label(), why);
                            y = text_at(ui, y, text, TEXT) + 4.0 * s;
                        }
                        Some(Guess { mode: None, why }) => {
                            text_at(ui, y, why.clone(), WARNING_TEXT);
                        }
                        None => {}
                    }
                    if let Some(preview) = selected.preview.as_ref().filter(|_| !uncertain) {
                        y = text_at(ui, y, summary(preview), TEXT) + 4.0 * s;
                        y = text_at(
                            ui,
                            y,
                            (t().hits_in)(preview.hits_in_range, &preview.bars_label()),
                            TEXT,
                        ) + 4.0 * s;
                        let target = if preview.ranges.len() > 1 {
                            let parts: Vec<String> = preview
                                .ranges
                                .iter()
                                .enumerate()
                                .map(|(i, range)| {
                                    format!("{} {}", PATTERN_NAMES[shown + i], range.numbers())
                                })
                                .collect();
                            (t().spread_to)(
                                &pattern_span(shown, preview.ranges.len()),
                                &parts.join(", "),
                            )
                        } else {
                            (t().to_pattern)(PATTERN_NAMES[shown])
                        };
                        y = text_at(ui, y, target, TEXT) + 6.0 * s;
                        let rows: Vec<String> = preview
                            .row_sources
                            .iter()
                            .map(|source| {
                                let notes: Vec<String> =
                                    source.notes.iter().map(u8::to_string).collect();
                                format!(
                                    "{:>2}  {}  < {}  ({})",
                                    source.row + 1,
                                    source.name,
                                    notes.join(", "),
                                    source.hits
                                )
                            })
                            .collect();
                        if !rows.is_empty() {
                            let galley = ui.painter().layout(
                                rows.join("\n"),
                                FontId::proportional(BUTTON_FONT_SIZE * s),
                                TEXT,
                                width,
                            );
                            let bottom = y + galley.size().y;
                            ui.painter().galley(Pos2::new(side.left(), y), galley, TEXT);
                            y = bottom + 6.0 * s;
                        }
                        if let Some(text) = dropped_text(preview) {
                            text_at(ui, y, text, DIM_TEXT);
                        }
                    }
                }
            }
        }
    }

    // Buttons at the bottom.
    let button_w = (side.width() - 6.0 * s) / 2.0;
    let button_y = side.bottom() - MODE_BUTTON_HEIGHT * s;
    let import_rect = Rect::from_min_size(
        Pos2::new(side.left(), button_y),
        Vec2::new(button_w, MODE_BUTTON_HEIGHT * s),
    );
    let cancel_rect = import_rect.translate(Vec2::new(button_w + 6.0 * s, 0.0));
    if text_button(
        ui,
        s,
        "import-go",
        import_rect,
        t().import_button,
        false,
        can_import,
    ) || (import_now && can_import)
    {
        apply(params, shown, import);
        return;
    }
    if text_button(ui, s, "import-cancel", cancel_rect, t().cancel, false, true) {
        import.browser = None;
    }
}

/// Write the selected file's preview into the shown pattern (and, distributing, the ones after
/// it): a step in the Undo history, named after the file.
fn apply(params: &DrumanyParams, shown: usize, import: &mut ImportUi) {
    let Some(browser) = import.browser.take() else {
        return;
    };
    let Some(selected) = browser.selected else {
        return;
    };
    let Some(imported) = selected.preview else {
        return;
    };
    let pattern = &params.pattern;
    let targets = shown..(shown + imported.patterns.len()).min(NUM_PATTERNS);
    crate::history::label((t().undo_import_file)(&file_name(&selected.path)));
    import.imported = true;
    if imported.mode == Mode::Synth {
        // Synth mode: the notes only; the names are the drum rows'.
        for (row, &note) in imported.notes.iter().enumerate() {
            pattern.set_note(row, note);
        }
    } else {
        pattern.set_rows(&imported.notes, &imported.names);
    }
    if let Some(accent_notes) = &imported.accent_notes {
        pattern.set_accent_notes(accent_notes);
    }
    if let Some(channels) = &imported.channels {
        pattern.set_channels(channels);
    }
    for (p, slot) in targets.clone().zip(&imported.patterns) {
        pattern.slot(p).set_hits(slot);
    }

    let mut status = (t().imported)(&file_name(&selected.path), &imported.bars_label());
    if imported.patterns.len() > 1 {
        status += &(t().imported_to)(&pattern_span(shown, targets.len()));
    }
    status += &format!(": {}", summary(&imported));
    if let Some(text) = dropped_text(&imported) {
        status += &format!(". {text}");
    }
    import.status = Some(status);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitwig::{Pad, Reply};
    use crate::midi_import::{BarRange, Hit, MidiFile};
    use crate::pad_names::PadsUi;

    #[test]
    fn a_drop_takes_the_first_file_if_it_is_a_mid_file() {
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(drop_action(&[]), DropAction::Nothing);
        assert_eq!(
            drop_action(&paths(&["/a/Beat.MID"])),
            DropAction::Import {
                path: "/a/Beat.MID".into(),
                ignored: 0
            }
        );
        assert_eq!(
            drop_action(&paths(&["/a/b.midi", "/a/c.mid", "/a/d.wav"])),
            DropAction::Import {
                path: "/a/b.midi".into(),
                ignored: 2
            }
        );
        // The first one decides, even with a .mid file after it.
        assert_eq!(
            drop_action(&paths(&["/a/loop.wav", "/a/c.mid"])),
            DropAction::NotMidi("loop.wav".into())
        );
        assert_eq!(
            drop_action(&paths(&["/a/Folder"])),
            DropAction::NotMidi("Folder".into())
        );
    }

    #[test]
    fn a_dropped_file_that_cannot_be_read_shows_its_error_in_the_panel() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let mut import = ImportUi::default();
        import.open_dropped(&[PathBuf::from("/no/such/folder/beat.mid")]);
        let browser = import.browser.as_ref().expect("open");
        let selected = browser.selected.as_ref().expect("chosen");
        assert!(selected
            .file
            .as_ref()
            .is_err_and(|e| e.starts_with("Could not open the file")));
        assert!(
            browser.list_error.is_some(),
            "the folder isn't there either"
        );
    }

    #[test]
    fn undoing_an_import_undoes_the_match_to_the_kit_after_it_too() {
        use crate::history::{FrameInput, History, Snapshot};
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let params = DrumanyParams::default();
        let pattern = &params.pattern;
        pattern.slot(4).set_step(15, 9, true);
        let before = Snapshot::of(pattern);
        let mut history = History::default();
        let up = FrameInput::default();

        // Import a GM kick and bongo into A.
        let file = MidiFile {
            hits: [(0.0, 36), (2.0, 60)]
                .map(|(pos, note)| Hit {
                    pos,
                    note,
                    velocity: 100,
                    length: None,
                })
                .to_vec(),
            bars: 1,
            other_time_signatures: Vec::new(),
            tag: None,
        };
        let path = PathBuf::from("beat.mid");
        let mut import = ImportUi {
            browser: Some(Browser {
                selected: Some(Selected {
                    preview: Some(midi_import::build(&file, Mode::Gm, &[BarRange::default()])),
                    ..Selected::load(path)
                }),
                ..Browser::empty()
            }),
            ..ImportUi::default()
        };
        assert!(import.match_kit, "on by default");
        history.begin(pattern);
        apply(&params, 0, &mut import);
        history.end(pattern, up);
        assert!(import.take_imported() && !import.take_imported());
        let imported = Snapshot::of(pattern);

        // Drumany Helper answers: the rows are matched to the kit.
        let mut pads = PadsUi::default();
        pads.answer_for_test(Reply {
            track: "Trummor".into(),
            pads: vec![
                Pad {
                    note: 36,
                    name: "BD".into(),
                },
                Pad {
                    note: 51,
                    name: "Ride".into(),
                },
            ],
        });
        history.begin(pattern);
        crate::pad_names::poll(&egui::Context::default(), pattern, &mut pads);
        history.end(pattern, up);
        assert_eq!(&pattern.names()[..2], ["BD", "Ride"]);
        assert_ne!(Snapshot::of(pattern), imported);

        // One step: the import with its match.
        assert_eq!(history.len(), (1, 0));
        assert_eq!(history.undo_label(), Some("Import beat.mid"));
        history.undo(pattern);
        assert_eq!(Snapshot::of(pattern), before);
        history.redo(pattern);
        assert_eq!(&pattern.names()[..2], ["BD", "Ride"]);
    }
}
