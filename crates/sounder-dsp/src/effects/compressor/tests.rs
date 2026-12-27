//! Tests of the compressor.

use super::*;
use crate::effects::testing::{clicks, noise, sine};
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn compressor(changes: &[(usize, f32)]) -> Compressor {
    let mut values = defaults(&PARAMS);
    for (index, value) in changes {
        values[*index] = *value;
    }
    Compressor::new(RATE, &values)
}

/// Run a constant level for one second. Give the last output.
fn settle(compressor: &mut Compressor, level: f32) -> f32 {
    let mut out = 0.0;
    for _ in 0..48_000 {
        out = compressor.process(level, level).0;
    }
    out
}

#[test]
fn quiet_signal_passes() {
    let mut c = compressor(&[(THRESHOLD, -20.0), (KNEE, 0.0)]);
    assert!((settle(&mut c, 0.01) - 0.01).abs() < 1e-6);
    assert_eq!(c.gain_reduction(), 0.0);
}

#[test]
fn loud_signal_follows_ratio() {
    // -6 dB in, threshold -18 dB, ratio 4: 12 dB over gives 3 dB over: -15 dB out.
    let mut c = compressor(&[(THRESHOLD, -18.0), (RATIO, 4.0), (KNEE, 0.0)]);
    let out = settle(&mut c, db_to_gain(-6.0));
    assert!((20.0 * out.log10() + 15.0).abs() < 0.1, "{out}");
}

#[test]
fn soft_knee_is_continuous() {
    let c = compressor(&[(THRESHOLD, -20.0), (KNEE, 6.0)]);
    let below = c.target_reduction(-23.0 - 1e-3);
    let edge = c.target_reduction(-23.0);
    assert!((below - edge).abs() < 1e-3);
    assert!(c.target_reduction(-20.0) < 0.0);
}

#[test]
fn lookahead_is_latency() {
    let mut c = compressor(&[(LOOKAHEAD, 0.005), (THRESHOLD, 0.0)]);
    assert_eq!(c.latency(), 240);
    assert_eq!(latency(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.005], RATE), 240);
    let out: Vec<f32> = (0..241).map(|_| c.process(0.1, 0.1).0).collect();
    assert_eq!(out[239], 0.0);
    assert!((out[240] - 0.1).abs() < 1e-6);
    // A change of the lookahead does nothing in the running device.
    c.set_param(LOOKAHEAD, 0.0);
    assert_eq!(c.latency(), 240);
}

/// The compressor of format 39 and older (8 parameters), for the comparison of the bits.
struct Old {
    ramps: Ramps<8>,
    reduction: f32,
    attack: f32,
    release: f32,
    lookahead: DelayLine,
}

impl Old {
    fn new(params: &[f32]) -> Self {
        let ramps = Ramps::new(&OLD_PARAMS, params, RATE);
        let time = |index| (-1.0 / (ramps.target(index) * RATE)).exp();
        Self {
            reduction: 0.0,
            attack: time(ATTACK),
            release: time(RELEASE),
            lookahead: DelayLine::new(latency(params, RATE) as usize),
            ramps,
        }
    }

    fn process(&mut self, input: (f32, f32), side: (f32, f32)) -> (f32, f32) {
        self.ramps.advance();
        let level = level_db(side.0.abs().max(side.1.abs()));
        let (over, knee) = (level - self.ramps.get(THRESHOLD), self.ramps.get(KNEE));
        let slope = 1.0 / self.ramps.get(RATIO) - 1.0;
        let target = if 2.0 * over <= -knee {
            0.0
        } else if knee > 0.0 && 2.0 * over.abs() <= knee {
            slope * (over + knee / 2.0).powi(2) / (2.0 * knee)
        } else {
            slope * over
        };
        let time = if target < self.reduction {
            self.attack
        } else {
            self.release
        };
        self.reduction = target + time * (self.reduction - target);
        let dry = self.lookahead.process(input.0, input.1);
        let gain = db_to_gain(self.reduction + self.ramps.get(MAKEUP));
        mix(dry, (dry.0 * gain, dry.1 * gain), self.ramps.get(MIX))
    }
}

/// An old project (8 values) and all neutral values give the samples of the
/// old compressor, also with moving parameters, with an external side-chain
/// and while a panel shows the levels.
#[test]
fn neutral_values_keep_the_bits_of_the_old_compressor() {
    let old_values = [-30.0, 6.0, 0.003, 0.08, 5.0, 3.0, 0.002, 0.7];
    let mut all_values = old_values.to_vec();
    all_values.extend(&defaults(&PARAMS)[OLD_COUNT..]);
    let (input, other) = (noise(48_000, 0.8), noise(48_001, 0.5));
    for (values, traced, external) in [
        (&old_values[..], false, false),
        (&all_values, false, true),
        (&all_values, true, false),
        (&old_values, true, true),
    ] {
        let mut old = Old::new(&old_values);
        let mut new = Compressor::new(RATE, values);
        new.set_traced(traced);
        for (n, part) in input.chunks(100).enumerate() {
            let change = match n % 40 {
                7 => Some((THRESHOLD, -12.0)),
                20 => Some((RATIO, 2.0)),
                21 => Some((KNEE, 0.0)),
                33 => Some((THRESHOLD, -40.0)),
                _ => None,
            };
            if let Some((index, value)) = change {
                old.ramps.set(index, value);
                new.set_param(index, value);
            }
            let side = if external {
                &other[n * 100 + 1..]
            } else {
                part
            };
            let wanted: Vec<_> = part
                .iter()
                .zip(side)
                .map(|(x, s)| old.process(*x, *s))
                .collect();
            let mut got = part.to_vec();
            if external {
                for (frame, side) in got.iter_mut().zip(side) {
                    new.set_sidechain(side.0, side.1);
                    *frame = new.process(frame.0, frame.1);
                }
            } else {
                new.process_frames(&mut got);
            }
            assert!(
                got == wanted,
                "part {n}, traced {traced}, external {external}"
            );
        }
        assert_eq!(new.take_trace(1.0).is_some(), traced);
    }
}

