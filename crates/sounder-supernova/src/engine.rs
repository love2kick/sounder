//! The sound engine of Supernova: the voices of the two layers, the LFOs, the motion control, the
//! arpeggiator and the effects.

mod control;
mod notes;
mod render;
mod voice;

use sounder_dsp::effects::{chorus, echo};
use sounder_dsp::lfo::{self, Lfo, LfoShape};
use sounder_dsp::silence;
use sounder_dsp::synth2::insert::{self, InsertFrame, InsertSide};
use sounder_dsp::{Adsr, Chorus, Device, Echo, SmoothedValue, TransportInfo};
use sounder_modkit::Kit;
use sounder_synths::arp::{ArpEvent, ArpMode, Arpeggiator, HeldKeys};
use sounder_synths::kit::KitVoices;
use sounder_synths::waves::WaveBanks;
use sounder_synths::{
    Expression, Glide, NoteFrequency, SynthEngine, VoiceAllocator, VoiceMode, db_to_gain,
    set_smoothed,
};

use self::voice::{FrameValues, Voice};
use crate::filter::VoiceFilter;
use crate::motion::MotionMode;
use crate::osc::{Osc1, Osc2, SupersawShape};
use crate::table::TableOsc;
use crate::{EXTRA_STATE, FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, INSERTS, PARAM_COUNT, PARAMS, index};

/// The number of voices.
pub const VOICES: usize = 16;

/// The time of the cutoff and volume ramps in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The number of frames between two updates of the motion control.
const CONTROL_FRAMES: usize = 32;

/// The sound engine of Supernova.
pub struct SupernovaEngine {
    sample_rate: f32,
    /// The parameter values from the host.
    values: [f32; PARAMS.len()],
    /// The parameter values with the motion control on top.
    effective: [f32; PARAMS.len()],
    allocators: [VoiceAllocator<VOICES>; 2],
    voices: [Voice; VOICES],
    keys: HeldKeys,
    arp: Arpeggiator,
    /// The key that the arpeggiator plays now.
    arp_key: Option<u8>,
    lfo1: Lfo,
    lfo2: Lfo,
    chorus: Chorus,
    delay: Echo,
    cutoff: SmoothedValue,
    volume: SmoothedValue,
    expression: Expression,
    /// The data of the two motion sets (see [`crate::motion`]).
    motion: [f32; EXTRA_STATE],
    /// The mode of each motion set in the last control update.
    motion_modes: [MotionMode; 2],
    /// Tells if a recording changed the motion data.
    motion_changed: bool,
    /// The own clock of the motion control in quarter notes, for a stopped transport.
    motion_clock: f64,
    /// The Mod kit of the voices.
    kit: KitVoices<VOICES, PARAM_COUNT>,
    /// The parameter values of each voice with the modulation of the Mod kit.
    voice_values: Box<[[f32; PARAM_COUNT]; VOICES]>,
    /// The last values of LFO 1 and 2.
    lfo_values: [f32; 2],
    /// The release velocity of each key (0 to 1).
    release_velocity: [f32; 128],
    /// The state of the random numbers of the notes.
    seed: u32,
    /// The band-limited user tables of the state (see [`crate::table`]).
    banks: WaveBanks,
    /// The delay lines of the inserts: [`INSERTS`] lines for each voice.
    insert_lines: Box<[f32]>,
    /// The length of one insert line.
    line_length: usize,
    /// The longest slice of the voice loop in frames: [`CONTROL_FRAMES`]. A
    /// test sets 1 to get the order of a frame loop.
    slice_frames: usize,
}

