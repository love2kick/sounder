//! An equalizer with up to 8 free points.
//!
//! Each point has a type (bell, shelf, notch, low cut or high cut), a
//! frequency, a gain, a quality and a state: no point, off or on. The
//! parameters 0 to 10 are the parameters of the EQ with four fixed bands that
//! older projects have: the bands are the points 1 to 4. Their defaults give
//! the same sound, bit for bit.
//!
//! A point that is not on runs no filter. A change of the state or of the type
//! has a fade of 10 ms ([`Switch`]), so it has no click.

use sounder_core::level::db_to_gain;

use super::Ramps;
use super::biquad::{Biquad, BiquadShape, CUT_SECTIONS, Turn, cut_qs, process_series};
use crate::device::Device;
use crate::param::{ParamInfo, Snap, Unit};
use crate::smoothed::Switch;

/// The number of points.
pub const POINTS: usize = 8;

/// The quality of a shelf without a peak and of a cut with a flat pass band.
const FLAT_Q: f32 = 0.707;

/// The level in dB of a cut with a flat pass band at its frequency.
const CUT_DB: f32 = -3.01;

/// The exponent of [`cut_factor`]: the highest quality (8) gives a factor of
/// 4, so a steep cut stays usable.
const CUT_EXPONENT: f32 = 0.571;

/// Give the factor of a quality on the sharpest biquad of a cut: 1 at [`FLAT_Q`].
fn cut_factor(q: f32) -> f32 {
    let part = q / FLAT_Q;
    if part > 1.0 {
        part.powf(CUT_EXPONENT)
    } else {
        part
    }
}

/// The number of parameters.
const COUNT: usize = 41;

/// The number of parameters of the EQ with four bands.
const OLD_COUNT: usize = 11;

/// The parameter index of the output gain.
pub const OUTPUT: usize = 10;

/// The index that selects the point to listen to: 0 for the full sound, 1 to
/// [`POINTS`] for a point. It is not a parameter of [`PARAMS`]: no project
/// has it.
pub const LISTEN: usize = COUNT;

/// The state of a place without a point.
pub const STATE_NONE: f32 = 0.0;
/// The state of a point that is off.
pub const STATE_OFF: f32 = 1.0;
/// The state of a point that is on.
pub const STATE_ON: f32 = 2.0;

/// The names of the states.
const STATES: &[&str] = &["None", "Off", "On"];

/// The names of the types, in the order of [`PointType::ALL`].
const TYPES: &[&str] = &[
    "Bell",
    "Low shelf",
    "High shelf",
    "Notch",
    "Low cut 12",
    "Low cut 24",
    "Low cut 48",
    "High cut 12",
    "High cut 24",
    "High cut 48",
];

/// The type of a point. The number of a cut is its slope in dB per octave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointType {
    /// Boost or cut a band around the frequency.
    Bell,
    /// Boost or cut the frequencies below the frequency.
    LowShelf,
    /// Boost or cut the frequencies above the frequency.
    HighShelf,
    /// Remove a narrow band around the frequency.
    Notch,
    /// Remove the frequencies below the frequency, 12 dB per octave.
    LowCut12,
    /// Remove the frequencies below the frequency, 24 dB per octave.
    LowCut24,
    /// Remove the frequencies below the frequency, 48 dB per octave.
    LowCut48,
    /// Remove the frequencies above the frequency, 12 dB per octave.
    HighCut12,
    /// Remove the frequencies above the frequency, 24 dB per octave.
    HighCut24,
    /// Remove the frequencies above the frequency, 48 dB per octave.
    HighCut48,
}

impl PointType {
    /// All types, in the order of the parameter steps.
    pub const ALL: [Self; 10] = [
        Self::Bell,
        Self::LowShelf,
        Self::HighShelf,
        Self::Notch,
        Self::LowCut12,
        Self::LowCut24,
        Self::LowCut48,
        Self::HighCut12,
        Self::HighCut24,
        Self::HighCut48,
    ];

    /// Give the type of a parameter value.
    pub fn from_value(value: f32) -> Self {
        let step = (value.max(0.0).round() as usize).min(Self::ALL.len() - 1);
        Self::ALL[step]
    }

    /// Give the parameter value of the type.
    pub const fn value(self) -> f32 {
        self as u8 as f32
    }

