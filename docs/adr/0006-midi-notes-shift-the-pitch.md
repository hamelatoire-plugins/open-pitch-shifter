---
status: accepted (built)
---

# Held MIDI notes add to the shift

With **MIDI** on, a held MIDI note shifts the sound by its distance from the **Root** note (C4 by default), on top of Pitch and Fine. Holding E4 over a C4 root adds four semitones, so a keyboard or a MIDI clip can play the sound as a melody, the way a sampler would. With several notes held, the last one pressed wins, and releasing it returns to the one held before (up to 16 notes are remembered). When no note is held, the knobs' shift plays. The total is limited to two octaves either way.

Notes take effect at the sample their event is timed for, and each new grain uses the shift of the moment it starts, so a note change lands within half a grain.

## Considered Options

- **Pitch from MIDI only:** simpler, but the knobs would do nothing while MIDI is on.
- **Gliding between notes:** smoother legato, but it needs another setting. Automating Fine covers most of it.

## Consequences

- The plugin takes MIDI input (`MidiConfig::Basic`), so hosts offer to route a MIDI track to it. Hosts that don't route MIDI to effects can still use the knobs.
- A note-off for every key at once (which some hosts send when they stop) releases every note.
