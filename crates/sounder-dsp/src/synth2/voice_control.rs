//! The settings of a voice for the next control block.

use sounder_core::midi::MPE_BEND_RANGE;
use sounder_core::route::INSERTS;
use sounder_modkit::{Source, VoiceContext};

use super::filters::{FilterFrame, filter_pair};
use super::frame::{Frame, QUIET, Values};
use super::fx::FX_TARGETS;
use super::insert::{InsertFrame, InsertKind, InsertValues};
use super::noise;
use super::osc::{Copies, OscWarp, osc_warp};
use super::params::{
    AMP_ENV, AMP_LEVEL, ATTACK, CURVE, CUTOFF, DECAY, DRIVE, ENV_AMOUNT, FILTER_BALANCE,
    FILTER_ENV, FINE, FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, FM, HARD_SYNC, INSERT_AMOUNT,
    INSERT_FEEDBACK, INSERT_FREQ, INSERT_KEY, INSERT_MIX, INSERT_TYPE, KEY_TRACK, LEVEL, LFO_DELAY,
    LFO_FADE, LFO_MODE, LFO_RATE, LFO_SHAPE, LFO_SYNC, LFO1, LFO2, MACRO1, MACROS, MOD_ENV,
    NOISE_KEY_TRACK, NOISE_LEVEL, NOISE_PITCH, NOISE_TYPE, OCTAVE, OSCILLATORS, PARAM_COUNT,
    RELEASE, RESONANCE, RING, SEMI, SHAPE, SUB_LEVEL, SUB_OCTAVE, SUSTAIN, TRANSPOSE,
    UNISON_WARP_SPREAD, VELOCITY, insert_param, morph_param, osc_param,
};
use super::targets::AUDIO_TARGETS;
use super::voice::{Scratch, SynthVoice, VoiceMore};
use crate::envelope::Adsr;
use crate::filter::kind::{FilterKind, formant_coefficients};
use crate::filter::{FormantCoefficients, LadderCoefficients};
use crate::lfo::LfoShape;
use crate::{approx, lfo};

/// Give an envelope level with a curve from -1 to 1. A positive curve rises fast, a
/// negative one slow. 0 gives the level as it is.
#[inline]
pub(super) fn curve(level: f32, amount: f32) -> f32 {
    if amount == 0.0 {
        return level;
    }
    let a = if amount > 0.0 {
        amount * 8.0
    } else {
        amount * 0.9
    };
    level * (1.0 + a) / (1.0 + a * level)
}

/// Give the gain of a velocity amount: 1 - `amount` at velocity 0, 1 at velocity 1.
fn velocity_scale(amount: f32, velocity: f32) -> f32 {
    1.0 - amount + amount * velocity
}

/// Give the gain of the LFO after its delay and fade, at `age` frames after the note start.
fn lfo_fade(age: u32, delay: f32, fade: f32, rate: f32) -> f32 {
    let seconds = age as f32 / rate - delay;
    if seconds < 0.0 {
        0.0
    } else if fade > 0.0 {
        (seconds / fade).min(1.0)
    } else {
        1.0
    }
}

