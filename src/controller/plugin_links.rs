//! What the controller keeps between two ticks of the link to the plugins: the drags in plugin
//! windows, the automated values that the plugins have, and the window that opens soon.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use sounder_plugin::Owner;

/// The longest time from the insert of a plugin to its window.
pub(super) const NEW_WINDOW_WAIT: Duration = Duration::from_secs(10);

/// A parameter of a plugin: the owner and the parameter index.
type Param = (Owner, usize);

/// The state of the link to the plugins.
#[derive(Debug, Default)]
pub(super) struct PluginLinks {
    /// The automated values that the VST3 controllers have (see
    /// [`Controller::sync_automated_plugins`](super::Controller)).
    synced: HashMap<Param, f32>,
    /// The controls that the user holds in plugin windows, and if the drag has its undo step
    /// already.
    drags: HashMap<Param, bool>,
    /// The new plugin whose window opens when it runs, and the time of the insert.
    new_window: Option<(Owner, Instant)>,
}

impl PluginLinks {
    /// Forget the drags and the window that waits: another project comes.
    pub(super) fn forget_project(&mut self) {
        self.drags.clear();
        self.new_window = None;
    }

    /// Note that the user holds a control in a plugin window.
    pub(super) fn begin_drag(&mut self, param: Param) {
        self.drags.insert(param, false);
    }

    /// Note that the user let a control go.
    pub(super) fn end_drag(&mut self, param: Param) {
        self.drags.remove(&param);
    }

    /// Tell if the drag of a control has its undo step, or `None` if the user does not hold
    /// the control.
    pub(super) fn drag_has_step(&self, param: Param) -> Option<bool> {
        self.drags.get(&param).copied()
    }

    /// Note that the drag of a control has its undo step.
    pub(super) fn keep_drag_step(&mut self, param: Param) {
        self.drags.insert(param, true);
    }

    /// Let the drags that go on make new steps: an undo or a redo came.
    pub(super) fn split_drags(&mut self) {
        for has_step in self.drags.values_mut() {
            *has_step = false;
        }
    }

    /// Forget the drags in the window of a plugin.
    pub(super) fn forget_drags(&mut self, owner: Owner) {
        self.drags.retain(|(dragged, _), _| *dragged != owner);
    }

    /// Keep an automated value for a plugin. Tell if the plugin does not have it yet.
    pub(super) fn sync(&mut self, param: Param, value: f32) -> bool {
        self.synced.insert(param, value) != Some(value)
    }

    /// Forget the automated values: new instances start with the project values.
    pub(super) fn forget_synced(&mut self) {
        self.synced.clear();
    }

    /// The automated value that a plugin has, for the tests.
    #[cfg(test)]
    pub(super) fn synced(&self, param: Param) -> Option<f32> {
        self.synced.get(&param).copied()
    }

    /// Ask for the window of a new plugin. `since` is the time of the insert.
    pub(super) fn ask_window(&mut self, owner: Owner, since: Instant) {
        self.new_window = Some((owner, since));
    }

    /// The new plugin whose window waits, and if it waits too long.
    pub(super) fn asked_window(&self) -> Option<(Owner, bool)> {
        let (owner, since) = self.new_window?;
        Some((owner, since.elapsed() > NEW_WINDOW_WAIT))
    }

    /// End the wait for the window of a new plugin.
    pub(super) fn forget_window(&mut self) {
        self.new_window = None;
    }
}
