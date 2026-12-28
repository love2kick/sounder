//! The sound of a band: the curve, the DC blocker and the filter of each channel.

use sounder_core::level::db_to_gain;

use super::Changes;
use super::curve::{Curve, Kind};
use super::fourfold::Fourfold;
use super::params::{BandParams, FilterKind, PARAM_COUNT};
use crate::effects::{OnePole, Ramps};
use crate::filter::{Svf, SvfCoefficients};
use crate::oversample::{BlockOversampler2x, FrameDelay, PART, Quarters};
use crate::smoothed::Glide;

/// The parts of a band that a fade must change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Voicing {
    pub(super) kind: Kind,
    pub(super) filter: FilterKind,
}

/// The state of one channel of a band.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Chain {
    oversampler: BlockOversampler2x,
    /// The samples that only the oversampling 4x has. They are old while it is off.
    pub(super) quarters: Quarters,
    /// The last output of a curve with a slew limit.
    slewed: f32,
    pub(super) dc: OnePole,
    filter: Svf,
    /// The delay of a clean band whose input is not the one of the dry path.
    pub(super) clean: FrameDelay,
}

impl Chain {
    pub(super) fn is_clear(&self, fourfold: &Fourfold) -> bool {
        self.oversampler.is_clear()
            && (!fourfold.is_on() || self.quarters.is_clear())
            && crate::silence::is_silent(self.slewed)
            && self.dc.is_clear()
            && self.filter.is_clear()
            && self.clean.is_clear()
    }

    /// Run the curve on a part. During a change of the curve both curves run.
    #[inline(never)]
    fn distort(&mut self, tone: &Tone, start: usize, part: &mut [f32]) {
        let slewed = &mut self.slewed;
        if tone.fourfold.is_on() {
            let quarters = (&mut self.quarters, &tone.fourfold.taps);
            let share = tone.fourfold.share.values(start);
            (self.oversampler).process_4x(quarters, part, share, |samples| {
                tone.bend(slewed, start, samples);
            });
        } else {
            self.oversampler.process(part, |first, second| {
                tone.bend(slewed, start, [first, second]);
            });
        }
        for x in part {
            *x = self.dc.high(*x, tone.dc);
        }
    }

    pub(super) fn filter(&mut self, tone: &Tone, part: &mut [f32]) {
        let c = &tone.filter;
        match tone.running.filter {
            FilterKind::Off => {}
            FilterKind::LowPass => {
                part.iter_mut()
                    .for_each(|x| *x = self.filter.process_with(*x, c).low);
            }
            FilterKind::HighPass => {
                part.iter_mut()
                    .for_each(|x| *x = self.filter.process_with(*x, c).high);
            }
            FilterKind::BandPass => {
                part.iter_mut()
                    .for_each(|x| *x = self.filter.process_with(*x, c).band * c.k);
            }
        }
    }
}

/// The values of the sound of a band, the same for both channels.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tone {
    pub(super) running: Voicing,
    /// The curve at the start and at the end of the part.
    pub(super) curves: [Curve; 2],
    pub(super) slew: Option<f32>,
    pub(super) drive: Glide,
    /// The gain that keeps the level.
    pub(super) compensation: Glide,
    pub(super) filter: SvfCoefficients,
    pub(super) dc: f32,
    /// The part of the distorted signal: under 1 during a change of the type.
    pub(super) voiced: Glide,
    /// The state of the oversampling 4x.
    pub(super) fourfold: Fourfold,
}

impl Tone {
    /// Set the values for the end of the next part. `starts` tells that the
    /// chain starts now: the values have no line from the old ones.
    pub(super) fn plan(
        &mut self,
        ramps: &Ramps<PARAM_COUNT>,
        index: BandParams,
        (changed, starts): (Changes, bool),
        rate: f32,
    ) {
        let moved = |list: &[usize]| starts || list.iter().any(|n| changed & 1 << n != 0);
        if moved(&[index.drive, index.shape, index.bias]) {
            let drive = db_to_gain(ramps.get(index.drive));
            let (shape, bias) = (ramps.get(index.shape), ramps.get(index.bias));
            let curve = Curve::new(self.running.kind, shape, bias);
            self.curves[1] = curve;
            self.slew = curve.slew(rate);
            self.drive.to = drive;
            self.compensation.to = curve.compensation(drive);
            if starts {
                self.curves[0] = curve;
                self.drive.settle();
                self.compensation.settle();
            }
        }
        if moved(&[index.cutoff, index.resonance]) {
            let damping = 1.0 / ramps.get(index.resonance);
            self.filter = SvfCoefficients::new(ramps.get(index.cutoff), damping, rate);
        }
    }

    /// Change the samples of a part in place, `start` frames after the start of
    /// the lines. `samples` has the `N` samples of each frame in the order of the time.
    #[inline(always)]
    fn bend<const N: usize>(&self, slewed: &mut f32, start: usize, mut samples: [&mut [f32]; N]) {
        let [old, new] = self.curves;
        if old == new {
            for samples in &mut samples {
                new.map(samples);
            }
        } else {
            let place = Glide { from: 0.0, to: 1.0 }.values(start);
            for samples in &mut samples {
                let mut before = [0.0; PART];
                let before = &mut before[..samples.len()];
                before.copy_from_slice(samples);
                old.map(before);
                new.map(samples);
                for (frame, (y, before)) in samples.iter_mut().zip(before).enumerate() {
                    *y = *before + (*y - *before) * place(frame);
                }
            }
        }
        if let Some(step) = self.slew {
            // The step is for two samples in each frame.
            let step = step * (2.0 / N as f32);
            for frame in 0..samples[0].len() {
                for samples in &mut samples {
                    let y = &mut samples[frame];
                    *slewed += (*y - *slewed).clamp(-step, step);
                    *y = *slewed;
                }
            }
        }
    }

    /// Process a part of one channel. `wet` has the delayed band input at the
    /// start and the distorted signal at the end.
    pub(super) fn process(&self, chain: &mut Chain, input: &[f32], start: usize, wet: &mut [f32]) {
        let mut buffer = [0.0; PART];
        let dry = &mut buffer[..wet.len()];
        dry.copy_from_slice(wet);
        if self.running.kind != Kind::Clean {
            self.distort(chain, input, start, wet);
        }
        chain.filter(self, wet);
        self.fade(start, wet, dry);
    }

    /// Run the curve with its drive on a part of one channel, or delay it for a clean band.
    pub(super) fn distort(&self, chain: &mut Chain, input: &[f32], start: usize, out: &mut [f32]) {
        if self.running.kind == Kind::Clean {
            chain.clean.process(input, out);
        } else {
            out.copy_from_slice(input);
            self.drive.apply(start, out);
            chain.distort(self, start, out);
            self.compensation.apply(start, out);
        }
    }

    /// Fade between the band input and the distorted signal in `wet`.
    pub(super) fn fade(&self, start: usize, wet: &mut [f32], dry: &[f32]) {
        if self.voiced.from != 1.0 || self.voiced.to != 1.0 {
            let value = self.voiced.values(start);
            for (frame, (y, dry)) in wet.iter_mut().zip(dry).enumerate() {
                *y = *dry + (*y - *dry) * value(frame);
            }
        }
    }
}
