//! Project model of Sounder: tracks, clips, devices and automation.
//!
//! The UI thread owns the model and changes it. The engine never reads the
//! model directly. It gets a compiled render graph instead.

pub mod automation;
pub mod chain_patch;
pub mod clip;
pub mod compare;
pub mod device;
pub mod generate;
pub mod history;
pub mod line_repeat;
pub mod lines;
pub mod mapping;
pub mod midi;
mod midi_source;
pub mod notes;
pub mod plugin;
mod program_button;
pub mod project;
pub mod project_file;
pub mod rack;
pub mod routing;
pub mod sections;
pub mod session;
pub mod song;
pub mod steps;
pub mod takes;
pub mod timeline;
pub mod track_preset;
pub mod transform;
pub mod zones;

pub use automation::{
    AutomationLane, AutomationOwner, AutomationPoint, AutomationTarget, Envelope, MAX_CURVE,
    POINT_EPSILON,
};
pub use clip::{ClipModel, ClipParams, ClipSource, DEFAULT_FADE_SECONDS};
pub use device::{DeviceId, DeviceKind, DeviceModel, ModulationTarget, ModulatorMark};
pub use history::{History, HistoryMark, MAX_STEPS as MAX_UNDO_STEPS};
pub use line_repeat::{ClipRepeat, LineGrid, LineRepeat, MAX_CLIP_REPEATS, RepeatPlan, Round};
pub use lines::{LINE_NAMES, LinePlace, free_name};
pub use mapping::{KeyMapping, LearnTarget, MidiMapping};
pub use midi::{
    ClipGroove, DEFAULT_RELEASE, DRUM_PADS, FULL_CHANCE, InstrumentKind, InstrumentModel,
    MidiArrangementClip, MidiClip, Note, Random, RecordedEvent, SampleRender, SampleWarp,
    SampleZone, SamplerSample, controls_from_recording, early_notes_at_start, humanize_notes,
    legato_notes, notes_from_recording, quantize_notes,
};
pub use midi_source::MidiSource;
pub use notes::{
    LastEdits, MAX_LAST_EDITS, MAX_NOTE_CHARS, MAX_NOTES, ProjectNote, checked_notes, note_text,
};
pub use plugin::{PRESET_EXTENSION, PluginFormat, PluginParam, PluginPreset, PluginRef};
pub use program_button::ProgramButton;
pub use project::{
    ChainRef, ChannelModel, ChannelTarget, MAX_TRACK_HEIGHT, MIN_TRACK_HEIGHT, MidiInputRoute,
    MidiOutputRoute, Monitor, Project, RackOwner, ReturnId, ReturnModel, SendModel, TrackId,
    TrackModel, TransportValues, clamp_track_height,
};
pub use project_file::{
    FORMAT_VERSION, LoadedProject, PROJECT_EXTENSION, ProjectFile, ProjectFileError, TransportFile,
};
pub use rack::{
    ChainInstrument, MacroMap, MacroTarget, RackChain, RackModel, Zone, find_device,
    find_device_mut,
};
pub use routing::{
    AudioInput, Crossfade, ExternalInput, MAX_TRACK_DELAY_MS, Sidechain, Tap, TrackRouting,
};
pub use sections::{Section, SongTime};
pub use session::{
    ClipLaunch, EMPTY_LINE_BARS, FollowAction, FollowKind, LaunchMode, MAX_LINE_BARS,
    MAX_LINE_REPEATS, Quantization, SceneModel, SlotClip, SlotModel, SlotState,
};
pub use song::{
    CollapsedBox, Groove, GrooveAmounts, Locator, ProjectScale, RAMP_STEP_TICKS, SignatureChange,
    SongModel, TempoPoint,
};
pub use sounder_core::warp::{WarpMarker, WarpMode};
pub use steps::{
    MAX_NUDGE, MAX_RATCHET, MAX_SWING, Step, StepRow, StepSettings, euclid_row, fill_row,
    random_row, shift_row,
};
pub use takes::TakeLane;
pub use timeline::{
    AudioTimelineClip, ClipId, ClipTempo, MAX_BARS, MIN_CLIP_TICKS, RenderPlan, Stretched,
    TimelineClip, TimelineContent, WARP_TEMPO_RANGE, frames_per_tick,
};
pub use track_preset::TRACK_PRESET_EXTENSION;
