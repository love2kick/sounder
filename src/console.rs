//! Text commands from the console.
//!
//! This is the temporary user interface until the window interface is ready.

mod args;
mod browser;
mod edit;
mod export;
mod follow;
mod help;
mod learn;
mod listening;
mod midi;
mod mixer;
mod modulation;
mod note_tools;
mod notes;
mod patch;
mod plugins;
mod program;
mod recording;
mod route;
mod routing;
mod slots;
mod song;
mod synth_fx;
mod text_notes;
mod wavetable;

use std::path::PathBuf;

use sounder_core::midi::ControlKind;
use sounder_core::time::TimeSignature;
use sounder_engine::{
    ChannelTarget, DeviceId, DeviceKind, InstrumentKind, LaunchMode, Quantization, ReturnId,
    TrackId,
};
use sounder_model::{
    AutomationOwner, AutomationTarget, ClipId, LearnTarget, Monitor, ProjectScale, RackOwner,
};

use crate::controller::{
    ArrangePlace, ChainChange, ClipRef, Generator, GridPart, NoteTool, RecordLength,
};
use crate::project_io::{ExportRange, ExportRequest};
use args::{
    joined_path, parse_after, parse_automation_target, parse_bar, parse_bar_position, parse_chain,
    parse_clip, parse_clip_ref, parse_device, parse_gain, parse_grid, parse_kind,
    parse_list_number, parse_loop_bars, parse_midi_value, parse_number, parse_on_off, parse_pad,
    parse_param_index, parse_percent, parse_position, parse_quantization, parse_rack,
    parse_repeats, parse_return, parse_scene, parse_scene_choice, parse_target, parse_tempo,
    parse_ticks, parse_track, parse_velocity, path_after,
};
use edit::parse_edit;
use export::parse_export;
use follow::parse_follow;
use learn::{parse_key, parse_key_target};
use midi::{parse_channel, parse_port, parse_port_choice};
use mixer::{MAX_CHANNEL_GAIN_DB, parse_pan, parse_pre_post};
use modulation::parse_mod;
use note_tools::{parse_generator, parse_note_tool};
use notes::{parse_note_numbers, split_options};
use patch::parse_patch;
use plugins::parse_plugin_owner;
use program::parse_frequency;
use recording::parse_record_length;
use route::parse_route;
use routing::parse_tap;
use slots::parse_slot_loop;
use song::parse_song;
use synth_fx::parse_synthfx;
use text_notes::parse_text_note;
use wavetable::parse_wavetable;

pub(crate) use args::param_of;
pub use args::{
    BarPosition, SceneChoice, parse_automation_value, parse_instrument, parse_owner,
    parse_param_value, parse_signature,
};
pub(crate) use browser::{browse_catalog, browse_item, candidate_key, category_name};
pub use edit::EditCommand;
pub(crate) use edit::run_edit;
pub use export::DEFAULT_EXPORT_TAIL;
pub use follow::FollowSpec;
pub use help::HELP;
pub(crate) use listening::say_dim;
pub use midi::PortChoice;
pub(crate) use midi::{input_route, open_port, output_route, port_name};
pub(crate) use modulation::run_mod;
pub use modulation::{ModCommand, RouteOption};
pub(crate) use note_tools::parse_scale;
pub(crate) use notes::{edit_notes, generate, show_notes, transform};
pub(crate) use patch::run_patch;
pub use patch::{ModulePath, PatchCommand};
pub(crate) use plugins::{open_window, plugin_id};
pub(crate) use program::{print_cpu, print_devices, print_info};
pub use route::RouteCommand;
pub(crate) use route::run_route;
pub(crate) use routing::print_routing;
pub use slots::SlotLoop;
pub(crate) use slots::change_launch;
pub(crate) use song::run_song;
pub use song::{LocatorChoice, SongCommand};
pub use sounder_plugin::Owner as PluginOwner;
pub use synth_fx::SynthFxCommand;
pub(crate) use synth_fx::parse_synth_fx;
pub(crate) use synth_fx::run_synth_fx;
pub use wavetable::WavetableCommand;
pub(crate) use wavetable::run_wavetable;

