//! Real-time safety tests: the engine must not allocate or free memory in `process`.
//!
//! The global allocator of this test binary stops the process if code inside
//! `assert_no_alloc` allocates.
//!
//! The check runs only in debug builds: the feature `disable_release` of
//! `assert_no_alloc` removes it from release builds.
#![cfg(debug_assertions)]

use std::sync::Arc;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_core::buffer::AudioBuffer;
use sounder_core::stream::{STREAM_CHUNK_FRAMES, StreamCache};
use sounder_core::time::TimeSignature;
use sounder_dsp::effects::{compressor, distortion, echo, eq, reverb};
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, ClipSource, Command, DeviceKind, Engine,
    EngineSettings, LaunchMode, LoopRange, Quantization, Reference, Status, TrackId, WorkerPool,
    compile, device_params,
};
use sounder_model::{
    AutomationTarget, ClipModel, ModulationTarget, Project, SlotClip, SlotModel, TimelineContent,
};

mod devices;
mod instruments;
mod playback;
mod projects;

use projects::*;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SAMPLE_RATE: f32 = 48_000.0;
