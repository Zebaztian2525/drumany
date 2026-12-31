//! Saved form of the pattern, with a format version and tolerant loading.
//!
//! Loading never fails as a whole: every field is read on its own, and a field that is missing
//! or can't be read falls back to its default without affecting the others. Arrays that are too
//! short keep the defaults for the missing rows; extra entries are ignored.

use crate::midi_control::{Quantize, MAX_BASE_NOTE};
use crate::pattern::{
    clamp_name, default_names, DEFAULT_BARS, DEFAULT_NOTES, DEFAULT_PATTERN_LENGTH, DEFAULT_STEPS,
    MAX_BARS, NUM_PATTERNS, NUM_ROWS, NUM_STEPS,
};
use crate::play_mode::PlayMode;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// Version of the saved pattern format.
///
/// - 1: no `version` field (everything saved up to and including the Humanize step).
/// - 2: adds `version`. Same fields as version 1.
/// - 3: adds `velocities` (per step, 0 = follow Velocity Normal) and `names` (per row).
/// - 4: 16 rows × 32 steps (was 8 × 16). Bit masks and arrays are wider.
/// - 5: eight patterns A–H. `steps`, `accent`, `ratchets` and `velocities` move into
///   `patterns[n]`, each with its own `length`, `bars` and `in_chain`. Notes, names, mute and
///   solo stay shared. Adds `playing`, `auto_advance` and `follow`.
/// - 6: MIDI pattern control: `midi_control`, `midi_latch`, `midi_quantize` ("bar", "step",
///   "direct"), `midi_base_note` and `midi_thru`. Older states get the defaults (off, Gate, bar,
///   note 0, through on).
/// - 7: per-row lengths (polymeter): `row_lengths` in each of `patterns[n]`, 0–32, where 0 =
///   follow the pattern's length. Older states get 0 everywhere and play exactly as before.
/// - 8: per-pattern Rate: `rate` in each of `patterns[n]`, 0 = follow the Rate parameter, 1–5 =
///   ¼, ½, 1, 2, 3 (1.5 came in version 12). Older states get 0 (follow) everywhere.
/// - 9: not used.
/// - 10: per-row accent note: `accent_notes`, shared by all patterns like `notes`, a note 0–127
///   or null = none. On an accent step a row with one plays it instead of its note. Older states
///   get none everywhere.
/// - 11: per-row accents: `row_accents` in each of `patterns[n]`, a 32-bit step mask per row (only
///   on steps that are on). A step is accented if the pattern's `accent` or its row's accent is
///   on. Older states get none.
/// - 12: Rate 1.5× added between 1× and 2×. A pattern's `rate` is 0 = follow, 1–6 = ¼, ½, 1,
///   1.5, 2, 3. Older 4 and 5 (2× and 3×) become 5 and 6; `Plugin::filter_state` moves the Rate
///   parameter the same way (see [`older_rate_parameter`]).
/// - 13: per-row MIDI channel: `channels`, shared by all patterns like `notes`, 1–16. Older states
///   get channel 1 everywhere.
///
/// - 14: Rate as note values. A pattern's `rate` is 0 = follow, 1–9 = 1/1, 1/2, 1/4, 1/8, 1/8T,
///   1/16, 1/16T, 1/32, 1/32T. Older 1–6 (¼×, ½×, 1×, 1.5×, 2×, 3×) become the same speed:
///   3, 4, 6, 7, 8, 9; `Plugin::filter_state` moves the Rate parameter the same way (see
///   [`rate_before_note_values`]).
/// - 15: note length per step: `gates` in each of `patterns[n]`, per row and step a percent of
///   the time to the next hit, 5–800, or 0 = the default (90 %, as every note played before).
///   Older states get 0 everywhere and play exactly as before.
/// - 16: synth mode: `mode` ("drums" or "synth"), `synth_root` (a note 0–127), `synth_scale`
///   (see [`crate::synth::Scale::key`]) and `drum_notes` (the rows' notes kept for drum mode while
///   synth mode has its own). Older states are in drum mode with the defaults.
/// - 17: `reset_note`: the note that resets to step 1 (0–127), or null for none, and
///   `play_mode`: "transport", "free" or "note". Older states get none, and "transport".
/// - 18: `note_sync`: Note in synth mode follows the host's grid. Older states get false and play
///   exactly as before.
/// - 19: pan per step: `pans` in each of `patterns[n]`, per row and step −100 (left) to 100
///   (right), 0 = the middle. Older states get 0 everywhere and play exactly as before.
///
/// Bump this when fields are added or their meaning changes, and add the conversion to
/// [`migrate`].
pub const STATE_VERSION: u32 = 19;

/// Added to a pre-version-5 pattern by `Plugin::filter_state`: the Length parameter's value, which
/// becomes pattern A's own length. (The pattern field can't see the parameters otherwise.)
pub const LEGACY_LENGTH_KEY: &str = "legacy_length";
/// Length before version 5 when the state has no Length value: its default then.
pub const LEGACY_DEFAULT_LENGTH: u8 = 16;

/// Layout before version 4.
const V3_ROWS: usize = 8;
const V3_STEPS: usize = 16;

/// One of the patterns A–H.
#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct SlotState {
    /// Bit `n` = step `n`.
    pub steps: [u32; NUM_ROWS],
    pub accent: u32,
    /// Per row: bit `n` = step `n` is accented on this row only. Only set where the step is on.
    pub row_accents: [u32; NUM_ROWS],
    /// 2 bits per step, stored 0–3 = 1–4 hits.
    pub ratchets: [u64; NUM_ROWS],
    /// Per row and step: 1–127, or 0 = follow the global Velocity Normal.
    pub velocities: [[u8; NUM_STEPS]; NUM_ROWS],
    /// Per row and step: the note length in percent of the time to the next hit, 5–800, or 0 =
    /// the default (90 %).
    pub gates: [[u16; NUM_STEPS]; NUM_ROWS],
    /// Per row and step: pan, −100 (left) to 100 (right), 0 = the middle.
    pub pans: [[i8; NUM_STEPS]; NUM_ROWS],
    /// The pattern's own length in steps, 1–32. The Length parameter caps it.
    pub length: u8,
    /// Per row: its own length in steps, 1–32, or 0 = follow the pattern's length. The Length
    /// parameter caps it too.
    pub row_lengths: [u8; NUM_ROWS],
    /// The pattern's own Rate: 0 = follow the Rate parameter, 1–6 = Rate value 0–5 (¼ … 3).
    pub rate: u8,
    /// Auto-Advance: bars this pattern plays before the next one, 1–64.
    pub bars: u8,
    /// Auto-Advance: part of the chain.
    pub in_chain: bool,
}

impl SlotState {
    /// An empty pattern.
    pub fn empty() -> Self {
        Self {
            steps: [0; NUM_ROWS],
            accent: 0,
            row_accents: [0; NUM_ROWS],
            ratchets: [0; NUM_ROWS],
            velocities: [[0; NUM_STEPS]; NUM_ROWS],
            gates: [[0; NUM_STEPS]; NUM_ROWS],
            pans: [[0; NUM_STEPS]; NUM_ROWS],
            length: DEFAULT_PATTERN_LENGTH,
            row_lengths: [0; NUM_ROWS],
            rate: 0,
            bars: DEFAULT_BARS,
            in_chain: false,
        }
    }

    /// Pattern `index` of a new instance: A has the default beat and is in the chain.
    pub fn default_for(index: usize) -> Self {
        if index == 0 {
            Self {
                steps: DEFAULT_STEPS,
                in_chain: true,
                ..Self::empty()
            }
        } else {
            Self::empty()
        }
    }

