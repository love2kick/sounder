//! The control blocks of Supernova: the motion control, the Mod kit and the settings that the
//! voices read in the next frames.

use sounder_dsp::TransportInfo;
use sounder_dsp::synth2::INSERT_TYPE;
use sounder_dsp::synth2::insert::InsertKind;
use sounder_modkit::{Source, SourceValues};
use sounder_synths::{db_to_gain, set_smoothed};

use super::voice::BlockSettings;
use super::{SupernovaEngine, VOICES};
use crate::filter::FilterType;
use crate::osc::{Osc1Wave, Osc2Wave, SupersawShape};
use crate::{INSERTS, PARAMS, index};

impl SupernovaEngine {
    /// Update the motion control for the next `frames` frames: record, or put the recording on top of the values.
    pub(super) fn update_motion(&mut self, transport: &TransportInfo, frames: usize) {
        self.effective = self.values;
        self.motion
            .update(&self.values, &mut self.effective, transport);
        if !transport.playing {
            let rate = f64::from(self.sample_rate);
            self.motion
                .advance(frames as f64 * transport.tempo / 60.0 / rate);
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
        let length = self.insert_lines.length();
        let Self {
            voices,
            voice_values,
            effective,
            insert_lines,
            ..
        } = self;
        let lines = insert_lines.voices();
        for ((n, voice), lines) in voices.iter_mut().enumerate().zip(lines) {
            if !voice.active {
                continue;
            }
            let v = if kit_on {
                &voice_values[n]
            } else {
                &*effective
            };
            if block.table_on {
                voice.set_table(v, frames as u32);
            }
            if block.inserts_on {
                voice.set_inserts(v, lines, length, rate);
            }
        }
    }
}
