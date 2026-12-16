"""State compatibility test: load every saved state in tests/fixtures into the built plugin through
CLAP (clap.state), save it again and check that params and pattern survived.

usage: python3 tests/state_compat.py target/bundled/Drumany.clap
"""
import ctypes as C
import json
import struct
import sys
from pathlib import Path

PLUGIN_ID = b"se.janne.drumany"


class Version(C.Structure):
    _fields_ = [("major", C.c_uint32), ("minor", C.c_uint32), ("revision", C.c_uint32)]

class Host(C.Structure):
    pass

GetExt = C.CFUNCTYPE(C.c_void_p, C.POINTER(Host), C.c_char_p)
Req = C.CFUNCTYPE(None, C.POINTER(Host))
Host._fields_ = [
    ("version", Version), ("host_data", C.c_void_p),
    ("name", C.c_char_p), ("vendor", C.c_char_p), ("url", C.c_char_p), ("ver", C.c_char_p),
    ("get_extension", GetExt), ("request_restart", Req), ("request_process", Req),
    ("request_callback", Req),
]

class Plugin(C.Structure):
    pass

PP = C.POINTER(Plugin)
Plugin._fields_ = [
    ("desc", C.c_void_p), ("plugin_data", C.c_void_p),
    ("init", C.CFUNCTYPE(C.c_bool, PP)), ("destroy", C.CFUNCTYPE(None, PP)),
    ("activate", C.c_void_p), ("deactivate", C.c_void_p), ("start_processing", C.c_void_p),
    ("stop_processing", C.c_void_p), ("reset", C.c_void_p), ("process", C.c_void_p),
    ("get_extension", C.CFUNCTYPE(C.c_void_p, PP, C.c_char_p)), ("on_main_thread", C.c_void_p),
]

class Factory(C.Structure):
    pass

Factory._fields_ = [
    ("count", C.c_void_p), ("desc", C.c_void_p),
    ("create", C.CFUNCTYPE(PP, C.POINTER(Factory), C.POINTER(Host), C.c_char_p)),
]

class Entry(C.Structure):
    _fields_ = [
        ("version", Version), ("init", C.CFUNCTYPE(C.c_bool, C.c_char_p)),
        ("deinit", C.CFUNCTYPE(None)), ("get_factory", C.CFUNCTYPE(C.c_void_p, C.c_char_p)),
    ]

class IStream(C.Structure):
    pass

class OStream(C.Structure):
    pass

Read = C.CFUNCTYPE(C.c_int64, C.POINTER(IStream), C.c_void_p, C.c_uint64)
Write = C.CFUNCTYPE(C.c_int64, C.POINTER(OStream), C.c_void_p, C.c_uint64)
IStream._fields_ = [("ctx", C.c_void_p), ("read", Read)]
OStream._fields_ = [("ctx", C.c_void_p), ("write", Write)]

class State(C.Structure):
    _fields_ = [
        ("save", C.CFUNCTYPE(C.c_bool, PP, C.POINTER(OStream))),
        ("load", C.CFUNCTYPE(C.c_bool, PP, C.POINTER(IStream))),
    ]



def load_and_save(plugin_path, state_json):
    """Load `state_json` into a fresh plugin instance through clap.state and return what it saves."""
    lib = C.CDLL(plugin_path)
    entry = Entry.in_dll(lib, "clap_entry")
    assert entry.init(plugin_path.encode())
    factory = C.cast(entry.get_factory(b"clap.plugin-factory"), C.POINTER(Factory))
    no_ext = GetExt(lambda h, i: None)
    noop = Req(lambda h: None)
    host = Host(Version(1, 2, 2), None, b"state-test", b"", b"", b"0", no_ext, noop, noop, noop)
    plugin = factory.contents.create(factory, C.byref(host), PLUGIN_ID)
    assert plugin and plugin.contents.init(plugin)
    state = C.cast(plugin.contents.get_extension(plugin, b"clap.state"), C.POINTER(State))

    # nih-plug prefixes its JSON with the length as u64 LE. Hand it over in small chunks, like a
    # host streaming from disk might.
    blob = struct.pack("<Q", len(state_json)) + state_json
    pos = [0]

    def read(stream, buf, size):
        n = min(size, len(blob) - pos[0], 7)
        C.memmove(buf, blob[pos[0]:pos[0] + n], n)
        pos[0] += n
        return n

    reader = Read(read)
    assert state.contents.load(plugin, C.byref(IStream(None, reader))), "load failed"

    out = bytearray()

    def write(stream, buf, size):
        out.extend(C.string_at(buf, size))
        return size

    writer = Write(write)
    assert state.contents.save(plugin, C.byref(OStream(None, writer)))
    (length,) = struct.unpack("<Q", out[:8])
    plugin.contents.destroy(plugin)
    entry.deinit()
    return json.loads(out[8:8 + length])


