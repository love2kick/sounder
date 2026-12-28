//! The built-in synth, version 2: a polyphonic synth for basses, leads, pads,
//! keys and plucks.
//!
//! Each voice has:
//!
//! - Three oscillators (saw, pulse with width, triangle, sine or a wavetable:
//!   a built-in table of [`crate::wavetable`] or a user table of
//!   [`crate::wavebank`]) with octave, semitone, fine tune, level and pan.
//!   Each oscillator has two warps ([`warp`]: sync, bend, PWM, asym, flip,
//!   mirror, quantize, remap, FM, AM, RM, phase distortion, spectral filters
//!   and formant). Hard sync of oscillator 2 to oscillator 1, FM from 1 to
//!   2, ring modulation, a sub oscillator (sine, square, triangle or saw, one
//!   or two octaves down) and a noise oscillator (white, pink or a noise
//!   loop of [`noise`] with a pitch).
//! - Unison: up to 16 copies of each oscillator with detune and a detune
//!   curve, stereo spread, blend, a warp spread and a random start phase.
//! - Two filters: low, high and band pass with 12 or 24 dB/octave, notch, a
//!   ladder low pass, a formant filter, a state variable filter with a morph
//!   from low pass to notch, a diode ladder, a Sallen-Key low pass, comb
//!   filters (+ and -), a phaser, a vowel filter with a morph and a filter
//!   with a drawn response. Each has drive, key tracking and an envelope
//!   amount.
//! - Four insert effects ([`insert`]): drives, a wavefolder, a bit crusher,
//!   a comb, a frequency shifter, a ring modulator, a small delay and a
//!   formant filter.
//! - The voice route ([`route`]): the links between the oscillators, the
//!   sub, the noise, the ring modulation, the filters, the inserts and the
//!   output, serial, parallel and with feedback. Without links the filters
//!   run in series or in parallel ("Filter routing").
//! - Three ADSR envelopes (amp, filter, mod) with a curve and a velocity amount.
//! - Two LFOs with a free or a synced rate, a delay and a fade, per voice or
//!   one for all voices.
//! - The modulation of the Mod kit ([`sounder_modkit`]): the 16 slots of the
//!   older matrix (see [`SOURCE_NAMES`] and [`TARGET_NAMES`]) and the routes,
//!   LFOs 3 to 8, envelopes 4 to 6, performer lanes and the audio follower of
//!   a [`ModPatch`] (see [`Synth2::with_mods`]).
//!
//! After the voices: the effect chain of [`fx`] (hyper/dimension,
//! distortion, flanger, phaser, chorus, delay, an OTT-style compressor,
//! reverb, EQ and filter) in an order that the user sets.
//! Voice modes: poly (up to 32 voices), mono and legato, with glide.
//!
//! Each voice runs the matrix, the LFOs, the filter and mod envelopes, the
//! pitch and the filter settings once for each control block of
//! [`CONTROL_FRAMES`] frames. The oscillators, the filters and the amp
//! envelope run for each frame. The routes of the patch to the audio-rate
//! targets ([`AMP_LEVEL`], [`FM`] and [`RING`]) move sample by sample in a
//! line from block to block.
//! The "Oversample" option runs the filters two steps for each sample, with
//! the input interpolated: this keeps a high resonance and the drive clean
//! and adds no latency.
//! The "Warp oversample" option runs the warps with corners at twice the
//! rate (see [`warp_over`]).
//!
//! The user tables and the remap curves are a [`WavePatch`] (see
//! [`Synth2::with_patch`]): the synth gets them when it is made, outside the
//! audio thread. The voice route is a [`RoutePatch`] (see
//! [`Synth2::with_route`]): it compiles when the synth is made, and a graph
//! swap moves it into the running synth.
//!
//! Parameter indices never change: the project files and the automation
//! keep them. The 16 slots stay parameters, so older projects and presets
//! keep their sound: each slot is a route of the kit with its amount
//! parameter, and the slots add up before the routes of the patch.

use std::sync::Arc;

