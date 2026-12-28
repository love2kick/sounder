//! A plugin in a plugin process as a [`RunningPlugin`]. The process does most of the work itself.

use std::time::Duration;

use sounder_model::PluginParam;

use super::running::{News, RunningPlugin, WindowTurn};
use crate::PluginError;
use crate::isolation::{Remote, Reply, Request, WindowMessage};
use crate::processor::ParamChange;
use crate::window::{Desktop, WindowRequest};

/// The time between two copies of the state of an isolated plugin. A restart
/// after a crash uses the last copy.
const STATE_COPY_PERIOD: Duration = Duration::from_secs(5);

/// The longest time for a state request to a plugin process.
const STATE_TIMEOUT: Duration = Duration::from_secs(2);

/// The longest time for a state request with the values of the project: the
/// plugin process can load the plugin a second time for it.
const BASE_STATE_TIMEOUT: Duration = Duration::from_secs(10);

impl RunningPlugin for Remote {
    fn live_state(&mut self) -> Option<Vec<u8>> {
        self.state(None, STATE_TIMEOUT)
    }

    fn state_for(&mut self, base: &[f32]) -> Option<Vec<u8>> {
        self.state(Some(base), BASE_STATE_TIMEOUT)
    }

    fn load_state(
        &mut self,
        state: &[u8],
        _params: &[PluginParam],
    ) -> Result<Vec<f32>, PluginError> {
        match self.request(&Request::LoadState(state.to_vec()), STATE_TIMEOUT)? {
            Reply::Values(values) => {
                self.last_state = Some(state.to_vec());
                Ok(values)
            }
            Reply::Failed(reason) => Err(PluginError::Load(reason)),
            other => Err(PluginError::Load(format!("plugin process: {other:?}"))),
        }
    }

    fn moved(&self, _base: &[f32]) -> Vec<(usize, f32)> {
        Vec::new()
    }

    fn take_changes(&mut self) -> Vec<ParamChange> {
        Remote::take_changes(self)
    }

    fn poll(&mut self, _latency: u32, hang: Duration) -> News {
        let mut news = News::default();
        if self.check(hang, STATE_COPY_PERIOD) {
            news.crash = self.crashed().map(str::to_owned);
        }
        news.restart = self.take_restart();
        for message in self.take_window_messages() {
            match message {
                WindowMessage::Opened => {}
                WindowMessage::Exists(exists) => news.has_window = Some(exists),
                WindowMessage::Closed(place) => news.place = place.or(news.place),
                WindowMessage::Failed(reason) => news.failures.push(reason),
                WindowMessage::Space => news.space = true,
            }
        }
        news
    }

    fn pump_window(&mut self) -> WindowTurn {
        WindowTurn {
            news: self.has_news(),
            ..WindowTurn::default()
        }
    }

    fn find_window(&mut self, desktop: &Desktop) -> Option<bool> {
        // The answer comes with the messages of the process.
        Remote::find_window(self, desktop);
        None
    }

    fn window_open(&self) -> bool {
        Remote::window_open(self)
    }

    fn open_window(&mut self, request: &WindowRequest<'_>) -> Result<(), PluginError> {
        Remote::open_window(self, request)
    }

    fn close_window(&mut self) -> Option<(i32, i32)> {
        Remote::close_window(self);
        None
    }

    fn deactivate(&mut self) -> bool {
        // The drop of the record stops the process.
        true
    }

    fn live_step(&self) -> Option<usize> {
        Remote::live_step(self)
    }

    fn remote(&self) -> Option<&Remote> {
        Some(self)
    }
}
