//! The drum machine: 16 pads, each with a sample or a synthesized drum voice.
//!
//! Each pad has a MIDI note, a voice, an ADSR envelope, a filter, drive, level,
//! pan, a send and an output. A pad in a choke group stops the other pads of
//! the group. A pad can play to the main output of the instrument or to its
//! own effect chain (see [`DrumMachine::next_frame_pads`]).
//!
//! [`pad_param`] gives the index of a pad parameter. The list has the older
//! parameters of all pads, the output volume of the instrument, the mute and
//! the solo of each pad (see [`mute_param`] and [`solo_param`]), then the newer
//! parameters of all pads. So the index of a parameter never changes.
//!
//! A pad plays the part of its sample between [`START`] and [`END`], whichever
//! of the two is the lower one. Both count in the play direction: with
//! [`REVERSE`], the start is at the last frame of the sample. If both have the
//! same value, the pad is silent. [`START`], [`END`] and the pitch envelope act
//! on the next hit: a hit that sounds keeps its values, so a change has no click.
//!
//! A pad is silent when its mute is on, or when another pad has a solo and it
//! has none. The notes of a silent pad do nothing: they do not sound, and they
//! do not choke other pads.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::level::db_to_gain;
use sounder_core::midi::NoteOffsets;

use crate::device::Device;
use crate::envelope::{Adsr, Stage, curve_coefficient};
use crate::filter::Svf;
use crate::instrument::{Instrument, velocity_gain};
use crate::smoothed::SmoothedValue;
use params::pad_values;
use voice::{DrumVoice, Noise, Pad, SynthState, set_envelope};

mod mutes;
mod params;
mod voice;

pub use mutes::{PadMutes, is_pad_mute, mute_param, pad_of_param, solo_param};
pub use params::*;

/// The fade before the end of the part of the sample, in seconds. A part that does not end in silence has no click.
const END_FADE_SECONDS: f32 = 0.002;

/// The pitch envelope ends under this change in octaves (0.1 cent).
const BEND_END: f32 = 1e-4;

/// The length of the volume ramp in seconds.
const VOLUME_RAMP_SECONDS: f32 = 0.02;

/// The number of octaves that the cutoff goes down at velocity 1 with a velocity effect of 1.
const VELOCITY_FILTER_OCTAVES: f32 = 4.0;

/// The drum machine. See the module documentation.
pub struct DrumMachine {
    sample_rate: f32,
    params: [f32; PARAM_COUNT],
    pads: [Pad; PADS],
    /// The pads whose notes do not sound (see [`PadMutes::silent`]).
    silent: [bool; PADS],
    samples: [Option<Arc<AudioBuffer>>; PADS],
    /// The last sample of each pad, for the hits that fade out after a change.
    leaving: [Option<Arc<AudioBuffer>>; PADS],
    /// The pad of each MIDI note, or `None`.
    note_map: [Option<u8>; 128],
    voices: [DrumVoice; VOICES],
    clock: u64,
    volume: SmoothedValue,
    end_fade: f64,
    noise: Noise,
    /// The pads that started a hit since the last [`Instrument::take_pad_hits`].
    hits: u16,
}

// Each pad has a bit in the hits.
const _: () = assert!(PADS <= u16::BITS as usize);

impl DrumMachine {
    /// Make a drum machine for a sample rate in Hz with parameter values in index order.
    ///
    /// `samples` has the sample of each pad. A sample must have the same sample
    /// rate. A pad with the voice "Sample" and no sample is silent.
    pub fn new(
        sample_rate: f32,
        values: &[f32],
        samples: [Option<Arc<AudioBuffer>>; PADS],
    ) -> Self {
        let infos = params();
        let params: [f32; PARAM_COUNT] = std::array::from_fn(|i| {
            infos[i].clamp(values.get(i).copied().unwrap_or(infos[i].default))
        });
        let voice = DrumVoice {
            pad: 0,
            amp: Adsr::new(sample_rate, 0.001, 0.1, 0.0, 0.05),
            velocity: 0.0,
            cutoff_factor: 1.0,
            held: false,
            age: 0,
            position: 0.0,
            part: (0.0, 0.0),
            bend: 0.0,
            bend_coefficient: 0.0,
            synth: SynthState::default(),
            filters: [Svf::new(); 2],
            offsets: NoteOffsets::default(),
            speed: 1.0,
            gains: (0.0, 0.0),
            leaving: None,
        };
        let ramp = SmoothedValue::ramp_samples_for(VOLUME_RAMP_SECONDS, sample_rate);
        let mut machine = Self {
            sample_rate,
            pads: std::array::from_fn(|pad| Pad::new(&pad_values(&params, pad))),
            silent: PadMutes::of(&params).silent(),
            samples,
            leaving: Default::default(),
            note_map: [None; 128],
            voices: [voice; VOICES],
            clock: 0,
            volume: SmoothedValue::new(db_to_gain(params[VOLUME]), ramp),
            end_fade: f64::from(END_FADE_SECONDS * sample_rate).max(1.0),
            noise: Noise(0x1234_5678),
            hits: 0,
            params,
        };
        machine.update_note_map();
        machine
    }