impl SupernovaEngine {
    /// Make the engine for a sample rate in Hz with the default values.
    pub fn new(sample_rate: f32) -> Self {
        let values = PARAMS.map(|p| p.default as f32);
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let envelope = Adsr::new(sample_rate, 0.01, 0.3, 1.0, 0.3);
        let voice = |n: u32| Voice {
            osc1: Osc1::new(0x5eed_0000 + n),
            osc2: Osc2::new(0x0b0e_0000 + n),
            filter: VoiceFilter::default(),
            pitch_env: envelope,
            filter_env: envelope,
            amp_env: envelope,
            glide: Glide::new(60.0),
            velocity: 0.0,
            layer: 0,
            slot: 0,
            detune: 0.0,
            pan: (1.0, 1.0),
            age: 0.0,
            key: 0,
            random: 0.0,
            supersaw: SupersawShape::new(0.5, 0.6),
            kit_start: false,
            kit_release: false,
            control_due: true,
            table: TableOsc::new(0x7ab1_0000 + n),
            inserts: [InsertSide::default(); INSERTS],
            insert_frames: [InsertFrame::default(); INSERTS],
            inserts_fresh: true,
            frequencies: [NoteFrequency::default(); 3],
            active: false,
        };
        // The audio thread reads the built-in tables: make them here.
        sounder_dsp::wavetable::tables();
        let line_length = insert::line_length(sample_rate);
        let mut chorus_params = sounder_dsp::param::defaults(&chorus::PARAMS);
        chorus_params[chorus::MIX] = 0.0;
        let mut delay_params = sounder_dsp::param::defaults(&echo::PARAMS);
        delay_params[echo::MIX] = 0.0;
        let mut engine = Self {
            sample_rate,
            values,
            effective: values,
            allocators: [
                VoiceAllocator::new(VoiceMode::Poly, 1),
                VoiceAllocator::new(VoiceMode::Poly, 1),
            ],
            voices: std::array::from_fn(|n| voice(n as u32)),
            keys: HeldKeys::default(),
            arp: Arpeggiator::default(),
            arp_key: None,
            lfo1: Lfo::new(0.0, 0x5a_0001),
            lfo2: Lfo::new(0.0, 0x5a_0002),
            chorus: Chorus::new(sample_rate, &chorus_params),
            delay: Echo::new(sample_rate, &delay_params),
            cutoff: SmoothedValue::new(values[index::CUTOFF], ramp),
            volume: SmoothedValue::new(db_to_gain(values[index::VOLUME]), ramp),
            expression: Expression::default(),
            motion: [0.0; EXTRA_STATE],
            motion_modes: [MotionMode::Off; 2],
            motion_changed: false,
            motion_clock: 0.0,
            kit: KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE),
            voice_values: Box::new([values; VOICES]),
            lfo_values: [0.0; 2],
            release_velocity: [0.5; 128],
            seed: 0x5eed_1234,
            banks: WaveBanks::default(),
            insert_lines: vec![0.0; VOICES * INSERTS * line_length].into_boxed_slice(),
            line_length,
            slice_frames: CONTROL_FRAMES,
        };
        engine.update_envelopes();
        engine.configure_voices();
        for index in [
            index::CHORUS_TYPE,
            index::CHORUS_RATE,
            index::CHORUS_DEPTH,
            index::DELAY_SYNC,
            index::DELAY_TIME,
            index::DELAY_FEEDBACK,
        ] {
            engine.update_effect(index, values[index]);
        }
        engine
    }

    /// Give the number of voices that play or release a note.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    /// Give the number of active voices of layer A and of layer B.
    pub fn active_layers(&self) -> [usize; 2] {
        let mut count = [0; 2];
        for voice in self.voices.iter().filter(|v| v.active) {
            count[voice.layer] += 1;
        }
        count
    }

    /// The key that the arpeggiator plays now.
    pub fn arp_key(&self) -> Option<u8> {
        self.arp_key
    }

    /// The value of the parameter at `index` with the motion control on top, from the last control update.
    pub fn effective(&self, index: usize) -> f32 {
        self.effective.get(index).copied().unwrap_or(0.0)
    }

    /// Tell if no voice makes sound: a value change needs no ramp then.
    fn silent(&self) -> bool {
        self.voices.iter().all(|v| !v.active)
    }

    /// Tell if no voice sounds and the arpeggiator cannot start one.
    fn is_idle(&self) -> bool {
        silence::skips() && self.silent() && (!self.arp_on() || self.arp.is_idle(&self.keys))
    }

    fn arp_on(&self) -> bool {
        ArpMode::from_step(self.values[index::ARP_MODE]) != ArpMode::Off
    }

    fn update_envelopes(&mut self) {
        let v = &self.values;
        let pitch = (v[index::PITCH_ENV_ATTACK], v[index::PITCH_ENV_DECAY]);
        let filter = [
            v[index::FILTER_ATTACK],
            v[index::FILTER_DECAY],
            v[index::FILTER_SUSTAIN],
            v[index::FILTER_RELEASE],
        ];
        let amp = [
            v[index::AMP_ATTACK],
            v[index::AMP_DECAY],
            v[index::AMP_SUSTAIN],
            v[index::AMP_RELEASE],
        ];
        for voice in &mut self.voices {
            // The pitch envelope goes up and back to 0: no sustain, the release is the decay.
            voice.pitch_env.set(pitch.0, pitch.1, 0.0, pitch.1);
            voice
                .filter_env
                .set(filter[0], filter[1], filter[2], filter[3]);
            voice.amp_env.set(amp[0], amp[1], amp[2], amp[3]);
        }
    }

    /// Give a changed effect parameter to the chorus or the delay.
    fn update_effect(&mut self, index: usize, value: f32) {
        match index {
            index::CHORUS_TYPE => {
                let flanger = value >= 0.5;
                self.chorus
                    .set_param(chorus::DELAY, if flanger { 0.005 } else { 0.012 });
                self.chorus
                    .set_param(chorus::FEEDBACK, if flanger { 0.6 } else { 0.0 });
            }
            index::CHORUS_RATE => self.chorus.set_param(chorus::RATE, value),
            index::CHORUS_DEPTH => self.chorus.set_param(chorus::DEPTH, value),
            index::CHORUS_MIX => self.chorus.set_param(chorus::MIX, value),
            index::DELAY_SYNC => self.delay.set_param(echo::SYNC, value),
            index::DELAY_TIME => self.delay.set_param(echo::TIME, value),
            index::DELAY_FEEDBACK => self.delay.set_param(echo::FEEDBACK, value),
            index::DELAY_MIX => self.delay.set_param(echo::MIX, value),
            _ => {}
        }
    }
}