impl SynthVoice {
    /// Make the settings of the next control block: the sources, the matrix,
    /// the LFOs, the pitch, the oscillators and the filters. Move the filter and
    /// mod envelopes, the glide and the note bend over the block.
    #[inline]
    pub(super) fn control(
        &mut self,
        frame: &Frame<'_>,
        scratch: &mut Scratch,
        more: &mut VoiceMore,
    ) {
        let base = frame.base;
        let matrix = frame.matrix;
        let frames = frame.control_frames;

        // The sources.
        // The gain of `velocity_gain` back to a velocity from 0 to 1.
        let velocity = (self.state.velocity - 0.15) * (1.0 / 0.85);
        let amp = curve(self.state.amp.level(), base[AMP_ENV + CURVE]);
        let filter_env = curve(
            advance(&mut self.filter_env, frames),
            base[FILTER_ENV + CURVE],
        ) * velocity_scale(base[FILTER_ENV + VELOCITY], velocity);
        // Only a route reads the mod envelope: it waits while no route uses it.
        let mod_env = if matrix.uses(Source::Env(2)) {
            curve(advance(&mut self.mod_env, frames), base[MOD_ENV + CURVE])
                * velocity_scale(base[MOD_ENV + VELOCITY], velocity)
        } else {
            0.0
        };
        let note = usize::from(self.state.note);
        // Only the sources that a route uses are read: the others can keep old values.
        let Scratch {
            mods,
            audio,
            sources,
            ..
        } = scratch;
        let mut set = |source: Source, value: f32| sources[source.index()] = value;
        set(Source::Env(0), amp);
        set(Source::Env(1), filter_env);
        set(Source::Env(2), mod_env);
        // The LFOs give the values of the last block: their rates can have a modulation.
        set(Source::Lfo(0), self.lfo_values[0]);
        set(Source::Lfo(1), self.lfo_values[1]);
        set(Source::Velocity, velocity);
        set(Source::ReleaseVelocity, frame.release_velocity[note]);
        set(Source::Key, (note as f32 - 64.0) / 64.0);
        set(Source::ModWheel, frame.mod_wheel);
        set(Source::PitchBend, frame.bend_source);
        set(Source::Aftertouch, frame.aftertouch);
        set(Source::NotePressure, frame.note_pressure[note]);
        set(Source::NoteSlide, frame.note_slide[note]);
        set(Source::NoteBend, frame.note_bend[note] / MPE_BEND_RANGE);
        set(Source::Random, self.random);
        set(
            Source::Voice,
            f32::from(self.index) / frame.voice_count.saturating_sub(1).max(1) as f32,
        );
        set(Source::Follower, frame.follower);
        for n in 0..MACROS {
            set(Source::Macro(n as u8), base[MACRO1 + n]);
        }
        let context = VoiceContext {
            transport: frame.transport,
            seconds: frames as f32 / frame.rate,
            first_lfo: FIRST_KIT_LFO,
            first_envelope: FIRST_KIT_ENVELOPE,
        };
        self.kit.next_values(frame.kit, matrix, &context, sources);

        // The matrix.
        matrix.clear(mods, audio);
        let modulation = matrix.run(sources, base, mods, audio);
        if frame.fx_mods {
            for (m, index) in more.fx_mods.iter_mut().zip(FX_TARGETS) {
                *m = mods[index];
            }
        }
        self.next_ramps(frame, audio);
        // Without a modulation now, the voice takes the values of the plans.
        let v = Values {
            base,
            spans: frame.spans,
            matrix: if modulation { matrix } else { &QUIET },
            mods,
        };
        if frame.envelopes {
            for (env, base) in [
                (&mut self.state.amp, AMP_ENV),
                (&mut self.filter_env, FILTER_ENV),
                (&mut self.mod_env, MOD_ENV),
            ] {
                env.set(
                    v.get(base + ATTACK),
                    v.get(base + DECAY),
                    v.get(base + SUSTAIN),
                    v.get(base + RELEASE),
                );
            }
        }
        self.next_lfos(frame, &v);

        // The oscillators.
        let glide = self.glide.next_note();
        let note_bend = self.note_bend.next_value();
        for _ in 1..frames {
            self.glide.next_note();
            self.note_bend.next_value();
        }
        let pitch = glide + v.get(TRANSPOSE) + frame.bend + note_bend;
        let end = self.glide.current() + v.get(TRANSPOSE) + frame.bend + self.note_bend.current();
        let pitch_ramp = if end == pitch {
            1.0
        } else {
            approx::exp2((end - pitch) / (12.0 * frames as f32))
        };
        if pitch != self.pitch_cache.0 {
            self.pitch_cache = (
                pitch,
                440.0 / frame.rate * approx::exp2((pitch - 69.0) / 12.0),
            );
        }
        let voice_increment = self.pitch_cache.1;
        let sync = base[HARD_SYNC] > 0.0;
        let fm = v.get(FM);
        let ring = v.get(RING);
        let sub = v.get(SUB_LEVEL);
        // An audio-rate route can turn the FM or the ring on inside the block.
        let fm_on = fm > 0.0 || matrix.modulates_audio(FM);
        let ring_on = ring > 0.0 || matrix.modulates_audio(RING);
        let mut osc1_increment = 0.0;
        let warps: [OscWarp; OSCILLATORS] = std::array::from_fn(|osc| osc_warp(osc, frame, &v));
        let mut sources = [false; OSCILLATORS];
        for warp in warps.iter().filter(|w| w.reads_source()) {
            if let Some(source) = sources.get_mut(warp.source) {
                *source = true;
            }
        }
        for osc in 0..OSCILLATORS {
            let level = v.get(osc_param(osc, LEVEL));
            let needed = level > 0.0
                || (osc == 0 && (sync || fm_on || ring_on || sub > 0.0))
                || (osc == 1 && ring_on)
                || sources[osc];
            let control = &mut self.block.oscs[osc];
            control.needed = needed;
            control.warp = warps[osc];
            if !needed {
                continue;
            }
            let plan = &frame.oscs[osc];
            let own_copies = plan.own_copies && modulation;
            control.copies = if own_copies {
                Copies::new(osc, &v)
            } else {
                frame.copies[osc]
            };
            control.wave = plan.wave;
            control.table = plan.table;
            let ratio;
            (control.shape, ratio) = if plan.modulated && modulation {
                let offset = (base[osc_param(osc, OCTAVE)] - 3.0) * 12.0
                    + v.get(osc_param(osc, SEMI))
                    + v.get(osc_param(osc, FINE)) / 100.0;
                (v.get(osc_param(osc, SHAPE)), approx::exp2(offset / 12.0))
            } else {
                (plan.shape, plan.ratio)
            };
            let increment = (voice_increment * ratio).min(0.45);
            if osc == 0 {
                osc1_increment = increment;
            }
            let key = (increment, frame.generation);
            if own_copies || pitch_ramp != 1.0 || self.increments_key[osc] != key {
                self.increments_key[osc] = key;
                for (out, ratio) in self.increments[osc].iter_mut().zip(&control.copies.ratio) {
                    *out = (increment * ratio).min(0.45);
                }
            }
            if pitch_ramp != 1.0 {
                // The ramp changes the increments: the next block makes them again.
                self.increments_key[osc].0 = f32::NAN;
            }
        }

        // The filters.
        let key = pitch - 60.0;
        for (filter, plan) in frame.filters.iter().enumerate() {
            let Some(kind) = plan.kind else {
                self.block.filters[filter] = None;
                continue;
            };
            let at = |offset: usize| v.get(plan.first + offset);
            let (cutoff, resonance, drive, key_track, env) = if plan.modulated && modulation {
                (
                    at(CUTOFF),
                    at(RESONANCE),
                    at(DRIVE),
                    at(KEY_TRACK),
                    at(ENV_AMOUNT),
                )
            } else {
                (
                    plan.cutoff,
                    plan.resonance,
                    plan.drive,
                    plan.key_track,
                    plan.env,
                )
            };
            let octaves = key_track * key / 12.0 + env * filter_env;
            let cache = &mut self.cutoff_cache[filter];
            if cache.0 != (cutoff, octaves) {
                *cache = (
                    (cutoff, octaves),
                    (cutoff * approx::exp2(octaves)).clamp(20.0, 20_000.0),
                );
            }
            let ladder = if kind == FilterKind::Ladder {
                LadderCoefficients::new(cache.1, resonance, frame.filter_rate)
            } else {
                LadderCoefficients::default()
            };
            let formant = if kind == FilterKind::Formant {
                formant_coefficients(cache.1, resonance, frame.filter_rate)
            } else {
                FormantCoefficients::default()
            };
            let f = FilterFrame {
                kind,
                cutoff: cache.1,
                resonance,
                drive,
                rate: frame.filter_rate,
                oversample: frame.oversample,
                ladder,
                formant,
            };
            if !matches!(
                kind,
                FilterKind::Svf(..) | FilterKind::Ladder | FilterKind::Formant
            ) {
                let morph = v.get(morph_param(plan.first));
                more.coefficients[filter] = f.coefficients(morph, &frame.route.drawn[filter]);
            }
            let key = (f.cutoff, f.resonance, f.rate);
            if self.filter_cache[filter] != key {
                self.filter_cache[filter] = key;
                filter_pair(&mut self.filters[filter], &f);
            }
            self.block.filters[filter] = Some(f);
        }
        if frame.route.schedule.is_graph() {
            next_inserts(&mut more.inserts, frame, &v, key);
        }

        let control = &mut self.block;
        control.fm = fm;
        control.ring = ring;
        control.sync = sync;
        control.sub = sub;
        control.noise = v.get(NOISE_LEVEL);
        control.balance = v.get(FILTER_BALANCE);
        control.osc1_increment = osc1_increment;
        control.pitch_ramp = pitch_ramp;
        control.amp_velocity = velocity_scale(base[AMP_ENV + VELOCITY], velocity);
        control.amp_level = v.get(AMP_LEVEL);
        control.amp_scale = control.amp_velocity * control.amp_level;
        control.warp_spread = if warps.iter().any(|w| w.on) {
            v.get(UNISON_WARP_SPREAD)
        } else {
            0.0
        };
        control.sub_ratio = if base[SUB_OCTAVE] >= 1.0 { 0.25 } else { 0.5 };
        control.noise_step = if base[NOISE_TYPE] as usize >= noise::GENERATED {
            let semitones = v.get(NOISE_PITCH) + base[NOISE_KEY_TRACK] * (pitch - 60.0);
            noise::TABLE_RATE / frame.rate * approx::exp2(semitones / 12.0)
        } else {
            0.0
        };
    }
}

