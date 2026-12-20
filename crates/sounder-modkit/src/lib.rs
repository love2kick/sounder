//! The Mod kit: one modulation system for the Sounder synths.
//!
//! A synth with the kit has modulation sources ([`Source`]) and a list of
//! routes ([`Route`]) from a source to a parameter of the synth or to the
//! amount of another route. The list has no fixed slots: [`ModPatch`] keeps
//! any number of routes up to [`MAX_ROUTES`], the real-time limit.
//!
//! The parts:
//!
//! - [`source`]: the sources and their value ranges.
//! - [`route`]: a route with an amount, a polarity, a curve and an aux source.
//! - [`matrix`]: the compiled routes that run once for each control block of
//!   a voice, and [`matrix::Ramp`] for the audio-rate targets.
//! - [`lfo`]: LFOs with a drawn shape (points, curves, steps), sync, one-shot
//!   and envelope modes, a delay and a rise.
//! - [`envelope`]: DAHDSR envelopes with a curve for each segment.
//! - [`performer`]: the step sequencer lanes ("performer").
//! - [`follower`]: the audio follower.
//! - [`patch`]: the saved form of all of it ([`ModPatch`]), the small edits
//!   that the audio thread applies ([`ModEdit`]), and the fixed-size copy
//!   that a synth keeps ([`Kit`]).
//! - [`voice`]: the modulator state of one voice ([`VoiceMods`]).
//!
//! Real-time rules: the types that the audio thread uses ([`Kit`],
//! [`Matrix`], [`VoiceMods`], [`ModEdit`]) have a fixed size. Nothing in the
//! audio thread allocates. The user interface thread makes the edits with
//! [`ModPatch::diff`] and sends them to the engine.
//!
//! The kit is a crate of its own: the project model (`sounder-model`) saves a
//! [`ModPatch`] and has no DSP code, and the synths (`sounder-dsp` for Synth
//! v2, the plugins through `sounder-synths`) run it.

pub mod curve;
pub mod envelope;
pub mod follower;
pub mod lfo;
pub mod matrix;
pub mod patch;
pub mod performer;
pub mod route;
pub mod source;
pub mod voice;

pub use envelope::{Dahdsr, EnvDef};
pub use follower::{Follower, FollowerSettings};
pub use lfo::{LfoDef, LfoMode, LfoSettings, Point, Shape};
pub use matrix::{MAX_ROUTES, MAX_TARGETS, Matrix, Ramp};
pub use patch::{Kit, ModEdit, ModPatch};
pub use performer::{Lane, LaneDef, LaneMode, LaneSettings, Step};
pub use route::{Route, Target};
pub use source::{SOURCE_COUNT, Source, SourceValues};
pub use voice::{VoiceContext, VoiceMods};
