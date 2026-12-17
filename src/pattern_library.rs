//! Saved patterns: one file per pattern, `<name>.drumany`, in `Drumany/Patterns` in the user's
//! music folder. JSON:
//!
//! ```text
//! { "format": "drumany-pattern", "version": 18, "mode": "synth",
//!   "synth_root": …, "synth_scale": …, "notes": […], "names": […],
//!   "patterns": [ { "steps": …, "accent": …, … } ] }
//! ```
//!
//! Apart from `format` these are the saved state's own fields (see [`crate::state`]), with one
//! pattern, so an older file loads through the same migration as an older project. A pattern is what
//! Copy copies: not Bars or In chain. The rows' notes, names and scale are kept for later but not
//! loaded, as every pattern shares them.
//!
//! GUI thread only.

use crate::editor::corner_radius;
use crate::i18n::t;
use crate::pattern::{Pattern, NUM_PATTERNS};
use crate::state::{PatternState, SlotState};
use crate::theme::{BACKGROUND, DIM_TEXT, STEP_OFF, TEXT};
use crate::widgets::{log_text, text_button, text_width};
use nih_plug::params::persist::PersistentField;
use nih_plug_egui::egui::{self, Align2, Color32, FontId, Id, Key, Pos2, Rect, Sense, Vec2};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

const EXTENSION: &str = "drumany";
const FORMAT: &str = "drumany-pattern";
/// A saved pattern is some 5 kB.
const MAX_FILE_BYTES: u64 = 1 << 20;
const MAX_NAME_CHARS: usize = 60;

const BUTTON_PADDING: f32 = 8.0;
const GAP: f32 = 4.0;
const FONT_SIZE: f32 = crate::editor::BUTTON_FONT_SIZE;
/// The name box is never wider than this, so it stays a box in a wide window.
const NAME_WIDTH: f32 = 240.0;
const LIST_WIDTH: f32 = 260.0;
const LIST_ROW_HEIGHT: f32 = 18.0;
const LIST_ROWS: f32 = 14.0;

/// The folder of the saved patterns.
#[cfg(not(test))]
fn folder() -> PathBuf {
    crate::config::music_dir().join("Drumany").join("Patterns")
}

#[cfg(test)]
thread_local! {
    /// Tests: the folder instead of the user's.
    pub static TEST_FOLDER: std::cell::RefCell<PathBuf> =
        std::cell::RefCell::new(PathBuf::from("/nonexistent/drumany-test"));
}

#[cfg(test)]
fn folder() -> PathBuf {
    TEST_FOLDER.with(|folder| folder.borrow().clone())
}

/// A file name for a typed pattern name, without its extension; None if nothing is left. Left out:
/// what some system doesn't allow in a file name, and dots and spaces at the ends.
fn clean_name(typed: &str) -> Option<String> {
    let allowed = |c: &char| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c);
    let name: String = typed.chars().filter(allowed).collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let name: String = name.chars().take(MAX_NAME_CHARS).collect();
    let name = name.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    (!name.is_empty()).then(|| name.to_owned())
}

fn path_of(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.{EXTENSION}"))
}

/// The file for pattern `p`.
fn to_json(pattern: &Pattern, p: usize) -> Value {
    let state = pattern.map(|state: &PatternState| serde_json::to_value(state));
    let Ok(Value::Object(state)) = state else {
        return Value::Null;
    };
    let mut file = Map::new();
    file.insert("format".into(), FORMAT.into());
    for key in [
        "version",
        "mode",
        "synth_root",
        "synth_scale",
        "notes",
        "names",
    ] {
        if let Some(value) = state.get(key) {
            file.insert(key.into(), value.clone());
        }
    }
    let mut slot = state["patterns"][p].clone();
    if let Some(slot) = slot.as_object_mut() {
        slot.remove("bars");
        slot.remove("in_chain");
    }
    file.insert("patterns".into(), Value::Array(vec![slot]));
    Value::Object(file)
}

