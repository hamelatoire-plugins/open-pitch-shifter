//! Shifts the pitch of any sound with overlapping grains read at a different speed.
//!
//! A new grain starts every half grain. Each one reads the input `ratio` times as fast as it
//! plays, so everything inside it is transposed, and fades in and out with a Hann window. Two
//! windows half their length apart sum to one, so the grains crossfade into a steady sound. A
//! new grain always fades in over what is left of the one before, so a change of grain size
//! crossfades just as evenly.
//! Reading faster runs ahead of the input and reading slower falls behind, so each grain starts
//! from the point that keeps its middle one latency behind the input (ADR 0003).
//!
//! The crossfade between two grains that hold different parts of the waveform cancels some of
//! it and flutters. *Correlate* moves the start of each new grain, by up to the search radius,
//! to where it best matches what the previous grain is playing (ADR 0004). *Jitter* moves it at
//! random instead, which turns the flutter into a softer chorus.
//!
//! The output is the input delayed by the latency: half a grain, the search radius and the three
//! samples the interpolation reads ahead. Every buffer is allocated in [`Shifter::new`], so
//! [`Shifter::process`] is safe to call on the audio thread.

use std::f64::consts::PI;

pub const MAX_CHANNELS: usize = 2;
/// The widest shift either way, in semitones.
pub const MAX_SEMITONES: f32 = 24.0;
pub const MIN_GRAIN_MS: f32 = 10.0;
pub const MAX_GRAIN_MS: f32 = 200.0;
/// The furthest Correlate and Jitter move a grain, as long as that's a quarter grain or less.
pub const MAX_SEARCH_MS: f32 = 10.0;

/// Samples the interpolation reads past the read position.
const MARGIN: usize = 3;
/// A shrinking grain can briefly overlap two older ones, so keep room for four.
const VOICES: usize = 4;
/// How many points of the overlap Correlate compares.
const CORRELATION_POINTS: usize = 128;
/// How many offsets Correlate tries before refining the best one.
const COARSE_OFFSETS: usize = 256;

/// What the next grain does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// The output pitch over the input pitch.
    pub ratio: f32,
    /// How far grains move at random, from 0 to 1 of the search radius. Ignored with Correlate.
    pub jitter: f32,
    /// Line each grain up with the one before it.
    pub correlate: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { ratio: 1.0, jitter: 0.0, correlate: true }
    }
}

/// The ratio for a shift in semitones, within the shifter's range.
pub fn ratio_of(semitones: f32) -> f32 {
    2f32.powf(semitones.clamp(-MAX_SEMITONES, MAX_SEMITONES) / 12.0)
}

#[derive(Debug, Clone, Copy, Default)]
struct Grain {
    active: bool,
    /// The input time read at the grain's first sample.
    source: f64,
    ratio: f64,
    /// The output time of the grain's first sample.
    start: u64,
    /// How long it fades in for. It fades out for the rest of `len`.
    fade_in: usize,
    len: usize,
    /// How many samples it has played.
    played: usize,
}

impl Grain {
    /// Where the grain reads at output time `time`.
    fn source_at(&self, time: f64) -> f64 {
        self.source + self.ratio * (time - self.start as f64)
    }
}

pub struct Shifter {
    sample_rate: f32,
    /// The input, one ring per channel.
    input: [Vec<f32>; MAX_CHANNELS],
    mask: usize,
    /// The number of samples processed so far: the time of the next input sample.
    now: u64,
    grain_len: usize,
    search: usize,
    latency: usize,
    next_grain: u64,
    grains: [Grain; VOICES],
    /// The grain started last, which a new one is lined up with.
    last: Option<usize>,
    rng: u32,
    /// The previous grain's continuation, for Correlate.
    reference: Vec<f32>,
}

