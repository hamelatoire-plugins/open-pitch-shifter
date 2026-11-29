---
status: accepted (built)
---

# The latency is half a grain and the search radius

A grain that reads faster than real time needs input from ahead of where it plays. The shifter keeps the middle of each grain one latency behind the input: half a grain, plus the search radius that Correlate and Jitter may move a grain by, plus three samples for the interpolation. At the default 60 ms grain that's about 40 ms, and from 8 ms (10 ms grains) to 110 ms (200 ms grains). The plugin reports it to the host whenever Grain size changes, so the host keeps the shifted sound in time with the other tracks, and the dry signal Mix blends in is delayed by the same amount.

Half a grain is enough for shifts up to an octave up. Higher than that, the end of a grain would read past the newest sample, so the grain starts earlier instead and its middle lands a little early. Downward shifts never read ahead.

## Considered Options

- **Zero latency (each grain starts at the newest sample):** what many live pitch shifters do, but downward shifts then lag by up to half a grain while upward ones don't, so the timing moves as the pitch moves.
- **A fixed latency for the largest grain:** steady, but about 110 ms on every track, even with small grains.

## Consequences

- Changing Grain size changes the latency. Hosts handle that, but some briefly pause or click when it happens, so Grain size isn't something to automate during playback.
- Above an octave up, a grain's timing lands early, by up to a whole grain at +24 semitones.
- The standalone can't report latency, so its output is late by the latency.
