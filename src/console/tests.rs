use std::path::PathBuf;

use sounder_core::time::TimeSignature;
use sounder_engine::{
    ChannelTarget, DeviceId, DeviceKind, LaunchMode, Quantization, ReturnId, TrackId,
};
use sounder_model::{AutomationOwner, AutomationTarget, ClipId, LearnTarget, ProjectScale};
use sounder_plugin::Owner as PluginOwner;

use super::args::parse_bar_position;
use super::args::{BarPosition, SceneChoice};
use super::automation::AutomationCommand;
use super::browser::BrowserCommand;
use super::devices::DeviceCommand;
use super::drums::DrumCommand;
use super::follow::FollowSpec;
use super::history::HistoryCommand;
use super::instruments::InstrumentCommand;
use super::learn::LearnCommand;
use super::listening::ListeningCommand;
use super::midi::MidiCommand;
use super::midi::PortChoice;
use super::mixer::MixerCommand;
use super::notes::NotesCommand;
use super::patch::{PatchCommand, PatchSource};
use super::plugins::PluginCommand;
use super::program::ProgramCommand;
use super::recording::RecordingCommand;
use super::routing::RoutingCommand;
use super::scenes::SceneCommand;
use super::session::SessionCommand;
use super::slots::SlotCommand;
use super::slots::SlotLoop;
use super::synth::SynthCommand;
use super::text_notes::TextNoteCommand;
use super::timeline::TimelineCommand;
use super::tracks::TrackCommand;
use super::transport::TransportCommand;
use super::*;
use crate::controller::{ArrangePlace, ClipRef, Generator, GridPart, NoteTool, RecordLength};
use crate::project_io::ExportRange;

mod access;
mod devices;
mod notes;
mod order;
mod project;
mod session;
mod timeline;
mod tracks;
mod transport;
