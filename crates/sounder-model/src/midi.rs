//! MIDI data: notes, MIDI clips and the instrument of a MIDI track.

mod clip;
mod instrument;
mod note;
mod recording;

pub use clip::{ClipGroove, MidiArrangementClip, MidiClip};
pub use instrument::{
    DRUM_PADS, InstrumentKind, InstrumentModel, SampleRender, SampleWarp, SampleZone, SamplerSample,
};
pub use note::{
    DEFAULT_RELEASE, FULL_CHANCE, Note, Random, humanize_notes, legato_notes, quantize_notes,
};
pub use recording::{
    RecordedEvent, controls_from_recording, early_notes_at_start, notes_from_recording,
};

#[cfg(test)]
mod tests;