def kept(old, new):
    """Old value survived. Lists may have grown (8 × 16 → 16 × 32): the old entries must be a
    prefix of the new ones."""
    if isinstance(old, list) and isinstance(new, list):
        return len(new) >= len(old) and all(kept(o, n) for o, n in zip(old, new))
    return old == new


def widened_problems(pattern):
    """A pre-version-4 pattern after loading: steps 17–32 and rows 9–16 must be empty, so it
    plays exactly as before."""
    problems = []
    if any(bits >> 16 for bits in pattern["steps"]) or pattern["accent"] >> 16:
        problems.append("steps 17-32 not empty")
    if any(bits >> 32 for bits in pattern["ratchets"]):
        problems.append("ratchets on steps 17-32")
    if any(v for row in pattern["velocities"] for v in row[16:]):
        problems.append("velocities on steps 17-32")
    if pattern["steps"][8:] != [0] * 8 or pattern["ratchets"][8:] != [0] * 8:
        problems.append("rows 9-16 not empty")
    if pattern["notes"][8:] != list(range(44, 52)):
        problems.append(f"rows 9-16 notes: {pattern['notes'][8:]}")
    if pattern["names"][8:] != [f"Pad {i}" for i in range(9, 17)]:
        problems.append(f"rows 9-16 names: {pattern['names'][8:]}")
    if pattern["mute"] >> 8 or pattern["solo"] >> 8:
        problems.append("rows 9-16 muted or soloed")
    return problems


PER_PATTERN = ("steps", "accent", "ratchets", "velocities")


def as_v4(pattern):
    """A version 5 pattern seen as one pattern (A) with the shared rows, like version 4."""
    if "patterns" not in pattern:
        return pattern
    flat = {k: v for k, v in pattern.items() if k != "patterns"}
    flat.update({k: pattern["patterns"][0][k] for k in PER_PATTERN})
    return flat


def patterns_problems(before, new_pattern):
    """A pre-version-5 pattern after loading: pattern A has the old Length as its own length,
    B-H are empty with length 16, Auto-Advance is off and A plays."""
    problems = []
    old_length = before["params"].get("length", {}).get("i32", 16)
    patterns = new_pattern.get("patterns", [])
    if len(patterns) != 8:
        return [f"{len(patterns)} patterns"]
    if patterns[0]["length"] != old_length:
        problems.append(f"pattern A length {patterns[0]['length']}, Length was {old_length}")
    for name, slot in zip("BCDEFGH", patterns[1:]):
        if any(slot["steps"]) or slot["accent"] or any(slot["ratchets"]) or slot["length"] != 16:
            problems.append(f"pattern {name} not empty")
    if new_pattern.get("playing") != 0 or new_pattern.get("auto_advance"):
        problems.append("not playing A, or Auto-Advance on")
    return problems


MIDI_DEFAULTS = {
    "midi_control": False,
    "midi_latch": False,
    "midi_quantize": "bar",
    "midi_base_note": 0,
    "midi_thru": True,
}


def midi_problems(new_pattern):
    """A pre-version-6 pattern after loading: MIDI pattern control off, everything default."""
    return [
        f"{key}: {new_pattern.get(key)!r}, expected {value!r}"
        for key, value in MIDI_DEFAULTS.items()
        if new_pattern.get(key) != value
    ]


def row_length_problems(new_pattern):
    """A pre-version-7 pattern after loading: every row follows its pattern's length (0)."""
    return [
        f"pattern {name} row_lengths: {slot.get('row_lengths')}"
        for name, slot in zip("ABCDEFGH", new_pattern.get("patterns", []))
        if slot.get("row_lengths") != [0] * 16
    ]


def rate_problems(new_pattern):
    """A pre-version-8 pattern after loading: every pattern follows the Rate parameter (0)."""
    return [
        f"pattern {name} rate: {slot.get('rate')}"
        for name, slot in zip("ABCDEFGH", new_pattern.get("patterns", []))
        if slot.get("rate") != 0
    ]


def accent_note_problems(new_pattern):
    """A pre-version-10 pattern after loading: no row has an accent note."""
    notes = new_pattern.get("accent_notes")
    if notes != [None] * 16:
        return [f"accent_notes: {notes}"]
    return []


