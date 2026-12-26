//! The stand-in for systems where Sounder shows no plugin windows yet.

use super::{Desktop, WindowEvent, WindowSpec};
use crate::PluginError;

/// The connection to the window system: there is none.
pub(crate) enum WindowSystem {}

/// A window that never exists.
pub(crate) enum ParentWindow {}

impl WindowSystem {
    /// Tell that plugin windows are not supported on this system.
    pub(crate) fn connect(_desktop: &Desktop) -> Result<Self, PluginError> {
        Err(PluginError::Window(
            "windows of plugins are not supported on this system yet".into(),
        ))
    }

    pub(crate) fn scale(&self) -> Option<f64> {
        match *self {}
    }

    pub(crate) fn open(self, _spec: &WindowSpec<'_>) -> Result<ParentWindow, PluginError> {
        match self {}
    }
}

impl ParentWindow {
    pub(crate) fn handle(&self) -> *mut std::ffi::c_void {
        match *self {}
    }

    pub(crate) fn show(&self) {
        match *self {}
    }

    pub(crate) fn activate(&self) {
        match *self {}
    }

    pub(crate) fn set_size(&self, _size: (u32, u32)) {
        match *self {}
    }

    pub(crate) fn place(&self) -> Option<(i32, i32)> {
        match *self {}
    }

    pub(crate) fn events(&self) -> Vec<WindowEvent> {
        match *self {}
    }
}
