//! The project file: a project as RON text.
//!
//! The file keeps the model: the tracks, the timeline clips, the clip slots,
//! the scenes, the MIDI clips, the devices, the automation, the mixer and the
//! transport settings. It does not keep engine state, caches or the undo
//! history.
//!
//! Audio is not in the file. Each audio clip keeps the path of its source
//! file: relative to the project folder if the file is in that folder, else
//! absolute. [`ProjectFile::into_project`] gives clips with placeholder audio
//! ([`ClipSource::placeholder`](crate::clip::ClipSource::placeholder)). The application imports the files after the
//! load and puts the audio into the clips.
//!
//! `version` is [`FORMAT_VERSION`]. A file of a newer version gives an error.
//! A file of an older version goes through [`migrate`](fn@migrate) after the parse. Each step is
//! in its own file: `migrate/version_<number>.rs`.
//!
//! Versions:
//!
//! 1. The first version. A track with an instrument is a MIDI track.
//! 2. Each track has a `midi` flag: a MIDI track can have no instrument.
//!    Tracks have an optional `color`.
//! 3. Scenes have an optional color, tempo, time signature and follow action.
//!    Clip slots have launch settings (`launch`): launch grid, legato,
//!    velocity and follow action. All new fields have defaults.
//! 4. Tracks have a MIDI input route (`midi_input`), a monitor setting
//!    (`monitor`) and a MIDI output route (`midi_output`) instead of the
//!    `midi_out` flag. MIDI clips have controller values (`controls`). The
//!    file has the MIDI learn connections (`midi_map`).
//! 5. The instrument kind `Drums`. Instruments have a list of sample files
//!    (`samples`, one for each drum pad) instead of one `sample`.
//! 6. Racks: devices of the kinds `AudioRack` and `MidiRack` and the
//!    instrument kind `Rack` have chains (`rack`). Drum machine pads have
//!    effect chains (`pad_chains`). The pad output "Return N" of version 5
//!    becomes a pad chain with a copy of the devices of return track N.
//! 7. Routing: tracks have optional routing settings (`routing`: group,
//!    output, audio input, track delay, crossfader assignment). Devices have
//!    an optional side-chain input (`sidechain`). The file has the crossfader
//!    position (`crossfader`). All new fields have defaults.
//! 8. Audio editing: audio clips have a warp mode (`warp_mode`), warp markers
//!    (`markers`), a transpose (`transpose`), and the settings `reverse` and
//!    `seam_fade` (the crossfade at the loop seam). Tracks have take lanes
//!    (`takes`) and the channels of the audio input (`routing.external`).
//!    A file of an older version gets the default seam fade of 4 ms and the
//!    warp mode Tones (the only mode before).
//! 9. Arrangement: locators (`locators`), tempo points (`tempo_points`),
//!    time signature changes (`signature_changes`), the groove pool
//!    (`grooves`), the automation of the master (`master_automation`) and
//!    of return tracks (`automation` of each return track), and a curve for
//!    each automation point (`curve`). All new fields have defaults.
//! 10. MIDI editing: notes have a mute (`muted`), a velocity range
//!     (`velocity_range`) and a release velocity (`release_velocity`). MIDI
//!     clips have a loop start (`loop_start`), and the controller values
//!     can belong to one note (`NoteBend`, `NoteSlide`, MPE). MIDI input
//!     routes have an MPE switch (`mpe`). The file has the project scale
//!     (`scale`). All new fields have defaults.
//! 11. Session clips follow the tempo: audio slots have the warp settings of
//!     timeline clips (`warp`, `warp_mode`, `markers`, `transpose`). A slot
//!     of an older file has no warp. All new fields have defaults.
//! 12. Modulators: devices of the kinds `Lfo`, `EnvelopeFollower`,
//!     `StepModulator` and `RandomModulator`, with a list of targets
//!     (`modulation`: a target and an amount). A device of an older file has
//!     no targets. All new fields have defaults.
//! 13. Solo safe: mixer channels have a `solo_safe` switch. A channel of an
//!     older file is not solo safe. The new field has a default.
//! 14. Instruments and hardware: samplers have zones (`zones`: a sample, the
//!     keys, the root, the velocities and a round-robin group), the
//!     instrument kind `External`, MIDI input routes from another track
//!     (`midi_input.track`), and the device kind `Convolution` with an
//!     impulse file (`impulse`). All new fields have defaults.
//! 15. The loop user: sampler samples can follow the tempo (`sample_warps`:
//!     the original tempo and the warp mode of each sample), and timeline
//!     clips have clip envelopes (`envelopes`). All new fields have defaults.
//! 16. Frozen tracks: the file keeps the original tracks of the frozen
//!     tracks (`frozen`). The new field has a default.
//! 17. The Mod kit: instruments have the routes and the modulators of the
//!     Mod kit (`mods`). An instrument of an older file has none. The new
//!     field has a default.
//! 18. Wavetables: instruments have the user wavetables and the remap
//!     curves of the oscillators of Synth v2 (`waves`). The samples of a
//!     table are Base64 text in the file. An instrument of an older file
//!     has none. The new field has a default.
//! 19. Factory wavetables: an unedited factory table has its name and the
//!     maker version (`factory`) instead of the samples. The load makes the
//!     samples again. Tables with samples load as before.
//! 20. Voice routes: instruments have the voice route and the drawn filter
//!     responses of Synth v2 (`route`). An instrument of an older file has
//!     none: the fixed flow. The new field has a default.
//! 21. Sounder Patch: an instrument of the kind `Patch` and an effect device
//!     of the kind `Patch` have their modules and cables (`patch`). Older
//!     files have none. The new fields have defaults.
//! 22. Track heights: tracks have the height of their clip row in the
//!     Arrangement view (`height`). A track of an older file has the default
//!     height. The new field has a default.
//! 23. Wavetable recipes: a table of a formula or of harmonic levels
//!     (`wavetable_make`) has its recipe and the recipe version (`recipe`)
//!     instead of the samples. The load makes the samples again. Tables with
//!     samples (an older file, an imported file, an edited table) load as
//!     before. No migration step: the new field has a default.
//! 24. The device kinds `Clipper` and `TimeShaper`. An older file has none.
//! 25. Note offsets: a note has the pitch, pan and decay change of a drum
//!     hit (`offsets`). A note of an older file has none.
//! 26. Drum pad mutes: a drum machine has a mute and a solo for each pad,
//!     after its other parameters (`params`). The pads of an older file have
//!     none: all pads play.
//! 27. Length of a scene in bars (`bars`). A scene of an older file has none:
//!     it is as long as its longest clip.
//! 28. Repeats of a scene in the song (`repeats`). A scene of an older file
//!     plays one time.
//! 29. The target `Send` in the MIDI connections and the key mappings. An
//!     older file has none.
//! 30. Folded automation lanes: the lanes of a track or a return track
//!     (`lanes_folded`) and of the master (`master_lanes_folded`) show as
//!     one strip. The lanes of an older file show. The new fields have defaults.
//! 31. Drum pads: the end of the sample and the pitch envelope, after the
//!     solos. The pads of an older file have the defaults: the same sound.
//! 32. EQ with 8 free points: the parameters 12 to 41 of the EQ. The four
//!     bands of an older file are the points 1 to 4, with the same sound. An
//!     EQ whose frequency a modulator, a MIDI controller or a key moves keeps its old
//!     frequency ranges (`old_ranges`).
//! 33. The device kind Distortion. An older file does not change.
//! 34. Distortion: the gate, the dynamics, the feedback and the width of each
//!     band, 32 values after the other parameters. A Distortion of an older file
//!     has the defaults: all of them are off, with the same sound.
//! 35. Reverb: the type and 11 values for the new types, after the 5 old ones.
//!     A Reverb of an older file has the defaults: the type Classic, with the
//!     same sound.
//! 36. Delay: 11 values for the time of the right side and the functions of
//!     the loop, after the 7 old ones. A Delay of an older file has the
//!     defaults: all of them are off, with the same sound.
//! 37. The number and the color of each modulator (`modulator`). An older file
//!     gets them in the order of the chain, with the same sound.
//! 38. The notes of the project (`notes`) and the names of the last edits
//!     before the save (`last_edits`). An older file has none. The new fields
//!     have defaults.
//! 39. Convolution reverb: 13 values for the shape of the impulse and for the
//!     tone, the width and the ducking of the wet sound, after the 4 old ones. A
//!     Convolution reverb of an older file has the defaults, with the same sound.
//! 40. Compressor: the detector, the auto release and the two cuts of the side-chain
//!     filter. Glue compressor: the knee, the detector and the two cuts. Each device
//!     has 4 values after the 8 old ones, with the same sound by default.
//! 41. Multiband compressor: the parts of the times, the threshold and the ratio of
//!     the compression up for each band, its limit and its floor, and the amount: 15
//!     values after the 14 old ones, with the same sound by default.
//! 42. Gate: the low cut and the high cut of the side-chain filter, after the 6 old
//!     values, with the same sound by default.
//! 43. Saturator: four more curves, the tone before and after the curve, the DC filter
//!     and the 8 points of the free curve, 11 values after the 4 old ones. Redux: the
//!     high cuts before and after the steps and the dither, 3 values after the 4 old
//!     ones. The sound is the same by default. A saturator whose curve a modulator, a MIDI
//!     controller or a key moves keeps its old curves (`old_ranges`).
//! 44. Filter and Auto filter: three more types (two combs and the vowels), and the slope and
//!     the drive after the 4 and the 12 old values. The sound is the same by default. A device
//!     whose type a modulator, a MIDI controller or a key moves keeps its old types (`old_ranges`).
//! 45. Chorus-ensemble: the voices, the shape and the spread after the 7 old values.
//!     Phaser-flanger: the shape of the LFO after the 9 old ones. Auto pan: the shape Drawn, and the
//!     line, the soft edges and 16 points after the 6 old values. The sound is the same by default. A
//!     device whose mode, stages or shape something moves (also an automation lane or a
//!     macro) keeps its old jumps (`old_ranges`), and an auto pan its 7 shapes. The others fade.
//! 46. Grain delay: the number of grains, the random pitch, the reverse grains and the spread
//!     after the 7 old values. Filter delay: the type and the quality of each filter after the 19
//!     old values. The sound is the same by default.
//! 47. A chain of an instrument rack can have a Sounder Patch: its ID, its patch and its samples.
//! 48. Beat repeat: the variation, the triplets, the hold and a filter after the 9 old values. Time
//!     shaper: the lines and the repeats of the drawn curve, and a volume curve after the 40 old
//!     values. The sound is the same by default.
//! 49. A target of a modulator can have its own polarity (`bipolar`).
//! 50. Vocoder: the formant shift, the spread, the consonants, the gate, the freeze and the 32
//!     points of the band gains after the 9 old values, with the same sound by default. A vocoder
//!     whose carrier, number of bands or range something moves keeps its old jumps (`old_ranges`).
//! 51. LFO modulator: a drawn shape, softening, starts by notes, a delay and a fade after the 5 old
//!     values. Envelope follower: a floor and two cuts. Step modulator: swing, starts by notes and
//!     32 steps. Random modulator: the source, the chance and the range of its values, softening.
//!     The sound is the same by default. An LFO whose shape, or a step modulator whose length, a
//!     modulator, a MIDI controller or a key moves keeps its old range (`old_ranges`).
//! 52. Utility: the choice and the polarity of the sides, mono bass and a DC filter. Spectrum
//!     analyzer: its first values. Loudness meter: a peak limit, the start with the song and the
//!     history. The sound is the same by default.
//! 53. MIDI effects: a pattern and hold of the arpeggiator, five voices with velocities and a strum
//!     of the chord, own keys of the scale, a time for the note length, a curve of the velocity, an
//!     interval grid and late notes of the random pitch. The notes are the same by default.
//! 54. Distortion: the oversampling (2x or 4x) after the 83 old values. The sound is the same by
//!     default: 2x, as before.
//! 55. Instruments and chain instruments: the other side and the letter of the A/B compare. An older
//!     file has none.
//! 56. Gate: each peak over the closing level starts the hold time again. A gate of an older file
//!     keeps its old hold time, which adds up over the peaks (`old_ranges`).
//! 57. Slot clips: the repeats on the grid of the line (`line`). A clip of an older file has none.
//! 58. MIDI learn connections of notes and transport messages: `source` in place of `channel` and
//!     `controller` (`midi_map`). A connection of an older file has a controller as its source.
//!     The ID of the project (`id`): an older file has none. The paths of the impulse files are
//!     relative as the paths of the clips. The full paths of an older file stay correct.

