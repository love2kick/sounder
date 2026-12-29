//! A polyphonic sampler: samples in zones, the pitch from the note, an ADSR envelope.
//!
//! The root note plays the sample at its original speed. Each semitone above
//! or below changes the speed by a factor of 2^(1/12). The sample plays one
//! time: a voice stops at the sample end.
//!
//! Without zones the sampler plays one sample on all keys with the root of
//! the [`ROOT`] parameter. With zones (see [`Zone`]) a note plays the first
//! zone that has its key and its velocity. Zones with the same keys, the same
//! velocities and the same group above 0 take turns (round robin).

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::level::db_to_gain;
use sounder_core::midi::ControlKind;

use crate::device::Device;
use crate::envelope::Adsr;
use crate::instrument::{self, Expression, Instrument, NoteState, Voice};
use crate::param::{ParamInfo, Unit};
use crate::smoothed::SmoothedValue;

/// The number of voices.
pub const VOICES: usize = 16;

/// The fade before the sample end, in seconds. Thus a sample that does not end in silence has no click.
const END_FADE_SECONDS: f32 = 0.002;

/// The length of the volume ramp in seconds.
const VOLUME_RAMP_SECONDS: f32 = 0.02;

/// Parameter index: the note that plays the sample at its original speed.
pub const ROOT: usize = 0;
/// Parameter index: the fine tune in cents.
pub const TUNE: usize = 1;
/// Parameter index: the attack time in seconds.
pub const ATTACK: usize = 2;
/// Parameter index: the decay time in seconds.
pub const DECAY: usize = 3;
/// Parameter index: the sustain level, from 0 to 1.
pub const SUSTAIN: usize = 4;
/// Parameter index: the release time in seconds.
pub const RELEASE: usize = 5;
/// Parameter index: the output volume in dB.
pub const VOLUME: usize = 6;

/// The parameters of the sampler, in index order.
pub const PARAMS: [ParamInfo; 7] = [
    ParamInfo::linear("Root", 0.0, 127.0, 60.0, Unit::Note).kept(),
    ParamInfo::linear("Tune", -100.0, 100.0, 0.0, Unit::Cents).kept(),
    ParamInfo::log("Attack", 0.001, 5.0, 0.002, Unit::Seconds).gentle(),
    ParamInfo::log("Decay", 0.005, 5.0, 1.0, Unit::Seconds).gentle(),
    ParamInfo::linear("Sustain", 0.0, 1.0, 1.0, Unit::Percent).gentle(),
    ParamInfo::log("Release", 0.005, 5.0, 0.2, Unit::Seconds).gentle(),
    ParamInfo::linear("Volume", -48.0, 6.0, 0.0, Unit::Decibels).kept(),
];

/// One zone of the sampler: a sample, the keys and the velocities that play it.
#[derive(Debug, Clone)]
pub struct Zone {
    /// The sample.
    pub sample: Arc<AudioBuffer>,
    /// The lowest and the highest key.
    pub keys: (u8, u8),
    /// The key that plays the sample at its original speed.
    pub root: u8,
    /// The lowest and the highest velocity.
    pub velocities: (u8, u8),
    /// The round-robin group: 0 for none.
    pub group: u8,
}

impl Zone {
    fn plays(&self, key: u8, velocity: u8) -> bool {
        (self.keys.0..=self.keys.1).contains(&key)
            && (self.velocities.0..=self.velocities.1).contains(&velocity)
    }

    /// Tell if two zones take turns: the same keys, velocities and group.
    fn turns_with(&self, other: &Self) -> bool {
        self.group > 0
            && self.group == other.group
            && self.keys == other.keys
            && self.velocities == other.velocities
    }
}

/// Give the zone that a note plays: the first zone with the key and the
/// velocity, or the next zone of its round-robin set. `turns` has one
/// counter for each zone: a set counts at the index of its first zone, so
/// two sets of the same group take turns on their own.
fn pick_zone(zones: &[Zone], turns: &mut [u32], key: u8, velocity: u8) -> Option<usize> {
    let first = zones.iter().position(|z| z.plays(key, velocity))?;
    let zone = &zones[first];
    if zone.group == 0 {
        return Some(first);
    }
    let count = zones.iter().filter(|z| z.turns_with(zone)).count();
    let set = zones
        .iter()
        .position(|z| z.turns_with(zone))
        .unwrap_or(first);
    let Some(turn) = turns.get_mut(set) else {
        return Some(first);
    };
    let n = *turn as usize % count;
    *turn = turn.wrapping_add(1);
    zones
        .iter()
        .enumerate()
        .filter(|(_, z)| z.turns_with(zone))
        .nth(n)
        .map(|(index, _)| index)
}

