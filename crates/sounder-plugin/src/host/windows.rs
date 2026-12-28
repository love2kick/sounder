//! The windows of the plugins: open, close, their places on the screen and their regular work.

use sounder_model::PluginFormat;

use super::{Owner, PluginHost};
use crate::PluginError;
use crate::window::{Desktop, WindowRequest};

/// The result of [`PluginHost::pump_windows`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PumpResult {
    /// Tells if a plugin window is open: call again soon.
    pub open: bool,
    /// Tells if [`PluginHost::poll`] has news now, for example a new value of
    /// a parameter.
    pub news: bool,
    /// The user pressed Space in a plugin window: start or stop the song.
    pub space: bool,
}

impl PluginHost {
    /// Open the windows of the instances that started again.
    pub(super) fn reopen_windows(&mut self) {
        let ready: Vec<Owner> = self
            .reopen
            .keys()
            .filter(|owner| self.records.contains_key(owner))
            .copied()
            .collect();
        for owner in ready {
            if let Some((plugin_id, title)) = self.reopen.remove(&owner)
                && self.records[&owner].plugin_id == plugin_id
                && let Err(error) = self.open_window(owner, &title)
            {
                tracing::warn!(%error, plugin_id, "A plugin window did not open again");
            }
        }
    }

    /// Set where the windows of the plugins open. Without a desktop (`None`,
    /// the start value) no plugin opens a window.
    pub fn set_desktop(&mut self, desktop: Option<Desktop>) {
        self.desktop = desktop;
        self.find_vst3_windows();
    }

    /// Find out which running VST3 plugins have a window. Without a desktop no
    /// window opens: the plugins then make no view, because many need a
    /// window system for it.
    pub(super) fn find_vst3_windows(&mut self) {
        let Some(desktop) = &self.desktop else {
            return;
        };
        for record in self.records.values_mut() {
            if record.has_window || record.format != PluginFormat::Vst3 {
                continue;
            }
            let known = self.vst3_windows.get(&record.plugin_id).copied();
            let found = known.or_else(|| record.plugin.find_window(desktop));
            if let Some(found) = found {
                self.vst3_windows.insert(record.plugin_id.clone(), found);
                record.has_window = found;
            }
        }
    }

    /// Tell if the user pressed Space in a plugin window since the last call.
    pub(crate) fn take_space(&mut self) -> bool {
        std::mem::take(&mut self.space)
    }

    /// Give the last place of the window of `owner` on the screen.
    pub(crate) fn window_place(&self, owner: Owner) -> Option<(i32, i32)> {
        self.places.get(&owner).copied()
    }

    /// Set the place of the next window of `owner`.
    pub(crate) fn set_window_place(&mut self, owner: Owner, place: Option<(i32, i32)>) {
        if let Some(place) = place {
            self.places.insert(owner, place);
        }
    }

    /// Do the work of the open plugin windows: their timers, file descriptors
    /// and window events. Does not wait, and does nothing without an open window.
    ///
    /// The windows need this call more often than the window of Sounder draws
    /// a frame. [`Self::poll`] does the same work, and all other work.
    pub fn pump_windows(&mut self) -> PumpResult {
        let mut result = PumpResult::default();
        for (owner, record) in &mut self.records {
            if !record.plugin.window_open() {
                continue;
            }
            result.open = true;
            let turn = record.plugin.pump_window();
            result.space |= turn.space;
            result.news |= turn.news;
            if let Some(place) = turn.place {
                self.places.insert(*owner, place);
            }
        }
        result.space |= self.take_space();
        result
    }

    /// Tell if the window of the plugin of `owner` is open.
    pub fn window_open(&self, owner: Owner) -> bool {
        self.records
            .get(&owner)
            .is_some_and(|r| r.plugin.window_open())
    }

    /// Close the window of the plugin of `owner`. Its next window opens at the same place.
    pub fn close_window(&mut self, owner: Owner) {
        if let Some(record) = self.records.get_mut(&owner)
            && let Some(place) = record.plugin.close_window()
        {
            self.places.insert(owner, place);
        }
        self.reopen.remove(&owner);
    }

    /// Close the windows of all plugins and forget their places, for example
    /// before another project opens.
    pub fn forget_windows(&mut self) {
        for record in self.records.values_mut() {
            record.plugin.close_window();
        }
        self.reopen.clear();
        self.places.clear();
        self.titles.clear();
    }

    /// Tell if a plugin window is open, or opens with the next instance.
    pub fn has_open_windows(&self) -> bool {
        !self.reopen.is_empty() || self.records.values().any(|r| r.plugin.window_open())
    }

    /// Close the windows of the owners that are not in `in_use`. The instances
    /// can go only after the audio thread gave the old graph back
    /// ([`Self::collect`]), but a removed device must not keep its window.
    pub fn close_unused_windows(&mut self, in_use: &[Owner]) {
        for (owner, record) in &mut self.records {
            if !in_use.contains(owner) {
                record.plugin.close_window();
            }
        }
        self.reopen.retain(|owner, _| in_use.contains(owner));
    }

    /// Open the window of the plugin of `owner`, or bring it to the front.
    ///
    /// The window of a plugin process opens a little later. If it fails, the
    /// text comes with [`Self::take_messages`].
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin has no window or cannot open it.
    pub fn open_window(&mut self, owner: Owner, title: &str) -> Result<(), PluginError> {
        let record = self
            .records
            .get_mut(&owner)
            .ok_or_else(|| PluginError::Window("the plugin does not run".into()))?;
        if !record.has_window {
            return Err(PluginError::NoWindow);
        }
        let desktop = self.desktop.as_ref().ok_or_else(|| {
            PluginError::Window("windows of plugins need the window of Sounder".into())
        })?;
        let request = WindowRequest {
            title,
            desktop,
            place: self.places.get(&owner).copied(),
        };
        record.plugin.open_window(&request)?;
        self.titles.insert(owner, title.to_owned());
        Ok(())
    }

    /// Tell if the plugin of `owner` has a window.
    pub fn has_window(&self, owner: Owner) -> bool {
        self.records.get(&owner).is_some_and(|r| r.has_window)
    }
}