/// Save pattern `p`, replacing any file with that name.
fn save(dir: &Path, name: &str, pattern: &Pattern, p: usize) -> std::io::Result<()> {
    let json = serde_json::to_vec(&to_json(pattern, p))?;
    std::fs::create_dir_all(dir)?;
    // A temporary file first, so a full disk never leaves half a pattern in place of a whole one.
    let temp = dir.join(format!(".{}.tmp", std::process::id()));
    let done = std::fs::write(&temp, json).and_then(|_| std::fs::rename(&temp, path_of(dir, name)));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

/// A saved pattern, read.
struct Saved {
    synth: bool,
    slot: SlotState,
}

fn read(path: &Path) -> Result<Saved, String> {
    let could_not = |e: std::io::Error| (t().could_not_read_file)(&e.to_string());
    if std::fs::metadata(path).map_err(could_not)?.len() > MAX_FILE_BYTES {
        return Err(t().not_a_pattern.into());
    }
    let bytes = std::fs::read(path).map_err(could_not)?;
    parse(&bytes).ok_or_else(|| t().not_a_pattern.into())
}

fn parse(bytes: &[u8]) -> Option<Saved> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if value.get("format")?.as_str()? != FORMAT {
        return None;
    }
    value.get("patterns")?.get(0)?.get("steps")?.as_array()?;
    let state: PatternState = serde_json::from_value(value).ok()?;
    let [slot, ..] = state.patterns;
    Some(Saved {
        synth: state.synth.on,
        slot,
    })
}

/// The names of the patterns saved in drum or synth mode, in order. Files that aren't patterns are
/// left out, and a folder that isn't there has none.
fn list(dir: &Path, synth: bool) -> Vec<String> {
    let Ok(files) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|e| e == EXTENSION))
        .filter(|path| read(path).is_ok_and(|saved| saved.synth == synth))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort_by_key(|name| (name.to_lowercase(), name.clone()));
    names
}

/// The name being typed for Save.
struct Naming {
    text: String,
    /// The field has been given the focus.
    started: bool,
    /// This name is taken: once more replaces the file.
    replace: Option<String>,
}

/// A saved pattern's name, and what a pattern was when it was saved as or loaded from it.
type Named = (String, SlotState);

/// GUI-only state, not saved with the plugin.
#[derive(Default)]
pub struct LibraryUi {
    /// Per pattern A–H: the saved pattern it was last saved as or loaded from.
    names: [Option<Named>; NUM_PATTERNS],
    /// Per pattern: what it was before that load, and its name then, for after an Undo.
    before: [Option<(SlotState, Option<Named>)>; NUM_PATTERNS],
    naming: Option<Naming>,
    /// The list, as read when it was opened.
    listed: Vec<String>,
}

impl LibraryUi {
    /// Tests: the name field open on a taken name, or a long name in the box.
    #[cfg(test)]
    pub fn for_test(pattern: &Pattern, naming: bool) -> Self {
        let name = "A long name for a saved pattern, too wide for its box";
        let mut library = Self::default();
        library.names[0] = Some((name.into(), pattern.slot(0).snapshot()));
        library.naming = naming.then(|| Naming {
            text: name.into(),
            started: true,
            replace: Some(name.into()),
        });
        library
    }

    /// Save with the typed name, or ask first if it is taken. What to tell.
    fn save_typed(&mut self, pattern: &Pattern, shown: usize) -> Option<String> {
        let naming = self.naming.as_mut()?;
        let Some(name) = clean_name(&naming.text) else {
            return Some(t().pattern_needs_name.into());
        };
        let dir = folder();
        if path_of(&dir, &name).exists() && naming.replace.as_ref() != Some(&name) {
            let text = (t().pattern_name_taken)(&name);
            naming.replace = Some(name);
            return Some(text);
        }
        match save(&dir, &name, pattern, shown) {
            Ok(()) => {
                let text = (t().pattern_saved)(&name, &dir.display().to_string());
                self.names[shown] = Some((name, pattern.slot(shown).snapshot()));
                self.before[shown] = None;
                self.naming = None;
                Some(text)
            }
            Err(e) => Some((t().could_not_write_file)(&e.to_string())),
        }
    }