use sounder_core::level::db_to_gain;
use sounder_core::midi::{ControlKind, MPE_BEND_RANGE};
use sounder_core::route::RoutePatch;
use sounder_core::wave::WavePatch;

use crate::device::Device;
use crate::effects::Ramps;
use crate::envelope::Adsr;
use crate::filter::comb_line_length;
use crate::filter::kind::FilterKind;
use crate::glide::Glide;
use crate::instrument::{self, Expression, Instrument, NoteState};
use crate::lfo::{self, Lfo, LfoShape};
use crate::transport::TransportInfo;
use crate::wavebank::{self, WaveBank};
use crate::wavetable::{self, Wavetable};
use filters::{FilterChannel, FilterPlan};
use frame::Frame;
use noise::{Noise, NoiseTables};
use osc::{Copies, OscPlan};
use refresh::refresh_parts;
use route::{RouteData, VoiceRoute};
use sounder_modkit::{
    Follower, Kit, Matrix, ModEdit, ModPatch, Ramp, SOURCE_COUNT, Source, VoiceMods,
};
use voice::{Scratch, SynthVoice, VoiceControl, VoiceMore};
use warp::Remap;
use warp_over::Taps;

mod classic;
mod display;
mod filters;
mod frame;
pub mod fx;
pub mod insert;
pub mod noise;
mod notes;
mod osc;
mod osc_run;
mod param_table;
mod params;
mod refresh;
pub mod route;
mod targets;
mod voice;
mod voice_control;
mod voice_render;
pub mod warp;
pub mod warp_over;

/// The filter types, in the order of the steps of filter 1 (see
/// [`crate::filter::kind`]).
pub use crate::filter::FILTER_TYPES;
pub use classic::{classic_param_map, from_classic};
pub use display::{
    Modulation, filter_response_db, filter_response_db_with, free_slot, lfo_cycle_hz, lfo_value,
    modulations, target_step, wave_cycle, wave_cycle_with,
};
pub use fx::{
    DIST_MODES, FX_COUNT, FX_FILTER_TYPES, FX_NAMES, FX_TARGETS, Fx, chain_order, fx_controls,
};
pub use insert::INSERT_TYPES;
pub use noise::NAMES as NOISE_TYPES;
pub use osc::unison_weights;
pub use param_table::PARAMS;
pub use params::*;
pub use targets::*;
pub use warp::{WARP_NAMES, WARP_SOURCES};

/// The gain of one voice before the volume. It leaves headroom for chords.
const VOICE_GAIN: f32 = 0.25;

/// The level under which the output with no voice counts as silence (-140 dBFS).
const QUIET_LEVEL: f32 = 1e-7;

/// The quiet time after which the effects with no voice sleep, in seconds.
const QUIET_SECONDS: f32 = 0.2;

/// The quiet time with the echo on: longer than the longest echo time (4 s).
const QUIET_SECONDS_ECHO: f32 = 4.5;

