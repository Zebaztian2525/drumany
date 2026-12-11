"""Writes the hand-made MIDI files in tests/fixtures/midi used by the import tests.

usage: python3 tests/make_midi.py
"""
import struct
from pathlib import Path

OUT = Path(__file__).parent / "fixtures" / "midi"


def vlq(n):
    out = [n & 0x7F]
    n >>= 7
    while n:
        out.append(0x80 | (n & 0x7F))
        n >>= 7
    return bytes(reversed(out))


def write(name, ppq, hits, channel=9, numerator=4):
    """hits: (tick, note, velocity). Each note lasts a 32nd note."""
    events = []
    for tick, note, vel in hits:
        events.append((tick, 1, bytes([0x90 | channel, note, vel])))
        events.append((tick + ppq // 8, 0, bytes([0x80 | channel, note, 0])))
    events.sort(key=lambda e: (e[0], e[1]))
    track = bytearray(b"\x00\xff\x58\x04" + bytes([numerator, 2, 0x18, 8]))
    now = 0
    for tick, _, data in events:
        track += vlq(tick - now) + data
        now = tick
    track += b"\x00\xff\x2f\x00"
    head = b"MThd" + struct.pack(">IHHH", 6, 0, 1, ppq)
    (OUT / name).write_bytes(head + b"MTrk" + struct.pack(">I", len(track)) + track)


def steps(ppq, note, vel, *positions):
    return [(int(p * ppq / 4), note, vel) for p in positions]


# One bar of GM: kick 36/35, snare 38/40, hats 42/44/46, clap, crash, ride.
p = 480
write("gm-1bar.mid", p,
      steps(p, 36, 120, 0) + steps(p, 35, 100, 8) + steps(p, 36, 100, 10)
      + steps(p, 38, 110, 4) + steps(p, 40, 90, 12)
      + steps(p, 42, 90, 0, 4, 8, 12) + steps(p, 44, 70, 2, 6, 10, 14)
      + steps(p, 46, 100, 14) + steps(p, 39, 80, 12)
      + steps(p, 49, 127, 0) + steps(p, 51, 60, 2, 6))

# Two bars in the Bitwig layout, ppq 96 (24 ticks per step), with a late and an early hat.
p = 96
write("bitwig-2bars.mid", p,
      steps(p, 36, 110, 0, 8, 16, 24, 26) + steps(p, 37, 100, 4, 12, 20, 28)
      + [(2 * 24 + 5, 38, 80), (18 * 24 - 6, 38, 80)] + steps(p, 40, 90, 31))

# Ratchets on note 38: 2 hits on step 0, 3 on step 4, 4 on step 8, one on step 12.
# A flam on 37 at step 4 and plain sixteenths on 36.
p = 480
write("ratchets.mid", p,
      steps(p, 38, 90, 0, 0.5, 4, 4 + 1 / 3, 4 + 2 / 3, 8, 8.25, 8.5, 8.75, 12)
      + [(476, 37, 70), (486, 37, 100)] + steps(p, 36, 100, 0, 1, 2, 3))

# Four bars of kick on every beat: everything after two bars is cut.
write("long-4bars.mid", p, steps(p, 36, 100, *range(0, 64, 4)))

# GM with 4 core sounds and 14 other notes (47–60): 59 and 60 are used least.
many = steps(p, 36, 100, 0) + steps(p, 38, 100, 4) + steps(p, 42, 100, 2) + steps(p, 46, 100, 6)
for i, note in enumerate(range(47, 59)):
    many += steps(p, note, 90, i, i + 16)
many += steps(p, 59, 80, 13) + steps(p, 60, 80, 15)
write("gm-many-notes.mid", p, many)

# Eight bars, ppq 480. In bar b the kick (36) is on step b - 1 with velocity 60 + b. Bar 4 has a
# 2-hit ratchet on 37 at step 12, bar 5 has 39 on step 15, and note 40 comes a little before
# bar 3 (rounds to its first step).
eight = []
for bar in range(8):
    eight += steps(p, 36, 61 + bar, bar * 16 + bar)
eight += steps(p, 37, 90, 3 * 16 + 12, 3 * 16 + 12.5)
eight += steps(p, 39, 90, 4 * 16 + 15)
eight += steps(p, 40, 90, 2 * 16 - 0.3)
write("eight-bars.mid", p, eight)

# Two bars of 3/4 (read as 4/4, with a warning in the panel).
write("waltz-3-4.mid", p, steps(p, 36, 100, 0, 12) + steps(p, 38, 100, 4, 8, 16, 20), numerator=3)
