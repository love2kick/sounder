//! The modules at the edge of the patch: notes, controllers, audio, knobs and fixed values.

use super::{Dsp, Io};
use crate::BLOCK;
use crate::library::KNOBS;

/// A module without outputs (or one that the compiler removes).
pub(super) struct Silent;

impl Dsp for Silent {
    fn process(&mut self, _io: &mut Io<'_>) {}
}

/// The note of the voice.
pub(super) struct VoiceIn;

impl Dsp for VoiceIn {
    fn process(&mut self, io: &mut Io<'_>) {
        let voice = &io.ctx.voices[io.voice.min(io.ctx.voices.len() - 1)];
        let gate = if voice.held { 1.0 } else { 0.0 };
        let trigger = if voice.trigger { 1.0 } else { 0.0 };
        let pitch = f32::from(voice.note) + io.ctx.midi.bend_semitones() + voice.bend;
        io.set_values(&[pitch, gate, voice.velocity, trigger]);
    }
}

/// The MPE expression of the voice.
pub(super) struct MpeIn;

impl Dsp for MpeIn {
    fn process(&mut self, io: &mut Io<'_>) {
        let voice = &io.ctx.voices[io.voice.min(io.ctx.voices.len() - 1)];
        io.set_values(&[voice.pressure, voice.slide, voice.bend]);
    }
}

/// The controllers of the track.
pub(super) struct MidiIn;

impl Dsp for MidiIn {
    fn process(&mut self, io: &mut Io<'_>) {
        let midi = &io.ctx.midi;
        let cc = midi.cc[(io.param(0).round().max(0.0) as usize).min(127)];
        io.set_values(&[midi.bend, midi.modulation, midi.pressure, cc]);
    }
}

/// The audio input of an effect.
pub(super) struct AudioIn;

impl Dsp for AudioIn {
    fn process(&mut self, io: &mut Io<'_>) {
        let frames = io.frames;
        let input: &[[f32; BLOCK]; 2] = &io.ctx.input;
        let (left, right) = io.out_pair();
        left.copy_from_slice(&input[0][..frames]);
        right.copy_from_slice(&input[1][..frames]);
    }
}

/// The audio output: it keeps its inputs, the runtime reads them.
pub(super) struct AudioOut;

impl Dsp for AudioOut {
    fn process(&mut self, io: &mut Io<'_>) {
        let (l, r) = (io.input(0), io.input(1));
        let (left, right) = io.out_pair();
        left.copy_from_slice(l);
        right.copy_from_slice(r);
    }
}

/// A panel knob.
pub(super) struct Knob;

impl Dsp for Knob {
    fn process(&mut self, io: &mut Io<'_>) {
        let slot = (io.param(0).round().max(1.0) as usize - 1).min(KNOBS - 1);
        let value = io.ctx.knobs[slot];
        let (min, max) = (io.param(1), io.param(2));
        io.set_values(&[min + (max - min) * value]);
    }
}

/// A fixed value.
pub(super) struct Constant;

impl Dsp for Constant {
    fn process(&mut self, io: &mut Io<'_>) {
        let value = io.param(0);
        io.set_values(&[value]);
    }
}