/// One sampler voice.
#[derive(Debug, Clone, Copy)]
struct SamplerVoice {
    state: NoteState,
    /// The read position in the sample, in frames.
    position: f64,
    /// The zone that the voice plays.
    zone: usize,
    /// The zone of a note that waits for the fast release of this stolen voice.
    next_zone: usize,
    /// The last pitch offset in semitones and its read step: the power
    /// function runs only when the pitch moves.
    step: (f64, f64),
    /// Tells if the voice fades out after a sample change: it plays a zone of
    /// [`Sampler::leaving`].
    leaving: bool,
}

impl Voice for SamplerVoice {
    fn state(&self) -> &NoteState {
        &self.state
    }

    fn state_mut(&mut self) -> &mut NoteState {
        &mut self.state
    }

    fn reset(&mut self) {
        self.position = 0.0;
        self.zone = self.next_zone;
        self.leaving = false;
    }

    const RETRIGGER_IN_PLACE: bool = false;
}

/// The sampler. See the module documentation.
pub struct Sampler {
    zones: Vec<Zone>,
    /// The last zones, for the voices that fade out after a change.
    leaving: Vec<Zone>,
    /// Tells if the zones come from the zone list. Else zone 0 is the one sample
    /// on all keys with the root of the parameter.
    zoned: bool,
    /// One round-robin counter for each zone (see [`pick_zone`]).
    turns: Box<[u32]>,
    params: [f32; PARAMS.len()],
    voices: [SamplerVoice; VOICES],
    clock: u64,
    volume: SmoothedValue,
    end_fade: f64,
    expression: Expression,
}

impl Sampler {
    /// Make a sampler for a sample rate in Hz with parameter values in index order.
    ///
    /// The sample must have the same sample rate. Without a sample, the sampler is silent.
    pub fn new(sample_rate: f32, values: &[f32], sample: Option<Arc<AudioBuffer>>) -> Self {
        let zones = sample
            .map(|sample| Zone {
                sample,
                keys: (0, 127),
                root: 60,
                velocities: (0, 127),
                group: 0,
            })
            .into_iter()
            .collect();
        Self::make(sample_rate, values, zones, false)
    }

    /// Make a sampler with zones. The samples must have the sample rate of the
    /// sampler. Without zones, the sampler is silent.
    pub fn with_zones(sample_rate: f32, values: &[f32], zones: Vec<Zone>) -> Self {
        Self::make(sample_rate, values, zones, true)
    }

    fn make(sample_rate: f32, values: &[f32], zones: Vec<Zone>, zoned: bool) -> Self {
        let params: [f32; PARAMS.len()] = std::array::from_fn(|i| {
            PARAMS[i].clamp(values.get(i).copied().unwrap_or(PARAMS[i].default))
        });
        let amp = Adsr::new(
            sample_rate,
            params[ATTACK],
            params[DECAY],
            params[SUSTAIN],
            params[RELEASE],
        );
        let voice = SamplerVoice {
            state: NoteState::new(amp),
            position: 0.0,
            zone: 0,
            next_zone: 0,
            step: (f64::NAN, 0.0),
            leaving: false,
        };
        let ramp = SmoothedValue::ramp_samples_for(VOLUME_RAMP_SECONDS, sample_rate);
        let turns = vec![0; zones.len()].into_boxed_slice();
        Self {
            zones,
            leaving: Vec::new(),
            zoned,
            turns,
            voices: [voice; VOICES],
            clock: 0,
            volume: SmoothedValue::new(db_to_gain(params[VOLUME]), ramp),
            end_fade: f64::from(END_FADE_SECONDS * sample_rate).max(1.0),
            expression: Expression::new(sample_rate),
            params,
        }
    }

