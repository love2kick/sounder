//! Tests of the gate.

use super::*;
use crate::effects::testing::{clicks, noise, sine};
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn gate() -> Gate {
    gate_with(&[])
}

fn gate_with(changes: &[(usize, f32)]) -> Gate {
    let mut values = defaults(&PARAMS);
    for (index, value) in changes {
        values[*index] = *value;
    }
    Gate::new(RATE, &values)
}

fn run(gate: &mut Gate, level: f32, frames: usize) -> f32 {
    let mut out = 0.0;
    for _ in 0..frames {
        out = gate.process(level, level).0;
    }
    out
}

#[test]
fn quiet_signal_is_closed_and_loud_signal_opens() {
    let mut g = gate();
    assert!(run(&mut g, 0.001, 4800).abs() < 0.001 * 0.01);
    let loud = run(&mut g, 0.5, 4800);
    assert!((loud - 0.5).abs() < 1e-3, "{loud}");
}

#[test]
fn gate_closes_after_hold_and_release() {
    let mut g = gate();
    run(&mut g, 0.5, 4800);
    // Inside the hold time (20 ms = 960 frames) the gate stays open.
    let held = run(&mut g, 0.001, 480);
    assert!((held - 0.001).abs() < 1e-5, "{held}");
    let closed = run(&mut g, 0.001, 48_000);
    assert!(closed.abs() < 1e-6, "{closed}");
    assert!(g.gain_reduction() < -60.0);
}

#[test]
fn sidechain_controls_the_gate() {
    let mut g = gate();
    let mut out = 0.0;
    for _ in 0..4800 {
        g.set_sidechain(0.5, 0.5);
        out = g.process(0.001, 0.001).0;
    }
    assert!((out - 0.001).abs() < 1e-5, "{out}");
}

/// The gate of format 41 and older (6 parameters), for the comparison of the bits.
struct Old {
    ramps: Ramps<COUNT>,
    open: bool,
    hold_left: u32,
    gain: f32,
}

impl Old {
    fn new(params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, RATE);
        Self {
            gain: db_to_gain(ramps.get(RANGE)),
            ramps,
            open: false,
            hold_left: 0,
        }
    }

    fn process(&mut self, input: (f32, f32), side: (f32, f32)) -> (f32, f32) {
        self.ramps.advance();
        let level = 20.0 * side.0.abs().max(side.1.abs()).log10();
        let threshold = self.ramps.get(THRESHOLD);
        if level >= threshold {
            self.open = true;
            self.hold_left = (self.ramps.get(HOLD) * RATE) as u32;
        } else if level < threshold - self.ramps.get(RETURN) {
            if self.hold_left > 0 {
                self.hold_left -= 1;
            } else {
                self.open = false;
            }
        }
        let (target, time) = if self.open {
            (1.0, self.ramps.target(ATTACK))
        } else {
            (
                db_to_gain(self.ramps.get(RANGE)),
                self.ramps.target(RELEASE),
            )
        };
        self.gain = target + (-1.0 / (time * RATE)).exp() * (self.gain - target);
        (input.0 * self.gain, input.1 * self.gain)
    }
}

/// Noise whose level goes up and down, with silence between the parts.
fn pulses() -> Vec<(f32, f32)> {
    let mut frames = noise(96_000, 0.8);
    for (n, frame) in frames.iter_mut().enumerate() {
        let level = [1.0, 0.03, 0.004, 0.0][n / 3_000 % 4];
        *frame = (frame.0 * level, frame.1 * level);
    }
    frames
}