/// The synth. See the module documentation.
pub struct Synth2 {
    sample_rate: f32,
    ramps: Ramps<PARAM_COUNT>,
    /// The current values of all parameters (with the ramps).
    base: [f32; PARAM_COUNT],
    /// For each parameter: the log2 of max / min (log scale) or max - min.
    spans: [f32; PARAM_COUNT],
    /// Tells if `base` needs an update from the ramps.
    dirty: bool,
    /// Tells that no voice sounds and no voice waits: `next_frame` skips the voices.
    voices_idle: bool,
    /// One bit for each voice that sounds or waits for its start: the voice
    /// loops of `next_frame` visit only these voices, in index order.
    live: u32,
    /// The frames in a row with no voice and an output under [`QUIET_LEVEL`].
    quiet_frames: u32,
    /// The modulators and the routes of the patch.
    kit: Box<Kit>,
    /// The compiled slots and routes.
    matrix: Box<Matrix>,
    /// Tells if the matrix modulates an envelope time or sustain.
    envelope_mods: bool,
    /// Tells if a route modulates an audio-rate target.
    audio_rate: bool,
    /// The number of voices that the polyphony allows, for the voice source.
    voice_count: usize,
    /// The work arrays of the voices.
    scratch: Scratch,
    /// The release velocity of each note, from 0 to 1.
    release_velocity: [f32; 128],
    /// The audio follower of the voice sum.
    follower: Follower,
    /// The unison copies of each oscillator without modulation.
    copies: [Copies; OSCILLATORS],
    oscs: [OscPlan; OSCILLATORS],
    filters: [FilterPlan; 2],
    /// The number of changes of `copies`.
    generation: u32,
    /// Tells if a voice can have a different left and right signal.
    stereo: bool,
    /// The frames of one control block of a voice: [`CONTROL_FRAMES`], 1 in tests.
    control_frames: u32,
    voices: [SynthVoice; VOICES],
    clock: u64,
    expression: Expression,
    aftertouch: f32,
    note_pressure: [f32; 128],
    note_slide: [f32; 128],
    /// The MPE pitch bend of each note in semitones.
    note_bend: [f32; 128],
    /// The held keys of the mono modes, the newest last.
    held: [u8; 16],
    held_count: usize,
    /// The note of the newest note start, for the glide.
    last_note: Option<f32>,
    random_seed: u32,
    mono_lfos: [Lfo; 2],
    transport: TransportInfo,
    tables: &'static [Wavetable; wavetable::NAMES.len()],
    volume: f32,
    /// The last input and output of the DC blocker on each side.
    dc: [(f32, f32); 2],
    /// The feedback of the DC blocker: a high pass at about 10 Hz.
    dc_pole: f32,
    /// The effect chain after the voices.
    chain: fx::Chain,
    /// Tells if a route modulates a knob of the effect chain.
    fx_modulated: bool,
    /// The frames until the next modulation of the effect chain.
    fx_countdown: u32,
    /// The user table of each oscillator.
    banks: [Option<Arc<WaveBank>>; OSCILLATORS],
    /// The remap curve of each oscillator.
    remaps: [Remap; OSCILLATORS],
    /// The key of the [`WavePatch`]: 0 without one.
    waves_key: u64,
    noise_tables: &'static NoiseTables,
    /// The half-band filter of the oversampled warps.
    warp_taps: Taps,
    /// The voice route.
    route: VoiceRoute,
    /// The delay lines of the comb filters: for each voice, each filter and each side.
    filter_lines: Box<[f32]>,
    /// The phase 106 filter and insert state of each voice.
    more: Box<[VoiceMore]>,
    /// Tells if a filter is a comb filter.
    comb_filters: bool,
}

impl Synth2 {
    /// Make a synth for a sample rate in Hz with parameter values in index order.
    ///
    /// Missing values get the default value. The first synth makes the
    /// wavetables: make it outside the audio thread.
    pub fn new(sample_rate: f32, values: &[f32]) -> Self {
        Self::with_mods(sample_rate, values, &ModPatch::default())
    }

    /// Make a synth like [`Synth2::new`] with the routes and the modulators of `mods`.
    pub fn with_mods(sample_rate: f32, values: &[f32], mods: &ModPatch) -> Self {
        Self::with_patch(sample_rate, values, mods, &WavePatch::default())
    }

    /// Make a synth like [`Synth2::with_mods`] with the user tables and the
    /// remap curves of `waves`. The band-limited copies of a new table take
    /// some time (see [`wavebank::bank`]): call it outside the audio thread.
    pub fn with_patch(
        sample_rate: f32,
        values: &[f32],
        mods: &ModPatch,
        waves: &WavePatch,
    ) -> Self {
        Self::with_route(sample_rate, values, mods, waves, &RoutePatch::default())
    }

