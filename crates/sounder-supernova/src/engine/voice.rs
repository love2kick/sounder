//! One voice of Supernova: its state, the values that all voices share, and the next frame.

use sounder_dsp::Adsr;
use sounder_dsp::synth2::insert::{InsertFrame, InsertKind, InsertSide, InsertValues};
use sounder_dsp::synth2::{
    INSERT_AMOUNT, INSERT_FEEDBACK, INSERT_FREQ, INSERT_KEY, INSERT_MIX, INSERT_TYPE,
};
use sounder_synths::{Expression, Glide, NoteFrequency};

use crate::filter::{FilterType, VoiceFilter};
use crate::osc::{Osc1, Osc1Settings, Osc1Wave, Osc2, Osc2Wave, SupersawShape};
use crate::table::{Table, TableOsc, Unison};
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
    /// The length of the delay line of one insert.
    pub(super) line_length: usize,
    /// The base cutoff of the synth (without the Mod kit) in Hz.
    pub(super) base_cutoff: f32,
}

/// The values of one voice that stay the same in one slice.
pub(super) struct VoiceFrame<'a> {
    /// The parameter values of the voice.
    values: &'a [f32; PARAM_COUNT],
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

impl<'a> VoiceFrame<'a> {
    /// Make the values of `voice` with the parameter values `v`.
    pub(super) fn new(voice: &Voice, shared: &VoiceShared<'_>, v: &'a [f32; PARAM_COUNT]) -> Self {
        let layer_b = voice.layer == 1;
        let block = shared.block;
        let expression = shared.expression;
        Self {
            values: v,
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

/// The levels and the pitch of a voice in one frame.
struct VoiceLevels {
    /// The fade of LFO 1 after the note start, from 0 to 1.
    fade: f32,
    /// The pitch envelope in semitones.
    pitch: f32,
    /// The level of the filter envelope.
    filter: f32,
    /// The level of the amplifier envelope.
    amp: f32,
    /// The note with the detune, the bend and the LFOs, without the pitch envelope.
    note: f32,
}

impl Voice {
    /// Make voice `number` (from 0) in the silent state. `envelope` is the start of its envelopes.
    pub(super) fn new(number: u32, envelope: Adsr) -> Self {
        Self {
            osc1: Osc1::new(0x5eed_0000 + number),
            osc2: Osc2::new(0x0b0e_0000 + number),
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
            table: TableOsc::new(0x7ab1_0000 + number),
            inserts: [InsertSide::default(); INSERTS],
            insert_frames: [InsertFrame::default(); INSERTS],
            inserts_fresh: true,
            frequencies: [NoteFrequency::default(); 3],
            active: false,
        }
    }

    /// Set the wavetable oscillator for the next `frames` frames.
    pub(super) fn set_table(&mut self, v: &[f32; PARAM_COUNT], frames: u32) {
        let copies = v[index::TABLE_UNISON].round() as usize + 1;
        self.table.unison = Unison::new(copies, v[index::TABLE_DETUNE], v[index::TABLE_BLEND]);
        self.table
            .set_targets(v[index::TABLE_POSITION], v[index::TABLE_MIX], frames);
    }

    /// Set the inserts for the next control block. `lines` has the delay lines of the voice, each
    /// with `length` samples: after a voice start they are cleared.
    pub(super) fn set_inserts(
        &mut self,
        v: &[f32; PARAM_COUNT],
        lines: &mut [f32],
        length: usize,
        rate: f32,
    ) {
        let fresh = std::mem::take(&mut self.inserts_fresh);
        let key = f32::from(self.key) - 60.0;
        let parts = self.insert_frames.iter_mut().zip(&mut self.inserts);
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

    /// Give the left and right output of the voice for one frame. `frame`
    /// is the frame in the control block: each [`FILTER_FRAMES`] frame sets
    /// the filter and high-pass coefficients. `fixed` has the values of the
    /// slice, `lines` the delay lines of the inserts.
    #[inline]
    pub(super) fn next_frame(
        &mut self,
        shared: &VoiceShared<'_>,
        fixed: &mut VoiceFrame<'_>,
        now: &FrameValues,
        frame: usize,
        lines: &mut [f32],
    ) -> (f32, f32) {
        let block = shared.block;
        let v = fixed.values;
        let levels = self.next_levels(block, fixed, now);
        let base1 = self.frequencies[0]
            .of(levels.note + if block.pitch1 { levels.pitch } else { 0.0 })
            / shared.rate;
        if frame.is_multiple_of(FILTER_FRAMES) || self.control_due {
            self.control_due = false;
            self.set_coefficients(shared, fixed, now, &levels);
            self.osc1.set_high_pass(base1);
        }
        fixed.osc1.lfo = now.lfo1 * levels.fade;
        let mixed = self.mix_oscillators(shared, fixed, &levels, base1);
        let mut filtered = self.filter.process(mixed, block.kind.tap(), block.steep);
        if block.inserts_on {
            let parts = self.inserts.iter_mut().zip(&self.insert_frames);
            for ((side, insert), line) in parts.zip(lines.chunks_mut(shared.line_length)) {
                if insert.is_on() {
                    filtered = side.process(filtered, line, insert);
                }
            }
        }
        let tremolo = 1.0 - v[index::LFO1_AMP] * levels.fade * 0.5 * (1.0 - now.lfo1);
        let lfo2_gain = 1.0 - fixed.lfo2_amp * (1.0 - now.lfo2);
        let layer_gain = if fixed.layer_b { block.b_gain } else { 1.0 };
        let out = filtered * levels.amp * fixed.velocity_gain * tremolo * lfo2_gain * layer_gain;
        (out * self.pan.0, out * self.pan.1)
    }

    /// Move the envelopes and the glide by one frame and give the levels and the note.
    #[inline]
    fn next_levels(
        &mut self,
        block: &BlockSettings,
        fixed: &VoiceFrame<'_>,
        now: &FrameValues,
    ) -> VoiceLevels {
        let v = fixed.values;
        self.age += fixed.frame_time;
        let fade_time = v[index::LFO1_FADE];
        let fade = if fade_time > 0.0 {
            (self.age / fade_time).min(1.0)
        } else {
            1.0
        };
        VoiceLevels {
            fade,
            pitch: self.pitch_env.next_level() * v[index::PITCH_ENV_DEPTH],
            filter: self.filter_env.next_level(),
            amp: self.amp_env.next_level(),
            note: self.glide.next_note()
                + self.detune
                + if fixed.layer_b { block.b_offset } else { 0.0 }
                + fixed.bend
                + now.lfo2 * fixed.vibrato
                + now.lfo1 * fade * v[index::LFO1_PITCH],
        }
    }

    /// Set the coefficients of the filter and the supersaw with the Mod kit.
    #[inline]
    fn set_coefficients(
        &mut self,
        shared: &VoiceShared<'_>,
        fixed: &mut VoiceFrame<'_>,
        now: &FrameValues,
        levels: &VoiceLevels,
    ) {
        let v = fixed.values;
        let mut octaves = levels.filter * v[index::FILTER_ENV_AMOUNT]
            + v[index::KEY_TRACK] * (levels.note - 60.0) / 12.0
            + v[index::VELOCITY_CUTOFF] * (self.velocity - 1.0)
            + now.lfo1 * levels.fade * v[index::LFO1_CUTOFF]
            + now.lfo2 * v[index::LFO2_CUTOFF]
            + shared.expression.pressure
            + if fixed.layer_b {
                v[index::B_CUTOFF]
            } else {
                0.0
            };
        if shared.kit_on {
            // The base cutoff has a ramp: the kit moves it in octaves.
            octaves += (v[index::CUTOFF] / shared.base_cutoff).log2();
        }
        if shared.kit_supersaw {
            self.supersaw = SupersawShape::new(v[index::OSC1_CTRL1], v[index::OSC1_CTRL2]);
            fixed.osc1.supersaw = self.supersaw;
        }
        self.filter.set(
            now.cutoff * octaves.exp2(),
            v[index::RESONANCE],
            shared.rate,
        );
    }

    /// Give the next sample of the oscillators 1 and 2, the ring modulation and the wavetable.
    /// `base1` is the frequency of oscillator 1 as a part of the sample rate.
    #[inline]
    fn mix_oscillators(
        &mut self,
        shared: &VoiceShared<'_>,
        fixed: &VoiceFrame<'_>,
        levels: &VoiceLevels,
        base1: f32,
    ) -> f32 {
        let VoiceShared { block, rate, .. } = *shared;
        let v = fixed.values;
        let balance = v[index::BALANCE];
        let note2 = levels.note + fixed.osc2_offset + if block.pitch2 { levels.pitch } else { 0.0 };
        let increment2 = (self.frequencies[1].of(note2) / rate).min(0.45);
        let out2 = self.osc2.next_sample(block.wave2, increment2);
        let increment1 = (base1 * (1.0 + fixed.cross_gain * out2)).clamp(0.0, 0.45);
        let before = self.osc1.phase();
        let out1 = self.osc1.next_sample(&fixed.osc1, increment1);
        let after = self.osc1.phase();
        if block.sync && after < before && increment1 > 0.0 {
            // Oscillator 2 starts again where oscillator 1 started its new cycle.
            self.osc2.sync(after / increment1 * increment2);
        }
        let mut mixed = (1.0 - balance) * out1 + balance * out2 + v[index::RING] * out1 * out2;
        if block.table_on {
            let note =
                levels.note + fixed.table_offset + if block.pitch1 { levels.pitch } else { 0.0 };
            let frequency = self.frequencies[2].of(note);
            let wave = self.table.next_sample(shared.table, frequency / rate);
            mixed += self.table.mix.next_value() * (wave - mixed);
        }
        mixed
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