impl Shifter {
    pub fn new(sample_rate: f32, grain_ms: f32) -> Self {
        let max_grain = grain_samples(sample_rate, MAX_GRAIN_MS);
        let max_search = (MAX_SEARCH_MS / 1000.0 * sample_rate) as usize;
        let max_ratio = ratio_of(MAX_SEMITONES) as usize;
        // The oldest sample a grain reads is (ratio - 1) grains, a search radius and the margin
        // behind the newest, and the dry signal is a latency behind.
        let size = (max_grain * (max_ratio + 1) + 4 * max_search + 64).next_power_of_two();
        let mut shifter = Self {
            sample_rate,
            input: std::array::from_fn(|_| vec![0.0; size]),
            mask: size - 1,
            now: 0,
            grain_len: 0,
            search: 0,
            latency: 0,
            next_grain: 0,
            grains: [Grain::default(); VOICES],
            last: None,
            rng: 0x9E37_79B9,
            reference: vec![0.0; CORRELATION_POINTS],
        };
        shifter.set_grain_ms(grain_ms);
        shifter
    }

    pub fn latency(&self) -> usize {
        self.latency
    }

    /// The latency a grain of `grain_ms` has.
    pub fn latency_for(sample_rate: f32, grain_ms: f32) -> usize {
        let len = grain_samples(sample_rate, grain_ms);
        len / 2 + search_samples(sample_rate, len) + MARGIN
    }

    pub fn grain_len(&self) -> usize {
        self.grain_len
    }

    /// Changes the grain size from the next grain on. The latency changes with it, but the
    /// grains already playing finish, so the sound carries on.
    pub fn set_grain_ms(&mut self, grain_ms: f32) {
        self.grain_len = grain_samples(self.sample_rate, grain_ms);
        self.search = search_samples(self.sample_rate, self.grain_len);
        self.latency = Self::latency_for(self.sample_rate, grain_ms);
    }

    pub fn reset(&mut self) {
        for ring in &mut self.input {
            ring.fill(0.0);
        }
        self.grains = [Grain::default(); VOICES];
        self.last = None;
        self.next_grain = self.now;
    }

    /// Takes one sample per channel and returns the shifted output and the input delayed by the
    /// latency, for the dry signal. Channels past `input.len()` are silent.
    pub fn process(&mut self, input: &[f32], settings: &Settings, wet: &mut [f32], dry: &mut [f32]) {
        let now = self.now as usize;
        for (c, ring) in self.input.iter_mut().enumerate() {
            ring[now & self.mask] = input.get(c).copied().unwrap_or(0.0);
        }
        if self.now >= self.next_grain {
            let fade_in = self.start_grain(settings);
            self.next_grain = self.now + fade_in as u64;
        }

        let mut out = [0.0f32; MAX_CHANNELS];
        for i in 0..VOICES {
            let grain = self.grains[i];
            if !grain.active {
                continue;
            }
            let window = window(grain.played, grain.fade_in, grain.len);
            let source = grain.source + grain.ratio * grain.played as f64;
            for (c, out) in out.iter_mut().enumerate() {
                *out += window * self.read(c, source);
            }
            let grain = &mut self.grains[i];
            grain.played += 1;
            if grain.played >= grain.len {
                grain.active = false;
            }
        }

        let delayed = now.wrapping_sub(self.latency) & self.mask;
        for c in 0..MAX_CHANNELS {
            if let Some(w) = wet.get_mut(c) {
                *w = out[c];
            }
            if let Some(d) = dry.get_mut(c) {
                *d = self.input[c][delayed];
            }
        }
        self.now += 1;
    }