    /// Make a synth like [`Synth2::with_patch`] with the voice route `route`.
    /// The route compiles here (see [`route::Schedule::compile`]): call it
    /// outside the audio thread.
    pub fn with_route(
        sample_rate: f32,
        values: &[f32],
        mods: &ModPatch,
        waves: &WavePatch,
        route: &RoutePatch,
    ) -> Self {
        let ramps = Ramps::new(&PARAMS, values, sample_rate);
        let base: [f32; PARAM_COUNT] = std::array::from_fn(|i| ramps.target(i));
        let spans = std::array::from_fn(|i| {
            let info = &PARAMS[i];
            if info.log {
                (info.max / info.min).log2()
            } else {
                info.max - info.min
            }
        });
        let env = |first: usize| {
            Adsr::new(
                sample_rate,
                base[first + ATTACK],
                base[first + DECAY],
                base[first + SUSTAIN],
                base[first + RELEASE],
            )
        };
        let voice = SynthVoice {
            state: NoteState::new(env(AMP_ENV)),
            filter_env: env(FILTER_ENV),
            mod_env: env(MOD_ENV),
            phases: [[0.0; MAX_UNISON]; OSCILLATORS],
            sub_phase: 0.0,
            noise: Noise::new(1),
            filters: [[FilterChannel::default(); 2]; 2],
            lfos: [Lfo::new(0.0, 1); 2],
            age: 0,
            glide: Glide::new(60.0),
            note_bend: crate::SmoothedValue::new(
                0.0,
                crate::SmoothedValue::ramp_samples_for(0.005, sample_rate),
            ),
            random: 0.0,
            lfo_values: [0.0; 2],
            countdown: 0,
            block: VoiceControl::default(),
            pitch_cache: (f32::NAN, 0.0),
            increments: [[0.0; MAX_UNISON]; OSCILLATORS],
            increments_key: [(f32::NAN, 0); OSCILLATORS],
            filter_cache: [(f32::NAN, 0.0, 0.0); 2],
            cutoff_cache: [((f32::NAN, 0.0), 0.0); 2],
            index: 0,
            kit: VoiceMods::default(),
            ramps: [Ramp::default(); AUDIO_TARGETS.len()],
            fresh: true,
            last_mono: [0.0; OSCILLATORS],
            warp_noise: Noise::new(1),
            noise_place: 0.0,
            fresh_route: false,
            over: false,
            over_next: false,
        };
        let mut voices = [voice; VOICES];
        for (index, voice) in voices.iter_mut().enumerate() {
            voice.index = index as u8;
            let seed = 0x9e37_79b9_u32.wrapping_mul(index as u32 + 1);
            voice.noise = Noise::new(seed);
            voice.warp_noise = Noise::new(seed.rotate_left(16) ^ 0x5bd1_e995);
            voice.lfos = [Lfo::new(0.0, seed ^ 0x55), Lfo::new(0.0, seed ^ 0xaa)];
        }
        let mut expression = Expression::new(sample_rate);
        expression.set_bend_range(base[BEND_RANGE]);
        let kit = Box::new(Kit::new(mods));
        let mut synth = Self {
            sample_rate,
            follower: Follower::new(kit.follower(), sample_rate),
            kit,
            matrix: Box::new(Matrix::new()),
            envelope_mods: false,
            audio_rate: false,
            voice_count: VOICES,
            scratch: Scratch {
                mods: [0.0; PARAM_COUNT],
                audio: [0.0; PARAM_COUNT],
                sources: [0.0; SOURCE_COUNT],
                wrapped: [None; MAX_UNISON],
            },
            release_velocity: [0.5; 128],
            copies: [Copies::default(); OSCILLATORS],
            oscs: [OscPlan::default(); OSCILLATORS],
            filters: [FilterPlan::default(); 2],
            generation: 0,
            stereo: true,
            control_frames: CONTROL_FRAMES,
            voices,
            clock: 0,
            expression,
            aftertouch: 0.0,
            note_pressure: [0.0; 128],
            note_slide: [0.0; 128],
            note_bend: [0.0; 128],
            held: [0; 16],
            held_count: 0,
            last_note: None,
            random_seed: 0x2545_f491,
            mono_lfos: [Lfo::new(0.0, 7), Lfo::new(0.0, 11)],
            transport: TransportInfo::default(),
            tables: wavetable::tables(),
            volume: db_to_gain(base[VOLUME]),
            dc: [(0.0, 0.0); 2],
            dc_pole: 1.0 - std::f32::consts::TAU * 10.0 / sample_rate,
            chain: fx::Chain::new(sample_rate, &base),
            fx_modulated: false,
            fx_countdown: 0,
            ramps,
            base,
            spans,
            dirty: false,
            voices_idle: false,
            live: 0,
            quiet_frames: 0,
            banks: waves
                .tables
                .each_ref()
                .map(|table| table.as_deref().map(wavebank::bank)),
            remaps: waves.remaps.each_ref().map(|points| Remap::new(points)),
            waves_key: waves.key(),
            noise_tables: noise::tables(),
            warp_taps: warp_over::taps(),
            route: VoiceRoute::new(route, VOICES, sample_rate),
            // The oversampling can come on at any time: the lines fit twice the rate.
            filter_lines: vec![0.0; VOICES * 4 * comb_line_length(2.0 * sample_rate)]
                .into_boxed_slice(),
            more: vec![VoiceMore::default(); VOICES].into_boxed_slice(),
            comb_filters: false,
        };
        synth.build_matrix();
        synth.refresh();
        synth
    }

