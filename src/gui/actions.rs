//! User actions of the window and their effect on the controller.
//!
//! The views read the controller state and give a list of actions. The
//! window applies the actions after the views. Thus the views need only a
//! shared reference to the controller.

use std::ops::Range;
use std::path::PathBuf;

use sounder_core::midi::ControlPoint;
use sounder_core::time::TimeSignature;
use sounder_engine::{
    ChannelParam, ChannelTarget, DeviceId, LaunchMode, LoopRange, Quantization, ReturnId, TrackId,
};
use sounder_model::{
    AutomationOwner, AutomationTarget, ChainRef, ClipId, ClipLaunch, ClipRepeat, ExternalInput,
    FollowAction, GrooveAmounts, InstrumentKind, MacroTarget, MidiInputRoute, MidiOutputRoute,
    Monitor, Note, ProjectNote, RackOwner, Section, StepSettings, WarpMode,
};
use sounder_plugin::Owner;

use super::monitor::MonitorAction;
use super::sound_chooser::SoundGoal;
use crate::audio_edit::SliceMode;
use crate::browser::BrowserItem;
use crate::browser::sort::SortOrder;
use crate::browser::uses::Uses;
use crate::controller::mods::ModOwner;
use crate::controller::{
    ArrangePlace, ChainChange, ClipRef, Controller, DeviceChoice, GridPart, InstrumentChoice,
    LearnTarget, NewTrack, NotePlace, Place, ScaleFrom, ShapeEdit, TrackDrop,
};

/// The file name extensions for the file dialog.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "wav", "wave", "aif", "aiff", "flac", "mp3", "ogg", "oga", "m4a", "mp4", "aac", "caf", "mid",
    "midi",
];

