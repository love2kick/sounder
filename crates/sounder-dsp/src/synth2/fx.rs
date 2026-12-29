//! The effect chain after the voices (phase 106): the set of Serum in an
//! order that the user sets.
//!
//! Ten effects: hyper/dimension (the ensemble of [`crate::effects::ensemble`]),
//! distortion (the older drive with more modes), flanger and phaser (the
//! phaser of [`crate::effects::phaser`]), chorus, delay, a multiband
//! compressor in the style of OTT (upward and downward, three bands), reverb,
//! EQ (two shelves of [`crate::effects::eq`]) and a filter
//! ([`crate::effects::filter`]). The parameters [`super::FX_SLOT1`] and after
//! give the order. Each effect has an on parameter: the chain runs only the
//! effects that are on, in a list that changes only when an on or an order
//! parameter changes. The older synth had drive, chorus, delay and reverb in
//! this order: they keep their parameters and their sound.
//!
//! The Mod kit can move the main knobs ([`FX_TARGETS`]). The effects run
//! once for all voices: the modulation of the newest voice moves them once
//! for each control block.

use sounder_core::level::db_to_gain;

use super::frame::modulated_value;
use super::{
    CHORUS_DEPTH, CHORUS_MIX, CHORUS_ON, CHORUS_RATE, COMP_DEPTH, COMP_DOWN, COMP_GAIN, COMP_ON,
    COMP_TIME, COMP_UP, DELAY_FEEDBACK, DELAY_MIX, DELAY_ON, DELAY_SYNC, DELAY_TIME, DIST_MIX,
    DIST_MODE, DRIVE_AMOUNT, DRIVE_ON, EQ_HIGH_FREQ, EQ_HIGH_GAIN, EQ_LOW_FREQ, EQ_LOW_GAIN, EQ_ON,
    FLANGER_DEPTH, FLANGER_FEEDBACK, FLANGER_MIX, FLANGER_ON, FLANGER_RATE, FX_FILTER_CUTOFF,
    FX_FILTER_MIX, FX_FILTER_ON, FX_FILTER_RESONANCE, FX_FILTER_TYPE, FX_SLOT1, HYPER_DETUNE,
    HYPER_MIX, HYPER_ON, HYPER_RATE, HYPER_WIDTH, PARAM_COUNT, PARAMS, PHASER_DEPTH,
    PHASER_FEEDBACK, PHASER_FREQ, PHASER_MIX, PHASER_ON, PHASER_RATE, REVERB_DAMPING, REVERB_MIX,
    REVERB_ON, REVERB_SIZE,
};
use crate::approx;
use crate::device::Device;
use crate::effects::multiband::Crossover;
use crate::effects::reverb::Classic;
use crate::effects::{
    chorus, echo, ensemble, eq, filter, level_db, phaser, reverb, time_coefficient,
};
use crate::filter::SvfCoefficients;
use crate::param::ParamInfo;
use crate::transport::TransportInfo;
use crate::{Chorus, Echo, Ensemble, Eq, FilterEffect, Phaser};

/// The number of effects of the chain.
pub const FX_COUNT: usize = 10;

/// The effects of the chain: the steps of the order parameters and the default order.
pub const FX_NAMES: [&str; FX_COUNT] = [
    "Hyper",
    "Distortion",
    "Flanger",
    "Phaser",
    "Chorus",
    "Delay",
    "Compressor",
    "Reverb",
    "EQ",
    "Filter",
];

/// The modes of the distortion.
pub const DIST_MODES: [&str; 5] = ["Soft", "Tube", "Hard", "Fold", "Crush"];

/// The types of the filter effect.
pub const FX_FILTER_TYPES: [&str; 4] = ["Low-pass", "High-pass", "Band-pass", "Notch"];

/// An effect of the chain.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Fx {
    /// Detuned copies and a wide stereo image.
    #[default]
    Hyper,
    /// The drive of the older synth with more modes.
    Distortion,
    /// A short delay that the LFO moves.
    Flanger,
    /// All-pass stages that the LFO moves.
    Phaser,
    /// The chorus of the older synth.
    Chorus,
    /// The delay of the older synth.
    Delay,
    /// The multiband compressor in the style of OTT.
    Compressor,
    /// The reverb of the older synth.
    Reverb,
    /// A low and a high shelf.
    Eq,
    /// A resonant filter.
    Filter,
}