    /// The current parameter values in index order (the targets of the ramps).
    pub fn params(&self) -> [f32; PARAM_COUNT] {
        std::array::from_fn(|i| self.ramps.target(i))
    }
}

impl Instrument for Synth2 {
    fn can_sleep(&self) -> bool {
        let effects_on = self.chain.has_tail();
        // The effects must sleep too (see `voices_off`): a reverb or an echo
        // can hold sound in its delay lines while the output is quiet.
        let quiet =
            self.voices_idle && (!effects_on || self.quiet_frames as f32 >= self.sleep_after());
        // A mono LFO runs on in silence: a skipped block would move its phase.
        quiet
            && ![LFO1, LFO2].iter().enumerate().any(|(i, lfo)| {
                self.matrix.uses(Source::Lfo(i as u8)) && self.base[lfo + LFO_MODE] >= 2.0
            })
    }

    fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| !v.state.is_free()).count()
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.voices_idle = false;
        if self.mono() {
            self.mono_note_on(pitch, velocity);
        } else {
            self.poly_note_on(pitch, velocity);
        }
        // A note start can wake any voice: find the live voices again.
        self.live = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, v)| !v.state.amp.is_idle() || v.state.pending.is_some())
            .fold(0, |mask, (index, _)| mask | 1 << index);
    }

    fn note_off_velocity(&mut self, pitch: u8, velocity: u8) {
        self.release_velocity[usize::from(pitch & 127)] = f32::from(velocity.min(127)) / 127.0;
        self.note_off(pitch);
    }

    fn voice_route(&mut self) -> Option<&mut VoiceRoute> {
        Some(&mut self.route)
    }

    fn edit_mods(&mut self, edit: &ModEdit) {
        if self.kit.apply(edit) {
            self.build_matrix();
        }
        if let ModEdit::Follower(settings) = edit {
            self.follower.set(settings, self.sample_rate);
        }
    }

    fn note_off(&mut self, pitch: u8) {
        if self.mono() {
            self.mono_note_off(pitch);
            return;
        }
        instrument::note_off(&mut self.voices, pitch, self.expression.sustain);
        for voice in &mut self.voices {
            if !voice.state.held && !voice.state.sustained && voice.state.note == pitch {
                voice.release_mods();
            }
        }
    }

    fn control(&mut self, kind: ControlKind, value: u16) {
        match kind {
            ControlKind::ChannelPressure => self.aftertouch = kind.normalized(value),
            ControlKind::PolyPressure(pitch) => {
                self.note_pressure[usize::from(pitch & 127)] = kind.normalized(value);
            }
            ControlKind::NoteSlide(pitch) => {
                self.note_slide[usize::from(pitch & 127)] = kind.normalized(value);
            }
            ControlKind::NoteBend(pitch) => {
                let semitones = (kind.normalized(value) * 2.0 - 1.0) * MPE_BEND_RANGE;
                self.note_bend[usize::from(pitch & 127)] = semitones;
                for voice in &mut self.voices {
                    if voice.state.note == pitch && !voice.state.amp.is_idle() {
                        voice.note_bend.set_target(semitones);
                    }
                }
            }
            _ => {
                if self.expression.control(kind, value) {
                    let ended = if self.mono() {
                        let voice = &mut self.voices[0];
                        let ended = voice.state.sustained && self.held_count == 0;
                        voice.state.sustained = false;
                        if ended {
                            voice.state.amp.gate_off();
                        }
                        u64::from(ended)
                    } else {
                        instrument::release_sustained(&mut self.voices)
                    };
                    for (index, voice) in self.voices.iter_mut().enumerate() {
                        if ended & (1 << index) != 0 {
                            voice.release_mods();
                        }
                    }
                }
            }
        }
    }

    fn release_all(&mut self) {
        self.expression.sustain = false;
        self.held_count = 0;
        instrument::release_all(&mut self.voices);
        for voice in &mut self.voices {
            voice.release_mods();
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        let mut parts = 0;
        let base = &mut self.base;
        let moved = self.ramps.advance_each(|index, value| {
            base[index] = value;
            parts |= refresh_parts(index);
        });
        if self.dirty {
            self.refresh();
        } else if moved {
            self.refresh_moved(parts);
        }
        let bend = self.expression.next_semitones();
        let mut mono_lfos = [0.0; 2];
        for (i, lfo_base) in [LFO1, LFO2].into_iter().enumerate() {
            if self.matrix.uses(Source::Lfo(i as u8)) && self.base[lfo_base + LFO_MODE] >= 2.0 {
                mono_lfos[i] = self.mono_lfos[i].next_value(
                    LfoShape::from_step(self.base[lfo_base + LFO_SHAPE]),
                    self.base[lfo_base + LFO_RATE],
                    lfo::sync_beats(self.base[lfo_base + LFO_SYNC]),
                    &self.transport,
                    self.sample_rate,
                );
            }
        }
        let route_gain = self.route.next_gain(self.voices_idle);
        if self.voices_idle {
            return self.voices_off();
        }
        self.quiet_frames = 0;
        // Start the notes of stolen voices after their fast release.
        let mut waiting = self.live;
        while waiting != 0 {
            let index = waiting.trailing_zeros() as usize;
            waiting &= waiting - 1;
            let voice = &mut self.voices[index];
            let waits = voice.state.pending.is_some();
            instrument::start_pending(voice);
            if waits && voice.state.pending.is_none() {
                let held = self.voices.iter().any(|v| v.state.held);
                let from = self.glide_from(held);
                self.begin(index, from);
            }
        }
        let comb_filters = self.comb_filters;
        let (route, mut route_voices) = self.route.current_mut().split();
        let frame = Frame {
            base: &self.base,
            spans: &self.spans,
            matrix: &self.matrix,
            rate: self.sample_rate,
            transport: &self.transport,
            tables: self.tables,
            bend,
            mod_wheel: self.expression.modulation(),
            bend_source: self.expression.bend(),
            aftertouch: self.aftertouch,
            mono_lfos,
            note_pressure: &self.note_pressure,
            note_slide: &self.note_slide,
            note_bend: &self.note_bend,
            copies: &self.copies,
            oscs: &self.oscs,
            filters: &self.filters,
            oversample: self.base[OVERSAMPLE] > 0.0,
            filter_rate: if self.base[OVERSAMPLE] > 0.0 {
                self.sample_rate * 2.0
            } else {
                self.sample_rate
            },
            parallel: self.base[FILTER_ROUTING] > 0.0,
            generation: self.generation,
            stereo: self.stereo,
            control_frames: self.control_frames,
            audio_rate: self.audio_rate,
            kit: &self.kit,
            envelopes: self.envelope_mods,
            release_velocity: &self.release_velocity,
            follower: self.follower.level(),
            voice_count: self.voice_count,
            banks: &self.banks,
            remaps: &self.remaps,
            noise_tables: self.noise_tables,
            warp_taps: &self.warp_taps,
            route,
            comb_filters,
            fx_mods: self.fx_modulated,
        };
        let line = self.filter_lines.len() / VOICES;
        let (mut left, mut right) = (0.0, 0.0);
        let mut live = 0;
        let mut visit = self.live;
        while visit != 0 {
            let index = visit.trailing_zeros() as usize;
            visit &= visit - 1;
            let voice = &mut self.voices[index];
            if voice.state.amp.is_idle() {
                if voice.state.pending.is_some() {
                    live |= 1 << index;
                }
                continue;
            }
            live |= 1 << index;
            let lines = &mut self.filter_lines[index * line..(index + 1) * line];
            let state = route_voices.voice(index);
            let more = &mut self.more[index];
            let (l, r) = voice.render(&frame, &mut self.scratch, lines, more, state);
            left += l;
            right += r;
        }
        if route_gain < 1.0 {
            left *= route_gain;
            right *= route_gain;
        }
        if self.matrix.uses(Source::Follower) {
            self.follower.process(0.5 * (left + right));
        }
        self.live = live;
        self.voices_idle = live == 0;
        if self.fx_modulated {
            self.modulate_chain();
        }
        self.output(left, right)
    }
}

