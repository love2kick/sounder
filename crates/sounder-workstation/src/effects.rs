//! The two effects of a program or a combi.
//!
//! Each effect slot has a type, a mix and two controls, A and B. The meaning
//! of A and B depends on the type (see [`EFFECT_TYPES`] and [`EffectSlot::set`]).
//! The slots run in series (effect 1, then effect 2) or in parallel (both
//! get the dry signal, and the outputs add their wet parts).

use sounder_dsp::effects::reverb::{self, Classic};
use sounder_dsp::effects::{chorus, echo};
use sounder_dsp::{Chorus, Device, Echo};

/// The names of the effect types, in the order of the parameter steps.
pub const EFFECT_TYPES: [&str; 10] = [
    "Off",
    "Hall",
    "Room",
    "Delay",
    "Chorus",
    "Flanger",
    "Phaser",
    "Ensemble",
    "Exciter",
    "Distortion",
];

/// The names of the routings of the two effects.
pub const ROUTINGS: [&str; 2] = ["Serial", "Parallel"];

/// The effect type of one slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Off,
    Hall,
    Room,
    Delay,
    Chorus,
    Flanger,
    Phaser,
    Ensemble,
    Exciter,
    Distortion,
}

impl Kind {
    const ALL: [Self; 10] = [
        Self::Off,
        Self::Hall,
        Self::Room,
        Self::Delay,
        Self::Chorus,
        Self::Flanger,
        Self::Phaser,
        Self::Ensemble,
        Self::Exciter,
        Self::Distortion,
    ];
}

/// One effect slot: an instance of each effect type, so a type change does not allocate.
#[derive(Debug, Clone)]
pub struct EffectSlot {
    rate: f32,
    kind: Kind,
    mix: f32,
    reverb: Classic,
    echo: Echo,
    /// Two choruses: the ensemble uses both at different rates.
    chorus: [Chorus; 2],
    phaser: Phaser,
    shaper: Shaper,
}

impl EffectSlot {
    /// Make an effect slot (type off) for a sample rate in Hz. This allocates the delay lines.
    pub fn new(rate: f32) -> Self {
        let params =
            |list: &[sounder_dsp::ParamInfo]| list.iter().map(|p| p.default).collect::<Vec<_>>();
        Self {
            rate,
            kind: Kind::Off,
            mix: 0.0,
            reverb: Classic::new(rate, &params(&reverb::CLASSIC_PARAMS)),
            echo: Echo::new(rate, &params(&echo::PARAMS)),
            chorus: [
                Chorus::new(rate, &params(&chorus::PARAMS)),
                Chorus::new(rate, &params(&chorus::PARAMS)),
            ],
            phaser: Phaser::default(),
            shaper: Shaper::default(),
        }
    }