    /// The current parameter values in index order.
    pub fn params(&self) -> &[f32] {
        &self.params
    }

    /// Give the pad that a MIDI note plays, or `None`.
    pub fn pad_for_note(&self, note: u8) -> Option<usize> {
        self.note_map
            .get(usize::from(note))
            .copied()
            .flatten()
            .map(usize::from)
    }

    /// Make the note map again. The lowest pad wins when two pads have the same note.
    fn update_note_map(&mut self) {
        self.note_map = [None; 128];
        for pad in (0..PADS).rev() {
            let note = self.params[pad_param(pad, NOTE)].round() as usize;
            if let Some(entry) = self.note_map.get_mut(note) {
                *entry = Some(pad as u8);
            }
        }
    }

    /// Read the mutes and the solos again. The notes of a pad that becomes
    /// silent fade out in a few milliseconds, also in its pad chain.
    fn update_silent(&mut self) {
        let silent = PadMutes::of(&self.params).silent();
        for voice in &mut self.voices {
            if silent[voice.pad] && !self.silent[voice.pad] {
                voice.amp.kill();
            }
        }
        self.silent = silent;
    }

    /// Take the samples of `fresh`, a machine of the same kit after a change, and give
    /// it the old ones. The hits of a changed pad fade out in a few milliseconds with
    /// the old sample. The other pads play on.
    ///
    /// The samples only change places: this neither allocates nor frees memory. One old
    /// sample for each pad stays here until the next call.
    pub fn take_samples_from(&mut self, fresh: &mut Self) {
        let address = |sample: &Option<Arc<AudioBuffer>>| sample.as_ref().map(Arc::as_ptr);
        for pad in 0..PADS {
            let sounds = |leaving: bool| {
                let hit = |v: &DrumVoice| v.pad == pad && !v.amp.is_idle();
                let mut voices = self.voices.iter();
                voices.any(|v| hit(v) && v.leaving.is_some() == leaving)
            };
            let (fades, plays) = (sounds(true), sounds(false));
            if address(&self.samples[pad]) == address(&fresh.samples[pad]) {
                if !fades {
                    std::mem::swap(&mut self.leaving[pad], &mut fresh.leaving[pad]);
                }
                continue;
            }
            std::mem::swap(&mut self.samples[pad], &mut fresh.samples[pad]);
            if fades && !plays {
                // Two changes at once: no hit plays the sample between them.
                continue;
            }
            std::mem::swap(&mut self.leaving[pad], &mut fresh.samples[pad]);
            for voice in self.voices.iter_mut().filter(|v| v.pad == pad) {
                if voice.leaving.is_some() {
                    // The sample of this hit goes away. It is almost silent.
                    voice.amp.reset();
                } else if !voice.amp.is_idle() {
                    voice.leaving = Some(self.pads[pad].voice);
                    voice.amp.kill();
                }
            }
        }
    }