    /// Put a saved pattern in pattern `shown`. What to tell if that fails.
    fn load(&mut self, name: &str, pattern: &Pattern, shown: usize) -> Option<String> {
        match read(&path_of(&folder(), name)) {
            Ok(saved) => {
                let slot = pattern.slot(shown);
                let named = self.named(pattern, shown).cloned();
                self.before[shown] = Some((slot.snapshot(), named));
                slot.set_content(&saved.slot);
                crate::history::label((t().undo_load)(name));
                self.names[shown] = Some((name.to_owned(), slot.snapshot()));
                None
            }
            Err(e) => Some(format!("{name}: {e}")),
        }
    }

    /// The saved pattern that pattern `shown` is or comes from.
    fn named(&self, pattern: &Pattern, shown: usize) -> Option<&Named> {
        let now = pattern.slot(shown).snapshot();
        let last = self.names[shown].as_ref();
        match &self.before[shown] {
            // The load was undone.
            Some((before, named))
                if same(&now, before) && !last.is_some_and(|(_, saved)| same(&now, saved)) =>
            {
                named.as_ref()
            }
            _ => last,
        }
    }

    /// The name box's text: the name, with a star once the pattern is changed, or "–".
    fn shown_name(&self, pattern: &Pattern, shown: usize) -> String {
        let Some((name, saved)) = self.named(pattern, shown) else {
            return "–".into();
        };
        if same(&pattern.slot(shown).snapshot(), saved) {
            name.clone()
        } else {
            format!("{name}*")
        }
    }
}

/// The same but for Bars and In chain, which aren't part of a saved pattern.
fn same(a: &SlotState, b: &SlotState) -> bool {
    let a = SlotState {
        bars: b.bars,
        in_chain: b.in_chain,
        ..a.clone()
    };
    a == *b
}

