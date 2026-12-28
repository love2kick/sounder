//! The envelopes of a voice of FM6: one for each operator and one for the pitch.

use crate::tables::{self, FULL_LEVEL, MIN_LEVEL};

/// The level below which a released carrier is silent: about -80 dB.
const SILENT_LEVEL: f32 = FULL_LEVEL - 13.3 * 256.0;

/// The envelope of one operator: four stages in level steps (see [`tables`]).
#[derive(Debug, Clone, Copy)]
pub(super) struct OpEnvelope {
    pub(super) level: f32,
    /// The stage 0 to 3. Stage 2 holds at level 3 while the key is down.
    pub(super) stage: usize,
    pub(super) held: bool,
}

impl Default for OpEnvelope {
    fn default() -> Self {
        Self {
            level: MIN_LEVEL,
            stage: 3,
            held: false,
        }
    }
}

impl OpEnvelope {
    pub(super) fn gate_on(&mut self) {
        self.stage = 0;
        self.held = true;
    }

    pub(super) fn gate_off(&mut self) {
        self.stage = 3;
        self.held = false;
    }

    /// Move the envelope for `seconds` to the targets with the speeds of the stages.
    pub(super) fn advance(&mut self, targets: &[f32; 4], speeds: &[f32; 4], seconds: f32) {
        let target = targets[self.stage];
        if target > self.level {
            // A rising stage jumps to the start level and then slows down near the top.
            self.level = self.level.max(tables::ATTACK_START.min(target));
            self.level += speeds[self.stage] * seconds * tables::attack_factor(self.level);
            if self.level < target {
                return;
            }
        } else if target < self.level {
            self.level -= speeds[self.stage] * seconds;
            if self.level > target {
                return;
            }
        }
        self.level = target;
        if self.held && self.stage < 2 {
            self.stage += 1;
        }
    }

    /// Tell if the envelope is released and silent.
    pub(super) fn is_silent(&self) -> bool {
        !self.held && self.level <= SILENT_LEVEL
    }
}

/// The pitch envelope of one voice, in octaves.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PitchEnvelope {
    pub(super) octaves: f32,
    pub(super) stage: usize,
    pub(super) held: bool,
}

impl PitchEnvelope {
    pub(super) fn gate_on(&mut self, start: f32) {
        self.octaves = start;
        self.stage = 0;
        self.held = true;
    }

    pub(super) fn gate_off(&mut self) {
        self.stage = 3;
        self.held = false;
    }

    pub(super) fn advance(&mut self, targets: &[f32; 4], speeds: &[f32; 4], seconds: f32) {
        let target = targets[self.stage];
        let step = speeds[self.stage] * seconds;
        if (target - self.octaves).abs() > step {
            self.octaves += step.copysign(target - self.octaves);
            return;
        }
        self.octaves = target;
        if self.held && self.stage < 2 {
            self.stage += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::{KEY, level_steps, stage_level, stage_seconds};
    use crate::tables::{envelope_speed, key_rate_scaling};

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
}
