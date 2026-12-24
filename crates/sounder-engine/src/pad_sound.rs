//! The sound of one drum pad, rendered offline.
//!
//! The render is the code that plays: [`DrumMachine`] with the parameters of
//! the pad, then the effects of its pad chain. The window shows it as a
//! picture of the pad.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::midi::NoteOffsets;
use sounder_dsp::drums::{DrumMachine, NOTE, PADS, pad_param};
use sounder_dsp::{Device, Instrument};
use sounder_model::DeviceModel;

use crate::graph::MAX_BLOCK;
use crate::plugins::NoPlugins;
use crate::rack::Rack;

/// The longest render of a pad in seconds.
pub const MAX_PAD_SECONDS: f64 = 8.0;

/// The velocity of the note of the render.
const VELOCITY: u8 = 100;

/// The length of the note of the render in seconds. Only a pad in the mode
/// "Gate" hears its end.
pub const PAD_NOTE_SECONDS: f64 = 0.5;

/// The note that plays the pad in the render: no other pad has it.
const RENDER_NOTE: u8 = 127;

/// The silence in seconds after the last voice that ends a render with
/// effects: longer than the time between two echoes of most delays.
const TAIL_SECONDS: f64 = 2.0;

/// The part of the peak under which the tail of the effects is silence (-70 dB).
const TAIL_LEVEL: f32 = 3.2e-4;

/// The things that make the sound of one pad.
#[derive(Debug, Clone)]
pub struct PadSound {
    /// The pad, from 0.
    pub pad: usize,
    /// The parameter values of the drum machine in index order.
    pub params: Vec<f32>,
    /// The sample of the pad, or `None`.
    pub sample: Option<Arc<AudioBuffer>>,
    /// The effects of the pad chain. A plugin passes its input through.
    pub chain: Vec<DeviceModel>,
    /// The tempo for the effects that follow it, in BPM.
    pub tempo: f64,
}

impl PadSound {
    /// Render one hit of the pad with the velocity 100 at a sample rate in Hz.
    ///
    /// The render has the volume of the drum machine. It does not have the
    /// send of the pad, and a mute or a solo does not change it. It ends when
    /// the voice and the tail of the effects are silent, at the latest after
    /// [`MAX_PAD_SECONDS`]. This allocates and takes time: call it on a worker thread.
    pub fn render(&self, sample_rate: u32) -> AudioBuffer {
        let mut params = self.params.clone();
        for pad in 0..PADS {
            if let Some(note) = params.get_mut(pad_param(pad, NOTE)) {
                *note = if pad == self.pad {
                    f32::from(RENDER_NOTE)
                } else {
                    0.0
                };
            }
        }
        let samples = std::array::from_fn(|pad| self.sample.clone().filter(|_| pad == self.pad));
        let machine = DrumMachine::new(sample_rate as f32, &params, samples);
        let mut chains = vec![Vec::new(); self.pad + 1];
        chains[self.pad].clone_from(&self.chain);
        let mut rack = Rack::drums(machine, &chains, sample_rate, &mut NoPlugins);
        rack.set_tempo(self.tempo);

        let frames = |seconds: f64| (seconds * f64::from(sample_rate)) as usize;
        let latency = rack.latency() as usize;
        let longest = frames(MAX_PAD_SECONDS) + latency;
        let note_end = frames(PAD_NOTE_SECONDS);
        let tail = if self.chain.is_empty() {
            0
        } else {
            frames(TAIL_SECONDS) + latency
        };
        let (mut left, mut right) = (Vec::new(), Vec::new());
        let (mut peak, mut quiet) = (0.0_f32, 0);
        rack.test_note_on(RENDER_NOTE, VELOCITY, NoteOffsets::default());
        while left.len() < longest {
            let at = left.len();
            if (at..at + MAX_BLOCK).contains(&note_end) {
                rack.note_off(RENDER_NOTE);
            }
            let mut block = [(0.0, 0.0); MAX_BLOCK];
            for _ in 0..MAX_BLOCK {
                // The rack keeps the frames: `render_block` gives the sound.
                rack.next_frame();
            }
            rack.render_block(&mut block);
            let loudest = block
                .iter()
                .fold(0.0_f32, |max, (l, r)| max.max(l.abs()).max(r.abs()));
            peak = peak.max(loudest);
            left.extend(block.iter().map(|frame| frame.0));
            right.extend(block.iter().map(|frame| frame.1));
            if rack.active_voices() > 0 || loudest > peak * TAIL_LEVEL {
                quiet = 0;
            } else {
                quiet += MAX_BLOCK;
                if quiet >= tail {
                    break;
                }
            }
        }
        // The engine plays a chain with a latency early by that latency.
        for side in [&mut left, &mut right] {
            side.truncate(longest);
            side.drain(..latency.min(side.len()));
        }
        AudioBuffer::new(sample_rate, vec![left, right])
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::drums::{
        DECAY, LEVEL, MODE, OUTPUT, SUSTAIN, VOICE, Voice, mute_param, params, solo_param,
    };
    use sounder_dsp::param::defaults;
    use sounder_model::{DeviceId, DeviceKind};

    use super::*;
    use crate::devices::device_params;

    const RATE: u32 = 48_000;

    /// The pad `pad` of the default kit with changed pad parameters.
    fn sound(pad: usize, changes: &[(usize, f32)]) -> PadSound {
        let mut values = defaults(params());
        for (param, value) in changes {
            values[pad_param(pad, *param)] = *value;
        }
        PadSound {
            pad,
            params: values,
            sample: None,
            chain: Vec::new(),
            tempo: 120.0,
        }
    }

    fn effect(kind: DeviceKind) -> DeviceModel {
        DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(1),
            kind,
            params: defaults(device_params(kind)),
            bypass: false,
            plugin: None,
            rack: None,
            impulse: None,
            patch: None,
        }
    }