impl Fx {
    /// All effects in the order of [`FX_NAMES`].
    pub const ALL: [Fx; FX_COUNT] = [
        Fx::Hyper,
        Fx::Distortion,
        Fx::Flanger,
        Fx::Phaser,
        Fx::Chorus,
        Fx::Delay,
        Fx::Compressor,
        Fx::Reverb,
        Fx::Eq,
        Fx::Filter,
    ];

    /// Give the effect of a step of [`FX_NAMES`], or `None` out of range.
    pub fn from_step(step: f32) -> Option<Fx> {
        (step >= 0.0)
            .then(|| Self::ALL.get(step as usize).copied())
            .flatten()
    }

    /// Give the name for people.
    pub fn name(self) -> &'static str {
        FX_NAMES[self as usize]
    }

    /// Give the index of its on parameter.
    pub fn on_param(self) -> usize {
        fx_controls(self).0
    }
}

/// Give the on parameter and the knobs of effect `fx`, for the window and the console.
pub fn fx_controls(fx: Fx) -> (usize, &'static [usize]) {
    match fx {
        Fx::Hyper => (
            HYPER_ON,
            &[HYPER_RATE, HYPER_DETUNE, HYPER_WIDTH, HYPER_MIX],
        ),
        Fx::Distortion => (DRIVE_ON, &[DIST_MODE, DRIVE_AMOUNT, DIST_MIX]),
        Fx::Flanger => (
            FLANGER_ON,
            &[FLANGER_RATE, FLANGER_DEPTH, FLANGER_FEEDBACK, FLANGER_MIX],
        ),
        Fx::Phaser => (
            PHASER_ON,
            &[
                PHASER_RATE,
                PHASER_DEPTH,
                PHASER_FREQ,
                PHASER_FEEDBACK,
                PHASER_MIX,
            ],
        ),
        Fx::Chorus => (CHORUS_ON, &[CHORUS_RATE, CHORUS_DEPTH, CHORUS_MIX]),
        Fx::Delay => (
            DELAY_ON,
            &[DELAY_SYNC, DELAY_TIME, DELAY_FEEDBACK, DELAY_MIX],
        ),
        Fx::Compressor => (
            COMP_ON,
            &[COMP_DEPTH, COMP_TIME, COMP_UP, COMP_DOWN, COMP_GAIN],
        ),
        Fx::Reverb => (REVERB_ON, &[REVERB_SIZE, REVERB_DAMPING, REVERB_MIX]),
        Fx::Eq => (
            EQ_ON,
            &[EQ_LOW_FREQ, EQ_LOW_GAIN, EQ_HIGH_FREQ, EQ_HIGH_GAIN],
        ),
        Fx::Filter => (
            FX_FILTER_ON,
            &[
                FX_FILTER_TYPE,
                FX_FILTER_CUTOFF,
                FX_FILTER_RESONANCE,
                FX_FILTER_MIX,
            ],
        ),
    }
}

/// The parameters of the chain that the Mod kit can move. The first
/// [`LIVE`] of them the chain reads itself, the others go to the effects.
pub const FX_TARGETS: [usize; 18] = [
    DRIVE_AMOUNT,
    DIST_MIX,
    DELAY_MIX,
    COMP_DEPTH,
    HYPER_DETUNE,
    HYPER_MIX,
    FLANGER_DEPTH,
    FLANGER_MIX,
    PHASER_DEPTH,
    PHASER_FREQ,
    PHASER_MIX,
    CHORUS_MIX,
    DELAY_FEEDBACK,
    EQ_LOW_GAIN,
    EQ_HIGH_GAIN,
    FX_FILTER_CUTOFF,
    FX_FILTER_RESONANCE,
    REVERB_MIX,
];

/// The number of [`FX_TARGETS`] that the chain reads itself.
const LIVE: usize = 4;

