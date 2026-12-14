//! Real-time audio engine of Sounder: render graph, transport, clip playback
//! and mixer.
//!
//! The audio thread runs the code of this crate. It must not allocate memory,
//! lock a mutex or do I/O.
//!
//! The engine and the UI thread talk through two lock-free queues:
//!
//! 1. The command queue sends [`Command`] values from the UI thread to the engine.
//! 2. The status queue sends [`Status`] values from the engine to the UI thread.
//!
//! [`Engine::new`] makes the engine and the [`EngineHandle`] with the other
//! ends of the two queues.

mod engine;

pub use engine::{Command, Engine, EngineHandle, MAX_FREQUENCY, MIN_FREQUENCY, Status, ToneParams};
