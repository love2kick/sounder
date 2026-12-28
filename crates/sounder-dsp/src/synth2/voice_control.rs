//! The settings of a voice for the next control block.
//!
//! The steps have `#[inline(always)]`: as calls they made the synth about 5 % slower.

use sounder_core::midi::MPE_BEND_RANGE;
use sounder_core::route::INSERTS;
use sounder_modkit::{Source, SourceValues, VoiceContext};

use super::filters::{FilterFrame, FilterKnobs, filter_pair};
use super::frame::{Frame, QUIET, Values};
use super::fx::FX_TARGETS;
use super::insert::{InsertFrame, InsertKind, InsertValues};
use super::noise;
use super::osc::{Copies, OscWarp, osc_warp};
use super::params::{
    AMP_ENV, AMP_LEVEL, ATTACK, CURVE, DECAY, FILTER_BALANCE, FILTER_ENV, FINE, FIRST_KIT_ENVELOPE,
    FIRST_KIT_LFO, FM, HARD_SYNC, INSERT_AMOUNT, INSERT_FEEDBACK, INSERT_FREQ, INSERT_KEY,
    INSERT_MIX, INSERT_TYPE, LEVEL, LFO_DELAY, LFO_FADE, LFO_MODE, LFO_RATE, LFO_SHAPE, LFO_SYNC,
    LFO1, LFO2, MACRO1, MACROS, MOD_ENV, NOISE_KEY_TRACK, NOISE_LEVEL, NOISE_PITCH, NOISE_TYPE,
    OCTAVE, OSCILLATORS, PARAM_COUNT, RELEASE, RING, SEMI, SHAPE, SUB_LEVEL, SUB_OCTAVE, SUSTAIN,
    TRANSPOSE, UNISON_WARP_SPREAD, VELOCITY, insert_param, morph_param, osc_param,
};
use super::targets::AUDIO_TARGETS;
use super::voice::{Scratch, SynthVoice, VoiceMore};
use crate::envelope::Adsr;
use crate::filter::kind::{Coefficients, FilterKind};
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
#[inline(always)]
fn velocity_scale(amount: f32, velocity: f32) -> f32 {
    1.0 - amount + amount * velocity
}

/// Give the gain of the LFO after its delay and fade, at `age` frames after the note start.
#[inline(always)]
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

/// The values that the steps of a control block read.
struct Block<'a> {
    frame: &'a Frame<'a>,
    v: Values<'a>,
    /// Tells if the matrix modulates a value now. Without it the voice takes
    /// the values of the plans.
    modulation: bool,
    /// The velocity of the note, from 0 to 1.
    velocity: f32,
    /// The level of the filter envelope with its curve and its velocity amount.
    filter_env: f32,
}

/// The pitch of a voice in a control block.
struct Pitch {
    /// The pitch in semitones at the start of the block.
    start: f32,
    /// The phase increment of the pitch.
    increment: f32,
    /// The change of the increment for each frame (see [`VoiceControl::pitch_ramp`]).
    ///
    /// [`VoiceControl::pitch_ramp`]: super::voice::VoiceControl::pitch_ramp
    ramp: f32,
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
        let matrix = frame.matrix;
        let Scratch {
            mods,
            audio,
            sources,
            ..
        } = scratch;
        // The gain of `velocity_gain` back to a velocity from 0 to 1.
        let velocity = (self.state.velocity - 0.15) * (1.0 / 0.85);
        let filter_env = self.next_sources(frame, sources, velocity);