/// A change that the user asks for in the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Play the arrangement from the song position.
    Play,
    /// Stop, or go to the start if already stopped.
    Stop,
    /// Go to bar 1.
    ToStart,
    /// Play as Space does from stop. The window decides by its view: in the
    /// Arrangement view the arrangement from the start marker (see
    /// [`crate::settings::SpaceStart`]), in the Session view the grid, in the other views
    /// what played last.
    PlayStart,
    /// The same as [`Action::PlayStart`], but the arrangement goes on from its stop
    /// position, also after a click on another place.
    Continue,
    /// Play the grid of the Session view (see [`Controller::play_grid`]).
    PlayGrid,
    /// Set the tempo in BPM.
    Tempo(f64),
    /// Set the time signature.
    Signature(TimeSignature),
    /// Turn the loop on or off.
    LoopEnabled(bool),
    /// Set the loop range in ticks (start, end) and turn the loop on.
    LoopTicks(f64, f64),
    /// Set the loop range in bars. The loop state (on or off) does not change.
    LoopRange {
        /// The first bar. Bars start at 1.
        start_bar: u64,
        /// The length in bars.
        bars: u64,
    },
    /// Turn the metronome on or off.
    Metronome(bool),
    /// Open the file dialog.
    OpenFileDialog,
    /// Load audio files into new tracks.
    Load(Vec<PathBuf>),
    /// Add a track at the end, or directly after a track.
    AddTrack(NewTrack, Option<TrackId>),
    /// Put a copy of a track directly after it.
    DuplicateTrack(TrackId),
    /// Make the engine lighter: threads, block size, or stop all sound.
    EngineFix(super::engine_load::EngineFix),
    /// Freeze each MIDI track that is not frozen, as one undo step.
    FreezeAllMidi,
    /// Change the routing of the mix: groups, outputs, inputs, side-chains.
    Routing(RoutingAction),
    /// Move a dragged track to a place in the track list and into a group or out of it.
    DropTrack(TrackId, TrackDrop),
    /// Remove a track.
    RemoveTrack(TrackId),
    /// Select a track: the target of the Delete key and of the device panel.
    SelectTrack(TrackId),
    /// Select a channel in the mixer: a track as [`Action::SelectTrack`] does,
    /// or a return track or the master. The device panel shows it.
    SelectChannel(ChannelTarget),
    /// Select a track and show its instrument in the device panel.
    OpenInstrument(TrackId),
    /// Clear the held peak of a channel, or of all channels (`None`).
    ResetPeaks(Option<ChannelTarget>),
    /// Open the window that renames a track.
    OpenRename(TrackId),
    /// A step of the companion mode: ask the agent, stop a task, A/B, keep
    /// or throw away a proposal.
    Agent(super::agents::AgentAction),
    /// Open the window that saves a track as a preset.
    OpenSaveTrackPreset(TrackId),
    /// Save a track as the track preset with this name.
    SaveTrackPreset(TrackId, String),
    /// Add the default MIDI track after a track, or at the end.
    AddDefaultMidiTrack(Option<TrackId>),
    /// Use a track preset for new MIDI tracks, or the factory default (`None`).
    DefaultMidiTrack(Option<std::path::PathBuf>),
    /// Give a track a new name.
    RenameTrack(TrackId, String),
    /// Set the color of a track (palette index), or use the color of its position (`None`).
    TrackColor(TrackId, Option<u8>),
    /// Put a new instrument into a MIDI track, or remove its instrument (`None`).
    SetInstrument(TrackId, Option<InstrumentChoice>),
    /// Change the classic synth of a MIDI track into the synth version 2.
    ConvertSynth(TrackId),
    /// Put a copy of the instrument of a track into another MIDI track (from, to).
    CopyInstrument(TrackId, TrackId),
    /// Go to a position in ticks.
    Locate(f64),
    /// Move a timeline clip to a position in ticks, and to another track if `Some`.
    MoveClip(ClipId, f64, Option<TrackId>),
    /// Move the start of a timeline clip to a position in ticks.
    TrimClipStart(ClipId, f64),
    /// Move the end of a timeline clip to a position in ticks.
    TrimClipEnd(ClipId, f64),
    /// Stretch a clip with its content (factor of the length).
    StretchClip(ClipId, f64),
    /// Split a timeline clip at a position in ticks.
    SplitClip(ClipId, f64),
    /// Put a copy of a timeline clip directly after it.
    DuplicateClip(ClipId),
    /// Copy timeline clips with their tracks and distances.
    CopyClips(Vec<ClipId>),
    /// Copy timeline clips and remove them.
    CutClips(Vec<ClipId>),
    /// Put the copied clips on a track (and the tracks below it) at a position in ticks.
    PasteClip(TrackId, f64),
    /// An edit of a time range on tracks, from a start to an end in ticks.
    Range(RangeEdit, Vec<TrackId>, f64, f64),
    /// Remove a timeline clip.
    DeleteClip(ClipId),
    /// Repeat the content of a timeline clip for a length in ticks, or play it one time (`None`).
    ClipLoop(ClipId, Option<f64>),
    /// Turn warp on with the original tempo in BPM, or off (`None`).
    Warp(ClipId, Option<f64>),
    /// Turn warp of several audio clips on (`true`) or off, in one undo step.
    WarpClips(Vec<ClipId>, bool),
    /// Turn warp on with the tempo of the audio (see `Controller::turn_warp_on`).
    WarpOn(ClipId),
    /// An audio clip edit, a take edit or a recording setting.
    Edit(EditAction),
    /// Load an audio file into a new clip on a track at a position in ticks.
    AddClipFromFile(TrackId, PathBuf, f64),
    /// Run the last command again for the selected object, or select the next object
    /// (`true`) and run it there (see [`super::again`]).
    Again(bool),
    /// Undo the last edit.
    Undo,
    /// Undo the edit with this number (`Controller::last_edit`), if it is the last one.
    UndoEdit(u64),
    /// Do the last undone edit again.
    Redo,
    /// Start or stop the arrangement recording.
    ArrangementRecord(bool),
    /// "●" of the transport bar or Ctrl+R. The window gives the target, see
    /// [`super::session::record_press`].
    Record,
    /// Change a mixer channel.
    Channel(ChannelTarget, ChannelParam),
    /// Set a send.
    Send {
        /// The track.
        track: TrackId,
        /// The return track.
        target: ReturnId,
        /// The level as a linear gain.
        level: f32,
        /// Tells if the send is pre-fader.
        pre_fader: bool,
    },
    /// Add a return track.
    AddReturn,
    /// Remove a return track.
    RemoveReturn(ReturnId),
    /// Press a clip slot (track, scene index).
    PressSlot(TrackId, usize),
    /// Release a clip slot (track, scene index).
    ReleaseSlot(TrackId, usize),
    /// Launch a scene (scene index).
    LaunchScene(usize),
    /// Stop the session clip of a track, or of all tracks for `None`.
    StopClips(Option<TrackId>),
    /// Stop all session clips and play the arrangement again.
    BackToArrangement,
    /// Set the launch grid.
    Quantization(Quantization),
    /// Add a scene.
    AddScene,
    /// Add scenes at the bottom until there are this many: a free row of the
    /// Session view becomes a scene.
    AddScenes(usize),
    /// Remove a scene (scene index).
    RemoveScene(usize),
    /// Insert an empty scene at a position (scene index).
    InsertScene(usize),
    /// Insert an empty scene at a position (scene index) with a name of the list of lines.
    InsertNamedScene(usize, String),
    /// Give a scene a name of the list of lines (scene index).
    NameScene(usize, String),
    /// Set how many times a line plays in order and in the song.
    SceneRepeats(usize, u32),
    /// Play the lines in order: from this line, or on from the line that plays.
    PlayLines(Option<usize>),
    /// End the order of the lines: the line that plays goes on in a loop.
    LeaveLineOrder,
    /// Copy cells or lines of the grid into the arrangement and show them there.
    ToArrangement(GridPart, ArrangePlace),
    /// Make the song from the lines: ask first if the arrangement is not empty.
    OpenMakeSong,
    /// Make a line of the grid from a section of the song (section index).
    SectionToLine(usize),
    /// Put a copy of a scene with its clips below it.
    DuplicateScene(usize),
    /// Move a scene to a position (from, to).
    MoveScene(usize, usize),
    /// Make a scene below the selected scene from the clips that play.
    CaptureScene,
    /// Select a scene (scene index).
    SelectScene(usize),
    /// Move the scene selection by a number of rows (negative: up).
    MoveSceneSelection(isize),
    /// Launch the selected scene.
    LaunchSelectedScene,
    /// Open the window that renames a scene.
    OpenSceneRename(usize),
    /// Give a scene a new name.
    RenameScene(usize, String),
    /// Set the color of a scene (palette index), or no color.
    SceneColor(usize, Option<u8>),
    /// Set the tempo of a scene in BPM, or none.
    SceneTempo(usize, Option<f64>),
    /// Set the length of a line in bars, or `None` for its longest clip.
    SceneBars(usize, Option<u32>),
    /// Set the length of the clip in a slot in bars.
    SlotBars(TrackId, usize, u32),
    /// Set the time signature of a scene, or none.
    SceneSignature(usize, Option<TimeSignature>),
    /// Set the follow action of a scene, or none.
    SceneFollow(usize, Option<FollowAction>),
    /// Set the launch settings of a slot clip (track, scene index).
    SlotLaunch(TrackId, usize, ClipLaunch),
    /// Put the copied clip into a slot (track, scene index).
    PasteSlot(TrackId, usize),
    /// Put a copy of a slot clip into the slot below (track, scene index).
    DuplicateSlot(TrackId, usize),
    /// Move a clip to another slot (from, to). With `true`, copy it.
    MoveSlot((TrackId, usize), (TrackId, usize), bool),
    /// Open the file dialog for a clip slot (track, scene index).
    OpenSlotDialog(TrackId, usize),
    /// Load an audio file into a clip slot. The clip is looped.
    LoadSlot(PathBuf, TrackId, usize),
    /// Put a copy of the timeline clip under the play head into a slot of its track.
    CopyArrangementToSlot(TrackId, usize),
    /// Put a copy of a timeline clip into a slot (clip, track, scene index).
    ClipToSlot(ClipId, TrackId, usize),
    /// Copy the clip of a slot (track, scene index) to the timeline of a
    /// track at a tick.
    SlotToTrack((TrackId, usize), TrackId, f64),
    /// Set the heights of the clip rows of tracks in the Arrangement view
    /// (`None`: the default height). Not an undo step.
    TrackHeights(Vec<(TrackId, Option<f32>)>),
    /// Empty a clip slot (track, scene index).
    ClearSlot(TrackId, usize),
    /// Copy a block of slots: the tracks and the scene rows.
    CopySlots(Vec<TrackId>, Range<usize>),
    /// Copy a block of slots, then empty them (one undo step).
    CutSlots(Vec<TrackId>, Range<usize>),
    /// Empty a block of slots (one undo step).
    ClearSlots(Vec<TrackId>, Range<usize>),
    /// Put a copy of a block of slots under it (one undo step).
    DuplicateSlots(Vec<TrackId>, Range<usize>),
    /// Move a block of slots by visible tracks and rows (one undo step). With
    /// `true`, copy it.
    MoveSlots(Vec<TrackId>, Range<usize>, (isize, isize), bool),
    /// Set the launch mode of a clip slot (track, scene index).
    SlotMode(TrackId, usize, LaunchMode),
    /// Set if the clip of a slot repeats (track, scene index).
    SlotLoop(TrackId, usize, bool),
    /// Let the clips of some slots repeat, or play one time (one undo step).
    SlotsLoop(Vec<(TrackId, usize)>, bool),
    /// Set how often the clips of some slots play in their lines (one undo step).
    SlotsRepeat(Vec<(TrackId, usize)>, ClipRepeat),
    /// Set a parameter of the instrument of a track (track, parameter index, value).
    InstrumentParam(TrackId, usize, f32),
    /// Set more than one instrument parameter in one undo step (track, index and value pairs).
    InstrumentParams(TrackId, Vec<(usize, f32)>),
    /// Show the output of the instrument of a track in the synth scope, or of no instrument.
    InstrumentScope(Option<TrackId>),
    /// Add a Mod kit route to an instrument (with the kit modulators that it reads).
    AddModRoute(crate::controller::mods::ModOwner, sounder_modkit::Route),
    /// Replace the Mod kit patch of an instrument: routes, LFOs, envelopes and lanes.
    SetMods(crate::controller::mods::ModOwner, sounder_modkit::ModPatch),
    /// Replace the patch of a Sounder Patch in one undo step (the label),
    /// which merges with the steps of the same merge key that come fast.
    SetPatch(
        crate::controller::PatchOwner,
        Box<sounder_patch::Patch>,
        String,
        Option<String>,
    ),
    /// Load the audio file of a clip into a sample (from 0) of a Sounder Patch instrument.
    PatchSampleFromClip(crate::controller::PatchOwner, usize, ClipId),
    /// Open the file dialog for a sample (from 0) of a Sounder Patch instrument.
    OpenPatchSampleDialog(crate::controller::PatchOwner, usize),
    /// Load an audio file into a sample (from 0) of a Sounder Patch instrument.
    PatchSample(crate::controller::PatchOwner, usize, PathBuf),
    /// Remove a sample (from 0) of a Sounder Patch instrument.
    ClearPatchSample(crate::controller::PatchOwner, usize),
    /// Link two nodes of the voice route of a Synth v2 with a level (or set the level of the link).
    LinkNodes(
        crate::controller::mods::ModOwner,
        sounder_core::route::Node,
        sounder_core::route::Node,
        f32,
    ),
    /// Remove a link of the voice route of a Synth v2 (from, to).
    UnlinkNodes(
        crate::controller::mods::ModOwner,
        sounder_core::route::Node,
        sounder_core::route::Node,
    ),
    /// Put a ready route on a Synth v2.
    RoutePreset(
        crate::controller::mods::ModOwner,
        crate::controller::RoutePreset,
    ),
    /// Remove all links of the voice route of a Synth v2: the fixed flow plays.
    ClearRoute(crate::controller::mods::ModOwner),
    /// Set the drawn response of filter 1 or 2 (0 or 1) of a Synth v2. No points: the default.
    FilterResponse(crate::controller::mods::ModOwner, usize, Vec<[f32; 2]>),
    /// Put a state of a built-in instrument (values, Mod kit, tables, route) in one undo step with a label.
    ApplyState(sounder_plugin::Owner, Vec<u8>, String),
    /// Play A (`false`) or B (`true`) of the A/B compare of an instrument.
    CompareSelect(sounder_plugin::Owner, bool),
    /// Copy the state that plays to the other side of the A/B compare.
    CompareCopy(sounder_plugin::Owner),
    /// Move the continuous parameters of an instrument by random steps: the
    /// amount (0 to 1) and the seed (see `Controller::mutate`).
    Mutate(Owner, f32, u64),
    /// Open the file dialog for a sample: the sampler of a track (index 0) or a drum pad.
    OpenSampleDialog(TrackId, usize),
    /// Open the file dialog for the sample of the sampler of a rack chain (track, chain index).
    OpenChainSampleDialog(TrackId, usize),
    /// Load a sample into the sampler of a track (index 0) or into a drum pad.
    LoadSample(PathBuf, TrackId, usize),
    /// Remove the sample of a sampler (index 0) or of a drum pad.
    ClearSample(TrackId, usize),
    /// Open the folder dialog for the zones of the sampler of a track.
    OpenSampleFolderDialog(TrackId),
    /// Open the folder dialog for a new sample folder of the browser, and the Settings window.
    ChooseSampleFolder,
    /// Map the audio files of a folder to the zones of the sampler of a track.
    LoadSampleFolder(TrackId, PathBuf),
    /// Set the zones of the sampler of a track (an empty list: one sample on all keys).
    SampleZones(TrackId, Vec<sounder_model::SampleZone>),
    /// Measure the latency of the external instrument of a track.
    MeasureLatency(TrackId),
    /// Set the impulse file of a convolution reverb, or its factory space (`None`).
    Impulse(DeviceId, Option<PathBuf>),
    /// Open the file dialog for the impulse file of a convolution reverb.
    OpenImpulseDialog(DeviceId),
    /// Play a drum pad (track, pad, velocity), or end it (velocity 0).
    PreviewPad(TrackId, usize, u8),
    /// Turn the note repeat of a track on with a step length in ticks, or off (`None`).
    NoteRepeat(TrackId, Option<f64>),
    /// Turn the mute of a drum pad (track, pad) on or off.
    PadMute(TrackId, usize, bool),
    /// Turn the solo of a drum pad (track, pad) on or off.
    PadSolo(TrackId, usize, bool),
    /// Turn off all mutes and solos of the pads of a drum machine.
    ClearPadMutes(TrackId),
    /// Copy a drum pad (track, pad) onto another drum pad (track, pad).
    CopyPad((TrackId, usize), (TrackId, usize)),
    /// Open the file dialog to load (`false`) or save (`true`) a drum kit.
    OpenKitDialog(TrackId, bool),
    /// Load a drum kit file into the drum machine of a track.
    LoadKit(PathBuf, TrackId),
    /// Save the drum machine of a track as a kit file.
    SaveKit(PathBuf, TrackId),
    /// Put an empty MIDI clip into a slot (track, scene index).
    InsertMidiClip(TrackId, usize),
    /// Make a clip in an empty slot of the notes that its track played with no recording on.
    CaptureMidiToSlot(TrackId, usize),
    /// Replace the notes, the length and the step settings of a MIDI clip.
    SetSteps(ClipRef, Vec<Note>, f64, StepSettings, &'static str),
    /// Arm a track for the recording, or disarm it.
    Arm(TrackId, bool),
    /// Arm a MIDI track and disarm the other MIDI tracks.
    ArmOnly(TrackId),
    /// Set when a MIDI track plays its MIDI input.
    Monitor(TrackId, Monitor),
    /// Set the MIDI input route of a MIDI track.
    MidiInputRoute(TrackId, MidiInputRoute),
    /// Set the MIDI output route of a MIDI track, or stop its MIDI output.
    MidiOutputRoute(TrackId, Option<MidiOutputRoute>),
    /// Turn the overdub into the session clips that play on or off.
    Overdub(bool),
    /// Record the notes of the keys into the MIDI clip of a slot (track,
    /// scene index), or end this overdub.
    OverdubClip(TrackId, usize),
    /// Launch the line of an empty clip slot (track, scene index) and record
    /// into the slot for the length of the line.
    RecordSlot(TrackId, usize),
    /// Record into an empty clip slot (track, scene index) until a press ends it.
    RecordSlotOpen(TrackId, usize),
    /// Cancel the slot recording of a track that waits or runs. No clip comes of it.
    CancelSlotRecord(TrackId),
    /// Set if an arrangement loop recording keeps the notes of all passes.
    LoopRecordAllPasses(bool),
    /// Set if the clip editor opens the clip of a slot recording when it ends.
    OpenRecordedClip(bool),
    /// Open a recent project. The window asks about unsaved changes first.
    OpenRecentProject(std::path::PathBuf),
    /// Set the grid for the note starts of a recording.
    RecordQuantization(Quantization),
    /// Copy the MIDI clip of a slot (track, scene index) to the timeline at bar 1, four times.
    PutOnTimeline(TrackId, usize),
    /// Start a note on the keys track and the armed tracks (pitch, velocity).
    NoteOn(u8, u8),
    /// End a note on the keys track and the armed tracks.
    NoteOff(u8),
    /// Open (`true`) or close a MIDI input port by its ID.
    MidiInput(String, bool),
    /// Open (`true`) or close a MIDI output port by its ID.
    MidiOutput(String, bool),
    /// Send the MIDI clock to an output port (by name), or stop it.
    ClockOutput(String, bool),
    /// Follow the MIDI clock of an input port (by name), or stop the follow.
    ClockFollow(Option<String>),
    /// Open the file dialog to export a MIDI clip as a MIDI file.
    OpenMidiExportDialog(ClipRef),
    /// Wait for a MIDI controller for a target.
    Learn(LearnTarget),
    /// Stop the wait of MIDI learn.
    CancelLearn,
    /// Turn the map mode on or off: a click on a control starts its MIDI learn.
    SetMapMode(bool),
    /// Remove the MIDI controller connection of a target.
    ForgetLearn(LearnTarget),
    /// Set the amount of a target of a modulator, add it, or remove it (`None`).
    Modulation(
        sounder_engine::DeviceId,
        sounder_model::AutomationTarget,
        Option<f32>,
    ),
    /// Set if a target of a modulator moves to both sides of its value.
    ModulationPolarity(
        sounder_engine::DeviceId,
        sounder_model::AutomationTarget,
        bool,
    ),
    /// Start the map mode of a modulator: the next click on a knob makes a target. `None` ends it.
    ModulationMap(Option<sounder_engine::DeviceId>),
    /// Make the parameter of a clicked control a target of the modulator in the map mode.
    MapModulation(LearnTarget),
    /// Add an LFO that moves the parameter of a control.
    AddLfoOn(LearnTarget),
    /// Wait for a computer key for a target.
    LearnKey(LearnTarget),
    /// Remove the key mapping of a target.
    ForgetKey(LearnTarget),
    /// A press of a mapped key, or of a key for a waiting key mapping (the key name).
    PressKey(String),
    /// One tap of tap tempo.
    TapTempo,
    /// Nudge the tempo: 1 faster, -1 slower, 0 back to the set tempo.
    Nudge(i8),
    /// Go back (negative) or forward (positive) in the undo history.
    StepHistory(i32),
    /// Insert an effect device at a position (from 0) in the chain of a channel, or at the end (`None`).
    InsertDevice(ChannelTarget, Option<usize>, DeviceChoice),
    /// Put a new effect device in the place of a device.
    ReplaceDevice(DeviceId, DeviceChoice),
    /// Scan the plugin folders again.
    RescanPlugins,
    /// Open the window of a plugin.
    OpenPluginWindow(Owner),
    /// Close the window of a plugin.
    ClosePluginWindow(Owner),
    /// Run a plugin in its own process (`true`) or in the Sounder process.
    SetPluginIsolated(Owner, bool),
    /// Start a crashed plugin process again.
    RestartPlugin(Owner),
    /// Start a plugin again with the default values and no state.
    RestartPluginDefaults(Owner),
    /// Load a preset file into a plugin.
    LoadPreset(Owner, std::path::PathBuf),
    /// Load the next (1) or the previous (-1) preset of a plugin.
    StepPreset(Owner, isize),
    /// Open the window that saves the state of a plugin as a user preset.
    OpenSavePreset(Owner),
    /// Save the state of a plugin as a user preset with this name.
    SavePreset(Owner, String, Vec<String>),
    /// Open the file dialog that imports (`false`) or exports (`true`) an FM6 SysEx voice.
    OpenSysexDialog(Owner, bool),
    /// Open the file dialog that loads (`false`) or saves (`true`) a `.vstpreset` file.
    OpenVstPresetDialog(Owner, bool),
    /// Open the window with all parameters of a plugin and a search field.
    OpenPluginParams(Owner),
    /// Open the file dialog for the user wavetable of oscillator `usize` (from 0) of a Synth v2.
    OpenWavetableDialog(TrackId, usize),
    /// Open the file dialog for new sample zones of a Workstation, from a key.
    OpenZoneDialog(TrackId, u8),
    /// Add a sample zone for each file to a Workstation, from a key.
    AddZoneFiles(TrackId, Vec<PathBuf>, u8),
    /// Add a sample zone with the audio of a clip to a Workstation on a key.
    AddZoneClip(TrackId, ClipId, u8),
    /// Replace the sample zones of a Workstation.
    SetZones(TrackId, sounder_core::zones::ZoneMap),
    /// Import a WAV file as the user wavetable of an oscillator of a Synth v2.
    ImportWavetable(TrackId, usize, PathBuf),
    /// Make the user wavetable of an oscillator of a Synth v2 from an audio clip.
    WavetableFromClip(TrackId, usize, ClipId),
    /// Remove the user wavetable of an oscillator of a Synth v2.
    ClearWavetable(TrackId, usize),
    /// Open the wavetable editor for an oscillator (from 0) of a Synth v2.
    OpenWaveEditor(TrackId, usize),
    /// Apply an editor edit to the user wavetable of an oscillator of a Synth v2.
    EditWavetable(TrackId, usize, sounder_dsp::wavedit::WaveEdit),
    /// Put a factory wavetable (by its name) on an oscillator of a Synth v2.
    FactoryWavetable(TrackId, usize, String),
    /// Set the remap curve of an oscillator of a Synth v2 (no points: none).
    SetRemap(TrackId, usize, Vec<[f32; 2]>),
    /// Remove an effect device.
    RemoveDevice(DeviceId),
    /// Move an effect device to a position (from 0) in its chain.
    MoveDevice(DeviceId, usize),
    /// Move a device, or a copy of it (`copy`), to a position in any chain: a
    /// channel, a rack chain or a pad chain (`None`: the end). The position is
    /// the index before the move.
    MoveDeviceToChain {
        /// The device.
        device: DeviceId,
        /// The chain of the new place.
        chain: ChainRef,
        /// The position in the chain, or `None` for the end.
        position: Option<usize>,
        /// Tells if a copy goes to the new place and the device stays.
        copy: bool,
    },
    /// Put a copy of a device directly after it.
    DuplicateDevice(DeviceId),
    /// Copy a device for a paste.
    CopyDevice(DeviceId),
    /// Copy a device for a paste and remove it.
    CutDevice(DeviceId),
    /// Insert the copied device into the chain of a channel at a position (`None`: the end).
    PasteDevice(ChannelTarget, Option<usize>),
    /// Select a device in the device panel and show its channel.
    SelectDevice(ChannelTarget, DeviceId),
    /// Add a plugin parameter to the favorites of its plugin, or remove it.
    ToggleFavorite(Owner, usize),
    /// Turn the bypass of an effect device on or off.
    DeviceBypass(DeviceId, bool),
    /// Set a parameter of an effect device (device, parameter index, value).
    DeviceParam(DeviceId, usize, f32),
    /// Set more than one parameter of an effect device in one undo step (parameter index, value).
    DeviceParams(DeviceId, Vec<(usize, f32)>),
    /// Set parameters of an effect device in an undo step of its own with this label.
    EditDevice(DeviceId, &'static str, Vec<(usize, f32)>),
    /// Set parameters of an effect device while the user draws over them: the whole drag is one
    /// undo step with this label, also if each step changes other parameters.
    DrawDevice(DeviceId, &'static str, Vec<(usize, f32)>),
    /// Set parameters of a device that a drag with a number draws one after the other (see
    /// [`Controller::draw_device_params`]).
    DrawDeviceParams(DeviceId, u64, Vec<(usize, f32)>),
    /// Add a point to an EQ at a frequency in Hz and a gain in dB.
    AddEqPoint(DeviceId, f32, f32),
    /// Listen to a point of an EQ (from 0), or to the full sound.
    ListenEqPoint(Option<(DeviceId, usize)>),
    /// Split the band of a distortion at a frequency in Hz.
    SplitBand(DeviceId, f32),
    /// Remove a band (from 0) of a distortion.
    RemoveBand(DeviceId, usize),
    /// Copy the values of a band (from 0) of a distortion to its other bands.
    CopyBand(DeviceId, usize),
    /// Let a band of a distortion or of a multiband compressor (from 0) sound alone, or all bands.
    SoloBand(Option<(DeviceId, usize)>),
    /// Listen to the side-chain of a compressor or a gate, or to the full sound.
    ListenSideChain(Option<DeviceId>),
    /// Stop the picture of the spectrum analyzer, or let it run again.
    FreezeAnalyzer(bool),
    /// Start the highest levels of the spectrum analyzer again.
    ClearHeldLevels,
    /// Keep the curve of the spectrum analyzer under a name, or forget the kept curve.
    KeepCurve(Option<String>),
    /// Ask for the level history of these devices, and of no other one.
    TraceDevices(Vec<DeviceId>),
    /// Show the level of a band of a distortion (from 0).
    WatchBand(DeviceId, usize),
    /// Set the number of points of a new EQ (3 or 5) in the settings.
    EqStartPoints(usize),
    /// Show the spectrum of the output of a device, or of no device.
    Scope(Option<DeviceId>),
    /// Open a clip in the clip editor (piano roll and clip envelopes) and show the "Clip" tab.
    OpenEditor(ClipRef),
    /// Select a clip: the clip editor shows it.
    SelectClip(ClipRef),
    /// Open a tab of the view tab bar, or make it active if it is open.
    OpenTab(crate::settings::ViewTab),
    /// Show a tab of the detail area at the bottom of the window.
    ShowDetail(crate::settings::DetailTab),
    /// Show the notes of a clip of a track in the "Clip" tab: the open clip
    /// if it is on the track, else the first clip of the track.
    EditNotes(TrackId),
    /// Give a clip a new name.
    RenameClip(ClipRef, String),
    /// Open the rename window for a clip.
    OpenClipRename(ClipRef),
    /// Give a clip a color index, or the color of its track (`None`).
    ClipColor(ClipRef, Option<u8>),
    /// Set the gain of the audio clip of a slot (track, scene) in dB.
    SlotGain(TrackId, usize, f32),
    /// Turn warp of the audio clip of a slot on with the original tempo in
    /// BPM, or off (`None`).
    SlotWarp(TrackId, usize, Option<f64>),
    /// Turn warp of the audio clip of a slot on with the tempo of the audio
    /// (see `Controller::turn_slot_warp_on`).
    SlotWarpOn(TrackId, usize),
    /// Set the warp mode of the audio clip of a slot.
    SlotWarpMode(TrackId, usize, WarpMode),
    /// Set the transpose of the audio clip of a slot in semitones.
    SlotTranspose(TrackId, usize, f32),
    /// Play the audio clip of a slot backwards (`true`) or forwards.
    SlotReverse(TrackId, usize, bool),
    /// Set the fade in and the fade out of the audio clip of a slot in milliseconds.
    SlotFades(TrackId, usize, f32, f32),
    /// Set the length of a MIDI clip in ticks.
    ClipLength(ClipRef, f64),
    /// Make an empty MIDI clip on the timeline of a track (track, start tick,
    /// length in ticks), and open it in the clip editor.
    InsertTimelineMidiClip(TrackId, f64, f64),
    /// Replace the notes of a MIDI clip. The text names the undo step.
    SetNotes(ClipRef, Vec<Note>, String),
    /// Give a MIDI clip a groove of the pool as its live groove (pool index), or `None`.
    LiveGroove(ClipRef, Option<usize>, sounder_model::GrooveAmounts),
    /// Fill a range of a MIDI clip (start and end in ticks) with generated
    /// notes. `true` removes the old notes in the range.
    GenerateNotes(ClipRef, crate::controller::Generator, f64, f64, bool),
    /// Set the loop of a MIDI clip: start and end in ticks.
    MidiClipLoop(ClipRef, f64, f64),
    /// Remove the part before the loop start of a MIDI clip.
    CropMidiClip(ClipRef),
    /// Copy the loop of a MIDI clip after its end.
    DuplicateMidiLoop(ClipRef),
    /// Insert silence (positive ticks) or delete time (negative) at a tick of a MIDI clip.
    ShiftMidiTime(ClipRef, f64, f64),
    /// Set the project scale, or no scale.
    ProjectScale(Option<sounder_model::ProjectScale>),
    /// Replace the controller values of a MIDI clip. The text names the undo step.
    SetControls(ClipRef, Vec<ControlPoint>, String),
    /// Start a note on the instrument of a track (track, pitch, velocity), or end it (velocity 0).
    PreviewNote(TrackId, u8, u8),
    /// Hear a sound in the song before the choice (see [`crate::controller::Try`]).
    TrySound(crate::controller::TryRequest),
    /// Keep the sound of the try as one undo step.
    KeepTry,
    /// End the try: the song is as before it.
    DropTry,
    /// Open the window that finds a parameter for a new automation lane of a channel.
    ChooseAutomation(ChannelTarget),
    /// Open the window that finds the parameter for the clip envelope editor,
    /// beside a button.
    ChooseClipEnvelope(AutomationOwner, eframe::egui::Rect),
    /// Show the envelope of a parameter in the clip envelope editor of the open clip.
    ShowClipEnvelope(AutomationOwner, AutomationTarget),
    /// Open the window "Add instrument" or "Replace instrument".
    ChooseSound(SoundGoal),
    /// Go to the lane of a parameter in the Arrangement. A missing lane is added.
    ShowAutomation(ChannelTarget, AutomationTarget),
    /// Show the automation lanes of a channel as one thin strip (`true`) or all of them.
    FoldLanes(ChannelTarget, bool),
    /// Remove an automation lane with its points.
    RemoveAutomationLane(AutomationOwner, AutomationTarget),
    /// Add an automation point (position in ticks, value).
    AddAutomationPoint(AutomationOwner, AutomationTarget, f64, f32),
    /// Move an automation point (index, new position in ticks, new value).
    MoveAutomationPoint(AutomationOwner, AutomationTarget, usize, f64, f32),
    /// Remove an automation point (index).
    RemoveAutomationPoint(AutomationOwner, AutomationTarget, usize),
    /// Remove the points of one lane, or of all lanes of the owner.
    ClearAutomation(AutomationOwner, Option<AutomationTarget>),
    /// Set the curve of the segment after an automation point (index, curve).
    SetAutomationCurve(AutomationOwner, AutomationTarget, usize, f32),
    /// Move automation points (indexes, ticks, value change).
    MoveAutomationPoints(AutomationOwner, AutomationTarget, Vec<usize>, f64, f32),
    /// Remove automation points (indexes).
    RemoveAutomationPoints(AutomationOwner, AutomationTarget, Vec<usize>),
    /// Draw automation points (tick and value of each).
    DrawAutomation(AutomationOwner, AutomationTarget, Vec<(f64, f32)>),
    /// Write an automation shape into a time range of a lane.
    AutomationShape(AutomationOwner, AutomationTarget, ShapeEdit),
    /// Scale the values of automation points (indexes, factor, the value that stays).
    ScaleAutomationPoints(
        AutomationOwner,
        AutomationTarget,
        Vec<usize>,
        f32,
        ScaleFrom,
    ),
    /// Stretch automation points in time from the first one (indexes, factor).
    StretchAutomationPoints(AutomationOwner, AutomationTarget, Vec<usize>, f64),
    /// Move, copy or delete a section of the song.
    Section(SectionEdit),
    /// Add a locator at a position in ticks.
    AddLocator(f64),
    /// Rename a locator (index, name).
    RenameLocator(usize, String),
    /// Move a locator (index, position in ticks).
    MoveLocator(usize, f64),
    /// Remove a locator (index).
    RemoveLocator(usize),
    /// Go to a locator (index).
    LocateLocator(usize),
    /// Go to the next locator (`true`) or the previous one.
    JumpLocator(bool),
    /// Add a tempo point (position in ticks, BPM, ramp to the next point).
    AddTempoPoint(f64, f64, bool),
    /// Move a tempo point (index, position in ticks, BPM).
    MoveTempoPoint(usize, f64, f64),
    /// Turn the ramp of a tempo point on or off.
    SetTempoRamp(usize, bool),
    /// Remove a tempo point (index).
    RemoveTempoPoint(usize),
    /// Add a time signature change at a position in ticks.
    AddSignatureChange(f64, TimeSignature),
    /// Remove a time signature change (index).
    RemoveSignatureChange(usize),
    /// Make clips of the notes that the keys and the armed tracks played with no recording.
    CaptureMidi,
    /// Add a factory groove to the groove pool (index).
    AddFactoryGroove(usize),
    /// Make a groove from a MIDI clip (grid in ticks, steps).
    ExtractGroove(ClipRef, f64, usize),
    /// Remove a groove from the pool (index).
    RemoveGroove(usize),
    /// Write a groove of the pool into a MIDI clip.
    CommitGroove(usize, ClipRef, GrooveAmounts),
    /// Remove timeline clips.
    DeleteClips(Vec<ClipId>),
    /// Copy timeline clips to the end of their range.
    DuplicateClips(Vec<ClipId>),
    /// Move timeline clips by ticks and track rows.
    MoveClips(Vec<ClipId>, f64, isize),
    /// Put copies of timeline clips at the places that a move by ticks and
    /// track rows gives (Ctrl+drag).
    CopyClipsBy(Vec<ClipId>, f64, isize),
    /// Move timeline clips on their tracks by ticks (the nudge keys). With
    /// `true` ("Ripple"), the later clips of their tracks move with them.
    NudgeClips(Vec<ClipId>, f64, bool),
    /// Remove timeline clips and close their gaps on their tracks ("Ripple").
    RippleDeleteClips(Vec<ClipId>),
    /// Move timeline clips by ticks on their tracks, with the later clips of
    /// their tracks ("Ripple").
    RippleMoveClips(Vec<ClipId>, f64),
    /// Play the audio under the pointer of a scrub of the ruler (ticks).
    Scrub(f64),
    /// End a scrub of the ruler.
    ScrubEnd,
    /// Solo one channel only: the other channels of its group lose the solo.
    SoloExclusive(ChannelTarget),
    /// Turn "solo safe" of a return track on or off.
    SoloSafe(ReturnId, bool),
    /// Turn the automation recording on or off.
    AutomationWrite(bool),
    /// Use the latch mode (`true`) or the touch mode for the automation recording.
    AutomationLatch(bool),
    /// Clear a loudness meter device, or the master loudness (`None`).
    ResetLoudness(Option<DeviceId>),
    /// Set the volume of the cue output in dB. The settings file keeps it.
    CueVolume(f32),
    /// Set the warp of the first sample of the sampler of a track, or turn it off.
    SampleWarp(TrackId, Option<sounder_model::SampleWarp>),
    /// Turn the warp of the first sample of the sampler of a track on with its tempo.
    SampleWarpOn(TrackId),
    /// Turn on again the lanes that a manual change turned off.
    ReenableAutomation,
    /// Put a browser item at a place: add, replace or load it.
    UseItem(BrowserItem, Place),
    /// Play a sample or the first sample of a kit once.
    PreviewItem(BrowserItem),
    /// Stop the preview.
    StopPreview,
    /// Show (`true`) or hide the browser.
    ShowBrowser(bool),
    /// Show the browser in its own window (`true`) or as a side panel.
    BrowserWindow(bool),
    /// Select a device for a hot-swap from the browser (place, name for people).
    HotSwap(Place, String),
    /// Add a browser item to the favorites, or remove it (item key).
    FavoriteItem(String),
    /// Add a browser item to the candidates (item key).
    AddCandidate(String),
    /// Remove a browser item from the candidates (item key).
    RemoveCandidate(String),
    /// Remove all candidates. The message has an "Undo".
    ClearCandidates,
    /// Put back the candidates that [`Action::ClearCandidates`] removed (item keys).
    RestoreCandidates(Vec<String>),
    /// Remove the marks of the heard rows of the browser.
    ClearHeardMarks,
    /// Sort the lists of the browser.
    SortBrowser(SortOrder),
    /// Remove the use counts of the browser items. The message has an "Undo".
    ResetBrowserUses,
    /// Put back the use counts that [`Action::ResetBrowserUses`] removed.
    RestoreBrowserUses(Uses),
    /// Add a note of the project (text and place).
    AddNote(String, NotePlace),
    /// Set a note to done (`true`) or open (number of the note).
    NoteDone(u32, bool),
    /// Change the text of a note.
    NoteText(u32, String),
    /// Remove a note. The message has an "Undo".
    RemoveNote(u32),
    /// Remove all done notes. The message has an "Undo".
    RemoveDoneNotes,
    /// Put back the notes that the actions above removed.
    RestoreNotes(Vec<ProjectNote>),
    /// Go to the bar and the track of a note.
    GoToNote(u32),
    /// Change what the person hears: "Dim", "Mono" or the reference.
    Listen(MonitorAction),
    /// Insert a device into a chain of a rack or a drum pad (chain, position or `None` for the end).
    InsertChainDevice(ChainRef, Option<usize>, DeviceChoice),
    /// Put a device into a new rack at its place.
    GroupIntoRack(DeviceId),
    /// Add a chain to a rack.
    AddChain(RackOwner),
    /// Remove a chain of a rack (chain index).
    RemoveChain(RackOwner, usize),
    /// Change a setting of a rack chain (chain index).
    ChangeChain(RackOwner, usize, ChainChange),
    /// Put an instrument into a chain of an instrument rack, or remove it (track, chain index).
    ChainInstrument(TrackId, usize, Option<InstrumentKind>),
    /// Change a parameter of the instrument of a rack chain (track, chain, parameter, value).
    ChainInstrumentParam(TrackId, usize, usize, f32),
    /// Put an instrument plugin into a chain of an instrument rack (track, chain index, plugin ID).
    ChainPlugin(TrackId, usize, String),
    /// Change a parameter of a plugin chain instrument (plugin ID, parameter, value).
    ChainPluginParam(DeviceId, usize, f32),
    /// Load an audio file into the sampler of a rack chain (track, chain index, file).
    ChainSample(TrackId, usize, PathBuf),
    /// Connect a macro of a rack to a parameter (macro index, target).
    MapMacro(RackOwner, usize, MacroTarget),
    /// Remove a macro mapping (index in the mapping list).
    UnmapMacro(RackOwner, usize),
    /// Show a box of the device panel collapsed (`true`) or open.
    SetCollapsed(sounder_model::CollapsedBox, bool),
    /// Give a rack macro a name (an empty name gives the default name).
    RenameMacro(RackOwner, usize, String),
    /// Change the range of a macro mapping (index in the mapping list, min, max).
    MacroRange(RackOwner, usize, f32, f32),
}

/// The number of times that "put on timeline" repeats a clip.
const TIMELINE_REPEATS: u32 = 4;

/// Give the toast text with an "Undo" link for an action that removes or
/// replaces something, or `None` for other actions. Call it before
/// [`apply`]: the text names the things that the action removes.
pub fn undo_text(project: &sounder_model::Project, action: &Action) -> Option<String> {
    let text = match action {
        Action::RemoveTrack(id) => format!("Track \"{}\" deleted.", project.track(*id)?.name),
        Action::RemoveReturn(id) => {
            format!(
                "Return track \"{}\" deleted.",
                project.return_track(*id)?.name
            )
        }
        Action::RemoveScene(scene) => {
            format!(
                "Scene {} deleted.",
                project.scenes().get(*scene).map(|_| scene + 1)?
            )
        }
        Action::ClearSlot(track, scene) => format!("Slot {track}:{} cleared.", scene + 1),
        Action::ClearSlots(tracks, rows) | Action::CutSlots(tracks, rows) => {
            let full = tracks
                .iter()
                .flat_map(|&track| rows.clone().map(move |row| (track, row)))
                .filter(|&(track, row)| project.slot(track, row).is_some())
                .count();
            match full {
                0 => return None,
                1 => "1 slot cleared.".to_owned(),
                _ => format!("{full} slots cleared."),
            }
        }
        Action::RemoveDevice(id) => format!("{} deleted.", project.device(*id)?.name()),
        Action::DeleteClip(_) => "Clip deleted.".to_owned(),
        Action::DeleteClips(clips) if clips.len() == 1 => "Clip deleted.".to_owned(),
        Action::DeleteClips(clips) if !clips.is_empty() => {
            format!("{} clips deleted.", clips.len())
        }
        Action::RippleDeleteClips(clips) if clips.len() == 1 => {
            "Clip deleted, the gap is closed.".to_owned()
        }
        Action::RippleDeleteClips(clips) if !clips.is_empty() => {
            format!("{} clips deleted, the gaps are closed.", clips.len())
        }
        Action::SetInstrument(track, choice) => {
            let old = project
                .track(*track)?
                .instrument
                .as_ref()?
                .name()
                .to_owned();
            match choice {
                Some(_) => format!("{old} replaced."),
                None => format!("{old} removed."),
            }
        }
        _ => return None,
    };
    Some(text)
}

impl Action {
    /// Tell if the user adds or changes a device with this action, so a new plugin can come.
    pub fn adds_plugin(&self) -> bool {
        matches!(
            self,
            Self::AddTrack(..)
                | Self::SetInstrument(..)
                | Self::InsertDevice(..)
                | Self::ReplaceDevice(..)
                | Self::InsertChainDevice(..)
                | Self::ChainPlugin(..)
                | Self::UseItem(..)
        )
    }
}

/// Apply an action. The file dialog actions are not applied here: the window opens the dialog.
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
    let result = apply_one(controller, action);
    if result.is_err() {
        remove_slot_row(controller, added);
    }
    result
}

/// Add the scenes down to the free row of the slot that `action` fills with
/// a clip. Give `true` if scenes were added.
pub fn add_slot_row(controller: &mut Controller, action: &Action) -> bool {
    // A paste fills the rows of the copied block.
    let rows = match action {
        Action::PasteSlot(..) => controller.slot_clipboard_rows().max(1),
        Action::MoveSlots(_, rows, ..) => rows.len(),
        _ => 1,
    };
    new_slot_row(action).is_some_and(|scene| controller.add_scenes_until(scene + rows))
}

/// Remove the scenes of [`add_slot_row`] again after the action failed.
pub fn remove_slot_row(controller: &mut Controller, added: bool) {
    // The undo step of the new scenes is the last step: the action failed
    // before its own step. A failed undo leaves empty scenes, no harm.
    if added {
        let _ = controller.undo();
    }
}

/// Give the scene row of the slot that `action` fills with a clip, or `None`.
fn new_slot_row(action: &Action) -> Option<usize> {
    match action {
        Action::InsertMidiClip(_, scene)
        | Action::CaptureMidiToSlot(_, scene)
        | Action::RecordSlot(_, scene)
        | Action::RecordSlotOpen(_, scene)
        | Action::PasteSlot(_, scene)
        | Action::MoveSlot(_, (_, scene), _)
        | Action::LoadSlot(_, _, scene)
        | Action::CopyArrangementToSlot(_, scene)
        | Action::ClipToSlot(_, _, scene)
        | Action::UseItem(BrowserItem::Sample(_), Place::Slot(_, scene)) => Some(*scene),
        Action::MoveSlots(_, rows, (_, down), _) => rows.start.checked_add_signed(*down),
        _ => None,
    }
}

/// Undo or redo with `action`. Give the text that tells what changed, or `None` for
/// an action that is no step in the undo history.
pub fn step_history(
    controller: &mut Controller,
    action: &Action,
) -> Result<Option<String>, String> {
    // The end of a try makes no redo step.
    let tries = controller.trying().is_some() && !matches!(action, Action::StepHistory(_));
    let undone = |label: String| {
        let redo = if tries {
            ""
        } else {
            " Ctrl+Shift+Z does it again."
        };
        format!("Undo: {label}.{redo}")
    };
    let redone = |label: String| format!("Redo: {label}. Ctrl+Z takes it back.");
    let text = match *action {
        Action::UndoEdit(edit) if controller.last_edit() != Some(edit) => {
            return Err(
                "Another edit came after it. Take the edits back one by one (Ctrl+Z).".into(),
            );
        }
        Action::Undo | Action::UndoEdit(_) => undone(controller.undo()?),
        Action::Redo => redone(controller.redo()?),
        Action::StepHistory(steps) => match (steps, controller.step_history(steps)) {
            (_, 0) => return Ok(None),
            (-1, _) => undone(controller.redo_label().unwrap_or_default().to_owned()),
            (1, _) => redone(controller.undo_label().unwrap_or_default().to_owned()),
            (..=0, done) => format!("Undo: {done} steps. Ctrl+Shift+Z does them again."),
            (_, done) => format!("Redo: {done} steps. Ctrl+Z takes them back."),
        },
        _ => return Ok(None),
    };
    Ok(Some(text))
}

/// Apply one action, see [`apply`].
fn apply_one(controller: &mut Controller, action: Action) -> Result<(), String> {
    match action {
        // The window goes to the start marker before it applies the action.
        Action::Play => controller.play(),
        Action::PlayStart | Action::Continue => controller.play_last_source(),
        Action::PlayGrid => controller.play_grid(),
        Action::Stop => controller.stop(),
        Action::ToStart => controller.locate_bar(1),
        Action::Tempo(bpm) => controller.set_tempo(bpm),
        Action::Signature(signature) => controller.set_signature(signature),
        Action::LoopEnabled(enabled) => controller.set_loop_enabled(enabled),
        Action::LoopTicks(start, end) => controller.set_loop_ticks(start, end)?,
        Action::LoopRange { start_bar, bars } => {
            let enabled = controller.settings().loop_enabled;
            controller.set_loop_bars(start_bar, bars)?;
            if !enabled {
                controller.set_loop_enabled(false);
            }
        }
        Action::Metronome(enabled) => controller.set_metronome(enabled),
        Action::OpenFileDialog
        | Action::OpenSlotDialog(..)
        | Action::OpenSampleDialog(..)
        | Action::OpenSampleFolderDialog(..)
        | Action::ChooseSampleFolder
        | Action::OpenImpulseDialog(..)
        | Action::OpenChainSampleDialog(..)
        | Action::OpenPatchSampleDialog(..)
        | Action::OpenKitDialog(..)
        | Action::OpenEditor(_)
        | Action::SelectClip(_)
        | Action::OpenTab(_)
        | Action::ShowDetail(_)
        | Action::EditNotes(_)
        | Action::OpenRecordedClip(_)
        | Action::EngineFix(_)
        | Action::OpenRecentProject(_)
        | Action::OpenMidiExportDialog(_)
        | Action::OpenRename(_)
        | Action::OpenSaveTrackPreset(_)
        | Action::DefaultMidiTrack(_)
        | Action::OpenSavePreset(_)
        | Action::OpenSysexDialog(..)
        | Action::OpenVstPresetDialog(..)
        | Action::OpenPluginParams(_)
        | Action::ChooseAutomation(_)
        | Action::ChooseClipEnvelope(..)
        | Action::ShowClipEnvelope(..)
        | Action::ChooseSound(_)
        | Action::ShowAutomation(..)
        | Action::OpenWavetableDialog(..)
        | Action::OpenZoneDialog(..)
        | Action::OpenWaveEditor(..)
        | Action::OpenSceneRename(_)
        | Action::OpenMakeSong
        | Action::Record
        | Action::OpenClipRename(_)
        | Action::SelectTrack(_)
        | Action::SelectChannel(_)
        | Action::OpenInstrument(_)
        | Action::SelectDevice(..)
        | Action::ShowBrowser(_)
        | Action::BrowserWindow(_)
        | Action::ClearHeardMarks
        | Action::HotSwap(..)
        | Action::FavoriteItem(_)
        | Action::AddCandidate(_)
        | Action::RemoveCandidate(_)
        | Action::ClearCandidates
        | Action::RestoreCandidates(_)
        | Action::SortBrowser(_)
        | Action::ResetBrowserUses
        | Action::RestoreBrowserUses(_)
        | Action::AddNote(..)
        | Action::NoteDone(..)
        | Action::NoteText(..)
        | Action::RemoveNote(_)
        | Action::RemoveDoneNotes
        | Action::RestoreNotes(_)
        | Action::GoToNote(_)
        | Action::Listen(_)
        | Action::Agent(_) => {}
        Action::UseItem(item, place) => controller.use_item(&item, place)?,
        Action::PreviewItem(item) => controller.preview(&item)?,
        Action::StopPreview => controller.stop_preview(),
        Action::Load(paths) => {
            for path in paths {
                controller.load(path)?;
            }
        }
        Action::AddTrack(new, after) => {
            controller.add_track(new, after)?;
        }
        Action::AddDefaultMidiTrack(after) => {
            controller.add_default_midi_track(after)?;
        }
        Action::SaveTrackPreset(track, name) => {
            controller.save_track_preset(track, &name)?;
        }
        Action::DuplicateTrack(id) => {
            controller.duplicate_track(id)?;
        }
        Action::FreezeAllMidi => {
            controller.freeze_all_midi()?;
        }
        Action::Routing(change) => change.apply(controller)?,
        Action::FoldLanes(channel, folded) => controller.set_lanes_folded(channel, folded)?,
        Action::DropTrack(track, place) => {
            controller.drop_track(track, place)?;
        }
        Action::RemoveTrack(id) => controller.remove_track(id)?,
        Action::RenameTrack(id, name) => controller.rename_track(id, &name)?,
        Action::TrackColor(id, color) => controller.set_track_color(id, color)?,
        Action::SetInstrument(track, choice) => controller.set_instrument(track, choice)?,
        Action::ConvertSynth(track) => controller.convert_synth(track)?,
        Action::CopyInstrument(from, to) => controller.copy_instrument(from, to)?,
        Action::Locate(ticks) => controller.locate(ticks),
        Action::MoveClip(id, start, track) => controller.move_clip(id, start, track)?,
        Action::TrimClipStart(id, start) => controller.trim_clip_start(id, start)?,
        Action::TrimClipEnd(id, end) => controller.trim_clip_end(id, end)?,
        Action::StretchClip(id, factor) => controller.stretch_clip(id, factor)?,
        Action::SplitClip(id, at) => {
            controller.split_clip(id, at)?;
        }
        Action::DuplicateClip(id) => {
            controller.duplicate_clip(id)?;
        }
        Action::CopyClips(ids) => {
            controller.copy_clips(&ids)?;
        }
        Action::CutClips(ids) => {
            controller.cut_clips(&ids)?;
        }
        Action::PasteClip(track, at) => {
            controller.paste_clip(track, at)?;
        }
        Action::Range(edit, tracks, start, end) => match edit {
            RangeEdit::Copy => {
                controller.copy_range(&tracks, start, end)?;
            }
            RangeEdit::Cut => {
                controller.cut_range(&tracks, start, end)?;
            }
            RangeEdit::Delete => controller.delete_range(&tracks, start, end),
            RangeEdit::Duplicate => {
                controller.duplicate_range(&tracks, start, end)?;
            }
            RangeEdit::InsertTime => controller.insert_time(&tracks, start, end - start),
            RangeEdit::DeleteTime => {
                controller.delete_time(start, end);
            }
        },
        Action::DeleteClip(id) => controller.delete_clip(id)?,
        Action::ClipLoop(id, length) => controller.set_clip_loop(id, length)?,
        Action::Warp(id, bpm) => controller.set_warp(id, bpm)?,
        Action::WarpOn(id) => {
            controller.turn_warp_on(id)?;
        }
        Action::WarpClips(ids, on) => controller.set_clips_warp(&ids, on)?,
        Action::Edit(edit) => apply_edit(controller, edit)?,
        Action::AddClipFromFile(track, path, at) => {
            controller.add_clip_from_file(track, path, at)?
        }
        Action::Again(_)
        | Action::Undo
        | Action::UndoEdit(_)
        | Action::Redo
        | Action::StepHistory(_) => {
            step_history(controller, &action)?;
        }
        Action::ArrangementRecord(on) => controller.set_arrangement_record(on)?,
        Action::Channel(target, param) => controller.set_channel(target, param)?,
        Action::ResetPeaks(Some(target)) => controller.clear_channel_hold(target),
        Action::ResetPeaks(None) => controller.clear_meter_hold(),
        Action::Send {
            track,
            target,
            level,
            pre_fader,
        } => controller.set_send(track, target, level, pre_fader)?,
        Action::AddReturn => {
            controller.add_return("");
        }
        Action::RemoveReturn(id) => controller.remove_return(id)?,
        Action::PressSlot(track, scene) => controller.press_slot(track, scene),
        Action::ReleaseSlot(track, scene) => controller.release_slot(track, scene),
        Action::LaunchScene(scene) => controller.launch_scene(scene)?,
        Action::StopClips(track) => controller.stop_clips(track),
        Action::BackToArrangement => controller.back_to_arrangement(),
        Action::Quantization(quantization) => controller.set_launch_quantization(quantization),
        Action::AddScene => {
            controller.add_scene("");
        }
        Action::AddScenes(count) => {
            controller.add_scenes_until(count);
        }
        Action::RemoveScene(scene) => controller.remove_scene(scene)?,
        Action::InsertScene(scene) => {
            controller.insert_scene(scene)?;
        }
        Action::InsertNamedScene(scene, name) => {
            controller.insert_named_scene(scene, &name)?;
        }
        Action::NameScene(scene, name) => controller.name_scene(scene, &name)?,
        Action::SceneRepeats(scene, repeats) => controller.set_scene_repeats(scene, repeats)?,
        Action::PlayLines(scene) => controller.play_lines(scene)?,
        Action::LeaveLineOrder => controller.leave_line_order(),
        Action::ToArrangement(part, place) => {
            controller.copy_to_arrangement(&part, place)?;
        }
        Action::SectionToLine(section) => {
            controller.section_to_line(section)?;
        }
        Action::DuplicateScene(scene) => {
            controller.duplicate_scene(scene)?;
        }
        Action::MoveScene(from, to) => controller.move_scene(from, to)?,
        Action::CaptureScene => {
            controller.capture_scene()?;
        }
        Action::SelectScene(scene) => controller.select_scene(scene),
        Action::MoveSceneSelection(step) => controller.move_scene_selection(step),
        Action::LaunchSelectedScene => controller.launch_selected_scene()?,
        Action::RenameScene(scene, name) => controller.rename_scene(scene, &name)?,
        Action::SceneColor(scene, color) => controller.set_scene_color(scene, color)?,
        Action::SceneBars(scene, bars) => controller.set_scene_bars(scene, bars)?,
        Action::SlotBars(track, scene, bars) => controller.set_slot_bars(track, scene, bars)?,
        Action::SceneTempo(scene, tempo) => controller.set_scene_tempo(scene, tempo)?,
        Action::SceneSignature(scene, signature) => {
            controller.set_scene_signature(scene, signature)?;
        }
        Action::SceneFollow(scene, follow) => controller.set_scene_follow(scene, follow)?,
        Action::SlotLaunch(track, scene, launch) => {
            controller.set_slot_launch(track, scene, launch)?;
        }
        Action::PasteSlot(track, scene) => controller.paste_slot(track, scene)?,
        Action::DuplicateSlot(track, scene) => {
            controller.duplicate_slot(track, scene)?;
        }
        Action::MoveSlot(from, to, copy) => controller.move_slot(from, to, copy)?,
        Action::LoadSlot(path, track, scene) => {
            controller.load_into_slot(path, track, scene, true)?;
        }
        Action::CopyArrangementToSlot(track, scene) => {
            let at = controller.settings().position;
            controller.copy_arrangement_to_slot(track, scene, at)?;
        }
        Action::ClipToSlot(clip, track, scene) => {
            controller.copy_clip_to_slot(clip, track, scene)?;
        }
        Action::SlotToTrack(from, track, at) => {
            let part = GridPart::CellOnTrack(from, track);
            controller.copy_to_arrangement(&part, ArrangePlace::At(at))?;
        }
        Action::TrackHeights(heights) => controller.set_track_heights(&heights),
        Action::ClearSlot(track, scene) => controller.clear_slot(track, scene)?,
        Action::CopySlots(tracks, rows) => controller.copy_slots(&tracks, rows)?,
        Action::CutSlots(tracks, rows) => controller.cut_slots(&tracks, rows)?,
        Action::ClearSlots(tracks, rows) => {
            controller.clear_slots(&tracks, rows);
        }
        Action::DuplicateSlots(tracks, rows) => {
            controller.duplicate_slots(&tracks, rows)?;
        }
        Action::MoveSlots(tracks, rows, by, copy) => {
            controller.move_slots(&tracks, rows, by, copy)?;
        }
        Action::SlotMode(track, scene, mode) => controller.set_slot_mode(track, scene, mode)?,
        Action::SlotLoop(track, scene, looped) => {
            controller.set_slot_looped(track, scene, looped)?;
        }
        Action::SlotsLoop(cells, looped) => controller.set_slots_looped(&cells, looped)?,
        Action::SlotsRepeat(cells, repeat) => controller.set_slots_repeat(&cells, repeat)?,
        Action::InstrumentParam(track, index, value) => {
            controller.set_instrument_param(track, index, value)?;
        }
        Action::InstrumentParams(track, changes) => {
            controller.set_instrument_params(track, &changes)?;
        }
        Action::InstrumentScope(track) => controller.set_instrument_scope(track),
        Action::AddModRoute(owner, route) => {
            controller.add_mod_route(owner, route)?;
        }
        Action::SetMods(owner, mods) => controller.set_mods(owner, mods)?,
        Action::SetPatch(owner, patch, label, merge) => {
            controller.set_patch_merged(owner, *patch, &label, merge.as_deref())?;
        }
        Action::PatchSampleFromClip(owner, slot, clip) => {
            controller.load_sample_from_clip(owner, slot, clip)?;
        }
        Action::PatchSample(owner, slot, path) => {
            controller.load_patch_sample(owner, slot, path)?
        }
        Action::ClearPatchSample(owner, slot) => controller.clear_patch_sample(owner, slot)?,
        Action::LinkNodes(owner, from, to, level) => {
            controller.link_nodes(owner, from, to, level)?;
        }
        Action::UnlinkNodes(owner, from, to) => controller.unlink_nodes(owner, from, to)?,
        Action::RoutePreset(owner, preset) => controller.route_preset(owner, preset)?,
        Action::ClearRoute(owner) => controller.clear_route_links(owner)?,
        Action::FilterResponse(owner, filter, points) => {
            controller.set_filter_response(owner, filter, points)?;
        }
        Action::ApplyState(owner, state, label) => {
            controller.apply_state(owner, state, &label)?;
        }
        Action::CompareSelect(owner, b) => controller.compare_select(owner, b)?,
        Action::CompareCopy(owner) => controller.compare_copy(owner)?,
        Action::Mutate(owner, amount, seed) => {
            controller.mutate(owner, amount, seed)?;
        }
        Action::ImportWavetable(track, osc, path) => controller.import_wavetable(
            ModOwner::Track(track),
            osc,
            &path,
            sounder_dsp::wavebank::TableForm::Auto,
        )?,
        Action::WavetableFromClip(track, osc, clip) => controller.wavetable_from_clip(
            ModOwner::Track(track),
            osc,
            clip,
            sounder_dsp::wavebank::TableForm::Auto,
        )?,
        Action::ClearWavetable(track, osc) => {
            controller.set_wavetable(ModOwner::Track(track), osc, None)?;
        }
        Action::AddZoneFiles(track, files, key) => {
            controller.add_zone_files(ModOwner::Track(track), &files, key)?;
        }
        Action::AddZoneClip(track, clip, key) => {
            controller.add_zone_clip(ModOwner::Track(track), clip, key)?;
        }
        Action::SetZones(track, zones) => controller.set_zones(ModOwner::Track(track), zones)?,
        Action::EditWavetable(track, osc, edit) => {
            controller.edit_wavetable(ModOwner::Track(track), osc, &edit)?;
        }
        Action::FactoryWavetable(track, osc, name) => {
            controller.factory_wavetable(ModOwner::Track(track), osc, &name)?;
        }
        Action::SetRemap(track, osc, points) => {
            controller.set_remap(ModOwner::Track(track), osc, points)?;
        }
        Action::LoadSample(path, track, index) => controller.load_sample(track, index, path)?,
        Action::LoadSampleFolder(track, folder) => {
            controller.load_sample_folder(track, &folder)?;
        }
        Action::SampleZones(track, zones) => controller.set_sample_zones(track, zones)?,
        Action::MeasureLatency(track) => controller.measure_latency(track)?,
        Action::Impulse(device, file) => controller.set_impulse(device, file)?,
        Action::ClearSample(track, index) => controller.clear_sample(track, index)?,
        Action::PreviewPad(track, pad, velocity) => controller.preview_pad(track, pad, velocity),
        Action::NoteRepeat(track, rate) => controller.set_note_repeat(track, rate)?,
        Action::PadMute(track, pad, on) => controller.set_pad_mute(track, pad, on)?,
        Action::PadSolo(track, pad, on) => controller.set_pad_solo(track, pad, on)?,
        Action::ClearPadMutes(track) => controller.clear_pad_mutes(track)?,
        Action::CopyPad(from, to) => controller.copy_pad(from, to)?,
        Action::LoadKit(path, track) => controller.load_kit(track, &path)?,
        Action::SaveKit(path, track) => controller.save_kit(track, &path)?,
        Action::InsertMidiClip(track, scene) => controller.insert_midi_clip(track, scene, None)?,
        Action::CaptureMidiToSlot(track, scene) => controller.capture_midi_to_slot(track, scene)?,
        Action::SetSteps(clip, notes, length, steps, label) => {
            controller.set_steps(clip, notes, length, steps, label)?;
        }
        Action::Arm(track, armed) => controller.set_armed(track, armed)?,
        Action::ArmOnly(track) => controller.arm_only(track)?,
        Action::Monitor(track, monitor) => controller.set_monitor(track, monitor)?,
        Action::MidiInputRoute(track, route) => controller.set_midi_input(track, route)?,
        Action::MidiOutputRoute(track, route) => controller.set_midi_output(track, route)?,
        Action::Overdub(on) => controller.set_overdub(on),
        Action::OverdubClip(track, scene) => controller.toggle_clip_overdub(track, scene)?,
        Action::RecordSlot(track, scene) => controller.record_line(track, scene, None)?,
        Action::RecordSlotOpen(track, scene) => controller.record_slot(track, scene)?,
        Action::CancelSlotRecord(track) => controller.cancel_slot_record(track),
        Action::LoopRecordAllPasses(all) => controller.set_loop_record_all_passes(all),
        Action::RecordQuantization(quantization) => {
            controller.set_record_quantization(quantization);
        }
        Action::PutOnTimeline(track, scene) => {
            controller.put_on_timeline(track, scene, 1, TIMELINE_REPEATS)?;
        }
        Action::NoteOn(pitch, velocity) => controller.play_note(pitch, velocity),
        Action::NoteOff(pitch) => controller.release_note(pitch),
        Action::MidiInput(id, true) => controller.open_midi_input(&id)?,
        Action::MidiInput(id, false) => controller.close_midi_input(&id),
        Action::MidiOutput(id, true) => controller.open_midi_output(&id)?,
        Action::MidiOutput(id, false) => controller.close_midi_output(&id),
        Action::ClockOutput(port, on) => controller.set_clock_output(&port, on),
        Action::ClockFollow(port) => controller.set_clock_follow(port),
        Action::Learn(target) => controller.start_learn(target),
        Action::CancelLearn => controller.cancel_learn(),
        Action::SetMapMode(on) => controller.set_map_mode(on),
        Action::ForgetLearn(target) => controller.forget_learn(target),
        Action::Modulation(device, target, amount) => {
            controller.set_modulation(device, target, amount)?;
        }
        Action::ModulationPolarity(device, target, bipolar) => {
            controller.set_modulation_polarity(device, target, bipolar)?;
        }
        Action::ModulationMap(device) => controller.set_modulation_mapping(device),
        Action::MapModulation(control) => {
            controller.map_modulation(control)?;
        }
        Action::AddLfoOn(control) => {
            controller.add_lfo_on(control)?;
        }
        Action::LearnKey(target) => controller.start_key_learn(target),
        Action::ForgetKey(target) => controller.forget_key(target),
        Action::PressKey(key) => {
            controller.press_key(&key);
        }
        Action::TapTempo => {
            controller.tap_tempo(std::time::Instant::now());
        }
        Action::Nudge(direction) => controller.nudge(direction),
        Action::InsertDevice(target, position, choice) => {
            controller.insert_device(target, position, &choice)?;
        }
        Action::ReplaceDevice(id, choice) => {
            controller.replace_device(id, &choice)?;
        }
        Action::RescanPlugins => controller.start_plugin_scan(true),
        Action::OpenPluginWindow(owner) => controller.open_plugin_window(owner)?,
        Action::ClosePluginWindow(owner) => controller.close_plugin_window(owner),
        Action::SetPluginIsolated(owner, on) => controller.set_plugin_isolated(owner, on)?,
        Action::RestartPlugin(owner) => controller.restart_plugin(owner)?,
        Action::RestartPluginDefaults(owner) => controller.restart_plugin_defaults(owner)?,
        Action::LoadPreset(owner, path) => controller.load_preset(owner, &path)?,
        Action::StepPreset(owner, step) => controller.step_preset(owner, step)?,
        Action::SavePreset(owner, name, tags) => {
            controller.save_preset(owner, &name, tags)?;
        }
        Action::RemoveDevice(id) => controller.remove_device(id)?,
        Action::MoveDevice(id, position) => controller.move_device(id, position)?,
        Action::MoveDeviceToChain {
            device,
            chain,
            position,
            copy,
        } => {
            controller.move_device_to_chain(device, chain, position, copy)?;
        }
        Action::DuplicateDevice(id) => {
            controller.duplicate_device(id)?;
        }
        Action::CopyDevice(id) => controller.copy_device(id)?,
        Action::CutDevice(id) => {
            controller.cut_device(id)?;
        }
        Action::PasteDevice(target, position) => {
            controller.paste_device(target, position)?;
        }
        Action::ToggleFavorite(owner, index) => {
            controller.toggle_favorite(owner, index)?;
        }
        Action::DeviceBypass(id, bypass) => controller.set_device_bypass(id, bypass)?,
        Action::DeviceParam(id, index, value) => {
            controller.set_device_param(id, index, value)?;
        }
        Action::DeviceParams(id, changes) => controller.set_device_params(id, &changes)?,
        Action::DrawDeviceParams(id, stroke, changes) => {
            controller.draw_device_params(id, stroke, &changes)?;
        }
        Action::EditDevice(id, label, changes) => controller.edit_device(id, label, &changes)?,
        Action::DrawDevice(id, label, changes) => controller.draw_device(id, label, &changes)?,
        Action::AddEqPoint(id, hz, gain) => {
            controller.add_eq_point(id, hz, gain)?;
        }
        Action::ListenEqPoint(point) => controller.listen_eq_point(point),
        Action::SplitBand(id, hz) => {
            controller.split_distortion_band(id, hz)?;
        }
        Action::RemoveBand(id, band) => controller.remove_distortion_band(id, band)?,
        Action::CopyBand(id, band) => controller.copy_distortion_band(id, band)?,
        Action::SoloBand(band) => controller.solo_band(band),
        Action::ListenSideChain(device) => controller.listen_to_side_chain(device),
        Action::FreezeAnalyzer(is_frozen) => controller.freeze_analyzer(is_frozen),
        Action::ClearHeldLevels => controller.clear_held_levels(),
        Action::KeepCurve(name) => controller.keep_curve(name),
        Action::TraceDevices(ids) => controller.trace_devices(&ids),
        Action::WatchBand(id, band) => controller.watch_distortion_band((id, band)),
        Action::EqStartPoints(points) => controller.set_eq_start_points(points),
        Action::Scope(device) => controller.set_scope(device),
        Action::SetNotes(clip, notes, label) => controller.set_notes(clip, notes, &label)?,
        Action::LiveGroove(clip, index, amounts) => {
            controller.set_live_groove(clip, index, amounts)?;
        }
        Action::GenerateNotes(clip, generator, start, end, replace) => {
            controller.generate_notes(clip, &generator, start, end, replace)?;
        }
        Action::MidiClipLoop(clip, start, end) => {
            controller.set_midi_clip_loop(clip, start, end)?
        }
        Action::CropMidiClip(clip) => controller.crop_midi_clip(clip)?,
        Action::DuplicateMidiLoop(clip) => controller.duplicate_midi_loop(clip)?,
        Action::ShiftMidiTime(clip, at, ticks) => controller.shift_midi_time(clip, at, ticks)?,
        Action::ProjectScale(scale) => controller.set_project_scale(scale),
        Action::RenameClip(clip, name) => controller.rename_clip(clip, &name)?,
        Action::ClipColor(clip, color) => controller.set_clip_color(clip, color)?,
        Action::SlotGain(track, scene, db) => controller.set_slot_gain(track, scene, db)?,
        Action::SlotWarp(track, scene, bpm) => controller.set_slot_warp(track, scene, bpm)?,
        Action::SlotWarpOn(track, scene) => {
            controller.turn_slot_warp_on(track, scene)?;
        }
        Action::SlotWarpMode(track, scene, mode) => {
            controller.set_slot_warp_mode(track, scene, mode)?;
        }
        Action::SlotTranspose(track, scene, semitones) => {
            controller.set_slot_transpose(track, scene, semitones)?;
        }
        Action::SlotReverse(track, scene, on) => controller.set_slot_reverse(track, scene, on)?,
        Action::SlotFades(track, scene, fade_in, fade_out) => {
            controller.set_slot_fades(track, scene, fade_in, fade_out)?;
        }
        Action::ClipLength(clip, length) => controller.set_midi_clip_length(clip, length)?,
        Action::InsertTimelineMidiClip(track, at, length) => {
            controller.insert_timeline_midi_clip(track, at, length)?;
        }
        Action::SetControls(clip, controls, label) => {
            controller.set_controls(clip, controls, &label)?;
        }
        Action::PreviewNote(track, pitch, velocity) => {
            controller.preview_note(track, pitch, velocity);
        }
        Action::TrySound(request) => controller.try_sound(request)?,
        Action::KeepTry => {
            controller.keep_try();
        }
        Action::DropTry => {
            controller.drop_try();
        }
        Action::InsertChainDevice(chain, position, choice) => {
            controller.insert_chain_device(chain, position, &choice)?;
        }
        Action::GroupIntoRack(id) => {
            controller.group_into_rack(id)?;
        }
        Action::AddChain(owner) => {
            controller.add_rack_chain(owner)?;
        }
        Action::RemoveChain(owner, index) => controller.remove_rack_chain(owner, index)?,
        Action::ChangeChain(owner, index, change) => {
            controller.change_rack_chain(owner, index, change)?;
        }
        Action::ChainInstrument(track, index, kind) => {
            controller.set_chain_instrument(track, index, kind)?;
        }
        Action::ChainInstrumentParam(track, chain, index, value) => {
            controller.set_chain_instrument_param(track, chain, index, value)?;
        }
        Action::ChainPlugin(track, chain, plugin) => {
            controller.set_chain_plugin(track, chain, &plugin)?;
        }
        Action::ChainPluginParam(id, index, value) => {
            controller.set_chain_plugin_param(id, index, value)?;
        }
        Action::ChainSample(track, chain, path) => {
            controller.load_chain_sample(track, chain, path)?;
        }
        Action::MapMacro(owner, index, target) => controller.map_macro(owner, index, target)?,
        Action::UnmapMacro(owner, map) => controller.unmap_macro(owner, map)?,
        Action::SetCollapsed(key, collapsed) => controller.set_collapsed(key, collapsed),
        Action::RenameMacro(owner, index, name) => controller.rename_macro(owner, index, &name)?,
        Action::MacroRange(owner, map, min, max) => {
            controller.set_macro_range(owner, map, min, max)?;
        }
        Action::RemoveAutomationLane(owner, target) => {
            controller.remove_automation_lane(owner, target)?;
        }
        Action::AddAutomationPoint(owner, target, tick, value) => {
            controller.add_automation_point(owner, target, tick, value)?;
        }
        Action::MoveAutomationPoint(owner, target, index, tick, value) => {
            controller.move_automation_point(owner, target, index, tick, value)?;
        }
        Action::RemoveAutomationPoint(owner, target, index) => {
            controller.remove_automation_point(owner, target, index)?;
        }
        Action::ClearAutomation(owner, target) => controller.clear_automation(owner, target)?,
        Action::SetAutomationCurve(owner, target, index, curve) => {
            controller.set_automation_curve(owner, target, index, curve)?;
        }
        Action::MoveAutomationPoints(owner, target, indexes, ticks, value) => {
            controller.move_automation_points(owner, target, &indexes, ticks, value)?;
        }
        Action::RemoveAutomationPoints(owner, target, indexes) => {
            controller.remove_automation_points(owner, target, &indexes)?;
        }
        Action::DrawAutomation(owner, target, points) => {
            controller.draw_automation(owner, target, &points, false)?;
        }
        Action::AutomationShape(owner, target, edit) => {
            controller.write_automation_shape(owner, target, edit)?;
        }
        Action::ScaleAutomationPoints(owner, target, indexes, factor, from) => {
            controller.scale_automation_points(owner, target, &indexes, factor, from)?;
        }
        Action::StretchAutomationPoints(owner, target, indexes, factor) => {
            controller.stretch_automation_points(owner, target, &indexes, factor)?;
        }
        Action::Section(edit) => {
            edit.apply(controller)?;
        }
        Action::AddLocator(tick) => {
            controller.add_locator(tick, "");
        }
        Action::RenameLocator(index, name) => controller.rename_locator(index, &name)?,
        Action::MoveLocator(index, tick) => {
            controller.move_locator(index, tick)?;
        }
        Action::RemoveLocator(index) => controller.remove_locator(index)?,
        Action::LocateLocator(index) => controller.locate_locator(index)?,
        Action::JumpLocator(next) => {
            controller.jump_to_locator(next)?;
        }
        Action::AddTempoPoint(tick, bpm, ramp) => {
            controller.add_tempo_point(tick, bpm, ramp)?;
        }
        Action::MoveTempoPoint(index, tick, bpm) => {
            controller.move_tempo_point(index, tick, bpm)?;
        }
        Action::SetTempoRamp(index, ramp) => controller.set_tempo_ramp(index, ramp)?,
        Action::RemoveTempoPoint(index) => controller.remove_tempo_point(index)?,
        Action::AddSignatureChange(tick, signature) => {
            controller.add_signature_change(tick, signature)?;
        }
        Action::RemoveSignatureChange(index) => controller.remove_signature_change(index)?,
        Action::CaptureMidi => {
            controller.capture_midi()?;
        }
        Action::AddFactoryGroove(index) => {
            controller.add_factory_groove(index)?;
        }
        Action::ExtractGroove(clip, grid, steps) => {
            controller.extract_groove(clip, grid, steps)?;
        }
        Action::RemoveGroove(index) => controller.remove_groove(index)?,
        Action::CommitGroove(index, clip, amounts) => {
            controller.commit_groove(index, clip, amounts)?;
        }
        Action::DeleteClips(clips) => controller.delete_clips(&clips),
        Action::NudgeClips(clips, ticks, ripple) => {
            controller.nudge_clips(&clips, ticks, ripple);
        }
        Action::RippleDeleteClips(clips) => controller.ripple_delete_clips(&clips),
        Action::RippleMoveClips(clips, ticks) => controller.ripple_move_clips(&clips, ticks)?,
        Action::Scrub(ticks) => {
            controller.scrub(ticks);
        }
        Action::ScrubEnd => controller.end_scrub(),
        Action::SoloExclusive(target) => controller.solo_exclusive(target)?,
        Action::SoloSafe(id, safe) => controller.set_solo_safe(id, safe)?,
        Action::DuplicateClips(clips) => {
            controller.duplicate_clips(&clips);
        }
        Action::CopyClipsBy(clips, ticks, rows) => {
            controller.copy_clips_by(&clips, ticks, rows)?;
        }
        Action::MoveClips(clips, ticks, rows) => controller.move_clips(&clips, ticks, rows)?,
        Action::AutomationWrite(on) => controller.set_automation_write(on),
        Action::AutomationLatch(on) => controller.set_automation_latch(on),
        Action::ResetLoudness(device) => controller.reset_loudness(device),
        Action::CueVolume(db) => controller.set_cue(Some(db)),
        Action::SampleWarp(track, warp) => controller.set_sample_warp(track, 0, warp)?,
        Action::SampleWarpOn(track) => {
            controller.turn_sample_warp_on(track, 0)?;
        }
        Action::ReenableAutomation => controller.reenable_automation(),
    }
    Ok(())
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

/// A change of the routing of the mix.
#[derive(Debug, Clone, PartialEq)]
pub enum RoutingAction {
    /// Put a track into a new group track.
    Group(TrackId),
    /// Remove a group track.
    Ungroup(TrackId),
    /// Fold or unfold a group track.
    Fold(TrackId, bool),
    /// Arm or disarm the MIDI tracks inside a group track.
    ArmGroup(TrackId, bool),
    /// Send the output of a track to the master (`None`) or a track.
    Output(TrackId, Option<TrackId>),
    /// Set or remove the audio input of a track.
    Input(TrackId, Option<sounder_model::AudioInput>),
    /// Take the master output as the input of an audio track, or stop it.
    Resample(TrackId, bool),
    /// Set or remove the side-chain input of a device.
    Sidechain(sounder_engine::DeviceId, Option<sounder_model::Sidechain>),
    /// Set the track delay in milliseconds.
    Delay(TrackId, f32),
    /// Assign a track to a side of the crossfader.
    Crossfade(TrackId, sounder_model::Crossfade),
    /// Move the crossfader.
    Crossfader(f32),
    /// Render a track into audio.
    Render(TrackId, crate::controller::RenderMode),
    /// Render a time range of tracks into audio.
    BounceRange(Vec<TrackId>, crate::controller::RangeBounce),
    /// Put the original track back in place of a frozen track.
    Unfreeze(TrackId),
}

impl RoutingAction {
    /// Do the change in the controller.
    fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Group(track) => controller.group_tracks(&[track]).map(|_| ()),
            Self::Ungroup(group) => controller.ungroup(group),
            Self::Fold(group, folded) => controller.set_folded(group, folded),
            Self::ArmGroup(group, armed) => controller.arm_group(group, armed),
            Self::Output(track, output) => controller.set_track_output(track, output),
            Self::Input(track, input) => controller.set_audio_input(track, input),
            Self::Resample(track, on) => controller.set_resample(track, on),
            Self::Sidechain(device, sidechain) => controller.set_sidechain(device, sidechain),
            Self::Delay(track, ms) => controller.set_track_delay(track, ms),
            Self::Crossfade(track, side) => controller.set_crossfade(track, side),
            Self::Crossfader(position) => {
                controller.set_crossfader(position);
                Ok(())
            }
            Self::Render(track, mode) => controller.render_track(track, mode),
            Self::BounceRange(tracks, bounce) => {
                controller.bounce_range(&tracks, bounce).map(|_| ())
            }
            Self::Unfreeze(track) => controller.unfreeze(track),
        }
    }
}