    /// Give the name for people.
    pub fn name(self) -> &'static str {
        TYPES[self as usize]
    }

    /// Tell if the type uses the gain. A cut and a notch do not.
    pub fn has_gain(self) -> bool {
        matches!(self, Self::Bell | Self::LowShelf | Self::HighShelf)
    }

    /// Give the quality of a new point of the type.
    pub fn default_q(self) -> f32 {
        match self {
            Self::Bell | Self::Notch => 1.0,
            _ => FLAT_Q,
        }
    }

    /// Give the level in dB where the handle of a point without a gain is for
    /// a quality. For a cut it is the level of its curve at its frequency.
    pub fn q_level(self, q: f32) -> f32 {
        if self.cut().is_some() {
            CUT_DB + 20.0 * cut_factor(q).log10()
        } else {
            20.0 * q.log10()
        }
    }

    /// Give the quality for a level of the handle: the inverse of [`Self::q_level`].
    pub fn q_at_level(self, db: f32) -> f32 {
        if self.cut().is_none() {
            return db_to_gain(db);
        }
        let factor = db_to_gain(db - CUT_DB);
        let part = if factor > 1.0 {
            factor.powf(1.0 / CUT_EXPONENT)
        } else {
            factor
        };
        FLAT_Q * part
    }

    /// Give the shape and the number of the biquads of a cut, or `None`.
    fn cut(self) -> Option<(BiquadShape, usize)> {
        Some(match self {
            Self::LowCut12 => (BiquadShape::HighPass, 1),
            Self::LowCut24 => (BiquadShape::HighPass, 2),
            Self::LowCut48 => (BiquadShape::HighPass, 4),
            Self::HighCut12 => (BiquadShape::LowPass, 1),
            Self::HighCut24 => (BiquadShape::LowPass, 2),
            Self::HighCut48 => (BiquadShape::LowPass, 4),
            _ => return None,
        })
    }
}

/// The parameter indices of one point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointParams {
    /// The frequency in Hz.
    pub freq: usize,
    /// The gain in dB.
    pub gain: usize,
    /// The quality.
    pub q: usize,
    /// The type (see [`PointType`]).
    pub kind: usize,
    /// The state ([`STATE_NONE`], [`STATE_OFF`] or [`STATE_ON`]).
    pub state: usize,
}

impl PointParams {
    /// All indices of the point.
    pub fn all(&self) -> [usize; 5] {
        [self.freq, self.gain, self.q, self.kind, self.state]
    }
}

/// The parameter indices of the points 1 to 8.
pub const POINT: [PointParams; POINTS] = [
    indices(0, 1, 11, 13, 17),
    indices(2, 3, 4, 14, 18),
    indices(5, 6, 7, 15, 19),
    indices(8, 9, 12, 16, 20),
    indices(21, 22, 23, 24, 25),
    indices(26, 27, 28, 29, 30),
    indices(31, 32, 33, 34, 35),
    indices(36, 37, 38, 39, 40),
];

const fn indices(freq: usize, gain: usize, q: usize, kind: usize, state: usize) -> PointParams {
    PointParams {
        freq,
        gain,
        q,
        kind,
        state,
    }
}

/// Give the point (from 0) that has parameter `index`, or `None` for the output.
pub fn point_of(index: usize) -> Option<usize> {
    POINT.iter().position(|point| point.all().contains(&index))
}

/// Make the parameters of a point in the order of [`PointParams`].
macro_rules! point {
    ($n:literal, $hz:expr, $q:expr, $kind:expr, $state:expr) => {
        [
            ParamInfo::log(
                concat!("Point ", $n, " freq"),
                20.0,
                20_000.0,
                $hz,
                Unit::Hertz,
            )
            .in_group(concat!("Point ", $n)),
            ParamInfo::linear(
                concat!("Point ", $n, " gain"),
                -18.0,
                18.0,
                0.0,
                Unit::Decibels,
            )
            .in_group(concat!("Point ", $n)),
            ParamInfo::log(concat!("Point ", $n, " Q"), 0.3, 8.0, $q, Unit::None)
                .snapping(Snap::Q)
                .in_group(concat!("Point ", $n)),
            ParamInfo::stepped(concat!("Point ", $n, " type"), TYPES, $kind as u8)
                .in_group(concat!("Point ", $n)),
            ParamInfo::stepped(concat!("Point ", $n, " state"), STATES, $state)
                .in_group(concat!("Point ", $n)),
        ]
    };
}

