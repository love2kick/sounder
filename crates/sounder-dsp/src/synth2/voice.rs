//! The state of a voice and its settings for a control block.

use sounder_core::route::INSERTS;
use sounder_modkit::{Ramp, SOURCE_COUNT, SourceValues, VoiceMods};

use super::filters::{FilterChannel, FilterFrame};
use super::fx::FX_TARGETS;
use super::insert::InsertFrame;
use super::noise::Noise;
use super::osc::OscControl;
use super::params::{
    AMP_ENV, ATTACK, DECAY, FILTER_ENV, MAX_UNISON, MOD_ENV, OSCILLATORS, PARAM_COUNT, RELEASE,
    SUSTAIN, VOICES,
};
use super::targets::AUDIO_TARGETS;
use super::warp_over::WarpOver;
use crate::envelope::Adsr;
use crate::filter::kind::{Coefficients, MoreFilter};
use crate::glide::Glide;
use crate::instrument::{NoteState, Voice};
use crate::lfo::Lfo;
use crate::smoothed::SmoothedValue;

/// The parts of a voice that only the filter types and the inserts of phase
/// 106 use. They stay out of [`SynthVoice`]: the voice loop keeps its size.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct VoiceMore {
    pub(super) filters: [[MoreFilter; 2]; 2],
    /// The coefficients of each filter for this control block.
    pub(super) coefficients: [Coefficients; 2],
    /// The settings of the inserts that the route runs.
    pub(super) inserts: [InsertFrame; INSERTS],
    /// The modulation of the [`FX_TARGETS`] in the last control block.
    pub(super) fx_mods: [f32; FX_TARGETS.len()],
    /// The oversampling of the warps with corners.
    pub(super) warp_over: WarpOver,
}

/// One voice of the synth.
#[derive(Debug, Clone, Copy)]
pub(super) struct SynthVoice {
    pub(super) state: NoteState,
    pub(super) filter_env: Adsr,
    pub(super) mod_env: Adsr,
    /// The phases of the unison copies of each oscillator, in cycles.
    pub(super) phases: [[f32; MAX_UNISON]; OSCILLATORS],
    pub(super) sub_phase: f32,
    pub(super) noise: Noise,
    /// The filters: two filters, two sides.
    pub(super) filters: [[FilterChannel; 2]; 2],
    pub(super) lfos: [Lfo; 2],
    /// The frames since the note start.
    pub(super) age: u32,
    /// The pitch in semitones (MIDI note numbers) with the glide.
    pub(super) glide: Glide,
    /// The pitch bend of the note (MPE) in semitones.
    pub(super) note_bend: SmoothedValue,
    /// The random value of the note, from -1 to 1.
    pub(super) random: f32,
    /// The LFO values of the last frame: the sources of this frame.
    pub(super) lfo_values: [f32; 2],
    /// The frames until the next control block.
    pub(super) countdown: u32,
    /// The settings of the current control block.
    pub(super) block: VoiceControl,
    /// The last pitch and its phase increment: a pitch that stays needs no new `exp2`.
    pub(super) pitch_cache: (f32, f32),
    /// The phase increments of the unison copies of each oscillator.
    pub(super) increments: [[f32; MAX_UNISON]; OSCILLATORS],
    /// The increment of each oscillator and the frame generation of `increments`.
    pub(super) increments_key: [(f32, u32); OSCILLATORS],
    /// The last cutoff, resonance and step rate of each filter: the same
    /// values need no new coefficients.
    pub(super) filter_cache: [(f32, f32, f32); 2],
    /// The last base cutoff and octave change of each filter, and the cutoff.
    pub(super) cutoff_cache: [((f32, f32), f32); 2],
    /// The index of the voice, for the voice source.
    pub(super) index: u8,
    /// The LFOs, envelopes and lanes of the kit.
    pub(super) kit: VoiceMods,
    /// The modulation of each of the [`AUDIO_TARGETS`], sample by sample.
    pub(super) ramps: [Ramp; AUDIO_TARGETS.len()],
    /// Tells if the next control block is the first one of the note: the ramps jump.
    pub(super) fresh: bool,
    /// The mono signal of each oscillator in the last frame, a source of the warps.
    pub(super) last_mono: [f32; OSCILLATORS],
    /// The noise source of the warps.
    pub(super) warp_noise: Noise,
    /// The read place in the noise loop, in samples.
    pub(super) noise_place: f32,
    /// Tells if the next frame clears the comb lines and the route state: a new note.
    pub(super) fresh_route: bool,
    /// Tells if the note runs its oscillators through [`warp_over`](super::warp_over). It is
    /// here and not in [`VoiceMore`]: the voice loop reads it for each frame.
    pub(super) over: bool,
    /// The value of `over` for the note that starts.
    pub(super) over_next: bool,
}