/// An edit of a section of the song, by its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionEdit {
    /// Move the section before another one (the number of sections is the end).
    Move(usize, usize),
    /// Put a copy of the section before another one.
    Duplicate(usize, usize),
    /// Remove the section with its time.
    Delete(usize),
}

impl SectionEdit {
    /// Do the edit. Give the text for the status bar, and the section at its
    /// new place (a deleted section has none).
    ///
    /// # Errors
    ///
    /// Gives a message if a section does not exist.
    pub fn apply(self, controller: &mut Controller) -> Result<(String, Option<Section>), String> {
        match self {
            Self::Move(index, before) => Ok(match controller.move_section(index, before)? {
                Some(section) => (
                    format!("Moved the section {} with all tracks.", section.name),
                    Some(section),
                ),
                None => ("The section is already there.".to_owned(), None),
            }),
            Self::Duplicate(index, before) => {
                let section = controller.duplicate_section(index, before)?;
                Ok((
                    format!("Copied the section {} with all tracks.", section.name),
                    Some(section),
                ))
            }
            Self::Delete(index) => {
                let section = controller.delete_section(index)?;
                Ok((
                    format!("Deleted the section {} with its time.", section.name),
                    None,
                ))
            }
        }
    }
}

/// An edit of a time range in the Arrangement view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeEdit {
    /// Copy the clips in the range.
    Copy,
    /// Copy the clips in the range and clear the range.
    Cut,
    /// Clear the range.
    Delete,
    /// Put a copy of the range directly after it.
    Duplicate,
    /// Insert silence of the range length at the range start.
    InsertTime,
    /// Delete the time of the range on all tracks and close the gap: the
    /// later clips, automation points, locators and tempo points move
    /// earlier. The tracks of the range do not matter.
    DeleteTime,
}

