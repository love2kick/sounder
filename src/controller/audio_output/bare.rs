//! An engine without an audio device for the tests that measure the audio thread: the
//! controller sends its commands and graphs to it as to the engine of a device.

use sounder_engine::{Engine, EngineHandle};

use crate::controller::Controller;

/// The controller side of an engine that a test drives.
pub(super) struct BareEngine {
    pub(super) engine: EngineHandle,
    /// The sample rate in Hz.
    pub(super) sample_rate: u32,
}

impl Controller {
    /// Make an engine with the project and the worker threads for a test that calls
    /// `Engine::process` itself, in blocks of `block` frames at most. The controller
    /// sends all changes to it from now on.
    pub(crate) fn start_bare_engine(&mut self, sample_rate: u32, block: u32) -> Engine {
        self.plugins.set_audio_block(block);
        let (mut engine, mut handle) = Engine::new(sample_rate as f32, &self.settings);
        engine.set_midi_clock(self.midi.clock());
        engine.set_wake(self.wake.clone());
        self.midi.connect_engine(&mut handle);
        engine.set_graph(self.compile_graph(sample_rate));
        engine.set_worker_pool(self.output.pool.clone());
        engine.set_monitor(self.monitor_state(sample_rate));
        self.output.bare = Some(BareEngine {
            engine: handle,
            sample_rate,
        });
        self.start_waiting_imports(sample_rate);
        self.keys.engine_restarted();
        self.sync_keys();
        self.send_scope();
        self.send_traced();
        engine
    }

    /// Forget the engine of [`Self::start_bare_engine`]. Stop its thread first.
    pub(crate) fn stop_bare_engine(&mut self) {
        self.output.bare = None;
    }

    /// The number of render graphs that the controller made since the start, for a measuring test.
    pub(crate) fn graph_builds(&self) -> usize {
        self.rebuilds.len()
    }
}