/// With the filter a loud bass does not push the sound down, also not a
/// bass on the external side-chain.
#[test]
fn the_side_chain_filter_acts_on_the_detector_only() {
    let bass = sine(50.0, 0.9, 48_000);
    let settled = |changes: &[(usize, f32)], external: bool| {
        let mut c = compressor(changes);
        let mut frames = bass.clone();
        if external {
            for (frame, side) in frames.iter_mut().zip(&bass) {
                c.set_sidechain(side.0, side.1);
                *frame = c.process(0.1, 0.1);
            }
        } else {
            c.process_frames(&mut frames);
        }
        (c.gain_reduction(), frames)
    };
    for external in [false, true] {
        assert!(settled(&[(THRESHOLD, -20.0)], external).0 < -8.0);
        let (reduction, frames) = settled(&[(THRESHOLD, -20.0), (LOW_CUT, 500.0)], external);
        assert_eq!(reduction, 0.0);
        let wanted = if external {
            vec![(0.1, 0.1); 48_000]
        } else {
            bass.clone()
        };
        assert!(frames == wanted, "the filter changed the sound itself");
        assert!(settled(&[(THRESHOLD, -20.0), (HIGH_CUT, 500.0)], external).0 < -8.0);
    }
}

/// The auto release holds after a long loud part and lets go fast after a short one.
#[test]
fn the_auto_release_is_slower_after_a_long_loud_part() {
    let after = |auto: f32, loud: usize| {
        let mut c = compressor(&[(THRESHOLD, -30.0), (RELEASE, 0.1), (AUTO_RELEASE, auto)]);
        c.process_frames(&mut vec![(1.0, 1.0); loud]);
        c.process_frames(&mut vec![(0.0, 0.0); 14_400]);
        c.gain_reduction()
    };
    let (short, long) = (after(1.0, 480), after(1.0, 96_000));
    assert!(long < -10.0 && short > -2.0, "{short} {long}");
    // Without it the length of the loud part has no effect.
    assert!((after(0.0, 4_800) - after(0.0, 96_000)).abs() < 0.2);
}

/// The new switches have no click: the output moves on from its value.
#[test]
fn the_switches_have_no_click() {
    for (index, on, off) in [
        (AUTO_RELEASE, 1.0, 0.0),
        (DETECTOR, 1.0, 0.0),
        (LISTEN, 1.0, 0.0),
    ] {
        let mut c = compressor(&[(THRESHOLD, -30.0), (LOW_CUT, 60.0), (AUTO_RELEASE, 0.0)]);
        let mut frames = sine(100.0, 0.5, 96_000);
        for (n, part) in frames.chunks_mut(512).enumerate() {
            if n > 60 && n % 10 == 0 {
                c.set_param(index, if n % 20 == 0 { on } else { off });
            }
            c.process_frames(part);
        }
        let click = clicks(&frames[30_000..]);
        assert!(click < 3e-3, "parameter {index}: {click}");
    }
}

/// Listen gives the side-chain after the filter, and new values of the project end it.
#[test]
fn listen_gives_the_filtered_side_chain_until_new_values_come() {
    let bass = sine(50.0, 0.9, 48_000);
    let mut c = compressor(&[(LOW_CUT, 500.0), (MAKEUP, 12.0)]);
    let last_peak = |c: &mut Compressor| {
        let mut frames = bass.clone();
        c.process_frames(&mut frames);
        (frames[24_000..].iter()).fold(0.0, |peak: f32, frame| peak.max(frame.0.abs()))
    };
    let full = last_peak(&mut c);
    c.set_param(LISTEN, 1.0);
    // 50 Hz is 40 dB under the cut at 500 Hz.
    let heard = last_peak(&mut c);
    assert!((heard - 0.009).abs() < 0.002, "{heard}");
    let mut values = defaults(&PARAMS);
    (values[LOW_CUT], values[MAKEUP]) = (500.0, 12.0);
    values.push(1.0);
    c.set_params(&values);
    assert_eq!(last_peak(&mut c), heard);
    c.set_params(&values[..COUNT]);
    assert!((last_peak(&mut c) - full).abs() < 1e-3);
}

#[test]
fn a_silent_compressor_comes_to_rest() {
    let mut c = compressor(&[
        (AUTO_RELEASE, 1.0),
        (DETECTOR, 1.0),
        (LOW_CUT, 100.0),
        (RELEASE, 0.05),
    ]);
    settle(&mut c, 1.0);
    assert!(!c.at_rest());
    let mut frames = 0;
    while !c.at_rest() {
        c.process(0.0, 0.0);
        frames += 1;
        assert!(frames < 480_000);
    }
    assert!(c.skip_silence(48_000));
}