/// An audio clip edit, a take edit or a recording setting. See the
/// functions of the controller with the same names.
#[derive(Debug, Clone, PartialEq)]
pub enum EditAction {
    /// Clip gain in dB.
    Gain(ClipId, f32),
    /// Clip transpose in semitones.
    Transpose(ClipId, f32),
    /// Play the clip backwards or forwards.
    Reverse(ClipId, bool),
    /// Fade in and fade out in milliseconds.
    Fades(ClipId, f32, f32),
    /// Loop seam crossfade in milliseconds.
    SeamFade(ClipId, f32),
    /// Crossfade into the next clip, length in ticks.
    CrossfadeNext(ClipId, f64),
    /// Warp mode.
    WarpMode(ClipId, WarpMode),
    /// Find the tempo and turn warp on.
    DetectTempo(ClipId),
    /// Put the transients on the grid with warp markers: grid step in ticks, strength 0 to 1.
    QuantizeAudio(ClipId, f64, f32),
    /// Add a warp marker at a source frame.
    AddMarker(ClipId, u64),
    /// Move a warp marker to a tick from the first source frame.
    MoveMarker(ClipId, usize, f64),
    /// Remove a warp marker.
    RemoveMarker(ClipId, usize),
    /// Join the clips of a track in a range of ticks.
    Consolidate(TrackId, f64, f64),
    /// Cut a clip into slices on a new drum track.
    Slice(ClipId, SliceMode),
    /// Put the drum hits of a clip on a new drum track.
    DrumsToMidi(ClipId),
    /// Copy a range of ticks of a take lane to the timeline.
    Comp(TrackId, usize, f64, f64),
    /// Remove a take lane.
    RemoveTake(TrackId, usize),
    /// The count-in in bars.
    CountIn(u32),
    /// Punch in and punch out.
    Punch(bool, bool),
    /// The input channels of an audio track.
    ExternalInput(TrackId, ExternalInput),
}

