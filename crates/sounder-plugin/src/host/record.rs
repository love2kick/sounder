//! One plugin instance on the UI thread and the place where it runs.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use clack_host::prelude::*;
use sounder_model::{PluginFormat, PluginParam};

use super::STATE_TIMEOUT;
use super::clap_calls::save_state;
use super::clap_handlers::SounderHost;
use crate::clap_gui::ClapWindowState;
use crate::isolation::{Remote, RemoteProcessor};
use crate::processor::{KnownValues, ParamChange, PluginProcessor};
use crate::vst3::Vst3Instance;

/// Where a plugin instance runs.
pub(super) enum Backend {
    /// A CLAP plugin in the Sounder process.
    Local {
        instance: PluginInstance<SounderHost>,
        changes: rtrb::Consumer<ParamChange>,
        known: Arc<KnownValues>,
        /// The open window of the plugin.
        window: Option<Box<ClapWindowState>>,
        /// The time of the activation.
        started: Instant,
    },
    /// A VST3 plugin in the Sounder process.
    Vst3 {
        instance: Box<Vst3Instance>,
        changes: rtrb::Consumer<ParamChange>,
        known: Arc<KnownValues>,
        /// The time of the activation.
        started: Instant,
    },
    /// In a plugin process.
    Remote(Box<Remote>),
}

/// The processor of a new or running instance.
pub(super) enum Started {
    Local(PluginProcessor),
    Remote(Box<RemoteProcessor>),
}

/// One plugin instance on the UI thread.
pub(super) struct Record {
    pub(super) key: u64,
    pub(super) plugin_id: String,
    pub(super) format: PluginFormat,
    pub(super) sample_rate: u32,
    /// The total latency of the processor (block and plugin latency).
    pub(super) latency: u32,
    pub(super) backend: Backend,
    /// The parameters of the device.
    pub(super) params: Vec<PluginParam>,
    pub(super) alive: Arc<AtomicBool>,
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
    pub(super) fn isolated(&self) -> bool {
        matches!(self.backend, Backend::Remote(_))
    }

    /// Give the plugin state with the values that play now. A crashed plugin
    /// process gives its last state.
    pub(super) fn live_state(&mut self) -> Option<Vec<u8>> {
        match &mut self.backend {
            Backend::Local { instance, .. } => save_state(instance),
            Backend::Vst3 { instance, .. } => instance.save_state(),
            Backend::Remote(remote) => remote.state(None, STATE_TIMEOUT),
        }
    }

    /// Tell if the window of the plugin is open.
    pub(super) fn window_open(&self) -> bool {
        match &self.backend {
            Backend::Local { window, .. } => window.is_some(),
            Backend::Vst3 { instance, .. } => instance.window_open(),
            Backend::Remote(remote) => remote.window_open(),
        }
    }

    /// Close the window of the plugin. Give its place on the screen if this
    /// process knows it.
    pub(super) fn close_window(&mut self) -> Option<(i32, i32)> {
        match &mut self.backend {
            Backend::Local {
                instance, window, ..
            } => window.take()?.close(instance),
            Backend::Vst3 { instance, .. } => instance.close_window(),
            Backend::Remote(remote) => {
                remote.close_window();
                None
            }
        }
    }

    /// Give the parameters whose value in the plugin is not the value in
    /// `base` (the values of the project): index and base value. A plugin
    /// process does this work itself.
    pub(super) fn moved(&self, base: &[f32]) -> Vec<(usize, f32)> {
        match &self.backend {
            Backend::Local { known, .. } | Backend::Vst3 { known, .. } => known.moved(base),
            Backend::Remote(_) => Vec::new(),
        }
    }
}
