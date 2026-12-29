//! A CLAP plugin in the Sounder process as a [`RunningPlugin`].

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use clack_host::prelude::*;
use sounder_model::PluginParam;

use super::clap_calls::{
    clap_latency, clap_live_step, clap_live_values, extensions, load_state, params_and_values,
    save_state, service_clap,
};
use super::clap_handlers::SounderHost;
use super::running::{Age, News, RunningPlugin, WindowTurn};
use crate::PluginError;
use crate::clap_gui::{self, ClapWindowState};
use crate::processor::{KnownValues, ParamChange};
use crate::window::WindowRequest;

/// A running CLAP plugin and the UI thread side of its processor.
pub(super) struct ClapPlugin {
    pub(super) instance: PluginInstance<SounderHost>,
    /// The changes from the processor.
    pub(super) changes: rtrb::Consumer<ParamChange>,
    pub(super) known: Arc<KnownValues>,
    /// The open window of the plugin. The host closes it before it drops the plugin.
    pub(super) window: Option<Box<ClapWindowState>>,
    /// The time since the activation.
    pub(super) age: Age,
}

impl ClapPlugin {
    /// Tell if the plugin asked for a restart and needs it (see [`Age::is_new_latency`]).
    /// `latency` is the latency of its processor.
    fn takes_restart(&mut self, latency: u32) -> bool {
        let (any, main) = self.instance.access_shared_handler(|s| {
            (
                s.restart.swap(false, Ordering::AcqRel),
                s.restart_main.swap(false, Ordering::AcqRel),
            )
        });
        any || main && (self.age).is_new_latency(clap_latency(&mut self.instance), latency)
    }
}

impl RunningPlugin for ClapPlugin {
    fn live_state(&mut self) -> Option<Vec<u8>> {
        save_state(&mut self.instance)
    }

    fn load_state(
        &mut self,
        state: &[u8],
        _params: &[PluginParam],
    ) -> Result<Vec<f32>, PluginError> {
        if extensions(&self.instance).and_then(|e| e.state).is_none() {
            return Err(PluginError::Load("the plugin cannot load a state".into()));
        }
        load_state(&mut self.instance, state);
        Ok(params_and_values(&mut self.instance).1)
    }

    fn moved(&self, base: &[f32]) -> Vec<(usize, f32)> {
        self.known.moved(base)
    }

    fn take_changes(&mut self) -> Vec<ParamChange> {
        std::iter::from_fn(|| self.changes.pop().ok()).collect()
    }

    fn poll(&mut self, latency: u32, _hang: Duration) -> News {
        let news = service_clap(&mut self.instance, &mut self.window);
        let place = news.closed.then(|| self.close_window()).flatten();
        News {
            space: news.space,
            place,
            restart: self.takes_restart(latency),
            ..News::default()
        }
    }

    fn pump_window(&mut self) -> WindowTurn {
        let news = service_clap(&mut self.instance, &mut self.window);
        WindowTurn {
            space: news.space,
            place: news.closed.then(|| self.close_window()).flatten(),
            news: news.closed || !self.changes.is_empty(),
        }
    }

    fn window_open(&self) -> bool {
        self.window.is_some()
    }

    fn open_window(&mut self, request: &WindowRequest<'_>) -> Result<(), PluginError> {
        if let Some(window) = &self.window {
            window.activate(&mut self.instance);
            return Ok(());
        }
        // An old wish of the plugin is not for the new window.
        self.instance.access_shared_handler(|s| {
            s.gui_closed.store(false, Ordering::Release);
            s.gui_size.store(0, Ordering::Release);
        });
        self.window = Some(Box::new(clap_gui::open(&mut self.instance, request)?));
        Ok(())
    }

    fn close_window(&mut self) -> Option<(i32, i32)> {
        self.window.take()?.close(&mut self.instance)
    }

    fn deactivate(&mut self) -> bool {
        self.instance.try_deactivate().is_ok() || !self.instance.is_active()
    }

    fn live_step(&self) -> Option<usize> {
        clap_live_step(&self.instance)
    }

    fn live_values(&self, out: &mut [f32]) -> Option<u32> {
        clap_live_values(&self.instance, out)
    }
}
