//! The start and the end of the notes of FM6.

use sounder_synths::{VoiceAction, VoiceAllocator};

use super::{Fm6Engine, VOICES};
use crate::algorithms::{FreeOperators, Operators};
use crate::{index, tables};

impl Fm6Engine {
    /// Run a call of the voice allocator and do its actions (at most one for each voice).
    pub(super) fn allocate(
        &mut self,
        call: impl FnOnce(&mut VoiceAllocator<VOICES>, &mut dyn FnMut(VoiceAction)),
    ) {
        let mut actions = [None; VOICES];
        let mut count = 0;
        call(&mut self.allocator, &mut |action| {
            if count < VOICES {
                actions[count] = Some(action);
                count += 1;
            }
        });
        for action in actions.into_iter().flatten() {
            self.apply(action);
        }
    }

    fn apply(&mut self, action: VoiceAction) {
        match action {
            VoiceAction::Start {
                voice,
                key,
                velocity,
                retrigger,
                ..
            } => self.start_voice(voice, key, velocity, retrigger),
            VoiceAction::Release { voice } => {
                let voice = &mut self.voices[voice];
                for envelope in &mut voice.envelopes {
                    envelope.gate_off();
                }
                voice.pitch.gate_off();
                voice.kit_release = true;
            }
        }
    }

    fn start_voice(&mut self, index: usize, key: u8, velocity: f32, retrigger: bool) {
        let v = &self.values;
        let glide = v[index::GLIDE];
        let sync = v[index::OSC_SYNC] >= 0.5;
        let start_pitch = tables::pitch_level(v[index::PITCH_LEVEL1 + 3]);
        let sample_rate = self.sample_rate;
        let voice = &mut self.voices[index];
        if voice.active {
            voice.glide.set_target(f32::from(key), glide, sample_rate);
        } else {
            voice.glide.jump(f32::from(key));
        }
        voice.key = key;
        voice.velocity = velocity;
        // The key and the velocity change the settings.
        voice.generation = self.generation.wrapping_sub(1);
        if retrigger || !voice.active {
            if sync {
                voice.operators = Operators::default();
                voice.free = FreeOperators::default();
            }
            for envelope in &mut voice.envelopes {
                envelope.gate_on();
            }
            voice.pitch.gate_on(start_pitch);
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            voice.random = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            voice.kit_start = true;
            voice.kit_release = false;
        }
        voice.active = true;
    }
}
