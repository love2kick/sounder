//! Real-time audio engine of Sounder: render graph, transport, clip playback
//! and mixer.
//!
//! The audio thread runs the code of this crate. It must not allocate memory,
//! lock a mutex or do I/O.
//!
//! The engine and the UI thread talk through three lock-free queues:
//!
//! 1. The command queue sends [`Command`] values from the UI thread to the engine.
//! 2. The status queue sends [`Status`] values from the engine to the UI thread.
//! 3. The return queue sends old render graphs back to the UI thread, which frees them.
//! 4. The MIDI input queue sends timed MIDI messages from the input threads to
//!    the engine, and the MIDI output queue sends MIDI messages to the output thread.
//!
//! [`Engine::new`] makes the engine and the [`EngineHandle`] with the other
//! ends of the queues. [`compile`] makes a [`RenderGraph`] from the project model.

mod automation;
mod chain_patch;
mod clip;
mod devices;
mod engine;
mod graph;
mod impulse;
mod input;
mod level;
mod metronome;
mod midi;
mod midi_clock;
mod midi_fx;
mod midi_player;
mod mixer;
mod modulation;
mod monitor;
mod note_repeat;
mod offline;
mod pad_sound;
mod plugins;
mod preview;
mod rack;
mod resample;
mod routing;
mod scenes;
mod session;
mod trace;
mod transport;
mod workers;

pub use automation::instrument_params;
pub use clip::{ClipPlayer, TransportFrame};
pub use devices::{IdleParam, device_latency, device_params, idle_param, param_changes_latency};
pub use engine::{
    BlockStatus, Command, DeviceStatus, Engine, EngineHandle, EngineSettings, InstrumentStatus,
    MAX_FREQUENCY, MIN_FREQUENCY, PadHits, Status, ToneParams,
};
pub use graph::{KeysInput, RenderGraph, compile, compile_with};
pub use impulse::{Impulse, ImpulseKey, impulses, prepare_impulse};
pub use input::InputStats;
pub use midi::{
    ALL_PORTS, MidiBytes, MidiClock, MidiMessage, MpeInput, MpeOutput, NO_PORT, TimedMidi,
};
pub use midi_clock::ClockSettings;
pub use midi_fx::midi_effect_params;
pub use midi_fx::trace::{ArpNow, HeldNotes, MidiNote, MidiNow, MidiPoint};
/// The values of the MIDI effects, and what they do with a note.
pub mod midi_effects {
    pub use crate::midi_fx::{arp, chord, length, random, scale, velocity};
}
pub use mixer::{ChannelParam, MeterLevels};
pub use monitor::{MonitorState, MonitorStatus, Reference};
pub use offline::{RenderSettings, render, render_with};
pub use pad_sound::{MAX_PAD_SECONDS, PAD_NOTE_SECONDS, PadSound};
pub use plugins::{
    MissingPlugin, NoPlugins, PluginProvider, instrument_model_params, model_params, plugin_params,
};
pub use resample::{MAX_RESAMPLE, ResampleSet, ResampleSource};
pub use scenes::{OrderStatus, SceneStatus};
pub use session::{FULL_VELOCITY, FinishedRecording, LaneStatus, Queued, Source};
pub use sounder_dsp::loudness::Loudness;
pub use sounder_dsp::{
    BANK_BANDS, BandLevel, BankLevels, GateState, Grain, Movement, Playback, ReadHead, RepeatState,
    RunningRepeat, SidePowers, SmallLevel, SoundParts, StereoParts, TRACE_BANDS, TRACE_GRAINS,
    TracePoint,
};
pub use sounder_model::{
    ChannelTarget, ClipParams, ClipSource, DEFAULT_FADE_SECONDS, DeviceId, DeviceKind, DeviceModel,
    InstrumentKind, LaunchMode, Quantization, RecordedEvent, ReturnId, TrackId,
};
pub use trace::{MAX_TRACED, TracedDevices};
pub use transport::{Beat, LoopRange, Transport};
pub use workers::WorkerPool;
