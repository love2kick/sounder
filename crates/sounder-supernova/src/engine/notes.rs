//! The notes of Supernova: the layers and their voices, the voice mode and the arpeggiator.

use std::f32::consts::FRAC_PI_4;

use sounder_dsp::TransportInfo;
use sounder_synths::arp::{self, ArpEvent, ArpMode, ArpSettings};
use sounder_synths::{VoiceAction, VoiceMode};

use super::voice::Voice;
use super::{SupernovaEngine, VOICES};
use crate::{PARAMS, index};

/// The first voice of layer B in the dual and split modes.
const LAYER_B_VOICE: usize = VOICES / 2;

/// The tone mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToneMode {
    Single,
    Dual,
    Split,
}

impl ToneMode {
    fn from_step(step: f32) -> Self {
        match step.round() as i32 {
            1 => Self::Dual,
            2 => Self::Split,
            _ => Self::Single,
        }
    }
}

impl SupernovaEngine {
    fn tone_mode(&self) -> ToneMode {
        ToneMode::from_step(self.values[index::TONE_MODE])
    }

    /// Release all voices and set the voice mode, the unison and the voice
    /// limit of both layers. The held keys start again in the new mode.
    pub(super) fn configure_voices(&mut self) {
        let v = self.values;
        let mode = VoiceMode::from_step(v[index::VOICE_MODE]);
        let unison = v[index::UNISON].round() as usize + 1;
        let voices = 4 * (v[index::VOICES].round() as usize + 1);
        let limit = if self.tone_mode() == ToneMode::Single {
            voices
        } else {
            (voices / 2).min(LAYER_B_VOICE)
        };
        self.release_arp_note();
        let Self {
            allocators, voices, ..
        } = self;
        for (layer, allocator) in allocators.iter_mut().enumerate() {
            let mut release = |action| {
                if let VoiceAction::Release { voice } = action {
                    release_slot(voices, layer, voice);
                }
            };
            allocator.release_all(&mut release);
            allocator.set_voice_limit(limit, &mut release);
            allocator.configure(mode, unison, &mut release);
        }
        // The host can send the start values of a plugin after the first
        // notes (D98). A held note must not go silent at a mode change.
        if !self.arp_on() {
            let keys = self.keys;
            for &(key, velocity) in keys.in_order() {
                self.start_note(key, velocity);
            }
        }
    }

    /// Start a note on the layers that the tone mode chooses.
    pub(super) fn start_note(&mut self, key: u8, velocity: f32) {
        let layers: &[usize] = match self.tone_mode() {
            ToneMode::Single => &[0],
            ToneMode::Dual => &[0, 1],
            ToneMode::Split if f32::from(key) < self.values[index::SPLIT_KEY].round() => &[1],
            ToneMode::Split => &[0],
        };
        let layered = self.tone_mode() != ToneMode::Single;
        let Self {
            allocators,
            voices,
            effective,
            sample_rate,
            seed,
            ..
        } = self;
        for &layer in layers {
            let unison = allocators[layer].unison();
            allocators[layer].note_on(key, velocity, &mut |action| {
                let start = StartContext {
                    layer,
                    layered,
                    unison,
                    values: effective,
                    sample_rate: *sample_rate,
                };
                apply(voices, action, &start, seed);
            });
        }
    }

    /// End a note on both layers.
    pub(super) fn stop_note(&mut self, key: u8) {
        let Self {
            allocators, voices, ..
        } = self;
        for (layer, allocator) in allocators.iter_mut().enumerate() {
            allocator.note_off(key, &mut |action| {
                if let VoiceAction::Release { voice } = action {
                    release_slot(voices, layer, voice);
                }
            });
        }
    }

    pub(super) fn release_arp_note(&mut self) {
        if let Some(key) = self.arp_key.take() {
            self.stop_note(key);
        }
    }