        // The matrix.
        matrix.clear(mods, audio);
        let modulation = matrix.run(sources, frame.base, mods, audio);
        if frame.uses.effects {
            for (m, index) in more.fx_mods.iter_mut().zip(FX_TARGETS) {
                *m = mods[index];
            }
        }
        self.next_ramps(frame, audio);
        // Without a modulation now, the voice takes the values of the plans.
        let v = Values {
            base: frame.base,
            spans: frame.spans,
            matrix: if modulation { matrix } else { &QUIET },
            mods,
        };
        let block = Block {
            frame,
            v,
            modulation,
            velocity,
            filter_env,
        };
        if frame.uses.envelopes {
            self.set_envelopes(&block.v);
        }
        self.next_lfos(frame, &block.v);
        let pitch = self.next_pitch(&block);
        self.set_levels(&block, &pitch);
        self.set_oscillators(&block, &pitch);
        let key = pitch.start - 60.0;
        self.set_filters(&block, key, more);
        if frame.route.schedule.is_graph() {
            next_inserts(&mut more.inserts, frame, &block.v, key);
        }
    }

    /// Write the values of the sources of the matrix and move the filter, mod and
    /// kit modulators over the block. Give the level of the filter envelope.
    #[inline(always)]
    fn next_sources(
        &mut self,
        frame: &Frame<'_>,
        sources: &mut SourceValues,
        velocity: f32,
    ) -> f32 {
        let (base, matrix, frames) = (frame.base, frame.matrix, frame.control_frames);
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
        let mut set = |source: Source, value: f32| sources[source.index()] = value;
        set(Source::Env(0), amp);
        set(Source::Env(1), filter_env);
        set(Source::Env(2), mod_env);
        // The LFOs give the values of the last block: their rates can have a modulation.
        set(Source::Lfo(0), self.lfo_values[0]);
        set(Source::Lfo(1), self.lfo_values[1]);
        set(Source::Velocity, velocity);
        set(Source::ReleaseVelocity, frame.notes.release_velocity(note));
        set(Source::Key, (note as f32 - 64.0) / 64.0);
        set(Source::ModWheel, frame.mod_wheel);
        set(Source::PitchBend, frame.bend_source);
        set(Source::Aftertouch, frame.notes.aftertouch());
        set(Source::NotePressure, frame.notes.pressure(note));
        set(Source::NoteSlide, frame.notes.slide(note));
        set(Source::NoteBend, frame.notes.bend(note) / MPE_BEND_RANGE);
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
        filter_env
    }

    /// Set the times and the sustain of the three envelopes to the values of `v`.
    #[inline(always)]
    fn set_envelopes(&mut self, v: &Values<'_>) {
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

    /// Move the glide and the note bend over the block and give the pitch.
    #[inline(always)]
    fn next_pitch(&mut self, block: &Block<'_>) -> Pitch {
        let Block { frame, v, .. } = block;
        let frames = frame.control_frames;
        let glide = self.glide.next_note();
        let note_bend = self.note_bend.next_value();
        for _ in 1..frames {
            self.glide.next_note();
            self.note_bend.next_value();
        }
        let start = glide + v.get(TRANSPOSE) + frame.bend + note_bend;
        let end = self.glide.current() + v.get(TRANSPOSE) + frame.bend + self.note_bend.current();
        let ramp = if end == start {
            1.0
        } else {
            approx::exp2((end - start) / (12.0 * frames as f32))
        };
        if start != self.pitch_cache.0 {
            self.pitch_cache = (
                start,
                440.0 / frame.rate * approx::exp2((start - 69.0) / 12.0),
            );
        }
        Pitch {
            start,
            increment: self.pitch_cache.1,
            ramp,
        }
    }

    /// Set the levels of the block and the settings that are not of one
    /// oscillator or filter.
    #[inline(always)]
    fn set_levels(&mut self, block: &Block<'_>, pitch: &Pitch) {
        let Block { frame, v, .. } = block;
        let base = frame.base;
        let control = &mut self.block;
        control.fm = v.get(FM);
        control.ring = v.get(RING);
        control.sync = base[HARD_SYNC] > 0.0;
        control.sub = v.get(SUB_LEVEL);
        control.noise = v.get(NOISE_LEVEL);
        control.balance = v.get(FILTER_BALANCE);
        control.pitch_ramp = pitch.ramp;
        control.amp_velocity = velocity_scale(base[AMP_ENV + VELOCITY], block.velocity);
        control.amp_level = v.get(AMP_LEVEL);
        control.amp_scale = control.amp_velocity * control.amp_level;
        control.sub_ratio = if base[SUB_OCTAVE] >= 1.0 { 0.25 } else { 0.5 };
        control.noise_step = if base[NOISE_TYPE] as usize >= noise::GENERATED {
            let semitones = v.get(NOISE_PITCH) + base[NOISE_KEY_TRACK] * (pitch.start - 60.0);
            noise::TABLE_RATE / frame.rate * approx::exp2(semitones / 12.0)
        } else {
            0.0
        };
    }

    /// Set the warps of all oscillators and the settings of each oscillator
    /// that plays or that another part reads.
    #[inline(always)]
    fn set_oscillators(&mut self, block: &Block<'_>, pitch: &Pitch) {
        let Block { frame, v, .. } = block;
        let matrix = frame.matrix;
        let warps: [OscWarp; OSCILLATORS] = std::array::from_fn(|osc| osc_warp(osc, frame, v));
        self.block.warp_spread = if warps.iter().any(|w| w.on) {
            v.get(UNISON_WARP_SPREAD)
        } else {
            0.0
        };
        let mut sources = [false; OSCILLATORS];
        for warp in warps.iter().filter(|w| w.reads_source()) {
            if let Some(source) = sources.get_mut(warp.source) {
                *source = true;
            }
        }
        // An audio-rate route can turn the FM or the ring on inside the block.
        let fm_on = self.block.fm > 0.0 || matrix.modulates_audio(FM);
        let ring_on = self.block.ring > 0.0 || matrix.modulates_audio(RING);
        let first_read = self.block.sync || fm_on || ring_on || self.block.sub > 0.0;
        self.block.osc1_increment = 0.0;
        for osc in 0..OSCILLATORS {
            let needed = v.get(osc_param(osc, LEVEL)) > 0.0
                || (osc == 0 && first_read)
                || (osc == 1 && ring_on)
                || sources[osc];
            let control = &mut self.block.oscs[osc];
            control.needed = needed;
            control.warp = warps[osc];
            if needed {
                self.set_oscillator(osc, block, pitch);
            }
        }
    }

    /// Set the wave, the unison copies and the phase increments of oscillator `osc`.
    #[inline(always)]
    fn set_oscillator(&mut self, osc: usize, block: &Block<'_>, pitch: &Pitch) {
        let Block { frame, v, .. } = block;
        let plan = &frame.plans.oscs[osc];
        let control = &mut self.block.oscs[osc];
        let own_copies = plan.own_copies && block.modulation;
        control.copies = if own_copies {
            Copies::new(osc, v)
        } else {
            frame.plans.copies[osc]
        };
        control.wave = plan.wave;
        control.table = plan.table;
        let ratio;
        (control.shape, ratio) = if plan.modulated && block.modulation {
            plan_values(osc, v)
        } else {
            (plan.shape, plan.ratio)
        };
        let increment = (pitch.increment * ratio).min(0.45);
        if osc == 0 {
            self.block.osc1_increment = increment;
        }
        let key = (increment, frame.plans.generation);
        if own_copies || pitch.ramp != 1.0 || self.increments_key[osc] != key {
            self.increments_key[osc] = key;
            let ratios = &self.block.oscs[osc].copies.ratio;
            for (out, ratio) in self.increments[osc].iter_mut().zip(ratios) {
                *out = (increment * ratio).min(0.45);
            }
        }
        if pitch.ramp != 1.0 {
            // The ramp changes the increments: the next block makes them again.
            self.increments_key[osc].0 = f32::NAN;
        }
    }

    /// Set the filters for the key `key` in semitones from middle C.
    #[inline(always)]
    fn set_filters(&mut self, block: &Block<'_>, key: f32, more: &mut VoiceMore) {
        for (filter, plan) in block.frame.plans.filters.iter().enumerate() {
            self.block.filters[filter] = plan
                .kind
                .map(|kind| self.next_filter(filter, kind, block, key, &mut more.coefficients));
        }
    }

    /// Give the settings of filter `filter` with type `kind`, and make its
    /// coefficients if they changed.
    #[inline(always)]
    fn next_filter(
        &mut self,
        filter: usize,
        kind: FilterKind,
        block: &Block<'_>,
        key: f32,
        coefficients: &mut [Coefficients; 2],
    ) -> FilterFrame {
        let Block { frame, v, .. } = block;
        let plan = &frame.plans.filters[filter];
        let knobs = if plan.modulated && block.modulation {
            FilterKnobs::new(plan.first, |index| v.get(index))
        } else {
            plan.knobs
        };
        let octaves = knobs.key_track * key / 12.0 + knobs.env * block.filter_env;
        let cache = &mut self.cutoff_cache[filter];
        if cache.0 != (knobs.cutoff, octaves) {
            *cache = (
                (knobs.cutoff, octaves),
                (knobs.cutoff * approx::exp2(octaves)).clamp(20.0, 20_000.0),
            );
        }
        let f = FilterFrame::new(kind, cache.1, &knobs, frame);
        if !matches!(
            kind,
            FilterKind::Svf(..) | FilterKind::Ladder | FilterKind::Formant
        ) {
            let morph = v.get(morph_param(plan.first));
            coefficients[filter] = f.coefficients(morph, &frame.route.drawn[filter]);
        }
        let key = (f.cutoff, f.resonance, f.rate);
        if self.filter_cache[filter] != key {
            self.filter_cache[filter] = key;
            filter_pair(&mut self.filters[filter], &f);
        }
        f
    }
}

/// Give the shape and the frequency ratio of oscillator `osc` with the values of `v`.
#[inline(always)]
fn plan_values(osc: usize, v: &Values<'_>) -> (f32, f32) {
    let offset = (v.base[osc_param(osc, OCTAVE)] - 3.0) * 12.0
        + v.get(osc_param(osc, SEMI))
        + v.get(osc_param(osc, FINE)) / 100.0;
    (v.get(osc_param(osc, SHAPE)), approx::exp2(offset / 12.0))
}

/// Make the settings `inserts` of the inserts that the route runs with the
/// values of `v` and the key `key` in semitones from middle C.
#[inline(always)]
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
    #[inline(always)]
    fn next_ramps(&mut self, frame: &Frame<'_>, audio: &[f32; PARAM_COUNT]) {
        let fresh = std::mem::replace(&mut self.fresh, false);
        self.block.audio_rate = frame.uses.audio_rate;
        if !frame.uses.audio_rate {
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
    #[inline(always)]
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
#[inline(always)]
fn advance(env: &mut Adsr, frames: u32) -> f32 {
    let level = env.next_level();
    for _ in 1..frames {
        env.next_level();
    }
    level
}