/// The parameters that go to an effect: the parameter of the synth, the effect and its parameter.
const FORWARD: [(usize, Fx, usize); 30] = [
    (HYPER_RATE, Fx::Hyper, ensemble::RATE),
    (HYPER_DETUNE, Fx::Hyper, ensemble::AMOUNT),
    (HYPER_WIDTH, Fx::Hyper, ensemble::WIDTH),
    (HYPER_MIX, Fx::Hyper, ensemble::MIX),
    (FLANGER_RATE, Fx::Flanger, phaser::RATE),
    (FLANGER_DEPTH, Fx::Flanger, phaser::AMOUNT),
    (FLANGER_FEEDBACK, Fx::Flanger, phaser::FEEDBACK),
    (FLANGER_MIX, Fx::Flanger, phaser::MIX),
    (PHASER_RATE, Fx::Phaser, phaser::RATE),
    (PHASER_DEPTH, Fx::Phaser, phaser::AMOUNT),
    (PHASER_FREQ, Fx::Phaser, phaser::CENTER),
    (PHASER_FEEDBACK, Fx::Phaser, phaser::FEEDBACK),
    (PHASER_MIX, Fx::Phaser, phaser::MIX),
    (CHORUS_RATE, Fx::Chorus, chorus::RATE),
    (CHORUS_DEPTH, Fx::Chorus, chorus::DEPTH),
    (CHORUS_MIX, Fx::Chorus, chorus::MIX),
    (DELAY_SYNC, Fx::Delay, echo::SYNC),
    (DELAY_TIME, Fx::Delay, echo::TIME),
    (DELAY_FEEDBACK, Fx::Delay, echo::FEEDBACK),
    (REVERB_SIZE, Fx::Reverb, reverb::SIZE),
    (REVERB_DAMPING, Fx::Reverb, reverb::DAMPING),
    (REVERB_MIX, Fx::Reverb, reverb::MIX),
    (EQ_LOW_FREQ, Fx::Eq, eq::POINT[0].freq),
    (EQ_LOW_GAIN, Fx::Eq, eq::POINT[0].gain),
    (EQ_HIGH_FREQ, Fx::Eq, eq::POINT[3].freq),
    (EQ_HIGH_GAIN, Fx::Eq, eq::POINT[3].gain),
    (FX_FILTER_TYPE, Fx::Filter, filter::TYPE),
    (FX_FILTER_CUTOFF, Fx::Filter, filter::CUTOFF),
    (FX_FILTER_RESONANCE, Fx::Filter, filter::RESONANCE),
    (FX_FILTER_MIX, Fx::Filter, filter::MIX),
];

/// Give the order of the chain from the order parameters in `params`: a
/// step that is out of range or that comes again is left out, and the
/// effects that no place names come after the others in their default order.
pub fn chain_order(params: &[f32]) -> [Fx; FX_COUNT] {
    let mut order = [Fx::Hyper; FX_COUNT];
    let mut seen = [false; FX_COUNT];
    let mut count = 0;
    let named = (0..FX_COUNT).filter_map(|n| Fx::from_step(*params.get(FX_SLOT1 + n)?));
    for fx in named.chain(Fx::ALL) {
        if !seen[fx as usize] {
            seen[fx as usize] = true;
            order[count] = fx;
            count += 1;
        }
    }
    order
}

/// The effect chain. See the module documentation.
pub(super) struct Chain {
    hyper: Ensemble,
    flanger: Phaser,
    phaser: Phaser,
    chorus: Chorus,
    echo: Echo,
    ott: Ott,
    distortion: Distortion,
    reverb: Classic,
    eq: Eq,
    filter: FilterEffect,
    /// The effects that are on, in the order of the chain.
    active: [Fx; FX_COUNT],
    count: usize,
    /// Tells for each effect if its switch is on.
    on: [bool; FX_COUNT],
    /// Tells if the Mod kit moves the knobs: then [`Chain::values`] holds them.
    modulated: bool,
    /// The values of the [`FX_TARGETS`] with their modulation.
    values: [f32; FX_TARGETS.len()],
}

/// Give the parameter values of an effect: the defaults with `changes`.
fn values(params: &[ParamInfo], changes: &[(usize, f32)]) -> Vec<f32> {
    let mut list = crate::param::defaults(params);
    for (index, value) in changes {
        list[*index] = *value;
    }
    list
}

impl Chain {
    /// Make the chain for a sample rate in Hz with the parameter values
    /// `params` (all parameters of the synth). Call it outside the audio
    /// thread: the effects make their delay lines here.
    pub(super) fn new(sample_rate: f32, params: &[f32; PARAM_COUNT]) -> Self {
        let mut chain = Self {
            hyper: Ensemble::new(
                sample_rate,
                &values(&ensemble::PARAMS, &[(ensemble::MODE, 1.0)]),
            ),
            flanger: Phaser::new(
                sample_rate,
                &values(&phaser::PARAMS, &[(phaser::MODE, 1.0)]),
            ),
            phaser: Phaser::new(sample_rate, &values(&phaser::PARAMS, &[])),
            chorus: Chorus::new(sample_rate, &values(&chorus::PARAMS, &[])),
            echo: Echo::new(sample_rate, &values(&echo::PARAMS, &[(echo::MIX, 1.0)])),
            ott: Ott::new(sample_rate),
            distortion: Distortion::new(0.0, 0.0),
            reverb: Classic::new(sample_rate, &values(&reverb::CLASSIC_PARAMS, &[])),
            eq: Eq::new(sample_rate, &values(&eq::PARAMS, &[])),
            filter: FilterEffect::new(sample_rate, &values(&filter::PARAMS, &[])),
            active: [Fx::Hyper; FX_COUNT],
            count: 0,
            on: [false; FX_COUNT],
            modulated: false,
            values: [0.0; FX_TARGETS.len()],
        };
        for (index, value) in params.iter().enumerate() {
            if is_chain_param(index) {
                chain.set(index, *value, params);
            }
        }
        chain
    }

