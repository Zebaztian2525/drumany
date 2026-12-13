# Changelog

All notable changes to Drumany are listed here.

## 0.1.1

Bug fixes.

- Windows: Get pad names and Match by name without Drumany Helper showed a raw network error
  ("os error 10054") instead of the usual "No reply" message with how to add the Helper.
  A connection reset or an unreachable port from the Helper now counts as no reply. (#3)
- Release build: GitHub Actions updated to versions that run on Node.js 24 (checkout,
  upload-artifact, download-artifact, action-gh-release).

## 0.1.0

First release (pre-release): a CLAP MIDI drum step sequencer for Bitwig Studio, for Linux,
Windows and macOS.

- 16 rows × 32 steps with accents, ratchets and velocity per step
- Eight patterns A–H with their own length and Rate, polymeter rows, Auto-Advance and MIDI control
- Groove: Swing, Humanize, Drift, Chaos and Seed
- MIDI import (with favorites) and export
- Drumany Helper script: pad names and notes from Bitwig's Drum Machine
- Undo and Redo, help tips, English and Swedish