    /// Continue the state of `old` with the samples and the values of this sampler. The
    /// voices fade out in a few milliseconds with the old samples. Gives `false` if only
    /// one of the two has a zone list: then nothing changes.
    ///
    /// The contents only change places: this neither allocates nor frees memory. The old
    /// samples stay here until the next call.
    pub fn take_state_from(&mut self, old: &mut Self) -> bool {
        if self.zoned != old.zoned {
            return false;
        }
        std::mem::swap(self, old);
        let fresh = old;
        // The values first: a new release time must not make the fade longer.
        crate::device::load_params(self, &fresh.params);
        std::mem::swap(&mut self.zones, &mut fresh.zones);
        std::mem::swap(&mut self.turns, &mut fresh.turns);
        let mut playing = self.voices.iter().filter(|v| !v.state.amp.is_idle());
        if playing.clone().any(|v| v.leaving) && playing.all(|v| v.leaving) {
            // Two changes at once: no voice plays the samples between them.
            return true;
        }
        std::mem::swap(&mut self.leaving, &mut fresh.zones);
        for voice in &mut self.voices {
            if voice.state.amp.is_idle() {
                continue;
            }
            if voice.leaving {
                // The sample of this voice goes away. It is almost silent.
                voice.state.amp.reset();
            } else {
                voice.leaving = true;
                voice.state.amp.kill();
            }
            voice.state.held = false;
            voice.state.sustained = false;
        }
        true
    }

    /// The current parameter values in index order.
    pub fn params(&self) -> &[f32] {
        &self.params
    }
}

impl Instrument for Sampler {
    fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| !v.state.is_free()).count()
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        let Some(zone) = pick_zone(&self.zones, &mut self.turns, pitch, velocity) else {
            return;
        };
        instrument::note_on(&mut self.voices, &mut self.clock, pitch, velocity);
        let clock = self.clock;
        if let Some(voice) = self.voices.iter_mut().find(|v| v.state.age == clock) {
            // A stolen voice plays its old zone until the fast release ends.
            voice.next_zone = zone;
            if voice.state.pending.is_none() {
                voice.zone = zone;
            }
        }
    }

    fn note_off(&mut self, pitch: u8) {
        instrument::note_off(&mut self.voices, pitch, self.expression.sustain);
    }

    fn release_all(&mut self) {
        self.expression.sustain = false;
        instrument::release_all(&mut self.voices);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn control(&mut self, kind: ControlKind, value: u16) {
        if self.expression.control(kind, value) {
            instrument::release_sustained(&mut self.voices);
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        let volume = self.volume.next_value();
        if self.zones.is_empty() && self.leaving.is_empty() {
            return (0.0, 0.0);
        }
        let tune = f64::from(self.params[TUNE]) / 100.0;
        let bend = f64::from(self.expression.next_semitones());

        let mut out = (0.0, 0.0);
        for voice in &mut self.voices {
            instrument::start_pending(voice);
            if voice.state.amp.is_idle() {
                continue;
            }
            let zones = if voice.leaving {
                &self.leaving
            } else {
                &self.zones
            };
            let Some(zone) = zones.get(voice.zone).or(zones.last()) else {
                // The note waited for a voice, and its sample is gone.
                voice.state.amp.reset();
                voice.state.held = false;
                continue;
            };
            let sample = &zone.sample;
            let frames = sample.frames() as f64;
            let root = if self.zoned {
                f64::from(zone.root)
            } else {
                f64::from(self.params[ROOT])
            } - tune;
            if voice.position >= frames - 1.0 {
                // The sample ended. The end fade already brought the level to 0.
                voice.state.amp.reset();
                voice.state.held = false;
                continue;
            }
            let index = voice.position.floor();
            let fraction = (voice.position - index) as f32;
            let (l0, r0) = sample.stereo_frame(index as usize);
            let (l1, r1) = sample.stereo_frame(index as usize + 1);
            let remaining = frames - 1.0 - voice.position;
            let end_gain = (remaining / self.end_fade).min(1.0) as f32;
            let gain = voice.state.amp.next_level() * voice.state.velocity * end_gain;
            out.0 += (l0 + (l1 - l0) * fraction) * gain;
            out.1 += (r0 + (r1 - r0) * fraction) * gain;
            let note_bend = f64::from(self.expression.note_bend(voice.state.note));
            let semitones = f64::from(voice.state.note) - root + bend + note_bend;
            if semitones != voice.step.0 {
                voice.step = (semitones, 2.0_f64.powf(semitones / 12.0));
            }
            voice.position += voice.step.1;
        }
        (out.0 * volume, out.1 * volume)
    }
}

impl Device for Sampler {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(info) = PARAMS.get(index) else {
            return;
        };
        self.params[index] = info.clamp(value);
        let p = self.params;
        match index {
            VOLUME => self.volume.set_target(db_to_gain(p[VOLUME])),
            ATTACK | DECAY | SUSTAIN | RELEASE => {
                for voice in &mut self.voices {
                    voice
                        .state
                        .amp
                        .set(p[ATTACK], p[DECAY], p[SUSTAIN], p[RELEASE]);
                }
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
mod tests;