/// A console command.
#[derive(Debug, Clone, PartialEq)]
pub enum ConsoleCommand {
    /// Start to play.
    Play,
    /// Stop, or go to the start if already stopped.
    Stop,
    /// Go to the start of a bar. Bars start at 1.
    Goto(u64),
    /// Show the position, the tempo and the loop.
    Position,
    /// Set the tempo in BPM.
    Tempo(f64),
    /// Set the time signature.
    Signature(TimeSignature),
    /// Set the loop range in bars and turn the loop on.
    Loop {
        /// The first bar of the loop. Bars start at 1.
        start_bar: u64,
        /// The loop length in bars.
        bars: u64,
    },
    /// Turn the loop on or off.
    LoopEnabled(bool),
    /// Turn the metronome on or off.
    Metronome(bool),
    /// Load an audio file into a new track.
    Load(PathBuf),
    /// Show the tracks.
    Tracks,
    /// Add an empty audio track.
    AudioTrack(Option<TrackId>),
    /// Put a copy of a track after it.
    DuplicateTrack(TrackId),
    /// Give a track a new name.
    Rename(TrackId, String),
    /// Put tracks into a new group track.
    GroupTracks(Vec<TrackId>),
    /// Remove a group track.
    Ungroup(TrackId),
    /// Fold or unfold a group track.
    Fold(TrackId, bool),
    /// Send the output of a track to the master (`None`) or a track.
    Output(TrackId, Option<TrackId>),
    /// Set or remove the audio input of a track.
    Input(TrackId, Option<sounder_model::AudioInput>),
    /// Take the master output as the audio input of a track (resampling), or stop it.
    Resample(TrackId, bool),
    /// Set or remove the side-chain input of a device.
    Sidechain(DeviceId, Option<sounder_model::Sidechain>),
    /// Set the track delay in milliseconds.
    TrackDelay(TrackId, f32),
    /// Assign a track to a side of the crossfader.
    Crossfade(TrackId, sounder_model::Crossfade),
    /// Move the crossfader.
    Crossfader(f32),
    /// Move a track to a position (0 is the first).
    MoveTrack(TrackId, usize),
    /// Render a track into audio.
    Render(TrackId, crate::controller::RenderMode),
    /// Render a range of tracks into audio: the tracks, the range, "in place"
    /// and the tail.
    BounceRange(Vec<TrackId>, ExportRange, bool, bool),
    /// Put the original track back in place of a frozen track.
    Unfreeze(TrackId),
    /// Show the routing of all tracks.
    Routing,
    /// Remove a track.
    Remove(TrackId),
    /// Set the volume of a mixer channel as a linear gain.
    Gain(ChannelTarget, f32),
    /// Set the pan of a mixer channel: -1 to 1.
    Pan(ChannelTarget, f32),
    /// Mute or unmute a mixer channel.
    Mute(ChannelTarget, bool),
    /// Solo or unsolo a mixer channel.
    Solo(ChannelTarget, bool),
    /// Add a return track with a name. An empty name gives a default name.
    AddReturn(String),
    /// Remove a return track.
    RemoveReturn(ReturnId),
    /// Set a send from a track to a return track.
    Send {
        /// The track.
        track: TrackId,
        /// The return track.
        target: ReturnId,
        /// The send level as a linear gain.
        level: f32,
        /// Tells if the send is pre-fader.
        pre_fader: bool,
    },
    /// Show the device chain of a channel.
    Fx(ChannelTarget),
    /// Add a device at the end of the chain of a channel.
    AddFx(ChannelTarget, DeviceKind),
    /// Remove a device.
    RemoveFx(DeviceId),
    /// Move a device to a position (from 0) in its chain.
    MoveFx(DeviceId, usize),
    /// Move a device to the end of the chain of a channel.
    MoveFxTo(DeviceId, ChannelTarget),
    /// Put a copy of a device directly after it.
    DupFx(DeviceId),
    /// Copy a device.
    CopyFx(DeviceId),
    /// Add the copied device at the end of the chain of a channel.
    PasteFx(ChannelTarget),
    /// Add a plugin parameter (device, parameter index) to the favorites, or remove it.
    Favorite(DeviceId, usize),
    /// Turn the bypass of a device on or off.
    Bypass(DeviceId, bool),
    /// Show the chains of a rack.
    Rack(RackOwner),
    /// Add a chain to a rack.
    AddChain(RackOwner),
    /// Remove a chain (index from 0) of a rack.
    RemoveChain(RackOwner, usize),
    /// Add a device at the end of a chain (index from 0) of a rack.
    ChainFx(RackOwner, usize, DeviceKind),
    /// Change a zone or the volume of a chain (index from 0) of a rack.
    ChainSet(RackOwner, usize, ChainChange),
    /// Set the built-in instrument of a chain (index from 0) of the instrument rack of a track.
    ChainInstrument(TrackId, usize, Option<InstrumentKind>),
    /// Put an instrument plugin (plugin ID) into a chain of the instrument rack of a track.
    ChainPlugin(TrackId, usize, String),
    /// Load an audio file into the sampler of a chain of the instrument rack of a track.
    ChainSample(TrackId, usize, PathBuf),
    /// Connect a macro (from 0) of a rack to a device parameter.
    Macro(RackOwner, usize, DeviceId, usize),
    /// Put a device into a new rack.
    Group(DeviceId),
    /// Add a device to the chain of a drum pad (index from 0).
    PadFx(TrackId, usize, DeviceKind),
    /// Mute or unmute a drum pad (index from 0).
    PadMute(TrackId, usize, bool),
    /// Solo or unsolo a drum pad (index from 0).
    PadSolo(TrackId, usize, bool),
    /// Turn off all mutes and solos of the drum pads of a track.
    PadClear(TrackId),
    /// Set a device parameter (device, parameter index, value).
    FxParam(DeviceId, usize, String),
    /// Connect the next MIDI controller to a device parameter.
    LearnFx(DeviceId, usize),
    /// Show the found plugins.
    Plugins,
    /// Show the plugin folders of the settings.
    PluginFolders,
    /// Search the plugin folders again.
    Rescan,
    /// Add a plugin effect to a channel (plugin number or ID).
    AddPlugin(ChannelTarget, String),
    /// Add a MIDI track with a plugin instrument (plugin number or ID).
    PluginTrack(String, Option<TrackId>),
    /// Open the window of the plugin of a device.
    DeviceWindow(DeviceId),
    /// Open the window of the plugin instrument of a track.
    InstrumentWindow(TrackId),
    /// Show the presets of a device or an instrument.
    Presets(PluginOwner),
    /// Run a plugin in its own process or in the Sounder process.
    Isolate(PluginOwner, bool),
    /// Start a crashed plugin process again.
    RestartPlugin(PluginOwner),
    /// Start a plugin again with the default values and no state.
    RestartPluginDefaults(PluginOwner),
    /// Show the dropouts of a plugin in its own process.
    Dropouts(PluginOwner),
    /// Load a preset (a number from 1 in the preset list) into a plugin.
    Preset(PluginOwner, usize),
    /// Save the state of a plugin as a user preset with a name.
    SavePreset(PluginOwner, String),
    /// Import the voices of a SysEx file as FM6 presets and load the first voice.
    ImportSysex(PluginOwner, PathBuf),
    /// Export the voice of an FM6 plugin as a SysEx file.
    ExportSysex(PluginOwner, PathBuf),
    /// Load (`true`) or save (`false`) a `.vstpreset` file of a VST3 plugin.
    VstPreset(PluginOwner, bool, PathBuf),
    /// Show the browser entries that contain all words of the text (all for an empty text).
    Browse(String),
    /// Put browser entry N (from 1) on a track, or on a new track (`None`).
    AddItem(usize, Option<TrackId>),
    /// Play browser entry N (from 1) once: a sample or a kit.
    PreviewItem(usize),
    /// Stop the preview.
    StopPreview,
    /// Play all previews at one loudness, or each file with its own level.
    PreviewLoudness(bool),
    /// Show the candidates.
    Candidates,
    /// Add a browser entry to the candidates: its number (from 1) or its key.
    AddCandidate(String),
    /// Remove candidate N (from 1).
    RemoveCandidate(usize),
    /// Remove all candidates.
    ClearCandidates,
    /// Show the mixer.
    Mixer,
    /// Show the meters.
    Meters,
    /// Show the timeline clips.
    Clips,
    /// Load an audio file into a new clip on a track.
    AddClip(TrackId, BarPosition, PathBuf),
    /// Move a clip, and to another track if `Some`.
    Move(ClipId, BarPosition, Option<TrackId>),
    /// Move the start (`true`) or the end (`false`) of a clip.
    Trim(ClipId, bool, BarPosition),
    /// Split a clip.
    Split(ClipId, BarPosition),
    /// Put a copy of a clip directly after it.
    Duplicate(ClipId),
    /// Copy a clip.
    Copy(ClipId),
    /// Put the copied clip on a track.
    Paste(TrackId, BarPosition),
    /// Remove a clip from the timeline.
    Delete(ClipId),
    /// Repeat the clip content for a number of bars, or play it one time (`None`).
    ClipLoop(ClipId, Option<u64>),
    /// Turn warp on with the original tempo in BPM, or off (`None`).
    Warp(ClipId, Option<f64>),
    /// An audio edit, a take or a recording setting.
    Edit(EditCommand),
    /// A song edit: locators, the tempo map, grooves, curves, clip selections.
    Song(SongCommand),
    /// Show the notes of a MIDI clip.
    Notes(ClipRef),
    /// Add a note to a MIDI clip.
    AddNote {
        /// The clip.
        clip: ClipRef,
        /// The start from the clip start.
        start: BarPosition,
        /// The length in ticks.
        length: f64,
        /// The MIDI note number.
        pitch: u8,
        /// The velocity.
        velocity: u8,
    },
    /// Remove a note (index from 0) of a MIDI clip.
    DeleteNote(ClipRef, usize),
    /// Quantize the notes of a MIDI clip: grid, strength from 0 to 1, swing from 0 to 1, note ends too.
    Quantize(ClipRef, Quantization, f32, f32, bool),
    /// Show the automation lanes of a track or a slot.
    Automation(AutomationOwner),
    /// Add an automation point.
    AutoPoint(AutomationOwner, AutomationTarget, BarPosition, String),
    /// Remove an automation point (index from 0).
    AutoDelete(AutomationOwner, AutomationTarget, usize),
    /// Remove the points of one lane or of all lanes.
    AutoClear(AutomationOwner, Option<AutomationTarget>),
    /// Turn the automation recording on or off.
    AutoRecord(bool),
    /// Turn on again the overridden lanes.
    Reenable,
    /// Undo the last edit.
    Undo,
    /// Do the last undone edit again.
    Redo,
    /// Start or stop the arrangement recording.
    ArrangementRecord(bool),
    /// Show the clip slots.
    Session,
    /// Press a clip slot (track, scene index).
    LaunchSlot(TrackId, usize),
    /// Release a clip slot (track, scene index).
    ReleaseSlot(TrackId, usize),
    /// Launch a scene (scene index), or the selected scene (`None`).
    LaunchScene(Option<usize>),
    /// Select a scene (index), or move the selection (up -1, down 1).
    SelectScene(SceneChoice),
    /// Insert an empty scene at a position (scene index).
    InsertScene(usize),
    /// Copy a scene with its clips (scene index).
    DuplicateScene(usize),
    /// Move a scene (from, to).
    MoveScene(usize, usize),
    /// Remove a scene (scene index).
    RemoveScene(usize),
    /// Give a scene a new name.
    RenameScene(usize, String),
    /// Make a scene from the clips that play.
    CaptureScene,
    /// Show the scene settings and the clip launch settings.
    Scenes,
    /// Set the length of a scene in bars, or `None` for its longest clip.
    SceneBars(usize, Option<u32>),
    /// Set how many times a scene plays in order and in the song.
    SceneRepeats(usize, u32),
    /// Play the scenes in order from a scene, or on from the scene that plays.
    PlayLines(Option<usize>),
    /// End the order of the scenes: the scene that plays goes on in a loop.
    LeaveLineOrder,
    /// Copy scenes into the arrangement.
    ToSong(GridPart, ArrangePlace),
    /// Make a scene from a section of the song (section index).
    SectionToLine(usize),
    /// Set the tempo of a scene, or none.
    SceneTempo(usize, Option<f64>),
    /// Set the original tempo of the first sample of a sampler (it follows
    /// the project tempo), or turn its warp off (`None`).
    SampleWarp(TrackId, Option<f64>),
    /// Turn the warp of the first sample of a sampler on with its own tempo.
    SampleWarpOn(TrackId),
    /// Turn the cue output on with a volume in dB, or off (`None`).
    Cue(Option<f32>),
    /// Turn "Dim" on or off.
    Dim(bool),
    /// Set the level of "Dim" in dB (under 0) and turn it on.
    DimLevel(f32),
    /// Turn "Mono" on or off.
    Mono(bool),
    /// Choose the reference file.
    ReferenceFile(PathBuf),
    /// Play the reference in place of the mix, or the mix.
    Reference(bool),
    /// Set the time signature of a scene, or none.
    SceneSignature(usize, Option<TimeSignature>),
    /// Set the follow action of a scene, or none.
    SceneFollow(usize, Option<FollowSpec>),
    /// Set the follow action of a slot clip, or none.
    SlotFollow(TrackId, usize, Option<FollowSpec>),
    /// Set the launch grid of a slot clip, or the global grid (`None`).
    SlotGrid(TrackId, usize, Option<Quantization>),
    /// Turn legato of a slot clip on or off.
    SlotLegato(TrackId, usize, bool),
    /// Set the velocity amount of a slot clip (0 to 1).
    SlotVelocity(TrackId, usize, f32),
    /// Copy a slot clip.
    CopySlot(TrackId, usize),
    /// Put the copied clip into a slot.
    PasteSlot(TrackId, usize),
    /// Put a copy of a slot clip into the slot below.
    DuplicateSlot(TrackId, usize),
    /// Move a clip to another slot (from, to, copy).
    MoveSlot((TrackId, usize), (TrackId, usize), bool),
    /// Connect the next MIDI button to a scene target.
    LearnScene(SceneChoice),
    /// Stop the session clip of a track, or of all tracks for `None`.
    StopClip(Option<TrackId>),
    /// Stop all session clips and play the arrangement again.
    BackToArrangement,
    /// Set the launch grid.
    Quantization(Quantization),
    /// Add a scene with a name. An empty name gives a default name.
    AddScene(String),
    /// Load an audio file into a clip slot (track, scene index).
    LoadSlot(TrackId, usize, PathBuf),
    /// Set the launch mode of a clip slot (track, scene index).
    SlotMode(TrackId, usize, LaunchMode),
    /// Set if a slot clip repeats (track, scene index).
    SlotLoop(TrackId, usize, SlotLoop),
    /// Add a MIDI track with an instrument, or without one (`None`).
    MidiTrack(Option<InstrumentKind>, Option<TrackId>),
    /// Replace the instrument of a MIDI track, or remove it (`None`).
    Instrument(TrackId, Option<InstrumentKind>),
    /// Change the classic synth of a track into the synth version 2.
    ConvertSynth(TrackId),
    /// Show the MIDI ports.
    MidiDevices,
    /// Open (`true`) or close MIDI input port N (from 0). `None` closes all inputs.
    MidiIn(Option<usize>, bool),
    /// Open (`true`) or close MIDI output port N (from 0). `None` closes all outputs.
    MidiOut(Option<usize>, bool),
    /// Arm or disarm a track.
    Arm(TrackId, bool),
    /// Set when a MIDI track plays its MIDI input.
    Monitor(TrackId, Monitor),
    /// Set the MIDI input of a track: the port, the channel (from 0, `None`
    /// for all) and the MPE switch.
    InputRoute(TrackId, PortChoice, Option<u8>, bool),
    /// Set the MIDI output of a track: the port (`None` for off), the channel (from 0) and MPE.
    OutputRoute(TrackId, Option<PortChoice>, u8, bool),
    /// Send the MIDI events of a track to all output ports on channel 1, or stop it.
    SendOut(TrackId, bool),
    /// Send the MIDI clock to output port N (from 0), or stop it.
    Clock(usize, bool),
    /// Follow the MIDI clock of input port N (from 0), or stop the follow.
    Follow(Option<usize>),
    /// Send a controller value on the computer keyboard input.
    Control(ControlKind, u16),
    /// Turn the overdub on or off.
    Overdub(bool),
    /// Make each note of a MIDI clip end at the next note.
    Legato(ClipRef),
    /// Move the notes of a MIDI clip by chance: at most the ticks, at most the velocity.
    Humanize(ClipRef, f64, u8),
    /// Change notes of a MIDI clip with a tool: all notes (`None`) or the
    /// notes with these indices (from 0).
    Transform(ClipRef, NoteTool, Option<Vec<usize>>),
    /// Fill a MIDI clip with generated notes: in the range (`None`: the whole
    /// clip), and with the old notes in the range kept (`true`) or removed.
    Generate(
        ClipRef,
        Generator,
        Option<BarPosition>,
        Option<BarPosition>,
        bool,
    ),
    /// Show the project scale (`None`), or set it (`Some(None)` is no scale).
    Scale(Option<Option<ProjectScale>>),
    /// Set the loop of a MIDI clip: start and end from the clip start.
    MidiLoop(ClipRef, BarPosition, BarPosition),
    /// Remove the part before the loop start of a MIDI clip.
    CropClip(ClipRef),
    /// Copy the loop of a MIDI clip after its end.
    DuplicateLoop(ClipRef),
    /// Insert silence (positive ticks) or delete time (negative) at a position of a MIDI clip.
    ShiftTime(ClipRef, BarPosition, f64),
    /// Write a MIDI clip as a MIDI file.
    ExportMidi(ClipRef, PathBuf),
    /// Write the MIDI clips of the arrangement as one MIDI file.
    ExportSong(PathBuf),
    /// Load a drum kit file into the drum machine of a track.
    LoadKit(TrackId, PathBuf),
    /// Save the drum machine of a track as a kit file.
    SaveKit(TrackId, PathBuf),
    /// Put an empty MIDI clip into a slot (track, scene index).
    NewClip(TrackId, usize, Option<u32>),
    /// Make a clip in a slot of the notes that its track played (track, scene index).
    CaptureMidiToSlot(TrackId, usize),
    /// Record into an empty slot (track, scene index), or end the recording of the slot.
    RecordSlot(TrackId, usize, RecordLength),
    /// Cancel the slot recording of a track.
    CancelRecord(TrackId),
    /// Start the overdub of the MIDI clip in a slot (track, scene index), or end it.
    OverdubClip(TrackId, usize),
    /// Let the keys play a MIDI track without the arm.
    KeysTrack(TrackId),
    /// Set or clear a step of the step view (clip, pad index, step index, velocity or 0).
    Step(ClipRef, usize, usize, u8),
    /// Show the steps of a clip on a drum track.
    Steps(ClipRef),
    /// Turn the note repeat of a track on with a step in ticks, or off (`None`).
    NoteRepeat(TrackId, Option<f64>),
    /// Start a note on the keys track and the armed tracks (pitch, velocity).
    Note(u8, u8),
    /// End a note on the keys track and the armed tracks.
    NoteOff(u8),
    /// Record MIDI into an empty slot (track, scene index).
    Record(TrackId, usize, RecordLength),
    /// Set the record quantization.
    RecordQuantization(Quantization),
    /// Show the instrument parameters of a track.
    Params(TrackId),
    /// Set an instrument parameter (track, parameter index, value).
    Param(TrackId, usize, String),
    /// Show or change the Mod kit routes of the instrument of a track.
    Mod(TrackId, ModCommand),
    /// Show or change the user wavetables of the Synth v2 of a track.
    Wavetable(TrackId, WavetableCommand),
    /// Show or change the voice route of the Synth v2 of a track.
    Route(TrackId, RouteCommand),
    /// Show or change the effect chain of the Synth v2 of a track.
    SynthFx(TrackId, SynthFxCommand),
    /// Show or change the patch of a Sounder Patch instrument or effect.
    Patch(crate::controller::PatchOwner, PatchCommand),
    /// Load a sample into the sampler of a track (index 0) or into a drum pad.
    Sample(TrackId, usize, PathBuf),
    /// Copy a MIDI slot clip to the timeline (track, scene index, bar, repeats).
    ToTimeline(TrackId, usize, u64, u32),
    /// Connect the next MIDI controller to an instrument parameter (track, parameter index).
    Learn(TrackId, usize),
    /// Stop the wait of MIDI learn.
    LearnOff,
    /// Show the MIDI learn connections.
    Learned,
    /// Connect a computer key to a target.
    MapKey(String, LearnTarget),
    /// Remove the mappings of a key.
    UnmapKey(String),
    /// Show the key mappings.
    Keys,
    /// Act as if a key was pressed in the window.
    PressKey(String),
    /// One tap of tap tempo.
    Tap,
    /// Show the undo history (`None`), or go back or forward by the steps.
    History(Option<i32>),
    /// Show the project templates.
    Templates,
    /// Save the project as a template.
    SaveTemplate(String),
    /// Save a track as a track preset with this name.
    SaveTrackPreset(TrackId, String),
    /// Start a new project from a template (index from 0).
    Template(usize),
    /// Set the tone frequency in Hz.
    Frequency(f32),
    /// Set the tone volume as a linear gain.
    Volume(f32),
    /// Show the peak level.
    Peak,
    /// Show the output device and the stream format.
    Info,
    /// Show the CPU load of the engine and of each track.
    Cpu,
    /// Show the output devices.
    Devices,
    /// Show the project file and the unsaved state.
    ProjectInfo,
    /// Add a text note to the project.
    AddTextNote(String),
    /// Show the text notes of the project.
    TextNotes,
    /// Set a text note to done.
    TextNoteDone(u32),
    /// Remove a text note.
    RemoveTextNote(u32),
    /// Save the project, to its file (`None`) or to a new file.
    Save(Option<PathBuf>),
    /// Open a project file.
    Open(PathBuf),
    /// Start a new empty project.
    New,
    /// Copy the audio files next to the project, then save to the path.
    Collect(PathBuf),
    /// Render the arrangement to WAV.
    Export(ExportRequest),
    /// Show the missing files.
    Missing,
    /// Use another file for a missing file (number from 1).
    Relink(usize, PathBuf),
    /// Forget the missing files.
    Skip,
    /// Open the autosave after a crash.
    Recover,
    /// Delete the autosave after a crash.
    Discard,
    /// Show the help text.
    Help,
    /// Stop Sounder.
    Quit,
}

