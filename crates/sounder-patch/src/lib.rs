//! The modular patch system of Sounder: "Sounder Patch".
//!
//! A patch is a graph of modules (oscillators, filters, envelopes, math,
//! logic, delays, effects, "Core" code) and cables. The user builds an
//! instrument or an effect from it.
//!
//! - [`model`]: the patch as data (modules, cables, sub-patches), and the
//!   edits of the console and the window.
//! - [`library`]: the module kinds with their ports and parameters.
//! - [`compile`]: the compiler on the UI thread. It flattens the sub-patches,
//!   checks the cables, finds the rates and the voices, and gives a flat
//!   schedule ([`compile::Program`]).
//! - [`core`]: the "Core" block language for DSP code, with an interpreter.
//! - [`runtime`]: the engine that runs a program, and the instrument and
//!   effect devices. The audio thread does not allocate or lock.
//! - [`panel`]: the panel of a patch (knobs, sliders, buttons, displays).
//! - [`probe`]: the module outputs that the engine sends to the displays.
//! - [`file`]: the `.sounderpatch` files (RON with a version).
//! - [`factory`]: the factory patches, built through the edit API.

pub mod compile;
pub mod core;
pub mod factory;
pub mod file;
pub mod library;
pub mod model;
pub mod panel;
pub mod probe;
pub mod runtime;

pub use compile::{Analysis, CompileError, Program, analyze, compile};
pub use library::ModuleKind;
pub use model::{Cable, Graph, Module, ModuleId, Patch, PatchKind, Voicing};
pub use runtime::{PatchEffect, PatchSynth};

/// The largest number of frames of one process call.
pub const BLOCK: usize = 64;
