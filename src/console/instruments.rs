//! The built-in instruments: tracks, parameters and samples.

use std::path::PathBuf;

use sounder_engine::{InstrumentKind, TrackId};

use super::args::{
    next_word, param_of, parse_after, parse_instrument, parse_pad, parse_param_index,
    parse_param_value, parse_tempo, parse_track, unquoted_path,
};
use super::{Access, Line, Subject};
use crate::controller::{Controller, InstrumentChoice, NewTrack};
use crate::views;

/// The help lines of the warp of a sample.
pub(super) const HELP_WARP: &str =
    "  samplewarp <TRACK> on|off|<BPM>  The sample of a sampler follows the project tempo
                      with its own tempo (on: from the name, the beat or the length).
";

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  miditrack synth|classic|patch|sampler|drums|rack|none [after <TRACK>]
                      Add a MIDI track with an instrument (or none). The keys play it.
                      With `after` it goes next to the track, into the same group.
                      `classic` is the first synth of Sounder.
  instrument <TRACK> synth|classic|patch|sampler|drums|rack|none
                      Replace or remove the instrument of a MIDI track.
  convertsynth <TRACK>  Change the classic synth of a track into the new synth with the same sound.
";

/// The help lines of the parameters.
pub(super) const HELP_PARAMS: &str =
    "  params <TRACK>      Show the instrument parameters of a MIDI track.
  param <TRACK> <N> <VALUE>  Set instrument parameter N, for example `param 3 4 800`.
";

/// The help lines of the samples.
pub(super) const HELP_SAMPLE: &str =
    "  sample <TRACK>[:<PAD>] <PATH>  Load a sample into the sampler of a track, or into
                           a drum machine pad (1 to 16).
";

/// A command of the built-in instruments.
#[derive(Debug, Clone, PartialEq)]
pub enum InstrumentCommand {
    /// Add a MIDI track with an instrument, or without one (`None`).
    MidiTrack(Option<InstrumentKind>, Option<TrackId>),
    /// Replace the instrument of a MIDI track, or remove it (`None`).
    Instrument(TrackId, Option<InstrumentKind>),
    /// Change the classic synth of a track into the synth version 2.
    ConvertSynth(TrackId),
    /// Show the instrument parameters of a track.
    Params(TrackId),
    /// Set an instrument parameter (track, parameter index, value).
    Param(TrackId, usize, String),
    /// Load a sample into the sampler of a track (index 0) or into a drum pad.
    Sample(TrackId, usize, PathBuf),
    /// Set the original tempo of the first sample of a sampler (it follows
    /// the project tempo), or turn its warp off (`None`).
    SampleWarp(TrackId, Option<f64>),
    /// Turn the warp of the first sample of a sampler on with its own tempo.
    SampleWarpOn(TrackId),
}

impl Subject for InstrumentCommand {
    const WORDS: &'static [&'static str] = &[
        "samplewarp",
        "miditrack",
        "instrument",
        "convertsynth",
        "params",
        "param",
        "sample",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        if line.name == "sample" {
            return parse_sample(line).map(Some);
        }
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("samplewarp", [track, "off"]) => Self::SampleWarp(parse_track(track)?, None),
            ("samplewarp", [track, "on"]) => Self::SampleWarpOn(parse_track(track)?),
            ("samplewarp", [track, bpm]) => {
                Self::SampleWarp(parse_track(track)?, Some(parse_tempo(bpm)?))
            }
            ("miditrack", [kind, after @ ..]) => {
                Self::MidiTrack(parse_instrument(kind)?, parse_after(after)?)
            }
            ("instrument", [track, kind]) => {
                Self::Instrument(parse_track(track)?, parse_instrument(kind)?)
            }
            ("convertsynth", [track]) => Self::ConvertSynth(parse_track(track)?),
            ("params", [track]) => Self::Params(parse_track(track)?),
            ("param", [track, index, value @ ..]) if !value.is_empty() => Self::Param(
                parse_track(track)?,
                parse_param_index(index)?,
                value.join(" "),
            ),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Instrument(track, kind) => {
                controller.set_instrument(track, kind.map(InstrumentChoice::Builtin))
            }
            Self::ConvertSynth(track) => controller.convert_synth(track),
            Self::SampleWarp(track, tempo) => warp_sample(controller, track, tempo),
            Self::SampleWarpOn(track) => controller
                .turn_sample_warp_on(track, 0)
                .map(|bpm| say!("The sample follows the tempo. Its own tempo: {bpm:.2} BPM.")),
            Self::MidiTrack(kind, after) => add_midi_track(controller, kind, after),
            Self::Params(track) => views::print_params(controller.project(), track),
            Self::Param(track, index, value) => set_param(controller, track, index, value),
            Self::Sample(track, index, path) => {
                let text = format!("Loading {} ...", path.display());
                controller
                    .load_sample(track, index, path)
                    .map(|()| say!("{text}"))
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Sample(_, _, path) => Access::Paths(vec![path]),
            Self::MidiTrack(..)
            | Self::Instrument(..)
            | Self::ConvertSynth(_)
            | Self::Params(_)
            | Self::Param(..)
            | Self::SampleWarp(..)
            | Self::SampleWarpOn(_) => Access::Free,
        }
    }
}

/// Set the warp tempo of the first sample. The mode stays.
fn warp_sample(
    controller: &mut Controller,
    track: TrackId,
    tempo: Option<f64>,
) -> Result<(), String> {
    let mode = controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .and_then(|i| i.sample(0))
        .and_then(|s| s.warp)
        .map(|w| w.mode)
        .unwrap_or_default();
    let warp = tempo.map(|tempo| sounder_model::SampleWarp { tempo, mode });
    controller.set_sample_warp(track, 0, warp)
}

/// Add a MIDI track with an instrument, or without one.
fn add_midi_track(
    controller: &mut Controller,
    kind: Option<InstrumentKind>,
    after: Option<TrackId>,
) -> Result<(), String> {
    controller
        .add_track(NewTrack::Midi(kind.map(InstrumentChoice::Builtin)), after)
        .map(|id| {
            let (label, hint) = match kind {
                Some(InstrumentKind::Sampler) => {
                    ("sampler", " Type `sample <TRACK> <PATH>` to load a sample.")
                }
                Some(kind) => (kind.label(), ""),
                None => ("no instrument", ""),
            };
            say!("Track {id}: {label}. The keys play it.{hint}");
        })
}

/// Set an instrument parameter from a text.
fn set_param(
    controller: &mut Controller,
    track: TrackId,
    index: usize,
    value: String,
) -> Result<(), String> {
    controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .ok_or_else(|| format!("Track {track} has no instrument."))
        .and_then(|i| param_of(sounder_engine::instrument_model_params(i), index))
        .and_then(|info| {
            let value = parse_param_value(info, &value)?;
            let value = controller.set_instrument_param(track, index, value)?;
            say!("{}: {}", info.name, info.format(value));
            Ok(())
        })
}

/// Read `sample <TRACK>[:<PAD>] <PATH>`. A path can have spaces: it is the rest of the line.
fn parse_sample(line: &Line) -> Result<InstrumentCommand, String> {
    let message = "Type `sample <TRACK>[:<PAD>] <PATH>`.";
    let rest = line.after("sample").ok_or_else(|| line.unknown())?;
    let (target, path) = next_word(rest).ok_or(message)?;
    let path = unquoted_path(path).ok_or(message)?;
    let (track, pad) = match target.split_once(':') {
        Some((track, pad)) => (track, parse_pad(pad)?),
        None => (target, 0),
    };
    Ok(InstrumentCommand::Sample(parse_track(track)?, pad, path))
}
