//! The connections of a track to other tracks and to the audio input device.

use sounder_model::{ExternalInput, InstrumentKind, Tap, TrackModel};

use crate::routing::TrackRoute;

/// The connections of a track in the graph: which signals it gets and where its output goes.
pub(super) struct Wires {
    /// The graph index of the track that gets the output, or `None` for the master.
    pub(super) output: Option<usize>,
    /// The graph indices of the tracks that send their output into this track, in track order.
    pub(super) members: Box<[usize]>,
    /// The audio input: the graph index of the source track and the tap.
    pub(super) audio_input: Option<(usize, Tap)>,
    /// Tells if the instrument takes the audio input of the track ([`Instrument::takes_audio_input`](sounder_dsp::Instrument::takes_audio_input)).
    pub(super) instrument_input: bool,
    /// The channels of the input device that the track monitors, or `None`
    /// for MIDI tracks, group tracks and tracks with an audio input.
    pub(super) device_input: Option<ExternalInput>,
    /// The channels of the audio input device that an external instrument plays, or `None`.
    pub(super) instrument_device: Option<ExternalInput>,
}

impl Wires {
    /// Make the connections of `track`. `instrument_input` tells if its instrument takes the
    /// audio input.
    pub(super) fn new(track: &TrackModel, route: &TrackRoute, instrument_input: bool) -> Self {
        let own_input = !track.is_midi()
            && !track.routing.group
            && !track.routing.resample
            && route.audio_input.is_none();
        let external = track.instrument.as_ref();
        Self {
            output: route.output,
            members: route.members.clone().into_boxed_slice(),
            audio_input: route.audio_input,
            instrument_input,
            device_input: own_input.then_some(track.routing.external),
            instrument_device: external
                .filter(|i| i.kind == InstrumentKind::External)
                .map(|i| external_channels(&i.params)),
        }
    }
}

/// Give the input device channels of an external instrument from its parameter values.
fn external_channels(params: &[f32]) -> ExternalInput {
    use sounder_dsp::external::{INPUT, PARAMS, STEREO};
    let value = |index: usize| {
        PARAMS[index].clamp(params.get(index).copied().unwrap_or(PARAMS[index].default))
    };
    ExternalInput {
        first: value(INPUT).round() as u16,
        stereo: value(STEREO) >= 0.5,
    }
}
