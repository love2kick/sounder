//! The actions that only the window runs: the controller does not know them.

use std::path::PathBuf;

use sounder_engine::{ChannelTarget, DeviceId, TrackId};
use sounder_model::{AutomationOwner, AutomationTarget, ProjectNote};
use sounder_plugin::Owner;

use crate::browser::sort::SortOrder;
use crate::browser::uses::Uses;
use crate::controller::{ClipRef, NotePlace, PatchOwner, Place};
use crate::gui::monitor::MonitorAction;
use crate::gui::sound_chooser::SoundGoal;

use super::Action;

/// An action that only the window runs.
#[derive(Debug, Clone, PartialEq)]
pub enum WindowAction {
    /// Open a file dialog.
    Dialog(DialogAction),
    /// Show a view, a tab, a clip, a lane or a window.
    Show(ShowAction),
    /// Open the window that asks for a name.
    AskName(AskNameAction),
    /// Select a track, a channel or a device.
    Select(SelectAction),
    /// Change what the browser shows and keeps.
    Browser(BrowserAction),
    /// Change the notes of the project.
    Note(NoteAction),
    /// Run the last command again for the selected object, or select the next object
    /// (`true`) and run it there (see [`crate::gui::again`]).
    Again(bool),
    /// "●" of the transport bar or Ctrl+R. The window gives the target, see
    /// [`crate::gui::session::record_press`].
    Record,
    /// Make the engine lighter: threads, block size, or stop all sound.
    EngineFix(crate::gui::engine_load::EngineFix),
    /// Set if the clip editor opens the clip of a slot recording when it ends.
    OpenRecordedClip(bool),
    /// Use a track preset for new MIDI tracks, or the factory default (`None`).
    DefaultMidiTrack(Option<PathBuf>),
    /// Change what the person hears: "Dim", "Mono" or the reference.
    Listen(MonitorAction),
    /// A step of the companion mode: ask the agent, stop a task, A/B, keep
    /// or throw away a proposal.
    Agent(crate::gui::agents::AgentAction),
}

/// Open a file dialog.
#[derive(Debug, Clone, PartialEq)]
pub enum DialogAction {
    /// Open the file dialog.
    Tracks,
    /// Open the file dialog for a clip slot (track, scene index).
    Slot(TrackId, usize),
    /// Open the file dialog for a sample: the sampler of a track (index 0) or a drum pad.
    Sample(TrackId, usize),
    /// Open the file dialog for the sample of the sampler of a rack chain (track, chain index).
    ChainSample(TrackId, usize),
    /// Open the file dialog for a sample (from 0) of a Sounder Patch instrument.
    PatchSample(PatchOwner, usize),
    /// Open the folder dialog for the zones of the sampler of a track.
    SampleFolder(TrackId),
    /// Open the file dialog for the impulse file of a convolution reverb.
    Impulse(DeviceId),
    /// Open the file dialog to load (`false`) or save (`true`) a drum kit.
    Kit(TrackId, bool),
    /// Open the file dialog that loads (`false`) or saves (`true`) a `.vstpreset` file.
    VstPreset(Owner, bool),
    /// Open the file dialog that imports (`false`) or exports (`true`) an FM6 SysEx voice.
    Sysex(Owner, bool),
    /// Open the file dialog for the user wavetable of oscillator `usize` (from 0) of a Synth v2.
    Wavetable(TrackId, usize),
    /// Open the file dialog for new sample zones of a Workstation, from a key.
    Zones(TrackId, u8),
    /// Open the file dialog to export a MIDI clip as a MIDI file.
    MidiExport(ClipRef),
}