/// Save and the name box, from the left of `rect`. Returns something to tell in the MIDI panel's
/// status.
pub fn draw(
    ui: &mut egui::Ui,
    rect: Rect,
    s: f32,
    pattern: &Pattern,
    shown: usize,
    library: &mut LibraryUi,
) -> Option<String> {
    let mut status = None;
    let font = FontId::proportional(FONT_SIZE * s);

    // As wide for both its texts, so nothing moves.
    let width = |text: &str| text_width(ui, s, text) + 2.0 * BUTTON_PADDING * s;
    let save_width = width(t().save_pattern).max(width(t().replace_pattern));
    let button = rect.with_max_x(rect.left() + save_width);
    let replacing = library.naming.as_ref().is_some_and(|n| n.replace.is_some());
    let text = if replacing {
        t().replace_pattern
    } else {
        t().save_pattern
    };
    let save_clicked = text_button(
        ui,
        s,
        "pattern-save",
        button,
        text,
        library.naming.is_some(),
        true,
    );
    crate::help::tip_at(ui, button, "pattern-save", t().save_pattern_tip);

    let left = button.right() + GAP * s;
    let name_box = Rect::from_min_max(
        Pos2::new(left, rect.top()),
        Pos2::new(rect.right().min(left + NAME_WIDTH * s), rect.bottom()),
    );

    if let Some(naming) = &mut library.naming {
        let before = naming.text.clone();
        let response = ui.put(
            name_box,
            egui::TextEdit::singleline(&mut naming.text)
                .id(Id::new("pattern-name-field"))
                .char_limit(MAX_NAME_CHARS)
                .hint_text(t().pattern_name)
                .font(font)
                .text_color(TEXT)
                .background_color(BACKGROUND)
                .margin(Vec2::new(4.0, 1.0) * s),
        );
        if naming.text != before {
            naming.replace = None;
        }
        if !naming.started {
            // Focus, with the whole name selected so typing replaces it.
            naming.started = true;
            response.request_focus();
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id) {
                let end = egui::text::CCursor::new(naming.text.chars().count());
                let all = egui::text_selection::CCursorRange::two(egui::text::CCursor::new(0), end);
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), response.id);
            }
        }
        // (Not `lost_focus` inside `input`: both lock egui's context, and that hangs.)
        let lost_focus = response.lost_focus();
        let enter = lost_focus && ui.input(|i| i.key_pressed(Key::Enter));
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if escape {
            library.naming = None;
        } else if enter || save_clicked {
            status = library.save_typed(pattern, shown);
            if library.naming.is_some() {
                response.request_focus();
            }
        }
        return status;
    }
    if save_clicked {
        let name = library.named(pattern, shown).map(|(name, _)| name.clone());
        library.naming = Some(Naming {
            text: name.unwrap_or_default(),
            started: false,
            replace: None,
        });
        ui.ctx().request_repaint();
    }

    // The name box opens the list.
    let menu = Id::new("pattern-list");
    let response = ui.interact(name_box, Id::new("pattern-name"), Sense::click());
    let clicked = response.clicked();
    if clicked {
        library.listed = list(&folder(), pattern.is_synth());
        ui.memory_mut(|mem| mem.toggle_popup(menu));
    }
    let fill = if response.hovered() {
        STEP_OFF
    } else {
        BACKGROUND
    };
    let painter = ui.painter();
    painter.rect_filled(name_box, corner_radius(s), fill);
    let arrow = Pos2::new(name_box.right() - 8.0 * s, name_box.center().y);
    let (half, tall) = (3.5 * s, 2.0 * s);
    painter.add(egui::Shape::convex_polygon(
        vec![
            arrow + Vec2::new(-half, -tall),
            arrow + Vec2::new(half, -tall),
            arrow + Vec2::new(0.0, tall),
        ],
        TEXT,
        egui::Stroke::NONE,
    ));
    let name = library.shown_name(pattern, shown);
    let room = Rect::from_min_max(
        Pos2::new(name_box.left() + 5.0 * s, name_box.top()),
        Pos2::new(arrow.x - half - 3.0 * s, name_box.bottom()),
    );
    let drawn = draw_shortened(ui, room, &name, font, TEXT);
    log_text(&name, room, drawn, false);
    let tip = if library.named(pattern, shown).is_some() {
        format!("{name}\n{}", t().pattern_list_tip)
    } else {
        t().pattern_list_tip.to_owned()
    };
    crate::help::tip_at(ui, name_box, "pattern-name", &tip);

    if ui.memory(|mem| mem.is_popup_open(menu)) {
        let mut chosen = None;
        let area = egui::Area::new(menu)
            .order(egui::Order::Foreground)
            .fade_in(false)
            .fixed_pos(name_box.left_bottom() + Vec2::new(0.0, 2.0 * s))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    chosen = draw_list(ui, s, &library.listed, pattern.is_synth());
                });
            })
            .response;
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if chosen.is_some() || !clicked && (escape || area.clicked_elsewhere()) {
            ui.memory_mut(|mem| mem.close_popup());
        }
        if let Some(name) = chosen {
            status = library.load(&name, pattern, shown);
        }
    }
    status
}

/// One line of `text` from the left of `room`, ending in "…" if it is too wide.
fn draw_shortened(ui: &egui::Ui, room: Rect, text: &str, font: FontId, color: Color32) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.width());
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    let drawn = Align2::LEFT_CENTER.anchor_size(room.left_center(), galley.size());
    ui.painter().galley(drawn.min, galley, color);
    drawn
}

