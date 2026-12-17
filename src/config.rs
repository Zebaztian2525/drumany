//! Settings shared by every Drumany instance, outside the plugin state: `config.json` in the
//! system's folder for settings:
//!
//! - Linux: `$XDG_CONFIG_HOME/drumany`, normally `~/.config/drumany`
//! - Windows: `%APPDATA%\drumany`
//! - macOS: `~/Library/Application Support/drumany`
//!
//! The last import and export folders, the language, help tips on or off, family colours (on or
//! off, and the user's own colours), the favorite MIDI files and saved patterns, the velocity lane's height and the
//! grid's hidden columns.
//!
//! GUI thread only. Reading is tolerant (a missing or broken file means defaults), and writing
//! keeps keys it doesn't know about. Tests use a settings map in memory instead of the file.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

const LAST_IMPORT_DIR: &str = "last_import_dir";
const LAST_EXPORT_DIR: &str = "last_export_dir";
const LANGUAGE: &str = "language";
const HELP_TIPS: &str = "help_tips";
const FAMILY_COLOURS: &str = "family_colours";
const OWN_FAMILY_COLOURS: &str = "own_family_colours";
const FAVORITES: &str = "favorites";
const FAVORITE_PATTERNS: &str = "favorite_patterns";
const VELOCITY_LANE_ROWS: &str = "velocity_lane_rows";
const HIDDEN_COLUMNS: &str = "hidden_columns";

/// The user's home folder (`/` if there is none).
pub fn home_dir() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// The user's music folder: the one the system names (Linux: `user-dirs.dirs`, where it can be
/// called "Musik"), else `Music` in the home folder.
#[cfg_attr(test, allow(dead_code))]
pub fn music_dir() -> PathBuf {
    let home = home_dir();
    let named = (!cfg!(windows) && !cfg!(target_os = "macos"))
        .then(|| std::fs::read_to_string(config_dir().join("user-dirs.dirs")).ok())
        .flatten()
        .and_then(|text| named_music_dir(&text, &home));
    named.unwrap_or_else(|| home.join("Music"))
}

/// `XDG_MUSIC_DIR="$HOME/Musik"` in `text`. The home folder itself means there is none.
fn named_music_dir(text: &str, home: &Path) -> Option<PathBuf> {
    let value = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("XDG_MUSIC_DIR="))?
        .trim()
        .trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    (path.is_absolute() && path != home).then_some(path)
}

/// An absolute path from environment variable `var`.
fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// The system's folder for settings (see the module docs).
fn config_dir() -> PathBuf {
    if cfg!(windows) {
        env_dir("APPDATA").unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
    } else if cfg!(target_os = "macos") {
        home_dir().join("Library").join("Application Support")
    } else {
        env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home_dir().join(".config"))
    }
}

#[cfg_attr(test, allow(dead_code))]
fn config_file() -> PathBuf {
    config_dir().join("drumany").join("config.json")
}

