//! Dragging patterns out of Drumany as MIDI files: a pattern button A–H, or the A–H handle in
//! the PATTERN panel, dragged onto Bitwig's timeline or a launcher slot gives a MIDI clip.
//!
//! When the pointer has moved [`DRAG_START_DISTANCE`] with the button down, the pattern is
//! written to a temporary .mid file, "Drumany A.mid" (or "Drumany A–H.mid"), with what Export
//! writes for the rows' notes with swing baked in ([`crate::midi_export`]): each row on its
//! channel, Humanize, Drift and Chaos left out. The file is then dragged with
//! `egui_baseview::start_file_drag`. Before each new file, and when the editor opens, files left
//! by earlier drags are deleted.
//!
//! On Linux (X11) and Windows; not yet on macOS, where the buttons are only buttons and the handle
//! isn't shown.

use crate::midi_export::{self, Layout, Options, Settings, Which};
use crate::pattern::PATTERN_NAMES;
use crate::DrumanyParams;
use nih_plug_egui::egui::{self, Pos2};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How far the pointer moves with the button down before a press becomes a drag: egui's own
/// distance for a click, so a press is always one or the other.
pub const DRAG_START_DISTANCE: f32 = 6.0;
/// Files from earlier drags older than this are deleted (younger ones may still be read by
/// Bitwig, or belong to another Drumany's drag).
const KEEP_FOR: Duration = Duration::from_secs(60);

/// Can patterns be dragged out here?
pub fn supported() -> bool {
    egui_baseview::file_drag_supported()
}

/// Has a press that started at `origin` moved far enough to start a drag?
pub fn past_start(origin: Pos2, pointer: Pos2) -> bool {
    origin.distance(pointer) > DRAG_START_DISTANCE
}

/// Has the press on `response` just moved far enough to become a drag? Once per press:
/// `started` remembers it until the button is up again.
pub fn starts(ui: &egui::Ui, response: &egui::Response, started: &mut bool) -> bool {
    let (down, origin, pointer) = ui.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.latest_pos(),
        )
    });
    if !down {
        *started = false;
        return false;
    }
    if *started || !response.is_pointer_button_down_on() {
        return false;
    }
    let (Some(origin), Some(pointer)) = (origin, pointer) else {
        return false;
    };
    *started = past_start(origin, pointer);
    *started
}

/// The folder the dragged files are written to (in tests, one of the test run's own).
pub fn folder() -> PathBuf {
    #[cfg(test)]
    return std::env::temp_dir().join(format!("drumany-test-{}-drag", std::process::id()));
    #[cfg(not(test))]
    std::env::temp_dir().join("drumany-drag")
}

/// "Drumany A.mid", or "Drumany A–H.mid".
pub fn file_name(which: Which) -> String {
    match which {
        Which::Pattern(p) => format!("Drumany {}.mid", PATTERN_NAMES[p]),
        Which::All => format!(
            "Drumany {}–{}.mid",
            PATTERN_NAMES[0],
            PATTERN_NAMES[PATTERN_NAMES.len() - 1]
        ),
    }
}

/// The file's contents: Export with the rows' notes and swing baked in.
pub fn contents(params: &DrumanyParams, which: Which) -> Vec<u8> {
    let options = Options {
        which,
        layout: Layout::Rows,
        swing: true,
    };
    midi_export::write(&params.pattern, &Settings::of(params), options)
}

/// Write `which` to its file in `dir` (made if missing), after deleting old drag files there.
pub fn write(params: &DrumanyParams, which: Which, dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    clean(dir, KEEP_FOR);
    let path = dir.join(file_name(which));
    std::fs::write(&path, contents(params, which))?;
    Ok(path)
}

/// Delete the .mid files in `dir` that are older than `keep_for`. Anything else is left alone.
pub fn clean(dir: &Path, keep_for: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > keep_for);
        if old && crate::import_panel::is_midi_file(&path) && path.is_file() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// When the editor opens: delete what earlier drags left.
pub fn clean_up() {
    if supported() {
        clean(&folder(), KEEP_FOR);
    }
}

