//! The construction of a device from the model.

use sounder_dsp::effects::utility;
use sounder_dsp::{
    AutoFilter, AutoPan, BeatRepeat, Clipper, Compressor, Device, Distortion, Echo, Ensemble,
    EnvelopeFollower, Eq, FilterDelay, FilterEffect, Gate, Glue, GrainDelay, LfoModulator,
    LimiterEffect, LoudnessDevice, Multiband, Overdrive, PassThrough, Phaser, RandomModulator,
    Redux, Reverb, Saturator, StepModulator, TimeShaper, TunerDevice, Utility, Vocoder,
};
use sounder_model::{DeviceKind, DeviceModel};
use sounder_patch::PatchEffect;

use super::node::Processor;
use crate::plugins::PluginProvider;
use crate::rack::Rack;

/// Make the processing instance of a device. Call this in the UI thread: it allocates.
pub(super) fn create_processor(
    model: &DeviceModel,
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> Processor {
    match (&model.rack, model.kind) {
        (Some(rack), DeviceKind::AudioRack) => Processor::Rack(Box::new(Rack::effects(
            rack,
            &model.params,
            sample_rate,
            plugins,
        ))),
        _ => Processor::Device(create_device(model, sample_rate, plugins)),
    }
}

/// Make the processing instance of a device that is not a rack. Call this in the UI thread.
pub(super) fn create_device(
    model: &DeviceModel,
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> Box<dyn Device> {
    let rate = sample_rate as f32;
    let params = &model.params;
    let is_old = model.old_ranges;
    match model.kind {
        DeviceKind::Plugin => plugins.effect(model, sample_rate),
        // A rack without chains: the input passes.
        DeviceKind::AudioRack => Box::new(Utility::new(
            rate,
            &sounder_dsp::param::defaults(&utility::PARAMS),
        )),
        DeviceKind::Eq => Box::new(Eq::new(rate, params)),
        DeviceKind::Compressor => Box::new(Compressor::new(rate, params)),
        DeviceKind::Gate => Box::new(Gate::new(rate, params).keep_hold(is_old)),
        DeviceKind::Delay => Box::new(Echo::new(rate, params)),
        DeviceKind::Reverb => Box::new(Reverb::new(rate, params)),
        DeviceKind::Filter => Box::new(FilterEffect::new(rate, params)),
        DeviceKind::Utility => Box::new(Utility::new(rate, params)),
        DeviceKind::Limiter => Box::new(LimiterEffect::new(rate, params)),
        DeviceKind::Glue => Box::new(Glue::new(rate, params)),
        DeviceKind::Multiband => Box::new(Multiband::new(rate, params)),
        DeviceKind::Saturator => Box::new(Saturator::new(rate, params)),
        DeviceKind::Clipper => Box::new(Clipper::new(rate, params)),
        DeviceKind::Overdrive => Box::new(Overdrive::new(rate, params)),
        DeviceKind::Distortion => Box::new(Distortion::new(rate, params)),
        DeviceKind::Redux => Box::new(Redux::new(rate, params)),
        DeviceKind::AutoFilter => Box::new(AutoFilter::new(rate, params)),
        DeviceKind::AutoPan => Box::new(AutoPan::new(rate, params).keep_jumps(is_old)),
        DeviceKind::Chorus => Box::new(Ensemble::new(rate, params).keep_jumps(is_old)),
        DeviceKind::Phaser => Box::new(Phaser::new(rate, params).keep_jumps(is_old)),
        DeviceKind::BeatRepeat => Box::new(BeatRepeat::new(rate, params)),
        DeviceKind::TimeShaper => Box::new(TimeShaper::new(rate, params)),
        DeviceKind::GrainDelay => Box::new(GrainDelay::new(rate, params)),
        DeviceKind::FilterDelay => Box::new(FilterDelay::new(rate, params)),
        DeviceKind::Vocoder => Box::new(Vocoder::new(rate, params).keep_jumps(is_old)),
        DeviceKind::Spectrum => Box::new(PassThrough),
        DeviceKind::Tuner => Box::new(TunerDevice::new(rate)),
        DeviceKind::Loudness => Box::new(LoudnessDevice::new(rate, params)),
        DeviceKind::Convolution => Box::new(crate::impulse::convolution_device(model, sample_rate)),
        DeviceKind::Lfo => Box::new(LfoModulator::new(rate, params)),
        DeviceKind::EnvelopeFollower => Box::new(EnvelopeFollower::new(rate, params)),
        DeviceKind::StepModulator => Box::new(StepModulator::new(rate, params)),
        DeviceKind::RandomModulator => Box::new(RandomModulator::new(rate, params)),
        DeviceKind::Patch => {
            let extras = sounder_patch::runtime::Extras {
                probes: Some(sounder_patch::probe::probes(
                    sounder_patch::probe::ProbeKey::Device(model.id.0),
                )),
                ..Default::default()
            };
            Box::new(match &model.patch {
                Some(patch) => PatchEffect::with_extras(patch, rate, params, &extras),
                None => PatchEffect::with_extras(
                    &sounder_patch::factory::init_effect(),
                    rate,
                    params,
                    &extras,
                ),
            })
        }
        // `DeviceChain::new` leaves the MIDI effects out: `MidiChain` has them.
        kind => unreachable!("{kind:?} is a MIDI effect"),
    }
}

/// Give the parameter values of a device. A built-in device of an older
/// project has fewer values: the new ones have their defaults, so automation
/// of a new parameter finds the value to go back to.
pub(super) fn full_params(model: &DeviceModel) -> Vec<f32> {
    let mut params = model.params.clone();
    if model.plugin.is_none()
        && let Some(new) = crate::plugins::model_params(model).get(params.len()..)
    {
        params.extend(new.iter().map(|info| info.default));
    }
    params
}
