//! A phaser and flanger with an LFO that runs free or follows the tempo.
//!
//! - Phaser: a row of first-order all-pass filters. Their common frequency
//!   moves up to two octaves around "Center". The mix with the dry signal
//!   gives the moving notches.
//! - Flanger: a short delay (the period of "Center") that the LFO moves.
//!
//! The feedback goes from the wet output back to the input. "Spread" shifts
//! the LFO of the right side.
//!
//! A new mode, a new number of stages and a new shape of the LFO fade in 10 ms. [`Response`]
//! has the curve with the notches for the pictures.

use std::f32::consts::{LN_2, PI};

use super::side_lfo::{LfoWave, SideLfo, Tap};
use super::swap::{Swap, blend};
use super::{FractionalDelay, Ramps, flush_tiny, mix};
use crate::device::Device;
use crate::lfo::{LfoShape, SYNC_NAMES};
use crate::param::{ParamInfo, Unit};
use crate::trace::{Movement, TracePoint};
use crate::transport::TransportInfo;

mod response;

pub use response::Response;

/// The parameter index of the mode.
pub const MODE: usize = 0;
/// The parameter index of the free LFO rate.
pub const RATE: usize = 1;
/// The parameter index of the LFO sync step.
pub const SYNC: usize = 2;
/// The parameter index of the modulation amount.
pub const AMOUNT: usize = 3;
/// The parameter index of the center frequency.
pub const CENTER: usize = 4;
/// The parameter index of the feedback.
pub const FEEDBACK: usize = 5;
/// The parameter index of the number of all-pass stages.
pub const STAGES: usize = 6;
/// The parameter index of the phase offset of the right LFO.
pub const SPREAD: usize = 7;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 8;
/// The parameter index of the shape of the LFO.
pub const SHAPE: usize = 9;

/// The octaves that the LFO moves the frequency up and down at the full amount.
pub const OCTAVES: f32 = 2.0;

const OLD_COUNT: usize = 9;
const COUNT: usize = OLD_COUNT + 1;

/// The number of all-pass stages of each stage step.
const STAGE_COUNTS: [usize; 5] = [2, 4, 6, 8, 12];

/// The most stages.
const MAX_STAGES: usize = 12;

/// The time in seconds of a jump of the LFO: without it a square clicks.
const EDGE_SECONDS: f32 = 0.003;

const OLD: [ParamInfo; OLD_COUNT] = [
    ParamInfo::stepped("Mode", &["Phaser", "Flanger"], 0),
    ParamInfo::log("Rate", 0.01, 10.0, 0.5, Unit::Hertz),
    ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
    ParamInfo::linear("Amount", 0.0, 1.0, 0.6, Unit::Percent),
    ParamInfo::log("Center", 100.0, 8_000.0, 800.0, Unit::Hertz),
    ParamInfo::linear("Feedback", -0.95, 0.95, 0.5, Unit::Percent),
    ParamInfo::stepped("Stages", &["2", "4", "6", "8", "12"], 1),
    ParamInfo::linear("Spread", 0.0, 180.0, 90.0, Unit::Suffix("°")),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::Percent),
];

/// The parameters of the phaser and flanger before project version 45. The modules of
/// the patches keep them.
pub static OLD_PARAMS: [ParamInfo; OLD_COUNT] = OLD;

/// The parameters of the phaser and flanger. The first ones are [`OLD_PARAMS`].
pub static PARAMS: [ParamInfo; COUNT] = [
    OLD[MODE],
    OLD[RATE],
    OLD[SYNC],
    OLD[AMOUNT],
    OLD[CENTER],
    OLD[FEEDBACK],
    OLD[STAGES],
    OLD[SPREAD],
    OLD[MIX],
    ParamInfo::stepped("Shape", &LfoShape::NAMES, 0),
];

/// The part that makes the wet sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A row of so many all-pass stages.
    Stages(usize),
    /// A short delay.
    Flanger,
}

