//! The window of the fault effect on Windows: it only tells that it exists.
//!
//! Most plugins support an embedded window of their system. The host must not offer it
//! where it makes no windows for plugins.

use clack_extensions::gui::{GuiApiType, GuiConfiguration, GuiSize, PluginGuiImpl, Window};
use clack_plugin::prelude::PluginError;

use crate::MainThread;

const NO_WINDOW: PluginError = PluginError::Message("the test plugin has no real window");

impl PluginGuiImpl for MainThread<'_> {
    fn is_api_supported(&self, configuration: GuiConfiguration) -> bool {
        configuration.api_type == GuiApiType::WIN32 && !configuration.is_floating
    }

    fn get_preferred_api(&self) -> Option<GuiConfiguration<'_>> {
        Some(GuiConfiguration {
            api_type: GuiApiType::WIN32,
            is_floating: false,
        })
    }

    fn create(&self, _configuration: GuiConfiguration) -> Result<(), PluginError> {
        Err(NO_WINDOW)
    }

    fn destroy(&self) {}

    fn set_scale(&self, _scale: f64) -> Result<(), PluginError> {
        Err(NO_WINDOW)
    }

    fn get_size(&self) -> Option<GuiSize> {
        None
    }

    fn set_size(&self, _size: GuiSize) -> Result<(), PluginError> {
        Err(NO_WINDOW)
    }

    fn set_parent(&self, _window: Window) -> Result<(), PluginError> {
        Err(NO_WINDOW)
    }

    fn set_transient(&self, _window: Window) -> Result<(), PluginError> {
        Err(NO_WINDOW)
    }

    fn show(&self) -> Result<(), PluginError> {
        Err(NO_WINDOW)
    }

    fn hide(&self) -> Result<(), PluginError> {
        Err(NO_WINDOW)
    }
}
