//! The effects of Supernova after the voices: a chorus or flanger, and a delay.

use sounder_dsp::effects::{chorus, echo};
use sounder_dsp::silence::process_or_skip;
use sounder_dsp::{Chorus, Device, Echo};

use crate::{PARAM_COUNT, index};

/// The chorus and the delay. An effect with the mix 0 does not run.
pub(super) struct Effects {
    chorus: Chorus,
    delay: Echo,
}

impl Effects {
    /// Make the effects for a sample rate in Hz with the parameter `values`.
    pub(super) fn new(sample_rate: f32, values: &[f32; PARAM_COUNT]) -> Self {
        let mut chorus_params = sounder_dsp::param::defaults(&chorus::PARAMS);
        chorus_params[chorus::MIX] = 0.0;
        let mut delay_params = sounder_dsp::param::defaults(&echo::PARAMS);
        delay_params[echo::MIX] = 0.0;
        let mut effects = Self {
            chorus: Chorus::new(sample_rate, &chorus_params),
            delay: Echo::new(sample_rate, &delay_params),
        };
        for index in [
            index::CHORUS_TYPE,
            index::CHORUS_RATE,
            index::CHORUS_DEPTH,
            index::DELAY_SYNC,
            index::DELAY_TIME,
            index::DELAY_FEEDBACK,
        ] {
            effects.set(index, values[index]);
        }
        effects
    }

    /// Give the changed parameter `index` to the chorus or the delay.
    pub(super) fn set(&mut self, index: usize, value: f32) {
        match index {
            index::CHORUS_TYPE => {
                let flanger = value >= 0.5;
                self.chorus
                    .set_param(chorus::DELAY, if flanger { 0.005 } else { 0.012 });
                self.chorus
                    .set_param(chorus::FEEDBACK, if flanger { 0.6 } else { 0.0 });
            }
            index::CHORUS_RATE => self.chorus.set_param(chorus::RATE, value),
            index::CHORUS_DEPTH => self.chorus.set_param(chorus::DEPTH, value),
            index::CHORUS_MIX => self.chorus.set_param(chorus::MIX, value),
            index::DELAY_SYNC => self.delay.set_param(echo::SYNC, value),
            index::DELAY_TIME => self.delay.set_param(echo::TIME, value),
            index::DELAY_FEEDBACK => self.delay.set_param(echo::FEEDBACK, value),
            index::DELAY_MIX => self.delay.set_param(echo::MIX, value),
            _ => {}
        }
    }

    /// Set the tempo of the delay in BPM.
    pub(super) fn set_tempo(&mut self, tempo: f64) {
        self.delay.set_tempo(tempo);
    }

    /// Process a block of the voices. `values` are the parameter values.
    pub(super) fn process(
        &mut self,
        values: &[f32; PARAM_COUNT],
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let chorus_on = values[index::CHORUS_MIX] > 0.0;
        let delay_on = values[index::DELAY_MIX] > 0.0;
        for (l, r) in left.iter_mut().zip(right) {
            let mut out = (*l, *r);
            if chorus_on {
                out = self.chorus.process(out.0, out.1);
            }
            if delay_on {
                out = self.delay.process(out.0, out.1);
            }
            (*l, *r) = out;
        }
    }

    /// Process a block of silence: the effects play their tails.
    pub(super) fn process_silence(
        &mut self,
        values: &[f32; PARAM_COUNT],
        left: &mut [f32],
        right: &mut [f32],
    ) {
        left.fill(0.0);
        right.fill(0.0);
        if values[index::CHORUS_MIX] > 0.0 {
            process_or_skip(&mut self.chorus, left, right);
        }
        if values[index::DELAY_MIX] > 0.0 {
            process_or_skip(&mut self.delay, left, right);
        }
    }

    /// Stop the tails.
    pub(super) fn reset(&mut self) {
        self.chorus.reset();
        self.delay.reset();
    }
}