/// Put the parameters of the points at their indices.
const fn all_params() -> [ParamInfo; COUNT] {
    let points = [
        point!(1, 100.0, FLAT_Q, PointType::LowShelf, 2),
        point!(2, 500.0, 1.0, PointType::Bell, 2),
        point!(3, 3_000.0, 1.0, PointType::Bell, 2),
        point!(4, 8_000.0, FLAT_Q, PointType::HighShelf, 2),
        point!(5, 1_000.0, 1.0, PointType::Bell, 0),
        point!(6, 1_000.0, 1.0, PointType::Bell, 0),
        point!(7, 1_000.0, 1.0, PointType::Bell, 0),
        point!(8, 1_000.0, 1.0, PointType::Bell, 0),
    ];
    let output = ParamInfo::linear("Output", -18.0, 18.0, 0.0, Unit::Decibels);
    let mut list = [output; COUNT];
    let mut n = 0;
    while n < POINTS {
        let place = POINT[n];
        let [freq, gain, q, kind, state] = points[n];
        list[place.freq] = freq;
        list[place.gain] = gain;
        list[place.q] = q;
        list[place.kind] = kind;
        list[place.state] = state;
        n += 1;
    }
    list
}

/// The parameters of the equalizer.
pub static PARAMS: [ParamInfo; COUNT] = all_params();

/// The parameters of the EQ with four fixed bands of older projects, with
/// their old names and ranges. The EQ module of Sounder Patch has them.
pub static OLD_PARAMS: [ParamInfo; OLD_COUNT] = OLD;

const OLD: [ParamInfo; OLD_COUNT] = [
    ParamInfo::log("Low freq", 20.0, 1_000.0, 100.0, Unit::Hertz),
    ParamInfo::linear("Low gain", -18.0, 18.0, 0.0, Unit::Decibels),
    ParamInfo::log("Mid 1 freq", 50.0, 10_000.0, 500.0, Unit::Hertz),
    ParamInfo::linear("Mid 1 gain", -18.0, 18.0, 0.0, Unit::Decibels),
    ParamInfo::log("Mid 1 Q", 0.3, 8.0, 1.0, Unit::None).snapping(Snap::Q),
    ParamInfo::log("Mid 2 freq", 200.0, 16_000.0, 3_000.0, Unit::Hertz),
    ParamInfo::linear("Mid 2 gain", -18.0, 18.0, 0.0, Unit::Decibels),
    ParamInfo::log("Mid 2 Q", 0.3, 8.0, 1.0, Unit::None).snapping(Snap::Q),
    ParamInfo::log("High freq", 1_000.0, 20_000.0, 8_000.0, Unit::Hertz),
    ParamInfo::linear("High gain", -18.0, 18.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Output", -18.0, 18.0, 0.0, Unit::Decibels),
];

/// The parameters of an EQ of an older project whose frequencies a modulator
/// or a MIDI controller moves: [`PARAMS`] with the old frequency ranges of the
/// points 1 to 4. A modulator and a controller move a value as a part of its
/// range, so the old range keeps the sound.
pub static OLD_RANGE_PARAMS: [ParamInfo; COUNT] = {
    let mut list = all_params();
    let mut n = 0;
    while n < OLD_COUNT {
        list[n].min = OLD[n].min;
        list[n].max = OLD[n].max;
        n += 1;
    }
    list
};

/// Give the index of a parameter by its name from before the free points,
/// for example 2 for `Mid 1 freq`. Upper and lower case are the same. A
/// parameter list `infos` that is not the one of the EQ gives `None`.
pub fn old_name(infos: &[ParamInfo], name: &str) -> Option<usize> {
    if infos.len() != COUNT || infos[0].name != PARAMS[0].name {
        return None;
    }
    OLD.iter()
        .position(|info| info.name.eq_ignore_ascii_case(name))
}

/// The points of a new EQ with 3 points: the frequency and the type.
const START_3: &[(f32, PointType)] = &[
    (100.0, PointType::LowShelf),
    (1_000.0, PointType::Bell),
    (8_000.0, PointType::HighShelf),
];

/// The points of a new EQ with 5 points.
const START_5: &[(f32, PointType)] = &[
    (80.0, PointType::LowShelf),
    (250.0, PointType::Bell),
    (1_000.0, PointType::Bell),
    (4_000.0, PointType::Bell),
    (10_000.0, PointType::HighShelf),
];

/// Give the values of a flat EQ that starts with 3 or 5 `points`. Another
/// number gives 5.
pub fn start_values(points: usize) -> Vec<f32> {
    let mut values = crate::param::defaults(&PARAMS);
    let start = if points == 3 { START_3 } else { START_5 };
    for (n, place) in POINT.iter().enumerate() {
        values[place.state] = STATE_NONE;
        if let Some((hz, kind)) = start.get(n) {
            values[place.freq] = *hz;
            values[place.q] = kind.default_q();
            values[place.kind] = kind.value();
            values[place.state] = STATE_ON;
        }
    }
    values
}

/// The filter that a place in the EQ runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// The filter of a point.
    Point(PointType),
    /// The filter to listen to a point: the range that the point changes.
    Listen(PointType),
}