impl Synth2 {
    /// The number of quiet frames with no voice after which the effects sleep.
    fn sleep_after(&self) -> f32 {
        if self.base[DELAY_ON] > 0.0 {
            // An echo can be quiet between two repeats: wait longer than the longest delay.
            QUIET_SECONDS_ECHO * self.sample_rate
        } else {
            QUIET_SECONDS * self.sample_rate
        }
    }

    /// Finish a frame with no voice: the same steps as `next_frame` after the voices.
    ///
    /// When the tails of the effects are under [`QUIET_LEVEL`] for long enough, the
    /// effects sleep: the frame is silence and costs only the transport step.
    fn voices_off(&mut self) -> (f32, f32) {
        if self.quiet_frames as f32 >= self.sleep_after() {
            self.transport = self.transport.advanced(1);
            return (0.0, 0.0);
        }
        let (left, right) = self.output(0.0, 0.0);
        if left.abs() < QUIET_LEVEL && right.abs() < QUIET_LEVEL {
            self.quiet_frames += 1;
        } else {
            self.quiet_frames = 0;
        }
        (left, right)
    }

    /// Finish a frame from the sum of the voices: the transport step, the
    /// volume, the DC filter and the effects.
    fn output(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.transport = self.transport.advanced(1);
        let gain = VOICE_GAIN * self.volume;
        // Hard sync and narrow pulses give a DC part: the high pass takes it away.
        let mut out = [left * gain, right * gain];
        for (sample, (input, output)) in out.iter_mut().zip(&mut self.dc) {
            *output = *sample - *input + self.dc_pole * *output;
            *input = *sample;
            *sample = *output;
        }
        self.chain.process(out[0], out[1], &self.base)
    }
}

