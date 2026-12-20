//! DAHDSR envelopes with a curve for each segment.
//!
//! The segments: delay (the level stays), attack (up to 1), hold (1),
//! decay (down to the sustain level), sustain (while the note is held) and
//! release (down to 0). The attack, the decay and the release each have a
//! curve (see [`crate::curve::bend`]). A positive curve moves fast at the
//! start of the segment.

use serde::{Deserialize, Serialize};

use crate::curve::bend;
use crate::route::finite_or_zero;

/// The longest time of a segment in seconds.
pub const MAX_SECONDS: f32 = 30.0;

/// The settings of an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvDef {
    /// The delay in seconds.
    pub delay: f32,
    /// The attack time in seconds.
    pub attack: f32,
    /// The hold time in seconds.
    pub hold: f32,
    /// The decay time in seconds.
    pub decay: f32,
    /// The sustain level from 0 to 1.
    pub sustain: f32,
    /// The release time in seconds.
    pub release: f32,
    /// The curve of the attack, from -1 to 1.
    pub attack_curve: f32,
    /// The curve of the decay, from -1 to 1.
    pub decay_curve: f32,
    /// The curve of the release, from -1 to 1.
    pub release_curve: f32,
}

impl Default for EnvDef {
    fn default() -> Self {
        Self {
            delay: 0.0,
            attack: 0.01,
            hold: 0.0,
            decay: 0.3,
            sustain: 0.5,
            release: 0.3,
            attack_curve: 0.0,
            decay_curve: 0.5,
            release_curve: 0.5,
        }
    }
}

impl EnvDef {
    /// Give the settings with the values in their ranges.
    pub fn clamped(self) -> Self {
        let time = |t: f32| finite_or_zero(t).clamp(0.0, MAX_SECONDS);
        let curve = |c: f32| finite_or_zero(c).clamp(-1.0, 1.0);
        Self {
            delay: time(self.delay),
            attack: time(self.attack),
            hold: time(self.hold),
            decay: time(self.decay),
            sustain: finite_or_zero(self.sustain).clamp(0.0, 1.0),
            release: time(self.release),
            attack_curve: curve(self.attack_curve),
            decay_curve: curve(self.decay_curve),
            release_curve: curve(self.release_curve),
        }
    }
}

/// The segment of a running envelope.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Segment {
    /// The envelope is at 0 and does nothing.
    #[default]
    Idle,
    /// The delay before the attack.
    Delay,
    /// The level goes up to 1.
    Attack,
    /// The level stays at 1.
    Hold,
    /// The level goes down to the sustain level.
    Decay,
    /// The level stays at the sustain level until the note ends.
    Sustain,
    /// The level goes down to 0.
    Release,
}

/// The running state of an envelope in one voice.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Dahdsr {
    segment: Segment,
    /// The time in the segment in seconds.
    time: f32,
    level: f32,
    /// The level at the start of the attack or the release.
    from: f32,
}

impl Dahdsr {
    /// Start a note: the delay, then the attack from the current level.
    pub fn gate_on(&mut self) {
        self.segment = Segment::Delay;
        self.time = 0.0;
    }

    /// End the note: the release from the current level.
    pub fn gate_off(&mut self) {
        if self.segment != Segment::Idle {
            self.segment = Segment::Release;
            self.time = 0.0;
            self.from = self.level;
        }
    }

    /// The current segment.
    pub fn segment(&self) -> Segment {
        self.segment
    }