/// The biquads of one filter.
#[derive(Debug, Clone, Copy)]
struct Sections {
    all: [Biquad; CUT_SECTIONS],
    /// The number of biquads in use.
    count: usize,
}

impl Sections {
    /// Make a filter that changes nothing.
    fn new() -> Self {
        Self {
            all: [Biquad::new(); CUT_SECTIONS],
            count: 0,
        }
    }

    /// Set the coefficients. The filter memory stays.
    ///
    /// The engine and the curve of the window both use it.
    fn set(&mut self, shape: Shape, hz: f32, q: f32, gain_db: f32, rate: f32) {
        let (biquad, q) = match shape {
            Shape::Point(kind) => match kind {
                PointType::Bell => (BiquadShape::Peak, q),
                PointType::LowShelf => (BiquadShape::LowShelf, q),
                PointType::HighShelf => (BiquadShape::HighShelf, q),
                PointType::Notch => (BiquadShape::Notch, q),
                _ => return self.set_cut(kind, hz, q, rate),
            },
            Shape::Listen(kind) => match kind {
                PointType::Bell | PointType::Notch => (BiquadShape::BandPass, q),
                PointType::LowShelf
                | PointType::LowCut12
                | PointType::LowCut24
                | PointType::LowCut48 => (BiquadShape::LowPass, FLAT_Q),
                _ => (BiquadShape::HighPass, FLAT_Q),
            },
        };
        self.count = 1;
        self.all[0].set(biquad, hz, q, gain_db, rate);
    }

    /// Set the coefficients of a cut. The quality changes the section with the
    /// highest quality: at [`FLAT_Q`] the pass band is flat.
    fn set_cut(&mut self, kind: PointType, hz: f32, q: f32, rate: f32) {
        let Some((shape, count)) = kind.cut() else {
            return;
        };
        let factor = cut_factor(q);
        let qs = cut_qs(count);
        self.count = count;
        for (n, (section, q)) in self.all.iter_mut().zip(qs).enumerate() {
            let q = if n + 1 == count { q * factor } else { *q };
            section.set(shape, hz, q, 0.0, rate);
        }
    }

    fn active(&self) -> &[Biquad] {
        &self.all[..self.count]
    }

    fn active_mut(&mut self) -> &mut [Biquad] {
        &mut self.all[..self.count]
    }

    /// Filter one stereo frame.
    fn process(&mut self, frame: (f32, f32)) -> (f32, f32) {
        self.active_mut()
            .iter_mut()
            .fold(frame, |frame, section| section.process(frame.0, frame.1))
    }

    /// Give the gain as a power factor at a point of the frequency axis.
    fn power(&self, turn: &Turn) -> f64 {
        self.active().iter().map(|s| s.power(turn)).product()
    }
}

/// A filter with a fade for its state and its type.
#[derive(Debug, Clone, Copy)]
struct Filter {
    sections: Sections,
    /// The shape that runs, and the point (from 0) that has its values.
    running: (Shape, usize),
    /// The shape and the point that must run, or `None` for off.
    wanted: Option<(Shape, usize)>,
    switch: Switch,
}

impl Filter {
    /// Make a filter that is off.
    fn new(rate: f32) -> Self {
        Self {
            sections: Sections::new(),
            running: (Shape::Point(PointType::Bell), 0),
            wanted: None,
            switch: Switch::new(false, rate),
        }
    }

    /// Choose what the filter must run. A filter that runs something else
    /// fades out first.
    fn want(&mut self, wanted: Option<(Shape, usize)>) {
        self.wanted = wanted;
        if !self.switch.is_off() {
            self.switch.set(wanted == Some(self.running));
        }
    }

