use nice_plug::midi::Key;
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

mod editor;
pub mod notes;
#[cfg(test)]
mod pitch;
pub mod presets;
pub mod shifter;
pub mod user_presets;

use shifter::{Settings, Shifter, MAX_CHANNELS, MAX_GRAIN_MS, MAX_SEMITONES, MIN_GRAIN_MS};

/// No MIDI note held, in [`Shared::midi_note`].
pub const NO_NOTE: i32 = -1;
/// How many points the history graph keeps: one every 10 ms, so about 5 seconds.
pub const GRAPH_LENGTH: usize = 512;
/// How many MIDI notes can be held at once. The last one pressed sets the shift.
const HELD_NOTES: usize = 16;

/// What the audio thread hands to the editor.
pub struct Shared {
    /// The shift being applied, in semitones.
    pub shift: AtomicF32,
    /// The MIDI note shifting the sound, or [`NO_NOTE`].
    pub midi_note: AtomicI32,
    /// The latency of the grain size, in seconds.
    pub latency_seconds: AtomicF32,
    /// The input's peak and the shift for each 10 ms, in a ring that `graph_head` points one
    /// past the end of.
    pub graph_level: Box<[AtomicF32]>,
    pub graph_shift: Box<[AtomicF32]>,
    pub graph_head: AtomicUsize,
}

impl Default for Shared {
    fn default() -> Self {
        let ring = || (0..GRAPH_LENGTH).map(|_| AtomicF32::new(0.0)).collect();
        Self {
            shift: AtomicF32::new(0.0),
            midi_note: AtomicI32::new(NO_NOTE),
            latency_seconds: AtomicF32::new(0.0),
            graph_level: ring(),
            graph_shift: ring(),
            graph_head: AtomicUsize::new(0),
        }
    }
}

#[derive(Params)]
pub struct PitchShifterParams {
    /// The shift in whole semitones.
    #[id = "pitch"]
    pub pitch: FloatParam,
    /// Added to the pitch, in cents.
    #[id = "fine"]
    pub fine: FloatParam,
    /// The length of each grain. Longer is smoother on sustained sounds, shorter keeps attacks.
    #[id = "grain"]
    pub grain: FloatParam,
    /// How far grains move at random when Correlate is off.
    #[id = "jitter"]
    pub jitter: FloatParam,
    /// Line each grain up with the one before it.
    #[id = "correlate"]
    pub correlate: BoolParam,
    /// The shifted sound over the dry one.
    #[id = "mix"]
    pub mix: FloatParam,
    /// Held MIDI notes add their distance from the root to the shift.
    #[id = "midi"]
    pub midi: BoolParam,
    /// The MIDI note that shifts by nothing.
    #[id = "root"]
    pub root: IntParam,

