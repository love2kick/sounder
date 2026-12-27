//! The level, rate and scaling tables of the reference.
//!
//! The tables and formulas follow the FM synth engine of the Music Synthesizer
//! for Android (MSFA), Copyright 2012 Google Inc., Apache License 2.0
//! (<https://github.com/google/music-synthesizer-for-android>). MSFA made them
//! from measurements of the hardware. This file uses the tables and the
//! formulas, not the code. See `NOTICE` in this crate.
//!
//! Units: a level is in steps of 1/256 octave (0.0235 dB). 256 steps make
//! 6.02 dB, the full level of an operator is [`FULL_LEVEL`].

/// The output levels 0 to 19 on the internal scale. From 20 up the scale is `level + 28`.
const LOW_LEVELS: [f32; 20] = [
    0.0, 5.0, 9.0, 13.0, 17.0, 20.0, 23.0, 25.0, 27.0, 29.0, 31.0, 33.0, 35.0, 37.0, 39.0, 41.0,
    42.0, 43.0, 45.0, 46.0,
];

/// The exponential keyboard level scaling curve for each group of three keys.
const EXP_SCALE: [f32; 33] = [
    0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 11.0, 14.0, 16.0, 19.0, 23.0, 27.0, 33.0,
    39.0, 47.0, 56.0, 66.0, 80.0, 94.0, 110.0, 126.0, 142.0, 158.0, 174.0, 190.0, 206.0, 222.0,
    238.0, 250.0,
];

/// The velocity curve: the value for each velocity / 2 (MIDI velocity 0 to 127).
const VELOCITY: [f32; 64] = [
    0.0, 70.0, 86.0, 97.0, 106.0, 114.0, 121.0, 126.0, 132.0, 138.0, 142.0, 148.0, 152.0, 156.0,
    160.0, 163.0, 166.0, 170.0, 173.0, 174.0, 178.0, 181.0, 184.0, 186.0, 189.0, 190.0, 194.0,
    196.0, 198.0, 200.0, 202.0, 205.0, 206.0, 209.0, 211.0, 214.0, 216.0, 218.0, 220.0, 222.0,
    224.0, 225.0, 227.0, 229.0, 230.0, 232.0, 233.0, 235.0, 237.0, 238.0, 240.0, 241.0, 242.0,
    243.0, 244.0, 246.0, 246.0, 248.0, 249.0, 250.0, 251.0, 252.0, 253.0, 254.0,
];

/// The pitch envelope levels 0 to 99 in 1/32 octave. 50 is no pitch change.
const PITCH_LEVELS: [f32; 100] = [
    -128.0, -116.0, -104.0, -95.0, -85.0, -76.0, -68.0, -61.0, -56.0, -52.0, -49.0, -46.0, -43.0,
    -41.0, -39.0, -37.0, -35.0, -33.0, -32.0, -31.0, -30.0, -29.0, -28.0, -27.0, -26.0, -25.0,
    -24.0, -23.0, -22.0, -21.0, -20.0, -19.0, -18.0, -17.0, -16.0, -15.0, -14.0, -13.0, -12.0,
    -11.0, -10.0, -9.0, -8.0, -7.0, -6.0, -5.0, -4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0,
    5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0, 19.0, 20.0,
    21.0, 22.0, 23.0, 24.0, 25.0, 26.0, 27.0, 28.0, 29.0, 30.0, 31.0, 32.0, 33.0, 34.0, 35.0, 38.0,
    40.0, 43.0, 46.0, 49.0, 53.0, 58.0, 65.0, 73.0, 82.0, 92.0, 103.0, 115.0, 127.0,
];