/// Show a view, a tab, a clip, a lane or a window.
#[derive(Debug, Clone, PartialEq)]
pub enum ShowAction {
    /// Open a tab of the view tab bar, or make it active if it is open.
    Tab(crate::settings::ViewTab),
    /// Show a tab of the detail area at the bottom of the window.
    Detail(crate::settings::DetailTab),
    /// Open a clip in the clip editor (piano roll and clip envelopes) and show the "Clip" tab.
    Editor(ClipRef),
    /// Select a clip: the clip editor shows it.
    Clip(ClipRef),
    /// Show the notes of a clip of a track in the "Clip" tab: the open clip
    /// if it is on the track, else the first clip of the track.
    Notes(TrackId),
    /// Go to the lane of a parameter in the Arrangement. A missing lane is added.
    Automation(ChannelTarget, AutomationTarget),
    /// Show the envelope of a parameter in the clip envelope editor of the open clip.
    ClipEnvelope(AutomationOwner, AutomationTarget),
    /// Open the window that finds a parameter for a new automation lane of a channel.
    ChooseAutomation(ChannelTarget),
    /// Open the window that finds the parameter for the clip envelope editor,
    /// beside a button.
    ChooseClipEnvelope(AutomationOwner, eframe::egui::Rect),
    /// Open the window "Add instrument" or "Replace instrument".
    ChooseSound(SoundGoal),
    /// Open the folder dialog for a new sample folder of the browser, and the Settings window.
    ChooseSampleFolder,
    /// Open the window with all parameters of a plugin and a search field.
    PluginParams(Owner),
    /// Open the wavetable editor for an oscillator (from 0) of a Synth v2.
    WaveEditor(TrackId, usize),
    /// Make the song from the lines: ask first if the arrangement is not empty.
    MakeSong,
    /// Open a recent project. The window asks about unsaved changes first.
    RecentProject(PathBuf),
}

/// Open the window that asks for a name.
#[derive(Debug, Clone, PartialEq)]
pub enum AskNameAction {
    /// Open the window that renames a track.
    Track(TrackId),
    /// Open the window that saves a track as a preset.
    TrackPreset(TrackId),
    /// Open the window that saves the state of a plugin as a user preset.
    Preset(Owner),
    /// Open the window that renames a scene.
    Scene(usize),
    /// Open the rename window for a clip.
    Clip(ClipRef),
}

/// Select a track, a channel or a device.
#[derive(Debug, Clone, PartialEq)]
pub enum SelectAction {
    /// Select a track: the target of the Delete key and of the device panel.
    Track(TrackId),
    /// Select a channel in the mixer: a track as [`Self::Track`] does,
    /// or a return track or the master. The device panel shows it.
    Channel(ChannelTarget),
    /// Select a track and show its instrument in the device panel.
    Instrument(TrackId),
    /// Select a device in the device panel and show its channel.
    Device(ChannelTarget, DeviceId),
}

/// Change what the browser shows and keeps.
#[derive(Debug, Clone, PartialEq)]
pub enum BrowserAction {
    /// Show (`true`) or hide the browser.
    Show(bool),
    /// Show the browser in its own window (`true`) or as a side panel.
    OwnWindow(bool),
    /// Select a device for a hot-swap from the browser (place, name for people).
    HotSwap(Place, String),
    /// Remove the marks of the heard rows of the browser.
    ClearHeardMarks,
    /// Add a browser item to the favorites, or remove it (item key).
    Favorite(String),
    /// Sort the lists of the browser.
    Sort(SortOrder),
    /// Add a browser item to the candidates (item key).
    AddCandidate(String),
    /// Remove a browser item from the candidates (item key).
    RemoveCandidate(String),
    /// Remove all candidates. The message has an "Undo".
    ClearCandidates,
    /// Put back the candidates that [`Self::ClearCandidates`] removed (item keys).
    RestoreCandidates(Vec<String>),
    /// Remove the use counts of the browser items. The message has an "Undo".
    ResetUses,
    /// Put back the use counts that [`Self::ResetUses`] removed.
    RestoreUses(Uses),
}

/// Change the notes of the project.
#[derive(Debug, Clone, PartialEq)]
pub enum NoteAction {
    /// Add a note of the project (text and place).
    Add(String, NotePlace),
    /// Set a note to done (`true`) or open (number of the note).
    Done(u32, bool),
    /// Change the text of a note.
    Text(u32, String),
    /// Remove a note. The message has an "Undo".
    Remove(u32),
    /// Remove all done notes. The message has an "Undo".
    RemoveDone,
    /// Put back the notes that the actions above removed.
    Restore(Vec<ProjectNote>),
    /// Go to the bar and the track of a note.
    GoTo(u32),
}

/// Let a part of [`WindowAction`] become an [`Action`] with `into`.
macro_rules! into_window_action {
    ($($part:ident($action:ty)),* $(,)?) => {
        $(impl From<$action> for Action {
            fn from(action: $action) -> Self {
                Self::Window(WindowAction::$part(action))
            }
        })*
    };
}

into_window_action! {
    Dialog(DialogAction),
    Show(ShowAction),
    AskName(AskNameAction),
    Select(SelectAction),
    Browser(BrowserAction),
    Note(NoteAction),
}