    fn from_map(map: &Map<String, Value>, index: usize) -> Self {
        let mut slot = Self::default_for(index);
        read_array(map, "steps", &mut slot.steps, |v| {
            v.as_u64().map(|v| v as u32)
        });
        read(map, "accent", &mut slot.accent, |v| {
            v.as_u64().map(|v| v as u32)
        });
        read_array(map, "row_accents", &mut slot.row_accents, |v| {
            v.as_u64().map(|v| v as u32)
        });
        // Only on steps that are on.
        for (accents, steps) in slot.row_accents.iter_mut().zip(slot.steps) {
            *accents &= steps;
        }
        read_array(map, "ratchets", &mut slot.ratchets, Value::as_u64);
        if let Some(rows) = map.get("velocities").and_then(Value::as_array) {
            for (target, row) in slot.velocities.iter_mut().zip(rows) {
                if let Some(row) = row.as_array() {
                    for (slot, value) in target.iter_mut().zip(row) {
                        if let Some(velocity) = value.as_u64() {
                            *slot = velocity.min(127) as u8;
                        }
                    }
                }
            }
        }
        if let Some(rows) = map.get("gates").and_then(Value::as_array) {
            for (target, row) in slot.gates.iter_mut().zip(rows) {
                if let Some(row) = row.as_array() {
                    for (slot, value) in target.iter_mut().zip(row) {
                        if let Some(gate) = value.as_u64() {
                            *slot = crate::pattern::clamp_gate(gate.min(u16::MAX as u64) as u16);
                        }
                    }
                }
            }
        }
        if let Some(rows) = map.get("pans").and_then(Value::as_array) {
            let max = crate::pattern::MAX_PAN as i64;
            for (target, row) in slot.pans.iter_mut().zip(rows) {
                for (slot, value) in target.iter_mut().zip(row.as_array().into_iter().flatten()) {
                    if let Some(pan) = value.as_i64() {
                        *slot = pan.clamp(-max, max) as i8;
                    }
                }
            }
        }
        read(map, "length", &mut slot.length, |v| {
            v.as_u64().map(|v| v.clamp(1, NUM_STEPS as u64) as u8)
        });
        read_array(map, "row_lengths", &mut slot.row_lengths, |v| {
            v.as_u64().map(|v| v.min(NUM_STEPS as u64) as u8)
        });
        read(map, "rate", &mut slot.rate, |v| {
            v.as_u64()
                .filter(|&v| v <= crate::rate::RATES as u64)
                .map(|v| v as u8)
        });
        read(map, "bars", &mut slot.bars, |v| {
            v.as_u64().map(|v| v.clamp(1, MAX_BARS as u64) as u8)
        });
        read(map, "in_chain", &mut slot.in_chain, Value::as_bool);
        slot
    }
}

/// Plain serializable copy of [`crate::pattern::Pattern`], used for the plugin state.
#[derive(Serialize, Debug, PartialEq)]
pub struct PatternState {
    pub version: u32,
    /// Shared by all patterns.
    pub notes: [u8; NUM_ROWS],
    /// Per row: the note played on accent steps instead, or None. Shared by all patterns.
    pub accent_notes: [Option<u8>; NUM_ROWS],
    /// Per row: the MIDI channel, 0–15 here, saved as 1–16. Shared by all patterns.
    #[serde(serialize_with = "channels_from_one")]
    pub channels: [u8; NUM_ROWS],
    /// Bit `n` = row `n`. Shared by all patterns.
    pub mute: u16,
    pub solo: u16,
    /// Row names (GUI only). Shared by all patterns.
    pub names: [String; NUM_ROWS],
    /// A–H.
    pub patterns: [SlotState; NUM_PATTERNS],
    /// The pattern playing (or that will play when the transport starts).
    pub playing: u8,
    pub auto_advance: bool,
    /// GUI: the shown pattern follows the playing one.
    pub follow: bool,
    /// MIDI notes switch patterns (and pause Auto-Advance).
    pub midi_control: bool,
    /// Latch (note-on switches) rather than Gate (plays while held).
    pub midi_latch: bool,
    pub midi_quantize: Quantize,
    /// First of the eight control notes (A).
    pub midi_base_note: u8,
    /// Other incoming notes are passed on.
    pub midi_thru: bool,
    /// The note that resets to step 1.
    pub reset_note: Option<u8>,
    pub play_mode: PlayMode,
    /// Note in synth mode: start on the host's grid.
    pub note_sync: bool,
    /// Drum or synth mode, synth mode's root and scale, and the drum notes kept meanwhile.
    #[serde(flatten, serialize_with = "synth_fields")]
    pub synth: crate::pattern::SynthState,
}

/// Synth mode as saved: `mode`, `synth_root`, `synth_scale`, `drum_notes`.
fn synth_fields<S: Serializer>(
    synth: &crate::pattern::SynthState,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut map = serializer.serialize_map(Some(4))?;
    map.serialize_entry("mode", if synth.on { "synth" } else { "drums" })?;
    map.serialize_entry("synth_root", &synth.root)?;
    map.serialize_entry("synth_scale", synth.scale.key())?;
    map.serialize_entry("drum_notes", &synth.drum_notes)?;
    map.end()
}

impl Serialize for Quantize {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.key())
    }
}

impl Serialize for PlayMode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.key())
    }
}

impl Default for PatternState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            notes: DEFAULT_NOTES,
            accent_notes: [None; NUM_ROWS],
            channels: [0; NUM_ROWS],
            mute: 0,
            solo: 0,
            names: default_names(),
            patterns: std::array::from_fn(SlotState::default_for),
            playing: 0,
            auto_advance: false,
            follow: false,
            midi_control: false,
            midi_latch: false,
            midi_quantize: Quantize::Bar,
            midi_base_note: 0,
            midi_thru: true,
            reset_note: None,
            play_mode: PlayMode::Transport,
            note_sync: false,
            synth: crate::pattern::SynthState::default(),
        }
    }
}

impl<'de> Deserialize<'de> for PatternState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Anything that is valid JSON is accepted; what can't be understood becomes defaults.
        let value = Value::deserialize(deserializer)?;
        Ok(match value {
            Value::Object(map) => Self::from_map(map),
            _ => Self::default(),
        })
    }
}

impl PatternState {
    fn from_map(map: Map<String, Value>) -> Self {
        let version = map
            .get("version")
            .and_then(Value::as_u64)
            .map_or(1, |v| v.min(u32::MAX as u64) as u32);
        let map = migrate(map, version);

        let mut state = Self::default();
        read_array(&map, "notes", &mut state.notes, |v| {
            v.as_u64().map(|v| v.min(127) as u8)
        });
        read_array(&map, "accent_notes", &mut state.accent_notes, |v| match v {
            Value::Null => Some(None),
            v => v.as_u64().filter(|&n| n <= 127).map(|n| Some(n as u8)),
        });
        read_array(&map, "channels", &mut state.channels, |v| {
            v.as_u64()
                .filter(|c| (1..=16).contains(c))
                .map(|c| c as u8 - 1)
        });
        read(&map, "mute", &mut state.mute, |v| {
            v.as_u64().map(|v| v as u16)
        });
        read(&map, "solo", &mut state.solo, |v| {
            v.as_u64().map(|v| v as u16)
        });
        read_array(&map, "names", &mut state.names, |v| {
            v.as_str().map(clamp_name)
        });
        if let Some(patterns) = map.get("patterns").and_then(Value::as_array) {
            for (index, (target, value)) in state.patterns.iter_mut().zip(patterns).enumerate() {
                if let Some(slot) = value.as_object() {
                    *target = SlotState::from_map(slot, index);
                }
            }
        }
        read(&map, "playing", &mut state.playing, |v| {
            v.as_u64()
                .filter(|&p| p < NUM_PATTERNS as u64)
                .map(|p| p as u8)
        });
        read(
            &map,
            "auto_advance",
            &mut state.auto_advance,
            Value::as_bool,
        );
        read(&map, "follow", &mut state.follow, Value::as_bool);
        read(
            &map,
            "midi_control",
            &mut state.midi_control,
            Value::as_bool,
        );
        read(&map, "midi_latch", &mut state.midi_latch, Value::as_bool);
        read(&map, "midi_quantize", &mut state.midi_quantize, |v| {
            v.as_str().and_then(Quantize::from_key)
        });
        read(&map, "midi_base_note", &mut state.midi_base_note, |v| {
            v.as_u64().map(|v| v.min(MAX_BASE_NOTE as u64) as u8)
        });
        read(&map, "midi_thru", &mut state.midi_thru, Value::as_bool);
        read(&map, "reset_note", &mut state.reset_note, |v| {
            v.as_u64().filter(|&n| n <= 127).map(|n| Some(n as u8))
        });
        read(&map, "play_mode", &mut state.play_mode, |v| {
            v.as_str().and_then(PlayMode::from_key)
        });
        read(&map, "note_sync", &mut state.note_sync, Value::as_bool);
        read(&map, "mode", &mut state.synth.on, |v| match v.as_str() {
            Some("synth") => Some(true),
            Some("drums") => Some(false),
            _ => None,
        });
        read(&map, "synth_root", &mut state.synth.root, |v| {
            v.as_u64().map(|v| v.min(127) as u8)
        });
        read(&map, "synth_scale", &mut state.synth.scale, |v| {
            v.as_str().and_then(crate::synth::Scale::from_key)
        });
        read_array(&map, "drum_notes", &mut state.synth.drum_notes, |v| {
            v.as_u64().map(|v| v.min(127) as u8)
        });
        state
    }
}

