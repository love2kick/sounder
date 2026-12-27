//! The skip of silence: silent tracks do nearly no work while the song plays.
//!
//! A device or an instrument without a voice and without a tail does not run
//! its frame loop: [`Device::skip_silence`](crate::Device::skip_silence) and
//! [`Instrument::skip_silence_frames`](crate::Instrument::skip_silence_frames)
//! move only the parts that run on (LFO phases, envelopes, ramps). The sound
//! is the same, bit for bit, as with the loop. [`set_skips`] turns the skip
//! off, so a test can compare both.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::Device;

/// Tells if the program skips silence.
static SKIPS: AtomicBool = AtomicBool::new(true);

/// The level below which a sample and a filter state count as silence
/// (-600 dB): it cannot change a sample of a sound. With flush-to-zero, some
/// filters never reach 0. They end in a cycle of the smallest numbers (1e-38).
const TINY: f32 = 1e-30;

/// Tell if a sample or a state is silence (below -600 dB).
#[inline]
pub fn is_silent(x: f32) -> bool {
    x.abs() < TINY
}

/// Tell if silent devices and instruments skip their frame loop.
pub fn skips() -> bool {
    SKIPS.load(Ordering::Relaxed)
}

/// Turn the skip of silence on or off for the whole process. It is on at the
/// start. Only tests and measurements turn it off: the sound is the same.
pub fn set_skips(on: bool) {
    SKIPS.store(on, Ordering::Relaxed);
}

/// Tell if all frames are silence. A sound ends the test at its first frame.
pub fn is_silence(frames: &[(f32, f32)]) -> bool {
    frames.iter().all(|f| is_silent(f.0) && is_silent(f.1))
}

