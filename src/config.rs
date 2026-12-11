//! Settings shared by every Drumany instance, outside the plugin state:
//! `$XDG_CONFIG_HOME/drumany/config.json` (normally `~/.config/drumany/config.json`). The last
//! import folder and the language.
//!
//! GUI thread only. Reading is tolerant (a missing or broken file means defaults), and writing
//! keeps keys it doesn't know about.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

const LAST_DIR: &str = "last_import_dir";
const LANGUAGE: &str = "language";

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home_dir().join(".config"))
}

fn config_file() -> PathBuf {
    config_dir().join("drumany").join("config.json")
}

fn read() -> Map<String, Value> {
    let read_file = |path: PathBuf| {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|value| match value {
                Value::Object(map) => Some(map),
                _ => None,
            })
    };
    read_file(config_file()).unwrap_or_default()
}

/// Set `key` to `value`. Errors are ignored: these are conveniences.
fn write(key: &str, value: &str) {
    let mut map = read();
    if map.get(key).and_then(Value::as_str) == Some(value) {
        return;
    }
    map.insert(key.into(), value.into());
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

/// The folder the import browser was last in, if it still exists.
pub fn last_import_dir() -> Option<PathBuf> {
    read()
        .get(LAST_DIR)
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
}

/// Remember the import browser's folder.
pub fn set_last_import_dir(dir: &Path) {
    if let Some(dir) = dir.to_str() {
        write(LAST_DIR, dir);
    }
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
    write(LANGUAGE, code);
}
