//! What a person or an agent can add: an instrument or an effect, built-in or a plugin.

use sounder_engine::{DeviceKind, InstrumentKind};

/// An instrument for a MIDI track: a built-in instrument or a CLAP plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstrumentChoice {
    /// A built-in instrument with default values.
    Builtin(InstrumentKind),
    /// A CLAP instrument (plugin ID).
    Plugin(String),
}

/// An effect device: a built-in effect or a CLAP plugin effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceChoice {
    /// A built-in effect with default values.
    Builtin(DeviceKind),
    /// A CLAP effect (plugin ID).
    Plugin(String),
}
