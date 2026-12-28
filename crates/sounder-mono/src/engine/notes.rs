//! The notes of Mono: the held keys with their priority, the arpeggiator and the note sequencer.

use sounder_dsp::TransportInfo;

use super::MonoEngine;
use crate::arp::{self, ArpEvent, ArpMode, ArpSettings, Priority};
use crate::index;
use crate::sequencer::{SeqEvent, note_lane};

/// The default key of the sequencer before the first key (C3).
pub(super) const SEQ_KEY: u8 = 48;

impl MonoEngine {
    pub(super) fn arp_on(&self) -> bool {
        ArpMode::from_step(self.values[index::ARP_MODE]) != ArpMode::Off
    }

    fn legato(&self) -> bool {
        self.values[index::LEGATO] >= 0.5
    }

    /// Play `key` on the voice. `retrigger` starts the envelopes again.
    ///
    /// A voice in the release always starts its envelopes again.
    pub(super) fn play(&mut self, key: u8, velocity: f32, retrigger: bool) {
        self.play_with_glide(key, velocity, retrigger, self.values[index::GLIDE]);
    }

    /// Play `key` like [`Self::play`] with a glide of `glide` seconds.
    fn play_with_glide(&mut self, key: u8, velocity: f32, retrigger: bool, glide: f32) {
        if self.active {
            self.glide
                .set_target(f32::from(key), glide, self.sample_rate);
        } else {
            self.glide.jump(f32::from(key));
        }
        if retrigger || !self.gated {
            self.filter_env.gate_on();
            self.amp_env.gate_on();
            self.velocity = velocity;
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            self.random = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            self.kit.start(0);
            self.kit_left = 0;
            self.filter2_left = 0;
        }
        self.key = Some(key);
        self.active = true;
        self.gated = true;
    }

    pub(super) fn release(&mut self) {
        self.filter_env.gate_off();
        self.amp_env.gate_off();
        if self.gated {
            self.kit.release(0);
        }
        self.gated = false;
    }

    /// Play the key that the priority chooses, if it is not the key that plays now.
    pub(super) fn follow_keys(&mut self) {
        let priority = Priority::from_step(self.values[index::PRIORITY]);
        match self.keys.chosen(priority) {
            None => self.release(),
            Some((key, velocity)) => {
                if Some(key) != self.key || !self.gated {
                    let retrigger = !self.legato() || !self.gated;
                    self.play(key, velocity, retrigger);
                }
            }
        }
    }

    pub(super) fn seq_on(&self) -> bool {
        self.values[index::SEQUENCER] >= 0.5
    }

    /// Run one frame of the note sequencer at the transport `now`.
    pub(super) fn run_sequencer(&mut self, now: &TransportInfo) {
        let Some(lane) = note_lane(self.kit.kit()).copied() else {
            return;
        };
        let hold = self.values[index::SEQ_HOLD] >= 0.5 && now.playing;
        if self.keys.is_empty() && !hold {
            if self.sequencer.step().is_some() {
                self.sequencer.restart();
                self.release();
            }
            return;
        }
        let priority = Priority::from_step(self.values[index::PRIORITY]);
        if let Some((key, _)) = self.keys.chosen(priority) {
            self.seq_key = key;
        }
        match self
            .sequencer
            .next_event(&lane, self.seq_key, now, self.sample_rate)
        {
            Some(SeqEvent::Play {
                key,
                velocity,
                accent,
                slide,
            }) => {
                self.accent = if accent {
                    self.values[index::SEQ_ACCENT]
                } else {
                    0.0
                };
                let glide = if slide {
                    self.values[index::SEQ_SLIDE]
                } else {
                    0.0
                };
                self.play_with_glide(key, velocity, !slide, glide);
            }
            Some(SeqEvent::Release) => self.release(),
            None => {}
        }
    }

    pub(super) fn arp_settings(&self) -> ArpSettings {
        let v = &self.values;
        ArpSettings {
            mode: ArpMode::from_step(v[index::ARP_MODE]),
            step_beats: arp::rate_beats(v[index::ARP_RATE]),
            octaves: v[index::ARP_OCTAVES].round() as usize + 1,
            swing: f64::from(v[index::ARP_SWING]) / 100.0,
            gate: f64::from(v[index::ARP_GATE]),
        }
    }

    /// Tell if neither the arpeggiator nor the sequencer can start a note in the next render call.
    pub(super) fn is_idle(&self, arp: &ArpSettings) -> bool {
        if self.seq_on() {
            // Without a key the sequencer waits, if it does not play on in the song.
            self.keys.is_empty()
                && self.values[index::SEQ_HOLD] < 0.5
                && self.sequencer.step().is_none()
        } else {
            arp.mode == ArpMode::Off || self.arp.is_idle(&self.keys)
        }
    }

    /// Run one frame of the arpeggiator at the transport `now`.
    pub(super) fn run_arpeggiator(&mut self, arp: &ArpSettings, now: &TransportInfo) {
        let beats = now.playing.then_some(now.beats);
        let clock = now.tempo / 60.0 / f64::from(self.sample_rate);
        match self.arp.next_event(&self.keys, arp, beats, clock) {
            Some(ArpEvent::Play(key, velocity)) => self.play(key, velocity, true),
            Some(ArpEvent::Release) => self.release(),
            None => {}
        }
    }
}
