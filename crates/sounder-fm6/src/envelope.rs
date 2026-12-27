//! The envelope of an operator as a picture shows it: the heights of the
//! levels, the time of each stage and the line of a stage.
//!
//! The formulas are the solution of the steps that the voice does for each
//! block, with the same tables ([`crate::tables`]). They are for an operator at
//! output level 99 without key level scaling: the output level moves the full
//! envelope up and down.

use crate::tables::{
    ATTACK_CEILING, ATTACK_START, FULL_LEVEL, MIN_LEVEL, envelope_speed, envelope_target,
    key_rate_scaling, operator_level,
};

/// The highest rate and the highest level of a stage.
pub const TOP: f32 = 99.0;

/// The key of the times: middle C.
pub const KEY: u8 = 60;

/// Give the envelope level of the level parameter `level` (0 to 99) in level steps.
pub fn level_steps(level: f32) -> f32 {
    envelope_target(level, operator_level(TOP, 0.0, 0.0))
}

/// Give the height (0 to 1) of an envelope level in level steps. The heights
/// are linear in dB: 0 is about -90 dB, 1 is the full level.
pub fn height(steps: f32) -> f32 {
    ((steps - MIN_LEVEL) / (FULL_LEVEL - MIN_LEVEL)).clamp(0.0, 1.0)
}

/// Give the level parameter (0 to 99) with the height `wanted` (0 to 1).
pub fn level_at(wanted: f32) -> f32 {
    if wanted <= 0.0 {
        return 0.0;
    }
    // The height grows with the level: 24 halvings find it to the last digit.
    let (mut low, mut high) = (0.0, TOP);
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        if height(level_steps(middle)) < wanted {
            low = middle;
        } else {
            high = middle;
        }
    }
    high
}

/// Give the level at which a stage from `from` to `to` starts: a rising stage
/// jumps to the start level of the reference at once.
fn start(from: f32, to: f32) -> f32 {
    if to > from {
        from.max(ATTACK_START.min(to))
    } else {
        from
    }
}

/// Give the time in seconds of a stage from the level `from` to the level `to`
/// (in level steps) with the rate `rate` (0 to 99) at the key [`KEY`].
/// `scaling` is the keyboard rate scaling of the operator (0 to 7).
pub fn stage_seconds(from: f32, to: f32, rate: f32, scaling: f32) -> f32 {
    let speed = envelope_speed(rate, key_rate_scaling(KEY, scaling.round()));
    let from = start(from, to);
    let way = if to > from {
        256.0 * ((ATTACK_CEILING - from) / (ATTACK_CEILING - to)).ln()
    } else {
        from - to
    };
    way / speed
}

/// Give the level in level steps after the part `part` (0 to 1) of the time of
/// a stage from the level `from` to the level `to`.
pub fn stage_level(from: f32, to: f32, part: f32) -> f32 {
    let from = start(from, to);
    if to > from {
        let end = (ATTACK_CEILING - to) / (ATTACK_CEILING - from);
        ATTACK_CEILING - (ATTACK_CEILING - from) * end.powf(part)
    } else {
        from + (to - from) * part
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OpEnvelope;

    /// Run the envelope of a voice through the held stages 1 to 3 and through the
    /// release. Give the time and the level half way of each stage.
    fn measured(rates: [f32; 4], levels: [f32; 4], scaling: f32) -> [(f32, f32); 4] {
        const STEP: f32 = 1.0 / 48_000.0;
        let targets = levels.map(level_steps);
        let speeds = rates.map(|rate| envelope_speed(rate, key_rate_scaling(KEY, scaling)));
        let mut envelope = OpEnvelope::default();
        envelope.gate_on();
        let mut stages = [(0.0, 0.0); 4];
        for (stage, result) in stages.iter_mut().enumerate() {
            if stage == 3 {
                envelope.gate_off();
            }
            let mut way = Vec::new();
            while way.last() != Some(&targets[stage]) {
                envelope.advance(&targets, &speeds, STEP);
                way.push(envelope.level);
            }
            *result = (way.len() as f32 * STEP, way[way.len() / 2]);
        }
        stages
    }

    #[test]
    fn the_times_and_lines_are_the_ones_of_the_voice() {
        let voices = [
            ([60.0, 45.0, 40.0, 50.0], [99.0, 80.0, 50.0, 0.0], 0.0),
            ([50.0, 55.0, 48.0, 42.0], [70.0, 95.0, 30.0, 10.0], 5.0),
        ];
        for (rates, levels, scaling) in voices {
            let mut from = MIN_LEVEL;
            let stages = measured(rates, levels, scaling);
            for (stage, (seconds, middle)) in stages.into_iter().enumerate() {
                let to = level_steps(levels[stage]);
                let time = stage_seconds(from, to, rates[stage], scaling);
                assert!(
                    (time - seconds).abs() < 0.01 * seconds + 1e-4,
                    "stage {stage}: {time} s, the voice needs {seconds} s"
                );
                let level = stage_level(from, to, 0.5);
                assert!(
                    (level - middle).abs() < 25.0,
                    "stage {stage}: {level}, the voice has {middle}"
                );
                from = to;
            }
        }
    }

    #[test]
    fn a_height_gives_its_level_back() {
        assert_eq!(height(level_steps(0.0)), 0.0);
        assert_eq!(height(level_steps(TOP)), 1.0);
        for level in [3.0, 12.5, 20.0, 50.0, 87.0, 99.0] {
            let back = level_at(height(level_steps(level)));
            assert!((back - level).abs() < 0.01, "{level}: {back}");
        }
        assert_eq!(level_at(0.0), 0.0);
        assert!(level_at(1.0) > 98.99);
    }

    #[test]
    fn a_stage_without_a_way_takes_no_time() {
        assert_eq!(stage_seconds(500.0, 500.0, 30.0, 0.0), 0.0);
        assert_eq!(stage_level(500.0, 500.0, 0.3), 500.0);
    }
}