    /// The user preset last loaded or saved, so the menu still shows it after the editor or
    /// the project is reopened (ADR 0016).
    #[persist = "user-preset"]
    pub user_preset: Arc<RwLock<String>>,
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

impl Default for PitchShifterParams {
    fn default() -> Self {
        Self {
            pitch: FloatParam::new(
                "Pitch",
                0.0,
                FloatRange::Linear { min: -MAX_SEMITONES, max: MAX_SEMITONES },
            )
            .with_step_size(1.0)
            .with_unit(" st")
            .with_value_to_string(Arc::new(|v| format!("{v:+.0}"))),
            fine: FloatParam::new("Fine", 0.0, FloatRange::Linear { min: -100.0, max: 100.0 })
                .with_step_size(1.0)
                .with_unit(" cents")
                .with_value_to_string(Arc::new(|v| format!("{v:+.0}"))),
            grain: FloatParam::new(
                "Grain size",
                60.0,
                FloatRange::Skewed {
                    min: MIN_GRAIN_MS,
                    max: MAX_GRAIN_MS,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_step_size(1.0)
            .with_unit(" ms"),
            jitter: percent("Jitter", 0.0),
            correlate: BoolParam::new("Correlate", true),
            mix: percent("Mix", 1.0),
            midi: BoolParam::new("MIDI control", false),
            root: IntParam::new("Root note", 60, IntRange::Linear { min: 0, max: 127 })
                .with_value_to_string(Arc::new(notes::note_name))
                .with_string_to_value(Arc::new(notes::parse_note)),
            user_preset: Arc::new(RwLock::new(String::new())),
        }
    }
}

impl PitchShifterParams {
    /// The shift set by the knobs, in semitones.
    pub fn knob_shift(&self) -> f32 {
        self.pitch.value() + self.fine.value() / 100.0
    }
}

pub struct PitchShifter {
    params: Arc<PitchShifterParams>,
    editor_state: Arc<EguiEditorState>,
    shared: Arc<Shared>,
    /// Created in `activate()`, once the sample rate is known.
    shifter: Option<Shifter>,
    sample_rate: f32,
    grain_ms: f32,
    /// The MIDI notes held, oldest first.
    held: [u8; HELD_NOTES],
    held_len: usize,
    /// The input's peak since the last graph point, and how many samples it covers.
    graph_peak: f32,
    graph_count: usize,
}

impl Default for PitchShifter {
    fn default() -> Self {
        Self {
            params: Arc::new(PitchShifterParams::default()),
            editor_state: editor::default_state(),
            shared: Arc::new(Shared::default()),
            shifter: None,
            sample_rate: 48_000.0,
            grain_ms: 60.0,
            held: [0; HELD_NOTES],
            held_len: 0,
            graph_peak: 0.0,
            graph_count: 0,
        }
    }
}

impl PitchShifter {
    fn publish_latency(&self, shifter: &Shifter) {
        self.shared
            .latency_seconds
            .store(shifter.latency() as f32 / self.sample_rate, Ordering::Relaxed);
    }

    fn release(&mut self, note: u8) {
        if let Some(i) = self.held[..self.held_len].iter().position(|&n| n == note) {
            self.held.copy_within(i + 1..self.held_len, i);
            self.held_len -= 1;
        }
    }

    fn press(&mut self, note: u8) {
        self.release(note);
        if self.held_len == HELD_NOTES {
            self.held.copy_within(1.., 0);
            self.held_len -= 1;
        }
        self.held[self.held_len] = note;
        self.held_len += 1;
    }

    fn handle(&mut self, event: NoteEvent<()>) {
        match event {
            NoteEvent::NoteOn { key, .. } => {
                if let Some(note) = key.number() {
                    self.press(note);
                }
            }
            // A note off for any key, which some hosts send to stop everything.
            NoteEvent::NoteOff { key: Key::Wildcard, .. } => self.held_len = 0,
            NoteEvent::NoteOff { key: Key::Number(note), .. } => self.release(note),
            _ => {}
        }
    }

    /// The last note pressed and still held.
    fn current_note(&self) -> Option<u8> {
        self.held[..self.held_len].last().copied()
    }
}

impl Plugin for PitchShifter {
    const NAME: &'static str = "Open Pitch Shifter";
    const VENDOR: &'static str = "hamelatoire";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = editor::Editor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.editor_state.clone(), self.params.clone(), self.shared.clone())
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.grain_ms = self.params.grain.value();
        let shifter = Shifter::new(self.sample_rate, self.grain_ms);
        context.set_latency_samples(shifter.latency() as u32);
        self.publish_latency(&shifter);
        self.shifter = Some(shifter);
        true
    }

    fn reset(&mut self) {
        if let Some(shifter) = self.shifter.as_mut() {
            shifter.reset();
        }
        self.held_len = 0;
        self.shared.midi_note.store(NO_NOTE, Ordering::Relaxed);
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(mut shifter) = self.shifter.take() else {
            return ProcessStatus::Normal;
        };
        let params = self.params.clone();
        let grain_ms = params.grain.value();
        if grain_ms != self.grain_ms {
            self.grain_ms = grain_ms;
            shifter.set_grain_ms(grain_ms);
            context.set_latency_samples(shifter.latency() as u32);
            self.publish_latency(&shifter);
        }
        let midi = params.midi.value();
        let root = params.root.value();
        let knob_shift = params.knob_shift();
        let graph_block = (self.sample_rate / 100.0) as usize;

        let mut input = [0.0; MAX_CHANNELS];
        let (mut wet, mut dry) = ([0.0; MAX_CHANNELS], [0.0; MAX_CHANNELS]);
        let mut next_event = context.next_event();
        let mut shift = knob_shift;
        for (i, mut samples) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > i as u32 {
                    break;
                }
                self.handle(event);
                next_event = context.next_event();
            }
            let note = self.current_note().filter(|_| midi);
            shift = knob_shift + note.map_or(0.0, |n| (n as i32 - root) as f32);
            shift = shift.clamp(-MAX_SEMITONES, MAX_SEMITONES);
            let settings = Settings {
                ratio: shifter::ratio_of(shift),
                jitter: params.jitter.value(),
                correlate: params.correlate.value(),
            };

            let channels = samples.len().min(MAX_CHANNELS);
            for (c, x) in input[..channels].iter_mut().enumerate() {
                *x = samples.get_mut(c).copied().unwrap_or(0.0);
                self.graph_peak = self.graph_peak.max(x.abs());
            }
            let mix = params.mix.smoothed.next();
            shifter.process(&input[..channels], &settings, &mut wet, &mut dry);
            for c in 0..channels {
                if let Some(sample) = samples.get_mut(c) {
                    *sample = dry[c] + (wet[c] - dry[c]) * mix;
                }
            }

            self.graph_count += 1;
            if self.graph_count >= graph_block {
                let shared = &*self.shared;
                let head = shared.graph_head.load(Ordering::Relaxed);
                shared.graph_level[head].store(self.graph_peak, Ordering::Relaxed);
                shared.graph_shift[head].store(shift, Ordering::Relaxed);
                shared.graph_head.store((head + 1) % GRAPH_LENGTH, Ordering::Relaxed);
                self.graph_peak = 0.0;
                self.graph_count = 0;
            }
        }
        // Events after the last sample.
        while let Some(event) = next_event {
            self.handle(event);
            next_event = context.next_event();
        }

        self.shared.shift.store(shift, Ordering::Relaxed);
        let note = self.current_note().filter(|_| midi).map_or(NO_NOTE, i32::from);
        self.shared.midi_note.store(note, Ordering::Relaxed);
        self.shifter = Some(shifter);
        ProcessStatus::Normal
    }
}

impl ClapPlugin for PitchShifter {
    const CLAP_ID: &'static str = "com.hamelatoire.pitch-shifter";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Shifts the pitch of any sound up or down two octaves, by knob or by MIDI note");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::PitchShifter,
        ClapFeature::Mono,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for PitchShifter {
    const VST3_CLASS_ID: [u8; 16] = *b"HamelatoirePShft";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(PitchShifter);
nice_export_vst3!(PitchShifter);
