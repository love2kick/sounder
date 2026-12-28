//! One plugin instance on the UI thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sounder_dsp::Instrument;
use sounder_model::{PluginFormat, PluginParam};

use super::running::RunningPlugin;
use super::start::StartRequest;

/// One plugin instance on the UI thread.
pub(super) struct Record {
    pub(super) key: u64,
    pub(super) plugin_id: String,
    pub(super) format: PluginFormat,
    pub(super) sample_rate: u32,
    /// The total latency of the processor (block and plugin latency).
    pub(super) latency: u32,
    /// The plugin in this process or in a plugin process.
    pub(super) plugin: Box<dyn RunningPlugin>,
    /// The parameters of the device.
    pub(super) params: Vec<PluginParam>,
    /// The processor sets this flag to `false` when the render graph drops it.
    alive: Arc<AtomicBool>,
    /// Tells if the plugin has a window for this system.
    pub(super) has_window: bool,
    /// Tells if the plugin has a side-chain input.
    pub(super) sidechain: bool,
    /// Tells if the processor takes the audio input of the track (an
    /// instrument with an input port). The stand-in of a swap tells the same.
    pub(super) takes_input: bool,
    /// The last state that a second instance changed to the values of the project.
    pub(super) base: Option<BaseState>,
}

/// A state with the values of the project, and what it came from.
pub(super) struct BaseState {
    pub(super) live: Vec<u8>,
    pub(super) moved: Vec<(usize, f32)>,
    pub(super) state: Vec<u8>,
}

impl Record {
    /// Make the record of `plugin`, which runs for `request`. `processor` is its processor, and
    /// `alive` the flag of the processor.
    pub(super) fn new(
        request: &StartRequest<'_>,
        format: PluginFormat,
        processor: &impl Instrument,
        alive: Arc<AtomicBool>,
        plugin: Box<dyn RunningPlugin>,
    ) -> Self {
        Self {
            key: processor.instance_key(),
            plugin_id: request.plugin.id.clone(),
            format,
            sample_rate: request.sample_rate,
            latency: processor.latency(),
            plugin,
            params: request.plugin.params.clone(),
            alive,
            has_window: false,
            sidechain: false,
            takes_input: processor.takes_audio_input(),
            base: None,
        }
    }

    pub(super) fn isolated(&self) -> bool {
        self.plugin.remote().is_some()
    }

    /// Tell if the processor lives: in the render graph, or on its way there or back.
    pub(super) fn has_processor(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }
}