/// Write `which` and start dragging it. Returns an error to show if the file can't be written.
pub fn start(ctx: &egui::Context, params: &DrumanyParams, which: Which) -> Result<(), String> {
    let path = write(params, which, &folder())
        .map_err(|e| (crate::i18n::t().could_not_write_file)(&e.to_string()))?;
    #[cfg(test)]
    STARTED.with(|started| started.borrow_mut().push(path.clone()));
    egui_baseview::start_file_drag(ctx, vec![path]);
    Ok(())
}

#[cfg(test)]
thread_local! {
    static STARTED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Tests: the files dragged since the last call.
#[cfg(test)]
pub fn take_started() -> Vec<PathBuf> {
    STARTED.with(|started| std::mem::take(&mut *started.borrow_mut()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi_import::{self, BarRange, Mode};
    use std::time::SystemTime;

    /// A fresh, empty folder for one test.
    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("drumany-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_press_becomes_a_drag_only_past_the_click_distance() {
        let origin = Pos2::new(100.0, 50.0);
        assert!(!past_start(origin, origin));
        assert!(!past_start(origin, Pos2::new(106.0, 50.0)), "still a click");
        assert!(!past_start(origin, Pos2::new(104.0, 54.0)));
        assert!(past_start(origin, Pos2::new(106.5, 50.0)));
        assert!(past_start(origin, Pos2::new(95.0, 46.0)));
    }

    #[test]
    fn files_are_named_after_the_pattern() {
        assert_eq!(file_name(Which::Pattern(0)), "Drumany A.mid");
        assert_eq!(file_name(Which::Pattern(7)), "Drumany H.mid");
        assert_eq!(file_name(Which::All), "Drumany A–H.mid");
    }

    #[test]
    fn the_file_is_the_export_with_swing_and_reads_back_on_its_channels() {
        let params = DrumanyParams::default();
        let pattern = &params.pattern;
        pattern.slot(2).clear();
        pattern.slot(2).set_step(0, 0, true);
        pattern.slot(2).set_step(1, 5, true);
        pattern.set_channel(1, 9);
        let dir = test_dir("contents");
        let path = write(&params, Which::Pattern(2), &dir).unwrap();
        assert_eq!(path, dir.join("Drumany C.mid"));
        let bytes = std::fs::read(&path).unwrap();
        let export = midi_export::write(
            pattern,
            &Settings::of(&params),
            Options {
                which: Which::Pattern(2),
                layout: Layout::Rows,
                swing: true,
            },
        );
        assert_eq!(bytes, export, "what Export writes, swing baked in");

        // Drumany's own import gives back the rows and their channels.
        let file = midi_import::read(&bytes).unwrap();
        let imported = midi_import::build(&file, Mode::Auto, &[BarRange::default()]);
        assert_eq!(imported.channels.map(|c| c[1]), Some(9));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn all_patterns_go_in_one_file_two_bars_each() {
        let params = DrumanyParams::default();
        let bytes = contents(&params, Which::All);
        let file = midi_import::read(&bytes).unwrap();
        assert_eq!(file.bars, 8 * midi_export::BARS_EACH);
    }

    #[test]
    fn old_drag_files_are_cleaned_and_the_rest_left_alone() {
        let dir = test_dir("clean");
        std::fs::create_dir_all(&dir).unwrap();
        let old = SystemTime::now() - Duration::from_secs(600);
        let make = |name: &str, modified: SystemTime| {
            let path = dir.join(name);
            std::fs::write(&path, b"x").unwrap();
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(modified)
                .unwrap();
            path
        };
        let old_mid = make("Drumany A.mid", old);
        let new_mid = make("Drumany B.mid", SystemTime::now());
        let old_other = make("notes.txt", old);

        // A new drag: the old file goes, the new one and the other kind of file stay.
        let params = DrumanyParams::default();
        let written = write(&params, Which::Pattern(3), &dir).unwrap();
        assert!(!old_mid.exists());
        assert!(new_mid.exists() && old_other.exists() && written.exists());

        // Writing the same pattern again replaces its file.
        let again = write(&params, Which::Pattern(3), &dir).unwrap();
        assert_eq!(again, written);
        let _ = std::fs::remove_dir_all(dir);
    }
}