/// For `Plugin::filter_state`: add the Length parameter's value to a pre-version-5 pattern
/// field (JSON), for [`migrate`]. Anything else is returned unchanged.
pub fn add_legacy_length(pattern_json: &str, length: i32) -> String {
    let Ok(Value::Object(mut map)) = serde_json::from_str::<Value>(pattern_json) else {
        return pattern_json.to_owned();
    };
    let version = map.get("version").and_then(Value::as_u64).unwrap_or(1);
    if version >= 5 || map.contains_key(LEGACY_LENGTH_KEY) {
        return pattern_json.to_owned();
    }
    map.insert(LEGACY_LENGTH_KEY.into(), length.into());
    serde_json::to_string(&Value::Object(map)).unwrap_or_else(|_| pattern_json.to_owned())
}

/// Convert an older saved pattern to the current field layout. Fields are then read leniently,
/// so a migration only has to deal with fields whose meaning changed.
fn migrate(mut map: Map<String, Value>, version: u32) -> Map<String, Value> {
    // Version 1 → 2 only added `version`.
    if version < 3 {
        // Version 2 → 3: no per-step velocities (every step follows Velocity Normal) and the
        // fixed default row names. Set explicitly, whatever an older file might contain.
        let velocities = vec![vec![0u8; V3_STEPS]; V3_ROWS];
        map.insert("velocities".into(), serde_json::json!(velocities));
        map.insert(
            "names".into(),
            serde_json::json!(default_names()[..V3_ROWS]),
        );
    }
    if version < 4 {
        // Version 3 → 4: 8 × 16 becomes 16 × 32. The old rows and steps keep their values
        // (masked to their old width), steps 17–32 are empty (velocity 0, one hit) and rows
        // 9–16 are empty with their default notes and names. Old presets play exactly as before.
        let old_rows = |map: &Map<String, Value>, key: &str| -> Vec<Value> {
            let mut rows = map
                .get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            rows.truncate(V3_ROWS);
            rows
        };
        let masked = |value: &Value, bits: u32| {
            value
                .as_u64()
                .map_or(value.clone(), |v| Value::from(v & ((1u64 << bits) - 1)))
        };

        let mut steps: Vec<Value> = old_rows(&map, "steps")
            .iter()
            .map(|v| masked(v, 16))
            .collect();
        let mut ratchets: Vec<Value> = old_rows(&map, "ratchets")
            .iter()
            .map(|v| masked(v, 32))
            .collect();
        let mut notes = old_rows(&map, "notes");
        let mut names = old_rows(&map, "names");
        let mut velocities: Vec<Value> = old_rows(&map, "velocities")
            .into_iter()
            .map(|row| {
                let mut row = row.as_array().cloned().unwrap_or_default();
                row.truncate(V3_STEPS);
                row.resize(NUM_STEPS, Value::from(0));
                Value::Array(row)
            })
            .collect();

        // Missing old rows keep the defaults they always had; new rows get theirs.
        let fill = |rows: &mut Vec<Value>, default: &dyn Fn(usize) -> Value| {
            for row in rows.len()..NUM_ROWS {
                rows.push(default(row));
            }
        };
        fill(&mut steps, &|row| DEFAULT_STEPS[row].into());
        fill(&mut ratchets, &|_| 0.into());
        fill(&mut notes, &|row| DEFAULT_NOTES[row].into());
        fill(&mut names, &|row| default_names()[row].clone().into());
        fill(&mut velocities, &|_| {
            serde_json::json!(vec![0u8; NUM_STEPS])
        });

        map.insert("steps".into(), steps.into());
        map.insert("ratchets".into(), ratchets.into());
        map.insert("notes".into(), notes.into());
        map.insert("names".into(), names.into());
        map.insert("velocities".into(), velocities.into());
        for (key, bits) in [("accent", 16), ("mute", 8), ("solo", 8)] {
            if let Some(value) = map.get(key).map(|v| masked(v, bits)) {
                map.insert(key.into(), value);
            }
        }
    }
    if version < 5 {
        // Version 4 → 5: the one pattern becomes pattern A, with the old Length as its own
        // length (put here by `filter_state`). B–H are empty. With Length unchanged as the cap,
        // the pattern plays exactly as before.
        let mut a = Map::new();
        for key in ["steps", "accent", "ratchets", "velocities"] {
            if let Some(value) = map.remove(key) {
                a.insert(key.into(), value);
            }
        }
        let length = map
            .remove(LEGACY_LENGTH_KEY)
            .and_then(|v| v.as_u64())
            .unwrap_or(LEGACY_DEFAULT_LENGTH as u64);
        a.insert("length".into(), length.clamp(1, NUM_STEPS as u64).into());
        map.insert("patterns".into(), Value::Array(vec![Value::Object(a)]));
    }
    if version < 6 {
        // Version 5 → 6: MIDI pattern control didn't exist. Defaults, whatever the data says.
        for key in [
            "midi_control",
            "midi_latch",
            "midi_quantize",
            "midi_base_note",
            "midi_thru",
        ] {
            map.remove(key);
        }
    }
    if version < 7 {
        // Version 6 → 7: no row lengths. Every row follows its pattern's length, whatever the
        // data says.
        if let Some(patterns) = map.get_mut("patterns").and_then(Value::as_array_mut) {
            for slot in patterns.iter_mut().filter_map(Value::as_object_mut) {
                slot.insert("row_lengths".into(), serde_json::json!(vec![0u8; NUM_ROWS]));
            }
        }
    }
    if version < 8 {
        // Version 7 → 8: no per-pattern Rate. Every pattern follows the Rate parameter.
        if let Some(patterns) = map.get_mut("patterns").and_then(Value::as_array_mut) {
            for slot in patterns.iter_mut().filter_map(Value::as_object_mut) {
                slot.insert("rate".into(), 0.into());
            }
        }
    }
    if version < 10 {
        // Version 8 → 10: no accent notes. Every row plays its own note on accent steps too.
        map.insert(
            "accent_notes".into(),
            Value::Array(vec![Value::Null; NUM_ROWS]),
        );
    }
    if version < 11 {
        // Version 10 → 11: no row accents. Only the pattern's accent lane accents.
        if let Some(patterns) = map.get_mut("patterns").and_then(Value::as_array_mut) {
            for slot in patterns.iter_mut().filter_map(Value::as_object_mut) {
                slot.insert(
                    "row_accents".into(),
                    serde_json::json!(vec![0u32; NUM_ROWS]),
                );
            }
        }
    }
    if version < 12 {
        // Version 11 → 12: 1.5× came in between 1× and 2×. 2× and 3× (4 and 5) move up one;
        // anything that wasn't a Rate then is dropped, so the pattern follows.
        if let Some(patterns) = map.get_mut("patterns").and_then(Value::as_array_mut) {
            for slot in patterns.iter_mut().filter_map(Value::as_object_mut) {
                match slot.get("rate").and_then(Value::as_u64) {
                    Some(0..=3) | None => {}
                    Some(old @ 4..=5) => {
                        slot.insert("rate".into(), (old + 1).into());
                    }
                    Some(_) => {
                        slot.remove("rate");
                    }
                }
            }
        }
    }
    if version < 13 {
        // Version 12 → 13: no MIDI channels. Every row plays on channel 1.
        map.insert("channels".into(), serde_json::json!(vec![1u8; NUM_ROWS]));
    }
    if version < 14 {
        // Version 13 → 14: Rates became note values. ¼× … 3× (1–6) move to the note value of
        // the same speed; anything that wasn't a Rate then is dropped, so the pattern follows.
        if let Some(patterns) = map.get_mut("patterns").and_then(Value::as_array_mut) {
            for slot in patterns.iter_mut().filter_map(Value::as_object_mut) {
                match slot.get("rate").and_then(Value::as_u64) {
                    Some(0) | None => {}
                    Some(old @ 1..=6) => {
                        let new = crate::rate::index_before_note_values(old as i32 - 1) + 1;
                        slot.insert("rate".into(), new.into());
                    }
                    Some(_) => {
                        slot.remove("rate");
                    }
                }
            }
        }
    }
    if version < 16 {
        // Version 15 → 16: no synth mode. Drum mode, whatever the data says; the drum notes kept
        // are the rows' own.
        for key in ["mode", "synth_root", "synth_scale"] {
            map.remove(key);
        }
        if let Some(notes) = map.get("notes").cloned() {
            map.insert("drum_notes".into(), notes);
        }
    }
    if version < 17 {
        // Version 16 → 17: no reset note and no play mode, whatever the data says.
        map.remove("reset_note");
        map.remove("play_mode");
    }
    if version < 18 {
        // Version 17 → 18: no Sync, whatever the data says.
        map.remove("note_sync");
    }
    if version < 19 {
        // Version 18 → 19: no pan, whatever the data says: every step in the middle.
        if let Some(patterns) = map.get_mut("patterns").and_then(Value::as_array_mut) {
            for slot in patterns.iter_mut().filter_map(Value::as_object_mut) {
                slot.remove("pans");
            }
        }
    }
    if version < 15 {
        // Version 14 → 15: no gates. Every step plays the default note length, whatever the
        // data says.
        if let Some(patterns) = map.get_mut("patterns").and_then(Value::as_array_mut) {
            for slot in patterns.iter_mut().filter_map(Value::as_object_mut) {
                slot.insert(
                    "gates".into(),
                    serde_json::json!(vec![vec![0u16; NUM_STEPS]; NUM_ROWS]),
                );
            }
        }
    }
    map
}

