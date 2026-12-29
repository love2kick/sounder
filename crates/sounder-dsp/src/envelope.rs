//! ADSR envelopes.

/// The time of a fast release that removes a voice without a click, in seconds.
const KILL_SECONDS: f32 = 0.003;

/// The level below which a release ends.
const SILENCE: f32 = 1e-4;

/// The ratio of the exponential curves: the decay and the release reach
/// `1 - CURVE_TARGET` of the way in the set time.
const CURVE_TARGET: f32 = 0.999;

/// The stage of an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The envelope is at 0 and does nothing.
    Idle,
    /// The level goes up in a line to 1.
    Attack,
    /// The level goes down in a curve to the sustain level.
    Decay,
    /// The level stays at the sustain level until the gate ends.
    Sustain,
    /// The level goes down in a curve to 0.
    Release,
}

/// An ADSR envelope: linear attack, exponential decay and release.
#[derive(Debug, Clone, Copy)]
pub struct Adsr {
    sample_rate: f32,
    stage: Stage,
    level: f32,
    attack_step: f32,
    decay_coefficient: f32,
    sustain: f32,
    release_coefficient: f32,
    kill_coefficient: f32,
    /// Tells if the release is the fast one of [`Adsr::kill`]. It ends with the next note.
    is_killed: bool,
}

impl Adsr {
    /// Make an idle envelope. Times are in seconds, `sustain` is a level from 0 to 1.
    pub fn new(sample_rate: f32, attack: f32, decay: f32, sustain: f32, release: f32) -> Self {
        let mut envelope = Self {
            sample_rate,
            stage: Stage::Idle,
            level: 0.0,
            attack_step: 1.0,
            decay_coefficient: 0.0,
            sustain: 1.0,
            release_coefficient: 0.0,
            kill_coefficient: curve_coefficient(KILL_SECONDS, sample_rate),
            is_killed: false,
        };
        envelope.set(attack, decay, sustain, release);
        envelope
    }

    /// Change the times (seconds) and the sustain level. A running stage continues with
    /// the new values, only the fast release of [`Adsr::kill`] keeps its time.
    pub fn set(&mut self, attack: f32, decay: f32, sustain: f32, release: f32) {
        self.attack_step = 1.0 / (attack.max(1e-4) * self.sample_rate);
        self.decay_coefficient = curve_coefficient(decay, self.sample_rate);
        self.sustain = sustain.clamp(0.0, 1.0);
        self.release_coefficient = curve_coefficient(release, self.sample_rate);
    }

    /// Start the attack from the current level. Thus a new note in a used voice has no click.
    pub fn gate_on(&mut self) {
        self.stage = Stage::Attack;
        self.is_killed = false;
    }

    /// Start the release.
    pub fn gate_off(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::Release;
        }
    }

    /// Start a fast release (3 ms), for a voice that a new note takes. The next note has the
    /// release time of [`Adsr::set`] again.
    pub fn kill(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::Release;
            self.is_killed = true;
        }
    }

    /// Stop at once: level 0, stage idle. Use it only when the signal is already silent.
    pub fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.level = 0.0;
        self.is_killed = false;
    }

    /// The current stage.
    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// The current level.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Tell if the envelope is at 0 and does nothing.
    pub fn is_idle(&self) -> bool {
        self.stage == Stage::Idle
    }

    /// Give the next level and move one sample.
    pub fn next_level(&mut self) -> f32 {
        match self.stage {
            Stage::Idle => {}
            Stage::Attack => {
                self.level += self.attack_step;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.level = self.sustain + (self.level - self.sustain) * self.decay_coefficient;
                if (self.level - self.sustain).abs() < SILENCE {
                    self.level = self.sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => self.level = self.sustain,
            Stage::Release => {
                self.level *= if self.is_killed {
                    self.kill_coefficient
                } else {
                    self.release_coefficient
                };
                if self.level < SILENCE {
                    self.level = 0.0;
                    self.stage = Stage::Idle;
                }
            }
        }
        self.level
    }
}

/// The curve of an [`Adsr`] over the time, for a picture of the envelope.
/// The times are in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdsrCurve {
    /// The attack time.
    pub attack: f64,
    /// The decay time.
    pub decay: f64,
    /// The sustain level, from 0 to 1.
    pub sustain: f64,
    /// The release time.
    pub release: f64,
}

impl AdsrCurve {
    /// Give the time from the start until the level stays at the sustain level.
    pub fn sustain_start(&self) -> f64 {
        let way = (1.0 - self.sustain) / f64::from(SILENCE);
        self.attack + self.decay * way.max(1.0).ln() / -left_over().ln()
    }

    /// Give the level at `time` seconds after the start. The gate ends at
    /// `gate_end` (`None`: it does not end).
    pub fn level(&self, time: f64, gate_end: Option<f64>) -> f64 {
        if let Some(end) = gate_end.filter(|end| time > *end) {
            return self.level(end, None) * left_over().powf((time - end) / self.release);
        }
        if time < self.attack {
            time / self.attack
        } else {
            let left = left_over().powf((time - self.attack) / self.decay);
            self.sustain + (1.0 - self.sustain) * left
        }
    }
}

