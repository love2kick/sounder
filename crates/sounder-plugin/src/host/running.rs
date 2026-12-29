//! What the host needs from a plugin that runs: the trait [`RunningPlugin`]. Its three forms are
//! a CLAP plugin (`clap_plugin`), a VST3 plugin (`vst3_plugin`) and a plugin process
//! (`remote_plugin`).

use std::time::{Duration, Instant};

use sounder_model::PluginParam;

use crate::PluginError;
use crate::isolation::Remote;
use crate::processor::{BLOCK_FRAMES, ParamChange};
use crate::window::{Desktop, WindowRequest};

/// In this time after its activation, a plugin only reports the latency that it
/// has from the start (see [`Age::is_new_latency`]).
const START_TIME: Duration = Duration::from_secs(2);

/// A plugin that runs, on the UI thread. The render graph has its processor.
///
/// The audio thread never uses this trait.
pub(super) trait RunningPlugin {
    /// Give the plugin state with the values that play now. A crashed plugin
    /// process gives its last state.
    fn live_state(&mut self) -> Option<Vec<u8>>;

    /// Give the plugin state for the values `base` of the project. Only a plugin process puts
    /// the values into the state itself: the other forms give the values that play now.
    fn state_for(&mut self, _base: &[f32]) -> Option<Vec<u8>> {
        self.live_state()
    }

    /// Load a state (a preset). Give the values after it, in the order of `params`, the
    /// parameters of the device.
    fn load_state(&mut self, state: &[u8], params: &[PluginParam])
    -> Result<Vec<f32>, PluginError>;

    /// Give the parameters whose value in the plugin is not the value in
    /// `base` (the values of the project): index and base value. A plugin
    /// process does this work itself.
    fn moved(&self, base: &[f32]) -> Vec<(usize, f32)>;

    /// Give the parameter changes that the plugin made since the last call.
    fn take_changes(&mut self) -> Vec<ParamChange>;

    /// Do the regular work of the UI thread. `latency` is the latency of the processor, `hang`
    /// the longest time that a plugin process can wait for one block.
    fn poll(&mut self, latency: u32, hang: Duration) -> News;

    /// Do the work of the open window.
    fn pump_window(&mut self) -> WindowTurn;

    /// Find out if a VST3 plugin has a window. `None` if the answer comes later or the plugin
    /// needs no such question.
    fn find_window(&mut self, _desktop: &Desktop) -> Option<bool> {
        None
    }

    /// Tell if the window of the plugin is open.
    fn window_open(&self) -> bool;

    /// Open the window of the plugin, or bring it to the front.
    fn open_window(&mut self, request: &WindowRequest<'_>) -> Result<(), PluginError>;

    /// Close the window of the plugin. Give its place on the screen if this
    /// process knows it.
    fn close_window(&mut self) -> Option<(i32, i32)>;

    /// Deactivate the plugin after its processor is dropped. Give `false` if it cannot go yet.
    fn deactivate(&mut self) -> bool;

    /// Give the step that the sequencer of a Sounder synth plays now.
    fn live_step(&self) -> Option<usize> {
        None
    }

    /// Read the live values of a Sounder synth into `out` and give the count of their write. A
    /// plugin in its own process has none.
    fn live_values(&self, _out: &mut [f32]) -> Option<u32> {
        None
    }

    /// Give a VST3 controller the new value of `param`. The other forms need no call.
    fn show_value(&mut self, _param: &PluginParam, _value: f32) {}

    /// Give the values of a VST3 controller, in the order of `params`.
    fn controller_values(&self, _params: &[PluginParam]) -> Option<Vec<f32>> {
        None
    }

    /// Give the plugin process, or `None` for a plugin in this process.
    fn remote(&self) -> Option<&Remote> {
        None
    }
}

/// The news of one [`RunningPlugin::poll`].
#[derive(Default)]
pub(super) struct News {
    /// The user pressed Space in the window.
    pub(super) space: bool,
    /// The window closed at this place on the screen.
    pub(super) place: Option<(i32, i32)>,
    /// The plugin needs a new instance.
    pub(super) restart: bool,
    /// The plugin process stopped now. The text tells why.
    pub(super) crash: Option<String>,
    /// The late answer of a plugin process to [`RunningPlugin::find_window`].
    pub(super) has_window: Option<bool>,
    /// The windows that did not open, with the reasons.
    pub(super) failures: Vec<String>,
}

/// The result of [`RunningPlugin::pump_window`].
#[derive(Default)]
pub(super) struct WindowTurn {
    /// The user pressed Space in the window.
    pub(super) space: bool,
    /// The window closed at this place on the screen.
    pub(super) place: Option<(i32, i32)>,
    /// The next poll has news, for example a new value of a parameter.
    pub(super) news: bool,
}

/// The time of the activation of a plugin.
pub(super) struct Age(Instant);

impl Age {
    /// Start the time now.
    pub(super) fn start() -> Self {
        Self(Instant::now())
    }

    /// Tell if a report of the plugin latency `now` needs a new graph, for a plugin in a
    /// processor with the latency `latency`.
    ///
    /// Many plugins set their latency in the activation and report it as a change a
    /// moment later, on the main thread. The graph has this latency already. A
    /// restart makes a new instance that asks again: the plugin would start
    /// again without an end, and its window would never stay open.
    pub(super) fn is_new_latency(&self, now: u32, latency: u32) -> bool {
        self.0.elapsed() > START_TIME || now + BLOCK_FRAMES as u32 != latency
    }
}