    /// Set the coefficients from the values of the point.
    fn tune(&mut self, ramps: &Ramps<COUNT>, rate: f32) {
        let (shape, point) = self.running;
        let place = &POINT[point];
        let (hz, q) = (ramps.get(place.freq), ramps.get(place.q));
        self.sections.set(shape, hz, q, ramps.get(place.gain), rate);
    }

    /// Start what the filter must run if it is off. Tell if the filter
    /// still changes after this frame.
    fn start(&mut self, ramps: &Ramps<COUNT>, rate: f32) -> bool {
        if self.switch.is_off()
            && let Some(wanted) = self.wanted
        {
            self.running = wanted;
            for section in &mut self.sections.all {
                section.reset();
            }
            self.tune(ramps, rate);
            self.switch.set(true);
        }
        self.switch.is_fading()
    }

    /// Filter one frame of `input` and mix it over `dry` with the level of the fade.
    fn process(&mut self, input: (f32, f32), dry: (f32, f32)) -> (f32, f32) {
        if self.switch.is_off() {
            return dry;
        }
        let wet = self.sections.process(input);
        if self.switch.is_full() {
            return wet;
        }
        super::mix(dry, wet, self.switch.next_level())
    }
}

/// The equalizer.
#[derive(Debug, Clone)]
pub struct Eq {
    rate: f32,
    ramps: Ramps<COUNT>,
    points: [Filter; POINTS],
    /// The filter to listen to one point.
    listen: Filter,
    /// Tells if a filter fades, waits for its start, or if the user listens to a point.
    switching: bool,
    /// The output gain as a factor, from the output value in dB.
    output: f32,
}

impl Eq {
    /// Make an equalizer for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let mut eq = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            points: [Filter::new(rate); POINTS],
            listen: Filter::new(rate),
            switching: false,
            output: 1.0,
        };
        eq.output = db_to_gain(eq.ramps.get(OUTPUT));
        for n in 0..POINTS {
            let wanted = eq.wanted(n);
            let filter = &mut eq.points[n];
            filter.want(wanted);
            filter.start(&eq.ramps, rate);
            filter.switch = Switch::new(wanted.is_some(), rate);
        }
        eq
    }

    /// Give what the filter of point `n` must run.
    fn wanted(&self, n: usize) -> Option<(Shape, usize)> {
        let place = &POINT[n];
        let kind = PointType::from_value(self.ramps.get(place.kind));
        (self.ramps.get(place.state) == STATE_ON).then_some((Shape::Point(kind), n))
    }

    /// Listen to the point `number` (from 1), or to the full sound.
    fn listen_to(&mut self, number: f32) {
        let point = (number.max(0.0) as usize)
            .checked_sub(1)
            .filter(|n| *n < POINTS);
        self.listen.want(point.map(|n| {
            let kind = PointType::from_value(self.ramps.get(POINT[n].kind));
            (Shape::Listen(kind), n)
        }));
        self.switching = true;
    }

    /// Tell if a value or a filter changes from frame to frame.
    fn is_moving(&self) -> bool {
        self.switching || !self.ramps.is_idle()
    }

    /// Process one frame while a value or a filter changes.
    fn moving_frame(&mut self, input: (f32, f32)) -> (f32, f32) {
        let mut changed = 0_u64;
        self.ramps.advance_each(|index, _| changed |= 1 << index);
        if changed != 0 {
            if changed & (1 << OUTPUT) != 0 {
                self.output = db_to_gain(self.ramps.get(OUTPUT));
            }
            for filter in self.points.iter_mut().chain([&mut self.listen]) {
                let place = &POINT[filter.running.1];
                let own = 1 << place.freq | 1 << place.gain | 1 << place.q;
                if changed & own != 0 && !filter.switch.is_off() {
                    filter.tune(&self.ramps, self.rate);
                }
            }
        }
        if self.switching {
            // A filter to listen keeps this path: it needs the input of each frame.
            self.switching = false;
            for filter in self.points.iter_mut().chain([&mut self.listen]) {
                self.switching |= filter.start(&self.ramps, self.rate);
            }
            self.switching |= !self.listen.switch.is_off();
        }
        let mut frame = input;
        for filter in &mut self.points {
            frame = filter.process(frame, frame);
        }
        frame = (frame.0 * self.output, frame.1 * self.output);
        self.listen.process(input, frame)
    }
}

