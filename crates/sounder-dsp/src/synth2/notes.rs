//! The notes: poly, mono and legato, with the glide.

use super::params::{
    GLIDE, GLIDE_TIME, LFO_MODE, LFO1, LFO2, MAX_UNISON, OSCILLATORS, POLYPHONY, POLYPHONY_COUNTS,
    UNISON_PHASE, VOICE_MODE, WARP_OVERSAMPLE, WARP1_MODE, WARP2_MODE, warp_param,
};
use super::warp::Warp;
use super::{Synth2, noise};
use crate::instrument;
use crate::instrument::{Voice, velocity_gain};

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
    pub(super) fn begin(&mut self, index: usize, glide_from: Option<f32>) {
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
            .set_target_in(self.note_bend[usize::from(voice.state.note)], 0);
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
    pub(super) fn glide_from(&self, another_held: bool) -> Option<f32> {
        match self.ramps.target(GLIDE) as usize {
            1 => self.last_note,
            2 if another_held => self.last_note,
            _ => None,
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
        let another_held = self.held_count > 0;
        self.remove_held(pitch);
        if self.held_count < self.held.len() {
            self.held[self.held_count] = pitch;
            self.held_count += 1;
        }
        let legato = self.ramps.target(VOICE_MODE) >= 2.0 && another_held;
        let from = self.glide_from(another_held);
        let legato_time = if self.ramps.target(GLIDE) >= 1.0 {
            self.ramps.target(GLIDE_TIME)
        } else {
            0.0
        };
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

    fn remove_held(&mut self, pitch: u8) {
        if let Some(position) = self.held[..self.held_count]
            .iter()
            .position(|&k| k == pitch)
        {
            self.held
                .copy_within(position + 1..self.held_count, position);
            self.held_count -= 1;
        }
    }

    pub(super) fn mono_note_off(&mut self, pitch: u8) {
        self.remove_held(pitch);
        let sustain = self.expression.sustain;
        let voice = &mut self.voices[0];
        if !voice.state.held || voice.state.note != pitch {
            return;
        }
        if self.held_count > 0 {
            // Go back to the newest key that is still down, without a new attack.
            let previous = self.held[self.held_count - 1];
            voice.state.note = previous;
            let time = if self.ramps.target(GLIDE) as usize > 0 {
                self.ramps.target(GLIDE_TIME)
            } else {
                0.0
            };
            voice
                .glide
                .set_target(f32::from(previous), time, self.sample_rate);
            self.last_note = Some(f32::from(previous));
            return;
        }
        voice.state.held = false;
        if sustain {
            voice.state.sustained = true;
        } else {
            voice.state.amp.gate_off();
            voice.release_mods();
        }
    }
}
