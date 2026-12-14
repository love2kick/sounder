//! Project model of Sounder: tracks, clips, devices and automation.
//!
//! The UI thread owns the model and changes it. The engine never reads the
//! model directly. It gets a compiled render graph instead.

pub mod clip;
pub mod device;
pub mod midi;
pub mod project;
pub mod session;

pub use clip::{ClipModel, ClipParams, ClipSource, DEFAULT_FADE_SECONDS};
pub use device::{DeviceId, DeviceKind, DeviceModel};
pub use midi::{
    InstrumentKind, InstrumentModel, MidiArrangementClip, MidiClip, Note, RecordedEvent,
    SamplerSample, notes_from_recording,
};
pub use project::{
    ChannelModel, ChannelTarget, Project, ReturnId, ReturnModel, SendModel, TrackId, TrackModel,
};
pub use session::{LaunchMode, Quantization, SceneModel, SlotClip, SlotModel, SlotState};