    /// Give the level now and move `seconds` on.
    pub fn next_level(&mut self, def: &EnvDef, seconds: f32) -> f32 {
        let level = self.level;
        self.time += seconds;
        // A short segment can end inside the step: go through the next segments with the rest.
        for _ in 0..6 {
            let length = match self.segment {
                Segment::Idle | Segment::Sustain => {
                    self.level = if self.segment == Segment::Idle {
                        0.0
                    } else {
                        def.sustain
                    };
                    break;
                }
                Segment::Delay => def.delay,
                Segment::Attack => def.attack,
                Segment::Hold => def.hold,
                Segment::Decay => def.decay,
                Segment::Release => def.release,
            };
            if self.time < length {
                let t = self.time / length;
                self.level = match self.segment {
                    Segment::Attack => self.from + (1.0 - self.from) * bend(t, def.attack_curve),
                    Segment::Decay => {
                        def.sustain + (1.0 - def.sustain) * (1.0 - bend(t, def.decay_curve))
                    }
                    Segment::Release => self.from * (1.0 - bend(t, def.release_curve)),
                    _ => self.level,
                };
                break;
            }
            self.time -= length;
            self.next_segment();
        }
        level
    }

    /// Go to the segment after the current one.
    fn next_segment(&mut self) {
        self.segment = match self.segment {
            Segment::Delay => {
                self.from = self.level;
                Segment::Attack
            }
            Segment::Attack => {
                self.level = 1.0;
                Segment::Hold
            }
            Segment::Hold => Segment::Decay,
            Segment::Decay => Segment::Sustain,
            Segment::Release => {
                self.level = 0.0;
                Segment::Idle
            }
            stays => stays,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear() -> EnvDef {
        EnvDef {
            delay: 0.0,
            attack: 1.0,
            hold: 0.0,
            decay: 1.0,
            sustain: 0.5,
            release: 1.0,
            attack_curve: 0.0,
            decay_curve: 0.0,
            release_curve: 0.0,
        }
    }

    #[test]
    fn the_segments_in_order() {
        let def = EnvDef {
            delay: 0.5,
            hold: 0.5,
            ..linear()
        };
        let mut env = Dahdsr::default();
        env.gate_on();
        let levels: Vec<f32> = (0..12).map(|_| env.next_level(&def, 0.25)).collect();
        assert_eq!(&levels[..3], &[0.0, 0.0, 0.0]);
        assert_eq!(levels[3], 0.25);
        assert_eq!(levels[6], 1.0);
        assert_eq!(levels[8], 1.0);
        assert_eq!(levels[9], 0.875);
        assert_eq!(levels[11], 0.625);
        assert_eq!(env.next_level(&def, 0.25), 0.5);
        assert_eq!(env.segment(), Segment::Sustain);
        env.gate_off();
        assert_eq!(env.next_level(&def, 0.5), 0.5);
        assert_eq!(env.next_level(&def, 0.5), 0.25);
        assert_eq!(env.next_level(&def, 0.5), 0.0);
        assert_eq!(env.segment(), Segment::Idle);
    }

    #[test]
    fn zero_times_jump() {
        let def = EnvDef {
            attack: 0.0,
            decay: 0.0,
            ..linear()
        };
        let mut env = Dahdsr::default();
        env.gate_on();
        env.next_level(&def, 0.01);
        assert_eq!(env.next_level(&def, 0.01), 0.5);
    }

    #[test]
    fn curves_bend_the_segments() {
        let fast = EnvDef {
            attack_curve: 0.8,
            ..linear()
        };
        let slow = EnvDef {
            attack_curve: -0.8,
            ..linear()
        };
        let level = |def: &EnvDef| {
            let mut env = Dahdsr::default();
            env.gate_on();
            env.next_level(def, 0.25);
            env.next_level(def, 0.25)
        };
        assert!(level(&fast) > 0.25);
        assert!(level(&slow) < 0.25);
    }

    #[test]
    fn a_new_note_attacks_from_the_current_level() {
        let def = linear();
        let mut env = Dahdsr::default();
        env.gate_on();
        for _ in 0..8 {
            env.next_level(&def, 0.25);
        }
        env.gate_on();
        assert_eq!(env.next_level(&def, 0.5), 0.5);
        assert_eq!(env.next_level(&def, 0.5), 0.75);
    }
}
