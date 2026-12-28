//! One voice of Supernova: its state, the values that all voices share, and the next frame.

use sounder_dsp::Adsr;
use sounder_dsp::synth2::insert::{InsertFrame, InsertSide};
use sounder_synths::{Expression, Glide, NoteFrequency};

use crate::filter::{FilterType, VoiceFilter};
use crate::osc::{Osc1, Osc1Settings, Osc1Wave, Osc2, Osc2Wave, SupersawShape};
use crate::table::{Table, TableOsc};
use crate::{INSERTS, PARAM_COUNT, index};

/// The number of frames between two updates of the filter coefficients of a voice.
const FILTER_FRAMES: usize = 8;

/// The frequency change of oscillator 1 at full cross modulation, as a part of its frequency.
const CROSS_GAIN: f32 = 2.0;

/// One voice.
#[derive(Debug, Clone, Copy)]
pub(super) struct Voice {
    pub(super) osc1: Osc1,
    pub(super) osc2: Osc2,
    pub(super) filter: VoiceFilter,
    pub(super) pitch_env: Adsr,
    pub(super) filter_env: Adsr,
    pub(super) amp_env: Adsr,
    pub(super) glide: Glide,
    pub(super) velocity: f32,
    /// The layer: 0 is A, 1 is B.
    pub(super) layer: usize,
    /// The voice index in the allocator of the layer.
    pub(super) slot: usize,
    /// The unison detune in semitones.
    pub(super) detune: f32,
    /// The left and right gains.
    pub(super) pan: (f32, f32),
    /// The time since the note start in seconds (for the LFO 1 fade).
    pub(super) age: f32,
    /// The key of the note.
    pub(super) key: u8,
    /// A random value from -1 to 1 for each note (a source of the Mod kit).
    pub(super) random: f32,
    /// The supersaw shape with the modulation of the Mod kit.
    pub(super) supersaw: SupersawShape,
    /// Tells if the Mod kit must start the modulators of the voice.
    pub(super) kit_start: bool,
    /// Tells if the Mod kit must release the modulators of the voice.
    pub(super) kit_release: bool,
    /// Tells if the voice must set its coefficients in the next frame (after a start).
    pub(super) control_due: bool,
    /// The wavetable oscillator.
    pub(super) table: TableOsc,
    /// The state of the inserts.
    pub(super) inserts: [InsertSide; INSERTS],
    /// The settings of the inserts in the current control block.
    pub(super) insert_frames: [InsertFrame; INSERTS],
    /// Tells if the inserts must clear their state (after a start).
    pub(super) inserts_fresh: bool,
    /// The frequencies of the notes of oscillator 1, oscillator 2 and the wavetable.
    pub(super) frequencies: [NoteFrequency; 3],
    pub(super) active: bool,
}

/// The values that all voices of one slice share.
pub(super) struct VoiceShared<'a> {
    pub(super) block: &'a BlockSettings,
    pub(super) rate: f32,
    pub(super) kit_on: bool,
    /// Tells if the Mod kit moves the supersaw controls.
    pub(super) kit_supersaw: bool,
    pub(super) expression: &'a Expression,
    pub(super) table: Table<'a>,
    /// The base cutoff of the synth (without the Mod kit) in Hz.
    pub(super) base_cutoff: f32,
}

/// The values of one voice that stay the same in one slice.
pub(super) struct VoiceFrame {
    layer_b: bool,
    /// The pitch bend in semitones.
    bend: f32,
    /// The depth of the vibrato of LFO 2 in semitones.
    vibrato: f32,
    /// Half the depth of LFO 2 on the level.
    lfo2_amp: f32,
    /// The pitch of oscillator 2 over oscillator 1 in semitones.
    osc2_offset: f32,
    /// The pitch of the wavetable over oscillator 1 in semitones.
    table_offset: f32,
    cross_gain: f32,
    velocity_gain: f32,
    /// The time of one frame in seconds.
    frame_time: f32,
    /// The settings of oscillator 1. The LFO value changes in each frame.
    osc1: Osc1Settings,
}

