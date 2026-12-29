//! A polyphonic subtractive synthesizer.
//!
//! Each voice: two oscillators (the second one detuned) → low-pass filter with
//! its own envelope → amplitude envelope. The voices are mono. The synth adds
//! them and gives the same signal on both sides.

use crate::device::Device;
use crate::envelope::Adsr;
use crate::filter::Svf;
use crate::instrument::{self, Expression, Instrument, NoteState, Voice};
use crate::oscillator::{WaveOscillator, Waveform};
use crate::param::{ParamInfo, Unit, note_frequency};
use crate::smoothed::SmoothedValue;
use sounder_core::level::db_to_gain;
use sounder_core::midi::ControlKind;

/// The number of voices.
pub const VOICES: usize = 16;

/// The gain of one voice before the volume. It leaves headroom for chords.
const VOICE_GAIN: f32 = 0.25;

/// The length of the parameter ramps in seconds.
const PARAM_RAMP_SECONDS: f32 = 0.02;

/// Parameter index: the wave shape of both oscillators.
pub const WAVEFORM: usize = 0;
/// Parameter index: the detune of the second oscillator in cents.
pub const DETUNE: usize = 1;
/// Parameter index: the level of the second oscillator, from 0 to 1.
pub const OSC2_MIX: usize = 2;
/// Parameter index: the filter cutoff in Hz.
pub const CUTOFF: usize = 3;
/// Parameter index: the filter resonance, from 0 to 1.
pub const RESONANCE: usize = 4;
/// Parameter index: how far the filter envelope opens the filter, in octaves.
pub const FILTER_ENV: usize = 5;
/// Parameter index: the decay time of the filter envelope in seconds.
pub const FILTER_DECAY: usize = 6;
/// Parameter index: the sustain level of the filter envelope, from 0 to 1.
pub const FILTER_SUSTAIN: usize = 7;
/// Parameter index: the attack time of both envelopes in seconds.
pub const ATTACK: usize = 8;
/// Parameter index: the decay time of the amplitude envelope in seconds.
pub const DECAY: usize = 9;
/// Parameter index: the sustain level of the amplitude envelope, from 0 to 1.
pub const SUSTAIN: usize = 10;
/// Parameter index: the release time of both envelopes in seconds.
pub const RELEASE: usize = 11;
/// Parameter index: the output volume in dB.
pub const VOLUME: usize = 12;

/// The parameters of the synth, in index order.
pub const PARAMS: [ParamInfo; 13] = [
    ParamInfo::stepped("Wave", &["Saw", "Square", "Triangle", "Sine"], 0),
    ParamInfo::linear("Detune", 0.0, 50.0, 8.0, Unit::Cents).kept(),
    ParamInfo::linear("Osc 2", 0.0, 1.0, 0.5, Unit::Percent).gentle(),
    ParamInfo::log("Cutoff", 40.0, 18_000.0, 1_200.0, Unit::Hertz).gentle(),
    ParamInfo::linear("Resonance", 0.0, 1.0, 0.25, Unit::Percent).gentle(),
    ParamInfo::linear("Filter env", 0.0, 6.0, 2.5, Unit::Octaves).gentle(),
    ParamInfo::log("Filter decay", 0.005, 5.0, 0.3, Unit::Seconds).gentle(),
    ParamInfo::linear("Filter sustain", 0.0, 1.0, 0.2, Unit::Percent).gentle(),
    ParamInfo::log("Attack", 0.001, 5.0, 0.005, Unit::Seconds).gentle(),
    ParamInfo::log("Decay", 0.005, 5.0, 0.4, Unit::Seconds).gentle(),
    ParamInfo::linear("Sustain", 0.0, 1.0, 0.6, Unit::Percent).gentle(),
    ParamInfo::log("Release", 0.005, 5.0, 0.25, Unit::Seconds).gentle(),
    ParamInfo::linear("Volume", -48.0, 6.0, -6.0, Unit::Decibels).kept(),
];

/// One synth voice.
#[derive(Debug, Clone, Copy)]
struct SynthVoice {
    state: NoteState,
    filter_env: Adsr,
    osc1: WaveOscillator,
    osc2: WaveOscillator,
    filter: Svf,
}

impl Voice for SynthVoice {
    fn state(&self) -> &NoteState {
        &self.state
    }

