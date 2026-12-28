//! The render of the voices of Workstation, with the Mod kit.

use sounder_dsp::{TransportInfo, constant_power_pan};
use sounder_modkit::{Source, SourceValues};
use sounder_synths::Expression;
use sounder_synths::kit::KitVoices;

use super::program::{Program, program_of};
use super::voice::Voice;
use super::{Engine, POOL};
use crate::samples::{Sample, SampleBank, SamplePlayer, UserBank};
use crate::{PARAM_COUNT, PARAMS};

/// The number of frames between two updates of the pitch and the filter of a voice.
const CHUNK: usize = 16;

/// The settings of [`Engine::render_voice`] that all voices share.
pub(super) struct RenderContext<'a> {
    pub(super) edit: &'a Program,
    pub(super) factory: &'a [Program],
    pub(super) bank: &'a SampleBank,
    pub(super) user: Option<&'a UserBank>,
    pub(super) expression: Expression,
    pub(super) rate: f32,
    pub(super) transport: &'a TransportInfo,
    /// The parameter values (the base of the modulation of the Mod kit).
    pub(super) values: &'a [f32; PARAM_COUNT],
}

impl RenderContext<'_> {
    /// Give the sample of oscillator `osc` of `voice`.
    fn sample(&self, voice: &Voice, osc: usize) -> Option<&Sample> {
        if voice.user[osc] {
            self.user?.samples.get(voice.samples[osc])
        } else {
            self.bank.samples.get(voice.samples[osc])
        }
    }
}

// The compiler does not inline these steps of [`Engine::render_voice`] without `always`, and then
// the programs with two oscillators need 15 % more time.
impl Voice {
    /// Give the next value of the LFO. `rate` is the number of chunks in a second.
    #[inline(always)]
    fn next_lfo(&mut self, program: &Program, rate: f32) -> f32 {
        self.lfo.next_value(
            program.lfo_shape,
            program.lfo_rate,
            None,
            &TransportInfo::default(),
            rate,
        )
    }

    /// Give the fade-in of the LFO after the note start, from 0 to 1.
    #[inline(always)]
    fn lfo_amount(&self, program: &Program) -> f32 {
        if program.lfo_delay > 0.0 {
            (self.time / program.lfo_delay).min(1.0)
        } else {
            1.0
        }
    }

    /// Give the pitch envelope, the vibrato and the bend as a factor of the read step.
    #[inline(always)]
    fn pitch_factor(&self, program: &Program, lfo: f32, expression: &Expression) -> f64 {
        let depth = program.lfo_pitch + expression.modulation * program.wheel_pitch;
        let vibrato = lfo * depth / 100.0;
        let semitones = self.pitch_env.value() + vibrato + expression.bend * program.bend_range;
        f64::from((semitones / 12.0).exp2())
    }

    /// Set the cutoff of the filters for the next chunk.
    #[inline(always)]
    fn set_filters(&mut self, program: &Program, lfo: f32, context: &RenderContext<'_>) {
        let octaves = self.filter_env.level() * program.filter_env
            + program.key_track * (self.note - 60.0) / 12.0
            + program.velocity_cutoff * (self.velocity - 1.0)
            + lfo * program.lfo_filter
            + context.expression.pressure * program.pressure_cutoff;
        let cutoff = program.cutoff * octaves.exp2();
        let cutoffs = [cutoff, cutoff * program.osc2_cutoff.exp2()];
        let (resonance, rate) = (program.resonance, context.rate);
        match program.filter {
            None => {
                for (filter, cutoff) in self.filters.iter_mut().zip(cutoffs) {
                    filter.set(cutoff, resonance, rate);
                }
            }
            Some(kind) => {
                for (unit, cutoff) in self.units.iter_mut().zip(cutoffs) {
                    unit.set(kind, cutoff, resonance, program.filter_morph, rate);
                }
            }
        }
    }
}

