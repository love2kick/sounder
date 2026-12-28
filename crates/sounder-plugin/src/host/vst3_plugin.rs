//! A VST3 plugin in the Sounder process as a [`RunningPlugin`].

use std::sync::Arc;
use std::time::Duration;

use sounder_model::PluginParam;

use super::running::{Age, News, RunningPlugin, WindowTurn};
use crate::PluginError;
use crate::processor::{KnownValues, ParamChange};
use crate::vst3::Vst3Instance;
use crate::window::{Desktop, WindowRequest};

/// A running VST3 plugin and the UI thread side of its processor.
pub(super) struct Vst3Plugin {
    pub(super) instance: Vst3Instance,
    /// The changes from the processor.
    pub(super) changes: rtrb::Consumer<ParamChange>,
    pub(super) known: Arc<KnownValues>,
    /// The time since the activation.
    pub(super) age: Age,
}

impl RunningPlugin for Vst3Plugin {
    fn live_state(&mut self) -> Option<Vec<u8>> {
        self.instance.save_state()
    }

    fn load_state(
        &mut self,
        state: &[u8],
        params: &[PluginParam],
    ) -> Result<Vec<f32>, PluginError> {
        self.instance.load_state(state)?;
        Ok(self.instance.values(params))
    }

    fn moved(&self, base: &[f32]) -> Vec<(usize, f32)> {
        self.known.moved(base)
    }

    fn take_changes(&mut self) -> Vec<ParamChange> {
        let mut changes = self.instance.take_changes();
        changes.extend(std::iter::from_fn(|| self.changes.pop().ok()));
        changes
    }

    fn poll(&mut self, latency: u32, _hang: Duration) -> News {
        let news = self.instance.service();
        let age = &self.age;
        let restart = (self.instance).take_restart(|now| age.is_new_latency(now, latency));
        News {
            space: news.space,
            restart,
            place: news.closed.then(|| self.close_window()).flatten(),
            ..News::default()
        }
    }

    fn pump_window(&mut self) -> WindowTurn {
        let news = self.instance.service();
        let place = news.closed.then(|| self.close_window()).flatten();
        WindowTurn {
            space: news.space,
            place,
            news: news.closed || self.instance.has_changes() || !self.changes.is_empty(),
        }
    }

    fn find_window(&mut self, _desktop: &Desktop) -> Option<bool> {
        Some(self.instance.has_window())
    }

    fn window_open(&self) -> bool {
        self.instance.window_open()
    }

    fn open_window(&mut self, request: &WindowRequest<'_>) -> Result<(), PluginError> {
        self.instance.open_window(request)
    }

    fn close_window(&mut self) -> Option<(i32, i32)> {
        self.instance.close_window()
    }

    fn deactivate(&mut self) -> bool {
        self.instance.deactivate();
        true
    }

    fn show_value(&mut self, param: &PluginParam, value: f32) {
        self.instance.set_controller_value(param, value);
    }

    fn controller_values(&self, params: &[PluginParam]) -> Option<Vec<f32>> {
        Some(self.instance.values(params))
    }
}
