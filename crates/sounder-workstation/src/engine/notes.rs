//! The start and the end of the notes of Workstation.

use sounder_synths::db_to_gain;

use super::program::{Program, program_of};
use super::voice::{LowPass, Voice};
use super::{Engine, POOL};
use crate::samples::{USER_SAMPLE, UserBank};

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

impl Engine {
    /// Start one voice. Steal a voice if the voice count is at the limit.
    pub(super) fn start_voice(&mut self, start: NoteStart) {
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
        let slot = match self.voices.iter().position(|v| !v.active) {
            Some(slot) => slot,
            // All slots play: take the oldest voice at once.
            None => (0..POOL).min_by_key(|i| self.voices[*i].age).unwrap_or(0),
        };
        self.clock += 1;
        let program = *program_of(&self.edit, &self.factory, start.program);
        let rate = self.rate;
        let bank = &self.bank;
        let user = self.user.downcast_ref::<UserBank>();
        let velocity_step = (start.velocity * 127.0).round().clamp(1.0, 127.0) as u8;
        let voice = &mut self.voices[slot];
        voice.user = [false; 2];
        voice.active = true;
        voice.released = false;
        voice.fade = 1.0;
        voice.fade_step = 0.0;
        voice.program = start.program;
        voice.key = start.key;
        voice.channel = start.channel;
        voice.note = start.note;
        voice.velocity = start.velocity;
        voice.age = self.clock;
        voice.pan = (program.pan + start.pan).clamp(-1.0, 1.0);
        let velocity_gain = 1.0 - program.velocity_level * (1.0 - start.velocity);
        let key_gain = db_to_gain(program.key_level * (start.note - 60.0) / 12.0);
        voice.gain = start.gain * program.gain * velocity_gain * key_gain;
        for osc in 0..2 {
            voice.players[osc].stop();
            if osc >= program.oscillators() {
                continue;
            }
            let settings = program.osc[osc];
            let note = start.note + settings.semitones;
            let key = note.round().clamp(0.0, 127.0) as u8;
            let found = if settings.multisample == USER_SAMPLE {
                let count = self.round_robin[osc];
                self.round_robin[osc] = count.wrapping_add(1);
                user.and_then(|u| {
                    let z = u.pick(key, velocity_step, count)?;
                    Some((&z.zone, &u.samples[z.zone.sample], z.gain))
                })
            } else {
                bank.zone(settings.multisample, key, velocity_step)
                    .map(|zone| (zone, &bank.samples[zone.sample], 1.0))
            };
            let Some((zone, sample, zone_gain)) = found else {
                continue;
            };
            let semitones = note - f32::from(zone.root) - zone.tune_cents / 100.0;
            voice.samples[osc] = zone.sample;
            voice.user[osc] = settings.multisample == USER_SAMPLE;
            voice.steps[osc] =
                f64::from((semitones / 12.0).exp2()) * f64::from(sample.rate) / f64::from(rate);
            voice.osc_gain[osc] = if voice.user[osc] {
                settings.gain * zone_gain
            } else {
                settings.gain
            };
            voice.players[osc].start();
            voice.filters[osc] = LowPass::default();
            if program.filter.is_some() {
                voice.units[osc].reset();
            }
        }
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        voice.random = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
        if start.program.is_none() {
            self.kit.start(slot);
        }
        let [a, d, s, r] = program.amp_adsr;
        voice.amp.set(a, d, s, r);
        voice.amp.reset();
        voice.amp.gate_on();
        let [a, d, s, r] = program.filter_adsr;
        voice.filter_env.set(a, d, s, r);
        voice.filter_env.reset();
        voice.filter_env.gate_on();
        voice
            .pitch_env
            .start(program.pitch_start, 0.0, program.pitch_attack, rate);
        voice.lfo.reset(0.0);
        voice.time = 0.0;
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