impl Kind {
    /// Give the kind for the values of the mode and of the stages.
    fn new(mode: f32, stages: f32) -> Self {
        if mode < 0.5 {
            Self::Stages(STAGE_COUNTS[(stages as usize).min(STAGE_COUNTS.len() - 1)])
        } else {
            Self::Flanger
        }
    }

    fn of(ramps: &Ramps<COUNT>) -> Self {
        Self::new(ramps.get(MODE), ramps.get(STAGES))
    }

    fn stages(self) -> usize {
        match self {
            Self::Stages(count) => count,
            Self::Flanger => 0,
        }
    }
}

/// Give the coefficient of the all-pass stages for a frequency in Hz.
#[inline]
fn coefficient(frequency: f32, rate: f32) -> f32 {
    let t = (PI * frequency.min(rate * 0.45) / rate).tan();
    (t - 1.0) / (t + 1.0)
}

/// Give the frequency of the stages or of the delay in Hz for an LFO value.
#[inline]
fn moved(center: f32, lfo: f32, amount: f32) -> f32 {
    center * (OCTAVES * lfo * amount * LN_2).exp()
}

/// Give the longest delay of the flanger in frames: the period of the lowest
/// center, two octaves down.
fn line_frames(rate: f32) -> usize {
    (4.0 * rate / PARAMS[CENTER].min) as usize + 4
}

/// The phaser and flanger.
#[derive(Debug, Clone)]
pub struct Phaser {
    rate: f32,
    ramps: Ramps<COUNT>,
    kind: Swap<Kind>,
    /// The state of each all-pass stage of each side.
    stages: [[f32; MAX_STAGES]; 2],
    lines: [FractionalDelay; 2],
    feedback: [f32; 2],
    lfo: SideLfo,
    /// Tells if the mode, the stages or the shape changed since the last frame.
    is_changed: bool,
    /// The LFO and the frequencies of now.
    now: Movement,
    tap: Tap,
}

impl Phaser {
    /// Make a phaser and flanger for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let frames = line_frames(rate);
        let ramps = Ramps::new(&PARAMS, params, rate);
        let wave = wave(&ramps);
        Self {
            rate,
            kind: Swap::new(Kind::of(&ramps), rate),
            stages: [[0.0; MAX_STAGES]; 2],
            lines: [FractionalDelay::new(frames), FractionalDelay::new(frames)],
            feedback: [0.0; 2],
            lfo: SideLfo::new(3, wave, edges(&wave), rate),
            is_changed: false,
            now: Movement::NONE,
            tap: Tap::default(),
            ramps,
        }
    }

    /// Change the mode and the stages at once if `is_old`: a device of an older project
    /// whose mode or stages something moves keeps its samples.
    pub fn keep_jumps(mut self, is_old: bool) -> Self {
        self.kind.set_soft(!is_old);
        self
    }

    /// Go to the kind and the wave of the values.
    fn follow_steps(&mut self) {
        let wave = wave(&self.ramps);
        self.lfo.go_to(wave, edges(&wave));
        let kind = Kind::of(&self.ramps);
        if kind != self.kind.now {
            if self.kind.is_soft() {
                self.prepare(kind);
            }
            self.kind.go_to(kind);
        }
    }

    /// Clear the parts that only the new kind needs: they have an old sound.
    fn prepare(&mut self, kind: Kind) {
        if kind == Kind::Flanger {
            self.lines.iter_mut().for_each(FractionalDelay::clear);
        }
        let used = self.kind.now.stages();
        for side in &mut self.stages {
            side[used..].fill(0.0);
        }
    }

    /// Give the output of a row of stages for the coefficient `a`: after the first `counts.0`
    /// stages and after the first `counts.1` ones. The larger number is the second one.
    #[inline]
    fn run_stages(&mut self, side: usize, x: f32, a: f32, counts: (usize, usize)) -> (f32, f32) {
        // A first-order all-pass: y = a x + s, s = x - a y.
        let run = |x: f32, stages: &mut [f32]| {
            stages.iter_mut().fold(x, |signal, state| {
                let y = a * signal + *state;
                *state = flush_tiny(signal - a * y);
                y
            })
        };
        let (few, more) = self.stages[side][..counts.1].split_at_mut(counts.0);
        let first = run(x, few);
        (first, run(first, more))
    }

    /// Give the delayed sample of one side and write `x` into its line.
    #[inline]
    fn run_line(&mut self, side: usize, x: f32, frequency: f32) -> f32 {
        let out = self.lines[side].read(self.rate / frequency).0;
        self.lines[side].write(x, 0.0);
        out
    }

    /// Give the wet sample of one side at a frequency. `part` is the level of the
    /// next kind during a fade.
    #[inline]
    fn wet(&mut self, side: usize, input: f32, frequency: f32, part: Option<f32>) -> f32 {
        let x = input + self.ramps.get(FEEDBACK) * self.feedback[side];
        let out = match (self.kind.now, self.kind.next.zip(part)) {
            (Kind::Stages(count), None) => {
                let a = coefficient(frequency, self.rate);
                self.run_stages(side, x, a, (0, count)).1
            }
            (Kind::Flanger, None) => self.run_line(side, x, frequency),
            (Kind::Stages(from), Some((Kind::Stages(to), part))) => {
                let a = coefficient(frequency, self.rate);
                let counts = (from.min(to), from.max(to));
                let (few, many) = self.run_stages(side, x, a, counts);
                let (old, new) = if from < to { (few, many) } else { (many, few) };
                blend(old, new, part)
            }
            (now, Some((next, part))) => {
                let count = now.stages().max(next.stages());
                let a = coefficient(frequency, self.rate);
                let phased = self.run_stages(side, x, a, (0, count)).1;
                // The line of a new flanger is empty: its input fades in, so its
                // sound does not start with a step.
                let is_new = next == Kind::Flanger;
                let input = if is_new { x * part } else { x };
                let flanged = self.run_line(side, input, frequency);
                blend(phased, flanged, if is_new { part } else { 1.0 - part })
            }
        };
        self.feedback[side] = flush_tiny(out);
        out
    }
}