    /// Set the type (a step of [`EFFECT_TYPES`]), the mix (0 to 1) and the controls A and B (0 to 1).
    ///
    /// | Type | A | B |
    /// |---|---|---|
    /// | Hall, Room | size | damping |
    /// | Delay | time (20 ms to 1.5 s) | feedback |
    /// | Chorus, Flanger, Ensemble | rate | depth |
    /// | Phaser | rate | feedback |
    /// | Exciter | frequency (1.5 to 8 kHz) | drive |
    /// | Distortion | drive | tone |
    pub fn set(&mut self, kind: f32, mix: f32, a: f32, b: f32) {
        let kind = Kind::ALL[(kind.round().max(0.0) as usize).min(Kind::ALL.len() - 1)];
        if kind != self.kind {
            self.reset();
            self.kind = kind;
        }
        self.mix = mix.clamp(0.0, 1.0);
        let (a, b) = (a.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
        match kind {
            Kind::Off => {}
            Kind::Hall | Kind::Room => {
                let (size, pre_delay) = if kind == Kind::Hall {
                    (0.6 + 0.4 * a, 0.025)
                } else {
                    (0.15 + 0.45 * a, 0.004)
                };
                for (index, value) in [
                    (reverb::SIZE, size),
                    (reverb::DAMPING, b),
                    (reverb::WIDTH, 1.0),
                    (reverb::PRE_DELAY, pre_delay),
                    (reverb::MIX, self.mix),
                ] {
                    self.reverb.set_param(index, value);
                }
            }
            Kind::Delay => {
                for (index, value) in [
                    (echo::SYNC, 0.0),
                    (echo::TIME, 0.02 * 75.0_f32.powf(a)),
                    (echo::FEEDBACK, 0.9 * b),
                    (echo::PING_PONG, 1.0),
                    (echo::MIX, self.mix),
                ] {
                    self.echo.set_param(index, value);
                }
            }
            Kind::Chorus | Kind::Flanger | Kind::Ensemble => {
                let (rate, delay, feedback) = match kind {
                    Kind::Chorus => (0.1 * 40.0_f32.powf(a), 0.012, 0.0),
                    Kind::Flanger => (0.05 * 40.0_f32.powf(a), 0.003, 0.6),
                    _ => (0.3 * 20.0_f32.powf(a), 0.018, 0.0),
                };
                for (voice, chorus) in self.chorus.iter_mut().enumerate() {
                    // The second chorus of the ensemble runs at an other rate: a richer movement.
                    let rate = rate * if voice == 0 { 1.0 } else { 1.53 };
                    for (index, value) in [
                        (chorus::RATE, rate.min(8.0)),
                        (chorus::DEPTH, b),
                        (chorus::DELAY, delay),
                        (chorus::FEEDBACK, feedback),
                        (chorus::MIX, self.mix),
                    ] {
                        chorus.set_param(index, value);
                    }
                }
            }
            Kind::Phaser => self
                .phaser
                .set(0.05 * 100.0_f32.powf(a), 0.9 * b, self.rate),
            Kind::Exciter => self
                .shaper
                .set(1_500.0 * 5.3_f32.powf(a), 1.0 + 9.0 * b, self.rate),
            Kind::Distortion => {
                self.shaper
                    .set(1_000.0 * 12.0_f32.powf(b), 1.0 + 49.0 * a, self.rate);
            }
        }
    }

    /// Process one stereo frame.
    pub fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let wet = |dry: f32, wet: f32, mix: f32| dry + mix * (wet - dry);
        match self.kind {
            Kind::Off => (left, right),
            Kind::Hall | Kind::Room => self.reverb.process(left, right),
            Kind::Delay => self.echo.process(left, right),
            Kind::Chorus | Kind::Flanger => self.chorus[0].process(left, right),
            Kind::Ensemble => {
                let one = self.chorus[0].process(left, right);
                let two = self.chorus[1].process(left, right);
                (0.5 * (one.0 + two.0), 0.5 * (one.1 + two.1))
            }
            Kind::Phaser => {
                let (l, r) = self.phaser.process(left, right);
                (wet(left, l, self.mix), wet(right, r, self.mix))
            }
            Kind::Exciter => {
                let (l, r) = self.shaper.excite(left, right);
                (left + self.mix * l, right + self.mix * r)
            }
            Kind::Distortion => {
                let (l, r) = self.shaper.distort(left, right);
                (wet(left, l, self.mix), wet(right, r, self.mix))
            }
        }
    }

    /// Skip `frames` frames of silence if the effect has no tail (see
    /// [`Device::skip_silence`]).
    fn skip_silence(&mut self, frames: usize) -> bool {
        match self.kind {
            Kind::Off => true,
            Kind::Delay => self.echo.skip_silence(frames),
            Kind::Chorus | Kind::Flanger => self.chorus[0].skip_silence(frames),
            // Long tails and filters without a test for silence.
            _ => false,
        }
    }

    /// Clear the tails and the filter memory.
    pub fn reset(&mut self) {
        self.reverb.reset();
        self.echo.reset();
        self.chorus.iter_mut().for_each(Device::reset);
        self.phaser = Phaser {
            rate: self.phaser.rate,
            feedback: self.phaser.feedback,
            ..Phaser::default()
        };
        self.shaper.memory = [[0.0; 2]; 2];
    }
}

/// Process a frame through two effect slots with a routing step of [`ROUTINGS`].
pub fn process_pair(
    slots: &mut [EffectSlot; 2],
    parallel: bool,
    left: f32,
    right: f32,
) -> (f32, f32) {
    if parallel {
        let one = slots[0].process(left, right);
        let two = slots[1].process(left, right);
        // Both outputs have the dry signal: count it once.
        (one.0 + two.0 - left, one.1 + two.1 - right)
    } else {
        let one = slots[0].process(left, right);
        slots[1].process(one.0, one.1)
    }
}

/// Process blocks of silence through two effect slots, with the result of
/// [`process_pair`] for each frame. `left` and `right` hold silence.
pub fn process_pair_silence(
    slots: &mut [EffectSlot; 2],
    parallel: bool,
    left: &mut [f32],
    right: &mut [f32],
) {
    let frames = left.len();
    let [one, two] = slots;
    // Only the first slots without a tail skip: a tail goes through the next slot.
    let first = one.skip_silence(frames);
    let second = (first || parallel) && two.skip_silence(frames);
    if first && second {
        return;
    }
    for (l, r) in left.iter_mut().zip(right.iter_mut()) {
        let input = (*l, *r);
        let wet = if first { input } else { one.process(*l, *r) };
        (*l, *r) = match (parallel, second) {
            (_, true) => wet,
            (false, false) => two.process(wet.0, wet.1),
            (true, false) => {
                let two = two.process(input.0, input.1);
                (wet.0 + two.0 - input.0, wet.1 + two.1 - input.1)
            }
        };
    }
}