impl VoiceFrame {
    /// Make the values of `voice` with the parameter values `v`.
    #[inline]
    pub(super) fn new(voice: &Voice, shared: &VoiceShared<'_>, v: &[f32; PARAM_COUNT]) -> Self {
        let layer_b = voice.layer == 1;
        let block = shared.block;
        let expression = shared.expression;
        Self {
            layer_b,
            bend: expression.bend * v[index::BEND_RANGE],
            vibrato: v[index::LFO2_PITCH] + expression.modulation * v[index::WHEEL_VIBRATO],
            lfo2_amp: v[index::LFO2_AMP] * 0.5,
            osc2_offset: v[index::OSC2_COARSE].round() + v[index::OSC2_FINE] / 100.0,
            table_offset: v[index::TABLE_COARSE].round() + v[index::TABLE_FINE] / 100.0,
            cross_gain: CROSS_GAIN * v[index::CROSS_MOD],
            velocity_gain: 1.0 - v[index::VELOCITY_AMP] * (1.0 - voice.velocity),
            frame_time: 1.0 / shared.rate,
            osc1: Osc1Settings::new(
                if layer_b { block.wave_b } else { block.wave_a },
                v[index::OSC1_CTRL1],
                v[index::OSC1_CTRL2],
                if shared.kit_supersaw {
                    voice.supersaw
                } else {
                    block.supersaw
                },
                shared.rate,
            ),
        }
    }
}