    fn state_mut(&mut self) -> &mut NoteState {
        &mut self.state
    }

    fn reset(&mut self) {
        // A phase offset between the oscillators avoids a loud first cycle.
        self.osc1 = WaveOscillator::new(0.0);
        self.osc2 = WaveOscillator::new(0.25);
        self.filter.reset();
        self.filter_env.gate_on();
    }

    const RETRIGGER_IN_PLACE: bool = true;
}

/// The synth. See the module documentation.
pub struct Synth {
    sample_rate: f32,
    params: [f32; PARAMS.len()],
    voices: [SynthVoice; VOICES],
    clock: u64,
    cutoff: SmoothedValue,
    resonance: SmoothedValue,
    osc2_mix: SmoothedValue,
    volume: SmoothedValue,
    expression: Expression,
}

impl Synth {
    /// Make a synth for a sample rate in Hz with parameter values in index order.
    ///
    /// Missing values get the default value.
    pub fn new(sample_rate: f32, values: &[f32]) -> Self {
        let params: [f32; PARAMS.len()] = std::array::from_fn(|i| {
            PARAMS[i].clamp(values.get(i).copied().unwrap_or(PARAMS[i].default))
        });
        let ramp = SmoothedValue::ramp_samples_for(PARAM_RAMP_SECONDS, sample_rate);
        let amp = Adsr::new(
            sample_rate,
            params[ATTACK],
            params[DECAY],
            params[SUSTAIN],
            params[RELEASE],
        );
        let filter_env = Adsr::new(
            sample_rate,
            params[ATTACK],
            params[FILTER_DECAY],
            params[FILTER_SUSTAIN],
            params[RELEASE],
        );
        let voice = SynthVoice {
            state: NoteState::new(amp),
            filter_env,
            osc1: WaveOscillator::default(),
            osc2: WaveOscillator::default(),
            filter: Svf::new(),
        };
        Self {
            sample_rate,
            voices: [voice; VOICES],
            clock: 0,
            cutoff: SmoothedValue::new(params[CUTOFF], ramp),
            resonance: SmoothedValue::new(params[RESONANCE], ramp),
            osc2_mix: SmoothedValue::new(params[OSC2_MIX], ramp),
            volume: SmoothedValue::new(db_to_gain(params[VOLUME]), ramp),
            expression: Expression::new(sample_rate),
            params,
        }
    }

    /// The current parameter values in index order.
    pub fn params(&self) -> &[f32] {
        &self.params
    }

    fn update_envelopes(&mut self) {
        let p = self.params;
        for voice in &mut self.voices {
            voice
                .state
                .amp
                .set(p[ATTACK], p[DECAY], p[SUSTAIN], p[RELEASE]);
            voice
                .filter_env
                .set(p[ATTACK], p[FILTER_DECAY], p[FILTER_SUSTAIN], p[RELEASE]);
        }
    }
}

impl Instrument for Synth {
    fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| !v.state.is_free()).count()
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        instrument::note_on(&mut self.voices, &mut self.clock, pitch, velocity);
        // The filter envelope follows the note start of a voice that continues the same note.
        for voice in &mut self.voices {
            if voice.state.held && voice.state.note == pitch && voice.state.age == self.clock {
                voice.filter_env.gate_on();
            }
        }
    }

    fn note_off(&mut self, pitch: u8) {
        instrument::note_off(&mut self.voices, pitch, self.expression.sustain);
        for voice in &mut self.voices {
            if !voice.state.held && !voice.state.sustained && voice.state.note == pitch {
                voice.filter_env.gate_off();
            }
        }
    }

    fn control(&mut self, kind: ControlKind, value: u16) {
        if self.expression.control(kind, value) {
            let ended = instrument::release_sustained(&mut self.voices);
            for (index, voice) in self.voices.iter_mut().enumerate() {
                if ended & (1 << index) != 0 {
                    voice.filter_env.gate_off();
                }
            }
        }
    }

    fn release_all(&mut self) {
        self.expression.sustain = false;
        instrument::release_all(&mut self.voices);
        for voice in &mut self.voices {
            voice.filter_env.gate_off();
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        let cutoff = self.cutoff.next_value();
        let resonance = self.resonance.next_value();
        let mix = self.osc2_mix.next_value();
        let volume = self.volume.next_value();
        let waveform = Waveform::from_step(self.params[WAVEFORM]);
        let detune = 2.0_f32.powf(self.params[DETUNE] / 1200.0);
        let env_octaves = self.params[FILTER_ENV];
        let rate = self.sample_rate;
        let bend = self.expression.next_semitones();

        let mut sum = 0.0;
        for voice in &mut self.voices {
            instrument::start_pending(voice);
            if voice.state.amp.is_idle() {
                continue;
            }
            let pitch =
                f32::from(voice.state.note) + bend + self.expression.note_bend(voice.state.note);
            let increment = (note_frequency(pitch) / rate).min(0.45);
            let osc = voice.osc1.next_sample(waveform, increment) * (1.0 - mix)
                + voice
                    .osc2
                    .next_sample(waveform, (increment * detune).min(0.45))
                    * mix;
            let filter_level = voice.filter_env.next_level();
            let voice_cutoff = cutoff * 2.0_f32.powf(env_octaves * filter_level);
            let filtered = voice.filter.process(osc, voice_cutoff, resonance, rate);
            let level = voice.state.amp.next_level();
            sum += filtered * level * voice.state.velocity;
        }
        let out = sum * VOICE_GAIN * volume;
        (out, out)
    }
}