    /// Give the new target `value` of parameter `index` of the chain to its
    /// effect. `params` has the targets of all parameters (for the order and the on parameters).
    pub(super) fn set(&mut self, index: usize, value: f32, params: &[f32; PARAM_COUNT]) {
        if FORWARD.iter().any(|(i, ..)| *i == index) {
            self.forward(index, value);
        } else if index == COMP_TIME {
            self.ott.set_time(value);
        } else if let Some(fx) = Fx::ALL.into_iter().find(|fx| fx.on_param() == index) {
            // The state of an effect that is off has no use: it starts empty when it comes on.
            // The same value again keeps the echoes and the reverb.
            let was_on = std::mem::replace(&mut self.on[fx as usize], value > 0.0);
            if value > 0.0 && !was_on {
                self.reset_effect(fx);
            }
            self.update_order(params);
        } else if (FX_SLOT1..FX_SLOT1 + FX_COUNT).contains(&index) {
            self.update_order(params);
        }
    }

    /// Give the effect `fx` as a device, or `None` for the distortion and
    /// the compressor: the chain runs them itself.
    fn effect(&mut self, fx: Fx) -> Option<&mut dyn Device> {
        Some(match fx {
            Fx::Hyper => &mut self.hyper,
            Fx::Flanger => &mut self.flanger,
            Fx::Phaser => &mut self.phaser,
            Fx::Chorus => &mut self.chorus,
            Fx::Delay => &mut self.echo,
            Fx::Reverb => &mut self.reverb,
            Fx::Eq => &mut self.eq,
            Fx::Filter => &mut self.filter,
            Fx::Distortion | Fx::Compressor => return None,
        })
    }

    /// Clear the state of effect `fx`.
    fn reset_effect(&mut self, fx: Fx) {
        if fx == Fx::Compressor {
            self.ott.reset();
        } else if let Some(effect) = self.effect(fx) {
            effect.reset();
        }
    }

    /// Make the list of the effects that are on, in the order of the chain.
    fn update_order(&mut self, params: &[f32; PARAM_COUNT]) {
        self.count = 0;
        for fx in chain_order(params) {
            if params[fx.on_param()] > 0.0 {
                self.active[self.count] = fx;
                self.count += 1;
            }
        }
    }

    /// Tell if an effect that is on can hold sound after the input stops.
    pub(super) fn has_tail(&self) -> bool {
        self.active[..self.count]
            .iter()
            .any(|fx| *fx != Fx::Distortion)
    }

    /// Set the modulation of the [`FX_TARGETS`]: `mods` in the units of
    /// [`modulated_value`], `base` and `spans` the parameter values and
    /// spans of the synth.
    pub(super) fn set_mods(
        &mut self,
        mods: &[f32; FX_TARGETS.len()],
        base: &[f32; PARAM_COUNT],
        spans: &[f32; PARAM_COUNT],
    ) {
        for (n, (&index, &m)) in FX_TARGETS.iter().zip(mods).enumerate() {
            let value = modulated_value(index, base[index], spans[index], m);
            if n >= LIVE && (value != self.values[n] || !self.modulated) {
                self.forward(index, value);
            }
            self.values[n] = value;
        }
        self.modulated = true;
    }

    /// Stop the modulation: the effects get the values of `params` back.
    pub(super) fn clear_mods(&mut self, params: &[f32; PARAM_COUNT]) {
        if self.modulated {
            self.modulated = false;
            for &index in &FX_TARGETS[LIVE..] {
                self.forward(index, params[index]);
            }
        }
    }

    /// Give `value` of parameter `index` to its effect (see [`FORWARD`]).
    fn forward(&mut self, index: usize, value: f32) {
        if let Some((_, fx, param)) = FORWARD.iter().find(|(i, ..)| *i == index)
            && let Some(effect) = self.effect(*fx)
        {
            effect.set_param(*param, value);
        }
    }