/// Make the settings `inserts` of the inserts that the route runs with the
/// values of `v` and the key `key` in semitones from middle C.
fn next_inserts(inserts: &mut [InsertFrame; INSERTS], frame: &Frame<'_>, v: &Values<'_>, key: f32) {
    for (n, out) in inserts.iter_mut().enumerate() {
        if !frame.route.schedule.runs_insert(n) {
            continue;
        }
        let at = |offset: usize| v.get(insert_param(n, offset));
        let plain_hz = at(INSERT_FREQ);
        let key_track = frame.base[insert_param(n, INSERT_KEY)];
        let values = InsertValues {
            kind: InsertKind::from_step(frame.base[insert_param(n, INSERT_TYPE)]),
            amount: at(INSERT_AMOUNT),
            hz: plain_hz * approx::exp2(key_track * key / 12.0),
            plain_hz,
            feedback: at(INSERT_FEEDBACK),
            mix: at(INSERT_MIX),
        };
        *out = InsertFrame::new(&values, frame.rate);
    }
}

impl SynthVoice {
    /// Set the ramps of the audio-rate targets to the modulation of this block.
    fn next_ramps(&mut self, frame: &Frame<'_>, audio: &[f32; PARAM_COUNT]) {
        let fresh = std::mem::replace(&mut self.fresh, false);
        self.block.audio_rate = frame.audio_rate;
        if !frame.audio_rate {
            return;
        }
        for (ramp, index) in self.ramps.iter_mut().zip(AUDIO_TARGETS) {
            let target = if frame.matrix.modulates_audio(index) {
                audio[index] * frame.spans[index]
            } else {
                0.0
            };
            if fresh {
                ramp.jump(target);
            } else {
                ramp.set(target, frame.control_frames);
            }
        }
    }