/// A stereo phaser: four first-order allpass filters that an LFO moves, with feedback.
#[derive(Debug, Clone, Copy, Default)]
struct Phaser {
    /// The LFO phase increment in cycles for each frame.
    rate: f32,
    feedback: f32,
    phase: f32,
    /// The allpass memory: 4 stages for each side.
    stages: [[f32; 4]; 2],
    last: [f32; 2],
}

impl Phaser {
    fn set(&mut self, rate_hz: f32, feedback: f32, sample_rate: f32) {
        self.rate = rate_hz / sample_rate;
        self.feedback = feedback;
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.phase = (self.phase + self.rate).fract();
        let mut out = [left, right];
        for (side, sample) in out.iter_mut().enumerate() {
            // The right side is a quarter cycle later: a stereo movement.
            let phase = self.phase + 0.25 * side as f32;
            let sweep = 0.5 + 0.5 * (std::f32::consts::TAU * phase).sin();
            // The allpass coefficient moves the notches from about 200 Hz to 4 kHz.
            let coefficient = -0.95 + 0.85 * sweep;
            let mut x = *sample + self.feedback * self.last[side];
            for memory in &mut self.stages[side] {
                let y = coefficient * x + *memory;
                *memory = flush(x - coefficient * y);
                x = y;
            }
            self.last[side] = flush(x);
            *sample = 0.5 * (*sample + x);
        }
        (out[0], out[1])
    }
}

/// The exciter and the distortion: a drive with a one-pole filter.
#[derive(Debug, Clone, Copy, Default)]
struct Shaper {
    /// The one-pole coefficient of the filter.
    coefficient: f32,
    drive: f32,
    /// The filter memory: [input filter, output filter] for each side.
    memory: [[f32; 2]; 2],
}

impl Shaper {
    fn set(&mut self, frequency: f32, drive: f32, rate: f32) {
        self.coefficient = 1.0 - (-std::f32::consts::TAU * frequency / rate).exp();
        self.drive = drive;
    }

    /// Give the excited high part: the high-passed signal, driven into a soft clip.
    fn excite(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut out = [left, right];
        for (side, sample) in out.iter_mut().enumerate() {
            let low = &mut self.memory[side][0];
            *low = flush(*low + self.coefficient * (*sample - *low));
            let high = *sample - *low;
            *sample = (self.drive * high).tanh() / self.drive.sqrt();
        }
        (out[0], out[1])
    }

    /// Give the distorted signal: a soft clip, then a low-pass for the tone, with the level kept.
    fn distort(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut out = [left, right];
        for (side, sample) in out.iter_mut().enumerate() {
            let clipped = (self.drive * *sample).tanh() * 0.5;
            let tone = &mut self.memory[side][1];
            *tone = flush(*tone + self.coefficient * (clipped - *tone));
            *sample = *tone;
        }
        (out[0], out[1])
    }
}

/// Give 0 for a value so small that it can become subnormal in a feedback loop.
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn impulse_energy(slot: &mut EffectSlot, frames: usize) -> f32 {
        (0..frames)
            .map(|i| {
                let x = if i == 0 { 1.0 } else { 0.0 };
                let (l, r) = slot.process(x, x);
                l * l + r * r
            })
            .sum()
    }

    #[test]
    fn off_is_the_dry_signal_and_all_types_are_finite() {
        let mut slot = EffectSlot::new(RATE);
        slot.set(0.0, 1.0, 0.5, 0.5);
        assert_eq!(slot.process(0.3, -0.2), (0.3, -0.2));
        for (kind, name) in EFFECT_TYPES.iter().enumerate().skip(1) {
            slot.set(kind as f32, 0.5, 0.7, 0.6);
            for i in 0..20_000 {
                let x = (i as f32 * 0.05).sin() * 0.5;
                let (l, r) = slot.process(x, x);
                assert!(l.is_finite() && r.is_finite() && l.abs() < 4.0, "{name}");
            }
        }
    }

    #[test]
    fn reverb_has_a_tail_and_dry_mix_has_none() {
        let mut slot = EffectSlot::new(RATE);
        slot.set(1.0, 1.0, 0.8, 0.3);
        assert!(impulse_energy(&mut slot, 48_000) > 0.01);
        let mut slot = EffectSlot::new(RATE);
        slot.set(3.0, 0.0, 0.5, 0.5);
        // The delay ramps its mix from the default: wait for the ramp, then test the dry signal.
        impulse_energy(&mut slot, 48_000);
        assert!((impulse_energy(&mut slot, 48_000) - 2.0).abs() < 1e-3);
    }

    #[test]
    fn parallel_routing_counts_the_dry_signal_once() {
        let mut slots = [EffectSlot::new(RATE), EffectSlot::new(RATE)];
        assert_eq!(process_pair(&mut slots, true, 0.4, 0.1), (0.4, 0.1));
        assert_eq!(process_pair(&mut slots, false, 0.4, 0.1), (0.4, 0.1));
    }
}
