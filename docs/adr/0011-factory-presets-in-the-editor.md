---
status: accepted (built)
---

# Factory presets are applied by the editor through the host

The editor has a preset menu with eleven factory presets: Octave Up, Octave Down, Sub Octave Blend, Fifth Above, Fourth Below, Third Above, Detune Doubler, Octave Shimmer, Tiny Voice, Giant Voice and Glitch Grains. A preset is a list of parameter IDs and plain values in `src/presets.rs`; any parameter it leaves out goes back to its default, so applying a preset always gives the same sound.

The MIDI control and the root note are left where they are, since they belong to how the plugin is played, not to the sound: a preset can be picked while a keyboard is playing it. Unlike the other plugins, Mix is part of the preset, because a harmony or a doubler is the shifted sound blended with the original, and an octave up is the shifted sound alone.

Applying a preset sets each parameter through the host like a knob move, so it's undoable and recorded by automation. Factory presets add nothing to the session: the menu shows a preset's name for as long as every parameter matches it, and "Custom" once something moves. User presets sit beside them in the same menu, as JSON files (ADR 0013).

## Considered Options

- **A preset parameter the host can automate:** switching it would have to set every other parameter from the audio thread, which hosts don't expect, and its saved value could disagree with the knobs.
- **The host's own preset system:** it differs per format and host, and CLAP presets need a preset-discovery factory nice-plug doesn't provide.
- **Keeping Mix out of the presets, like the other plugins:** the harmony presets would then sound like a plain shift at the default mix of 100%.

## Consequences

- Adding a preset is a new entry in `PRESETS`. Tests check that every value names a real parameter and fits its range, that an applied preset is recognised, and that every preset shifts a tone without NaNs.
- Changing Grain size through a preset changes the latency, which the plugin reports to the host as for a knob move.
- The presets only use generic names. Don't name them after products or brands.