impl ConsoleCommand {
    /// Give the files and folders that the command reads or writes, to check
    /// or to change them.
    pub fn paths_mut(&mut self) -> Vec<&mut PathBuf> {
        match self {
            Self::Load(path)
            | Self::ImportSysex(_, path)
            | Self::ExportSysex(_, path)
            | Self::VstPreset(_, _, path)
            | Self::AddClip(_, _, path)
            | Self::LoadSlot(_, _, path)
            | Self::ExportMidi(_, path)
            | Self::ExportSong(path)
            | Self::LoadKit(_, path)
            | Self::SaveKit(_, path)
            | Self::Sample(_, _, path)
            | Self::ChainSample(_, _, path)
            | Self::Open(path)
            | Self::Collect(path)
            | Self::Relink(_, path)
            | Self::Save(Some(path)) => vec![path],
            Self::Export(request) => vec![&mut request.path],
            _ => Vec::new(),
        }
    }
}

/// Read the project commands that take a path. Gives `None` for other lines.
fn parse_project_command(line: &str) -> Option<Result<ConsoleCommand, String>> {
    let need_path = |name: &str| Err(format!("`{name}` needs a path."));
    if let Some(path) = path_after(line, "save") {
        let path = (!path.is_empty()).then(|| PathBuf::from(path));
        return Some(Ok(ConsoleCommand::Save(path)));
    }
    for (name, make) in [
        (
            "open",
            ConsoleCommand::Open as fn(PathBuf) -> ConsoleCommand,
        ),
        ("collect", ConsoleCommand::Collect),
    ] {
        if let Some(path) = path_after(line, name) {
            return Some(if path.is_empty() {
                need_path(name)
            } else {
                Ok(make(PathBuf::from(path)))
            });
        }
    }
    if let Some(rest) = path_after(line, "ref") {
        return Some(match rest.as_str() {
            "on" => Ok(ConsoleCommand::Reference(true)),
            "off" => Ok(ConsoleCommand::Reference(false)),
            "" => Err("Type `ref <FILE>`, `ref on` or `ref off`.".into()),
            path => Ok(ConsoleCommand::ReferenceFile(PathBuf::from(path))),
        });
    }
    // `note 60 100` plays a note of the keyboard: a text note has a word that is no number.
    if let Some(rest) = line.trim_start().strip_prefix("note ")
        && rest
            .split_whitespace()
            .any(|word| word.parse::<f64>().is_err())
    {
        return Some(Ok(ConsoleCommand::AddTextNote(rest.trim().to_owned())));
    }
    if let Some(rest) = path_after(line, "relink") {
        let message = "Type `relink <N> <PATH>`. `missing` shows the numbers.";
        let Some((number, path)) = rest.split_once(char::is_whitespace) else {
            return Some(Err(message.into()));
        };
        let path = path.trim().trim_matches(|c| c == '"' || c == '\'');
        let number = number.parse::<usize>().ok().filter(|n| *n >= 1);
        return Some(match number {
            Some(number) if !path.is_empty() => {
                Ok(ConsoleCommand::Relink(number, PathBuf::from(path)))
            }
            _ => Err(message.into()),
        });
    }
    let rest = path_after(line, "export")?;
    Some(parse_export(&rest))
}