/// An old project (6 values) and all neutral values give the samples of the old
/// gate, also with moving parameters, with an external side-chain and while a
/// panel shows the levels.
#[test]
fn neutral_values_keep_the_bits_of_the_old_gate() {
    let old_values = [-30.0, 4.0, -50.0, 0.002, 0.01, 0.04];
    let all_values = [&old_values[..], &defaults(&PARAMS)[LOW_CUT..]].concat();
    let input = pulses();
    for (values, traced, external) in [
        (&old_values[..], false, false),
        (&all_values, false, true),
        (&all_values, true, false),
        (&old_values, true, true),
    ] {
        let mut old = Old::new(&old_values);
        let mut new = Gate::new(RATE, values).keep_hold(true);
        new.set_traced(traced);
        for (n, part) in input.chunks(100).enumerate() {
            let change = match n % 40 {
                7 => Some((THRESHOLD, -45.0)),
                15 => Some((RANGE, -10.0)),
                20 => Some((RETURN, 0.0)),
                26 => Some((RELEASE, 0.3)),
                33 => Some((THRESHOLD, -20.0)),
                37 => Some((RANGE, -70.0)),
                _ => None,
            };
            if let Some((index, value)) = change {
                old.ramps.set(index, value);
                new.set_param(index, value);
            }
            let mut got = part.to_vec();
            let mut wanted = part.to_vec();
            if external {
                let sides = input[n * 100..].iter().rev();
                for ((got, wanted), side) in got.iter_mut().zip(&mut wanted).zip(sides) {
                    new.set_sidechain(side.0, side.1);
                    *got = new.process(got.0, got.1);
                    *wanted = old.process(*wanted, *side);
                }
            } else {
                new.process_frames(&mut got);
                for frame in &mut wanted {
                    *frame = old.process(*frame, *frame);
                }
            }
            assert!(
                got == wanted,
                "part {n}, traced {traced}, external {external}"
            );
        }
        assert_eq!(new.take_trace(1.0).is_some(), traced);
    }
}

/// The gate for a snare does not open for a loud kick, also not for one on
/// the external side-chain, and the open gate does not change the sound.
#[test]
fn the_side_chain_filter_acts_on_the_detector_only() {
    let settled = |cut: Option<(usize, f32)>, hz: f32, external: bool| {
        let mut g = gate_with(cut.as_slice());
        let mut frames = sine(hz, 0.3, 48_000);
        if external {
            for frame in &mut frames {
                g.set_sidechain(frame.0, frame.1);
                *frame = g.process(0.1, 0.1);
            }
        } else {
            g.process_frames(&mut frames);
        }
        (g.open, frames)
    };
    for external in [false, true] {
        for (cut, hz, opens) in [
            (None, 50.0, true),
            (Some((LOW_CUT, 1_000.0)), 50.0, false),
            (Some((LOW_CUT, 1_000.0)), 4_000.0, true),
            (Some((HIGH_CUT, 300.0)), 50.0, true),
            (Some((HIGH_CUT, 300.0)), 6_000.0, false),
        ] {
            let (is_open, frames) = settled(cut, hz, external);
            assert_eq!(is_open, opens, "{cut:?} {hz} Hz, external {external}");
            if opens && !external {
                let input = sine(hz, 0.3, 48_000);
                let pairs = frames[24_000..].iter().zip(&input[24_000..]);
                assert!(pairs.into_iter().all(|(a, b)| (a.0 - b.0).abs() < 1e-5));
            }
        }
    }
}

/// The trace has the state of each time: also a short opening in a long point.
#[test]
fn the_trace_tells_when_the_gate_is_open_holds_and_closes() {
    let mut g = gate();
    g.set_traced(true);
    let mut point = |level: f32, frames: usize| {
        run(&mut g, level, frames);
        g.take_trace(1.0).unwrap()
    };
    let quiet = point(0.001, 480);
    assert_eq!(quiet.gate, GateState::Closed);
    assert!((quiet.level + 60.0).abs() < 0.01 && quiet.reduction < -79.0);
    assert_eq!(point(0.5, 480).gate, GateState::Open);
    // -41 dB is between the threshold and the closing level (-43 dB).
    assert_eq!(point(db_to_gain(-41.0), 9_600).gate, GateState::Open);
    // The first point still has the open state of the frame before it.
    point(0.001, 100);
    assert_eq!(point(0.001, 480).gate, GateState::Hold);
    point(0.001, 960);
    let closed = point(0.001, 480);
    assert_eq!(closed.gate, GateState::Closed);
    assert!(closed.reduction < -1.0, "{closed:?}");
    g.process(0.5, 0.5);
    run(&mut g, 0.0, 2_000);
    assert_eq!(g.take_trace(1.0).unwrap().gate, GateState::Open);
}