fn apply_edit(controller: &mut Controller, edit: EditAction) -> Result<(), String> {
    match edit {
        EditAction::Gain(id, db) => controller.set_clip_gain(id, db),
        EditAction::Transpose(id, st) => controller.set_clip_transpose(id, st),
        EditAction::Reverse(id, on) => controller.set_clip_reverse(id, on),
        EditAction::Fades(id, fade_in, fade_out) => {
            controller.set_clip_fades(id, fade_in, fade_out)
        }
        EditAction::SeamFade(id, ms) => controller.set_seam_fade(id, ms),
        EditAction::CrossfadeNext(id, ticks) => controller.crossfade_next(id, ticks),
        EditAction::WarpMode(id, mode) => controller.set_warp_mode(id, mode),
        EditAction::DetectTempo(id) => controller.detect_tempo(id).map(|_| ()),
        EditAction::QuantizeAudio(id, grid, strength) => {
            controller.quantize_audio(id, grid, strength).map(|_| ())
        }
        EditAction::AddMarker(id, frame) => controller.add_warp_marker(id, frame).map(|_| ()),
        EditAction::MoveMarker(id, index, tick) => controller.move_warp_marker(id, index, tick),
        EditAction::RemoveMarker(id, index) => controller.remove_warp_marker(id, index),
        EditAction::Consolidate(track, start, end) => controller.consolidate(track, start, end),
        EditAction::Slice(id, mode) => controller.slice_clip(id, mode).map(|_| ()),
        EditAction::DrumsToMidi(id) => controller.drums_to_midi(id).map(|_| ()),
        EditAction::Comp(track, lane, start, end) => controller.comp_take(track, lane, start, end),
        EditAction::RemoveTake(track, lane) => controller.remove_take(track, lane),
        EditAction::CountIn(bars) => {
            controller.set_count_in(bars);
            Ok(())
        }
        EditAction::Punch(punch_in, punch_out) => {
            controller.set_punch(punch_in, punch_out);
            Ok(())
        }
        EditAction::ExternalInput(track, input) => controller.set_external_input(track, input),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four_four() -> TimeSignature {
        TimeSignature::default()
    }

    #[test]
    fn only_actions_that_add_a_device_can_open_a_plugin_window() {
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth2);
        assert!(Action::AddTrack(NewTrack::Midi(Some(synth)), None).adds_plugin());
        assert!(!Action::Undo.adds_plugin());
        assert!(!Action::Redo.adds_plugin());
    }

    #[test]
    fn removing_actions_get_an_undo_text() {
        let mut controller = crate::controller::offline_controller();
        let synth = Some(InstrumentChoice::Builtin(InstrumentKind::Synth2));
        let track = controller
            .add_track(NewTrack::Midi(synth.clone()), None)
            .unwrap();
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        let project = controller.project();
        let name = project.track(track).unwrap().name.clone();
        let instrument = project
            .track(track)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .name()
            .to_owned();
        assert_eq!(
            undo_text(project, &Action::RemoveTrack(track)),
            Some(format!("Track \"{name}\" deleted."))
        );
        assert_eq!(
            undo_text(project, &Action::SetInstrument(track, synth)),
            Some(format!("{instrument} replaced."))
        );
        assert_eq!(
            undo_text(project, &Action::SetInstrument(track, None)),
            Some(format!("{instrument} removed."))
        );
        // An audio track has no instrument to replace.
        assert_eq!(
            undo_text(project, &Action::SetInstrument(audio, None)),
            None
        );
        assert_eq!(undo_text(project, &Action::DeleteClips(Vec::new())), None);
        assert_eq!(
            undo_text(project, &Action::DeleteClips(vec![ClipId(1), ClipId(2)])),
            Some("2 clips deleted.".into())
        );
        assert_eq!(undo_text(project, &Action::RemoveTrack(TrackId(999))), None);
        assert_eq!(undo_text(project, &Action::Play), None);
    }

    #[test]
    fn loop_bars_from_range() {
        let range = LoopRange::new(3_840.0 * 2.0, 3_840.0 * 6.0).unwrap();
        assert_eq!(loop_bars(range, four_four()), (3, 4));
    }

    #[test]
    fn loop_bars_has_at_least_one_bar() {
        let range = LoopRange::new(0.0, 100.0).unwrap();
        assert_eq!(loop_bars(range, four_four()), (1, 1));
    }

    #[test]
    fn audio_extensions_are_lower_case() {
        assert!(
            AUDIO_EXTENSIONS
                .iter()
                .all(|e| *e == e.to_ascii_lowercase())
        );
    }
}