/// The pitch envelope rates 0 to 99 (relative speed).
const PITCH_RATES: [f32; 100] = [
    1.0, 2.0, 3.0, 3.0, 4.0, 4.0, 5.0, 5.0, 6.0, 6.0, 7.0, 7.0, 8.0, 8.0, 8.0, 9.0, 9.0, 10.0,
    10.0, 10.0, 11.0, 11.0, 12.0, 12.0, 12.0, 13.0, 13.0, 14.0, 14.0, 15.0, 16.0, 16.0, 17.0, 18.0,
    18.0, 19.0, 20.0, 21.0, 22.0, 23.0, 24.0, 25.0, 26.0, 27.0, 28.0, 30.0, 31.0, 33.0, 34.0, 36.0,
    37.0, 38.0, 39.0, 41.0, 42.0, 44.0, 46.0, 47.0, 49.0, 51.0, 53.0, 55.0, 57.0, 59.0, 61.0, 64.0,
    66.0, 69.0, 71.0, 74.0, 76.0, 79.0, 82.0, 85.0, 89.0, 92.0, 95.0, 99.0, 102.0, 106.0, 110.0,
    115.0, 119.0, 123.0, 128.0, 133.0, 138.0, 143.0, 149.0, 154.0, 160.0, 166.0, 173.0, 179.0,
    186.0, 193.0, 200.0, 208.0, 216.0, 224.0,
];

/// The pitch modulation sensitivity 0 to 7 as a part of 255.
const PITCH_MOD_SENS: [f32; 8] = [0.0, 10.0, 20.0, 33.0, 55.0, 92.0, 153.0, 255.0];

/// The amplitude modulation sensitivity 0 to 3 as a part of 255.
const AMP_MOD_SENS: [f32; 4] = [0.0, 66.0, 109.0, 255.0];

/// The level of an operator at output level 99 and envelope level 99 (gain 1).
pub const FULL_LEVEL: f32 = 3872.0;

/// The lowest envelope level: about -90 dB.
pub const MIN_LEVEL: f32 = 16.0;

/// The level offset of the envelope formula.
const LEVEL_OFFSET: f32 = 4256.0;

/// The internal sample rate of the rate formulas in Hz.
const RATE_BASE: f32 = 44_100.0;

/// Give a value 0 to 99 on the internal level scale (0 to 127). Fractions interpolate.
pub fn scale_level(level: f32) -> f32 {
    let level = level.clamp(0.0, 99.0);
    if level >= 20.0 {
        return level + 28.0;
    }
    let low = level.floor() as usize;
    let high = (low + 1).min(19);
    let next = if low == 19 { 48.0 } else { LOW_LEVELS[high] };
    LOW_LEVELS[low] + (next - LOW_LEVELS[low]) * level.fract()
}

/// Give the change of the output level (on the internal scale) for the key `note`.
///
/// `break_point` is 0 to 99 (39 is middle C, MIDI note 60). The depths are 0
/// to 99. The curves are 0 (-lin), 1 (-exp), 2 (+exp) and 3 (+lin).
pub fn key_level_scaling(note: u8, break_point: f32, depths: [f32; 2], curves: [u8; 2]) -> f32 {
    // The break point 0 is A-1, MIDI note 21. `- 17 + 21` gives the offset of the formula.
    let offset = i32::from(note) - break_point.round() as i32 - 21;
    let (group, side) = if offset >= 0 {
        ((offset + 1) / 3, 1)
    } else {
        ((-offset + 1) / 3, 0)
    };
    let curve = curves[side].min(3);
    let depth = depths[side].clamp(0.0, 99.0);
    let scale = if curve == 0 || curve == 3 {
        group as f32 * depth * 329.0 / 4096.0
    } else {
        EXP_SCALE[(group as usize).min(EXP_SCALE.len() - 1)] * depth * 329.0 / 32_768.0
    };
    if curve < 2 { -scale } else { scale }
}

/// Give the level change for a velocity (0 to 1) and a sensitivity 0 to 7.
pub fn velocity_level(velocity: f32, sensitivity: f32) -> f32 {
    let midi = (velocity.clamp(0.0, 1.0) * 127.0).round() as usize;
    let value = VELOCITY[midi >> 1] - 239.0;
    sensitivity.clamp(0.0, 7.0) * value / 8.0 * 16.0
}

/// Give the output level of an operator on the level scale, before the envelope.
///
/// It adds the key scaling and the velocity. The result is 0 or more.
pub fn operator_level(output: f32, key_scaling: f32, velocity_scaling: f32) -> f32 {
    ((scale_level(output) + key_scaling).min(127.0) * 32.0 + velocity_scaling).max(0.0)
}

