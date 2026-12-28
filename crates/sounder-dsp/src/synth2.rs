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

use sounder_core::level::db_to_gain;
use sounder_core::midi::ControlKind;
use sounder_core::route::RoutePatch;
use sounder_core::wave::WavePatch;

use crate::device::Device;
use crate::effects::Ramps;
use crate::filter::comb_line_length;
use crate::filter::kind::FilterKind;
use crate::instrument::{self, Expression, Instrument};
use crate::lfo::{self, Lfo, LfoShape};
use crate::transport::TransportInfo;
use frame::Frame;
use note_values::NoteValues;
use notes::HeldKeys;
use output::DcBlocker;
use plans::{ModUses, Plans, refresh_parts};
use route::{RouteData, VoiceRoute};
use sounder_modkit::{Follower, Kit, Matrix, ModEdit, ModPatch, Source};
use tables::Tables;
use voice::{Scratch, SynthVoice, VoiceMore};

mod classic;
mod display;
mod filters;
mod frame;
pub mod fx;
pub mod insert;
pub mod noise;
mod note_values;
mod notes;
mod osc;
mod osc_run;
mod output;
mod param_table;
mod params;
mod plans;
mod refresh;
pub mod route;
mod tables;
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
    /// The settings of the oscillators and the filters without modulation.
    plans: Plans,
    volume: f32,
    /// The modulators and the routes of the patch.
    kit: Box<Kit>,
    /// The compiled slots and routes.
    matrix: Box<Matrix>,
    /// The parts that the matrix modulates.
    uses: ModUses,
    mono_lfos: [Lfo; 2],
    /// The audio follower of the voice sum.
    follower: Follower,
    transport: TransportInfo,
    tables: Tables,

    voices: [SynthVoice; VOICES],
    /// The phase 106 filter and insert state of each voice.
    more: Box<[VoiceMore]>,
    /// The delay lines of the comb filters: for each voice, each filter and each side.
    filter_lines: Box<[f32]>,
    /// The voice route.
    route: VoiceRoute,
    /// The work arrays of the voices.
    scratch: Scratch,
    /// One bit for each voice that sounds or waits for its start: the voice
    /// loops of `next_frame` visit only these voices, in index order.
    live: u32,
    /// Tells that no voice sounds and no voice waits: `next_frame` skips the voices.
    voices_idle: bool,
    /// The number of voices that the polyphony allows, for the voice source.
    voice_count: usize,
    /// The frames of one control block of a voice: [`CONTROL_FRAMES`], 1 in tests.
    control_frames: u32,

    expression: Expression,
    /// The controllers of each note and the aftertouch.
    notes: NoteValues,
    /// The held keys of the mono modes.
    held: HeldKeys,
    /// The note of the newest note start, for the glide.
    last_note: Option<f32>,
    clock: u64,
    random_seed: u32,

    dc: DcBlocker,
    /// The effect chain after the voices.
    chain: fx::Chain,
    /// The frames until the next modulation of the effect chain.
    fx_countdown: u32,
    /// The frames in a row with no voice and a silent output.
    quiet_frames: u32,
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
    /// some time (see [`wavebank::bank`](crate::wavebank::bank)): call it outside the audio thread.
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
        let mut expression = Expression::new(sample_rate);
        expression.set_bend_range(base[BEND_RANGE]);
        let kit = Box::new(Kit::new(mods));
        let mut synth = Self {
            sample_rate,
            dirty: false,
            plans: Plans::new(),
            volume: db_to_gain(base[VOLUME]),
            follower: Follower::new(kit.follower(), sample_rate),
            kit,
            matrix: Box::new(Matrix::new()),
            uses: ModUses::default(),
            mono_lfos: [Lfo::new(0.0, 7), Lfo::new(0.0, 11)],
            transport: TransportInfo::default(),
            tables: Tables::new(waves),
            voices: SynthVoice::all(sample_rate, &base),
            more: vec![VoiceMore::default(); VOICES].into_boxed_slice(),
            // The oversampling can come on at any time: the lines fit twice the rate.
            filter_lines: vec![0.0; VOICES * 4 * comb_line_length(2.0 * sample_rate)]
                .into_boxed_slice(),
            route: VoiceRoute::new(route, VOICES, sample_rate),
            scratch: Scratch::new(),
            live: 0,
            voices_idle: false,
            voice_count: VOICES,
            control_frames: CONTROL_FRAMES,
            expression,
            notes: NoteValues::new(),
            held: HeldKeys::default(),
            last_note: None,
            clock: 0,
            random_seed: 0x2545_f491,
            dc: DcBlocker::new(sample_rate),
            chain: fx::Chain::new(sample_rate, &base),
            fx_countdown: 0,
            quiet_frames: 0,
            ramps,
            base,
            spans,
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
        self.notes.set_release_velocity(pitch, velocity);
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
        self.notes.set(kind, value);
        match kind {
            ControlKind::NoteBend(pitch) => self.bend_note(pitch),
            ControlKind::ChannelPressure
            | ControlKind::PolyPressure(_)
            | ControlKind::NoteSlide(_) => {}
            _ => {
                if self.expression.control(kind, value) {
                    self.release_sustained();
                }
            }
        }
    }

    fn release_all(&mut self) {
        self.expression.sustain = false;
        self.held.clear();
        instrument::release_all(&mut self.voices);
        for voice in &mut self.voices {
            voice.release_mods();
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        self.advance_params();
        let bend = self.expression.next_semitones();
        let mono_lfos = self.next_mono_lfos();
        let route_gain = self.route.next_gain(self.voices_idle);
        if self.voices_idle {
            return self.voices_off();
        }
        self.quiet_frames = 0;
        self.start_waiting();
        let (mut left, mut right) = self.next_voices(bend, mono_lfos);
        if route_gain < 1.0 {
            left *= route_gain;
            right *= route_gain;
        }
        if self.matrix.uses(Source::Follower) {
            self.follower.process(0.5 * (left + right));
        }
        self.voices_idle = self.live == 0;
        if self.uses.effects {
            self.modulate_chain();
        }
        self.output(left, right)
    }
}

