//! The parameters and the latency of each kind of device.

use sounder_dsp::effects::{
    auto_filter, auto_pan, beat_repeat, clipper, compressor, convolution, distortion, echo,
    ensemble, eq, filter, filter_delay, gate, glue, grain_delay, limiter, multiband, overdrive,
    phaser, redux, reverb, saturator, time_shaper, tools, utility, vocoder,
};
use sounder_dsp::{ParamInfo, modulator};
use sounder_model::DeviceKind;

/// Give the parameter list of a device kind.
pub fn device_params(kind: DeviceKind) -> &'static [ParamInfo] {
    match kind {
        DeviceKind::Eq => &eq::PARAMS,
        DeviceKind::Compressor => &compressor::PARAMS,
        DeviceKind::Gate => &gate::PARAMS,
        DeviceKind::Delay => &echo::PARAMS,
        DeviceKind::Reverb => &reverb::PARAMS,
        DeviceKind::Filter => &filter::PARAMS,
        DeviceKind::Utility => &utility::PARAMS,
        DeviceKind::Limiter => &limiter::PARAMS,
        DeviceKind::Glue => &glue::PARAMS,
        DeviceKind::Multiband => &multiband::PARAMS,
        DeviceKind::Saturator => &saturator::PARAMS,
        DeviceKind::Clipper => &clipper::PARAMS,
        DeviceKind::Overdrive => &overdrive::PARAMS,
        DeviceKind::Distortion => &distortion::PARAMS,
        DeviceKind::Redux => &redux::PARAMS,
        DeviceKind::AutoFilter => &auto_filter::PARAMS,
        DeviceKind::AutoPan => &auto_pan::PARAMS,
        DeviceKind::Chorus => &ensemble::PARAMS,
        DeviceKind::Phaser => &phaser::PARAMS,
        DeviceKind::BeatRepeat => &beat_repeat::PARAMS,
        DeviceKind::TimeShaper => &time_shaper::PARAMS,
        DeviceKind::GrainDelay => &grain_delay::PARAMS,
        DeviceKind::FilterDelay => &filter_delay::PARAMS,
        DeviceKind::Vocoder => &vocoder::PARAMS,
        DeviceKind::Spectrum => &tools::SPECTRUM_PARAMS,
        DeviceKind::Tuner => &tools::TUNER_PARAMS,
        DeviceKind::Loudness => &tools::LOUDNESS_PARAMS,
        DeviceKind::Convolution => &convolution::PARAMS,
        // The plugin has the list: see `crate::model_params`.
        DeviceKind::Plugin => &[],
        DeviceKind::AudioRack | DeviceKind::MidiRack => crate::rack::rack_params(),
        DeviceKind::Lfo => &modulator::lfo::PARAMS,
        DeviceKind::EnvelopeFollower => &modulator::follower::PARAMS,
        DeviceKind::StepModulator => &modulator::steps::PARAMS,
        DeviceKind::RandomModulator => &modulator::random::PARAMS,
        DeviceKind::Patch => &sounder_patch::library::DEVICE_PARAMS,
        _ => crate::midi_fx::midi_effect_params(kind).unwrap_or_default(),
    }
}

/// Give the latency in frames of a device with the values `params` at a sample rate in Hz.
pub fn device_latency(kind: DeviceKind, params: &[f32], sample_rate: u32) -> u32 {
    match kind {
        DeviceKind::Compressor => compressor::latency(params, sample_rate as f32),
        DeviceKind::Limiter => limiter::latency(params, sample_rate as f32),
        DeviceKind::Saturator => saturator::LATENCY,
        DeviceKind::Clipper => clipper::latency(params),
        DeviceKind::Overdrive => overdrive::LATENCY,
        DeviceKind::Distortion => distortion::LATENCY,
        DeviceKind::Convolution => convolution::BLOCK as u32,
        _ => 0,
    }
}

/// Tell if a parameter changes the latency of the device, or another part that
/// the device makes at its start (the impulse of a convolution reverb).
/// A change needs a new render graph.
pub fn param_changes_latency(kind: DeviceKind, index: usize) -> bool {
    match kind {
        DeviceKind::Compressor => index == compressor::LOOKAHEAD,
        DeviceKind::Limiter => index == limiter::LOOKAHEAD || index == limiter::TRUE_PEAK,
        DeviceKind::Clipper => index == clipper::OVERSAMPLING,
        DeviceKind::Convolution => convolution::changes_impulse(index),
        _ => false,
    }
}

/// A parameter of a part of a device that is not there now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdleParam {
    /// The index of the parameter that turns the part on.
    pub switch: usize,
    /// Why the parameter does nothing and how to change this, for people and agents.
    pub reason: String,
}

/// Tell if parameter `index` of a device with the values `params` belongs to
/// a part that is not there: a band or a split of the distortion over the
/// number of bands, or a point that the EQ or a drawn curve of the time shaper does not
/// have. `None` for a
/// parameter of a part that is there, also if the part is off.
pub fn idle_param(kind: DeviceKind, params: &[f32], index: usize) -> Option<IdleParam> {
    let value = |index: usize| {
        let value = params.get(index).copied();
        value.unwrap_or_else(|| device_params(kind)[index].default)
    };
    match kind {
        DeviceKind::Distortion => {
            let split = index.checked_sub(distortion::SPLIT);
            let split = split.filter(|n| *n + 1 < distortion::BANDS);
            // Split 1 is between band 1 and band 2.
            let (part, needed) = match (distortion::band_of(index), split) {
                (Some(band), _) => (format!("Band {} does", band + 1), band + 1),
                (None, Some(split)) => (format!("Split {} does", split + 1), split + 2),
                (None, None) => return None,
            };
            let count = distortion::bands_of_value(value(distortion::COUNT));
            (needed > count).then(|| IdleParam {
                switch: distortion::COUNT,
                reason: format!(
                    "{part} not run: `Bands` is {count}. Set `Bands` to {needed} or more."
                ),
            })
        }
        DeviceKind::Eq => {
            let point = eq::point_of(index)?;
            let switch = eq::POINT[point].state;
            (value(switch) == eq::STATE_NONE).then(|| IdleParam {
                switch,
                reason: format!(
                    "The EQ has no point {0}. Set `Point {0} state` to `On` to add it.",
                    point + 1
                ),
            })
        }
        DeviceKind::TimeShaper => {
            let curves = [time_shaper::TIME_CURVE, time_shaper::VOLUME_CURVE];
            let (curve, point) =
                (curves.iter()).find_map(|curve| Some((curve, curve.point_of(index)?)))?;
            let count = value(curve.count).round();
            (point as f32 >= count).then(|| {
                let name = device_params(kind)[curve.count].name;
                IdleParam {
                    switch: curve.count,
                    reason: format!(
                        "The curve has no point {0}. Set `{name}` to {0} or more to add it.",
                        point + 1
                    ),
                }
            })
        }
        _ => None,
    }
}