impl Device for Eq {
    fn at_rest(&self) -> bool {
        // The filters decay to silence: the engine skips blocks only after
        // silence longer than the latency of the device.
        true
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        let clear = |filter: &Filter| {
            filter.switch.is_off() || filter.sections.active().iter().all(Biquad::is_clear)
        };
        !self.is_moving() && self.points.iter().all(clear)
    }

    /// Change parameter `index`, or the point to listen to ([`LISTEN`]).
    fn set_param(&mut self, index: usize, value: f32) {
        if index == LISTEN {
            self.listen_to(value);
        } else if self.ramps.set(index, value)
            && let Some(point) = point_of(index)
            && (index == POINT[point].kind || index == POINT[point].state)
        {
            let wanted = self.wanted(point);
            if self.points[point].wanted != wanted {
                self.points[point].want(wanted);
                self.switching = true;
            }
        }
    }

    /// Set all parameters. A new project state ends the listening.
    fn set_params(&mut self, params: &[f32]) {
        for (index, value) in params.iter().enumerate() {
            self.set_param(index, *value);
        }
        self.listen_to(0.0);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut frame = [(left, right)];
        self.process_frames(&mut frame);
        frame[0]
    }

    fn process_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        let mut frames = [(0.0, 0.0); 64];
        for (left, right) in left
            .chunks_mut(frames.len())
            .zip(right.chunks_mut(frames.len()))
        {
            let frames = &mut frames[..left.len()];
            for ((frame, l), r) in frames.iter_mut().zip(&*left).zip(&*right) {
                *frame = (*l, *r);
            }
            self.process_frames(frames);
            for ((frame, l), r) in frames.iter().zip(left).zip(right) {
                (*l, *r) = *frame;
            }
        }
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        let mut settled = 0;
        while settled < frames.len() && self.is_moving() {
            frames[settled] = self.moving_frame(frames[settled]);
            settled += 1;
        }
        let frames = &mut frames[settled..];
        let running = self.points.iter_mut().filter(|f| f.switch.is_full());
        process_series(running.flat_map(|f| f.sections.active_mut()), frames);
        for frame in frames {
            *frame = (frame.0 * self.output, frame.1 * self.output);
        }
    }

    fn reset(&mut self) {
        for filter in self.points.iter_mut().chain([&mut self.listen]) {
            for section in &mut filter.sections.all {
                section.reset();
            }
        }
    }
}

/// The curve of an equalizer: the gain in dB over the frequency, from the
/// coefficients that the engine uses. The window draws it.
#[derive(Debug, Clone)]
pub struct Response {
    rate: f32,
    points: [Sections; POINTS],
    on: [bool; POINTS],
    output: f32,
}

impl Response {
    /// Make the curve for the values `params` (a missing value has its
    /// default) at a sample rate in Hz. It has the target values, without the ramps.
    pub fn new(params: &[f32], rate: f32) -> Self {
        let value = |index: usize| {
            PARAMS[index].clamp(params.get(index).copied().unwrap_or(PARAMS[index].default))
        };
        Self {
            rate,
            points: POINT.map(|place| {
                let mut sections = Sections::new();
                let shape = Shape::Point(PointType::from_value(value(place.kind)));
                let (hz, q) = (value(place.freq), value(place.q));
                sections.set(shape, hz, q, value(place.gain), rate);
                sections
            }),
            on: POINT.map(|place| value(place.state) == STATE_ON),
            output: value(OUTPUT),
        }
    }

    /// Give the gain of all points that are on and of the output in dB at a frequency in Hz.
    pub fn db(&self, hz: f32) -> f32 {
        let turn = Turn::new(hz, self.rate);
        let points = self.points.iter().zip(self.on).filter(|(_, on)| *on);
        self.output + power_db(points.map(|(point, _)| point.power(&turn)).product())
    }

    /// Give the gain of point `n` (from 0) alone in dB, also if it is off.
    pub fn point_db(&self, n: usize, hz: f32) -> f32 {
        power_db(self.points[n].power(&Turn::new(hz, self.rate)))
    }
}

/// Give a power factor in dB, at least -200 dB (a notch removes its frequency).
fn power_db(power: f64) -> f32 {
    (10.0 * power.max(1e-20).log10()) as f32
}

#[cfg(test)]
mod tests;