/// Process a block of an effect in place, or skip it if the block is
/// silence and the effect has no tail. The result is the same.
pub fn process_or_skip(effect: &mut impl Device, left: &mut [f32], right: &mut [f32]) {
    let silent = skips() && left.iter().chain(right.iter()).all(|&x| is_silent(x));
    if !silent || !effect.skip_silence(left.len()) {
        effect.process_block(left, right);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{
        chorus, compressor, distortion, echo, eq, filter, glue, overdrive, redux, reverb,
        saturator, utility,
    };
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;
    const BLOCK: usize = 256;

    /// Run a burst, a long silence and a burst through two copies of a
    /// device: one skips the silence that it can. The samples must be the
    /// same, and the device must skip a part of the silence.
    fn check(name: &str, make: impl Fn() -> Box<dyn Device>) {
        sounder_core::denormal::flush_denormals();
        let (mut full, mut skipping) = (make(), make());
        let mut skipped = 0;
        let blocks = 48_000 * 12 / BLOCK;
        for block in 0..blocks {
            let sounds = block < 40 || block > blocks - 40;
            let mut a = [(0.0, 0.0); BLOCK];
            if sounds {
                for (n, frame) in a.iter_mut().enumerate() {
                    let x = ((block * BLOCK + n) as f32 * 0.031).sin();
                    *frame = (0.8 * x, 0.5 * x * x);
                }
            }
            if block == blocks / 2 {
                // A change in the silence.
                full.set_param(1, 0.4);
                skipping.set_param(1, 0.4);
            }
            let mut b = a;
            full.process_frames(&mut a);
            if is_silence(&b) && skipping.skip_silence(BLOCK) {
                skipped += 1;
            } else {
                skipping.process_frames(&mut b);
            }
            for (n, (a, b)) in a.iter().zip(&b).enumerate() {
                let same = |a: f32, b: f32| a == b || is_silent(a) && is_silent(b);
                assert!(
                    same(a.0, b.0) && same(a.1, b.1),
                    "{name}, block {block}, frame {n}: {a:?} {b:?}"
                );
            }
        }
        assert!(skipped > blocks / 3, "{name} skipped only {skipped} blocks");
    }

    #[test]
    fn a_skip_of_silence_keeps_the_samples_of_each_effect() {
        let with = |list: &[crate::ParamInfo], changes: &[(usize, f32)]| {
            let mut params = defaults(list);
            for (index, value) in changes {
                params[*index] = *value;
            }
            params
        };
        check("eq", || {
            Box::new(eq::Eq::new(RATE, &with(&eq::PARAMS, &[(1, 6.0)])))
        });
        check("saturator", || {
            Box::new(saturator::Saturator::new(
                RATE,
                &with(&saturator::PARAMS, &[(3, 0.5)]),
            ))
        });
        check("saturator with all functions", || {
            use saturator::{CURVE, DC_FILTER, FREE, PARAMS, POINT, TONE_AFTER, TONE_BEFORE};
            let changes = [
                (CURVE, FREE),
                (POINT + 1, -0.9),
                (TONE_BEFORE, 6.0),
                (TONE_AFTER, -6.0),
                (DC_FILTER, 1.0),
            ];
            Box::new(saturator::Saturator::new(RATE, &with(&PARAMS, &changes)))
        });
        check("overdrive", || {
            Box::new(overdrive::Overdrive::new(
                RATE,
                &with(&overdrive::PARAMS, &[]),
            ))
        });
        check("distortion", || {
            let changes = [
                (distortion::COUNT, 3.0),
                (distortion::MIX, 0.6),
                (distortion::OVERSAMPLING, 1.0),
                (distortion::BAND[1].kind, distortion::Kind::Slew.value()),
                (distortion::BAND[2].filter, 1.0),
                (distortion::BAND[2].bias, 0.5),
                (distortion::BAND[3].state, distortion::STATE_BYPASS),
            ];
            Box::new(distortion::Distortion::new(
                RATE,
                &with(&distortion::PARAMS, &changes),
            ))
        });
        check("distortion with all functions", || {
            let changes = [
                (distortion::COUNT, 2.0),
                (distortion::BAND[0].gate, -40.0),
                (distortion::BAND[0].gate_release, 1.0),
                (distortion::BAND[1].dynamics, 0.7),
                (distortion::BAND[1].width, 1.5),
                (distortion::BAND[2].feedback, 0.8),
                (distortion::BAND[2].dynamics, -0.5),
                (distortion::BAND[2].gate, -50.0),
                (distortion::BAND[2].gate_amount, -0.5),
            ];
            Box::new(distortion::Distortion::new(
                RATE,
                &with(&distortion::PARAMS, &changes),
            ))
        });
        check("utility", || {
            Box::new(utility::Utility::new(RATE, &with(&utility::PARAMS, &[])))
        });
        check("utility with its filters", || {
            use utility::{BASS_MONO, CHANNELS, DC_FILTER, PARAMS, Utility};
            let changes = [(CHANNELS, 3.0), (BASS_MONO, 1.0), (DC_FILTER, 1.0)];
            Box::new(Utility::new(RATE, &with(&PARAMS, &changes)))
        });
        check("filter", || {
            Box::new(filter::FilterEffect::new(RATE, &with(&filter::PARAMS, &[])))
        });
        for (name, kind) in [("steep filter", 0.0), ("comb filter", 4.0), ("vowels", 6.0)] {
            check(name, || {
                let changes = [
                    (filter::TYPE, kind),
                    (filter::SLOPE, 1.0),
                    (filter::DRIVE, 12.0),
                ];
                Box::new(filter::FilterEffect::new(
                    RATE,
                    &with(&filter::PARAMS, &changes),
                ))
            });
        }
        check("compressor", || {
            let changes = [
                (compressor::THRESHOLD, -30.0),
                (compressor::LOOKAHEAD, 0.004),
            ];
            Box::new(compressor::Compressor::new(
                RATE,
                &with(&compressor::PARAMS, &changes),
            ))
        });
        check("glue", || {
            Box::new(glue::Glue::new(RATE, &with(&glue::PARAMS, &[(0, -30.0)])))
        });
        check("compressor with all functions", || {
            let changes = [
                (compressor::THRESHOLD, -30.0),
                (compressor::DETECTOR, 1.0),
                (compressor::AUTO_RELEASE, 1.0),
                (compressor::LOW_CUT, 100.0),
                (compressor::HIGH_CUT, 5_000.0),
            ];
            Box::new(compressor::Compressor::new(
                RATE,
                &with(&compressor::PARAMS, &changes),
            ))
        });
        check("glue with all functions", || {
            let changes = [
                (glue::THRESHOLD, -30.0),
                (glue::DETECTOR, 1.0),
                (glue::LOW_CUT, 100.0),
                (glue::HIGH_CUT, 5_000.0),
            ];
            Box::new(glue::Glue::new(RATE, &with(&glue::PARAMS, &changes)))
        });
        check("redux", || {
            Box::new(redux::Redux::new(
                RATE,
                &with(&redux::PARAMS, &[(1, 9_000.0), (2, 0.7)]),
            ))
        });
        check("redux with all functions", || {
            use redux::{CUT_AFTER, CUT_BEFORE, DITHER, PARAMS, RATE as NEW_RATE};
            let changes = [
                (NEW_RATE, 9_000.0),
                (CUT_BEFORE, 3_000.0),
                (CUT_AFTER, 5_000.0),
                (DITHER, 1.0),
            ];
            Box::new(redux::Redux::new(RATE, &with(&PARAMS, &changes)))
        });
        check("chorus", || {
            Box::new(chorus::Chorus::new(
                RATE,
                &with(&chorus::PARAMS, &[(chorus::FEEDBACK, 0.4)]),
            ))
        });
        for kind in [reverb::Kind::Hall, reverb::Kind::Ambience] {
            check(kind.name(), || {
                let mut params = reverb::start_values();
                params[reverb::TYPE] = kind.value();
                params[reverb::DECAY] = 0.5;
                params[reverb::MODULATION] = 1.0;
                params[reverb::DUCKING] = 0.5;
                params[reverb::LOW_CUT] = 80.0;
                Box::new(reverb::Reverb::new(RATE, &params))
            });
        }
        check("echo", || {
            let changes = [(echo::SYNC, 0.0), (echo::TIME, 0.05), (echo::FEEDBACK, 0.2)];
            Box::new(echo::Echo::new(RATE, &with(&echo::PARAMS, &changes)))
        });
        for (name, function) in [
            ("echo with diffusion", (echo::DIFFUSION, 1.0)),
            ("reverse echo", (echo::REVERSE, 1.0)),
        ] {
            check(name, || {
                let changes = [
                    (echo::SYNC, 0.0),
                    (echo::TIME, 0.05),
                    (echo::RIGHT_TIME, 1.5),
                    (echo::FEEDBACK, 0.2),
                    (echo::DRIVE, 0.3),
                    (echo::MODULATION, 1.0),
                    (echo::DUCKING, 0.5),
                    function,
                ];
                Box::new(echo::Echo::new(RATE, &with(&echo::PARAMS, &changes)))
            });
        }
    }
}