/// Give the envelope target of an envelope level 0 to 99 for an operator level.
pub fn envelope_target(level: f32, operator_level: f32) -> f32 {
    (scale_level(level) * 32.0 + operator_level - LEVEL_OFFSET).max(MIN_LEVEL)
}

/// Give the rate change from the keyboard rate scaling 0 to 7 for the key `note`.
pub fn key_rate_scaling(note: u8, scaling: f32) -> f32 {
    let group = (f32::from(note) / 3.0 - 7.0).clamp(0.0, 31.0);
    scaling.clamp(0.0, 7.0) * group / 8.0
}

/// Give the speed of an envelope stage in level steps for each second.
///
/// `rate` is 0 to 99, `scaling` the result of [`key_rate_scaling`]. A falling
/// stage moves at this speed. A rising stage multiplies it by [`attack_factor`].
pub fn envelope_speed(rate: f32, scaling: f32) -> f32 {
    let q = (rate.clamp(0.0, 99.0) * 41.0 / 64.0 + scaling).min(63.0);
    // `(4 + (q & 3)) << (q >> 2)` as a continuous curve: 4 * 2^(q / 4).
    4.0 * (q / 4.0).exp2() * 4.0 / 65_536.0 * RATE_BASE
}

/// Give the factor of a rising stage at `level`: fast at low levels, slow near the top.
pub fn attack_factor(level: f32) -> f32 {
    ((ATTACK_CEILING - level) / 256.0).max(0.0)
}

/// The level that a rising stage would reach after an endless time: the ceiling
/// of [`attack_factor`].
pub const ATTACK_CEILING: f32 = 4352.0;

/// The level where a rising stage starts at once (the "jump start" of the reference).
pub const ATTACK_START: f32 = 1716.0;

/// Give the pitch of a pitch envelope level 0 to 99 in octaves.
pub fn pitch_level(level: f32) -> f32 {
    lerp_table(&PITCH_LEVELS, level) / 32.0
}

/// Give the speed of a pitch envelope stage with rate 0 to 99, in octaves for each second.
pub fn pitch_speed(rate: f32) -> f32 {
    lerp_table(&PITCH_RATES, rate) / 21.3
}

/// Give the LFO frequency in Hz for the speed 0 to 99.
pub fn lfo_frequency(speed: f32) -> f32 {
    let speed = speed.clamp(0.0, 99.0).round();
    let base = if speed == 0.0 {
        1.0
    } else {
        (165.0 * speed / 64.0).floor()
    };
    let factor = if base < 160.0 {
        11.0
    } else {
        11.0 + ((base - 160.0) / 16.0).floor()
    };
    base * factor * 25_190_424.0 / 4_294_967_296.0
}

/// Give the LFO delay in seconds for the delay 0 to 99: the LFO is off for this
/// time, then it fades in during the same time again.
pub fn lfo_delay(delay: f32) -> f32 {
    let a = 99 - delay.clamp(0.0, 99.0).round() as u32;
    if a == 99 {
        return 0.0;
    }
    let speed = ((16 + (a & 15)) << (1 + (a >> 4))) as f32;
    // The delay counter goes to 2^31 in this time.
    2_147_483_648.0 / (25_190_424.0 * speed)
}

/// Give the pitch modulation sensitivity 0 to 7 as a factor from 0 to 1.
pub fn pitch_mod_sensitivity(sensitivity: f32) -> f32 {
    PITCH_MOD_SENS[(sensitivity.round().clamp(0.0, 7.0)) as usize] / 255.0
}

/// Give the amplitude modulation sensitivity 0 to 3 as a factor from 0 to 1.
pub fn amp_mod_sensitivity(sensitivity: f32) -> f32 {
    AMP_MOD_SENS[(sensitivity.round().clamp(0.0, 3.0)) as usize] / 255.0
}

/// Give the frequency factor of an operator in ratio mode: coarse 0 is 0.5, fine 0 to 99 adds 0 to 99 %.
pub fn ratio(coarse: f32, fine: f32) -> f32 {
    let coarse = coarse.round().clamp(0.0, 31.0);
    let base = if coarse == 0.0 { 0.5 } else { coarse };
    base * (1.0 + fine.clamp(0.0, 99.0) / 100.0)
}