    /// Move the LFOs that a slot uses one control block and keep their values for the next block.
    fn next_lfos(&mut self, frame: &Frame<'_>, v: &Values<'_>) {
        // A sample rate of the block length moves an LFO over the whole block in one step.
        let block_rate = frame.rate / frame.control_frames as f32;
        for (i, first) in [LFO1, LFO2].into_iter().enumerate() {
            if !frame.matrix.uses(Source::Lfo(i as u8)) {
                continue;
            }
            let value = if frame.base[first + LFO_MODE] >= 2.0 {
                frame.mono_lfos[i]
            } else {
                self.lfos[i].next_value(
                    LfoShape::from_step(frame.base[first + LFO_SHAPE]),
                    v.get(first + LFO_RATE),
                    lfo::sync_beats(frame.base[first + LFO_SYNC]),
                    frame.transport,
                    block_rate,
                )
            };
            self.lfo_values[i] = value
                * lfo_fade(
                    self.age,
                    frame.base[first + LFO_DELAY],
                    frame.base[first + LFO_FADE],
                    frame.rate,
                );
        }
    }
}

/// Give the level of `env` now and move it `frames` frames.
fn advance(env: &mut Adsr, frames: u32) -> f32 {
    let level = env.next_level();
    for _ in 1..frames {
        env.next_level();
    }
    level
}
