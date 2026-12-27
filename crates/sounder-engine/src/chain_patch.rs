//! A Sounder Patch as the instrument of a rack chain, in the render graph.
//!
//! The rack asks each chain instrument for single frames and keeps them. A
//! patch only counts these frames: [`ChainPatch::render`] then renders them as
//! a block, before the devices of the chain. So it gives the same samples as
//! the patch on a track.

use std::sync::Arc;
use std::time::Instant;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::Instrument;
use sounder_model::{ChainInstrument, DeviceId};
use sounder_patch::PatchSynth;
use sounder_patch::probe::{ProbeKey, probes};
use sounder_patch::runtime::Extras;

use crate::devices::DeviceMeter;

/// The part of a rack chain that a Sounder Patch needs: its ID and its meter.
pub(crate) struct ChainPatch {
    /// The ID of the patch: automation, modulators and commands name it.
    pub id: DeviceId,
    meter: DeviceMeter,
}

impl ChainPatch {
    /// Make the part for a chain instrument, or `None` for another kind.
    pub(crate) fn of(model: &ChainInstrument) -> Option<Self> {
        let id = model.id.filter(|_| model.is_patch())?;
        Some(Self {
            id,
            meter: DeviceMeter::default(),
        })
    }

    /// Render the frames that `instrument` counted into `frames`.
    pub(crate) fn render(&mut self, instrument: &mut dyn Instrument, frames: &mut [(f32, f32)]) {
        let start = Instant::now();
        frames.fill((0.0, 0.0));
        instrument.render_block(frames);
        self.meter.peak = frames.iter().fold(self.meter.peak, |peak, frame| {
            peak.max(frame.0.abs()).max(frame.1.abs())
        });
        self.meter.nanos += start.elapsed().as_nanos() as u64;
    }

    /// Give the meter values and start a new meter interval.
    pub(crate) fn take_meter(&mut self) -> DeviceMeter {
        std::mem::take(&mut self.meter)
    }
}

/// Make the patch of a chain. `samples` are the samples of the track
/// instrument. Call this in the UI thread: it allocates.
pub(crate) fn instrument(
    model: &ChainInstrument,
    samples: &[Option<Arc<AudioBuffer>>],
    rate: f32,
) -> Box<dyn Instrument> {
    let extras = Extras {
        samples: std::array::from_fn(|slot| samples.get(model.patch_sample(slot)?)?.clone()),
        probes: model.id.map(|id| probes(ProbeKey::Device(id.0))),
    };
    let synth = |patch| PatchSynth::with_extras(patch, rate, &model.params, &extras);
    Box::new(match model.patch.as_deref() {
        Some(patch) => synth(patch),
        None => synth(&sounder_patch::factory::init_instrument()),
    })
}

/// The patch of an instrument: a Sounder Patch instrument.
pub(crate) fn patch_synth(instrument: &mut dyn Instrument) -> Option<&mut PatchSynth> {
    instrument.as_any_mut()?.downcast_mut::<PatchSynth>()
}
