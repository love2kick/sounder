//! The notes: poly, mono and legato, with the glide.

use super::params::{
    GLIDE, GLIDE_TIME, LFO_MODE, LFO1, LFO2, MAX_UNISON, OSCILLATORS, POLYPHONY, POLYPHONY_COUNTS,
    UNISON_PHASE, VOICE_MODE, WARP_OVERSAMPLE, WARP1_MODE, WARP2_MODE, warp_param,
};
use super::warp::Warp;
use super::{Synth2, noise};
use crate::instrument;
use crate::instrument::{Voice, velocity_gain};

/// The held keys of the mono modes, the newest last.
#[derive(Default)]
pub(super) struct HeldKeys {
    keys: [u8; 16],
    count: usize,
}

impl HeldKeys {
    fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(super) fn clear(&mut self) {
        self.count = 0;
    }

    /// Give the key that went down last.
    fn newest(&self) -> Option<u8> {
        self.keys[..self.count].last().copied()
    }

    /// Make `key` the newest key. A key that has no place is not held.
    fn push(&mut self, key: u8) {
        self.remove(key);
        if self.count < self.keys.len() {
            self.keys[self.count] = key;
            self.count += 1;
        }
    }

    fn remove(&mut self, key: u8) {
        if let Some(position) = self.keys[..self.count].iter().position(|&k| k == key) {
            self.keys.copy_within(position + 1..self.count, position);
            self.count -= 1;
        }
    }
}

impl Synth2 {
    /// The number of voices that the polyphony allows.
    pub(super) fn voice_limit(&self) -> usize {
        if self.mono() {
            1
        } else {
            POLYPHONY_COUNTS
                [(self.ramps.target(POLYPHONY) as usize).min(POLYPHONY_COUNTS.len() - 1)]
        }
    }

    /// Tells if the voice mode is mono or legato.
    pub(super) fn mono(&self) -> bool {
        self.ramps.target(VOICE_MODE) >= 1.0
    }