/// Channels as saved: 1–16.
fn channels_from_one<S: Serializer>(
    channels: &[u8; NUM_ROWS],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    channels.map(|c| c + 1).serialize(serializer)
}

/// The saved pattern field's (JSON) version, if it is one.
fn saved_version(pattern_json: &str) -> Option<u64> {
    match serde_json::from_str::<Value>(pattern_json) {
        Ok(Value::Object(map)) => Some(map.get("version").and_then(Value::as_u64).unwrap_or(1)),
        _ => None,
    }
}

/// For `Plugin::filter_state`: whether the saved pattern field (JSON) is from before 1.5× was
/// added (version 11 or older), so its Rate parameter value counts ¼ ½ 1 2 3 as 0–4.
pub fn older_rate_parameter(pattern_json: &str) -> bool {
    saved_version(pattern_json).is_some_and(|version| version < 12)
}

/// For `Plugin::filter_state`: whether the saved pattern field (JSON) is from before Rates were
/// note values (version 13 or older), so its Rate parameter value is a multiplier index
/// (¼× … 3× = 0–5, after [`older_rate_parameter`]'s step).
pub fn rate_before_note_values(pattern_json: &str) -> bool {
    saved_version(pattern_json).is_some_and(|version| version < 14)
}

/// Overwrite `target` with the field's value, if it is present and readable.
fn read<T>(
    map: &Map<String, Value>,
    key: &str,
    target: &mut T,
    parse: impl Fn(&Value) -> Option<T>,
) {
    if let Some(value) = map.get(key).and_then(parse) {
        *target = value;
    }
}

