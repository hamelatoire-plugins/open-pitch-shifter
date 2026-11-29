---
status: accepted (built)
---

# Correlate lines each grain up with the one before

Crossfading two grains that hold different parts of a waveform cancels some of it, which flutters at the grain rate. With **Correlate** on (the default), each new grain may start up to the search radius earlier or later than planned: whichever offset makes the first half of the new grain best match what the previous grain plays over the same stretch. The match is the normalised cross-correlation of the two, summed across channels so both channels move together and the stereo image holds. This is the idea behind WSOLA.

The search compares up to 128 points of the overlap and at most 256 coarse offsets, then refines around the best one sample at a time. That caps the work per grain, so a 10 ms grain at 96 kHz costs the same as a 200 ms one. It starts from no offset and only moves on a strictly better match, so when nothing is shifted the grains stay where they were and the output is the input delayed exactly (`no_shift_passes_the_input_through_after_the_latency` checks both modes).

**Jitter** applies only with Correlate off: it moves each grain by a random part of the search radius instead, which spreads the flutter into a softer chorus. The editor greys out Jitter while Correlate is on.

## Considered Options

- **Lining up on detected pitch periods:** exact for a single voice, but meaningless for chords and noise.
- **Searching the whole grain:** better matches on very low notes, but the latency would grow by a whole grain.

## Consequences

- The search radius is 10 ms or a quarter grain, whichever is shorter. It adds to the latency ([ADR 0005](0005-latency-is-half-a-grain-and-the-search.md)), and periods longer than it (below about 100 Hz) are lined up less exactly.
- The search only compares input that has arrived, so at large upward shifts it compares less of the overlap.