    /// Give the next random value from -1 to 1.
    fn next_random(&mut self) -> f32 {
        let mut x = self.random_seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random_seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Start the note of voice `index`: the glide from `glide_from` (a pitch),
    /// the filter and mod envelopes, the LFOs and the random value.
    fn begin(&mut self, index: usize, glide_from: Option<f32>) {
        let random = self.next_random();
        let p = |i: usize| self.ramps.target(i);
        let glide_time = p(GLIDE_TIME);
        let retrigger = [p(LFO1 + LFO_MODE) == 0.0, p(LFO2 + LFO_MODE) == 0.0];
        let phase_random = p(UNISON_PHASE);
        let over = p(WARP_OVERSAMPLE) > 0.0
            && (0..OSCILLATORS).any(|osc| {
                [WARP1_MODE, WARP2_MODE]
                    .iter()
                    .any(|m| Warp::from_step(p(warp_param(osc, *m))).has_corners())
            });
        let rate = self.sample_rate;
        let voice = &mut self.voices[index];
        let note = f32::from(voice.state.note);
        match glide_from {
            Some(from) => {
                voice.glide.jump(from);
                voice.glide.set_target(note, glide_time, rate);
            }
            None => voice.glide.jump(note),
        }
        voice.filter_env.gate_on();
        voice.mod_env.gate_on();
        voice.kit.start(&self.kit);
        voice.fresh = true;
        voice.over_next = over;
        for (lfo, retrigger) in voice.lfos.iter_mut().zip(retrigger) {
            if retrigger {
                lfo.reset(0.0);
            }
        }
        voice
            .note_bend
            .set_target_in(self.notes.bend(usize::from(voice.state.note)), 0);
        voice.age = 0;
        voice.random = random;
        voice.noise_place = (0.5 + 0.5 * random) * (noise::LENGTH - 1) as f32;
        voice.countdown = 0;
        self.last_note = Some(note);
        if phase_random > 0.0 {
            self.random_phases(index, phase_random);
        }
    }

    /// Move the phase of each unison copy of voice `index` by a random part
    /// of a cycle, up to `amount` (0 to 1) of a cycle.
    fn random_phases(&mut self, index: usize, amount: f32) {
        for osc in 0..OSCILLATORS {
            for copy in 0..MAX_UNISON {
                let shift = amount * (0.5 + 0.5 * self.next_random());
                let phase = &mut self.voices[index].phases[osc][copy];
                *phase = (*phase + shift).fract();
            }
        }
    }

    /// Give the pitch to glide from for a new note, or `None` for no glide.
    fn glide_from(&self, another_held: bool) -> Option<f32> {
        match self.ramps.target(GLIDE) as usize {
            1 => self.last_note,
            2 if another_held => self.last_note,
            _ => None,
        }
    }

    /// Give the time of a pitch change without a new note start in seconds.
    fn legato_time(&self) -> f32 {
        if self.ramps.target(GLIDE) >= 1.0 {
            self.ramps.target(GLIDE_TIME)
        } else {
            0.0
        }
    }

    pub(super) fn poly_note_on(&mut self, pitch: u8, velocity: u8) {
        let another_held = self.voices.iter().any(|v| v.state.held);
        let from = self.glide_from(another_held);
        let limit = self.voice_limit();
        instrument::note_on(&mut self.voices[..limit], &mut self.clock, pitch, velocity);
        let found = self.voices[..limit].iter().position(|v| {
            v.state.held
                && v.state.note == pitch
                && v.state.age == self.clock
                && v.state.pending.is_none()
        });
        match found {
            Some(index) => self.begin(index, from),
            // A stolen voice starts the note after its fast release.
            None => self.last_note = Some(f32::from(pitch)),
        }
    }

    pub(super) fn mono_note_on(&mut self, pitch: u8, velocity: u8) {
        let another_held = !self.held.is_empty();
        self.held.push(pitch);
        let legato = self.ramps.target(VOICE_MODE) >= 2.0 && another_held;
        let from = self.glide_from(another_held);
        let legato_time = self.legato_time();
        self.clock += 1;
        let voice = &mut self.voices[0];
        if voice.state.amp.is_idle() {
            voice.reset();
        }
        let state = &mut voice.state;
        state.note = pitch;
        state.held = true;
        state.sustained = false;
        state.pending = None;
        state.age = self.clock;
        if legato {
            // The envelopes go on: only the pitch changes.
            voice
                .glide
                .set_target(f32::from(pitch), legato_time, self.sample_rate);
            self.last_note = Some(f32::from(pitch));
        } else {
            state.velocity = velocity_gain(velocity);
            state.amp.gate_on();
            self.begin(0, from);
        }
    }

    pub(super) fn mono_note_off(&mut self, pitch: u8) {
        self.held.remove(pitch);
        let sustain = self.expression.sustain;
        let voice = &self.voices[0];
        if !voice.state.held || voice.state.note != pitch {
            return;
        }
        if let Some(previous) = self.held.newest() {
            // Go back to the newest key that is still down, without a new attack.
            let time = self.legato_time();
            let voice = &mut self.voices[0];
            voice.state.note = previous;
            voice
                .glide
                .set_target(f32::from(previous), time, self.sample_rate);
            self.last_note = Some(f32::from(previous));
            return;
        }
        let voice = &mut self.voices[0];
        voice.state.held = false;
        if sustain {
            voice.state.sustained = true;
        } else {
            voice.state.amp.gate_off();
            voice.release_mods();
        }
    }

    /// Start the notes of stolen voices after their fast release.
    #[inline]
    pub(super) fn start_waiting(&mut self) {
        let mut waiting = self.live;
        while waiting != 0 {
            let index = waiting.trailing_zeros() as usize;
            waiting &= waiting - 1;
            let voice = &mut self.voices[index];
            let waits = voice.state.pending.is_some();
            instrument::start_pending(voice);
            if waits && voice.state.pending.is_none() {
                let held = self.voices.iter().any(|v| v.state.held);
                let from = self.glide_from(held);
                self.begin(index, from);
            }
        }
    }

    /// Set the pitch bend of the voices that play `pitch` to the bend of the note.
    pub(super) fn bend_note(&mut self, pitch: u8) {
        let semitones = self.notes.bend(usize::from(pitch & 127));
        for voice in &mut self.voices {
            if voice.state.note == pitch && !voice.state.amp.is_idle() {
                voice.note_bend.set_target(semitones);
            }
        }
    }

    /// End the notes that only the sustain pedal holds.
    pub(super) fn release_sustained(&mut self) {
        let ended = if self.mono() {
            let voice = &mut self.voices[0];
            let ended = voice.state.sustained && self.held.is_empty();
            voice.state.sustained = false;
            if ended {
                voice.state.amp.gate_off();
            }
            u64::from(ended)
        } else {
            instrument::release_sustained(&mut self.voices)
        };
        for (index, voice) in self.voices.iter_mut().enumerate() {
            if ended & (1 << index) != 0 {
                voice.release_mods();
            }
        }
    }
}