impl Device for Synth {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(info) = PARAMS.get(index) else {
            return;
        };
        let value = info.clamp(value);
        self.params[index] = value;
        match index {
            CUTOFF => self.cutoff.set_target(value),
            RESONANCE => self.resonance.set_target(value),
            OSC2_MIX => self.osc2_mix.set_target(value),
            VOLUME => self.volume.set_target(db_to_gain(value)),
            ATTACK | DECAY | SUSTAIN | RELEASE | FILTER_DECAY | FILTER_SUSTAIN => {
                self.update_envelopes();
            }
            _ => {}
        }
    }

    /// Set all parameters. The same values change nothing after a graph swap: a stolen voice keeps
    /// its fast release, and a ramp goes on.
    fn set_params(&mut self, params: &[f32]) {
        for (index, (info, value)) in PARAMS.iter().zip(params).enumerate() {
            if self.params[index] != info.clamp(*value) {
                self.set_param(index, *value);
            }
        }
    }

    /// Add the instrument signal to the input.
    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (l, r) = self.next_frame();
        (left + l, right + r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn synth() -> Synth {
        Synth::new(RATE, &defaults(&PARAMS))
    }

    fn render(synth: &mut Synth, samples: usize) -> Vec<f32> {
        (0..samples).map(|_| synth.next_frame().0).collect()
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()))
    }

    /// Count the rising zero crossings: the frequency for one second of samples.
    fn crossings(samples: &[f32]) -> usize {
        samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count()
    }

    #[test]
    fn pitch_bend_raises_two_semitones() {
        let mut values = defaults(&PARAMS);
        values[WAVEFORM] = 3.0;
        values[CUTOFF] = 18_000.0;
        values[FILTER_ENV] = 0.0;
        values[DETUNE] = 0.0;
        let mut synth = Synth::new(RATE, &values);
        synth.note_on(69, 100);
        render(&mut synth, 4_800);
        let plain = crossings(&render(&mut synth, RATE as usize));
        synth.control(ControlKind::PitchBend, sounder_core::midi::BEND_MAX);
        render(&mut synth, 4_800);
        let bent = crossings(&render(&mut synth, RATE as usize));
        assert!((439..=441).contains(&plain), "{plain}");
        assert!((492..=495).contains(&bent), "{bent}");
    }

    #[test]
    fn mpe_note_bend_moves_only_its_note() {
        let mut values = defaults(&PARAMS);
        values[WAVEFORM] = 3.0;
        values[CUTOFF] = 18_000.0;
        values[FILTER_ENV] = 0.0;
        values[DETUNE] = 0.0;
        let mut synth = Synth::new(RATE, &values);
        synth.note_on(69, 100);
        // +12 semitones of the 48-semitone MPE range on another note: no change.
        let octave = sounder_core::midi::BEND_CENTER + 2_048;
        synth.control(ControlKind::NoteBend(60), octave);
        render(&mut synth, 4_800);
        let plain = crossings(&render(&mut synth, RATE as usize));
        synth.control(ControlKind::NoteBend(69), octave);
        let bent = crossings(&render(&mut synth, RATE as usize));
        assert!((439..=441).contains(&plain), "{plain}");
        assert!((878..=882).contains(&bent), "{bent}");
    }

    #[test]
    fn sustain_pedal_keeps_note_after_key_release() {
        let mut synth = synth();
        synth.control(ControlKind::Cc(64), 127);
        synth.note_on(60, 100);
        render(&mut synth, 4_800);
        synth.note_off(60);
        render(&mut synth, 48_000);
        assert_eq!(synth.active_voices(), 1, "the pedal holds the note");
        synth.control(ControlKind::Cc(64), 0);
        render(&mut synth, 96_000);
        assert_eq!(synth.active_voices(), 0);
    }

    #[test]
    fn silent_without_notes() {
        let mut synth = synth();
        assert!(render(&mut synth, 1_000).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn note_makes_sound_and_release_ends_it() {
        let mut synth = synth();
        synth.note_on(57, 100);
        let held = render(&mut synth, 4_800);
        assert!(peak(&held) > 0.05);
        synth.note_off(57);
        render(&mut synth, 48_000);
        assert_eq!(synth.active_voices(), 0);
        assert!(peak(&render(&mut synth, 100)) < 1e-6);
    }

    #[test]
    fn note_start_and_end_have_no_click() {
        let mut synth = synth();
        synth.note_on(45, 127);
        let mut samples = render(&mut synth, 9_600);
        synth.note_off(45);
        samples.extend(render(&mut synth, 24_000));
        let max_step = samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        // A 110 Hz wave at this level moves less than 0.1 for each sample.
        assert!(max_step < 0.1, "max step {max_step}");
        assert!(samples[0].abs() < 1e-3);
    }

    #[test]
    fn plays_chords_up_to_voice_count() {
        let mut synth = synth();
        for pitch in 40..40 + VOICES as u8 {
            synth.note_on(pitch, 90);
        }
        render(&mut synth, 100);
        assert_eq!(synth.active_voices(), VOICES);
        synth.note_on(80, 90);
        render(&mut synth, 480);
        assert_eq!(synth.active_voices(), VOICES);
    }

    #[test]
    fn volume_parameter_changes_level() {
        let mut loud = synth();
        let mut quiet = synth();
        quiet.set_param(VOLUME, -26.0);
        for synth in [&mut loud, &mut quiet] {
            synth.note_on(60, 100);
        }
        let loud_peak = peak(&render(&mut loud, 9_600)[4_800..]);
        let quiet_peak = peak(&render(&mut quiet, 9_600)[4_800..]);
        let ratio = quiet_peak / loud_peak;
        assert!((ratio - 0.1).abs() < 0.02, "ratio {ratio}");
    }

    #[test]
    fn parameters_are_clamped() {
        let mut synth = synth();
        synth.set_param(CUTOFF, 1.0e9);
        synth.set_param(WAVEFORM, 7.6);
        synth.set_param(99, 1.0);
        assert_eq!(synth.params()[CUTOFF], 18_000.0);
        assert_eq!(synth.params()[WAVEFORM], 3.0);
    }

    #[test]
    fn output_stays_finite_with_extreme_settings() {
        let mut synth = synth();
        synth.set_param(RESONANCE, 1.0);
        synth.set_param(CUTOFF, 18_000.0);
        synth.set_param(FILTER_ENV, 6.0);
        synth.set_param(VOLUME, 6.0);
        for pitch in [0, 64, 127] {
            synth.note_on(pitch, 127);
        }
        assert!(render(&mut synth, 48_000).iter().all(|s| s.is_finite()));
    }

    #[test]
    fn the_same_values_again_change_no_stolen_voice_and_no_ramp() {
        let sound = |again: bool| {
            let mut synth = synth();
            let mut values = defaults(&PARAMS);
            for pitch in 40..70 {
                synth.note_on(pitch, 100);
            }
            values[CUTOFF] = 4_000.0;
            synth.set_params(&values);
            let mut sound = render(&mut synth, 60);
            if again {
                synth.set_params(&values);
            }
            sound.extend(render(&mut synth, 9_600));
            sound
        };
        let steady = sound(false);
        assert!(peak(&steady) > 0.1);
        assert!(steady == sound(true));
    }
}