    /// Start a voice of `pad` with the changes `offsets` of the note.
    fn trigger(&mut self, pad: usize, velocity: u8, offsets: NoteOffsets) {
        let settings = self.pads[pad];
        if settings.voice == Voice::Sample && self.samples[pad].is_none() {
            return;
        }
        for voice in &mut self.voices {
            if voice.amp.is_idle() {
                continue;
            }
            let other = self.pads[voice.pad];
            // A new note of the pad replaces its old note, and the pad stops its choke group.
            // The test note of a silent pad stops only the pad.
            let chokes = settings.choke != 0 && !self.silent[pad];
            if voice.pad == pad || (chokes && other.choke == settings.choke) {
                voice.amp.kill();
            }
        }
        self.clock += 1;
        self.hits |= 1 << pad;
        let index = self
            .voices
            .iter()
            .position(|v| v.amp.is_idle())
            .or_else(|| {
                // All voices play: take the oldest. It can click, but 32 voices rarely end.
                (0..VOICES).min_by_key(|&i| self.voices[i].age)
            })
            .unwrap_or(0);
        let p = &pad_values(&self.params, pad);
        let gain = velocity_gain(velocity);
        let frames = self.samples[pad].as_ref().map_or(0, |s| s.frames()) as f64;
        let start = f64::from(p[START].min(p[END])) * frames;
        let end = f64::from(p[START].max(p[END])) * frames;
        let voice = &mut self.voices[index];
        voice.pad = pad;
        voice.leaving = None;
        voice.offsets = offsets;
        voice.speed = (f32::from(offsets.pitch) / 12.0).exp2();
        voice.gains = settings.gains(offsets.pan);
        set_envelope(voice, p);
        voice.amp.reset();
        voice.amp.gate_on();
        voice.velocity = 1.0 - settings.velocity_level + settings.velocity_level * gain;
        voice.cutoff_factor =
            2.0_f32.powf(settings.velocity_filter * VELOCITY_FILTER_OCTAVES * (gain - 1.0));
        voice.held = true;
        voice.age = self.clock;
        // The limit is only at the end of the hit: a hit whose direction
        // changes can go back to the sample start.
        (voice.position, voice.part) = if settings.reverse {
            let position = (frames - 1.0 - start).max(0.0);
            (position, (frames - end, frames - 1.0))
        } else {
            (start, (0.0, end - 1.0))
        };
        voice.bend = p[PITCH_AMOUNT] / 12.0;
        voice.bend_coefficient = curve_coefficient(p[PITCH_TIME], self.sample_rate);
        voice.synth = SynthState::default();
        voice.filters = [Svf::new(); 2];
        let pitch_drop_seconds = match settings.voice {
            Voice::Kick => 0.03 + 0.05 * (1.0 - settings.tone),
            Voice::Tom => 0.06,
            Voice::Snare | Voice::Rim => 0.08 * (p[DECAY] * offsets.decay_factor()).min(1.0) / 0.25,
            _ => 0.01,
        };
        voice.synth.env = 1.0;
        voice.synth.env_coefficient = (-1.0 / (pitch_drop_seconds * self.sample_rate)).exp();
    }

    /// Give the next frame of the main output, and add the output of each pad
    /// that plays to its chain to its entry in `pads` (one entry for each pad).
    /// The sends to return tracks add to `aux` (one entry for each return track).
    ///
    /// The volume of the instrument applies to the main output and to the pad outputs.
    pub fn next_frame_pads(
        &mut self,
        aux: &mut [(f32, f32)],
        pads: &mut [(f32, f32)],
    ) -> (f32, f32) {
        self.render(Some(aux), Some(pads))
    }

    /// Give the next frame of all voices. Sends to return tracks go to `aux`,
    /// and the pads that play to their chains go to `pads`.
    ///
    /// Without `aux`, the sends are not used. Without `pads`, all pads go to the main output.
    fn render(
        &mut self,
        mut aux: Option<&mut [(f32, f32)]>,
        mut pads: Option<&mut [(f32, f32)]>,
    ) -> (f32, f32) {
        let volume = self.volume.next_value();
        let rate = self.sample_rate;
        let mut main = (0.0, 0.0);
        for voice in &mut self.voices {
            if voice.amp.is_idle() {
                continue;
            }
            let pad = &self.pads[voice.pad];
            let kind = voice.leaving.unwrap_or(pad.voice);
            if !pad.gate && kind != Voice::Sample && voice.amp.stage() == Stage::Sustain {
                // A one-shot pad ignores the note end. A synthesized voice has no
                // end, so its release starts after the decay. A sample plays to its end.
                voice.amp.gate_off();
            }
            let mut speed = pad.speed * voice.speed;
            if voice.bend != 0.0 {
                speed *= voice.bend.exp2();
                voice.bend *= voice.bend_coefficient;
                if voice.bend.abs() < BEND_END {
                    voice.bend = 0.0;
                }
            }
            let (mut left, mut right) = if kind == Voice::Sample {
                let samples = match voice.leaving {
                    Some(_) => &self.leaving,
                    None => &self.samples,
                };
                let Some(sample) = &samples[voice.pad] else {
                    voice.amp.reset();
                    continue;
                };
                let remaining = if pad.reverse {
                    voice.position - voice.part.0
                } else {
                    voice.part.1 - voice.position
                };
                if remaining <= 0.0 {
                    // The part ended. The end fade already brought the level to 0.
                    voice.amp.reset();
                    continue;
                }
                let index = voice.position.floor();
                let fraction = (voice.position - index) as f32;
                let (l0, r0) = sample.stereo_frame(index as usize);
                let (l1, r1) = sample.stereo_frame(index as usize + 1);
                let end_gain = (remaining / self.end_fade).min(1.0) as f32;
                let speed = f64::from(speed);
                voice.position += if pad.reverse { -speed } else { speed };
                (
                    (l0 + (l1 - l0) * fraction) * end_gain,
                    (r0 + (r1 - r0) * fraction) * end_gain,
                )
            } else {
                let state = &mut voice.synth;
                let mono = Self::synth_sample(state, kind, pad, speed, &mut self.noise, rate);
                (mono, mono)
            };
            if pad.drive > 1.0 {
                left = (left * pad.drive).tanh();
                right = (right * pad.drive).tanh();
            }
            if pad.filter != 0 {
                let cutoff = pad.cutoff * voice.cutoff_factor;
                let [filter_left, filter_right] = &mut voice.filters;
                let pick = |out: crate::filter::SvfOutput| match pad.filter {
                    1 => out.low,
                    2 => out.high,
                    _ => out.band,
                };
                left = pick(filter_left.process_all(left, cutoff, pad.resonance, rate));
                right = pick(filter_right.process_all(right, cutoff, pad.resonance, rate));
            }
            let gain = voice.amp.next_level() * voice.velocity;
            let out = (
                left * gain * voice.gains.0 * volume,
                right * gain * voice.gains.1 * volume,
            );
            let target = match pads.as_deref_mut().and_then(|p| p.get_mut(voice.pad)) {
                Some(slot) if pad.chain => slot,
                _ => &mut main,
            };
            target.0 += out.0;
            target.1 += out.1;
            if pad.send > 0.0
                && let Some(slot) = aux.as_deref_mut().and_then(|a| a.get_mut(pad.send_to))
            {
                slot.0 += out.0 * pad.send;
                slot.1 += out.1 * pad.send;
            }
        }
        main
    }
}