impl Synth2 {
    /// Move the ramps of the parameters one frame and refresh what follows from them.
    fn advance_params(&mut self) {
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
    }

    /// Give the next values of the LFOs that all voices share. An LFO without
    /// the mono mode or a route stays and gives 0.
    fn next_mono_lfos(&mut self) -> [f32; 2] {
        let mut values = [0.0; 2];
        for (i, lfo_base) in [LFO1, LFO2].into_iter().enumerate() {
            if self.matrix.uses(Source::Lfo(i as u8)) && self.base[lfo_base + LFO_MODE] >= 2.0 {
                values[i] = self.mono_lfos[i].next_value(
                    LfoShape::from_step(self.base[lfo_base + LFO_SHAPE]),
                    self.base[lfo_base + LFO_RATE],
                    lfo::sync_beats(self.base[lfo_base + LFO_SYNC]),
                    &self.transport,
                    self.sample_rate,
                );
            }
        }
        values
    }

    /// Give the sum of the next frame of all voices and find the voices that
    /// live on. `bend` is the pitch bend in semitones.
    fn next_voices(&mut self, bend: f32, mono_lfos: [f32; 2]) -> (f32, f32) {
        let (route, mut route_voices) = self.route.current_mut().split();
        let oversample = self.base[OVERSAMPLE] > 0.0;
        let frame = Frame {
            base: &self.base,
            spans: &self.spans,
            matrix: &self.matrix,
            uses: self.uses,
            kit: &self.kit,
            plans: &self.plans,
            tables: &self.tables,
            route,
            rate: self.sample_rate,
            filter_rate: if oversample {
                self.sample_rate * 2.0
            } else {
                self.sample_rate
            },
            oversample,
            parallel: self.base[FILTER_ROUTING] > 0.0,
            control_frames: self.control_frames,
            voice_count: self.voice_count,
            transport: &self.transport,
            bend,
            mod_wheel: self.expression.modulation(),
            bend_source: self.expression.bend(),
            notes: &self.notes,
            mono_lfos,
            follower: self.follower.level(),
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
        self.live = live;
        (left, right)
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
        self.tables.key()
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
