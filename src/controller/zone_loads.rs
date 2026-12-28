//! The loads of the sample zones into a running Workstation.
//!
//! The plugin reads the samples of all its zones at each load, in the window thread. During a
//! drag of a value ([`Controller::drag_zones`]) the project gets each step, the plugin only some
//! of them:
//! - After a load the zones of the next steps wait for the time [`ZoneLoads::due`]. Then the
//!   plugin gets the zones that the project has.
//! - The zones do not wait when somebody reads or edits the plugin state (a save, an export, a
//!   preset, another edit): [`Controller::load_waiting_zones`] comes first.

use std::time::{Duration, Instant};

use sounder_core::zones::{ZoneMap, decode_zones, replace_zones};
use sounder_plugin::Owner;

use super::{Controller, NoticeKind};

/// The shortest time from a load to the next one in a drag.
const SHORTEST_PAUSE: Duration = Duration::from_millis(100);

/// The longest time from a load to the next one in a drag.
const LONGEST_PAUSE: Duration = Duration::from_millis(250);

/// The pause after a load as a factor of its time: the loads take a fifth of the time at most,
/// if they are not longer than a quarter of [`LONGEST_PAUSE`].
const PAUSE: u32 = 4;

/// The plugins whose zones wait for a load.
#[derive(Debug, Default)]
pub(super) struct ZoneLoads {
    waiting: Vec<Owner>,
    /// The time of the next load in a drag.
    next: Option<Instant>,
}

impl ZoneLoads {
    /// The time at which the zones that wait go into their plugins.
    pub(super) fn due(&self) -> Option<Instant> {
        self.next.filter(|_| !self.waiting.is_empty())
    }

    /// Note a load that began at `start`.
    fn note_load(&mut self, start: Instant) {
        let end = Instant::now();
        let pause = ((end - start) * PAUSE).clamp(SHORTEST_PAUSE, LONGEST_PAUSE);
        self.next = Some(end + pause);
    }

    /// Take `plugin` out of the plugins that wait. Tell if it was one.
    fn take(&mut self, plugin: Owner) -> bool {
        let count = self.waiting.len();
        self.waiting.retain(|waiting| *waiting != plugin);
        self.waiting.len() < count
    }
}

impl Controller {
    /// Load the zones `map` into `plugin` and give its new state for the project.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin cannot load the state.
    pub(super) fn load_zones(&mut self, plugin: Owner, map: &ZoneMap) -> Result<Vec<u8>, String> {
        self.zone_loads.take(plugin);
        let start = Instant::now();
        let state = self
            .plugin_state_with(plugin, |state| replace_zones(state, map))
            .map_err(|e| format!("The plugin cannot load the zones: {e}."))?;
        self.zone_loads.note_load(start);
        Ok(state)
    }

    /// Give the state of `plugin` with the zones `map` without a load: the zones wait. `None` if
    /// it is time for a load, or the plugin does not run.
    pub(super) fn state_before_load(&mut self, plugin: Owner, map: &ZoneMap) -> Option<Vec<u8>> {
        self.zone_loads.next.filter(|next| Instant::now() < *next)?;
        let base = self.plugin_params(plugin)?.to_vec();
        let state = self.plugins.base_state(plugin, &base)?;
        self.zone_loads.take(plugin);
        self.zone_loads.waiting.push(plugin);
        Some(replace_zones(&String::from_utf8_lossy(&state), map).into_bytes())
    }

    /// Load the zones that the project has into `plugin`, if they wait.
    pub(super) fn load_waiting_zones(&mut self, plugin: Owner) {
        if self.zone_loads.take(plugin) {
            self.load_project_zones(plugin);
        }
    }

    /// Load the zones that wait when their time comes.
    pub(super) fn zones_tick(&mut self, now: Instant) {
        if self.zone_loads.due().is_some_and(|due| due <= now) {
            for plugin in std::mem::take(&mut self.zone_loads.waiting) {
                self.load_project_zones(plugin);
            }
        }
    }

    /// Load the zones of the project into each running Workstation that plays other ones (after
    /// an undo or a redo).
    pub(super) fn sync_plugin_zones(&mut self) {
        for plugin in self.plugin_owners() {
            let is_workstation =
                (self.plugin_ref(plugin)).is_some_and(|p| p.id == sounder_workstation::ID);
            if !is_workstation {
                continue;
            }
            self.zone_loads.take(plugin);
            let Some(live) = self.plugins.live_state(plugin) else {
                continue;
            };
            let live = decode_zones(&String::from_utf8_lossy(&live));
            if live != self.project_zones(plugin) {
                self.load_project_zones(plugin);
            }
        }
    }

    /// Give the zones of `plugin` in the project.
    fn project_zones(&self, plugin: Owner) -> ZoneMap {
        let state = self.plugin_ref(plugin).and_then(|p| p.state.as_deref());
        state.map_or_else(ZoneMap::default, |state| {
            decode_zones(&String::from_utf8_lossy(state))
        })
    }

    /// Load the zones of the project into `plugin`, if it runs.
    fn load_project_zones(&mut self, plugin: Owner) {
        if self.plugins.status(plugin).is_none() {
            // A plugin that starts later gets the whole state of the project.
            return;
        }
        let map = self.project_zones(plugin);
        if let Err(text) = self.load_zones(plugin, &map) {
            self.notice(NoticeKind::Error, text);
        }
    }
}

#[cfg(test)]
mod tests;