impl Engine {
    /// Render voice `slot` into the output, adding to it.
    pub(super) fn render_voice(
        slot: usize,
        voice: &mut Voice,
        kit: &mut KitVoices<POOL, PARAM_COUNT>,
        context: &RenderContext<'_>,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let edit = context.edit;
        let rate = context.rate;
        // The kit modulates the voices of the Edit program.
        let kit_on = kit.is_on() && voice.program.is_none();
        let mut program = *program_of(edit, context.factory, voice.program);
        let (mut pan_left, mut pan_right) = constant_power_pan(voice.pan);
        let mut kit_gain = 1.0;
        for (left, right) in left.chunks_mut(CHUNK).zip(right.chunks_mut(CHUNK)) {
            let frames = left.len();
            let lfo = voice.next_lfo(&program, rate / frames as f32);
            if kit_on {
                let mut values = [0.0; PARAM_COUNT];
                Self::run_kit(slot, voice, kit, context, lfo, frames, &mut values);
                program = Program::from_values(&values);
                // The level and the pan of the program are in the voice gain and pan.
                kit_gain = program.gain / edit.gain.max(1e-9);
                (pan_left, pan_right) =
                    constant_power_pan((voice.pan + program.pan - edit.pan).clamp(-1.0, 1.0));
            }
            let lfo = lfo * voice.lfo_amount(&program);
            let factor = voice.pitch_factor(&program, lfo, &context.expression);
            voice.set_filters(&program, lfo, context);
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                let mut sum = 0.0;
                for osc in 0..program.oscillators() {
                    if voice.players[osc].is_active() {
                        let Some(sample) = context.sample(voice, osc) else {
                            voice.players[osc].stop();
                            continue;
                        };
                        let x = voice.players[osc].next(sample, voice.steps[osc] * factor);
                        let filtered = if program.filter.is_some() {
                            voice.units[osc].process(x)
                        } else {
                            voice.filters[osc].process(x)
                        };
                        sum += voice.osc_gain[osc] * filtered;
                    }
                }
                voice.filter_env.next_level();
                let amp = voice.amp.next_level() * voice.gain * voice.fade * kit_gain;
                if voice.fade_step > 0.0 {
                    voice.fade = (voice.fade - voice.fade_step).max(0.0);
                }
                *l += sum * amp * pan_left;
                *r += sum * amp * pan_right;
            }
            voice.pitch_env.advance(frames);
            voice.time += frames as f32 / rate;
            let sounding = voice.players[..program.oscillators()]
                .iter()
                .any(SamplePlayer::is_active);
            if voice.amp.is_idle() || !sounding || voice.fade <= 0.0 {
                voice.active = false;
                return;
            }
        }
    }

    /// Run the Mod kit of voice `slot` for one chunk of `frames` and write
    /// the modulated parameter values into `values`. `lfo` is the value of
    /// the LFO of the program.
    fn run_kit(
        slot: usize,
        voice: &Voice,
        kit: &mut KitVoices<POOL, PARAM_COUNT>,
        context: &RenderContext<'_>,
        lfo: f32,
        frames: usize,
        values: &mut [f32; PARAM_COUNT],
    ) {
        let Expression {
            bend,
            modulation,
            pressure,
            ..
        } = context.expression;
        let seconds = frames as f32 / context.rate;
        kit.run(
            slot,
            context.transport,
            seconds,
            |sources: &mut SourceValues| {
                let mut set = |source: Source, value: f32| sources[source.index()] = value;
                set(Source::Lfo(0), lfo);
                set(Source::Env(0), voice.amp.level());
                set(Source::Env(1), voice.filter_env.level());
                set(Source::Velocity, voice.velocity);
                set(Source::Key, (voice.note - 64.0) / 64.0);
                set(Source::ModWheel, modulation);
                set(Source::PitchBend, bend);
                set(Source::Aftertouch, pressure);
                set(Source::Random, voice.random);
            },
        );
        kit.values(slot, &PARAMS, context.values, values);
    }
}