def row_accent_problems(new_pattern):
    """A pre-version-11 pattern after loading: no row accents in any pattern."""
    return [
        f"pattern {name} row_accents: {slot.get('row_accents')}"
        for name, slot in zip("ABCDEFGH", new_pattern.get("patterns", []))
        if slot.get("row_accents") != [0] * 16
    ]


def all_patterns_problems(old_pattern, new_pattern):
    """A version 5+ pattern after loading: every pattern A–H kept what it had."""
    return [
        f"pattern {name} {key}: {value} -> {new.get(key)}"
        for name, old, new in zip("ABCDEFGH", old_pattern["patterns"], new_pattern["patterns"])
        for key, value in old.items()
        if not kept(value, new.get(key))
    ]


def rate_index_now(old_index):
    """A Rate parameter index saved before 1.5x existed (state version 11 and older: 1/4 1/2 1 2 3
    = 0-4) as the index after it (1/4 1/2 1 1.5 2 3 = 0-5): 2x and 3x moved up one."""
    return old_index + 1 if old_index >= 3 else old_index


# A multiplier index (1/4x 1/2x 1x 1.5x 2x 3x = 0-5, state versions 12-13) as the note value of
# the same speed today (1/1 1/2 1/4 1/8 1/8T 1/16 1/16T 1/32 1/32T = 0-8).
NOTE_VALUE_OF_MULTIPLIER = [2, 3, 5, 6, 7, 8]


def with_todays_rates(before):
    """`before` (a whole saved state) with its Rate parameter and pattern Rates as today's
    values, so an old 2x is expected back as 1/32."""
    before = json.loads(json.dumps(before))
    pattern = json.loads(before["fields"]["pattern"])
    version = pattern.get("version", 1)
    if version >= 14:
        return before
    rate = before["params"].get("rate")
    slots = pattern.get("patterns", [])
    if version < 12:
        if rate is not None:
            rate["i32"] = rate_index_now(rate["i32"])
        for slot in slots:
            if slot.get("rate", 0) >= 4:  # stored as index + 1, 0 = follow
                slot["rate"] += 1
    if rate is not None:
        rate["i32"] = NOTE_VALUE_OF_MULTIPLIER[rate["i32"]]
    for slot in slots:
        if slot.get("rate", 0) >= 1:
            slot["rate"] = NOTE_VALUE_OF_MULTIPLIER[slot["rate"] - 1] + 1
    before["fields"]["pattern"] = json.dumps(pattern)
    return before


def main():
    plugin_path = sys.argv[1]
    fixtures = Path(__file__).parent / "fixtures"
    failures = 0
    for fixture in sorted(fixtures.glob("state-*.json")):
        before = with_todays_rates(json.loads(fixture.read_bytes()))
        after = load_and_save(plugin_path, fixture.read_bytes())
        problems = []
        for key, value in before["params"].items():
            if after["params"].get(key) != value:
                problems.append(f"param {key}: {value} -> {after['params'].get(key)}")
        old_pattern = json.loads(before["fields"]["pattern"])
        new_pattern = json.loads(after["fields"]["pattern"])
        old_version = old_pattern.get("version", 1)
        flat = as_v4(new_pattern)
        for key, value in as_v4(old_pattern).items():
            if key != "version" and not kept(value, flat.get(key)):
                problems.append(f"pattern {key}: {value} -> {flat.get(key)}")
        if old_version < 4:
            problems += widened_problems(flat)
        if old_version < 5:
            problems += patterns_problems(before, new_pattern)
        if old_version < 6:
            problems += midi_problems(new_pattern)
        if old_version < 17 and new_pattern["reset_note"] is not None:
            problems.append(f"reset_note: {new_pattern['reset_note']}")
        if old_version < 17 and new_pattern["play_mode"] != "transport":
            problems.append(f"play_mode: {new_pattern['play_mode']}")
        if old_version < 18 and new_pattern["note_sync"]:
            problems.append("note_sync is on")
        if old_version < 7:
            problems += row_length_problems(new_pattern)
        if old_version < 11:
            problems += row_accent_problems(new_pattern)
        if old_version < 10:
            problems += accent_note_problems(new_pattern)
        if old_version < 8:
            problems += rate_problems(new_pattern)
        if old_version >= 5:
            problems += all_patterns_problems(old_pattern, new_pattern)
        status = "ok" if not problems else "FAIL"
        print(f"{status:4} {fixture.name}")
        for problem in problems:
            print("     ", problem)
        failures += bool(problems)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