impl Voice {
    /// Give the left and right output of the voice for one frame. `frame`
    /// is the frame in the control block: each [`FILTER_FRAMES`] frame sets
    /// the filter and high-pass coefficients. `fixed` has the values of the slice.
    #[expect(
        clippy::too_many_arguments,
        reason = "the parts of the engine that a voice reads"
    )]
    #[inline]
    pub(super) fn next_frame(
        &mut self,
        shared: &VoiceShared<'_>,
        fixed: &mut VoiceFrame,
        v: &[f32; PARAM_COUNT],
        now: &FrameValues,
        frame: usize,
        lines: &mut [f32],
        length: usize,
    ) -> (f32, f32) {
        let VoiceShared {
            block,
            rate,
            kit_on,
            kit_supersaw,
            expression,
            ..
        } = *shared;
        let voice = self;
        let layer_b = fixed.layer_b;
        let vibrato = now.lfo2 * fixed.vibrato;
        let fade_time = v[index::LFO1_FADE];
        let balance = v[index::BALANCE];
        let lfo2_gain = 1.0 - fixed.lfo2_amp * (1.0 - now.lfo2);
        voice.age += fixed.frame_time;
        let fade = if fade_time > 0.0 {
            (voice.age / fade_time).min(1.0)
        } else {
            1.0
        };
        let pitch_env = voice.pitch_env.next_level() * v[index::PITCH_ENV_DEPTH];
        let filter_level = voice.filter_env.next_level();
        let amp_level = voice.amp_env.next_level();
        let note = voice.glide.next_note()
            + voice.detune
            + if layer_b { block.b_offset } else { 0.0 }
            + fixed.bend
            + vibrato
            + now.lfo1 * fade * v[index::LFO1_PITCH];
        let note1 = note + if block.pitch1 { pitch_env } else { 0.0 };
        let note2 = note + fixed.osc2_offset + if block.pitch2 { pitch_env } else { 0.0 };
        let base1 = voice.frequencies[0].of(note1) / rate;
        let increment2 = (voice.frequencies[1].of(note2) / rate).min(0.45);
        if frame.is_multiple_of(FILTER_FRAMES) || voice.control_due {
            voice.control_due = false;
            let mut octaves = filter_level * v[index::FILTER_ENV_AMOUNT]
                + v[index::KEY_TRACK] * (note - 60.0) / 12.0
                + v[index::VELOCITY_CUTOFF] * (voice.velocity - 1.0)
                + now.lfo1 * fade * v[index::LFO1_CUTOFF]
                + now.lfo2 * v[index::LFO2_CUTOFF]
                + expression.pressure
                + if layer_b { v[index::B_CUTOFF] } else { 0.0 };
            if kit_on {
                // The base cutoff has a ramp: the kit moves it in octaves.
                octaves += (v[index::CUTOFF] / shared.base_cutoff).log2();
            }
            if kit_supersaw {
                voice.supersaw = SupersawShape::new(v[index::OSC1_CTRL1], v[index::OSC1_CTRL2]);
                fixed.osc1.supersaw = voice.supersaw;
            }
            voice
                .filter
                .set(now.cutoff * octaves.exp2(), v[index::RESONANCE], rate);
            voice.osc1.set_high_pass(base1);
        }
        let out2 = voice.osc2.next_sample(block.wave2, increment2);
        let increment1 = (base1 * (1.0 + fixed.cross_gain * out2)).clamp(0.0, 0.45);
        let before = voice.osc1.phase();
        fixed.osc1.lfo = now.lfo1 * fade;
        let out1 = voice.osc1.next_sample(&fixed.osc1, increment1);
        let after = voice.osc1.phase();
        if block.sync && after < before && increment1 > 0.0 {
            // Oscillator 2 starts again where oscillator 1 started its new cycle.
            voice.osc2.sync(after / increment1 * increment2);
        }
        let mut mixed = (1.0 - balance) * out1 + balance * out2 + v[index::RING] * out1 * out2;
        if block.table_on {
            let note = note + fixed.table_offset + if block.pitch1 { pitch_env } else { 0.0 };
            let frequency = voice.frequencies[2].of(note);
            let wave = voice.table.next_sample(shared.table, frequency / rate);
            mixed += voice.table.mix.next_value() * (wave - mixed);
        }
        let mut filtered = voice.filter.process(mixed, block.kind.tap(), block.steep);
        if block.inserts_on {
            let parts = voice.inserts.iter_mut().zip(&voice.insert_frames);
            for ((side, insert), line) in parts.zip(lines.chunks_mut(length)) {
                if insert.is_on() {
                    filtered = side.process(filtered, line, insert);
                }
            }
        }
        let tremolo = 1.0 - v[index::LFO1_AMP] * fade * 0.5 * (1.0 - now.lfo1);
        let layer_gain = if layer_b { block.b_gain } else { 1.0 };
        let out = filtered * amp_level * fixed.velocity_gain * tremolo * lfo2_gain * layer_gain;
        (out * voice.pan.0, out * voice.pan.1)
    }
}

/// The voice settings of one control block.
pub(super) struct BlockSettings {
    pub(super) wave_a: Osc1Wave,
    pub(super) wave_b: Osc1Wave,
    pub(super) wave2: Osc2Wave,
    pub(super) supersaw: SupersawShape,
    pub(super) sync: bool,
    pub(super) kind: FilterType,
    pub(super) steep: bool,
    /// Tells if the pitch envelope moves oscillator 1.
    pub(super) pitch1: bool,
    /// Tells if the pitch envelope moves oscillator 2.
    pub(super) pitch2: bool,
    /// The pitch of layer B over layer A in semitones.
    pub(super) b_offset: f32,
    pub(super) b_gain: f32,
    /// Tells if the wavetable oscillator plays.
    pub(super) table_on: bool,
    /// Tells if an insert has a type.
    pub(super) inserts_on: bool,
}

/// The values of one frame that all voices share.
#[derive(Clone, Copy, Default)]
pub(super) struct FrameValues {
    pub(super) lfo1: f32,
    pub(super) lfo2: f32,
    /// The base cutoff in Hz (the knob or the motion, with a ramp).
    pub(super) cutoff: f32,
}