impl Instrument for DrumMachine {
    fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| !v.amp.is_idle()).count()
    }

    fn take_pad_hits(&mut self) -> u16 {
        std::mem::take(&mut self.hits)
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.note_on_offsets(pitch, velocity, NoteOffsets::default());
    }

    fn note_on_offsets(&mut self, pitch: u8, velocity: u8, offsets: NoteOffsets) {
        if let Some(pad) = self.pad_for_note(pitch).filter(|&pad| !self.silent[pad]) {
            self.trigger(pad, velocity, offsets);
        }
    }

    fn test_note_on(&mut self, pitch: u8, velocity: u8, offsets: NoteOffsets) {
        if let Some(pad) = self.pad_for_note(pitch) {
            self.trigger(pad, velocity, offsets);
        }
    }

    fn note_off(&mut self, pitch: u8) {
        let Some(pad) = self.pad_for_note(pitch) else {
            return;
        };
        if !self.pads[pad].gate {
            return;
        }
        for voice in &mut self.voices {
            if voice.pad == pad && voice.held {
                voice.held = false;
                voice.amp.gate_off();
            }
        }
    }

    fn release_all(&mut self) {
        for voice in &mut self.voices {
            voice.held = false;
            voice.amp.gate_off();
        }
    }

    fn skip_silence_frames(&mut self, frames: usize) -> bool {
        let silent = self.voices.iter().all(|v| v.amp.is_idle());
        if silent {
            self.volume.skip(frames);
        }
        silent
    }

    fn next_frame(&mut self) -> (f32, f32) {
        self.render(None, None)
    }

    fn next_frame_aux(&mut self, aux: &mut [(f32, f32)]) -> (f32, f32) {
        self.render(Some(aux), None)
    }
}

impl Device for DrumMachine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(info) = params().get(index) else {
            return;
        };
        self.params[index] = info.clamp(value);
        if index == VOLUME {
            self.volume.set_target(db_to_gain(self.params[VOLUME]));
            return;
        }
        let Some((pad, param)) = split_pad_param(index) else {
            self.update_silent();
            return;
        };
        let values = &pad_values(&self.params, pad);
        self.pads[pad] = Pad::new(values);
        match param {
            NOTE => self.update_note_map(),
            ATTACK | DECAY | SUSTAIN | RELEASE => {
                for voice in self.voices.iter_mut().filter(|v| v.pad == pad) {
                    if voice.amp.stage() != Stage::Release {
                        set_envelope(voice, values);
                    }
                }
            }
            LEVEL | PAN => {
                for voice in self.voices.iter_mut().filter(|v| v.pad == pad) {
                    voice.gains = self.pads[pad].gains(voice.offsets.pan);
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
mod tests;