    /// Change from the arpeggiator to the keys or back: the notes of both must not mix.
    pub(super) fn switch_arp(&mut self) {
        self.release_arp_note();
        self.arp.restart();
        let keys = self.keys;
        for &(key, velocity) in keys.in_order() {
            if self.arp_on() {
                self.stop_note(key);
            } else {
                self.start_note(key, velocity);
            }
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

    /// Give the event of the arpeggiator for one frame. `time` is the transport at the frame.
    pub(super) fn next_arp_event(
        &mut self,
        arp: &ArpSettings,
        time: &TransportInfo,
    ) -> Option<ArpEvent> {
        let beats = time.playing.then_some(time.beats);
        let clock = time.tempo / 60.0 / f64::from(self.sample_rate);
        self.arp.next_event(&self.keys, arp, beats, clock)
    }

    /// Start or end the note of the arpeggiator.
    pub(super) fn play_arp_event(&mut self, event: ArpEvent) {
        self.release_arp_note();
        if let ArpEvent::Play(key, velocity) = event {
            self.start_note(key, velocity);
            self.arp_key = Some(key);
        }
    }
}

/// The settings for the voice starts of one layer.
struct StartContext<'a> {
    layer: usize,
    /// Tells if the tone mode is dual or split: the layers use separate voices.
    layered: bool,
    unison: usize,
    values: &'a [f32; PARAMS.len()],
    sample_rate: f32,
}

/// Give the voice index of slot `slot` of a layer.
fn voice_index(layer: usize, slot: usize) -> usize {
    (if layer == 1 { LAYER_B_VOICE } else { 0 } + slot).min(VOICES - 1)
}

/// Start the release of the voice in slot `slot` of a layer.
fn release_slot(voices: &mut [Voice; VOICES], layer: usize, slot: usize) {
    let voice = &mut voices[voice_index(layer, slot)];
    voice.pitch_env.gate_off();
    voice.filter_env.gate_off();
    voice.amp_env.gate_off();
    voice.kit_release = true;
}

/// The note of a voice start.
struct NoteStart {
    /// The voice index in the allocator of the layer.
    slot: usize,
    key: u8,
    velocity: f32,
    /// Tells if the envelopes start again.
    retrigger: bool,
}

/// Do one voice action.
fn apply(voices: &mut [Voice; VOICES], action: VoiceAction, start: &StartContext, seed: &mut u32) {
    match action {
        VoiceAction::Start {
            voice: slot,
            key,
            velocity,
            retrigger,
            unison: position,
        } => {
            let note = NoteStart {
                slot,
                key,
                velocity,
                retrigger,
            };
            let voice = &mut voices[voice_index(start.layer, slot)];
            place_voice(voice, position, start);
            start_voice(voice, &note, start, seed);
        }
        VoiceAction::Release { voice } => release_slot(voices, start.layer, voice),
    }
}

/// Set the detune and the pan of `voice`, the unison voice `position` (from 0) of its note.
fn place_voice(voice: &mut Voice, position: usize, start: &StartContext) {
    let values = start.values;
    // The unison voices spread from -1 to 1 in pitch and in the stereo field.
    let spread = if start.unison > 1 {
        2.0 * position as f32 / (start.unison - 1) as f32 - 1.0
    } else {
        0.0
    };
    voice.detune = spread * values[index::UNISON_DETUNE] / 100.0;
    let side = if !start.layered {
        0.0
    } else if start.layer == 1 {
        1.0
    } else {
        -1.0
    };
    let position = (0.5 * spread + side * values[index::LAYER_SPREAD]).clamp(-1.0, 1.0);
    let angle = (0.5 * position + 1.0) * FRAC_PI_4;
    voice.pan = (
        angle.cos() * std::f32::consts::SQRT_2,
        angle.sin() * std::f32::consts::SQRT_2,
    );
}

/// Start `note` on `voice`. A voice that sounds glides to the key.
fn start_voice(voice: &mut Voice, note: &NoteStart, start: &StartContext, seed: &mut u32) {
    let key = f32::from(note.key);
    if voice.active {
        voice
            .glide
            .set_target(key, start.values[index::GLIDE], start.sample_rate);
    } else {
        voice.glide.jump(key);
        voice.osc1.start();
        voice.osc2.start();
        voice.filter.reset();
        voice.table.start();
        voice.inserts_fresh = true;
    }
    voice.layer = start.layer;
    voice.slot = note.slot;
    voice.control_due = true;
    voice.velocity = note.velocity;
    voice.key = note.key;
    if note.retrigger || !voice.active {
        voice.pitch_env.gate_on();
        voice.filter_env.gate_on();
        voice.amp_env.gate_on();
        voice.age = 0.0;
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        voice.random = (*seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
        voice.kit_start = true;
        voice.kit_release = false;
    }
    voice.active = true;
}