impl Device for Synth2 {
    fn set_param(&mut self, index: usize, value: f32) {
        if !self.ramps.set(index, value) {
            return;
        }
        self.dirty = true;
        match index {
            i if (AMP_ENV..MOD_ENV + ENV_PARAMS).contains(&i) => self.update_envelopes(),
            i if (MATRIX..VOICE_MODE).contains(&i) || (SLOT_ON1..FX_SLOT1).contains(&i) => {
                self.build_matrix();
            }
            VOICE_MODE => self.release_all(),
            BEND_RANGE => self
                .expression
                .set_bend_range(self.ramps.target(BEND_RANGE)),
            i if fx::is_chain_param(i) => {
                let params = self.params();
                self.chain.set(i, params[i], &params);
            }
            _ => {}
        }
    }

    /// Add the instrument signal to the input.
    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (l, r) = self.next_frame();
        (left + l, right + r)
    }

    fn set_tempo(&mut self, bpm: f64) {
        self.chain.set_tempo(bpm);
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
        self.chain.set_transport(transport);
    }

    fn reset(&mut self) {
        self.release_all();
        self.chain.reset();
    }

    /// The key of the user tables and the remap curves: a graph swap keeps
    /// the running synth only for the same tables.
    fn instance_key(&self) -> u64 {
        self.waves_key
    }
}

impl Synth2 {
    /// Give the voice route that plays (for tests and the window).
    pub fn route(&self) -> &RouteData {
        self.route.current()
    }
}

#[cfg(test)]
mod tests;