impl SynthVoice {
    /// Make the voice `index` for a sample rate in Hz with the envelopes of
    /// the parameter values `base`.
    fn new(index: usize, rate: f32, base: &[f32; PARAM_COUNT]) -> Self {
        let env = |first: usize| {
            Adsr::new(
                rate,
                base[first + ATTACK],
                base[first + DECAY],
                base[first + SUSTAIN],
                base[first + RELEASE],
            )
        };
        let seed = 0x9e37_79b9_u32.wrapping_mul(index as u32 + 1);
        Self {
            state: NoteState::new(env(AMP_ENV)),
            filter_env: env(FILTER_ENV),
            mod_env: env(MOD_ENV),
            phases: [[0.0; MAX_UNISON]; OSCILLATORS],
            sub_phase: 0.0,
            noise: Noise::new(seed),
            filters: [[FilterChannel::default(); 2]; 2],
            lfos: [Lfo::new(0.0, seed ^ 0x55), Lfo::new(0.0, seed ^ 0xaa)],
            age: 0,
            glide: Glide::new(60.0),
            note_bend: SmoothedValue::new(0.0, SmoothedValue::ramp_samples_for(0.005, rate)),
            random: 0.0,
            lfo_values: [0.0; 2],
            countdown: 0,
            block: VoiceControl::default(),
            pitch_cache: (f32::NAN, 0.0),
            increments: [[0.0; MAX_UNISON]; OSCILLATORS],
            increments_key: [(f32::NAN, 0); OSCILLATORS],
            filter_cache: [(f32::NAN, 0.0, 0.0); 2],
            cutoff_cache: [((f32::NAN, 0.0), 0.0); 2],
            index: index as u8,
            kit: VoiceMods::default(),
            ramps: [Ramp::default(); AUDIO_TARGETS.len()],
            fresh: true,
            last_mono: [0.0; OSCILLATORS],
            warp_noise: Noise::new(seed.rotate_left(16) ^ 0x5bd1_e995),
            noise_place: 0.0,
            fresh_route: false,
            over: false,
            over_next: false,
        }
    }

    /// Make all voices of a synth, each with its own noise.
    pub(super) fn all(rate: f32, base: &[f32; PARAM_COUNT]) -> [Self; VOICES] {
        std::array::from_fn(|index| Self::new(index, rate, base))
    }

    /// End the note for the filter, mod and kit envelopes and the kit LFOs.
    pub(super) fn release_mods(&mut self) {
        self.filter_env.gate_off();
        self.mod_env.gate_off();
        self.kit.release();
    }
}

impl Voice for SynthVoice {
    fn state(&self) -> &NoteState {
        &self.state
    }

    fn state_mut(&mut self) -> &mut NoteState {
        &mut self.state
    }

    fn reset(&mut self) {
        for (osc, phases) in self.phases.iter_mut().enumerate() {
            for (copy, phase) in phases.iter_mut().enumerate() {
                // Different start phases avoid a loud first cycle.
                *phase = (0.25 * osc as f32 + 0.37 * copy as f32).fract();
            }
        }
        self.sub_phase = 0.0;
        for filter in self.filters.iter_mut().flatten() {
            filter.reset();
        }
        self.filter_cache = [(f32::NAN, 0.0, 0.0); 2];
        self.fresh_route = true;
        self.filter_env.gate_on();
        self.mod_env.gate_on();
    }

    const RETRIGGER_IN_PLACE: bool = true;
}

/// The work arrays that the voices share, one voice after the other.
pub(super) struct Scratch {
    /// The modulation of the current voice, for each parameter.
    pub(super) mods: [f32; PARAM_COUNT],
    /// The modulation of the audio-rate targets of the current voice.
    pub(super) audio: [f32; PARAM_COUNT],
    /// The source values of the current voice.
    pub(super) sources: SourceValues,
    /// The places of the phase wraps of oscillator 1 in the current frame,
    /// for the hard sync. Only a frame with the sync on clears and reads them.
    pub(super) wrapped: [Option<f32>; MAX_UNISON],
}

impl Scratch {
    pub(super) fn new() -> Self {
        Self {
            mods: [0.0; PARAM_COUNT],
            audio: [0.0; PARAM_COUNT],
            sources: [0.0; SOURCE_COUNT],
            wrapped: [None; MAX_UNISON],
        }
    }
}

/// The settings of a voice for one control block of [`CONTROL_FRAMES`](super::CONTROL_FRAMES)
/// frames:
/// the matrix, the LFOs, the filter envelope and the pitch run once for each block.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct VoiceControl {
    pub(super) oscs: [OscControl; OSCILLATORS],
    /// The filter settings, `None` for a filter that is off.
    pub(super) filters: [Option<FilterFrame>; 2],
    pub(super) fm: f32,
    pub(super) ring: f32,
    pub(super) sync: bool,
    pub(super) sub: f32,
    pub(super) noise: f32,
    pub(super) balance: f32,
    /// The phase increment of oscillator 1, for the sub oscillator.
    pub(super) osc1_increment: f32,
    /// The gain of the velocity and the amp level.
    pub(super) amp_scale: f32,
    /// The gain of the velocity, for the audio-rate amp level.
    pub(super) amp_velocity: f32,
    /// The amp level with the control-rate modulation.
    pub(super) amp_level: f32,
    /// Tells if the [`SynthVoice::ramps`] move the audio-rate targets in this block.
    pub(super) audio_rate: bool,
    /// The change of the phase increments for each frame: a glide or a bend
    /// moves the pitch smoothly inside the block. 1 for a pitch that stays.
    pub(super) pitch_ramp: f32,
    /// The spread of the warp amounts over the unison copies.
    pub(super) warp_spread: f32,
    /// The frequency of the sub oscillator against oscillator 1.
    pub(super) sub_ratio: f32,
    /// The step of the read place of a noise loop for each frame, in samples.
    pub(super) noise_step: f32,
}
