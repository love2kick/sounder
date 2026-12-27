//! User actions of the window and their effect on the controller.
//!
//! The views read the controller state and give a list of actions. The
//! window applies the actions after the views. Thus the views need only a
//! shared reference to the controller.
//!
//! Each subject has its own type with its own `apply`. A [`WindowAction`] does not
//! reach the controller here: the window runs it.

mod analyzers;
mod automation;
mod clips;
mod devices;
mod edits;
mod history;
mod instruments;
mod midi;
mod midi_clips;
mod mixer;
mod modulation;
mod plugins;
mod racks;
mod routing;
mod samples;
mod scenes;
mod slot_rows;
mod slots;
mod song;
mod sounds;
mod synths;
mod tracks;
mod transport;
mod window;

use sounder_core::time::TimeSignature;
use sounder_engine::LoopRange;
use sounder_model::Project;

use crate::controller::Controller;

pub use self::analyzers::AnalyzerAction;
pub use self::automation::AutomationAction;
pub use self::clips::ClipAction;
pub use self::devices::DeviceAction;
pub use self::edits::{EditAction, RangeEdit};
pub use self::history::{HistoryAction, step_history};
pub use self::instruments::InstrumentAction;
pub use self::midi::MidiAction;
pub use self::midi_clips::MidiClipAction;
pub use self::mixer::MixerAction;
pub use self::modulation::ModulationAction;
pub use self::plugins::PluginAction;
pub use self::racks::RackAction;
pub use self::routing::RoutingAction;
pub use self::samples::SampleAction;
pub use self::scenes::SceneAction;
pub use self::slot_rows::{add_slot_row, remove_slot_row};
pub use self::slots::SlotAction;
pub use self::song::{SectionEdit, SongAction};
pub use self::sounds::SoundAction;
pub use self::synths::SynthAction;
pub use self::tracks::TrackAction;
pub use self::transport::TransportAction;
pub use self::window::{
    AskNameAction, BrowserAction, DialogAction, NoteAction, SelectAction, ShowAction, WindowAction,
};

/// The file name extensions for the file dialog.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "wav", "wave", "aif", "aiff", "flac", "mp3", "ogg", "oga", "m4a", "mp4", "aac", "caf", "mid",
    "midi",
];

/// A change that the user asks for in the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// An action of the transport: play, loop, record and the launch grid.
    Transport(TransportAction),
    /// A step in the undo history.
    History(HistoryAction),
    /// A change of the song: tempo, time signature, scale, locators, sections and grooves.
    Song(SongAction),
    /// A change of the track list or of one track.
    Track(TrackAction),
    /// A change of the mixer: channels, sends, return tracks and meters.
    Mixer(MixerAction),
    /// An edit of the clips on the timeline.
    Clip(ClipAction),
    /// An edit of the content of a MIDI clip.
    MidiClip(MidiClipAction),
    /// An action of the scenes, the lines of the Session view.
    Scene(SceneAction),
    /// An action of the clip slots of the Session view.
    Slot(SlotAction),
    /// A change of the instrument of a track.
    Instrument(InstrumentAction),
    /// A change of the parts of a Sounder synth: Mod kit, patch, route, wavetables and zones.
    Synth(SynthAction),
    /// A change of a sampler or of a drum machine.
    Sample(SampleAction),
    /// A change of an effect device or of its place in a chain.
    Device(DeviceAction),
    /// What a device panel shows or lets the person hear. It is no edit of the project.
    Analyzer(AnalyzerAction),
    /// A change of a rack: its chains and its macros.
    Rack(RackAction),
    /// A change of the targets of a modulator.
    Modulation(ModulationAction),
    /// A change of the automation lanes.
    Automation(AutomationAction),
    /// The keys, the MIDI ports, MIDI learn and the key mappings.
    Midi(MidiAction),
    /// An action of a plugin and its presets.
    Plugin(PluginAction),
    /// An item of the browser: put it into the song, or hear it before.
    Sound(SoundAction),
    /// Change the routing of the mix: groups, outputs, inputs, side-chains.
    Routing(RoutingAction),
    /// An audio clip edit, a take edit or a recording setting.
    Edit(EditAction),
    /// An action that only the window runs.
    Window(WindowAction),
}