/// Give the frequency of an operator in fixed mode in Hz: 1, 10, 100 or 1000 Hz times 10^(fine / 100).
pub fn fixed_frequency(coarse: f32, fine: f32) -> f32 {
    let decade = (coarse.round().clamp(0.0, 31.0) as u32 & 3) as f32;
    10.0_f32.powf(decade + fine.clamp(0.0, 99.0) / 100.0)
}

/// The detune of one step (-7 to 7) in octaves: about one cent.
pub const DETUNE_STEP: f32 = 13_457.0 / 16_777_216.0;

/// Give the value of a table at a fractional index (clamped to the table).
fn lerp_table(table: &[f32], index: f32) -> f32 {
    let last = table.len() - 1;
    let index = index.clamp(0.0, last as f32);
    let low = index.floor() as usize;
    let high = (low + 1).min(last);
    table[low] + (table[high] - table[low]) * index.fract()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_level_steps_are_three_quarter_db() {
        assert_eq!(scale_level(99.0), 127.0);
        assert_eq!(scale_level(20.0), 48.0);
        assert_eq!(scale_level(0.0), 0.0);
        assert_eq!(scale_level(19.5), 47.0);
        // One output level step is 32 level steps: 32 / 256 octave = 0.75 dB.
        let step = operator_level(80.0, 0.0, 0.0) - operator_level(79.0, 0.0, 0.0);
        assert_eq!(step, 32.0);
        let full = envelope_target(99.0, operator_level(99.0, 0.0, 0.0));
        assert_eq!(full, FULL_LEVEL);
        assert_eq!(envelope_target(0.0, 0.0), MIN_LEVEL);
    }

    #[test]
    fn key_scaling_curves_and_sides() {
        // At the break point (39 = C3 = MIDI 60) there is no change.
        assert_eq!(key_level_scaling(60, 39.0, [99.0, 99.0], [0, 3]), 0.0);
        // -lin to the left goes down, +lin to the right goes up.
        assert!(key_level_scaling(36, 39.0, [99.0, 99.0], [0, 3]) < -50.0);
        assert!(key_level_scaling(84, 39.0, [99.0, 99.0], [0, 3]) > 50.0);
        // An exponential curve is small near the break point.
        let near = key_level_scaling(66, 39.0, [0.0, 99.0], [0, 2]);
        let linear = key_level_scaling(66, 39.0, [0.0, 99.0], [0, 3]);
        assert!(near > 0.0 && near < linear);
        assert_eq!(key_level_scaling(36, 39.0, [0.0, 99.0], [0, 3]), 0.0);
    }

    #[test]
    fn velocity_and_rate_scaling() {
        assert_eq!(velocity_level(0.5, 0.0), 0.0);
        assert!(velocity_level(0.3, 7.0) < -400.0);
        assert!(velocity_level(1.0, 7.0) > 0.0);
        assert_eq!(key_rate_scaling(21, 7.0), 0.0);
        assert!(key_rate_scaling(100, 7.0) > key_rate_scaling(60, 7.0));
    }

    #[test]
    fn rates_lfo_and_pitch() {
        assert!(envelope_speed(99.0, 0.0) > 100.0 * envelope_speed(50.0, 0.0));
        assert!((lfo_frequency(50.0) - 8.26).abs() < 0.05);
        assert!((lfo_frequency(99.0) - 23.9).abs() < 0.1);
        assert_eq!(lfo_delay(0.0), 0.0);
        assert!(lfo_delay(99.0) > 2.0);
        assert_eq!(pitch_level(50.0), 0.0);
        assert_eq!(pitch_level(0.0), -4.0);
        assert!((ratio(0.0, 0.0) - 0.5).abs() < 1e-6);
        assert!((ratio(2.0, 50.0) - 3.0).abs() < 1e-6);
        assert!((fixed_frequency(2.0, 0.0) - 100.0).abs() < 1e-3);
        assert!((fixed_frequency(5.0, 50.0) - 31.62).abs() < 0.01);
    }
}