/// Read one console line.
///
/// Gives `Ok(None)` for an empty line.
///
/// # Errors
///
/// Gives a message for the user if the line is not a valid command.
pub fn parse(line: &str) -> Result<Option<ConsoleCommand>, String> {
    if let Some(command) = parse_project_command(line) {
        return command.map(Some);
    }
    // A path can have spaces: `sample` takes the rest of the line after the track.
    if let Some(rest) = line.trim_start().strip_prefix("sample ") {
        let message = "Type `sample <TRACK>[:<PAD>] <PATH>`.";
        let (target, path) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let path = path.trim().trim_matches(|c| c == '"' || c == '\'');
        if path.is_empty() {
            return Err(message.into());
        }
        let (track, pad) = match target.split_once(':') {
            Some((track, pad)) => (track, parse_pad(pad)?),
            None => (target, 0),
        };
        return Ok(Some(ConsoleCommand::Sample(
            parse_track(track)?,
            pad,
            PathBuf::from(path),
        )));
    }
    if let Some(key) = path_after(line, "cand add") {
        return if key.is_empty() {
            Err("Type `cand add <N>` with a number from `browse`, or `cand add <KEY>`.".into())
        } else {
            Ok(Some(ConsoleCommand::AddCandidate(key)))
        };
    }
    // A path can have spaces: `addclip` takes the rest of the line after the position.
    if let Some(rest) = line.trim_start().strip_prefix("addclip ") {
        let message = "Type `addclip <TRACK> <POS> <PATH>`.";
        let (track, rest) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let (position, path) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let path = path.trim().trim_matches(|c| c == '"' || c == '\'');
        if path.is_empty() {
            return Err(message.into());
        }
        return Ok(Some(ConsoleCommand::AddClip(
            parse_track(track)?,
            parse_bar_position(position)?,
            PathBuf::from(path),
        )));
    }
    if let Some(rest) = line.trim_start().strip_prefix("mod ") {
        return parse_mod(rest).map(Some);
    }
    if let Some(rest) = line.trim_start().strip_prefix("wavetable ") {
        return parse_wavetable(rest).map(Some);
    }
    if let Some(rest) = line.trim_start().strip_prefix("route ") {
        return parse_route(rest).map(Some);
    }
    if let Some(rest) = line.trim_start().strip_prefix("synthfx ") {
        return parse_synthfx(rest).map(Some);
    }
    if let Some(rest) = line.trim_start().strip_prefix("patch ") {
        return parse_patch(rest).map(Some);
    }
    // A path can have spaces: `loadslot` takes the rest of the line after the slot.
    if let Some(rest) = line.trim_start().strip_prefix("loadslot ") {
        let message = "Type `loadslot <TRACK> <SCENE> <PATH>`.";
        let (track, rest) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let (scene, path) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let path = path.trim().trim_matches(|c| c == '"' || c == '\'');
        if path.is_empty() {
            return Err(message.into());
        }
        return Ok(Some(ConsoleCommand::LoadSlot(
            parse_track(track)?,
            parse_scene(scene)?,
            PathBuf::from(path),
        )));
    }
    // A path can have spaces: `load` takes the rest of the line.
    if let Some(rest) = line.trim_start().strip_prefix("load")
        && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
        let path = rest.trim().trim_matches(|c| c == '"' || c == '\'');
        if path.is_empty() {
            return Err("`load` needs the path of an audio file.".into());
        }
        return Ok(Some(ConsoleCommand::Load(PathBuf::from(path))));
    }

    let words: Vec<&str> = line.split_whitespace().collect();
    let Some((&name, args)) = words.split_first() else {
        return Ok(None);
    };

    let command = match (name, args) {
        ("play", []) => ConsoleCommand::Play,
        ("stop", []) => ConsoleCommand::Stop,
        ("goto", [bar]) => ConsoleCommand::Goto(parse_bar(bar)?),
        ("pos", []) => ConsoleCommand::Position,
        ("tempo", [bpm]) => ConsoleCommand::Tempo(parse_tempo(bpm)?),
        ("sig", [signature]) => ConsoleCommand::Signature(parse_signature(signature)?),
        ("loop", [state]) => ConsoleCommand::LoopEnabled(parse_on_off(state)?),
        ("loop", [start, bars]) => ConsoleCommand::Loop {
            start_bar: parse_bar(start)?,
            bars: parse_loop_bars(bars)?,
        },
        ("metro", [state]) => ConsoleCommand::Metronome(parse_on_off(state)?),
        ("tracks", []) => ConsoleCommand::Tracks,
        ("remove", [track]) => ConsoleCommand::Remove(parse_track(track)?),
        ("audiotrack", after) => ConsoleCommand::AudioTrack(parse_after(after)?),
        ("duptrack", [track]) => ConsoleCommand::DuplicateTrack(parse_track(track)?),
        ("grouptracks", tracks) if !tracks.is_empty() => ConsoleCommand::GroupTracks(
            tracks
                .iter()
                .map(|t| parse_track(t))
                .collect::<Result<_, _>>()?,
        ),
        ("ungroup", [group]) => ConsoleCommand::Ungroup(parse_track(group)?),
        ("fold", [group, on]) => ConsoleCommand::Fold(parse_track(group)?, parse_on_off(on)?),
        ("output", [track, target]) => ConsoleCommand::Output(
            parse_track(track)?,
            match *target {
                "master" => None,
                target => Some(parse_track(target)?),
            },
        ),
        ("input", [track, "off"]) => ConsoleCommand::Input(parse_track(track)?, None),
        ("input", [track, "master"]) => ConsoleCommand::Resample(parse_track(track)?, true),
        ("input", [track, source, tap @ ..]) if tap.len() <= 1 => ConsoleCommand::Input(
            parse_track(track)?,
            Some(sounder_model::AudioInput {
                track: parse_track(source)?,
                tap: parse_tap(tap.first().copied())?,
            }),
        ),
        ("sidechain", [device, "off"]) => ConsoleCommand::Sidechain(parse_device(device)?, None),
        ("sidechain", [device, source, tap @ ..]) if tap.len() <= 1 => ConsoleCommand::Sidechain(
            parse_device(device)?,
            Some(sounder_model::Sidechain {
                track: parse_track(source)?,
                tap: parse_tap(tap.first().copied())?,
            }),
        ),
        ("trackdelay", [track, ms]) => {
            ConsoleCommand::TrackDelay(parse_track(track)?, parse_number(ms)?)
        }
        ("xfade", [track, side]) => ConsoleCommand::Crossfade(
            parse_track(track)?,
            match *side {
                "a" | "A" => sounder_model::Crossfade::A,
                "b" | "B" => sounder_model::Crossfade::B,
                "off" => sounder_model::Crossfade::None,
                other => return Err(format!("Use a, b or off, not \"{other}\".")),
            },
        ),
        ("crossfader", [position]) => ConsoleCommand::Crossfader(parse_number(position)?),
        ("movetrack", [track, position]) => {
            let position: usize = parse_number(position)?;
            ConsoleCommand::MoveTrack(parse_track(track)?, position.saturating_sub(1))
        }
        ("bounce", [track]) => {
            ConsoleCommand::Render(parse_track(track)?, crate::controller::RenderMode::Bounce)
        }
        ("freeze", [track]) => {
            ConsoleCommand::Render(parse_track(track)?, crate::controller::RenderMode::Freeze)
        }
        ("flatten", [track]) => {
            ConsoleCommand::Render(parse_track(track)?, crate::controller::RenderMode::Flatten)
        }
        ("bouncerange", [tracks, range, options @ ..]) => {
            if let Some(wrong) = options.iter().find(|o| !["inplace", "notail"].contains(o)) {
                return Err(format!("`{wrong}` is not an option. Use `inplace` or `notail`."));
            }
            ConsoleCommand::BounceRange(
                tracks.split(',').map(parse_track).collect::<Result<_, _>>()?,
                ExportRange::parse(range).ok_or("The bars are, for example, `5-8`.")?,
                options.contains(&"inplace"),
                !options.contains(&"notail"),
            )
        }
        ("unfreeze", [track]) => ConsoleCommand::Unfreeze(parse_track(track)?),
        ("routing", []) => ConsoleCommand::Routing,
        ("rename", [track, name @ ..]) if !name.is_empty() => {
            ConsoleCommand::Rename(parse_track(track)?, name.join(" "))
        }
        ("gain", [target, gain]) => ConsoleCommand::Gain(
            parse_target(target)?,
            parse_gain(gain, MAX_CHANNEL_GAIN_DB)?,
        ),
        ("pan", [target, pan]) => ConsoleCommand::Pan(parse_target(target)?, parse_pan(pan)?),
        ("mute", [target, state]) => {
            ConsoleCommand::Mute(parse_target(target)?, parse_on_off(state)?)
        }
        ("solo", [target, state]) => {
            ConsoleCommand::Solo(parse_target(target)?, parse_on_off(state)?)
        }
        ("addreturn", name) => ConsoleCommand::AddReturn(name.join(" ")),
        ("removereturn", [target]) => ConsoleCommand::RemoveReturn(parse_return(target)?),
        ("send", [track, target, level]) => ConsoleCommand::Send {
            track: parse_track(track)?,
            target: parse_return(target)?,
            level: parse_gain(level, MAX_CHANNEL_GAIN_DB)?,
            pre_fader: false,
        },
        ("send", [track, target, level, mode]) => ConsoleCommand::Send {
            track: parse_track(track)?,
            target: parse_return(target)?,
            level: parse_gain(level, MAX_CHANNEL_GAIN_DB)?,
            pre_fader: parse_pre_post(mode)?,
        },
        ("fx", [target]) => ConsoleCommand::Fx(parse_target(target)?),
        ("addfx", [target, kind]) => ConsoleCommand::AddFx(
            parse_target(target)?,
            DeviceKind::parse(kind).ok_or_else(|| {
                format!(
                    "`{kind}` is not a device. Type eq, compressor, delay, reverb, filter or utility."
                )
            })?,
        ),
        ("removefx", [device]) => ConsoleCommand::RemoveFx(parse_device(device)?),
        ("movefx", [device, position]) => {
            ConsoleCommand::MoveFx(parse_device(device)?, parse_position(position)?)
        }
        ("movefxto", [device, target]) => {
            ConsoleCommand::MoveFxTo(parse_device(device)?, parse_target(target)?)
        }
        ("dupfx", [device]) => ConsoleCommand::DupFx(parse_device(device)?),
        ("copyfx", [device]) => ConsoleCommand::CopyFx(parse_device(device)?),
        ("pastefx", [target]) => ConsoleCommand::PasteFx(parse_target(target)?),
        ("favorite", [device, index]) => {
            ConsoleCommand::Favorite(parse_device(device)?, parse_param_index(index)?)
        }
        ("rack", [rack]) => ConsoleCommand::Rack(parse_rack(rack)?),
        ("addchain", [rack]) => ConsoleCommand::AddChain(parse_rack(rack)?),
        ("removechain", [rack, chain]) => {
            ConsoleCommand::RemoveChain(parse_rack(rack)?, parse_chain(chain)?)
        }
        ("chainfx", [rack, chain, kind]) => {
            ConsoleCommand::ChainFx(parse_rack(rack)?, parse_chain(chain)?, parse_kind(kind)?)
        }
        ("chaininst", [track, chain, kind]) => {
            let (track, chain) = (parse_track(track)?, parse_chain(chain)?);
            match parse_instrument(kind) {
                Ok(kind) => ConsoleCommand::ChainInstrument(track, chain, kind),
                Err(_) if kind.contains('.') => {
                    ConsoleCommand::ChainPlugin(track, chain, (*kind).to_owned())
                }
                Err(error) => return Err(error),
            }
        }
        ("chainsample", [track, chain, path]) => {
            ConsoleCommand::ChainSample(parse_track(track)?, parse_chain(chain)?, path.into())
        }
        ("chainzone", [rack, chain, which, low, high]) => {
            let zone = sounder_model::Zone {
                low: parse_number(low)?,
                high: parse_number(high)?,
            };
            if zone.low > 127 || zone.high > 127 {
                return Err("Zone values are 0 to 127.".into());
            }
            let change = match *which {
                "keys" => ChainChange::Keys(zone),
                "vel" => ChainChange::Velocities(zone),
                "sel" => ChainChange::Selector(zone),
                _ => return Err(format!("Type keys, vel or sel, not `{which}`.")),
            };
            ConsoleCommand::ChainSet(parse_rack(rack)?, parse_chain(chain)?, change)
        }
        ("chainvol", [rack, chain, db]) => ConsoleCommand::ChainSet(
            parse_rack(rack)?,
            parse_chain(chain)?,
            ChainChange::Volume(parse_number(db)?),
        ),
        ("macro", [rack, index, device, param]) => {
            let index: usize = parse_number(index)?;
            if !(1..=8).contains(&index) {
                return Err("Macro numbers are 1 to 8.".into());
            }
            ConsoleCommand::Macro(
                parse_rack(rack)?,
                index - 1,
                parse_device(device)?,
                parse_param_index(param)?,
            )
        }
        ("group", [device]) => ConsoleCommand::Group(parse_device(device)?),
        ("padmute", [track, pad, state]) => {
            ConsoleCommand::PadMute(parse_track(track)?, parse_pad(pad)?, parse_on_off(state)?)
        }
        ("padsolo", [track, pad, state]) => {
            ConsoleCommand::PadSolo(parse_track(track)?, parse_pad(pad)?, parse_on_off(state)?)
        }
        ("padclear", [track]) => ConsoleCommand::PadClear(parse_track(track)?),
        ("padfx", [track, pad, kind]) => {
            ConsoleCommand::PadFx(parse_track(track)?, parse_chain(pad)?, parse_kind(kind)?)
        }
        ("bypass", [device, state]) => {
            ConsoleCommand::Bypass(parse_device(device)?, parse_on_off(state)?)
        }
        ("fxparam", [device, index, value @ ..]) if !value.is_empty() => ConsoleCommand::FxParam(
            parse_device(device)?,
            parse_param_index(index)?,
            value.join(" "),
        ),
        ("learnfx", [device, index]) => {
            ConsoleCommand::LearnFx(parse_device(device)?, parse_param_index(index)?)
        }
        ("browse", words) => ConsoleCommand::Browse(words.join(" ")),
        ("additem", [number, "new"]) => ConsoleCommand::AddItem(parse_list_number(number)?, None),
        ("additem", [number, track]) => {
            ConsoleCommand::AddItem(parse_list_number(number)?, Some(parse_track(track)?))
        }
        ("previewitem", [number]) => ConsoleCommand::PreviewItem(parse_list_number(number)?),
        ("stoppreview", []) => ConsoleCommand::StopPreview,
        ("preview", ["loudness", "on"]) => ConsoleCommand::PreviewLoudness(true),
        ("preview", ["loudness", "off"]) => ConsoleCommand::PreviewLoudness(false),
        ("cand", []) => ConsoleCommand::Candidates,
        ("cand", ["del", number]) => ConsoleCommand::RemoveCandidate(parse_list_number(number)?),
        ("cand", ["clear"]) => ConsoleCommand::ClearCandidates,
        ("plugins", []) => ConsoleCommand::Plugins,
        ("pluginfolders", []) => ConsoleCommand::PluginFolders,
        ("rescan", []) => ConsoleCommand::Rescan,
        ("addplugin", [target, plugin]) => {
            ConsoleCommand::AddPlugin(parse_target(target)?, (*plugin).to_owned())
        }
        ("plugintrack", [plugin, after @ ..]) => {
            ConsoleCommand::PluginTrack((*plugin).to_owned(), parse_after(after)?)
        }
        ("window", [owner]) if owner.starts_with('d') => {
            ConsoleCommand::DeviceWindow(parse_device(owner)?)
        }
        ("window", [track]) => ConsoleCommand::InstrumentWindow(parse_track(track)?),
        ("presets", [owner]) => ConsoleCommand::Presets(parse_plugin_owner(owner)?),
        ("isolate", [owner, on]) => {
            ConsoleCommand::Isolate(parse_plugin_owner(owner)?, parse_on_off(on)?)
        }
        ("restartplugin", [owner]) => ConsoleCommand::RestartPlugin(parse_plugin_owner(owner)?),
        ("restartplugin", [owner, "defaults"]) => {
            ConsoleCommand::RestartPluginDefaults(parse_plugin_owner(owner)?)
        }
        ("dropouts", [owner]) => ConsoleCommand::Dropouts(parse_plugin_owner(owner)?),
        ("preset", [owner, number]) => {
            ConsoleCommand::Preset(parse_plugin_owner(owner)?, parse_list_number(number)?)
        }
        ("savepreset", [owner, name @ ..]) if !name.is_empty() => {
            ConsoleCommand::SavePreset(parse_plugin_owner(owner)?, name.join(" "))
        }
        ("importsyx", [owner, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::ImportSysex(parse_plugin_owner(owner)?, joined_path(path))
        }
        ("exportsyx", [owner, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::ExportSysex(parse_plugin_owner(owner)?, joined_path(path))
        }
        ("vstpreset", [owner, mode @ ("load" | "save"), path @ ..]) if !path.is_empty() => {
            ConsoleCommand::VstPreset(
                parse_plugin_owner(owner)?,
                *mode == "load",
                joined_path(path),
            )
        }
        ("mixer", []) => ConsoleCommand::Mixer,
        ("meters", []) => ConsoleCommand::Meters,
        ("clips", []) => ConsoleCommand::Clips,
        ("move", [clip, position]) => {
            ConsoleCommand::Move(parse_clip(clip)?, parse_bar_position(position)?, None)
        }
        ("move", [clip, position, track]) => ConsoleCommand::Move(
            parse_clip(clip)?,
            parse_bar_position(position)?,
            Some(parse_track(track)?),
        ),
        ("trim", [clip, edge, position]) => {
            let start = match *edge {
                "start" => true,
                "end" => false,
                _ => return Err(format!("Type `start` or `end`, not `{edge}`.")),
            };
            ConsoleCommand::Trim(parse_clip(clip)?, start, parse_bar_position(position)?)
        }
        ("split", [clip, position]) => {
            ConsoleCommand::Split(parse_clip(clip)?, parse_bar_position(position)?)
        }
        ("dup", [clip]) => ConsoleCommand::Duplicate(parse_clip(clip)?),
        ("copy", [clip]) => ConsoleCommand::Copy(parse_clip(clip)?),
        ("paste", [track, position]) => {
            ConsoleCommand::Paste(parse_track(track)?, parse_bar_position(position)?)
        }
        ("delete" | "del", [clip]) => ConsoleCommand::Delete(parse_clip(clip)?),
        ("warpmode" | "markers" | "marker" | "detecttempo" | "transients" | "clipgain"
        | "transpose" | "reverse" | "fades" | "seamfade" | "clipxfade" | "consolidate"
        | "slice" | "drums2midi" | "takes" | "comp" | "deltake" | "countin" | "punch"
        | "extin", _) => ConsoleCommand::Edit(parse_edit(name, args)?),
        ("loc" | "locdel" | "locname" | "jump" | "tempopoint" | "tempodel" | "sigchange"
        | "sigdel" | "tempomap" | "capturemidi" | "grooves" | "groove" | "curve" | "dupclips"
        | "delclips" | "moveclips", _) => ConsoleCommand::Song(parse_song(name, args)?),
        ("warp", [clip, "off"]) => ConsoleCommand::Warp(parse_clip(clip)?, None),
        ("warp", [clip, bpm]) => ConsoleCommand::Warp(parse_clip(clip)?, Some(parse_tempo(bpm)?)),
        ("undo", []) => ConsoleCommand::Undo,
        ("redo", []) => ConsoleCommand::Redo,
        ("rec", [state]) => ConsoleCommand::ArrangementRecord(parse_on_off(state)?),
        ("cliploop", [clip, "off"]) => ConsoleCommand::ClipLoop(parse_clip(clip)?, None),
        ("cliploop", [track, bars]) => {
            ConsoleCommand::ClipLoop(parse_clip(track)?, Some(parse_loop_bars(bars)?))
        }
        ("notes", [clip]) => ConsoleCommand::Notes(parse_clip_ref(clip)?),
        ("transform", [clip, tool, rest @ ..]) => {
            let (args, options) = split_options(rest);
            ConsoleCommand::Transform(
                parse_clip_ref(clip)?,
                parse_note_tool(tool, &args)?,
                options
                    .iter()
                    .find_map(|(key, value)| (*key == "notes").then_some(*value))
                    .map(parse_note_numbers)
                    .transpose()?,
            )
        }
        ("generate", [clip, kind, rest @ ..]) => {
            let (args, options) = split_options(rest);
            let option = |name: &str| {
                options
                    .iter()
                    .find_map(|(key, value)| (*key == name).then_some(*value))
            };
            ConsoleCommand::Generate(
                parse_clip_ref(clip)?,
                parse_generator(kind, &args, &options)?,
                option("from").map(parse_bar_position).transpose()?,
                option("to").map(parse_bar_position).transpose()?,
                args.contains(&"add"),
            )
        }
        ("scale", []) => ConsoleCommand::Scale(None),
        ("scale", ["off"]) => ConsoleCommand::Scale(Some(None)),
        ("scale", [root, scale @ ..]) if !scale.is_empty() => {
            ConsoleCommand::Scale(Some(Some(parse_scale(root, &scale.join(" "))?)))
        }
        ("midiloop", [clip, start, end]) => ConsoleCommand::MidiLoop(
            parse_clip_ref(clip)?,
            parse_bar_position(start)?,
            parse_bar_position(end)?,
        ),
        ("cropclip", [clip]) => ConsoleCommand::CropClip(parse_clip_ref(clip)?),
        ("duploop", [clip]) => ConsoleCommand::DuplicateLoop(parse_clip_ref(clip)?),
        ("inserttime" | "deletetime", [clip, at, ticks]) => ConsoleCommand::ShiftTime(
            parse_clip_ref(clip)?,
            parse_bar_position(at)?,
            if name == "deletetime" {
                -parse_ticks(ticks)?
            } else {
                parse_ticks(ticks)?
            },
        ),
        ("addnote", [clip, start, length, pitch]) => ConsoleCommand::AddNote {
            clip: parse_clip_ref(clip)?,
            start: parse_bar_position(start)?,
            length: parse_ticks(length)?,
            pitch: parse_midi_value(pitch)?,
            velocity: 100,
        },
        ("addnote", [clip, start, length, pitch, velocity]) => ConsoleCommand::AddNote {
            clip: parse_clip_ref(clip)?,
            start: parse_bar_position(start)?,
            length: parse_ticks(length)?,
            pitch: parse_midi_value(pitch)?,
            velocity: parse_velocity(velocity)?,
        },
        ("delnote", [clip, number]) => {
            ConsoleCommand::DeleteNote(parse_clip_ref(clip)?, parse_position(number)?)
        }
        ("quantize", [clip, grid, rest @ ..]) if rest.len() <= 3 => {
            let ends = rest.contains(&"ends");
            let swing = match rest.iter().find_map(|word| word.strip_prefix("swing=")) {
                Some(value) => parse_percent(value)?,
                None => 0.0,
            };
            let strength = match rest
                .iter()
                .find(|word| **word != "ends" && !word.starts_with("swing="))
            {
                Some(value) => parse_percent(value)?,
                None => 1.0,
            };
            ConsoleCommand::Quantize(
                parse_clip_ref(clip)?,
                parse_quantization(grid)?,
                strength,
                swing,
                ends,
            )
        }
        ("legato", [clip]) => ConsoleCommand::Legato(parse_clip_ref(clip)?),
        ("humanize", [clip, ticks, velocity]) => ConsoleCommand::Humanize(
            parse_clip_ref(clip)?,
            parse_ticks(ticks)?,
            parse_midi_value(velocity)?,
        ),
        ("exportmidi", [clip, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::ExportMidi(parse_clip_ref(clip)?, joined_path(path))
        }
        ("exportsong", path) if !path.is_empty() => {
            ConsoleCommand::ExportSong(joined_path(path))
        }
        ("kit", [track, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::LoadKit(parse_track(track)?, joined_path(path))
        }
        ("savekit", [track, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::SaveKit(parse_track(track)?, joined_path(path))
        }
        ("captureslot", [slot]) => match parse_clip_ref(slot)? {
            ClipRef::Slot(track, scene) => ConsoleCommand::CaptureMidiToSlot(track, scene),
            ClipRef::Timeline(_) => return Err("Type a slot as TRACK:SCENE, like 2:1.".into()),
        },
        ("recslot", [slot, length @ ..]) if length.len() <= 1 => match parse_clip_ref(slot)? {
            ClipRef::Slot(track, scene) => {
                ConsoleCommand::RecordSlot(track, scene, parse_record_length(length)?)
            }
            ClipRef::Timeline(_) => return Err("Type `recslot <TRACK>:<SCENE> [BARS|open]`.".into()),
        },
        ("overdubclip", [slot]) => match parse_clip_ref(slot)? {
            ClipRef::Slot(track, scene) => ConsoleCommand::OverdubClip(track, scene),
            ClipRef::Timeline(_) => return Err("Type `overdubclip <TRACK>:<SCENE>`.".into()),
        },
        ("keystrack", [track]) => ConsoleCommand::KeysTrack(parse_track(track)?),
        ("cancelrec", [track]) => ConsoleCommand::CancelRecord(parse_track(track)?),
        ("newclip", [slot, bars @ ..]) if bars.len() <= 1 => match parse_clip_ref(slot)? {
            ClipRef::Slot(track, scene) => {
                let bars = bars.first().map(|bars| parse_number(bars)).transpose()?;
                ConsoleCommand::NewClip(track, scene, bars)
            }
            ClipRef::Timeline(_) => return Err("Type `newclip <TRACK>:<SCENE> [BARS]`.".into()),
        },
        ("step", [clip, pad, step, rest @ ..]) if rest.len() <= 1 => ConsoleCommand::Step(
            parse_clip_ref(clip)?,
            parse_pad(pad)?,
            parse_number::<usize>(step)?
                .checked_sub(1)
                .ok_or("Steps start at 1.")?,
            rest.first().map_or(Ok(100), |v| parse_number::<u8>(v))?.min(127),
        ),
        ("steps", [clip]) => ConsoleCommand::Steps(parse_clip_ref(clip)?),
        ("noterepeat", [track, rate]) => ConsoleCommand::NoteRepeat(
            parse_track(track)?,
            match *rate {
                "off" => None,
                rate => Some(parse_grid(rate)?),
            },
        ),
        ("auto", [owner]) => ConsoleCommand::Automation(parse_owner(owner)?),
        ("autopoint", [owner, target, position, value @ ..]) if !value.is_empty() => ConsoleCommand::AutoPoint(
            parse_owner(owner)?,
            parse_automation_target(target)?,
            parse_bar_position(position)?,
            value.join(" "),
        ),
        ("autodel", [owner, target, number]) => ConsoleCommand::AutoDelete(
            parse_owner(owner)?,
            parse_automation_target(target)?,
            parse_position(number)?,
        ),
        ("autoclear", [owner]) => ConsoleCommand::AutoClear(parse_owner(owner)?, None),
        ("autoclear", [owner, target]) => ConsoleCommand::AutoClear(
            parse_owner(owner)?,
            Some(parse_automation_target(target)?),
        ),
        ("autorec", [state]) => ConsoleCommand::AutoRecord(parse_on_off(state)?),
        ("reenable", []) => ConsoleCommand::Reenable,
        ("session", []) => ConsoleCommand::Session,
        ("launch", [track, scene]) => {
            ConsoleCommand::LaunchSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("release", [track, scene]) => {
            ConsoleCommand::ReleaseSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("scene", []) => ConsoleCommand::LaunchScene(None),
        ("scene", [scene]) => ConsoleCommand::LaunchScene(Some(parse_scene(scene)?)),
        ("selscene", [scene]) => ConsoleCommand::SelectScene(parse_scene_choice(scene)?),
        ("insertscene", [scene]) => ConsoleCommand::InsertScene(parse_scene(scene)?),
        ("dupscene", [scene]) => ConsoleCommand::DuplicateScene(parse_scene(scene)?),
        ("movescene", [from, to]) => {
            ConsoleCommand::MoveScene(parse_scene(from)?, parse_scene(to)?)
        }
        ("removescene", [scene]) => ConsoleCommand::RemoveScene(parse_scene(scene)?),
        ("renamescene", [scene, name @ ..]) if !name.is_empty() => {
            ConsoleCommand::RenameScene(parse_scene(scene)?, name.join(" "))
        }
        ("capture", []) => ConsoleCommand::CaptureScene,
        ("scenes", []) => ConsoleCommand::Scenes,
        ("samplewarp", [track, "off"]) => ConsoleCommand::SampleWarp(parse_track(track)?, None),
        ("samplewarp", [track, "on"]) => ConsoleCommand::SampleWarpOn(parse_track(track)?),
        ("samplewarp", [track, bpm]) => {
            ConsoleCommand::SampleWarp(parse_track(track)?, Some(parse_tempo(bpm)?))
        }
        ("dim", ["on"]) => ConsoleCommand::Dim(true),
        ("dim", ["off"]) => ConsoleCommand::Dim(false),
        ("dim", [db]) => {
            let db: f32 = parse_number(db.trim_end_matches("dB"))?;
            if !(1.0..=40.0).contains(&db.abs()) {
                return Err("Type `dim <DB>` with 1 to 40, for example `dim 12`.".into());
            }
            ConsoleCommand::DimLevel(-db.abs())
        }
        ("mono", ["on"]) => ConsoleCommand::Mono(true),
        ("mono", ["off"]) => ConsoleCommand::Mono(false),
        ("cue", ["off"]) => ConsoleCommand::Cue(None),
        ("cue", ["on"]) => ConsoleCommand::Cue(Some(0.0)),
        ("cue", [db]) => ConsoleCommand::Cue(Some(parse_number(db.trim_end_matches("dB"))?)),
        ("scenelength", [scene, "auto"]) => ConsoleCommand::SceneBars(parse_scene(scene)?, None),
        ("scenelength", [scene, bars]) => {
            ConsoleCommand::SceneBars(parse_scene(scene)?, Some(parse_number(bars)?))
        }
        ("scenerepeats", [scene, times]) => {
            ConsoleCommand::SceneRepeats(parse_scene(scene)?, parse_repeats(times)?)
        }
        ("playlines", []) => ConsoleCommand::PlayLines(None),
        ("playlines", ["off"]) => ConsoleCommand::LeaveLineOrder,
        ("playlines", [scene]) => ConsoleCommand::PlayLines(Some(parse_scene(scene)?)),
        ("tosong", [part, place @ ..]) if place.len() < 3 => {
            let part = match *part {
                "all" => GridPart::AllLines,
                scene => GridPart::Lines(vec![parse_scene(scene)?]),
            };
            let place = match place {
                [] | ["end"] => ArrangePlace::End,
                ["replace"] => ArrangePlace::Replace,
                ["replace", "nocopy"] => ArrangePlace::ReplaceNoCopy,
                [bar] => ArrangePlace::Bar(parse_bar(bar)?),
                _ => return Err("Usage: tosong all|<SCENE> [end|replace [nocopy]|<BAR>]".into()),
            };
            ConsoleCommand::ToSong(part, place)
        }
        ("sectiontoscene", [section]) => ConsoleCommand::SectionToLine(parse_scene(section)?),
        ("scenetempo", [scene, "off"]) => ConsoleCommand::SceneTempo(parse_scene(scene)?, None),
        ("scenetempo", [scene, bpm]) => {
            ConsoleCommand::SceneTempo(parse_scene(scene)?, Some(parse_tempo(bpm)?))
        }
        ("scenesig", [scene, "off"]) => ConsoleCommand::SceneSignature(parse_scene(scene)?, None),
        ("scenesig", [scene, signature]) => {
            ConsoleCommand::SceneSignature(parse_scene(scene)?, Some(parse_signature(signature)?))
        }
        ("scenefollow", [scene, rest @ ..]) if !rest.is_empty() => {
            ConsoleCommand::SceneFollow(parse_scene(scene)?, parse_follow(rest)?)
        }
        ("slotfollow", [track, scene, rest @ ..]) if !rest.is_empty() => {
            ConsoleCommand::SlotFollow(parse_track(track)?, parse_scene(scene)?, parse_follow(rest)?)
        }
        ("slotgrid", [track, scene, "global"]) => {
            ConsoleCommand::SlotGrid(parse_track(track)?, parse_scene(scene)?, None)
        }
        ("slotgrid", [track, scene, grid]) => ConsoleCommand::SlotGrid(
            parse_track(track)?,
            parse_scene(scene)?,
            Some(parse_quantization(grid)?),
        ),
        ("slotlegato", [track, scene, state]) => ConsoleCommand::SlotLegato(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_on_off(state)?,
        ),
        ("slotvelocity", [track, scene, amount]) => ConsoleCommand::SlotVelocity(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_percent(amount)?,
        ),
        ("copyslot", [track, scene]) => {
            ConsoleCommand::CopySlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("pasteslot", [track, scene]) => {
            ConsoleCommand::PasteSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("dupslot", [track, scene]) => {
            ConsoleCommand::DuplicateSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("moveslot", [track, scene, to_track, to_scene, mode @ ..])
            if matches!(mode, [] | ["copy"]) =>
        {
            ConsoleCommand::MoveSlot(
                (parse_track(track)?, parse_scene(scene)?),
                (parse_track(to_track)?, parse_scene(to_scene)?),
                !mode.is_empty(),
            )
        }
        ("learnscene", [scene]) => ConsoleCommand::LearnScene(parse_scene_choice(scene)?),
        ("stopclip", ["all"]) => ConsoleCommand::StopClip(None),
        ("stopclip", [track]) => ConsoleCommand::StopClip(Some(parse_track(track)?)),
        ("arrangement", []) => ConsoleCommand::BackToArrangement,
        ("quant", [value]) => ConsoleCommand::Quantization(parse_quantization(value)?),
        ("addscene", name) => ConsoleCommand::AddScene(name.join(" ")),
        ("slotmode", [track, scene, mode]) => ConsoleCommand::SlotMode(
            parse_track(track)?,
            parse_scene(scene)?,
            LaunchMode::parse(mode).ok_or_else(|| {
                format!("`{mode}` is not a launch mode. Type trigger, gate, toggle or repeat.")
            })?,
        ),
        ("slotloop", [track, scene, state]) => ConsoleCommand::SlotLoop(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_slot_loop(state)?,
        ),
        ("miditrack", [kind, after @ ..]) => {
            ConsoleCommand::MidiTrack(parse_instrument(kind)?, parse_after(after)?)
        }
        ("instrument", [track, kind]) => {
            ConsoleCommand::Instrument(parse_track(track)?, parse_instrument(kind)?)
        }
        ("convertsynth", [track]) => ConsoleCommand::ConvertSynth(parse_track(track)?),
        ("mididevices", []) => ConsoleCommand::MidiDevices,
        ("midiin", ["off"]) => ConsoleCommand::MidiIn(None, false),
        ("midiin", [port]) => ConsoleCommand::MidiIn(Some(parse_port(port)?), true),
        ("midiin", [port, "off"]) => ConsoleCommand::MidiIn(Some(parse_port(port)?), false),
        ("midiout", ["off"]) => ConsoleCommand::MidiOut(None, false),
        ("midiout", [port]) => ConsoleCommand::MidiOut(Some(parse_port(port)?), true),
        ("midiout", [port, "off"]) => ConsoleCommand::MidiOut(Some(parse_port(port)?), false),
        ("arm", [track, state]) => ConsoleCommand::Arm(parse_track(track)?, parse_on_off(state)?),
        ("monitor", [track, mode]) => ConsoleCommand::Monitor(
            parse_track(track)?,
            Monitor::parse(mode).ok_or("The monitor setting is in, auto or off.")?,
        ),
        ("midiroute", [track, "in", port, rest @ ..]) if rest.len() <= 1 => {
            let (channel, mpe) = match rest {
                [] | ["all"] => (None, false),
                ["mpe"] => (None, true),
                [channel] => (Some(parse_channel(channel)?), false),
                _ => (None, false),
            };
            ConsoleCommand::InputRoute(parse_track(track)?, parse_port_choice(port)?, channel, mpe)
        }
        ("midiroute", [track, "out", "off"]) => {
            ConsoleCommand::OutputRoute(parse_track(track)?, None, 0, false)
        }
        ("midiroute", [track, "out", port, rest @ ..]) if rest.len() <= 1 => {
            let mpe = rest == ["mpe"];
            let channel = rest
                .first()
                .filter(|_| !mpe)
                .map(|c| parse_channel(c))
                .transpose()?;
            let port = parse_port_choice(port)?;
            if port == PortChoice::Keyboard {
                return Err("The computer keyboard is an input.".into());
            }
            ConsoleCommand::OutputRoute(
                parse_track(track)?,
                Some(port),
                channel.unwrap_or(0),
                mpe,
            )
        }
        ("sendout", [track, state]) => {
            ConsoleCommand::SendOut(parse_track(track)?, parse_on_off(state)?)
        }
        ("clock", [port, state]) => ConsoleCommand::Clock(parse_port(port)?, parse_on_off(state)?),
        ("follow", ["off"]) => ConsoleCommand::Follow(None),
        ("follow", [port]) => ConsoleCommand::Follow(Some(parse_port(port)?)),
        ("bend", [value]) => {
            let value: i32 = value
                .parse()
                .ok()
                .filter(|v| (-8192..=8191).contains(v))
                .ok_or("The pitch bend is from -8192 to 8191.")?;
            ConsoleCommand::Control(ControlKind::PitchBend, (value + 8192) as u16)
        }
        ("cc", [number, value]) => ConsoleCommand::Control(
            ControlKind::Cc(parse_midi_value(number)?),
            u16::from(parse_midi_value(value)?),
        ),
        ("overdub", [state]) => ConsoleCommand::Overdub(parse_on_off(state)?),
        ("note", [pitch]) => ConsoleCommand::Note(parse_midi_value(pitch)?, 100),
        ("note", [pitch, velocity]) => {
            ConsoleCommand::Note(parse_midi_value(pitch)?, parse_velocity(velocity)?)
        }
        ("noteoff", [pitch]) => ConsoleCommand::NoteOff(parse_midi_value(pitch)?),
        ("record", [track, scene, length @ ..]) if length.len() <= 1 => ConsoleCommand::Record(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_record_length(length)?,
        ),
        ("recquant", [value]) => ConsoleCommand::RecordQuantization(parse_quantization(value)?),
        ("params", [track]) => ConsoleCommand::Params(parse_track(track)?),
        ("param", [track, index, value @ ..]) if !value.is_empty() => ConsoleCommand::Param(
            parse_track(track)?,
            parse_param_index(index)?,
            value.join(" "),
        ),
        ("totimeline", [track, scene, bar]) => {
            ConsoleCommand::ToTimeline(parse_track(track)?, parse_scene(scene)?, parse_bar(bar)?, 1)
        }
        ("totimeline", [track, scene, bar, times]) => ConsoleCommand::ToTimeline(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_bar(bar)?,
            parse_repeats(times)?,
        ),
        ("learn", ["off"]) => ConsoleCommand::LearnOff,
        ("learn", [track, index]) => {
            ConsoleCommand::Learn(parse_track(track)?, parse_param_index(index)?)
        }
        ("learned", []) => ConsoleCommand::Learned,
        ("mapkey", [key, kind, rest @ ..]) => {
            ConsoleCommand::MapKey(parse_key(key)?, parse_key_target(kind, rest)?)
        }
        ("unmapkey", [key]) => ConsoleCommand::UnmapKey(parse_key(key)?),
        ("keys", []) => ConsoleCommand::Keys,
        ("presskey", [key]) => ConsoleCommand::PressKey(parse_key(key)?),
        ("tap", []) => ConsoleCommand::Tap,
        ("history", []) => ConsoleCommand::History(None),
        ("history", [steps]) => ConsoleCommand::History(Some(
            steps
                .parse()
                .map_err(|_| format!("`{steps}` is not a number of steps, for example -2."))?,
        )),
        ("savetrack", [track, name @ ..]) if !name.is_empty() => {
            ConsoleCommand::SaveTrackPreset(parse_track(track)?, name.join(" "))
        }
        ("templates", []) => ConsoleCommand::Templates,
        ("savetemplate", [_, ..]) => {
            ConsoleCommand::SaveTemplate(line.trim()["savetemplate".len()..].trim().to_owned())
        }
        ("template", [index]) => {
            let index: usize = parse_number(index)?;
            ConsoleCommand::Template(
                index
                    .checked_sub(1)
                    .ok_or("Template numbers start at 1. Type `templates` to see them.")?,
            )
        }
        ("freq", [hz]) => ConsoleCommand::Frequency(parse_frequency(hz)?),
        ("vol", [volume]) => ConsoleCommand::Volume(parse_gain(volume, 0.0)?),
        ("peak", []) => ConsoleCommand::Peak,
        ("info", []) => ConsoleCommand::Info,
        ("cpu", []) => ConsoleCommand::Cpu,
        ("devices", []) => ConsoleCommand::Devices,
        ("project", []) => ConsoleCommand::ProjectInfo,
        ("notes", []) => ConsoleCommand::TextNotes,
        ("notedone", [number]) => ConsoleCommand::TextNoteDone(parse_text_note(number)?),
        ("notedel", [number]) => ConsoleCommand::RemoveTextNote(parse_text_note(number)?),
        ("new", []) => ConsoleCommand::New,
        ("missing", []) => ConsoleCommand::Missing,
        ("skip", []) => ConsoleCommand::Skip,
        ("recover", []) => ConsoleCommand::Recover,
        ("discard", []) => ConsoleCommand::Discard,
        ("help", []) => ConsoleCommand::Help,
        ("quit" | "exit", []) => ConsoleCommand::Quit,
        (
            "play" | "stop" | "goto" | "pos" | "tempo" | "sig" | "loop" | "metro" | "tracks"
            | "remove" | "duptrack" | "rename" | "grouptracks" | "ungroup"
            | "fold" | "output" | "input" | "sidechain" | "trackdelay" | "xfade"
            | "crossfader" | "movetrack" | "bounce" | "bouncerange" | "freeze" | "flatten" | "unfreeze"
            | "routing" | "instrument" | "convertsynth" | "gain" | "pan" | "mute" | "solo" | "removereturn" | "send" | "fx"
            | "addfx" | "removefx" | "movefx" | "movefxto" | "dupfx" | "copyfx" | "pastefx"
            | "favorite" | "bypass" | "fxparam" | "learnfx" | "plugins" | "pluginfolders" | "rack" | "addchain"
            | "chaininst" | "chainsample"
            | "removechain" | "chainfx" | "chainzone" | "chainvol" | "macro" | "group" | "padfx" | "padmute" | "padsolo" | "padclear"
            | "rescan" | "addplugin" | "plugintrack" | "window" | "presets" | "isolate" | "restartplugin" | "dropouts" | "preset" | "savepreset"
            | "importsyx" | "exportsyx" | "vstpreset" | "additem" | "previewitem" | "stoppreview" | "preview"
            | "mixer" | "meters" | "move" | "cliploop" | "freq" | "vol" | "peak" | "info" | "cpu"
            | "devices" | "help" | "quit" | "exit" | "session" | "launch" | "release" | "scene"
            | "stopclip" | "arrangement" | "quant" | "slotmode" | "slotloop" | "miditrack"
            | "selscene" | "insertscene" | "dupscene" | "movescene" | "removescene"
            | "renamescene" | "capture" | "scenes" | "scenelength" | "scenerepeats" | "playlines" | "tosong" | "sectiontoscene" | "scenetempo" | "scenesig" | "scenefollow"
            | "samplewarp" | "cue" | "dim" | "mono"
            | "slotfollow" | "slotgrid" | "slotlegato" | "slotvelocity" | "copyslot"
            | "pasteslot" | "dupslot" | "moveslot" | "learnscene"
            | "mididevices" | "midiin" | "midiout" | "arm" | "sendout" | "note" | "noteoff" | "notedone" | "notedel"
            | "monitor" | "midiroute" | "clock" | "follow" | "bend" | "cc" | "overdub" | "legato"
            | "humanize" | "transform" | "generate" | "scale" | "midiloop" | "cropclip"
            | "duploop" | "inserttime" | "deletetime" | "captureslot" | "recslot" | "cancelrec" | "overdubclip" | "keystrack" | "exportmidi" | "exportsong" | "kit" | "savekit" | "newclip" | "step" | "steps" | "noterepeat"
            | "record" | "recquant" | "params" | "param" | "totimeline" | "learn" | "learned"
            | "mapkey" | "unmapkey" | "keys" | "presskey" | "tap" | "history" | "templates"
            | "savetemplate" | "savetrack" | "template"
            | "clips" | "trim" | "split" | "dup" | "copy" | "paste" | "delete" | "del" | "warp"
            | "undo" | "redo" | "rec" | "notes" | "addnote" | "delnote" | "quantize" | "auto"
            | "autopoint" | "autodel" | "autoclear" | "autorec" | "reenable" | "project" | "new"
            | "missing" | "skip" | "recover" | "discard",
            _,
        ) => {
            return Err(format!(
                "Incorrect arguments for `{name}`. Type `help` to see the commands."
            ));
        }
        _ => {
            return Err(format!(
                "Unknown command `{name}`. Type `help` to see the commands."
            ));
        }
    };
    Ok(Some(command))
}

#[cfg(test)]
mod tests;
