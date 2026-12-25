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
    ParamInfo::linear("Root", 0.0, 127.0, 60.0, Unit::Note),
    ParamInfo::linear("Tune", -100.0, 100.0, 0.0, Unit::Cents),
    ParamInfo::log("Attack", 0.001, 5.0, 0.002, Unit::Seconds),
    ParamInfo::log("Decay", 0.005, 5.0, 1.0, Unit::Seconds),
    ParamInfo::linear("Sustain", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::log("Release", 0.005, 5.0, 0.2, Unit::Seconds),
    ParamInfo::linear("Volume", -48.0, 6.0, 0.0, Unit::Decibels),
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

    /// A sample with a 480 Hz sine (100 samples for each cycle at 48 kHz), one second long.
    fn sine_sample() -> Arc<AudioBuffer> {
        let samples = (0..48_000)
            .map(|n| (std::f32::consts::TAU * n as f32 / 100.0).sin() * 0.5)
            .collect();
        Arc::new(AudioBuffer::new(48_000, vec![samples]))
    }

    fn sampler() -> Sampler {
        Sampler::new(RATE, &defaults(&PARAMS), Some(sine_sample()))
    }

    fn render(sampler: &mut Sampler, samples: usize) -> Vec<f32> {
        (0..samples).map(|_| sampler.next_frame().0).collect()
    }

    fn rising_zero_crossings(samples: &[f32]) -> usize {
        samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count()
    }

    #[test]
    fn root_note_plays_original_pitch() {
        let mut sampler = sampler();
        sampler.note_on(60, 127);
        let samples = render(&mut sampler, 24_000);
        let cycles = rising_zero_crossings(&samples);
        assert!((238..=241).contains(&cycles), "cycles {cycles}");
    }

    #[test]
    fn octave_up_doubles_pitch_and_halves_length() {
        let mut sampler = sampler();
        sampler.note_on(72, 127);
        let samples = render(&mut sampler, 24_000);
        let cycles = rising_zero_crossings(&samples);
        assert!((476..=481).contains(&cycles), "cycles {cycles}");
        render(&mut sampler, 1_000);
        assert_eq!(sampler.active_voices(), 0, "the sample ended after 0.5 s");
    }

    #[test]
    fn sample_end_has_no_click() {
        let mut sampler = sampler();
        sampler.note_on(60, 127);
        let samples = render(&mut sampler, 49_000);
        let max_step = samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        // The sine moves at most 0.5 * 2 * pi / 100 = 0.032 for each sample.
        assert!(max_step < 0.035, "max step {max_step}");
    }

    /// A sine sample with `period` samples for each cycle, one second long.
    fn sine(period: f32) -> Arc<AudioBuffer> {
        let samples = (0..48_000)
            .map(|n| (std::f32::consts::TAU * n as f32 / period).sin() * 0.5)
            .collect();
        Arc::new(AudioBuffer::new(48_000, vec![samples]))
    }

    fn zone(
        sample: Arc<AudioBuffer>,
        keys: (u8, u8),
        root: u8,
        velocities: (u8, u8),
        group: u8,
    ) -> Zone {
        Zone {
            sample,
            keys,
            root,
            velocities,
            group,
        }
    }

    /// Give the cycles of the first 0.25 s after a note.
    fn cycles_of_note(sampler: &mut Sampler, pitch: u8, velocity: u8) -> usize {
        sampler.release_all();
        render(sampler, 24_000);
        sampler.note_on(pitch, velocity);
        let cycles = rising_zero_crossings(&render(sampler, 12_000));
        sampler.note_off(pitch);
        cycles
    }

    #[test]
    fn a_note_plays_the_zone_of_its_key_and_velocity() {
        // Low keys: 480 Hz at the root. High keys, soft: 240 Hz. High keys, hard: 960 Hz.
        let zones = vec![
            zone(sine(100.0), (0, 59), 48, (1, 127), 0),
            zone(sine(200.0), (60, 127), 72, (1, 63), 0),
            zone(sine(50.0), (60, 127), 72, (64, 127), 0),
        ];
        let mut sampler = Sampler::with_zones(RATE, &defaults(&PARAMS), zones);
        assert!((119..=121).contains(&cycles_of_note(&mut sampler, 48, 100)));
        assert!((59..=61).contains(&cycles_of_note(&mut sampler, 72, 40)));
        assert!((239..=241).contains(&cycles_of_note(&mut sampler, 72, 100)));
        // An octave below the root of the low zone halves its pitch.
        assert!((59..=61).contains(&cycles_of_note(&mut sampler, 36, 100)));
    }

    #[test]
    fn zones_of_one_group_take_turns() {
        let zones = vec![
            zone(sine(100.0), (0, 127), 60, (1, 127), 1),
            zone(sine(50.0), (0, 127), 60, (1, 127), 1),
        ];
        let mut sampler = Sampler::with_zones(RATE, &defaults(&PARAMS), zones);
        let turns: Vec<usize> = (0..4)
            .map(|_| cycles_of_note(&mut sampler, 60, 100))
            .collect();
        let low = |c: usize| (119..=121).contains(&c);
        let high = |c: usize| (239..=241).contains(&c);
        assert!(
            low(turns[0]) && high(turns[1]) && low(turns[2]) && high(turns[3]),
            "{turns:?}"
        );
    }

    #[test]
    fn each_round_robin_set_takes_its_own_turns() {
        // Two sets of group 1 on two key ranges, played in turn: each key
        // must alternate between its two samples.
        let zones = vec![
            zone(sine(100.0), (0, 59), 48, (1, 127), 1),
            zone(sine(50.0), (0, 59), 48, (1, 127), 1),
            zone(sine(100.0), (60, 127), 72, (1, 127), 1),
            zone(sine(50.0), (60, 127), 72, (1, 127), 1),
        ];
        let mut sampler = Sampler::with_zones(RATE, &defaults(&PARAMS), zones);
        let cycles: Vec<usize> = (0..4)
            .map(|i| cycles_of_note(&mut sampler, if i % 2 == 0 { 48 } else { 72 }, 100))
            .collect();
        let near = |c: usize, n: usize| (n - 1..=n + 1).contains(&c);
        assert!(
            near(cycles[0], 120)
                && near(cycles[1], 120)
                && near(cycles[2], 240)
                && near(cycles[3], 240),
            "{cycles:?}"
        );
    }

    #[test]
    fn a_note_outside_all_zones_is_silent() {
        let zones = vec![zone(sine(100.0), (60, 72), 60, (1, 127), 0)];
        let mut sampler = Sampler::with_zones(RATE, &defaults(&PARAMS), zones);
        sampler.note_on(40, 100);
        assert_eq!(sampler.active_voices(), 0);
        assert!(render(&mut sampler, 1_000).iter().all(|&s| s == 0.0));
    }

    /// A new sample fades the notes out without a click. The next note plays it.
    #[test]
    fn a_new_sample_ends_the_notes_without_a_click() {
        let (old, new) = (sine(100.0), sine(40.0));
        let mut values = defaults(&PARAMS);
        values[RELEASE] = 5.0;
        let make = |sample: &Arc<AudioBuffer>| Sampler::new(RATE, &values, Some(sample.clone()));
        let mut running = make(&old);
        running.note_on(60, 127);
        let before = render(&mut running, 1_010);
        let mut fresh = make(&new);
        assert!(fresh.take_state_from(&mut running));
        drop(running);
        let mut running = fresh;
        let after = render(&mut running, 2_000);
        let steps = [before[1_009], after[0]];
        assert!((steps[0] - steps[1]).abs() < 0.1, "{steps:?}");
        let step = after.windows(2).map(|w| (w[1] - w[0]).abs());
        assert!(step.fold(0.0, f32::max) < 0.1);
        assert!(after[0].abs() > 0.01, "the old note fades");
        assert!(after[1_000..].iter().all(|x| x.abs() < 1e-3));
        assert_eq!(running.active_voices(), 0);
        running.note_on(60, 127);
        assert!(render(&mut running, 480).iter().any(|x| x.abs() > 0.3));
        // The next change takes the old sample along.
        let mut next = make(&new);
        assert!(next.take_state_from(&mut running));
        drop(running);
        assert_eq!(Arc::strong_count(&old), 1);
        // A sampler with zones has another kind of samples.
        let mut zoned = Sampler::with_zones(RATE, &values, Vec::new());
        assert!(!zoned.take_state_from(&mut next));
        // Without a sample the notes end too.
        let mut empty = Sampler::new(RATE, &values, None);
        next.note_on(60, 127);
        assert!(empty.take_state_from(&mut next));
        render(&mut empty, 2_000);
        assert_eq!(empty.active_voices(), 0);
    }

    #[test]
    fn without_sample_is_silent() {
        let mut sampler = Sampler::new(RATE, &defaults(&PARAMS), None);
        sampler.note_on(60, 127);
        assert!(render(&mut sampler, 1_000).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn same_note_again_starts_a_new_voice_without_click() {
        let mut sampler = sampler();
        sampler.note_on(60, 127);
        render(&mut sampler, 1_000);
        sampler.note_on(60, 127);
        let samples = render(&mut sampler, 1_000);
        let max_step = samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(max_step < 0.08, "max step {max_step}");
        assert_eq!(sampler.active_voices(), 2);
    }
}