/// The saved patterns; the one clicked.
fn draw_list(ui: &mut egui::Ui, s: f32, names: &[String], synth: bool) -> Option<String> {
    let mut chosen = None;
    let font = FontId::proportional(FONT_SIZE * s);
    let size = Vec2::new(LIST_WIDTH, LIST_ROW_HEIGHT) * s;
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.set_width(size.x);
    if names.is_empty() {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let text = if synth {
            t().no_synth_patterns
        } else {
            t().no_drum_patterns
        };
        let drawn = draw_shortened(ui, rect, text, font, DIM_TEXT);
        log_text(text, rect, drawn, false);
        return None;
    }
    egui::ScrollArea::vertical()
        .max_height(LIST_ROWS * size.y)
        .show(ui, |ui| {
            for name in names {
                let (_, rect) = ui.allocate_space(size);
                let response = ui.interact(rect, Id::new(("pattern-row", name)), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                if response.hovered() {
                    ui.painter().rect_filled(rect, corner_radius(s), STEP_OFF);
                }
                let room = rect.shrink2(Vec2::new(5.0 * s, 0.0));
                draw_shortened(ui, room, name, font.clone(), TEXT);
                if response.clicked() {
                    chosen = Some(name.clone());
                }
            }
        });
    chosen
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::state::STATE_VERSION;

    /// A folder of the test's own for the saved patterns, which isn't there yet.
    pub fn test_folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("drumany-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dir = dir.join("Patterns");
        TEST_FOLDER.with(|folder| *folder.borrow_mut() = dir.clone());
        dir
    }

    fn full(pattern: &Pattern, p: usize) {
        let slot = pattern.slot(p);
        slot.clear();
        slot.set_step(2, 5, true);
        slot.set_step(15, 31, true);
        slot.set_ratchet(2, 5, 3);
        slot.set_row_accent(2, 5, true);
        slot.set_accent(7, true);
        slot.set_step_velocity(2, 5, 33);
        slot.set_step_gate(15, 31, 400);
        slot.set_length(27);
        slot.set_row_length(3, 5);
        slot.set_rate(crate::rate::parse("1/8T"));
    }

    #[test]
    fn a_saved_pattern_comes_back_whole_into_any_pattern() {
        let dir = test_folder("whole");
        let pattern = Pattern::default();
        full(&pattern, 2);
        pattern.slot(2).set_bars(8);
        assert!(list(&dir, false).is_empty());
        save(&dir, "Groove ÅÄÖ", &pattern, 2).unwrap();
        assert_eq!(list(&dir, false), ["Groove ÅÄÖ"]);

        // Into another instance's F, whose rows and Auto-Advance settings stay.
        let other = Pattern::default();
        other.slot(5).set_bars(2);
        other.slot(5).set_in_chain(true);
        other.set_note(0, 99);
        let mut library = LibraryUi::default();
        assert_eq!(library.load("Groove ÅÄÖ", &other, 5), None);
        let mut expected = pattern.slot(2).snapshot();
        (expected.bars, expected.in_chain) = (2, true);
        assert_eq!(other.slot(5).snapshot(), expected);
        assert_eq!(other.notes()[0], 99);
        // The star: changed since.
        assert_eq!(library.shown_name(&other, 5), "Groove ÅÄÖ");
        other.slot(5).set_bars(3);
        assert_eq!(library.shown_name(&other, 5), "Groove ÅÄÖ");
        other.slot(5).set_step(0, 0, true);
        assert_eq!(library.shown_name(&other, 5), "Groove ÅÄÖ*");
        assert_eq!(library.shown_name(&other, 0), "–");
        // Nothing else left in the folder.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn the_list_has_the_modes_own_patterns_in_order() {
        let dir = test_folder("list");
        let pattern = Pattern::default();
        for name in ["b", "A", "c"] {
            save(&dir, name, &pattern, 0).unwrap();
        }
        pattern.set_synth(true);
        save(&dir, "Bass", &pattern, 0).unwrap();
        std::fs::write(dir.join("broken.drumany"), "{").unwrap();
        std::fs::write(dir.join("other.drumany"), r#"{"patterns":[{"steps":[]}]}"#).unwrap();
        std::fs::write(dir.join("song.mid"), "").unwrap();
        assert_eq!(list(&dir, false), ["A", "b", "c"]);
        assert_eq!(list(&dir, true), ["Bass"]);
    }

    #[test]
    fn a_file_that_is_no_pattern_changes_nothing() {
        let dir = test_folder("broken");
        std::fs::create_dir_all(&dir).unwrap();
        let pattern = Pattern::default();
        let before = pattern.slot(0).snapshot();
        for text in [
            "",
            "[]",
            r#"{"format":"drumany-pattern"}"#,
            r#"{"format":"drumany-pattern","patterns":[]}"#,
            r#"{"format":"drumany-pattern","patterns":[7]}"#,
            r#"{"format":"x","version":18,"patterns":[{"steps":[1]}]}"#,
        ] {
            std::fs::write(dir.join("x.drumany"), text).unwrap();
            let mut library = LibraryUi::default();
            assert!(library.load("x", &pattern, 0).is_some(), "{text}");
        }
        let mut library = LibraryUi::default();
        assert!(library.load("gone", &pattern, 0).is_some());
        assert_eq!(pattern.slot(0).snapshot(), before);
    }

    /// The format, as written today: files must load in every later version.
    #[test]
    fn the_file_is_the_states_own_fields() {
        let pattern = Pattern::default();
        full(&pattern, 1);
        let json = to_json(&pattern, 1);
        assert_eq!(json["format"], "drumany-pattern");
        assert_eq!(json["version"], STATE_VERSION);
        assert_eq!(json["mode"], "drums");
        assert_eq!(json["patterns"].as_array().unwrap().len(), 1);
        assert_eq!(json["patterns"][0]["steps"][2], 1 << 5);
        assert!(json["patterns"][0].get("bars").is_none());
        // A step, and all the rest left out: defaults, never the new instance's beat.
        let saved = parse(
            br#"{"format":"drumany-pattern","version":18,
                "patterns":[{"steps":[0,2,0,0,0,0,0,0,0,0,0,0,0,0,0,0]}]}"#,
        )
        .unwrap();
        let mut expected = SlotState::empty();
        expected.steps[1] = 2;
        expected.in_chain = saved.slot.in_chain;
        assert_eq!(saved.slot, expected);
    }

    #[test]
    fn a_name_is_always_a_file_in_the_folder() {
        for (typed, name) in [
            ("Groove 1", Some("Groove 1")),
            ("  v1.2 ", Some("v1.2")),
            ("../../etc", Some("etc")),
            ("a/b\\c:d*e?f\"g<h>i|j", Some("abcdefghij")),
            (".hidden", Some("hidden")),
            ("end. .", Some("end")),
            ("Åska 🥁", Some("Åska 🥁")),
            (" .. ", None),
            ("", None),
        ] {
            assert_eq!(clean_name(typed).as_deref(), name, "{typed:?}");
        }
        assert_eq!(clean_name(&"x".repeat(200)).unwrap().len(), MAX_NAME_CHARS);
    }

    #[test]
    fn a_taken_name_is_asked_about_before_it_is_replaced() {
        let dir = test_folder("taken");
        let pattern = Pattern::default();
        let mut library = LibraryUi::default();
        let typed = |text: &str| {
            Some(Naming {
                text: text.into(),
                started: true,
                replace: None,
            })
        };
        library.naming = typed(" ");
        assert!(library.save_typed(&pattern, 0).is_some() && library.naming.is_some());
        library.naming = typed("One");
        library.save_typed(&pattern, 0);
        assert!(library.naming.is_none());
        let first = std::fs::read(dir.join("One.drumany")).unwrap();

        full(&pattern, 0);
        library.naming = typed("One");
        library.save_typed(&pattern, 0);
        assert!(library.naming.is_some());
        assert_eq!(std::fs::read(dir.join("One.drumany")).unwrap(), first);
        library.save_typed(&pattern, 0);
        assert!(library.naming.is_none());
        assert_ne!(std::fs::read(dir.join("One.drumany")).unwrap(), first);
        assert_eq!(library.shown_name(&pattern, 0), "One");
    }

    #[test]
    fn after_undo_the_name_is_the_one_before_the_load() {
        let dir = test_folder("undone");
        let pattern = Pattern::default();
        save(&dir, "One", &pattern, 0).unwrap();
        full(&pattern, 0);
        let mine = pattern.slot(0).snapshot();
        let mut library = LibraryUi::default();
        library.load("One", &pattern, 0);
        assert_eq!(library.shown_name(&pattern, 0), "One");
        pattern.slot(0).set(&mine);
        assert_eq!(library.shown_name(&pattern, 0), "–");
    }
}
