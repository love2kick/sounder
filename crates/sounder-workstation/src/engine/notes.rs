//! The start and the end of the notes of Workstation.

use sounder_synths::db_to_gain;

use super::program::{Program, program_of};
use super::voice::{LowPass, Voice};
use super::{Engine, POOL};
use crate::samples::{Sample, USER_SAMPLE, UserBank, Zone};

/// The fade time of a stolen voice in seconds.
const STEAL_SECONDS: f32 = 0.003;

/// The note of a voice start.
pub(super) struct NoteStart {
    pub(super) program: Option<usize>,
    pub(super) key: u8,
    pub(super) channel: u8,
    pub(super) note: f32,
    pub(super) velocity: f32,
    pub(super) gain: f32,
    pub(super) pan: f32,
}

/// The sample that an oscillator plays.
struct FoundSample<'a> {
    zone: &'a Zone,
    sample: &'a Sample,
    /// The gain of a zone of the user multisample.
    gain: f32,
}

impl Engine {
    /// Start one voice. Steal a voice if the voice count is at the limit.
    pub(super) fn start_voice(&mut self, start: NoteStart) {
        self.steal_voice();
        let slot = self.free_slot();
        self.clock += 1;
        let program = *program_of(&self.edit, &self.factory, start.program);
        self.voices[slot].start(&start, &program, self.clock);
        self.start_oscillators(slot, &start, &program);
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        self.voices[slot].random = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
        if start.program.is_none() {
            self.kit.start(slot);
        }
        self.voices[slot].start_modulators(&program, self.rate);
    }

    /// Fade out one voice if the voice count is at the limit.
    fn steal_voice(&mut self) {
        let count = self
            .voices
            .iter()
            .filter(|v| v.active && v.fade_step == 0.0)
            .count();
        if count >= self.voice_limit {
            // The oldest released voice, else the oldest voice, fades out.
            if let Some(victim) = self
                .voices
                .iter_mut()
                .filter(|v| v.active && v.fade_step == 0.0)
                .min_by_key(|v| (!v.released, v.age))
            {
                victim.fade_step = 1.0 / (STEAL_SECONDS * self.rate);
            }
        }
    }

    /// Give the index of a voice for a new note.
    fn free_slot(&self) -> usize {
        match self.voices.iter().position(|v| !v.active) {
            Some(slot) => slot,
            // All slots play: take the oldest voice at once.
            None => (0..POOL).min_by_key(|i| self.voices[*i].age).unwrap_or(0),
        }
    }

    /// Start the samples of the oscillators of voice `slot`.
    fn start_oscillators(&mut self, slot: usize, start: &NoteStart, program: &Program) {
        let velocity_step = (start.velocity * 127.0).round().clamp(1.0, 127.0) as u8;
        for osc in 0..2 {
            self.voices[slot].players[osc].stop();
            if osc >= program.oscillators() {
                continue;
            }
            let settings = program.osc[osc];
            let user = settings.multisample == USER_SAMPLE;
            let round = self.round_robin[osc];
            if user {
                self.round_robin[osc] = round.wrapping_add(1);
            }
            let note = start.note + settings.semitones;
            let key = note.round().clamp(0.0, 127.0) as u8;
            let Some(found) = self.find_sample(settings.multisample, key, velocity_step, round)
            else {
                continue;
            };
            let zone = found.zone;
            let semitones = note - f32::from(zone.root) - zone.tune_cents / 100.0;
            let step = f64::from((semitones / 12.0).exp2()) * f64::from(found.sample.rate)
                / f64::from(self.rate);
            let gain = if user {
                settings.gain * found.gain
            } else {
                settings.gain
            };
            let sample = zone.sample;
            let voice = &mut self.voices[slot];
            voice.samples[osc] = sample;
            voice.user[osc] = user;
            voice.steps[osc] = step;
            voice.osc_gain[osc] = gain;
            voice.players[osc].start();
            voice.filters[osc] = LowPass::default();
            if program.filter.is_some() {
                voice.units[osc].reset();
            }
        }
    }

    /// Give the sample of `multisample` for a key and a velocity (1 to 127). `round` is the
    /// number of the note for the round robin groups of the user multisample.
    fn find_sample(
        &self,
        multisample: usize,
        key: u8,
        velocity: u8,
        round: u32,
    ) -> Option<FoundSample<'_>> {
        if multisample == USER_SAMPLE {
            let user = self.user.downcast_ref::<UserBank>()?;
            let found = user.pick(key, velocity, round)?;
            return Some(FoundSample {
                zone: &found.zone,
                sample: &user.samples[found.zone.sample],
                gain: found.gain,
            });
        }
        let zone = self.bank.zone(multisample, key, velocity)?;
        Some(FoundSample {
            zone,
            sample: &self.bank.samples[zone.sample],
            gain: 1.0,
        })
    }

    /// Release a voice: the envelopes go to their release stage.
    pub(super) fn release(voice: &mut Voice, edit: &Program, factory: &[Program], rate: f32) {
        if voice.released {
            return;
        }
        let program = program_of(edit, factory, voice.program);
        voice.released = true;
        voice.amp.gate_off();
        voice.filter_env.gate_off();
        let current = voice.pitch_env.value();
        voice.pitch_env.start(
            current,
            program.pitch_release_level,
            program.pitch_release,
            rate,
        );
    }
}

impl Voice {
    /// Take the note `start` with the settings of its `program`. `age` is the number of the note.
    fn start(&mut self, start: &NoteStart, program: &Program, age: u64) {
        self.user = [false; 2];
        self.active = true;
        self.released = false;
        self.fade = 1.0;
        self.fade_step = 0.0;
        self.program = start.program;
        self.key = start.key;
        self.channel = start.channel;
        self.note = start.note;
        self.velocity = start.velocity;
        self.age = age;
        self.pan = (program.pan + start.pan).clamp(-1.0, 1.0);
        let velocity_gain = 1.0 - program.velocity_level * (1.0 - start.velocity);
        let key_gain = db_to_gain(program.key_level * (start.note - 60.0) / 12.0);
        self.gain = start.gain * program.gain * velocity_gain * key_gain;
    }

    /// Start the envelopes and the LFO of `program` for a sample rate in Hz.
    fn start_modulators(&mut self, program: &Program, rate: f32) {
        let [a, d, s, r] = program.amp_adsr;
        self.amp.set(a, d, s, r);
        self.amp.reset();
        self.amp.gate_on();
        let [a, d, s, r] = program.filter_adsr;
        self.filter_env.set(a, d, s, r);
        self.filter_env.reset();
        self.filter_env.gate_on();
        self.pitch_env
            .start(program.pitch_start, 0.0, program.pitch_attack, rate);
        self.lfo.reset(0.0);
        self.time = 0.0;
    }
}