impl Action {
    /// Tell if the user adds or changes a device with this action, so a new plugin can come.
    pub fn adds_plugin(&self) -> bool {
        match self {
            Self::Track(action) => action.adds_plugin(),
            Self::Instrument(action) => action.adds_plugin(),
            Self::Device(action) => action.adds_plugin(),
            Self::Rack(action) => action.adds_plugin(),
            Self::Sound(action) => action.adds_plugin(),
            _ => false,
        }
    }

    /// Give the toast text with an "Undo" link for an action that removes or
    /// replaces something, or `None` for other actions. Call it before
    /// [`apply`]: the text names the things that the action removes.
    pub fn undo_text(&self, project: &Project) -> Option<String> {
        match self {
            Self::Track(action) => action.undo_text(project),
            Self::Mixer(action) => action.undo_text(project),
            Self::Scene(action) => action.undo_text(project),
            Self::Slot(action) => action.undo_text(project),
            Self::Device(action) => action.undo_text(project),
            Self::Clip(action) => action.undo_text(),
            Self::Instrument(action) => action.undo_text(project),
            _ => None,
        }
    }

    /// Do the action in the controller, see [`apply`].
    fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Transport(action) => action.apply(controller),
            Self::History(action) => action.apply(controller),
            Self::Song(action) => action.apply(controller),
            Self::Track(action) => action.apply(controller),
            Self::Mixer(action) => action.apply(controller),
            Self::Clip(action) => action.apply(controller),
            Self::MidiClip(action) => action.apply(controller),
            Self::Scene(action) => action.apply(controller),
            Self::Slot(action) => action.apply(controller),
            Self::Instrument(action) => action.apply(controller),
            Self::Synth(action) => action.apply(controller),
            Self::Sample(action) => action.apply(controller),
            Self::Device(action) => action.apply(controller),
            Self::Analyzer(action) => action.apply(controller),
            Self::Rack(action) => action.apply(controller),
            Self::Modulation(action) => action.apply(controller),
            Self::Automation(action) => action.apply(controller),
            Self::Midi(action) => action.apply(controller),
            Self::Plugin(action) => action.apply(controller),
            Self::Sound(action) => action.apply(controller),
            Self::Routing(action) => action.apply(controller),
            Self::Edit(edit) => edit.apply(controller),
            // The window runs it before the actions come here.
            Self::Window(_) => Ok(()),
        }
    }
}

/// Let the action of a subject become an [`Action`] with `into`.
macro_rules! into_action {
    ($($subject:ident($action:ty)),* $(,)?) => {
        $(impl From<$action> for Action {
            fn from(action: $action) -> Self {
                Self::$subject(action)
            }
        })*
    };
}

into_action! {
    Transport(TransportAction),
    History(HistoryAction),
    Song(SongAction),
    Track(TrackAction),
    Mixer(MixerAction),
    Clip(ClipAction),
    MidiClip(MidiClipAction),
    Scene(SceneAction),
    Slot(SlotAction),
    Instrument(InstrumentAction),
    Synth(SynthAction),
    Sample(SampleAction),
    Device(DeviceAction),
    Analyzer(AnalyzerAction),
    Rack(RackAction),
    Modulation(ModulationAction),
    Automation(AutomationAction),
    Midi(MidiAction),
    Plugin(PluginAction),
    Sound(SoundAction),
    Window(WindowAction),
}

/// Apply an action. A [`WindowAction`] does nothing here.
///
/// An action that puts a clip into a free row of the Session view (under the
/// last scene) first adds the scenes down to that row. If the action fails,
/// the new scenes go away again.
///
/// # Errors
///
/// Gives a message for the user if the controller rejects the action.
pub fn apply(controller: &mut Controller, action: Action) -> Result<(), String> {
    let added = add_slot_row(controller, &action);
    let result = action.apply(controller);
    if result.is_err() {
        remove_slot_row(controller, added);
    }
    result
}

/// Give the loop start bar (from 1) and the loop length in bars.
///
/// A range that does not start or end on a bar line gives the nearest bars.
pub fn loop_bars(range: LoopRange, signature: TimeSignature) -> (u64, u64) {
    let per_bar = f64::from(signature.ticks_per_bar());
    let start = (range.start() / per_bar).round() as u64 + 1;
    let bars = ((range.end() - range.start()) / per_bar).round().max(1.0) as u64;
    (start, bars)
}

#[cfg(test)]
mod tests;
