//! The control blocks of Supernova: the motion control, the Mod kit and the settings that the
//! voices read in the next frames.

use sounder_dsp::TransportInfo;
use sounder_dsp::synth2::insert::{InsertFrame, InsertKind, InsertSide, InsertValues};
use sounder_dsp::synth2::{
    INSERT_AMOUNT, INSERT_FEEDBACK, INSERT_FREQ, INSERT_KEY, INSERT_MIX, INSERT_TYPE,
};
use sounder_modkit::{Source, SourceValues};
use sounder_synths::{db_to_gain, set_smoothed};

use super::voice::BlockSettings;
use super::{SupernovaEngine, VOICES};
use crate::filter::FilterType;
use crate::motion::{self, MotionMode};
use crate::osc::{Osc1Wave, Osc2Wave, SupersawShape};
use crate::table::Unison;
use crate::{INSERTS, MOTION_TARGETS, PARAMS, index};

impl SupernovaEngine {
    /// Update the motion control for the next `frames` frames: record, or put the recording on top of the values.
    pub(super) fn update_motion(&mut self, transport: &TransportInfo, frames: usize) {
        self.effective = self.values;
        let beats = if transport.playing {
            transport.beats
        } else {
            self.motion_clock
        };
        let sets = [
            (
                index::MOTION1_TARGET,
                index::MOTION1_MODE,
                index::MOTION1_LENGTH,
            ),
            (
                index::MOTION2_TARGET,
                index::MOTION2_MODE,
                index::MOTION2_LENGTH,
            ),
        ];
        for (set, (target, mode, length)) in sets.into_iter().enumerate() {
            let mode = MotionMode::from_step(self.values[mode]);
            let target = MOTION_TARGETS[(self.values[target].round() as usize).min(7)];
            let length = motion::loop_beats(self.values[length], transport.bar_beats());
            let spec = &PARAMS[target];
            let (min, range) = (spec.min as f32, (spec.max - spec.min) as f32);
            let data = &mut self.motion[set * motion::SET_LEN..(set + 1) * motion::SET_LEN];
            match mode {
                MotionMode::Record => {
                    let value = (self.values[target] - min) / range;
                    if self.motion_modes[set] != MotionMode::Record {
                        motion::start_recording(data, value);
                    }
                    motion::record(data, beats, length, value);
                    self.motion_changed = true;
                }
                MotionMode::Play => {
                    if let Some(value) = motion::play(data, beats, length) {
                        self.effective[target] = min + value * range;
                    }
                }
                MotionMode::Off => {}
            }
            self.motion_modes[set] = mode;
        }
        if !transport.playing {
            self.motion_clock +=
                frames as f64 * transport.tempo / 60.0 / f64::from(self.sample_rate);
        }
        let cutoff = self.effective[index::CUTOFF];
        if self.cutoff.target() != cutoff {
            let silent = self.silent();
            set_smoothed(&mut self.cutoff, cutoff, silent);
        }
    }

    /// Run the Mod kit for the active voices for the next `frames` frames:
    /// the modulated parameter values of each voice.
    pub(super) fn update_kit(&mut self, transport: &TransportInfo, frames: usize) {
        let seconds = frames as f32 / self.sample_rate;
        let Self {
            kit,
            voices,
            voice_values,
            effective,
            expression,
            lfo_values,
            release_velocity,
            ..
        } = self;
        for (n, voice) in voices.iter_mut().enumerate() {
            if std::mem::take(&mut voice.kit_start) {
                kit.start(n);
            }
            if std::mem::take(&mut voice.kit_release) {
                kit.release(n);
            }
            if !voice.active || !kit.is_on() {
                continue;
            }
            kit.run(n, transport, seconds, |sources: &mut SourceValues| {
                let mut set = |source: Source, value: f32| sources[source.index()] = value;
                set(Source::Lfo(0), lfo_values[0]);
                set(Source::Lfo(1), lfo_values[1]);
                set(Source::Env(0), voice.amp_env.level());
                set(Source::Env(1), voice.filter_env.level());
                set(Source::Env(2), voice.pitch_env.level());
                set(Source::Velocity, voice.velocity);
                set(
                    Source::ReleaseVelocity,
                    release_velocity[usize::from(voice.key)],
                );
                set(Source::Key, (f32::from(voice.key) - 64.0) / 64.0);
                set(Source::ModWheel, expression.modulation);
                set(Source::PitchBend, expression.bend);
                set(Source::Aftertouch, expression.pressure);
                set(Source::NotePressure, expression.pressure);
                set(Source::Random, voice.random);
                set(Source::Voice, n as f32 / VOICES as f32);
            });
            kit.values(n, &PARAMS, effective, &mut voice_values[n]);
        }
    }