/// Listen gives the side-chain after the filter without a click, and new values
/// of the project end it.
#[test]
fn listen_gives_the_filtered_side_chain_until_new_values_come() {
    let mut g = gate_with(&[(LOW_CUT, 500.0), (THRESHOLD, -20.0)]);
    let peak = |g: &mut Gate| {
        let mut frames = sine(50.0, 0.9, 48_000);
        g.process_frames(&mut frames);
        (frames[24_000..].iter()).fold(0.0, |peak: f32, frame| peak.max(frame.0.abs()))
    };
    // 50 Hz is 40 dB under the cut at 500 Hz: the gate stays closed.
    assert!(peak(&mut g) < 1e-3);
    g.set_param(LISTEN, 1.0);
    let heard = peak(&mut g);
    assert!((heard - 0.009).abs() < 0.002, "{heard}");
    let mut values = defaults(&PARAMS);
    (values[LOW_CUT], values[THRESHOLD]) = (500.0, -20.0);
    values.push(1.0);
    g.set_params(&values);
    assert_eq!(peak(&mut g), heard);
    g.set_params(&values[..COUNT]);
    assert!(peak(&mut g) < 1e-3);

    let mut g = gate_with(&[(LOW_CUT, 60.0)]);
    let mut frames = sine(100.0, 0.5, 96_000);
    for (n, part) in frames.chunks_mut(512).enumerate() {
        if n > 60 && n % 10 == 0 {
            g.set_param(LISTEN, if n % 20 == 0 { 1.0 } else { 0.0 });
        }
        g.process_frames(part);
    }
    let click = clicks(&frames[30_000..]);
    assert!(click < 3e-3, "{click}");
}

/// A slow calculation of the text of the guide, in 64 bits: Butterworth cuts, the peak, the two
/// levels, a hold time that each peak over the closing level starts again, and the two times.
/// Gives the output, the part of the time in which the gate is open, and how often it opens.
fn reference(input: &[(f32, f32)], values: &[f32]) -> (Vec<(f64, f64)>, f64, usize) {
    let rate = f64::from(RATE);
    let value = |index: usize| f64::from(values[index]);
    let coefficient = |index: usize| (-1.0 / (value(index) * rate)).exp();
    // A cut of the second order from its bilinear transform, for one side.
    let cut = |input: Vec<f64>, hz: f64, is_low: bool| -> Vec<f64> {
        if hz == 20.0 || hz == 20_000.0 {
            return input;
        }
        let k = (std::f64::consts::PI * hz / rate).tan();
        let scale = 1.0 / (1.0 + std::f64::consts::SQRT_2 * k + k * k);
        let [b0, b1] = if is_low {
            [scale, -2.0 * scale]
        } else {
            [k * k * scale, 2.0 * k * k * scale]
        };
        let a1 = 2.0 * (k * k - 1.0) * scale;
        let a2 = (1.0 - std::f64::consts::SQRT_2 * k + k * k) * scale;
        let (mut x, mut y) = ([0.0; 2], [0.0; 2]);
        let filter = |now: f64| {
            let out = b0 * (now + x[1]) + b1 * x[0] - a1 * y[0] - a2 * y[1];
            (x, y) = ([now, x[0]], [out, y[0]]);
            out
        };
        input.into_iter().map(filter).collect()
    };
    let side = |side: Vec<f64>| cut(cut(side, value(LOW_CUT), true), value(HIGH_CUT), false);
    let left = side(input.iter().map(|frame| f64::from(frame.0)).collect());
    let right = side(input.iter().map(|frame| f64::from(frame.1)).collect());
    let gain_of = |db: f64| 10.0_f64.powf(db / 20.0);
    let opens_at = gain_of(value(THRESHOLD));
    let closes_at = gain_of(value(THRESHOLD) - value(RETURN));
    let closed = gain_of(value(RANGE));
    let hold = (value(HOLD) * rate) as usize;
    let (mut is_open, mut under, mut gain) = (false, 0, closed);
    let (mut open_frames, mut openings) = (0, 0);
    let mut out = Vec::with_capacity(input.len());
    for (n, frame) in input.iter().enumerate() {
        let peak = left[n].abs().max(right[n].abs());
        under = if peak >= closes_at { 0 } else { under + 1 };
        let was_open = is_open;
        is_open = peak >= opens_at || is_open && under <= hold;
        openings += usize::from(is_open && !was_open);
        open_frames += usize::from(is_open);
        let (target, index) = if is_open {
            (1.0, ATTACK)
        } else {
            (closed, RELEASE)
        };
        gain = target + coefficient(index) * (gain - target);
        out.push((f64::from(frame.0) * gain, f64::from(frame.1) * gain));
    }
    (out, open_frames as f64 / input.len() as f64, openings)
}

