//! The factory presets (ADR 0011).
//!
//! A preset is a list of parameter values by ID, in plain units (switches 0 or 1). Any
//! parameter a preset leaves out goes back to its default, so applying a preset always lands on
//! the same sound. The editor applies them through the host like any other knob move, so
//! they're undoable and automatable, and it shows a preset's name for as long as every
//! parameter still matches it.

use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;

pub struct Preset {
    pub name: &'static str,
    pub description: &'static str,
    pub values: &'static [(&'static str, f32)],
}

pub const PRESETS: [Preset; 11] = [
    Preset {
        name: "Octave Up",
        description: "A clean octave up, with short grains to keep the attacks tight",
        values: &[("pitch", 12.0), ("grain", 45.0)],
    },
    Preset {
        name: "Octave Down",
        description: "A clean octave down, with long grains to keep low notes steady",
        values: &[("pitch", -12.0), ("grain", 90.0)],
    },
    Preset {
        name: "Sub Octave Blend",
        description: "An octave down under the original, to thicken a bass or a voice",
        values: &[("pitch", -12.0), ("grain", 100.0), ("mix", 0.5)],
    },
    Preset {
        name: "Fifth Above",
        description: "A harmony a perfect fifth up, blended with the original",
        values: &[("pitch", 7.0), ("grain", 60.0), ("mix", 0.5)],
    },
    Preset {
        name: "Fourth Below",
        description: "A harmony a perfect fourth down, blended with the original",
        values: &[("pitch", -5.0), ("grain", 70.0), ("mix", 0.5)],
    },
    Preset {
        name: "Third Above",
        description: "A major third up, blended in, for a quick two-part harmony",
        values: &[("pitch", 4.0), ("grain", 60.0), ("mix", 0.45)],
    },
    Preset {
        name: "Detune Doubler",
        description: "A copy a few cents off, loosely timed, for a double-tracked width",
        values: &[("fine", 12.0), ("grain", 40.0), ("jitter", 0.35), ("correlate", 0.0), ("mix", 0.5)],
    },
    Preset {
        name: "Octave Shimmer",
        description: "A soft, wavering octave up behind the original, for pads and guitars",
        values: &[("pitch", 12.0), ("grain", 140.0), ("jitter", 0.5), ("correlate", 0.0), ("mix", 0.35)],
    },
    Preset {
        name: "Tiny Voice",
        description: "A small, high voice a major sixth up",
        values: &[("pitch", 9.0), ("grain", 30.0)],
    },
    Preset {
        name: "Giant Voice",
        description: "A huge, slow voice almost an octave down",
        values: &[("pitch", -9.0), ("grain", 110.0)],
    },
    Preset {
        name: "Glitch Grains",
        description: "Tiny grains scattered at random, a fourth up: stuttery and broken",
        values: &[("pitch", 5.0), ("fine", -15.0), ("grain", 12.0), ("jitter", 1.0), ("correlate", 0.0)],
    },
];

/// The parameters a preset doesn't set itself: the MIDI control, which belongs to how the
/// plugin is played rather than to the sound.
pub const KEPT: [&str; 2] = ["midi", "root"];

impl Preset {
    /// The normalized value this preset gives the parameter, or `None` for one it keeps.
    ///
    /// # Safety
    ///
    /// `param` must point into parameters that are still alive.
    pub unsafe fn target(&self, id: &str, param: ParamPtr) -> Option<f32> {
        if KEPT.contains(&id) {
            return None;
        }
        unsafe {
            Some(match self.values.iter().find(|(i, _)| *i == id) {
                Some(&(_, plain)) => param.preview_normalized(plain),
                None => param.default_normalized_value(),
            })
        }
    }

    /// Whether every parameter matches this preset.
    pub fn matches(&self, params: &dyn Params) -> bool {
        params.param_map().into_iter().all(|(id, ptr, _)| unsafe {
            self.target(&id, ptr).is_none_or(|t| (ptr.unmodulated_normalized_value() - t).abs() < 1e-4)
        })
    }

