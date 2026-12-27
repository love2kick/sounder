//! The velocity effect: gives each note a velocity from a curve, in a range, with a random part.

use sounder_core::midi::MidiEvent;
use sounder_dsp::{ParamInfo, Unit};
use sounder_model::Random;

use super::values::param;
use crate::midi::NoteBuffer;

/// The index of the output for the lowest value of the curve.
pub const LOW: usize = 0;
/// The index of the output for the highest value of the curve.
pub const HIGH: usize = 1;
/// The index of the largest random change up or down.
pub const RANDOM: usize = 2;
/// The index of the first point of the curve. The others follow.
pub const CURVE: usize = 3;

/// The number of points of the curve, at equal distances from the lowest to the highest input.
pub const POINTS: usize = 9;

const fn point(name: &'static str, n: u8) -> ParamInfo {
    let value = n as f32 / (POINTS - 1) as f32;
    ParamInfo::linear(name, 0.0, 1.0, value, Unit::Percent).in_group("Curve")
}

/// The parameters. The first three are the ones of older projects. The curve starts as a line
/// that changes nothing.
pub static PARAMS: [ParamInfo; CURVE + POINTS] = [
    ParamInfo::linear("Out low", 1.0, 127.0, 1.0, Unit::Integer),
    ParamInfo::linear("Out high", 1.0, 127.0, 127.0, Unit::Integer),
    ParamInfo::linear("Random", 0.0, 64.0, 0.0, Unit::Integer),
    point("Curve at 0 %", 0),
    point("Curve at 12.5 %", 1),
    point("Curve at 25 %", 2),
    point("Curve at 37.5 %", 3),
    point("Curve at 50 %", 4),
    point("Curve at 62.5 %", 5),
    point("Curve at 75 %", 6),
    point("Curve at 87.5 %", 7),
    point("Curve at 100 %", 8),
];

/// Give the value of the curve at a part of the input from 0 to 1. The line of the defaults
/// gives `part` itself, to the last bit.
fn curve(values: &[f32], part: f32) -> f32 {
    let place = part * (POINTS - 1) as f32;
    let n = (place as usize).min(POINTS - 2);
    let value = |n: usize| param(values, &PARAMS, CURVE + n);
    let (from, to) = (value(n), value(n + 1));
    from + (to - from) * (place - n as f32)
}

/// Give the output for an input velocity without the random part, before the rounding.
pub fn output(values: &[f32], velocity: u8) -> f32 {
    let part = f32::from(velocity.saturating_sub(1)) / 126.0;
    let low = param(values, &PARAMS, LOW);
    low + (param(values, &PARAMS, HIGH) - low) * curve(values, part)
}

/// Give each note of a frame its velocity.
pub(super) fn process(
    random: &mut Random,
    input: &NoteBuffer,
    out: &mut NoteBuffer,
    params: &[f32],
) {
    let spread = param(params, &PARAMS, RANDOM);
    for (event, tag) in input.with_tags() {
        out.set_tag(tag);
        match event {
            MidiEvent::NoteOn { pitch, velocity } => {
                let noise = (random.next_f64() as f32 * 2.0 - 1.0) * spread;
                let value = (output(params, velocity) + noise).round();
                out.note_on(pitch, value.clamp(1.0, 127.0) as u8);
            }
            other => out.push(other),
        }
    }
}