impl SynthEngine for SupernovaEngine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        let changed = *slot != value;
        *slot = value;
        match index {
            index::VOLUME => {
                let silent = self.silent();
                set_smoothed(&mut self.volume, db_to_gain(value), silent);
            }
            index::PITCH_ENV_ATTACK | index::PITCH_ENV_DECAY => self.update_envelopes(),
            index::FILTER_ATTACK..=index::AMP_RELEASE => self.update_envelopes(),
            index::VOICE_MODE | index::VOICES | index::UNISON | index::TONE_MODE if changed => {
                self.configure_voices();
            }
            index::ARP_MODE if changed => self.switch_arp(),
            index::CHORUS_TYPE..=index::DELAY_MIX => self.update_effect(index, value),
            _ => {}
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        let first = self.keys.is_empty();
        self.keys.press(key, velocity);
        if self.arp_on() {
            if first {
                self.arp.restart();
            }
        } else {
            self.start_note(key, velocity);
        }
    }

    fn note_off(&mut self, key: u8) {
        self.keys.release(key);
        if !self.arp_on() {
            self.stop_note(key);
        }
    }

    fn set_release_velocity(&mut self, key: u8, velocity: f32) {
        self.release_velocity[usize::from(key & 127)] = velocity;
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        self.kit.swap(kit);
        let values = self.effective;
        self.voice_values.fill(values);
    }

    fn swap_waves(&mut self, banks: &mut WaveBanks) {
        std::mem::swap(&mut self.banks, banks);
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        let rate = self.sample_rate;
        let mut start = 0;
        while start < left.len() {
            let end = (start + CONTROL_FRAMES).min(left.len());
            let block = transport.advanced(start as u32);
            self.update_motion(&block, end - start);
            self.update_kit(&block, end - start);
            self.delay.set_tempo(block.tempo);
            if self.is_idle() {
                self.render_idle(
                    &mut left[start..end],
                    &mut right[start..end],
                    start,
                    transport,
                );
                start = end;
                continue;
            }
            let v = self.effective;
            let settings = self.block_settings();
            self.update_voice_parts(&settings, end - start);
            let arp = self.arp_settings();
            let shape1 = LfoShape::from_step(v[index::LFO1_SHAPE]);
            let sync1 = lfo::sync_beats(v[index::LFO1_SYNC]);
            let sync2 = lfo::sync_beats(v[index::LFO2_SYNC]);
            let chorus_on = v[index::CHORUS_MIX] > 0.0;
            let delay_on = v[index::DELAY_MIX] > 0.0;
            let frames = end - start;
            let mut now = [FrameValues::default(); CONTROL_FRAMES];
            let mut gains = [0.0; CONTROL_FRAMES];
            let mut sums = [(0.0, 0.0); CONTROL_FRAMES];
            // The voices render the slices between the notes of the arpeggiator.
            let mut first = 0;
            for frame in 0..frames {
                let time = transport.advanced((start + frame) as u32);
                if arp.mode != ArpMode::Off {
                    let beats = time.playing.then_some(time.beats);
                    let clock = time.tempo / 60.0 / f64::from(rate);
                    if let Some(event) = self.arp.next_event(&self.keys, &arp, beats, clock) {
                        self.render_voices(&settings, &now, first..frame, &mut sums);
                        first = frame;
                        match event {
                            ArpEvent::Play(key, velocity) => {
                                self.release_arp_note();
                                self.start_note(key, velocity);
                                self.arp_key = Some(key);
                            }
                            ArpEvent::Release => self.release_arp_note(),
                        }
                    }
                }
                now[frame] = FrameValues {
                    lfo1: self
                        .lfo1
                        .next_value(shape1, v[index::LFO1_RATE], sync1, &time, rate),
                    lfo2: self.lfo2.next_value(
                        LfoShape::Sine,
                        v[index::LFO2_RATE],
                        sync2,
                        &time,
                        rate,
                    ),
                    cutoff: self.cutoff.next_value(),
                };
                self.lfo_values = [now[frame].lfo1, now[frame].lfo2];
                gains[frame] = self.volume.next_value();
            }
            self.render_voices(&settings, &now, first..frames, &mut sums);
            for (frame, ((sum_l, sum_r), gain)) in
                sums.into_iter().zip(gains).take(frames).enumerate()
            {
                let mut out = (sum_l * gain, sum_r * gain);
                if chorus_on {
                    out = self.chorus.process(out.0, out.1);
                }
                if delay_on {
                    out = self.delay.process(out.0, out.1);
                }
                left[start + frame] = out.0;
                right[start + frame] = out.1;
            }
            start = end;
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.pitch_env.kill();
            voice.filter_env.kill();
            voice.amp_env.kill();
            voice.filter.reset();
            voice.active = false;
        }
        for allocator in &mut self.allocators {
            allocator.clear();
        }
        self.keys.clear();
        self.arp.restart();
        self.arp_key = None;
        self.chorus.reset();
        self.delay.reset();
    }

    fn extra_state(&self) -> &[f32] {
        &self.motion
    }

    fn load_extra_state(&mut self, values: &[f32]) {
        for (slot, value) in self.motion.iter_mut().zip(values) {
            *slot = *value;
        }
    }

    fn take_extra_state_change(&mut self) -> bool {
        std::mem::take(&mut self.motion_changed)
    }
}

#[cfg(test)]
mod tests;