use std::io;

mod file_types;
mod id;
mod migrate;
mod paths;
mod read;
mod write;

pub use file_types::{
    AudioRef, ClipContentFile, ClipFile, InstrumentFile, ProjectFile, SlotContentFile, SlotFile,
    TakeLaneFile, TrackFile, TransportFile,
};
pub use id::{ProjectId, file_version};
pub use migrate::migrate;
pub(crate) use paths::{change_impulse_files, plugin_paths};
pub use paths::{change_rack_files, relative_path, resolve_path};
pub use read::LoadedProject;
pub use write::write_atomic;

/// The file name extension of a project file.
pub const PROJECT_EXTENSION: &str = "sounder";

/// The format name at the start of each project file.
pub const FORMAT_NAME: &str = "sounder-project";

/// The version of the file format that this build writes.
pub const FORMAT_VERSION: u32 = 58;

/// An error of a project file.
#[derive(Debug, thiserror::Error)]
pub enum ProjectFileError {
    /// A file operation failed.
    #[error("file error: {0}")]
    Io(#[from] io::Error),
    /// The text is not a correct project file.
    #[error("the file is not a correct project file: {0}")]
    Parse(String),
    /// The file is not a Sounder project.
    #[error("the file is not a Sounder project")]
    Format,
    /// A newer Sounder wrote the file.
    #[error("the file has format version {found}, this Sounder reads version {supported} or older")]
    Version {
        /// The version in the file.
        found: u32,
        /// The newest version that this build reads.
        supported: u32,
    },
    /// A number is `NaN` or infinite. Sounder does not write such numbers, so
    /// the file is damaged or was changed by hand.
    #[error(
        "line {0} has a number that is not finite (NaN or inf). \
         Change it to a number and open the file again"
    )]
    NotFinite(usize),
}

#[cfg(test)]
mod tests;