    /// Give the voice settings of the current control block.
    pub(super) fn block_settings(&self) -> BlockSettings {
        let v = &self.effective;
        let pitch_target = v[index::PITCH_ENV_TARGET].round() as i32;
        BlockSettings {
            wave_a: Osc1Wave::from_step(v[index::OSC1_WAVE]),
            wave_b: Osc1Wave::from_step(v[index::B_OSC1_WAVE]),
            wave2: Osc2Wave::from_step(v[index::OSC2_WAVE]),
            supersaw: SupersawShape::new(v[index::OSC1_CTRL1], v[index::OSC1_CTRL2]),
            sync: v[index::OSC2_SYNC] >= 0.5,
            kind: FilterType::from_step(v[index::FILTER_TYPE]),
            steep: v[index::FILTER_SLOPE] >= 0.5,
            pitch1: pitch_target != 2,
            pitch2: pitch_target != 1,
            b_offset: v[index::B_TRANSPOSE].round() + v[index::B_DETUNE] / 100.0,
            b_gain: db_to_gain(v[index::B_LEVEL]),
            table_on: v[index::TABLE_MIX] > 0.0 || self.kit.modulates(index::TABLE_MIX),
            inserts_on: (0..INSERTS).any(|n| {
                InsertKind::from_step(v[index::insert(n, INSERT_TYPE)]) != InsertKind::Off
            }),
        }
    }

    /// Set the wavetable oscillator and the inserts of each active voice for
    /// the next `frames` frames.
    pub(super) fn update_voice_parts(&mut self, block: &BlockSettings, frames: usize) {
        if !block.table_on && !block.inserts_on {
            return;
        }
        let kit_on = self.kit.is_on();
        let rate = self.sample_rate;
        let length = self.line_length;
        let Self {
            voices,
            voice_values,
            effective,
            insert_lines,
            ..
        } = self;
        for ((n, voice), lines) in voices
            .iter_mut()
            .enumerate()
            .zip(insert_lines.chunks_mut(INSERTS * length))
        {
            if !voice.active {
                continue;
            }
            let v = if kit_on {
                &voice_values[n]
            } else {
                &*effective
            };
            if block.table_on {
                let copies = v[index::TABLE_UNISON].round() as usize + 1;
                voice.table.unison =
                    Unison::new(copies, v[index::TABLE_DETUNE], v[index::TABLE_BLEND]);
                voice.table.set_targets(
                    v[index::TABLE_POSITION],
                    v[index::TABLE_MIX],
                    frames as u32,
                );
            }
            if block.inserts_on {
                let fresh = std::mem::take(&mut voice.inserts_fresh);
                let key = f32::from(voice.key) - 60.0;
                let parts = voice.insert_frames.iter_mut().zip(&mut voice.inserts);
                for (k, ((frame, side), line)) in parts.zip(lines.chunks_mut(length)).enumerate() {
                    let at = |offset: usize| v[index::insert(k, offset)];
                    let plain_hz = at(INSERT_FREQ);
                    let kind = InsertKind::from_step(at(INSERT_TYPE));
                    let values = InsertValues {
                        kind,
                        amount: at(INSERT_AMOUNT),
                        hz: plain_hz * (at(INSERT_KEY) * key / 12.0).exp2(),
                        plain_hz,
                        feedback: at(INSERT_FEEDBACK),
                        mix: at(INSERT_MIX),
                    };
                    *frame = InsertFrame::new(&values, rate);
                    if fresh {
                        *side = InsertSide::default();
                        if kind.uses_line() {
                            line.fill(0.0);
                        }
                    }
                }
            }
        }
    }
}