    fn peak(buffer: &AudioBuffer) -> f32 {
        let left = buffer.channel(0).unwrap();
        left.iter().fold(0.0, |max, x| max.max(x.abs()))
    }

    /// PE-1: the render has the samples of the drum machine that plays.
    #[test]
    fn the_render_has_the_samples_of_the_drum_machine() {
        for pad in 0..PADS {
            let sound = sound(pad, &[]);
            let mut machine = DrumMachine::new(RATE as f32, &sound.params, Default::default());
            let note = sound.params[pad_param(pad, NOTE)] as u8;
            machine.note_on(note, VELOCITY);
            let buffer = sound.render(RATE);
            assert!(peak(&buffer) > 0.01, "pad {pad}");
            for frame in 0..buffer.frames() {
                assert_eq!(
                    buffer.stereo_frame(frame),
                    machine.next_frame(),
                    "pad {pad}"
                );
            }
            assert_eq!(machine.active_voices(), 0, "pad {pad} has its end");
        }
    }

    #[test]
    fn mutes_solos_and_equal_notes_do_not_change_the_render() {
        let plain = sound(3, &[]);
        let expected = plain.render(RATE);
        let mut other = plain.clone();
        other.params[mute_param(3)] = 1.0;
        other.params[solo_param(5)] = 1.0;
        // Pad 1 has the note of pad 4: a note of a clip plays pad 1.
        other.params[pad_param(0, NOTE)] = other.params[pad_param(3, NOTE)];
        assert_eq!(other.render(RATE), expected);
    }

    #[test]
    fn a_pad_that_does_not_end_stops_at_the_limit() {
        let gate = [(MODE, 1.0), (SUSTAIN, 1.0)];
        let note = sound(0, &gate).render(RATE);
        let seconds = note.frames() as f64 / f64::from(RATE);
        assert!(
            (0.5..1.0).contains(&seconds),
            "a gate pad ends with its note"
        );

        let long = vec![vec![0.5; RATE as usize * 20]];
        let mut loop_pad = sound(0, &[(VOICE, Voice::Sample.value()), (SUSTAIN, 1.0)]);
        loop_pad.sample = Some(Arc::new(AudioBuffer::new(RATE, long)));
        let frames = loop_pad.render(RATE).frames();
        assert_eq!(frames, (MAX_PAD_SECONDS * f64::from(RATE)) as usize);
    }

    /// The effects need the output "Pad chain". The tail of a reverb is in
    /// the render, and a chain with a latency starts at once.
    #[test]
    fn the_chain_is_in_the_render_with_its_tail_and_without_its_latency() {
        let dry = sound(6, &[(OUTPUT, 1.0)]);
        let dry_render = dry.render(RATE);
        let mut wet = dry.clone();
        wet.chain = vec![effect(DeviceKind::Reverb)];
        assert!(wet.render(RATE).frames() > dry_render.frames() * 4);
        wet.params[pad_param(6, OUTPUT)] = 0.0;
        let main = wet.render(RATE);
        assert_eq!(peak(&main), peak(&dry_render), "the chain gets no signal");

        let mut late = dry.clone();
        late.chain = vec![effect(DeviceKind::Overdrive)];
        let late = late.render(RATE);
        let start = |buffer: &AudioBuffer| {
            let left = buffer.channel(0).unwrap();
            let loud = peak(buffer) * 0.1;
            left.iter().position(|x| x.abs() > loud).unwrap()
        };
        assert!(start(&late).abs_diff(start(&dry_render)) < 16);
    }

    #[test]
    fn a_pad_without_a_sample_is_silent_and_level_and_decay_change_the_render() {
        let empty = sound(0, &[(VOICE, Voice::Sample.value())]).render(RATE);
        assert_eq!(peak(&empty), 0.0);
        let plain = sound(0, &[]).render(RATE);
        let quiet = sound(0, &[(LEVEL, -12.0)]).render(RATE);
        assert!((peak(&plain) / peak(&quiet) - 3.98).abs() < 0.05);
        let short = sound(0, &[(DECAY, 0.1)]).render(RATE);
        assert!(short.frames() * 2 < plain.frames());
    }
}
