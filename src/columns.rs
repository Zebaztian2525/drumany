//! The grid's row controls as columns the user can hide (M S V G P ▶ Note Acc L Ch), for more room
//! for the steps. M and S always stay. Kept in `config.json` for every Drumany.

use crate::i18n::t;
use nih_plug_egui::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Mute,
    Solo,
    Velocity,
    Gate,
    Pan,
    Preview,
    Note,
    AccentNote,
    Length,
    Channel,
}

impl Column {
    /// In the order they stand, left to right.
    pub const ALL: [Column; 10] = [
        Column::Mute,
        Column::Solo,
        Column::Velocity,
        Column::Gate,
        Column::Pan,
        Column::Preview,
        Column::Note,
        Column::AccentNote,
        Column::Length,
        Column::Channel,
    ];

    pub fn index(self) -> usize {
        Column::ALL.iter().position(|&c| c == self).unwrap()
    }

    /// Its name in `config.json`.
    pub fn key(self) -> &'static str {
        match self {
            Column::Mute => "mute",
            Column::Solo => "solo",
            Column::Velocity => "velocity",
            Column::Gate => "gate",
            Column::Pan => "pan",
            Column::Preview => "preview",
            Column::Note => "note",
            Column::AccentNote => "accent_note",
            Column::Length => "length",
            Column::Channel => "channel",
        }
    }

    pub fn from_key(key: &str) -> Option<Column> {
        Column::ALL.into_iter().find(|c| c.key() == key)
    }

    /// M and S are too important to hide.
    pub fn can_hide(self) -> bool {
        !matches!(self, Column::Mute | Column::Solo)
    }

    /// Its line in the column menu: the heading and what it is.
    pub fn menu_label(self) -> &'static str {
        t().column_names[self.index()]
    }
}

/// Which columns are shown. All of them by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Columns {
    shown: [bool; 10],
}

impl Default for Columns {
    fn default() -> Self {
        Columns { shown: [true; 10] }
    }
}

impl Columns {
    /// The columns as `config.json` has them (the hidden ones), or all of them.
    pub fn load() -> Columns {
        Columns::from_hidden(&crate::config::hidden_columns())
    }

    pub fn from_hidden(hidden: &[String]) -> Columns {
        let mut columns = Columns::default();
        for column in hidden.iter().filter_map(|key| Column::from_key(key)) {
            columns.set(column, false);
        }
        columns
    }

    pub fn hidden_keys(&self) -> Vec<String> {
        Column::ALL
            .into_iter()
            .filter(|&c| !self.is_shown(c))
            .map(|c| c.key().to_owned())
            .collect()
    }

    pub fn is_shown(&self, column: Column) -> bool {
        self.shown[column.index()]
    }

    /// Shows or hides `column` (M and S stay).
    pub fn set(&mut self, column: Column, shown: bool) {
        if column.can_hide() {
            self.shown[column.index()] = shown;
        }
    }

    /// Shown, in this mode: synth mode has no Acc column.
    pub fn is_drawn(&self, column: Column, synth: bool) -> bool {
        self.is_shown(column) && !(synth && column == Column::AccentNote)
    }
}

/// The menu's checks, one per column (M and S checked and greyed). Returns true when one changed.
pub fn menu(ui: &mut egui::Ui, columns: &mut Columns, synth: bool) -> bool {
    #[cfg(test)]
    MENU_SHOWN.set(true);
    let mut changed = false;
    for column in Column::ALL {
        let mut shown = columns.is_shown(column);
        let enabled = column.can_hide() && !(synth && column == Column::AccentNote);
        if ui
            .add_enabled(
                enabled,
                egui::Checkbox::new(&mut shown, column.menu_label()),
            )
            .changed()
        {
            columns.set(column, shown);
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
thread_local! {
    /// Tests: whether the column menu was drawn.
    pub static MENU_SHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_columns_round_trip_and_mute_and_solo_always_stay() {
        let mut columns = Columns::default();
        assert!(Column::ALL.into_iter().all(|c| columns.is_shown(c)));
        columns.set(Column::Velocity, false);
        columns.set(Column::Channel, false);
        columns.set(Column::Mute, false);
        assert!(columns.is_shown(Column::Mute));
        assert_eq!(columns.hidden_keys(), ["velocity", "channel"]);
        let back = Columns::from_hidden(&[
            "velocity".into(),
            "channel".into(),
            "solo".into(),
            "nonsense".into(),
        ]);
        assert_eq!(back, columns);
        // Synth mode never draws Acc.
        assert!(columns.is_drawn(Column::AccentNote, false));
        assert!(!columns.is_drawn(Column::AccentNote, true));
    }
}