    /// Give the value of target `n` (below [`LIVE`]) of [`FX_TARGETS`]: the
    /// modulated value, or the value of `base`.
    #[inline]
    fn live(&self, n: usize, base: &[f32; PARAM_COUNT]) -> f32 {
        if self.modulated {
            self.values[n]
        } else {
            base[FX_TARGETS[n]]
        }
    }

    /// Run the effects that are on over one frame. `base` has the current
    /// parameter values of the synth.
    pub(super) fn process(
        &mut self,
        mut left: f32,
        mut right: f32,
        base: &[f32; PARAM_COUNT],
    ) -> (f32, f32) {
        for n in 0..self.count {
            (left, right) = match self.active[n] {
                Fx::Distortion => {
                    let amount = self.live(0, base);
                    let mix = self.live(1, base);
                    self.distortion.set(base[DIST_MODE], amount);
                    self.distortion.process(mix, left, right)
                }
                Fx::Delay => {
                    let (l, r) = self.echo.process(left, right);
                    let mix = self.live(2, base);
                    (left + l * mix, right + r * mix)
                }
                Fx::Compressor => {
                    let depth = self.live(3, base);
                    let up = base[COMP_UP];
                    let down = base[COMP_DOWN];
                    let gain = base[COMP_GAIN];
                    self.ott.process(left, right, depth, up, down, gain)
                }
                fx => match self.effect(fx) {
                    Some(effect) => effect.process(left, right),
                    None => (left, right),
                },
            };
        }
        (left, right)
    }

    /// Give the tempo to the delay.
    pub(super) fn set_tempo(&mut self, bpm: f64) {
        self.echo.set_tempo(bpm);
    }

    /// Give the transport to the delay.
    pub(super) fn set_transport(&mut self, transport: &TransportInfo) {
        self.echo.set_tempo(transport.tempo);
    }

    /// Clear the state of all effects.
    pub(super) fn reset(&mut self) {
        for fx in Fx::ALL {
            self.reset_effect(fx);
        }
    }
}

/// Tell if parameter `index` belongs to the chain.
pub(super) fn is_chain_param(index: usize) -> bool {
    (DRIVE_ON..=REVERB_MIX).contains(&index) || (FX_SLOT1..PARAM_COUNT).contains(&index)
}

/// The distortion.
///
/// Each mode keeps the level of a full voice (a peak of 0.25). The soft
/// mode at the mix 1 is the drive of the older synth, sample for sample.
struct Distortion {
    /// The mode step and the amount (0 to 1) of the values below.
    mode: f32,
    amount: f32,
    gain: f32,
    /// The number of steps of the crush.
    levels: f32,
    makeup: f32,
}

impl Distortion {
    /// Make the distortion with mode step `mode` and `amount` (0 to 1).
    fn new(mode: f32, amount: f32) -> Self {
        let mut distortion = Self {
            mode,
            amount,
            gain: 1.0 + 15.0 * amount,
            // From 16 bits down to 2 bits.
            levels: 2.0_f32.powf(16.0 - 14.0 * amount),
            makeup: 1.0,
        };
        if (mode as usize) < 4 {
            distortion.makeup = 0.25 / distortion.shape(0.25).abs().max(0.01);
        }
        distortion
    }

    /// Set the mode and the amount. The same values cost only one test.
    fn set(&mut self, mode: f32, amount: f32) {
        if mode != self.mode || amount != self.amount {
            *self = Self::new(mode, amount);
        }
    }

    /// Give the curve of the mode at `x`, without the makeup gain.
    fn shape(&self, x: f32) -> f32 {
        match self.mode as usize {
            0 => approx::tanh(x * self.gain),
            1 => approx::tanh(x * self.gain + TUBE_BIAS) - approx::tanh(TUBE_BIAS),
            2 => (x * self.gain).clamp(-1.0, 1.0),
            3 => fold(x * self.gain),
            _ => (x * self.levels).round() / self.levels,
        }
    }

    /// Run one frame with the mix `mix` (0 to 1).
    fn process(&self, mix: f32, left: f32, right: f32) -> (f32, f32) {
        let l = self.shape(left) * self.makeup;
        let r = self.shape(right) * self.makeup;
        if mix < 1.0 {
            (left + (l - left) * mix, right + (r - right) * mix)
        } else {
            (l, r)
        }
    }
}

/// The bias of the tube mode of the distortion: the asymmetry gives even harmonics.
const TUBE_BIAS: f32 = 0.3;

