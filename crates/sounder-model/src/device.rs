//! Effect devices in the device chain of a channel.
//!
//! A device is plain data here: its kind, its parameter values and its bypass
//! state. That is also the saved state of a device. The engine makes the
//! processing instance from it.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::plugin::PluginRef;

/// The ID of a device. Device IDs start at 1 and are not used again in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeviceId(pub u32);

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "d{}", self.0)
    }
}

/// The kind of an effect device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeviceKind {
    /// A four-band equalizer.
    Eq,
    /// A compressor with an optional lookahead.
    Compressor,
    /// A delay (echo) with tempo sync.
    Delay,
    /// An algorithmic reverb.
    Reverb,
    /// A resonant filter.
    Filter,
    /// Gain, pan and stereo width.
    Utility,
    /// An external plugin. [`DeviceModel::plugin`] names it.
    Plugin,
}

impl DeviceKind {
    /// All built-in kinds, in the order of the menu.
    pub const ALL: [Self; 6] = [
        Self::Eq,
        Self::Compressor,
        Self::Delay,
        Self::Reverb,
        Self::Filter,
        Self::Utility,
    ];

    /// The lower-case name for commands.
    pub fn label(self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::Compressor => "compressor",
            Self::Delay => "delay",
            Self::Reverb => "reverb",
            Self::Filter => "filter",
            Self::Utility => "utility",
            Self::Plugin => "plugin",
        }
    }

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Eq => "EQ",
            Self::Compressor => "Compressor",
            Self::Delay => "Delay",
            Self::Reverb => "Reverb",
            Self::Filter => "Filter",
            Self::Utility => "Utility",
            Self::Plugin => "Plugin",
        }
    }

    /// Read a lower-case name (see [`DeviceKind::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.label() == text)
    }
}

/// An effect device in a device chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceModel {
    /// The device ID.
    pub id: DeviceId,
    /// The kind of device.
    pub kind: DeviceKind,
    /// The parameter values, in the index order of the device.
    pub params: Vec<f32>,
    /// Tells if the device is off: the signal goes around it.
    pub bypass: bool,
    /// The external plugin of a [`DeviceKind::Plugin`] device, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginRef>,
}

impl DeviceModel {
    /// The name for people: the plugin name or the kind name.
    pub fn name(&self) -> &str {
        self.plugin
            .as_ref()
            .map_or(self.kind.name(), |p| p.name.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_parse_their_labels() {
        for kind in DeviceKind::ALL {
            assert_eq!(DeviceKind::parse(kind.label()), Some(kind));
        }
        assert_eq!(DeviceKind::parse("chorus"), None);
        assert_eq!(DeviceId(3).to_string(), "d3");
    }
}
