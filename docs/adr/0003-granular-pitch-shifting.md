---
status: accepted (built)
---

# The pitch is shifted with overlapping grains, for any sound

Open Pitch Shifter has to move anything up or down by as much as two octaves: voices, chords, drums, pads, a whole mix. `src/shifter.rs` is a granular (delay-line) shifter. A new grain starts every half grain. Each grain reads the input `ratio` times as fast as it plays, which transposes everything inside it, and fades in and out with a raised cosine. A fade-out and a fade-in of the same length sum to one, so with equal halves consecutive grains crossfade into a steady sound. Reading faster runs ahead of the input and reading slower falls behind, so each grain starts from the point that keeps its peak one latency behind the input ([ADR 0005](0005-latency-is-half-a-grain-and-the-search.md)).

Each new grain fades in over whatever the previous grain has left. Normally that's half a grain, but when the Grain size changes, the new grain fades in for the old half-grain and out for the new one. The crossfade still sums to one and the sound carries on with no gap (`changing_the_grain_size_keeps_the_sound_going`).

Samples are read with 4-point Hermite interpolation, which costs little and keeps the high end cleaner than linear interpolation at large ratios.

## Considered Options

- **PSOLA, like Open Auto Pitch:** keeps a voice's formants, but needs one clear pitch. Chords, drums and mixes come out broken.
- **A phase vocoder (FFT):** handles chords well and smooths the grain flutter, but smears attacks, costs far more and adds a large fixed latency. A possible later "Quality" mode.
- **Resampling with time-stretching (what offline tools do):** the cleanest result, but it needs the whole clip, so it can't run live in an insert.

## Consequences

- Formants move with the pitch, so a voice shifted far sounds smaller or larger. A formant control would need a different engine.
- Grains that hold different parts of a waveform can partly cancel and flutter at the grain rate. Correlate ([ADR 0004](0004-correlate-lines-up-the-grains.md)) and Jitter address it.
- A grain needs a few periods of the sound to carry its pitch. Very short grains on low sounds turn rough, which is why Correlate is on by default.
- `shifts_the_pitch_by_the_ratio`, `keeps_the_level_with_correlate` and `every_grain_size_shifts` check the shifter on synthetic tones. Keep them passing.