/// Fold `x` back into -1 to 1 (a triangle folder).
fn fold(x: f32) -> f32 {
    let t = (x + 1.0) * 0.25;
    let t = t - t.floor();
    4.0 * (t - 0.5).abs() - 1.0
}

/// The crossovers of the compressor in Hz.
const OTT_SPLITS: [f32; 2] = [120.0, 2_500.0];

/// The level in dB over which a band of the compressor goes down.
const OTT_DOWN_THRESHOLD: f32 = -24.0;

/// The ratio of the downward compression at "Down" 1.
const OTT_DOWN_RATIO: f32 = 66.0;

/// The level in dB under which a band of the compressor goes up.
const OTT_UP_THRESHOLD: f32 = -36.0;

/// The ratio of the upward compression at "Up" 1.
const OTT_UP_RATIO: f32 = 4.0;

/// The largest lift of a band in dB.
const OTT_MAX_LIFT: f32 = 24.0;

/// Under this level in dB a band gets no lift: silence stays silence.
const OTT_GATE: f32 = -84.0;

/// A three-band compressor that pulls loud bands down and lifts quiet bands
/// up, in the style of OTT.
struct Ott {
    rate: f32,
    crossovers: [Crossover; 2],
    first: SvfCoefficients,
    second: SvfCoefficients,
    /// The peak level of each band (linear).
    envelopes: [f32; 3],
    attack: f32,
    release: f32,
}

impl Ott {
    fn new(rate: f32) -> Self {
        let mut ott = Self {
            rate,
            crossovers: [Crossover::default(); 2],
            first: SvfCoefficients::new(OTT_SPLITS[0], std::f32::consts::SQRT_2, rate),
            second: SvfCoefficients::new(OTT_SPLITS[1], std::f32::consts::SQRT_2, rate),
            envelopes: [0.0; 3],
            attack: 0.0,
            release: 0.0,
        };
        ott.set_time(PARAMS[COMP_TIME].default);
        ott
    }

    /// Set the attack and the release from `time` (0 fast to 1 slow).
    fn set_time(&mut self, time: f32) {
        self.attack = time_coefficient(0.000_5 + 0.01 * time, self.rate);
        self.release = time_coefficient(0.02 + 0.4 * time, self.rate);
    }

    fn reset(&mut self) {
        self.crossovers = [Crossover::default(); 2];
        self.envelopes = [0.0; 3];
    }

    /// Give the gain in dB of a band at `level` dB with the amounts `up` and `down`.
    fn band_gain(level: f32, up: f32, down: f32) -> f32 {
        if level > OTT_DOWN_THRESHOLD {
            (1.0 / OTT_DOWN_RATIO - 1.0) * (level - OTT_DOWN_THRESHOLD) * down
        } else if level < OTT_UP_THRESHOLD && level > OTT_GATE {
            let lift =
                ((OTT_UP_THRESHOLD - level) * (1.0 - 1.0 / OTT_UP_RATIO) * up).min(OTT_MAX_LIFT);
            // The lift fades in over 12 dB above the gate.
            lift * ((level - OTT_GATE) / 12.0).min(1.0)
        } else {
            0.0
        }
    }

    /// Compress one frame. `depth` mixes the compressed bands with the
    /// bands as they are, `gain` is the output gain in dB.
    fn process(
        &mut self,
        left: f32,
        right: f32,
        depth: f32,
        up: f32,
        down: f32,
        gain: f32,
    ) -> (f32, f32) {
        let lefts = self.crossovers[0].split(left, &self.first, &self.second);
        let rights = self.crossovers[1].split(right, &self.first, &self.second);
        let (mut dry, mut wet) = ((0.0, 0.0), (0.0, 0.0));
        for (band, envelope) in self.envelopes.iter_mut().enumerate() {
            let (l, r) = (lefts[band], rights[band]);
            let peak = l.abs().max(r.abs());
            let coefficient = if peak > *envelope {
                self.attack
            } else {
                self.release
            };
            *envelope = peak + coefficient * (*envelope - peak);
            let band_gain = db_to_gain(Self::band_gain(level_db(*envelope), up, down));
            dry = (dry.0 + l, dry.1 + r);
            wet = (wet.0 + l * band_gain, wet.1 + r * band_gain);
        }
        let output = db_to_gain(gain);
        (
            (dry.0 + (wet.0 - dry.0) * depth) * output,
            (dry.1 + (wet.1 - dry.1) * depth) * output,
        )
    }
}

#[cfg(test)]
mod tests;