/// Give the wave of the LFO.
fn wave(ramps: &Ramps<COUNT>) -> LfoWave {
    LfoWave::Fixed(LfoShape::from_step(ramps.get(SHAPE)))
}

/// Give the time of the edges of a wave.
fn edges(wave: &LfoWave) -> f32 {
    if wave.has_edges() { EDGE_SECONDS } else { 0.0 }
}

impl Device for Phaser {
    fn set_param(&mut self, index: usize, value: f32) {
        let old = self.ramps.target_of(index);
        self.ramps.set(index, value);
        // The automation sets a value again at each read.
        if matches!(index, MODE | STAGES | SHAPE) {
            self.is_changed |= self.ramps.target_of(index) != old;
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        // A change waits for the end of the fade that runs.
        if self.is_changed && !self.kind.is_fading() && !self.lfo.is_fading() {
            self.is_changed = false;
            self.follow_steps();
        }
        let part = self.kind.advance();
        let (rate, sync) = (self.ramps.get(RATE), self.ramps.get(SYNC));
        let spread = self.ramps.get(SPREAD) / 360.0;
        self.now.lfo = self.lfo.next([0.0, spread], rate, sync);
        let (center, amount) = (self.ramps.get(CENTER), self.ramps.get(AMOUNT));
        self.now.cutoff = self.now.lfo.map(|lfo| moved(center, lfo, amount));
        let wet = (
            self.wet(0, left, self.now.cutoff[0], part),
            self.wet(1, right, self.now.cutoff[1], part),
        );
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        self.tap.read(frames);
        for frame in frames {
            *frame = self.process(frame.0, frame.1);
        }
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.lfo.set_transport(transport);
    }

    fn set_traced(&mut self, on: bool) {
        self.tap.set(on);
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        let phase = self.lfo.phase();
        self.tap.take(seconds, Movement { phase, ..self.now })
    }

    fn reset(&mut self) {
        self.stages = [[0.0; MAX_STAGES]; 2];
        for line in &mut self.lines {
            line.clear();
        }
        self.feedback = [0.0; 2];
    }
}

#[cfg(test)]
mod tests;