#[cfg(not(test))]
fn read() -> Map<String, Value> {
    std::fs::read(config_file())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| match value {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default()
}

#[cfg(not(test))]
fn save(map: Map<String, Value>) {
    let file = config_file();
    let Some(parent) = file.parent() else { return };
    let Ok(json) = serde_json::to_vec_pretty(&Value::Object(map)) else {
        return;
    };
    // Write a temporary file and rename it, so another instance never reads half a file.
    let temp = parent.join(format!("config.json.{}.tmp", std::process::id()));
    let _ = std::fs::create_dir_all(parent)
        .and_then(|_| std::fs::write(&temp, json))
        .and_then(|_| std::fs::rename(&temp, &file));
}

#[cfg(test)]
thread_local! {
    static TEST_CONFIG: std::cell::RefCell<Map<String, Value>> = Default::default();
}

#[cfg(test)]
fn read() -> Map<String, Value> {
    TEST_CONFIG.with(|config| config.borrow().clone())
}

#[cfg(test)]
fn save(map: Map<String, Value>) {
    TEST_CONFIG.with(|config| *config.borrow_mut() = map);
}

/// Set `key` to `value`. Errors are ignored: these are conveniences.
fn write(key: &str, value: Value) {
    let mut map = read();
    if map.get(key) == Some(&value) {
        return;
    }
    map.insert(key.into(), value);
    save(map);
}

/// A saved folder, if it still exists.
fn dir(key: &str) -> Option<PathBuf> {
    read()
        .get(key)
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
}

fn set_dir(key: &str, dir: &Path) {
    if let Some(dir) = dir.to_str() {
        write(key, dir.into());
    }
}

/// The folder the import browser was last in, if it still exists.
pub fn last_import_dir() -> Option<PathBuf> {
    dir(LAST_IMPORT_DIR)
}

/// Remember the import browser's folder.
pub fn set_last_import_dir(dir: &Path) {
    set_dir(LAST_IMPORT_DIR, dir);
}

/// The folder the last export went to, if it still exists.
pub fn last_export_dir() -> Option<PathBuf> {
    dir(LAST_EXPORT_DIR)
}

/// Remember the export folder.
pub fn set_last_export_dir(dir: &Path) {
    set_dir(LAST_EXPORT_DIR, dir);
}

/// The language code saved ("EN", "SV"), if any.
#[cfg_attr(test, allow(dead_code))]
pub fn language() -> Option<String> {
    read()
        .get(LANGUAGE)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[cfg_attr(test, allow(dead_code))]
pub fn set_language(code: &str) {
    write(LANGUAGE, code.into());
}

/// Whether help tips are on, if saved.
#[cfg_attr(test, allow(dead_code))]
pub fn help_tips() -> Option<bool> {
    read().get(HELP_TIPS).and_then(Value::as_bool)
}

#[cfg_attr(test, allow(dead_code))]
pub fn set_help_tips(on: bool) {
    write(HELP_TIPS, on.into());
}

/// The velocity lane's height in row heights, if saved.
pub fn velocity_lane_rows() -> Option<f32> {
    read()
        .get(VELOCITY_LANE_ROWS)
        .and_then(Value::as_f64)
        .map(|rows| rows as f32)
        .filter(|rows| rows.is_finite())
}

#[cfg_attr(test, allow(dead_code))]
pub fn set_velocity_lane_rows(rows: f32) {
    // Two decimals are plenty, and keep the file tidy.
    let rows = (rows as f64 * 100.0).round() / 100.0;
    write(VELOCITY_LANE_ROWS, rows.into());
}

/// The grid columns the user hid (see [`crate::columns`]), by name.
pub fn hidden_columns() -> Vec<String> {
    read()
        .get(HIDDEN_COLUMNS)
        .and_then(Value::as_array)
        .map(|keys| {
            keys.iter()
                .filter_map(|key| key.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg_attr(test, allow(dead_code))]
pub fn set_hidden_columns(keys: &[String]) {
    write(
        HIDDEN_COLUMNS,
        Value::Array(keys.iter().cloned().map(Value::from).collect()),
    );
}

/// Whether lit steps take their family's colour, if saved.
#[cfg_attr(test, allow(dead_code))]
pub fn family_colours() -> Option<bool> {
    read().get(FAMILY_COLOURS).and_then(Value::as_bool)
}

#[cfg_attr(test, allow(dead_code))]
pub fn set_family_colours(on: bool) {
    write(FAMILY_COLOURS, on.into());
}

/// The user's own family colours, as saved: family key ("kick") → "#rrggbb". Entries that aren't
/// such a colour are left out.
#[cfg_attr(test, allow(dead_code))]
pub fn own_family_colours() -> Vec<(String, [u8; 3])> {
    read()
        .get(OWN_FAMILY_COLOURS)
        .and_then(Value::as_object)
        .map(|colours| {
            colours
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), parse_hex(value.as_str()?)?)))
                .collect()
        })
        .unwrap_or_default()
}

/// Save the user's own family colours (family key, colour); none removes the key.
#[cfg_attr(test, allow(dead_code))]
pub fn set_own_family_colours(colours: &[(&str, [u8; 3])]) {
    if colours.is_empty() {
        let mut map = read();
        if map.remove(OWN_FAMILY_COLOURS).is_some() {
            save(map);
        }
        return;
    }
    let colours: Map<String, Value> = colours
        .iter()
        .map(|&(key, [r, g, b])| (key.to_owned(), format!("#{r:02x}{g:02x}{b:02x}").into()))
        .collect();
    write(OWN_FAMILY_COLOURS, Value::Object(colours));
}

/// "#rrggbb" (or "rrggbb") as its three bytes.
fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// The favorite MIDI files (full paths), in the order they were starred.
pub fn favorites() -> Vec<PathBuf> {
    read()
        .get(FAVORITES)
        .and_then(Value::as_array)
        .map(|paths| {
            paths
                .iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

pub fn set_favorites(paths: &[PathBuf]) {
    let paths: Vec<Value> = paths
        .iter()
        .filter_map(|path| path.to_str())
        .map(Value::from)
        .collect();
    write(FAVORITES, Value::Array(paths));
}

/// The names of the favorite saved patterns, in the order they were starred.
pub fn favorite_patterns() -> Vec<String> {
    let map = read();
    let names = map.get(FAVORITE_PATTERNS).and_then(Value::as_array);
    names.map_or_else(Vec::new, |names| {
        let names = names.iter().filter_map(Value::as_str);
        names.map(str::to_owned).collect()
    })
}

pub fn set_favorite_patterns(names: &[String]) {
    let names = names.iter().map(|name| name.as_str().into()).collect();
    write(FAVORITE_PATTERNS, Value::Array(names));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_keep_each_other() {
        set_language("SV");
        set_help_tips(false);
        set_family_colours(true);
        let paths = [PathBuf::from("/a/b.mid"), PathBuf::from("/c/d e.mid")];
        set_favorites(&paths);
        assert_eq!(favorites(), paths);
        assert!(favorite_patterns().is_empty());
        set_favorite_patterns(&["Groove Å".into()]);
        assert_eq!(favorite_patterns(), ["Groove Å"]);
        assert_eq!(language().as_deref(), Some("SV"));
        set_favorites(&[]);
        assert!(favorites().is_empty());
        assert_eq!(language().as_deref(), Some("SV"));
        assert_eq!(help_tips(), Some(false));
        assert_eq!(family_colours(), Some(true));
    }

    #[test]
    fn own_family_colours_are_saved_as_hex_and_bad_ones_are_skipped() {
        assert!(own_family_colours().is_empty());
        set_language("SV");
        set_own_family_colours(&[("kick", [0x12, 0xab, 0xff]), ("tom", [0, 0, 0])]);
        assert_eq!(
            read()[OWN_FAMILY_COLOURS],
            serde_json::json!({"kick": "#12abff", "tom": "#000000"})
        );
        let mut saved = own_family_colours();
        saved.sort();
        assert_eq!(
            saved,
            [
                ("kick".into(), [0x12, 0xab, 0xff]),
                ("tom".into(), [0, 0, 0])
            ]
        );
        // Edited by hand: what can't be read is left out.
        write(
            OWN_FAMILY_COLOURS,
            serde_json::json!({"kick": "12ABFF", "snare": "#12345", "hihat": 7, "tom": "#gg0000"}),
        );
        assert_eq!(own_family_colours(), [("kick".into(), [0x12, 0xab, 0xff])]);
        // None: the key goes, the rest stays.
        set_own_family_colours(&[]);
        assert!(!read().contains_key(OWN_FAMILY_COLOURS));
        assert_eq!(language().as_deref(), Some("SV"));
    }

    #[test]
    fn hidden_columns_are_saved_by_name() {
        assert!(hidden_columns().is_empty(), "all shown by default");
        set_language("EN");
        set_hidden_columns(&["velocity".into(), "channel".into()]);
        assert_eq!(
            read()[HIDDEN_COLUMNS],
            serde_json::json!(["velocity", "channel"])
        );
        assert_eq!(hidden_columns(), ["velocity", "channel"]);
        // Edited by hand: what isn't a name is left out.
        write(HIDDEN_COLUMNS, serde_json::json!(["note", 3]));
        assert_eq!(hidden_columns(), ["note"]);
        assert_eq!(language().as_deref(), Some("EN"));
    }

    #[test]
    fn the_music_folder_is_the_one_the_system_names() {
        let home = Path::new("/home/x");
        let named = |text: &str| named_music_dir(text, home);
        let musik = Some(PathBuf::from("/home/x/Musik"));
        assert_eq!(named("# dirs\nXDG_MUSIC_DIR=\"$HOME/Musik\"\n"), musik);
        let disk = Some(PathBuf::from("/disk/music"));
        assert_eq!(named("XDG_MUSIC_DIR=\"/disk/music\""), disk);
        for none in ["", "XDG_MUSIC_DIR=\"$HOME/\"", "XDG_MUSIC_DIR=\"music\""] {
            assert_eq!(named(none), None, "{none}");
        }
    }

    #[test]
    fn the_settings_folder_is_the_systems() {
        let dir = config_dir();
        assert!(dir.is_absolute());
        if cfg!(target_os = "linux") && std::env::var_os("XDG_CONFIG_HOME").is_none() {
            assert_eq!(dir, home_dir().join(".config"));
        }
        assert!(config_file().ends_with("drumany/config.json"));
    }
}