    /// Starts a grain and returns how long it fades in, which is when the next one starts.
    fn start_grain(&mut self, settings: &Settings) -> usize {
        let t = self.now as f64;
        let half = self.grain_len / 2;
        // Fade in while the previous grain fades out, so the two always sum to one.
        let fade_in = match self.last.map(|i| self.grains[i]).filter(|g| g.active) {
            Some(previous) => (previous.start + previous.len as u64).saturating_sub(self.now).max(1) as usize,
            None => half,
        };
        let len = fade_in + half;
        let search = self.search as f64;
        let ratio = settings.ratio.clamp(ratio_of(-MAX_SEMITONES), ratio_of(MAX_SEMITONES)) as f64;
        // Keep the grain's peak one latency behind. It may not start reading past the newest
        // sample, which a long fade-in after a change of size could ask for. Above an octave
        // up, the end of the grain would read past the newest sample, so start it early enough
        // to end on it instead.
        let (fade_in_f, len_f) = (fade_in as f64, len as f64);
        let centred = t + fade_in_f - half as f64 - search - ratio * fade_in_f;
        let earliest_start = t - search;
        let latest = t + len_f - ratio * len_f - search;
        let source = centred.min(earliest_start).min(latest) - MARGIN as f64;

        let offset = if settings.correlate {
            self.best_offset(source, ratio)
        } else {
            (self.random() * 2.0 - 1.0) * settings.jitter.clamp(0.0, 1.0) as f64 * search
        };

        // A free voice, or the one nearest its end.
        let slot = (0..VOICES)
            .find(|&i| !self.grains[i].active)
            .unwrap_or_else(|| (0..VOICES).max_by_key(|&i| self.grains[i].played).unwrap_or(0));
        self.grains[slot] = Grain {
            active: true,
            source: source + offset,
            ratio,
            start: self.now,
            fade_in,
            len,
            played: 0,
        };
        self.last = Some(slot);
        fade_in
    }

    /// The offset, within the search radius, at which a grain starting from `source` best
    /// matches what the previous grain plays over the coming half grain.
    fn best_offset(&mut self, source: f64, ratio: f64) -> f64 {
        let Some(previous) = self.last.map(|i| self.grains[i]).filter(|g| g.active) else {
            return 0.0;
        };
        let t = self.now as f64;
        let newest = t - MARGIN as f64;
        // Compare only what has arrived and what the previous grain still plays.
        let remaining = (previous.start as f64 + previous.len as f64) - t;
        let arrived = (newest - previous.source_at(t)) / previous.ratio;
        let window = remaining.min(arrived);
        if window < 32.0 {
            return 0.0;
        }
        let points = CORRELATION_POINTS.min(window as usize);
        let step = window / points as f64;
        for i in 0..points {
            self.reference[i] = self.mono(previous.source_at(t + i as f64 * step));
        }

        let search = self.search as i64;
        let score = |offset: i64| {
            let (mut dot, mut energy) = (0.0f32, 1e-12f32);
            for i in 0..points {
                let x = self.mono(source + offset as f64 + ratio * i as f64 * step);
                dot += x * self.reference[i];
                energy += x * x;
            }
            dot / energy.sqrt()
        };

        // Start from no offset, so a tie keeps the grain where it was meant to be.
        let (mut best, mut best_score) = (0i64, score(0));
        let coarse = ((2 * search + 1) as usize / COARSE_OFFSETS).max(1) as i64;
        let mut offset = -search;
        while offset <= search {
            let s = score(offset);
            if s > best_score {
                (best, best_score) = (offset, s);
            }
            offset += coarse;
        }
        if coarse > 1 {
            let around = best;
            for offset in (around - coarse + 1).max(-search)..=(around + coarse - 1).min(search) {
                let s = score(offset);
                if s > best_score {
                    (best, best_score) = (offset, s);
                }
            }
        }
        best as f64
    }

    /// The channels summed at the nearest sample, for comparing grains.
    fn mono(&self, time: f64) -> f32 {
        let i = time.round() as i64 as usize & self.mask;
        self.input.iter().map(|ring| ring[i]).sum()
    }

    /// Reads `channel` at a fractional time with 4-point Hermite interpolation.
    fn read(&self, channel: usize, time: f64) -> f32 {
        let floor = time.floor();
        let frac = (time - floor) as f32;
        let i = floor as i64;
        let ring = &self.input[channel];
        let at = |o: i64| ring[(i + o) as usize & self.mask];
        let (xm1, x0, x1, x2) = (at(-1), at(0), at(1), at(2));
        let c1 = 0.5 * (x1 - xm1);
        let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
        ((c3 * frac + c2) * frac + c1) * frac + x0
    }