/// Overwrite each entry of `target` that the field's array has a readable value for.
fn read_array<T>(
    map: &Map<String, Value>,
    key: &str,
    target: &mut [T],
    parse: impl Fn(&Value) -> Option<T>,
) {
    if let Some(values) = map.get(key).and_then(Value::as_array) {
        for (slot, value) in target.iter_mut().zip(values) {
            if let Some(value) = parse(value) {
                *slot = value;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::Pattern;
    use nih_plug::params::persist::PersistentField;

    /// A full nih-plug plugin state (as Bitwig stores it), split into params and the pattern.
    struct SavedPlugin {
        params: Map<String, Value>,
        pattern: PatternState,
    }

    fn saved_plugin(json: &str) -> SavedPlugin {
        let state: Value = serde_json::from_str(json).unwrap();
        let pattern = state["fields"]["pattern"].as_str().expect("pattern field");
        SavedPlugin {
            params: state["params"].as_object().unwrap().clone(),
            pattern: serde_json::from_str(pattern).expect("pattern must load"),
        }
    }

    #[test]
    fn swing_version_state_keeps_pattern_length_and_swing() {
        // Saved by Bitwig from a swing-era build (before ratchets and humanize).
        let saved = saved_plugin(include_str!("../tests/fixtures/state-version1-swing.json"));
        assert_eq!(saved.params["length"]["i32"], 7);
        assert_eq!(saved.params["swing"]["f32"], 66.0);

        let pattern = Pattern::default();
        pattern.set(saved.pattern);
        let steps: Vec<u32> = (0..NUM_ROWS)
            .map(|row| pattern.slot(0).row_steps(row))
            .collect();
        assert_eq!(steps[..8], [4369, 4112, 65535, 16384, 0, 0, 0, 0]);
        assert!(steps[8..].iter().all(|&bits| bits == 0));
        assert!(pattern.slot(0).is_accent(0) && pattern.slot(0).is_accent(12));
        assert_eq!(pattern.note(1), 37);
        // Fields that didn't exist then: one hit everywhere.
        assert!((0..16).all(|step| pattern.slot(0).ratchet(1, step) == 1));
    }

    #[test]
    fn every_older_state_loads_its_pattern() {
        for (json, kick, hh) in [
            (
                include_str!("../tests/fixtures/state-version1-datamodel.json"),
                4369,
                21845,
            ),
            (
                include_str!("../tests/fixtures/state-version1-accent.json"),
                4369,
                21845,
            ),
            (
                include_str!("../tests/fixtures/state-version1-swing.json"),
                4369,
                65535,
            ),
            (
                include_str!("../tests/fixtures/state-version1-swing-built.json"),
                4369,
                65535,
            ),
            (
                include_str!("../tests/fixtures/state-version1-ratchets.json"),
                4369,
                65533,
            ),
        ] {
            let saved = saved_plugin(json);
            assert_eq!(saved.pattern.patterns[0].steps[0], kick);
            assert_eq!(saved.pattern.patterns[0].steps[2], hh);
        }
    }

    #[test]
    fn unreadable_fields_dont_take_down_the_rest() {
        let state: PatternState = serde_json::from_str(
            r#"{"steps":[1,2,"x"],"notes":"broken","accent":-5,"mute":3,"solo":null,
                "ratchets":[7],"unknown":{"a":1}}"#,
        )
        .unwrap();
        assert_eq!(state.patterns[0].steps[..3], [1, 2, DEFAULT_STEPS[2]]);
        assert_eq!(state.patterns[0].steps[3..], DEFAULT_STEPS[3..]);
        assert_eq!(state.notes, DEFAULT_NOTES);
        assert_eq!(state.patterns[0].accent, 0);
        assert_eq!(state.mute, 3);
        assert_eq!(state.solo, 0);
        assert_eq!(state.patterns[0].ratchets[0], 7);
        assert_eq!(state.version, STATE_VERSION);
    }

    #[test]
    fn older_states_get_follow_normal_velocity_and_default_names() {
        for json in [
            include_str!("../tests/fixtures/state-version1-datamodel.json"),
            include_str!("../tests/fixtures/state-version1-swing.json"),
            include_str!("../tests/fixtures/state-version1-ratchets.json"),
            include_str!("../tests/fixtures/state-version2.json"),
        ] {
            let saved = saved_plugin(json);
            assert_eq!(
                saved.pattern.patterns[0].velocities,
                [[0; NUM_STEPS]; NUM_ROWS]
            );
            assert_eq!(saved.pattern.names, default_names());
            assert_eq!(saved.pattern.version, STATE_VERSION);
        }
    }

    #[test]
    fn migration_ignores_velocities_and_names_in_pre_version_3_data() {
        let state: PatternState =
            serde_json::from_str(r#"{"version":2,"velocities":[[99]],"names":["Bongo"]}"#).unwrap();
        assert_eq!(state.patterns[0].velocities[0][0], 0);
        assert_eq!(state.names[0], "Kick");
    }

    #[test]
    fn version_3_velocities_and_names_load() {
        let saved = saved_plugin(include_str!("../tests/fixtures/state-version3.json"));
        let state = saved.pattern;
        assert_eq!(state.patterns[0].velocities[1][4], 64);
        assert_eq!(state.patterns[0].velocities[2][0], 127);
        assert_eq!(state.patterns[0].velocities[0][0], 0);
        assert_eq!(state.names[0], "Bastrumma");
        assert_eq!(state.names[3], "Öppen hihat");
        assert_eq!(state.names[7], "Pad 8");
    }

    #[test]
    fn velocities_and_names_are_clamped_and_tolerant() {
        let state: PatternState = serde_json::from_str(
            r#"{"version":3,
                "velocities":[[200,5,"x",-1],"broken",[1]],
                "names":["Ett namn som är alldeles för långt för en rad", 7, "Å",
                         "Hi-Hat Berlin 512 Closed Tight 2"]}"#,
        )
        .unwrap();
        assert_eq!(state.patterns[0].velocities[0][..5], [127, 5, 0, 0, 0]);
        assert_eq!(state.patterns[0].velocities[1], [0; NUM_STEPS]);
        assert_eq!(state.patterns[0].velocities[2][0], 1);
        assert_eq!(state.names[0], "Ett namn som är alldeles för lån");
        assert_eq!(state.names[0].chars().count(), 32);
        // 32 characters: kept whole (the limit was 16 before; no new state version needed).
        assert_eq!(state.names[3], "Hi-Hat Berlin 512 Closed Tight 2");
        assert_eq!(state.names[1], "Snare"); // not a string: default kept
        assert_eq!(state.names[2], "Å");
    }

    #[test]
    fn velocities_and_names_round_trip_through_pattern() {
        let pattern = Pattern::default();
        pattern.slot(0).set_step_velocity(5, 15, 77);
        pattern.set_name(6, "Cowbell");
        let json = pattern.map(|state| serde_json::to_string(state).unwrap());
        let copy = Pattern::default();
        copy.set(serde_json::from_str(&json).unwrap());
        assert_eq!(copy.slot(0).step_velocity(5, 15), 77);
        assert_eq!(copy.slot(0).step_velocity(5, 14), 0);
        assert_eq!(copy.name(6), "Cowbell");
        assert_eq!(copy.name(0), "Kick");
    }

    /// Every fixture saved before version 4.
    const PRE_V4: [&str; 7] = [
        include_str!("../tests/fixtures/state-version1-datamodel.json"),
        include_str!("../tests/fixtures/state-version1-accent.json"),
        include_str!("../tests/fixtures/state-version1-swing.json"),
        include_str!("../tests/fixtures/state-version1-swing-built.json"),
        include_str!("../tests/fixtures/state-version1-ratchets.json"),
        include_str!("../tests/fixtures/state-version2.json"),
        include_str!("../tests/fixtures/state-version3.json"),
    ];

    #[test]
    fn pre_version_4_states_keep_their_bar_and_get_an_empty_second_bar_and_rows() {
        for json in PRE_V4 {
            let raw: Value = serde_json::from_str(json).unwrap();
            let old: Value =
                serde_json::from_str(raw["fields"]["pattern"].as_str().unwrap()).unwrap();
            let state = saved_plugin(json).pattern;

            let steps = old["steps"].as_array().unwrap();
            for (row, value) in steps.iter().enumerate() {
                assert_eq!(state.patterns[0].steps[row] as u64, value.as_u64().unwrap());
            }
            // Steps 17–32 empty, one hit, velocity 0, no accent.
            for row in 0..NUM_ROWS {
                assert_eq!(state.patterns[0].steps[row] >> 16, 0);
                assert_eq!(state.patterns[0].ratchets[row] >> 32, 0);
                assert!(state.patterns[0].velocities[row][16..]
                    .iter()
                    .all(|&v| v == 0));
            }
            assert_eq!(state.patterns[0].accent >> 16, 0);
            // Rows 9–16 empty with default notes and names, not muted or soloed.
            assert_eq!(state.patterns[0].steps[8..], [0; 8]);
            assert_eq!(state.patterns[0].ratchets[8..], [0; 8]);
            assert_eq!(state.notes[8..], [44, 45, 46, 47, 48, 49, 50, 51]);
            assert_eq!(state.names[8], "Pad 9");
            assert_eq!(state.names[15], "Pad 16");
            assert_eq!((state.mute >> 8, state.solo >> 8), (0, 0));
            // The old values are untouched.
            for key in ["accent", "mute", "solo"] {
                if let Some(value) = old.get(key).and_then(Value::as_u64) {
                    let new = match key {
                        "accent" => state.patterns[0].accent as u64,
                        "mute" => state.mute as u64,
                        _ => state.solo as u64,
                    };
                    assert_eq!(new, value, "{key}");
                }
            }
            if let Some(ratchets) = old.get("ratchets").and_then(Value::as_array) {
                for (row, value) in ratchets.iter().enumerate() {
                    assert_eq!(state.patterns[0].ratchets[row], value.as_u64().unwrap());
                }
            }
            if let Some(notes) = old.get("notes").and_then(Value::as_array) {
                for (row, value) in notes.iter().enumerate() {
                    assert_eq!(state.notes[row] as u64, value.as_u64().unwrap());
                }
            }
            assert_eq!(state.version, STATE_VERSION);
        }
    }

    #[test]
    fn version_3_velocities_and_names_stay_in_their_rows() {
        let state = saved_plugin(include_str!("../tests/fixtures/state-version3.json")).pattern;
        assert_eq!(state.patterns[0].velocities[1][..5], [0, 0, 0, 0, 64]);
        assert_eq!(state.patterns[0].velocities[2][0], 127);
        assert_eq!(state.patterns[0].velocities[1][16..], [0; 16]);
        assert_eq!(
            state.names[..4],
            ["Bastrumma", "Virvel", "Hihat", "Öppen hihat"]
        );
    }

    #[test]
    fn pre_version_4_bits_beyond_the_old_width_are_dropped() {
        // An 8 × 16 state can't have meant anything above bit 15 (steps) or 31 (ratchets).
        let state: PatternState = serde_json::from_str(
            r#"{"version":3,"steps":[196609],"ratchets":[4294967299],"accent":65537,
                "mute":257,"solo":256,"velocities":[[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17]],
                "notes":[36,37,38,39,40,41,42,43,99],"names":["A","B","C","D","E","F","G","H","I"]}"#,
        )
        .unwrap();
        assert_eq!(state.patterns[0].steps[0], 1);
        assert_eq!(state.patterns[0].ratchets[0], 3);
        assert_eq!(state.patterns[0].accent, 1);
        assert_eq!((state.mute, state.solo), (1, 0));
        assert_eq!(state.patterns[0].velocities[0][15..18], [16, 0, 0]);
        assert_eq!(state.notes[8], 44);
        assert_eq!(state.names[8], "Pad 9");
    }

    #[test]
    fn version_4_fixture_loads_both_bars_and_all_rows() {
        let saved = saved_plugin(include_str!("../tests/fixtures/state-version4.json"));
        assert_eq!(saved.params["length"]["i32"], 32);
        let state = saved.pattern;
        // Loaded (migrated) into the current version.
        assert_eq!(state.version, STATE_VERSION);
        assert_eq!(state.patterns[0].steps[0], 0x0011_1111);
        assert_eq!(state.patterns[0].steps[12], 0x8000_0001);
        assert_eq!(state.patterns[0].accent, 1 << 31);
        assert_eq!(state.mute, 1 << 15);
        assert_eq!(state.notes[9], 60);
        assert_eq!(state.patterns[0].velocities[12][31], 90);
        assert_eq!(state.patterns[0].velocities[0][20], 55);
        assert_eq!(state.names[15], "Klocka");

        let pattern = Pattern::default();
        pattern.set(state);
        assert!(
            pattern.slot(0).is_on(12, 31)
                && pattern.slot(0).is_on(0, 20)
                && !pattern.slot(0).is_on(0, 24)
        );
        assert_eq!(pattern.slot(0).ratchet(12, 31), 3);
        assert_eq!(pattern.slot(0).ratchet(12, 30), 1);
        assert!(pattern.slot(0).is_accent(31) && !pattern.slot(0).is_accent(15));
        assert!(pattern.is_muted(15) && !pattern.is_audible(15));
        assert_eq!(pattern.name(15), "Klocka");
    }

    #[test]
    fn version_4_keeps_high_bits() {
        let pattern = Pattern::default();
        pattern.slot(0).set_step(15, 31, true);
        pattern.slot(0).set_ratchet(15, 31, 4);
        pattern.slot(0).set_accent(31, true);
        pattern.set_soloed(15, true);
        pattern.slot(0).set_step_velocity(15, 31, 12);
        let json = pattern.map(|state| serde_json::to_string(state).unwrap());
        let copy = Pattern::default();
        copy.set(serde_json::from_str(&json).unwrap());
        assert!(copy.slot(0).is_on(15, 31) && copy.slot(0).is_accent(31) && copy.is_soloed(15));
        assert_eq!(copy.slot(0).ratchet(15, 31), 4);
        assert_eq!(copy.slot(0).step_velocity(15, 31), 12);
        assert!(!copy.is_audible(0));
    }

    /// Load a saved plugin the way the plugin does: `filter_state` hands the Length parameter
    /// to the pattern field first.
    fn load_like_plugin(json: &str) -> (i64, PatternState) {
        let state: Value = serde_json::from_str(json).unwrap();
        let length = state["params"]["length"]["i32"]
            .as_i64()
            .unwrap_or(LEGACY_DEFAULT_LENGTH as i64);
        let field = state["fields"]["pattern"].as_str().unwrap();
        let field = add_legacy_length(field, length as i32);
        (length, serde_json::from_str(&field).unwrap())
    }

    #[test]
    fn version_4_migrates_to_pattern_a_with_the_old_length() {
        let json = include_str!("../tests/fixtures/state-version4.json");
        let raw: Value = serde_json::from_str(json).unwrap();
        let old: Value = serde_json::from_str(raw["fields"]["pattern"].as_str().unwrap()).unwrap();
        let (length, state) = load_like_plugin(json);
        assert_eq!(length, 32);
        let a = &state.patterns[0];
        assert_eq!(a.length, 32);
        for (row, value) in old["steps"].as_array().unwrap().iter().enumerate() {
            assert_eq!(a.steps[row] as u64, value.as_u64().unwrap());
            assert_eq!(a.ratchets[row], old["ratchets"][row].as_u64().unwrap());
        }
        assert_eq!(a.accent as u64, old["accent"].as_u64().unwrap());
        assert_eq!(a.velocities[12][31], 90);
        // Shared rows stay shared.
        assert_eq!(state.mute as u64, old["mute"].as_u64().unwrap());
        assert_eq!(state.names[15], "Klocka");
        assert_eq!(state.notes[9], 60);
        // B–H empty, length 16. A plays; no Auto-Advance.
        for slot in &state.patterns[1..] {
            assert_eq!(*slot, SlotState::empty());
        }
        assert_eq!(state.playing, 0);
        assert!(!state.auto_advance);
    }

    #[test]
    fn every_older_state_gets_its_length_on_pattern_a() {
        for json in PRE_V4
            .into_iter()
            .chain([include_str!("../tests/fixtures/state-version4.json")])
        {
            let (length, state) = load_like_plugin(json);
            assert_eq!(state.patterns[0].length as i64, length);
            assert!(state.patterns[1..]
                .iter()
                .all(|slot| slot.steps == [0; NUM_ROWS]));
        }
        // The swing-era preset had Length 7.
        let (length, state) =
            load_like_plugin(include_str!("../tests/fixtures/state-version1-swing.json"));
        assert_eq!((length, state.patterns[0].length), (7, 7));
    }

    #[test]
    fn version_6_fixture_migrates_with_every_row_following_its_pattern() {
        let v6 = include_str!("../tests/fixtures/state-version6.json");
        let (_, state) = load_like_plugin(v6);
        assert_eq!(state.version, STATE_VERSION);
        assert!(state
            .patterns
            .iter()
            .all(|slot| slot.row_lengths == [0; NUM_ROWS]));
        // Everything else as the fixture says (the same as loading it before version 7).
        let raw: Value = serde_json::from_str(v6).unwrap();
        let saved: Value =
            serde_json::from_str(raw["fields"]["pattern"].as_str().unwrap()).unwrap();
        for (slot, saved) in state
            .patterns
            .iter()
            .zip(saved["patterns"].as_array().unwrap())
        {
            assert_eq!(Value::from(slot.length), saved["length"]);
            assert_eq!(serde_json::to_value(slot.steps).unwrap(), saved["steps"]);
        }
        // A version 6 file can't have meant anything by row lengths.
        let odd: PatternState =
            serde_json::from_str(r#"{"version":6,"patterns":[{"row_lengths":[5,5,5]}]}"#).unwrap();
        assert_eq!(odd.patterns[0].row_lengths, [0; NUM_ROWS]);
    }

    #[test]
    fn version_7_and_older_get_every_pattern_following_the_rate_parameter() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version7.json"));
        assert_eq!(state.version, STATE_VERSION);
        assert!(state.patterns.iter().all(|slot| slot.rate == 0));
        // Row lengths from version 7 are kept.
        assert_eq!(&state.patterns[0].row_lengths[..3], &[0, 3, 5]);
        // A version 7 file can't have meant anything by a pattern Rate.
        let odd: PatternState =
            serde_json::from_str(r#"{"version":7,"patterns":[{"rate":4}]}"#).unwrap();
        assert_eq!(odd.patterns[0].rate, 0);
    }

    #[test]
    fn older_states_get_no_accent_notes_and_new_ones_keep_theirs() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version8.json"));
        assert_eq!(state.version, STATE_VERSION);
        assert_eq!(state.accent_notes, [None; NUM_ROWS]);
        // Version 8 couldn't have meant anything by them.
        let odd: PatternState =
            serde_json::from_str(r#"{"version":8,"accent_notes":[50,51]}"#).unwrap();
        assert_eq!(odd.accent_notes, [None; NUM_ROWS]);

        let mut state = PatternState::default();
        state.accent_notes[0] = Some(37);
        state.accent_notes[15] = Some(127);
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains(r#""accent_notes":[37,null"#));
        assert_eq!(serde_json::from_str::<PatternState>(&json).unwrap(), state);
        let pattern = Pattern::default();
        pattern.set(serde_json::from_str(&json).unwrap());
        assert_eq!(
            (pattern.accent_note(0), pattern.accent_note(1)),
            (Some(37), None)
        );
        assert_eq!(pattern.snapshot(), state);
        // Bad values: none.
        let bad: PatternState =
            serde_json::from_str(r#"{"version":10,"accent_notes":[128,"x",-1,null,42]}"#).unwrap();
        assert_eq!(bad.accent_notes[..5], [None, None, None, None, Some(42)]);
    }

    #[test]
    fn older_states_get_no_row_accents_and_new_ones_keep_theirs() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version10.json"));
        assert_eq!(state.version, STATE_VERSION);
        assert!(state
            .patterns
            .iter()
            .all(|slot| slot.row_accents == [0; NUM_ROWS]));
        let odd: PatternState = serde_json::from_str(
            r#"{"version":10,"patterns":[{"steps":[255],"row_accents":[1]}]}"#,
        )
        .unwrap();
        assert_eq!(odd.patterns[0].row_accents[0], 0);

        let mut state = PatternState::default();
        state.patterns[3].steps[2] = 0b1111;
        state.patterns[3].row_accents[2] = 0b0101;
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(serde_json::from_str::<PatternState>(&json).unwrap(), state);
        let pattern = Pattern::default();
        pattern.set(serde_json::from_str(&json).unwrap());
        assert!(pattern.slot(3).is_row_accent(2, 2) && !pattern.slot(3).is_row_accent(2, 1));
        assert_eq!(pattern.snapshot(), state);
        // Only on steps that are on.
        let off: PatternState =
            serde_json::from_str(r#"{"version":11,"patterns":[{"steps":[3],"row_accents":[6]}]}"#)
                .unwrap();
        assert_eq!(off.patterns[0].row_accents[0], 2);
    }

    #[test]
    fn version_11_fixture_loads_its_row_accents() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version11.json"));
        assert_eq!(state.patterns[0].row_accents[1], 1 << 4);
        assert_eq!(state.accent_notes[0], Some(37));
    }

    #[test]
    fn version_10_fixture_loads_its_accent_notes() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version10.json"));
        assert_eq!(state.accent_notes[..4], [Some(37), None, Some(39), None]);
        // 2× then: 1/32 now (index 7, stored + 1).
        assert_eq!(state.patterns[1].rate, 8);
        assert_eq!(
            crate::rate::label(state.patterns[1].rate as i32 - 1),
            "1/32"
        );
    }

    #[test]
    fn version_12_fixture_loads_its_rates_as_note_values_of_the_same_speed() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version12.json"));
        let labels: Vec<&str> = state
            .patterns
            .iter()
            .map(|slot| match slot.rate {
                0 => "follow",
                rate => crate::rate::label(rate as i32 - 1),
            })
            .collect();
        // Saved: B 2×, C 1.5×, D ¼×.
        assert_eq!(&labels[..4], ["follow", "1/32", "1/16T", "1/4"]);
    }

    #[test]
    fn version_14_fixture_loads_its_note_value_rates_as_saved() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version14.json"));
        let labels: Vec<&str> = state
            .patterns
            .iter()
            .map(|slot| match slot.rate {
                0 => "follow",
                rate => crate::rate::label(rate as i32 - 1),
            })
            .collect();
        assert_eq!(
            &labels[..6],
            ["follow", "1/32", "1/16T", "1/4", "1/1", "1/8T"]
        );
    }

    #[test]
    fn version_15_and_older_are_in_drum_mode_and_synth_mode_round_trips() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version14.json"));
        assert!(!state.synth.on);
        assert_eq!(
            state.synth.drum_notes, state.notes,
            "the drum notes are the rows'"
        );
        assert_eq!(state.synth.scale, crate::synth::DEFAULT_SCALE);

        let saved = PatternState {
            synth: crate::pattern::SynthState {
                on: true,
                root: 57,
                scale: crate::synth::Scale::Dorian,
                drum_notes: std::array::from_fn(|row| 30 + row as u8),
            },
            ..PatternState::default()
        };
        let json = serde_json::to_value(&saved).unwrap();
        assert_eq!(json["mode"], "synth");
        assert_eq!(json["synth_scale"], "dorian");
        let loaded: PatternState = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.synth, saved.synth);
    }

    #[test]
    fn version_14_and_older_get_the_default_gate_everywhere_and_gates_round_trip() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version14.json"));
        assert_eq!(state.version, STATE_VERSION);
        assert!(state
            .patterns
            .iter()
            .all(|slot| slot.gates == [[0; NUM_STEPS]; NUM_ROWS]));

        // Saved and loaded: kept, and out-of-range values brought within 5–800.
        let mut saved = PatternState::default();
        saved.patterns[2].gates[4][7] = 45;
        saved.patterns[2].gates[4][8] = 800;
        let mut json: Value = serde_json::to_value(&saved).unwrap();
        json["patterns"][2]["gates"][4][9] = 2.into();
        json["patterns"][2]["gates"][4][10] = 5000.into();
        let loaded: PatternState = serde_json::from_value(json).unwrap();
        assert_eq!(
            loaded.patterns[2].gates[4][..11],
            [0, 0, 0, 0, 0, 0, 0, 45, 800, 5, 800]
        );
    }

    #[test]
    fn version_18_and_older_are_all_in_the_middle_and_pans_round_trip() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version18.json"));
        assert_eq!(state.version, STATE_VERSION);
        assert!(state
            .patterns
            .iter()
            .all(|slot| slot.pans == [[0; NUM_STEPS]; NUM_ROWS]));
        // Nor by pans in older data.
        let old: PatternState =
            serde_json::from_str(r#"{"version":18,"patterns":[{"pans":[[50]]}]}"#).unwrap();
        assert_eq!(old.patterns[0].pans[0][0], 0);

        let mut saved = PatternState::default();
        saved.patterns[2].pans[4][7] = -100;
        saved.patterns[2].pans[4][8] = 35;
        let mut json = serde_json::to_value(&saved).unwrap();
        json["patterns"][2]["pans"][4][9] = (-900).into();
        json["patterns"][2]["pans"][4][10] = "x".into();
        let loaded: PatternState = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.patterns[2].pans[4][6..12], [0, -100, 35, -100, 0, 0]);
    }

    #[test]
    fn version_13_fixture_loads_its_channels_and_older_states_are_on_channel_1() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version13.json"));
        // Saved 1–16, kept 0–15.
        assert_eq!(state.channels[..4], [0, 1, 9, 0]);
        assert_eq!(state.channels[15], 15);
        for old in [
            include_str!("../tests/fixtures/state-version12.json"),
            include_str!("../tests/fixtures/state-version4.json"),
            include_str!("../tests/fixtures/state-version1-swing.json"),
        ] {
            assert_eq!(load_like_plugin(old).1.channels, [0; NUM_ROWS]);
        }
    }

    #[test]
    fn channels_are_saved_from_1_and_bad_ones_fall_back_to_1() {
        let mut state = PatternState::default();
        state.channels[3] = 9;
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains("\"channels\":[1,1,1,10,1,"), "{json}");
        let read: PatternState = serde_json::from_str(&json).unwrap();
        assert_eq!(read.channels, state.channels);
        let bad = json.replace("[1,1,1,10,1,", "[0,17,\"x\",10,1,");
        let read: PatternState = serde_json::from_str(&bad).unwrap();
        assert_eq!(read.channels[..4], [0, 0, 0, 9]);
    }

    #[test]
    fn version_8_fixture_loads_its_pattern_rates() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version8.json"));
        let rates: Vec<u8> = state.patterns.iter().map(|slot| slot.rate).collect();
        // Saved as 2× (4) and ¼× (1) before 1.5× existed: 1/32 and 1/4 (stored index + 1).
        assert_eq!(rates, [0, 8, 0, 3, 0, 0, 0, 0]);
    }

    #[test]
    fn pattern_rates_round_trip_and_bad_values_follow() {
        let mut state = PatternState::default();
        state.patterns[2].rate = 9;
        state.patterns[7].rate = 1;
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(serde_json::from_str::<PatternState>(&json).unwrap(), state);
        let pattern = Pattern::default();
        pattern.set(serde_json::from_str(&json).unwrap());
        assert_eq!(
            (pattern.slot(2).rate(), pattern.slot(7).rate()),
            (Some(8), Some(0))
        );
        assert_eq!(pattern.snapshot(), state);
        let bad: PatternState = serde_json::from_str(
            r#"{"version":8,"patterns":[{"rate":6},{"rate":"2"},{"rate":-1},{"rate":3},{"rate":5}]}"#,
        )
        .unwrap();
        let rates: Vec<u8> = bad.patterns[..5].iter().map(|slot| slot.rate).collect();
        // 6 wasn't a Rate before version 12; 3 (1×) becomes 1/16, 5 (3×) 1/32T.
        assert_eq!(rates, [0, 0, 0, 6, 9]);
        let multipliers: PatternState =
            serde_json::from_str(r#"{"version":13,"patterns":[{"rate":4},{"rate":6},{"rate":7}]}"#)
                .unwrap();
        let rates: Vec<u8> = multipliers.patterns[..3]
            .iter()
            .map(|slot| slot.rate)
            .collect();
        // 1.5× and 3× as 1/16T and 1/32T; 7 was never a Rate.
        assert_eq!(rates, [7, 9, 0]);
        let now: PatternState = serde_json::from_str(
            r#"{"version":14,"patterns":[{"rate":1},{"rate":9},{"rate":10}]}"#,
        )
        .unwrap();
        let rates: Vec<u8> = now.patterns[..3].iter().map(|slot| slot.rate).collect();
        assert_eq!(rates, [1, 9, 0]);
        assert!(older_rate_parameter(r#"{"version":11}"#));
        assert!(!older_rate_parameter(r#"{"version":12}"#));
        assert!(rate_before_note_values(r#"{"version":13}"#));
        assert!(!rate_before_note_values(r#"{"version":14}"#));
    }

    #[test]
    fn version_7_fixture_loads_its_row_lengths() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version7.json"));
        assert_eq!(&state.patterns[0].row_lengths[..4], &[0, 3, 5, 0]);
        assert_eq!(state.patterns[1].row_lengths[15], 32);
    }

    #[test]
    fn row_lengths_round_trip_and_are_clamped() {
        let mut state = PatternState::default();
        state.patterns[3].row_lengths[7] = 5;
        state.patterns[0].row_lengths[15] = 32;
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(serde_json::from_str::<PatternState>(&json).unwrap(), state);
        let pattern = Pattern::default();
        pattern.set(serde_json::from_str(&json).unwrap());
        assert_eq!(pattern.slot(3).row_length(7), 5);
        assert_eq!(pattern.snapshot(), state);
        let clamped: PatternState =
            serde_json::from_str(r#"{"version":7,"patterns":[{"row_lengths":[99,3,"x",-1]}]}"#)
                .unwrap();
        assert_eq!(&clamped.patterns[0].row_lengths[..4], &[32, 3, 0, 0]);
    }

    #[test]
    fn version_5_fixture_loads_every_pattern() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version5.json"));
        assert_eq!(state.version, STATE_VERSION);
        let b = &state.patterns[1];
        assert_eq!((b.steps[0], b.steps[2], b.accent), (0x0101, 0xFFFF, 1));
        assert_eq!((b.length, b.bars, b.in_chain), (12, 2, true));
        assert_eq!(state.patterns[0].bars, 3);
        assert_eq!(state.patterns[0].steps[0], 0x0011_1111);
        let h = &state.patterns[7];
        assert_eq!(
            (h.steps[5], h.ratchets[5], h.velocities[5][31]),
            (1 << 31, 3 << 62, 33)
        );
        assert_eq!((state.playing, state.auto_advance), (1, true));
        assert_eq!(state.names[15], "Klocka");

        let pattern = Pattern::default();
        pattern.set(state);
        assert_eq!(pattern.slot(7).ratchet(5, 31), 4);
        assert_eq!(pattern.chain_at(0), Some((0, 0)));
        assert_eq!(pattern.chain_at(3), Some((1, 3)));
        assert_eq!(pattern.chain_at(5), Some((0, 5)));
    }

    #[test]
    fn older_states_get_midi_control_off_and_defaults() {
        for json in PRE_V4.into_iter().chain([
            include_str!("../tests/fixtures/state-version4.json"),
            include_str!("../tests/fixtures/state-version5.json"),
        ]) {
            let (_, state) = load_like_plugin(json);
            assert!(!state.midi_control);
            assert!(!state.midi_latch);
            assert_eq!(state.midi_quantize, Quantize::Bar);
            assert_eq!(state.midi_base_note, 0);
            assert!(state.midi_thru);
        }
        // Not even a pre-6 state that happens to carry the keys.
        let state: PatternState =
            serde_json::from_str(r#"{"version":5,"midi_control":true,"midi_thru":false}"#).unwrap();
        assert!(!state.midi_control && state.midi_thru);
    }

    #[test]
    fn version_6_fixture_keeps_midi_settings() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version6.json"));
        assert!(state.midi_control && state.midi_latch && !state.midi_thru);
        assert_eq!(state.midi_quantize, Quantize::Step);
        assert_eq!(state.midi_base_note, 36);
        assert_eq!(state.patterns[1].length, 12);
    }

    #[test]
    fn version_6_midi_settings_load_tolerantly() {
        let state: PatternState = serde_json::from_str(
            r#"{"version":6,"midi_control":true,"midi_latch":true,"midi_quantize":"direct",
                "midi_base_note":200,"midi_thru":false}"#,
        )
        .unwrap();
        assert!(state.midi_control && state.midi_latch && !state.midi_thru);
        assert_eq!(state.midi_quantize, Quantize::Direct);
        assert_eq!(state.midi_base_note, MAX_BASE_NOTE);
        let state: PatternState =
            serde_json::from_str(r#"{"version":6,"midi_quantize":"sometimes"}"#).unwrap();
        assert_eq!(state.midi_quantize, Quantize::Bar);
        let json = serde_json::to_string(&PatternState {
            midi_quantize: Quantize::Step,
            ..PatternState::default()
        })
        .unwrap();
        assert!(json.contains(r#""midi_quantize":"step""#));
    }

    #[test]
    fn the_reset_note_is_saved_and_older_states_have_none() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version16.json"));
        assert_eq!(state.reset_note, None);
        assert_eq!(state.play_mode, PlayMode::Transport);
        assert!(state.midi_control && state.midi_latch);
        assert_eq!(state.midi_base_note, 36);
        let load = |json: &str| serde_json::from_str::<PatternState>(json).unwrap();
        assert_eq!(load(r#"{"version":16,"reset_note":8}"#).reset_note, None);
        assert_eq!(load(r#"{"version":17,"reset_note":8}"#).reset_note, Some(8));
        assert_eq!(load(r#"{"version":17,"reset_note":200}"#).reset_note, None);
        assert_eq!(load(r#"{"version":17,"reset_note":null}"#).reset_note, None);

        let pattern = Pattern::default();
        pattern.set_midi_base_note(36);
        pattern.set_reset_note(Some(60));
        pattern.set_play_mode(PlayMode::Free);
        let json = pattern.map(|state| serde_json::to_string(state).unwrap());
        let copy = Pattern::default();
        copy.set(load(&json));
        assert_eq!(copy.reset_note(), Some(60));
        assert_eq!(copy.play_mode(), PlayMode::Free);
        let mode = |json: &str| load(json).play_mode;
        assert_eq!(
            mode(r#"{"version":16,"play_mode":"free"}"#),
            PlayMode::Transport
        );
        assert_eq!(
            mode(r#"{"version":17,"play_mode":"later"}"#),
            PlayMode::Transport
        );
        // The control notes move onto it: it makes way.
        copy.set_midi_base_note(56);
        assert_eq!(copy.reset_note(), Some(64));
    }

    #[test]
    fn note_sync_is_saved_and_older_states_have_it_off() {
        let (_, state) = load_like_plugin(include_str!("../tests/fixtures/state-version17.json"));
        assert!(!state.note_sync);
        assert_eq!(state.play_mode, PlayMode::Note);
        assert_eq!(state.reset_note, Some(60));
        let load = |json: &str| serde_json::from_str::<PatternState>(json).unwrap();
        assert!(!load(r#"{"version":17,"note_sync":true}"#).note_sync);
        assert!(load(r#"{"version":18,"note_sync":true}"#).note_sync);
        assert!(!load(r#"{"version":18,"note_sync":"yes"}"#).note_sync);
        let pattern = Pattern::default();
        pattern.set_note_sync(true);
        let json = pattern.map(|state| serde_json::to_string(state).unwrap());
        let copy = Pattern::default();
        copy.set(load(&json));
        assert!(copy.note_sync());
    }

    #[test]
    fn version_5_fields_are_tolerant() {
        let state: PatternState = serde_json::from_str(
            r#"{"version":5,"patterns":[{"length":99,"bars":0},"broken",{"in_chain":true,
                "steps":[5]}],"playing":12,"auto_advance":"yes","follow":true}"#,
        )
        .unwrap();
        assert_eq!(state.patterns[0].length, 32);
        assert_eq!(state.patterns[0].bars, 1);
        assert_eq!(state.patterns[0].steps, DEFAULT_STEPS);
        assert_eq!(state.patterns[1], SlotState::empty());
        assert!(state.patterns[2].in_chain);
        assert_eq!(state.patterns[2].steps[0], 5);
        assert_eq!(state.playing, 0);
        assert!(!state.auto_advance);
        assert!(state.follow);
    }

    #[test]
    fn non_object_gives_defaults() {
        let state: PatternState = serde_json::from_str("[1,2,3]").unwrap();
        assert_eq!(state, PatternState::default());
    }

    #[test]
    fn saved_state_has_current_version_and_round_trips() {
        let pattern = Pattern::default();
        pattern.slot(0).set_ratchet(3, 5, 3);
        let json = pattern.map(|state| serde_json::to_string(state).unwrap());
        assert!(json.contains(&format!("\"version\":{STATE_VERSION}")));
        let restored: PatternState = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.version, STATE_VERSION);
        let copy = Pattern::default();
        copy.set(restored);
        assert_eq!(copy.slot(0).ratchet(3, 5), 3);
    }
}