/// Notes of three pitches that fade out, with quiet noise between them.
fn notes() -> Vec<(f32, f32)> {
    let mut frames = noise(192_000, 0.002);
    for (n, frame) in frames.iter_mut().enumerate() {
        let time = (n % 24_000) as f32 / RATE;
        let hz = [55.0, 220.0, 1_760.0][n / 24_000 % 3];
        let tone = 0.8 * (-16.0 * time).exp() * (std::f32::consts::TAU * hz * time).sin();
        *frame = (frame.0 + tone, frame.1 + 0.5 * tone);
    }
    frames
}

/// The gate gives the samples of the slow calculation for each part: levels, hysteresis, hold,
/// attack, release and both cuts.
#[test]
fn the_gate_is_equal_to_a_slow_calculation() {
    let input = notes();
    for changes in [
        &[][..],
        &[(THRESHOLD, -20.0), (RETURN, 12.0), (HOLD, 0.005)],
        &[(THRESHOLD, -30.0), (RETURN, 0.0), (HOLD, 0.001)],
        &[(ATTACK, 0.03), (RELEASE, 0.4), (RANGE, -12.0)],
        &[(HIGH_CUT, 200.0), (THRESHOLD, -18.0), (RETURN, 6.0)],
        &[(LOW_CUT, 2_000.0), (HIGH_CUT, 9_000.0), (HOLD, 0.05)],
    ] {
        let mut values = defaults(&PARAMS);
        for (index, value) in changes {
            values[*index] = *value;
        }
        let mut got = input.clone();
        gate_with(changes).process_frames(&mut got);
        let (wanted, open, openings) = reference(&input, &values);
        assert!(open > 0.05 && open < 0.95 && openings > 1, "{changes:?}");
        let error = |error: f64, (got, wanted): (&(f32, f32), &(f64, f64))| {
            let left = (f64::from(got.0) - wanted.0).abs();
            error.max(left).max((f64::from(got.1) - wanted.1).abs())
        };
        let error = got.iter().zip(&wanted).fold(0.0, error);
        assert!(error < 2e-3, "{changes:?}: {error}");
    }
}

/// A sound between the threshold and the closing level keeps the gate open, for each pitch. The
/// gate of an older project closes there: the waves use up its hold time.
#[test]
fn a_sound_over_the_closing_level_keeps_the_gate_open() {
    for hz in [50.0, 440.0, 5_000.0] {
        for (db, is_old, stays) in [
            (-42.0, false, true),
            (-44.0, false, false),
            (-42.0, true, false),
        ] {
            let mut g = gate().keep_hold(is_old);
            g.process_frames(&mut sine(hz, 0.5, 4_800));
            assert!(g.open);
            g.process_frames(&mut sine(hz, db_to_gain(db), 48_000));
            assert_eq!(g.open, stays, "{hz} Hz at {db} dB, old {is_old}");
        }
    }
}

/// The trace has the level of the side-chain before and after the filter, so the window can tell
/// that the filter keeps the gate closed.
#[test]
fn the_trace_has_the_level_before_the_filter() {
    let mut g = gate_with(&[(HIGH_CUT, 200.0)]);
    let mut tone = sine(3_200.0, 0.5, 19_200);
    let (start, rest) = tone.split_at_mut(9_600);
    g.process_frames(start);
    // The start of the tone has a click with low sound.
    g.set_traced(true);
    g.process_frames(rest);
    let point = g.take_trace(0.2).unwrap();
    assert!((point.output + 6.02).abs() < 0.1, "{point:?}");
    // 4 octaves over a cut of 12 dB for each octave.
    assert!((point.level + 54.0).abs() < 3.0, "{point:?}");
    for _ in 0..100 {
        g.set_sidechain(0.1, 0.0);
        g.process(0.5, 0.5);
    }
    assert!((g.take_trace(0.1).unwrap().output + 20.0).abs() < 0.1);
}
