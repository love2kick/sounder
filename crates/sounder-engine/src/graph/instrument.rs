//! The instrument of a track: its forms, its construction and its meters.

use std::sync::Arc;

use sounder_dsp::{
    DrumMachine, ExternalInstrument, Instrument, Sampler, SamplerZone, Synth, Synth2,
};
use sounder_model::{
    InstrumentKind, InstrumentModel, RackModel, SampleZone, SamplerSample, TrackId,
};
use sounder_patch::PatchSynth;

use crate::plugins::PluginProvider;
use crate::rack::Rack;

/// The meter values of the instrument of a MIDI track over one meter interval.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct InstrumentMeter {
    /// The highest absolute output sample of the instrument, as a linear gain.
    pub peak: f32,
    /// The number of voices that make sound at the end of the interval.
    pub voices: u16,
    /// Tells if a note started in the interval. A track without an instrument also tells it.
    pub notes: bool,
    /// The processing time of the instrument and the clips of the track in nanoseconds.
    pub nanos: u64,
    /// The display value of the instrument (see `Device::display_value`).
    pub display: f32,
    /// The notes that are held at the end of the interval: bit `n` is pitch `n`.
    pub held: u128,
    /// The notes that started in the interval: bit `n` is pitch `n`.
    pub started: u128,
}

/// The instrument of a MIDI track in the render graph.
pub(super) struct InstrumentNode {
    pub(super) kind: InstrumentKind,
    /// The addresses of the samples (0 for none), to compare two nodes.
    pub(super) samples: Vec<usize>,
    /// The parameter values from the model.
    pub(super) params: Vec<f32>,
    /// The zones of a sampler from the model.
    pub(super) zones: Vec<SampleZone>,
    pub(super) instrument: Box<dyn Instrument>,
}

/// Make the instrument of a MIDI track. A sample with a different sample
/// rate is not used: the sampler or the pad is silent until the import for
/// this rate is ready.
pub(super) fn instrument_node(
    track: TrackId,
    model: &InstrumentModel,
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> InstrumentNode {
    let rate = sample_rate as f32;
    let sample = |index: usize| {
        model
            .sample(index)
            .map(SamplerSample::playback)
            .filter(|buffer| buffer.sample_rate() == sample_rate)
            .cloned()
    };
    let instrument: Box<dyn Instrument> = match model.kind {
        InstrumentKind::Synth => Box::new(Synth::new(rate, &model.params)),
        InstrumentKind::Synth2 => Box::new(Synth2::with_route(
            rate,
            &model.params,
            &model.mods,
            &model.waves,
            &model.route,
        )),
        InstrumentKind::Sampler if model.zones.is_empty() => {
            Box::new(Sampler::new(rate, &model.params, sample(0)))
        }
        InstrumentKind::Sampler => {
            let zones = model
                .zones
                .iter()
                .filter_map(|zone| {
                    Some(SamplerZone {
                        sample: sample(zone.sample)?,
                        keys: zone.keys,
                        root: zone.root,
                        velocities: zone.velocities,
                        group: zone.group,
                    })
                })
                .collect();
            Box::new(Sampler::with_zones(rate, &model.params, zones))
        }
        InstrumentKind::External => Box::new(ExternalInstrument::new(rate, &model.params)),
        InstrumentKind::Patch => {
            let extras = sounder_patch::runtime::Extras {
                samples: std::array::from_fn(sample),
                probes: Some(sounder_patch::probe::probes(
                    sounder_patch::probe::ProbeKey::Track(track.0),
                )),
            };
            Box::new(match model.patch.as_deref() {
                Some(patch) => PatchSynth::with_extras(patch, rate, &model.params, &extras),
                None => PatchSynth::with_extras(
                    &sounder_patch::factory::init_instrument(),
                    rate,
                    &model.params,
                    &extras,
                ),
            })
        }
        InstrumentKind::Drums => Box::new(Rack::drums(
            DrumMachine::new(rate, &model.params, std::array::from_fn(sample)),
            &model.pad_chains,
            sample_rate,
            plugins,
        )),
        InstrumentKind::Rack => {
            let samples: Vec<_> = (0..model.samples.len()).map(sample).collect();
            Box::new(Rack::instruments(
                model.rack.as_deref().unwrap_or(&RackModel::default()),
                &model.params,
                &samples,
                sample_rate,
                plugins,
            ))
        }
        InstrumentKind::Plugin => plugins.instrument(track, model, sample_rate),
    };
    let count = model.samples.len();
    InstrumentNode {
        kind: model.kind,
        samples: (0..count)
            .map(|index| sample(index).map_or(0, |buffer| Arc::as_ptr(&buffer) as usize))
            .collect(),
        params: model.params.clone(),
        zones: model.zones.clone(),
        instrument,
    }
}

/// The rack of an instrument node: an instrument rack or a drum machine.
pub(super) fn rack_of(node: &mut InstrumentNode) -> Option<&mut Rack> {
    node.instrument.as_any_mut()?.downcast_mut::<Rack>()
}

/// The sampler of an instrument node, or `None` for another kind.
pub(super) fn sampler_of(node: &mut InstrumentNode) -> Option<&mut Sampler> {
    node.instrument.as_any_mut()?.downcast_mut::<Sampler>()
}

/// Tell if an instrument of `kind` gives its sound in [`Instrument::render_block`]
/// (its frames give silence): a rack, a drum machine or a Sounder Patch.
pub(super) fn renders_blocks(kind: InstrumentKind) -> bool {
    matches!(
        kind,
        InstrumentKind::Rack | InstrumentKind::Drums | InstrumentKind::Patch
    )
}