    /// Sets every parameter through the host, as one gesture per parameter.
    pub fn apply(&self, params: &dyn Params, gui: &GuiContext) {
        for (id, ptr, _) in params.param_map() {
            unsafe {
                if let Some(t) = self.target(&id, ptr) {
                    gui.raw_begin_set_parameter(ptr);
                    gui.raw_set_parameter_normalized(ptr, t);
                    gui.raw_end_set_parameter(ptr);
                }
            }
        }
    }
}

/// The preset the parameters match, if any.
pub fn current(params: &dyn Params) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.matches(params))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shifter::{ratio_of, Settings, Shifter};
    use crate::PitchShifterParams;

    /// Sets the parameters the way the host would once the editor applies `preset`.
    fn load(params: &PitchShifterParams, preset: &Preset) {
        for (id, ptr, _) in params.param_map() {
            unsafe {
                if let Some(t) = preset.target(&id, ptr) {
                    ptr._internal_set_normalized_value(t);
                }
            }
        }
    }

    fn set_plain(params: &PitchShifterParams, id: &str, plain: f32) {
        let (_, ptr, _) = params.param_map().into_iter().find(|(i, _, _)| i == id).unwrap();
        unsafe { ptr._internal_set_normalized_value(ptr.preview_normalized(plain)) };
    }

    #[test]
    fn presets_name_real_parameters_in_range() {
        let params = PitchShifterParams::default();
        let map = params.param_map();
        for preset in &PRESETS {
            for &(id, plain) in preset.values {
                assert!(!KEPT.contains(&id), "{}: sets {id}, which presets keep", preset.name);
                let (_, ptr, _) = map
                    .iter()
                    .find(|(i, _, _)| i == id)
                    .unwrap_or_else(|| panic!("{}: no parameter {id}", preset.name));
                let back = unsafe { ptr.preview_plain(ptr.preview_normalized(plain)) };
                assert!(
                    (back - plain).abs() <= plain.abs() * 1e-3 + 1e-3,
                    "{}: {id} = {plain} comes back as {back}",
                    preset.name
                );
            }
        }
        let mut names: Vec<_> = PRESETS.iter().map(|p| p.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), PRESETS.len(), "preset names repeat");
    }

    #[test]
    fn an_applied_preset_is_recognised_until_a_knob_moves() {
        let params = PitchShifterParams::default();
        assert!(current(&params).is_none());
        for preset in &PRESETS {
            load(&params, preset);
            assert_eq!(current(&params).map(|p| p.name), Some(preset.name));
            // The MIDI settings don't count.
            set_plain(&params, "midi", 1.0);
            set_plain(&params, "root", 48.0);
            assert_eq!(current(&params).map(|p| p.name), Some(preset.name));
        }
        set_plain(&params, "fine", 37.0);
        assert!(current(&params).is_none());
    }

    #[test]
    fn every_preset_shifts_a_tone_without_nans() {
        const SR: f32 = 48_000.0;
        for preset in &PRESETS {
            let params = PitchShifterParams::default();
            load(&params, preset);
            let settings = Settings {
                ratio: ratio_of(params.knob_shift()),
                jitter: params.jitter.value(),
                correlate: params.correlate.value(),
            };
            let mut shifter = Shifter::new(SR, params.grain.value());
            let (mut wet, mut dry) = ([0.0; 2], [0.0; 2]);
            let mut energy = 0.0;
            for i in 0..SR as usize {
                let x = 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / SR).sin();
                shifter.process(&[x, -x], &settings, &mut wet, &mut dry);
                for v in wet.iter().chain(&dry) {
                    assert!(v.is_finite() && v.abs() < 4.0, "{}: {v}", preset.name);
                }
                energy += wet[0] * wet[0];
            }
            assert!(energy > 1.0, "{} is silent", preset.name);
        }
    }
}