/// The part of the way that is left after the time of a curve.
fn left_over() -> f64 {
    1.0 - f64::from(CURVE_TARGET)
}

/// Give the multiplier for each sample of a curve that does most of its way in `seconds`.
pub(crate) fn curve_coefficient(seconds: f32, sample_rate: f32) -> f32 {
    let samples = (seconds.max(1e-4) * sample_rate).max(1.0);
    (1.0 - CURVE_TARGET).powf(1.0 / samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn run(envelope: &mut Adsr, samples: usize) -> Vec<f32> {
        (0..samples).map(|_| envelope.next_level()).collect()
    }

    #[test]
    fn attack_reaches_full_level_in_attack_time() {
        let mut envelope = Adsr::new(RATE, 0.01, 0.1, 0.5, 0.1);
        envelope.gate_on();
        let levels = run(&mut envelope, 480);
        assert!((levels[479] - 1.0).abs() < 1e-3);
        assert!(levels.windows(2).all(|w| w[1] >= w[0]));
    }

    #[test]
    fn decay_goes_to_sustain_and_release_to_silence() {
        let mut envelope = Adsr::new(RATE, 0.001, 0.05, 0.5, 0.05);
        envelope.gate_on();
        run(&mut envelope, 48_000);
        assert_eq!(envelope.stage(), Stage::Sustain);
        assert_eq!(envelope.level(), 0.5);
        envelope.gate_off();
        run(&mut envelope, 48_000);
        assert!(envelope.is_idle());
        assert_eq!(envelope.level(), 0.0);
    }

    #[test]
    fn the_curve_for_a_picture_is_the_envelope() {
        for (attack, decay, sustain, release) in [
            (0.01, 0.1, 0.5, 0.1),
            (0.0005, 0.3, 0.0, 0.2),
            (0.05, 0.02, 1.0, 0.4),
        ] {
            let mut envelope = Adsr::new(RATE, attack, decay, sustain, release);
            let curve = AdsrCurve {
                attack: attack.into(),
                decay: decay.into(),
                sustain: sustain.into(),
                release: release.into(),
            };
            envelope.gate_on();
            let end = 0.15;
            for n in 1..24_000 {
                let time = f64::from(n) / f64::from(RATE);
                if n == 7_200 {
                    envelope.gate_off();
                }
                let (level, stage) = (f64::from(envelope.next_level()), envelope.stage());
                let expected = curve.level(time, Some(end));
                assert!(
                    (level - expected).abs() < 3e-3,
                    "{time}: {level} {expected}"
                );
                if (time - end).abs() > 0.001 && time < end {
                    let settled = time > curve.sustain_start() + 0.002;
                    assert!(!settled || stage == Stage::Sustain, "{time}: {stage:?}");
                    let moving = time < curve.sustain_start() - 0.002;
                    assert!(!moving || stage != Stage::Sustain, "{time}: {stage:?}");
                }
            }
        }
    }

    #[test]
    fn new_attack_starts_from_current_level() {
        let mut envelope = Adsr::new(RATE, 0.01, 0.1, 0.8, 0.5);
        envelope.gate_on();
        run(&mut envelope, 2_000);
        envelope.gate_off();
        run(&mut envelope, 100);
        let before = envelope.level();
        envelope.gate_on();
        let after = envelope.next_level();
        assert!(after >= before && after - before < 0.01);
    }

    #[test]
    fn a_note_after_a_kill_has_its_own_release_time() {
        let release = |killed: bool| {
            let mut envelope = Adsr::new(RATE, 0.001, 0.1, 1.0, 0.3);
            if killed {
                envelope.gate_on();
                run(&mut envelope, 1_000);
                envelope.kill();
                // New times during the fast release do not make it slow.
                envelope.set(0.001, 0.1, 1.0, 0.3);
                run(&mut envelope, 480);
                assert!(envelope.is_idle());
            }
            envelope.gate_on();
            run(&mut envelope, 1_000);
            envelope.gate_off();
            run(&mut envelope, 4_800)
        };
        assert_eq!(release(true), release(false));
    }

    #[test]
    fn kill_ends_in_a_few_milliseconds() {
        let mut envelope = Adsr::new(RATE, 0.001, 0.1, 1.0, 5.0);
        envelope.gate_on();
        run(&mut envelope, 1_000);
        envelope.kill();
        let levels = run(&mut envelope, 480);
        assert!(envelope.is_idle());
        // No step larger than a smooth 3 ms curve gives.
        let max_step = levels
            .windows(2)
            .map(|w| (w[0] - w[1]).abs())
            .fold(0.0, f32::max);
        assert!(max_step < 0.06, "max step {max_step}");
    }

    #[test]
    fn gate_off_on_idle_does_nothing() {
        let mut envelope = Adsr::new(RATE, 0.01, 0.1, 0.5, 0.1);
        envelope.gate_off();
        assert!(envelope.is_idle());
        assert_eq!(envelope.next_level(), 0.0);
    }
}
