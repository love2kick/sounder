//! The messages between Sounder and a plugin process: one RON line for each.

use serde::{Deserialize, Serialize};
use sounder_model::{PluginParam, PluginRef};

use crate::catalog::PluginInfo;
use crate::processor::ParamChange;
use crate::window::Desktop;

/// A request from Sounder to the plugin process.
///
/// Each line on the pipe is `(id, request)`. The plugin process answers with
/// `(id, reply)` with the same ID. A message that is not an answer
/// ([`Reply::Change`], [`Reply::Window`], [`Reply::Restart`]) has the ID 0. Sounder starts the
/// plugin process from its own program file, so both sides always use the
/// same form of the lines.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Request {
    /// Load and start the plugin.
    Start(Box<StartPlugin>),
    /// Give the plugin state: with these parameter values of the project
    /// ([`PluginHost::base_state`]), or with the values that play now (`None`).
    SaveState(Option<Vec<f32>>),
    /// Load a state (a preset) and give the parameter values after it.
    LoadState(Vec<u8>),
    /// Find out if a VST3 plugin has a window. The answer is a [`Reply::Window`]
    /// with [`WindowMessage::Exists`].
    FindWindow(Desktop),
    /// Open the window of the plugin, or bring it to the front. The answer is
    /// a [`Reply::Window`].
    OpenWindow(OpenWindow),
    /// Close the window of the plugin.
    CloseWindow,
    /// Stop the process.
    Quit,
}

/// The window to open in a plugin process.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct OpenWindow {
    pub(super) title: String,
    pub(super) desktop: Desktop,
    pub(super) place: Option<(i32, i32)>,
}

/// News of the window of a plugin process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum WindowMessage {
    /// The plugin has a window (`true`) or none.
    Exists(bool),
    /// The window is open.
    Opened,
    /// The window closed at this place on the screen.
    Closed(Option<(i32, i32)>),
    /// The window did not open.
    Failed(String),
    /// The user pressed Space in the window.
    Space,
}

/// The plugin to start in a plugin process.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StartPlugin {
    /// The catalog entry of the plugin: the file and the ID.
    pub(crate) info: PluginInfo,
    /// The plugin with its parameter list and state.
    pub(crate) plugin: PluginRef,
    /// The parameter values of the project, in index order.
    pub(crate) params: Vec<f32>,
    pub(crate) sample_rate: u32,
    /// Tells if the plugin is an instrument (else an effect).
    pub(crate) instrument: bool,
}

/// An answer or a message of the plugin process.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Reply {
    /// The plugin runs. `latency` is the latency of the processor in Sounder.
    Started(Box<StartedPlugin>),
    /// The plugin state.
    State(Option<Vec<u8>>),
    /// The parameter values, in index order.
    Values(Vec<f32>),
    /// The request is done.
    Done,
    /// The request failed.
    Failed(String),
    /// The plugin changed a parameter itself (not an answer).
    Change(ParamChange),
    /// News of the window (not an answer).
    Window(WindowMessage),
    /// The plugin asked for a restart, for example for a new latency (not an answer).
    Restart,
}

/// The facts of a started plugin in a plugin process.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StartedPlugin {
    /// The latency of the processor in Sounder: the plugin and one block.
    pub(crate) latency: u32,
    /// Tells if a CLAP plugin has a window. A VST3 plugin tells it later
    /// ([`Request::FindWindow`]).
    pub(crate) window: bool,
    /// Tells if an instrument takes the audio input of its track (an input port).
    pub(crate) input: bool,
    /// A new description of the parameter list, if the project has an older form.
    pub(crate) params: Option<Vec<PluginParam>>,
}