    /// A random number in [0, 1), from xorshift.
    fn random(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f64 / u32::MAX as f64
    }
}

/// A grain's length in samples: even, so two grains half a grain apart line up exactly.
fn grain_samples(sample_rate: f32, grain_ms: f32) -> usize {
    let ms = grain_ms.clamp(MIN_GRAIN_MS, MAX_GRAIN_MS);
    ((ms / 1000.0 * sample_rate / 2.0).round() as usize).max(8) * 2
}

fn search_samples(sample_rate: f32, grain_len: usize) -> usize {
    ((MAX_SEARCH_MS / 1000.0 * sample_rate) as usize).min(grain_len / 4)
}

/// A raised-cosine fade in over `fade_in` samples and out over the rest of `len`. With equal
/// halves it's the periodic Hann window. A fade out and a fade in of the same length sum to one.
fn window(i: usize, fade_in: usize, len: usize) -> f32 {
    let w = if i < fade_in {
        0.5 - 0.5 * (PI * i as f64 / fade_in as f64).cos()
    } else {
        0.5 + 0.5 * (PI * (i - fade_in) as f64 / (len - fade_in) as f64).cos()
    };
    w as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pitch::PitchDetector;
    use std::f32::consts::TAU;

    const SR: f32 = 48_000.0;

    /// A tone with a fundamental and decaying harmonics.
    fn tone(freq: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| {
                let t = i as f32 / SR;
                (1..=6).map(|h| 0.3 / h as f32 * (TAU * freq * h as f32 * t).sin()).sum()
            })
            .collect()
    }

    fn noise(len: usize) -> Vec<f32> {
        let mut state = 1u32;
        (0..len)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / (1 << 24) as f32 - 0.5
            })
            .collect()
    }

    fn run(input: &[f32], grain_ms: f32, settings: Settings) -> (Vec<f32>, usize) {
        let mut shifter = Shifter::new(SR, grain_ms);
        let (mut wet, mut dry) = ([0.0; 2], [0.0; 2]);
        let out = input
            .iter()
            .map(|&x| {
                shifter.process(&[x, x], &settings, &mut wet, &mut dry);
                wet[0]
            })
            .collect();
        (out, shifter.latency())
    }

    fn pitch_of(signal: &[f32]) -> f32 {
        let mut detector = PitchDetector::new(SR, 60.0);
        let size = detector.size();
        detector.detect(&signal[signal.len() - size..]).expect("a pitch").freq
    }

    fn rms(signal: &[f32]) -> f32 {
        (signal.iter().map(|x| x * x).sum::<f32>() / signal.len() as f32).sqrt()
    }

    #[test]
    fn no_shift_passes_the_input_through_after_the_latency() {
        let input = noise(30_000);
        for correlate in [false, true] {
            let settings = Settings { ratio: 1.0, jitter: 0.0, correlate };
            let (out, latency) = run(&input, 50.0, settings);
            for i in 10_000..30_000 {
                let error = (out[i] - input[i - latency]).abs();
                assert!(error < 1e-4, "correlate {correlate}: sample {i} is off by {error}");
            }
        }
    }

    #[test]
    fn the_latency_is_half_a_grain_and_the_search() {
        assert_eq!(Shifter::latency_for(SR, 50.0), 1_200 + 480 + 3);
        // A 20 ms grain searches a quarter grain, under the 10 ms limit.
        assert_eq!(Shifter::latency_for(SR, 20.0), 480 + 240 + 3);
    }

    #[test]
    fn shifts_the_pitch_by_the_ratio() {
        for correlate in [true, false] {
            for (freq, semitones) in [(220.0, 7.0), (220.0, -5.0), (110.0, 12.0), (440.0, -12.0), (150.0, 24.0), (330.0, 0.5)] {
                let ratio = ratio_of(semitones);
                let settings = Settings { ratio, jitter: 0.0, correlate };
                let (out, _) = run(&tone(freq, 30_000), 60.0, settings);
                let got = pitch_of(&out);
                let cents = 1200.0 * (got / (freq * ratio)).log2();
                assert!(cents.abs() < 8.0, "correlate {correlate}, {freq} Hz by {semitones}: got {got} Hz ({cents} cents)");
            }
        }
    }

    #[test]
    fn keeps_the_level_with_correlate() {
        for semitones in [-12.0f32, -5.0, 3.0, 7.0, 12.0] {
            let input = tone(180.0, 30_000);
            let settings = Settings { ratio: ratio_of(semitones), jitter: 0.0, correlate: true };
            let (out, _) = run(&input, 60.0, settings);
            let db = 20.0 * (rms(&out[10_000..]) / rms(&input[10_000..])).log10();
            assert!(db.abs() < 1.5, "{semitones} semitones: {db} dB");
        }
    }

    #[test]
    fn every_grain_size_shifts() {
        for grain_ms in [MIN_GRAIN_MS, 35.0, 120.0, MAX_GRAIN_MS] {
            // A grain needs a few periods of the sound to carry its pitch.
            let freq = (4_000.0 / grain_ms).max(150.0);
            let settings = Settings { ratio: ratio_of(5.0), jitter: 0.0, correlate: true };
            let (out, _) = run(&tone(freq, 40_000), grain_ms, settings);
            let cents = 1200.0 * (pitch_of(&out) / (freq * ratio_of(5.0))).log2();
            assert!(cents.abs() < 10.0, "{grain_ms} ms: {cents} cents");
        }
    }

    #[test]
    fn the_dry_output_is_the_input_delayed() {
        let mut shifter = Shifter::new(SR, 40.0);
        let latency = shifter.latency();
        let (mut wet, mut dry) = ([0.0; 2], [0.0; 2]);
        let input: Vec<f32> = (0..5_000).map(|i| (i as f32 * 0.01).sin()).collect();
        for (i, &x) in input.iter().enumerate() {
            shifter.process(&[x, -x], &Settings::default(), &mut wet, &mut dry);
            if i >= latency {
                assert_eq!(dry, [input[i - latency], -input[i - latency]]);
            }
        }
    }

    #[test]
    fn changing_the_grain_size_keeps_the_sound_going() {
        let input = tone(200.0, 48_000);
        let mut shifter = Shifter::new(SR, 30.0);
        let settings = Settings { ratio: ratio_of(-3.0), ..Settings::default() };
        let (mut wet, mut dry) = ([0.0; 2], [0.0; 2]);
        let mut out = Vec::new();
        for (i, &x) in input.iter().enumerate() {
            if i % 4_000 == 0 {
                shifter.set_grain_ms(if i % 8_000 == 0 { 150.0 } else { 30.0 });
            }
            shifter.process(&[x], &settings, &mut wet, &mut dry);
            out.push(wet[0]);
        }
        // No silent gap anywhere after the start.
        for block in out[10_000..].chunks(480) {
            assert!(rms(block) > 0.05, "a block fell to {}", rms(block));
        }
    }

    #[test]
    fn processing_never_allocates() {
        let mut shifter = Shifter::new(96_000.0, MAX_GRAIN_MS);
        let input = noise(40_000);
        let (mut wet, mut dry) = ([0.0; 2], [0.0; 2]);
        nice_assert_no_alloc::assert_no_alloc(|| {
            for (i, &x) in input.iter().enumerate() {
                if i % 10_000 == 0 {
                    shifter.set_grain_ms(MIN_GRAIN_MS + (i / 10_000) as f32 * 50.0);
                }
                let semitones = (i as f32 / 2_000.0).sin() * MAX_SEMITONES;
                let settings = Settings { ratio: ratio_of(semitones), jitter: 1.0, correlate: i % 3 == 0 };
                shifter.process(&[x, x], &settings, &mut wet, &mut dry);
            }
        });
    }
}
