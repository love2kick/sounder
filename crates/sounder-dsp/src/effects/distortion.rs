//! A distortion with up to 4 bands. Each band has its own gate, dynamics,
//! feedback, type, drive, filter, level, width, pan and mix.
//!
//! The input goes through a crossover ([`Splits`]). Each band goes through a
//! curve ([`Curve`]) at twice the sample rate, a DC blocker, a gain that keeps
//! the level, a filter, and its width, level and pan. A gate, dynamics and a
//! feedback ([`dynamics`]) can work before the curve. All paths have a delay of
//! [`LATENCY`] whole frames: a band without distortion is the band of the
//! input, and the dry signal of each mix has the phase of the bands.
//!
//! Values change in steps of [`PART`] frames with a line between them. A
//! change of a type, of a state or of the number of bands has a fade
//! ([`Switch`]). A device that is at rest does none of this work.

use sounder_core::level::db_to_gain;

use super::crossover::{BandParts, Crossover, MAX_BANDS, MAX_SPLITS, Splits};
use super::{OnePole, Ramps, level_db};
use crate::device::Device;
use crate::filter::{Svf, SvfCoefficients};
use crate::oversample::{self, BlockOversampler2x, FrameDelay, PART};
use crate::pan::constant_power_pan;
use crate::param::{ParamInfo, Unit};
use crate::smoothed::Switch;
use dynamics::{Dynamics, Feedback, Gate};

mod curve;
mod dynamics;

pub use curve::{Curve, Kind};

/// The highest number of bands.
pub const BANDS: usize = MAX_BANDS;

/// The parameter index of the gain before the crossover.
pub const INPUT: usize = 0;
/// The parameter index of the output gain.
pub const OUTPUT: usize = 1;
/// The parameter index of the dry and wet mix of the device.
pub const MIX: usize = 2;
/// The parameter index of the number of bands: value 0 is one band.
pub const COUNT: usize = 3;
/// The parameter index of the first split. The others follow it.
pub const SPLIT: usize = 4;

/// The number of parameters of one band in the first list: from the state to
/// the mix.
const SOUND_PARAMS: usize = 11;

/// The number of parameters of one band in the second list: from the gate to
/// the width. It comes after the first list of all bands: project files have the indices.
const SHAPING_PARAMS: usize = 8;

/// The number of parameters of one band.
const BAND_PARAMS: usize = SOUND_PARAMS + SHAPING_PARAMS;

/// The index of the first parameter of the second list.
const SHAPING: usize = SPLIT + MAX_SPLITS + BANDS * SOUND_PARAMS;

/// The number of parameters.
const PARAM_COUNT: usize = SHAPING + BANDS * SHAPING_PARAMS;

/// The index that selects the band to listen to: 0 for the full sound, 1 to
/// [`BANDS`] for a band. It is not a parameter of [`PARAMS`]: no project has it.
pub const SOLO: usize = PARAM_COUNT;

/// The index that selects the band whose level [`Device::display_value`]
/// gives: 0 for none, 1 to [`BANDS`] for a band. No project has it.
pub const WATCH: usize = PARAM_COUNT + 1;

/// The state of a band that distorts.
pub const STATE_ON: f32 = 0.0;
/// The state of a band that lets its part of the input through.
pub const STATE_BYPASS: f32 = 1.0;
/// The state of a band without a sound.
pub const STATE_MUTE: f32 = 2.0;

/// The latency in frames.
pub const LATENCY: u32 = oversample::LATENCY as u32;

/// The cutoff of the DC blockers in Hz.
const DC_CUTOFF: f32 = 10.0;

/// The time in seconds in which the shown level falls to about 1/3.
const WATCH_SECONDS: f32 = 0.25;

const COUNTS: &[&str] = &["1", "2", "3", "4"];
const STATES: &[&str] = &["On", "Bypass", "Mute"];
const FILTERS: &[&str] = &["Off", "Low pass", "High pass", "Band pass"];

/// The filter after the curve of a band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    /// No filter.
    Off,
    /// Keep the frequencies below the cutoff.
    LowPass,
    /// Keep the frequencies above the cutoff.
    HighPass,
    /// Keep a range around the cutoff (0 dB at the cutoff).
    BandPass,
}

impl FilterKind {
    /// Give the filter of a parameter value.
    pub fn from_value(value: f32) -> Self {
        match value.max(0.0).round() as usize {
            0 => Self::Off,
            1 => Self::LowPass,
            2 => Self::HighPass,
            _ => Self::BandPass,
        }
    }
}

/// The parameter indices of one band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandParams {
    /// The state ([`STATE_ON`], [`STATE_BYPASS`] or [`STATE_MUTE`]).
    pub state: usize,
    /// The type (see [`Kind`]).
    pub kind: usize,
    /// The gain before the curve in dB.
    pub drive: usize,
    /// The shape of the curve, from 0 to 1.
    pub shape: usize,
    /// The offset before the curve, from -1 to 1.
    pub bias: usize,
    /// The filter after the curve (see [`FilterKind`]).
    pub filter: usize,
    /// The cutoff of the filter in Hz.
    pub cutoff: usize,
    /// The quality of the filter.
    pub resonance: usize,
    /// The level in dB.
    pub level: usize,
    /// The pan, from -1 to 1.
    pub pan: usize,
    /// The dry and wet mix of the band.
    pub mix: usize,
    /// The threshold of the gate in dB. The lowest value turns the gate off.
    pub gate: usize,
    /// The amount of the gate, from -1 (removes the loud parts) to 1.
    pub gate_amount: usize,
    /// The time in seconds in which the gate closes.
    pub gate_release: usize,
    /// The dynamics before the curve, from -1 (lifts quiet parts) to 1 (sharp attacks).
    pub dynamics: usize,
    /// The part of the output that goes back to the input.
    pub feedback: usize,
    /// The frequency in Hz at which the feedback rings.
    pub feedback_freq: usize,
    /// The channels of the feedback, from -1 (crossed) over 0 (mono) to 1 (stereo).
    pub spread: usize,
    /// The width of the stereo image: 0 is mono, 1 leaves it as it is.
    pub width: usize,
}

impl BandParams {
    const fn new(n: usize) -> Self {
        let first = SPLIT + MAX_SPLITS + n * SOUND_PARAMS;
        let shaping = SHAPING + n * SHAPING_PARAMS;
        Self {
            state: first,
            kind: first + 1,
            drive: first + 2,
            shape: first + 3,
            bias: first + 4,
            filter: first + 5,
            cutoff: first + 6,
            resonance: first + 7,
            level: first + 8,
            pan: first + 9,
            mix: first + 10,
            gate: shaping,
            gate_amount: shaping + 1,
            gate_release: shaping + 2,
            dynamics: shaping + 3,
            feedback: shaping + 4,
            feedback_freq: shaping + 5,
            spread: shaping + 6,
            width: shaping + 7,
        }
    }

    /// All indices of the band.
    pub fn all(&self) -> [usize; BAND_PARAMS] {
        std::array::from_fn(|n| match n.checked_sub(SOUND_PARAMS) {
            None => self.state + n,
            Some(n) => self.gate + n,
        })
    }
}

/// The parameter indices of the bands 1 to 4.
pub const BAND: [BandParams; BANDS] = [
    BandParams::new(0),
    BandParams::new(1),
    BandParams::new(2),
    BandParams::new(3),
];

/// Give the band (from 0) that has parameter `index`, or `None` for a
/// parameter of the device.
pub fn band_of(index: usize) -> Option<usize> {
    BAND.iter().position(|band| band.all().contains(&index))
}

/// Give the number of bands of a value of [`COUNT`].
pub fn bands_of_value(value: f32) -> usize {
    (value.max(0.0).round() as usize + 1).min(BANDS)
}

/// Make the parameters of a band in the order of [`BandParams::all`].
macro_rules! band {
    ($n:literal, $kind:expr) => {{
        const GROUP: &str = concat!("Band ", $n);
        const fn dec(name: &'static str, min: f32, max: f32, default: f32) -> ParamInfo {
            ParamInfo::linear(name, min, max, default, Unit::Decibels).in_group(GROUP)
        }
        const fn part(name: &'static str, min: f32, default: f32) -> ParamInfo {
            ParamInfo::linear(name, min, 1.0, default, Unit::Percent).in_group(GROUP)
        }
        [
            ParamInfo::stepped(concat!("Band ", $n, " state"), STATES, 0).in_group(GROUP),
            ParamInfo::stepped(concat!("Band ", $n, " type"), curve::KINDS, $kind as u8)
                .in_group(GROUP),
            dec(concat!("Band ", $n, " drive"), -12.0, 48.0, 12.0),
            part(concat!("Band ", $n, " shape"), 0.0, 0.0),
            part(concat!("Band ", $n, " bias"), -1.0, 0.0),
            ParamInfo::stepped(concat!("Band ", $n, " filter"), FILTERS, 0).in_group(GROUP),
            ParamInfo::log(
                concat!("Band ", $n, " cutoff"),
                20.0,
                20_000.0,
                8_000.0,
                Unit::Hertz,
            )
            .in_group(GROUP),
            ParamInfo::log(
                concat!("Band ", $n, " resonance"),
                0.5,
                8.0,
                0.707,
                Unit::None,
            )
            .in_group(GROUP),
            dec(concat!("Band ", $n, " level"), -36.0, 12.0, 0.0),
            part(concat!("Band ", $n, " pan"), -1.0, 0.0),
            part(concat!("Band ", $n, " mix"), 0.0, 1.0),
            dec(concat!("Band ", $n, " gate"), -80.0, 0.0, -80.0),
            part(concat!("Band ", $n, " gate amount"), -1.0, 1.0),
            ParamInfo::log(
                concat!("Band ", $n, " gate release"),
                0.005,
                2.0,
                0.1,
                Unit::Seconds,
            )
            .in_group(GROUP),
            part(concat!("Band ", $n, " dynamics"), -1.0, 0.0),
            ParamInfo::linear(
                concat!("Band ", $n, " feedback"),
                0.0,
                0.95,
                0.0,
                Unit::Percent,
            )
            .in_group(GROUP),
            ParamInfo::log(
                concat!("Band ", $n, " feedback freq"),
                16.0,
                1_024.0,
                110.0,
                Unit::Hertz,
            )
            .in_group(GROUP),
            part(concat!("Band ", $n, " feedback spread"), -1.0, 0.0),
            ParamInfo::linear(concat!("Band ", $n, " width"), 0.0, 2.0, 1.0, Unit::Percent)
                .in_group(GROUP),
        ]
    }};
}

const fn split(name: &'static str, hz: f32) -> ParamInfo {
    ParamInfo::log(name, 40.0, 16_000.0, hz, Unit::Hertz).in_group(MAIN)
}

const fn gain(name: &'static str) -> ParamInfo {
    ParamInfo::linear(name, -24.0, 24.0, 0.0, Unit::Decibels).in_group(MAIN)
}

/// The group of the parameters of the device.
const MAIN: &str = "Main";

/// The parameters of the distortion.
pub static PARAMS: [ParamInfo; PARAM_COUNT] = {
    let mut list = [gain("Input"); PARAM_COUNT];
    list[OUTPUT] = gain("Output");
    list[MIX] = ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent).in_group(MAIN);
    list[COUNT] = ParamInfo::stepped("Bands", COUNTS, 1).in_group(MAIN);
    list[SPLIT] = split("Split 1", 150.0);
    list[SPLIT + 1] = split("Split 2", 1_200.0);
    list[SPLIT + 2] = split("Split 3", 5_000.0);
    let bands = [
        band!(1, Kind::Clean),
        band!(2, Kind::Soft),
        band!(3, Kind::Soft),
        band!(4, Kind::Soft),
    ];
    let mut n = 0;
    while n < BANDS * BAND_PARAMS {
        let (band, place) = (n / BAND_PARAMS, n % BAND_PARAMS);
        let index = if place < SOUND_PARAMS {
            BAND[band].state + place
        } else {
            BAND[band].gate + place - SOUND_PARAMS
        };
        list[index] = bands[band][place];
        n += 1;
    }
    list
};

/// The samples of both channels of a part of a block.
type Stereo = [[f32; PART]; 2];

/// A bit for each parameter that moved.
type Changes = u128;

/// A gain that goes from one value to another in a line over [`PART`] frames.
#[derive(Debug, Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
}

impl Glide {
    fn at(value: f32) -> Self {
        Self {
            from: value,
            to: value,
        }
    }

    /// End the line: the value stays.
    fn settle(&mut self) {
        self.from = self.to;
    }

    fn is_zero(&self) -> bool {
        self.from == 0.0 && self.to == 0.0
    }

    /// Give the value of each frame from `start` frames after the start of the line.
    #[inline]
    fn values(self, start: usize) -> impl Fn(usize) -> f32 {
        let step = (self.to - self.from) / PART as f32;
        move |frame| self.from + step * (start + frame + 1) as f32
    }

    /// Give the values of the frames from `start` frames after the start of the line.
    fn line(self, start: usize) -> [f32; PART] {
        if self.from == self.to {
            [self.to; PART]
        } else {
            std::array::from_fn(self.values(start))
        }
    }

    /// Multiply samples. The gain 1 does not change them.
    fn apply(self, start: usize, samples: &mut [f32]) {
        if self.from != self.to {
            let value = self.values(start);
            for (frame, x) in samples.iter_mut().enumerate() {
                *x *= value(frame);
            }
        } else if self.to != 1.0 {
            samples.iter_mut().for_each(|x| *x *= self.to);
        }
    }

    /// Add samples to `sum` with this gain.
    fn add(self, start: usize, samples: &[f32], sum: &mut [f32]) {
        if self.from != self.to {
            let value = self.values(start);
            for (frame, (sum, x)) in sum.iter_mut().zip(samples).enumerate() {
                *sum += x * value(frame);
            }
        } else if self.to != 0.0 {
            for (sum, x) in sum.iter_mut().zip(samples) {
                *sum += x * self.to;
            }
        }
    }
}

/// The parts of a band that a fade must change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Voicing {
    kind: Kind,
    filter: FilterKind,
}

/// The state of one channel of a band.
#[derive(Debug, Clone, Copy, Default)]
struct Chain {
    oversampler: BlockOversampler2x,
    /// The last output of a curve with a slew limit.
    slewed: f32,
    dc: OnePole,
    filter: Svf,
    /// The delay of a clean band whose input is not the one of the dry path.
    clean: FrameDelay,
}

impl Chain {
    fn is_clear(&self) -> bool {
        self.oversampler.is_clear()
            && crate::silence::is_silent(self.slewed)
            && self.dc.is_clear()
            && self.filter.is_clear()
            && self.clean.is_clear()
    }

    /// Run the curve on a part. During a change of the curve both curves run.
    #[inline(never)]
    fn distort(&mut self, tone: &Tone, start: usize, part: &mut [f32]) {
        let [old, new] = tone.curves;
        let slewed = &mut self.slewed;
        self.oversampler.process(part, |first, second| {
            if old == new {
                new.map(first);
                new.map(second);
            } else {
                let place = Glide { from: 0.0, to: 1.0 }.values(start);
                for samples in [&mut *first, &mut *second] {
                    let mut before = [0.0; PART];
                    let before = &mut before[..samples.len()];
                    before.copy_from_slice(samples);
                    old.map(before);
                    new.map(samples);
                    for (frame, (y, before)) in samples.iter_mut().zip(before).enumerate() {
                        *y = *before + (*y - *before) * place(frame);
                    }
                }
            }
            if let Some(step) = tone.slew {
                for (first, second) in first.iter_mut().zip(second) {
                    for y in [first, second] {
                        *slewed += (*y - *slewed).clamp(-step, step);
                        *y = *slewed;
                    }
                }
            }
        });
        for x in part {
            *x = self.dc.high(*x, tone.dc);
        }
    }

    fn filter(&mut self, tone: &Tone, part: &mut [f32]) {
        let c = &tone.filter;
        match tone.running.filter {
            FilterKind::Off => {}
            FilterKind::LowPass => {
                part.iter_mut()
                    .for_each(|x| *x = self.filter.process_with(*x, c).low);
            }
            FilterKind::HighPass => {
                part.iter_mut()
                    .for_each(|x| *x = self.filter.process_with(*x, c).high);
            }
            FilterKind::BandPass => {
                part.iter_mut()
                    .for_each(|x| *x = self.filter.process_with(*x, c).band * c.k);
            }
        }
    }
}

/// The values of the sound of a band, the same for both channels.
#[derive(Debug, Clone, Copy)]
struct Tone {
    running: Voicing,
    /// The curve at the start and at the end of the part.
    curves: [Curve; 2],
    slew: Option<f32>,
    drive: Glide,
    /// The gain that keeps the level.
    compensation: Glide,
    filter: SvfCoefficients,
    dc: f32,
    /// The part of the distorted signal: under 1 during a change of the type.
    voiced: Glide,
}

/// One band.
#[derive(Debug, Clone)]
struct Band {
    index: BandParams,
    delays: [FrameDelay; 2],
    chains: [Chain; 2],
    tone: Tone,
    /// The fade of a change of the type or of the filter.
    voice: Switch,
    /// The fades of the states: not bypassed, not muted, and not silent for a solo.
    engaged: Switch,
    sounding: Switch,
    heard: Switch,
    /// The gain of each channel of the distorted signal, with level, pan and mix.
    wet: [Glide; 2],
    /// The gain of the band input in the output.
    dry: Glide,
    /// The gain of the band input in the dry signal of the device.
    through: Glide,
    gate: Gate,
    dynamics: Dynamics,
    feedback: Feedback,
    /// The gain of the difference of the channels.
    width: Glide,
    /// Tells if the gate, the dynamics or the feedback run.
    shaping: bool,
    /// The peak of the last part before the drive, if the band is shaping and
    /// the window shows its level.
    peak: f32,
    watched: bool,
}

impl Band {
    fn new(n: usize, rate: f32) -> Self {
        let on = Switch::new(true, rate);
        let running = Voicing {
            kind: Kind::Clean,
            filter: FilterKind::Off,
        };
        Self {
            index: BAND[n],
            delays: [FrameDelay::new(); 2],
            chains: [Chain::default(); 2],
            tone: Tone {
                running,
                curves: [Curve::new(running.kind, 0.0, 0.0); 2],
                slew: None,
                drive: Glide::at(1.0),
                compensation: Glide::at(1.0),
                filter: SvfCoefficients::default(),
                dc: OnePole::coefficient(DC_CUTOFF, rate),
                voiced: Glide::at(1.0),
            },
            voice: on,
            engaged: on,
            sounding: on,
            heard: on,
            wet: [Glide::at(1.0); 2],
            dry: Glide::at(0.0),
            through: Glide::at(1.0),
            gate: Gate::new(rate),
            dynamics: Dynamics::new(rate),
            feedback: Feedback::new(rate, &BAND[n]),
            width: Glide::at(1.0),
            shaping: false,
            peak: 0.0,
            watched: false,
        }
    }

    /// Give what the parameters want the band to run.
    fn wanted(&self, ramps: &Ramps<PARAM_COUNT>) -> Voicing {
        Voicing {
            kind: Kind::from_value(ramps.get(self.index.kind)),
            filter: FilterKind::from_value(ramps.get(self.index.filter)),
        }
    }

    /// Tell if the distorted signal is a part of the output: its chain runs.
    fn is_active(&self) -> bool {
        ![self.engaged, self.sounding, self.heard]
            .iter()
            .any(Switch::is_off)
    }

    /// Tell if a fade runs or waits.
    fn is_fading(&self, ramps: &Ramps<PARAM_COUNT>) -> bool {
        [self.voice, self.engaged, self.sounding, self.heard]
            .iter()
            .any(Switch::is_fading)
            || self.is_active()
                && (self.wanted(ramps) != self.tone.running
                    || self.gate.is_leaving()
                    || self.feedback.is_gliding())
    }

    /// Set the values for the end of the next part. `changed` has a bit for
    /// each parameter that moved. `solo` tells if a solo of another band
    /// silences this one. With `fresh` nobody hears the band now: it starts
    /// again without fades.
    fn plan(
        &mut self,
        ramps: &Ramps<PARAM_COUNT>,
        (changed, solo, fresh): (Changes, bool, bool),
        rate: f32,
    ) {
        let index = self.index;
        let state = ramps.get(index.state);
        let was_active = self.is_active() && !fresh;
        for (switch, on) in [
            (&mut self.engaged, state != STATE_BYPASS),
            (&mut self.sounding, state != STATE_MUTE),
            (&mut self.heard, !solo),
        ] {
            if fresh {
                *switch = Switch::new(on, rate);
            }
            switch.set(on);
        }
        let wanted = self.wanted(ramps);
        let mut starts = false;
        if self.is_active() {
            if !was_active {
                self.voice = Switch::new(true, rate);
                starts = true;
            } else if self.voice.is_off() {
                self.voice.set(true);
                starts = true;
            } else {
                self.voice.set(wanted == self.tone.running);
            }
        }
        if starts {
            self.tone.running = wanted;
            self.chains = [Chain::default(); 2];
        }
        self.tone.plan(ramps, index, (changed, starts), rate);
        if self.is_active() {
            self.shape(ramps, (changed, starts, !was_active, fresh), rate);
        }
        self.width.to = ramps.get(index.width);

        let voiced = self.voice.skip(PART);
        let sound = self.sounding.skip(PART) * self.heard.skip(PART);
        let mix = ramps.get(index.mix) * self.engaged.skip(PART);
        let level = db_to_gain(ramps.get(index.level)) * mix * sound;
        let (left, right) = constant_power_pan(ramps.get(index.pan));
        let targets = [
            (&mut self.tone.voiced, voiced),
            (&mut self.dry, (1.0 - mix) * sound),
            (&mut self.through, self.heard.skip(0)),
        ];
        for (glide, value) in targets {
            glide.to = value;
        }
        for (glide, pan) in self.wet.iter_mut().zip([left, right]) {
            glide.to = level * pan;
        }
        if fresh {
            self.settle();
        }
    }

    /// Tell if the gate, the dynamics or the feedback have something to do.
    fn is_shaping(&self) -> bool {
        self.gate.running || self.dynamics.is_on() || self.feedback.is_on()
    }

    /// Set the values of the gate, the dynamics and the feedback for the end
    /// of the next part. `cleared` tells that the chains are new, `starts` that the band
    /// did not run before, `fresh` that the sound starts from silence.
    fn shape(
        &mut self,
        ramps: &Ramps<PARAM_COUNT>,
        (changed, cleared, starts, fresh): (Changes, bool, bool, bool),
        rate: f32,
    ) {
        let index = &self.index;
        let gate = [index.gate, index.gate_amount, index.gate_release];
        let gate_moved = starts || gate.iter().any(|n| changed & 1 << n != 0);
        self.gate.plan(ramps, index, (gate_moved, fresh), rate);
        self.dynamics.plan(ramps.get(index.dynamics), starts);
        if fresh {
            self.dynamics.rest();
        }
        self.feedback.plan(ramps, index, starts);
        let shaping = self.is_shaping();
        if shaping && (cleared || !self.shaping) {
            // A clean band goes on with the frames that wait in the dry path.
            for (chain, delay) in self.chains.iter_mut().zip(&self.delays) {
                chain.clean = *delay;
            }
        }
        self.shaping = shaping;
    }

    /// End the lines of all values.
    fn settle(&mut self) {
        let Tone {
            curves,
            drive,
            compensation,
            voiced,
            ..
        } = &mut self.tone;
        curves[0] = curves[1];
        for glide in [drive, compensation, voiced] {
            glide.settle();
        }
        let others = [
            &mut self.dry,
            &mut self.through,
            &mut self.width,
            &mut self.dynamics.amount,
            &mut self.feedback.amount,
            &mut self.feedback.spread,
            &mut self.feedback.delay,
        ];
        for glide in self.wet.iter_mut().chain(others) {
            glide.settle();
        }
        // The parts that end here keep no sound: else the band never gets silent.
        if self.shaping && self.tone.running.kind == Kind::Clean && !self.feedback.is_on() {
            self.chains
                .iter_mut()
                .for_each(|c| c.dc = OnePole::default());
        }
        if self.shaping && !self.is_shaping() {
            self.shaping = false;
            self.chains.iter_mut().for_each(|c| c.clean.reset());
        }
    }

    /// Process a part. `input` is the band of the crossover for each channel
    /// in use, `peaks` the levels of the input of the device, `out` the sum of
    /// the bands, `through` the dry signal of the device.
    fn process(
        &mut self,
        (input, peaks, start, frames): (&Stereo, &[f32; PART], usize, usize),
        mono: bool,
        out: &mut Stereo,
        through: Option<&mut Stereo>,
    ) {
        let used = if mono { 1 } else { 2 };
        let mut dry: Stereo = [[0.0; PART]; 2];
        for ((delay, input), dry) in self.delays.iter_mut().zip(input).zip(&mut dry).take(used) {
            delay.process(&input[..frames], &mut dry[..frames]);
        }
        let mut wet = dry;
        let active = self.is_active() || self.wet.iter().any(|glide| !glide.is_zero());
        if active && self.shaping {
            self.shaped((input, &peaks[..frames], start), &mut wet[..used]);
        } else if active {
            let channels = self.chains.iter_mut().zip(input).zip(&mut wet);
            for ((chain, input), wet) in channels.take(used) {
                let wet = &mut wet[..frames];
                self.tone.process(chain, &input[..frames], start, wet);
            }
        }
        if mono {
            dry[1] = dry[0];
            wet[1] = wet[0];
        } else if active && (self.width.from != 1.0 || self.width.to != 1.0) {
            dynamics::widen(&mut wet, &self.width.line(start));
        }
        for (channel, out) in out.iter_mut().enumerate() {
            let out = &mut out[..frames];
            self.dry.add(start, &dry[channel], out);
            self.wet[channel].add(start, &wet[channel], out);
        }
        if let Some(through) = through {
            for (dry, through) in dry.iter().zip(through) {
                self.through.add(start, dry, &mut through[..frames]);
            }
        }
    }

    /// Process a part with the gate, the dynamics and the feedback. `wet` has
    /// the delayed band input of the channels in use at the start.
    ///
    /// The feedback needs the output from one delay before. A short delay
    /// divides the part: the output is there when the next piece needs it.
    #[inline(never)]
    fn shaped(&mut self, (input, peaks, start): (&Stereo, &[f32], usize), wet: &mut [[f32; PART]]) {
        let (used, frames) = (wet.len(), peaks.len());
        let has_feedback = self.feedback.is_on();
        let mut out: Stereo = [[0.0; PART]; 2];
        let mut opens = [1.0; PART];
        let mut done = 0;
        self.peak = 0.0;
        while done < frames {
            let rest = frames - done;
            let count = if has_feedback {
                self.feedback.room(rest)
            } else {
                rest
            };
            let (at, place) = (start + done, done..done + count);
            let mut buffer: Stereo = [[0.0; PART]; 2];
            let piece = &mut buffer[..used];
            for (piece, input) in piece.iter_mut().zip(input) {
                piece[..count].copy_from_slice(&input[place.clone()]);
            }
            if has_feedback {
                (self.feedback).add(at, piece, &mut opens[place.clone()]);
            }
            if self.gate.running {
                self.gate.apply(&peaks[place.clone()], piece);
            }
            if self.dynamics.is_on() {
                self.dynamics.apply(at, count, piece);
            }
            if self.watched {
                let samples = piece.iter().flat_map(|piece| &piece[..count]);
                self.peak = samples.fold(self.peak, |peak, x| peak.max(x.abs()));
            }

            for ((chain, piece), out) in self.chains.iter_mut().zip(&*piece).zip(&mut out) {
                self.tone
                    .distort(chain, &piece[..count], at, &mut out[place.clone()]);
            }
            if has_feedback {
                for (chain, (tap, out)) in self.chains.iter_mut().zip(piece.iter_mut().zip(&out)) {
                    tap[..count].copy_from_slice(&out[place.clone()]);
                    if self.tone.running.kind == Kind::Clean {
                        // The other types have no DC. A loop would make it 20 times as large.
                        for x in &mut tap[..count] {
                            *x = chain.dc.high(*x, self.tone.dc);
                        }
                    }
                }
                let voiced = self.tone.voiced;
                let taps = piece.iter_mut().map(|tap| &mut tap[..count]);
                self.feedback.write(at, voiced, taps);
            }
            done += count;
        }
        for ((chain, out), wet) in self.chains.iter_mut().zip(&mut out).zip(wet) {
            let (out, wet) = (&mut out[..frames], &mut wet[..frames]);
            chain.filter(&self.tone, out);
            self.tone.fade(start, out, wet);
            wet.copy_from_slice(out);
            if has_feedback {
                // The loop rings at a full level until it ends: the output fades with it.
                wet.iter_mut().zip(&opens).for_each(|(x, open)| *x *= open);
            }
        }
    }

    /// Tell if the band holds only silence in the channels in use.
    fn is_clear(&self, used: usize) -> bool {
        self.delays[..used].iter().all(FrameDelay::is_clear)
            && (!self.is_active()
                || self.chains[..used].iter().all(Chain::is_clear)
                    && (!self.feedback.is_on() || self.feedback.is_clear()))
    }

    /// Tell if no state of the band moves on in silence.
    fn at_rest(&self) -> bool {
        !self.is_active()
            || self.gate.at_rest() && self.dynamics.at_rest() && self.feedback.at_rest()
    }

    /// Move the parts that run on over frames of silence.
    fn idle(&mut self, frames: usize) {
        if self.is_active() {
            self.gate.idle(frames);
            self.dynamics.idle(frames);
            self.feedback.idle(frames);
            self.peak = 0.0;
        }
    }

    fn reset(&mut self) {
        self.delays = [FrameDelay::new(); 2];
        self.chains = [Chain::default(); 2];
        self.gate.rest();
        self.dynamics.rest();
        self.feedback.rest();
    }
}

impl Tone {
    /// Set the values for the end of the next part. `starts` tells that the
    /// chain starts now: the values have no line from the old ones.
    fn plan(
        &mut self,
        ramps: &Ramps<PARAM_COUNT>,
        index: BandParams,
        (changed, starts): (Changes, bool),
        rate: f32,
    ) {
        let moved = |list: &[usize]| starts || list.iter().any(|n| changed & 1 << n != 0);
        if moved(&[index.drive, index.shape, index.bias]) {
            let drive = db_to_gain(ramps.get(index.drive));
            let (shape, bias) = (ramps.get(index.shape), ramps.get(index.bias));
            let curve = Curve::new(self.running.kind, shape, bias);
            self.curves[1] = curve;
            self.slew = curve.slew(rate);
            self.drive.to = drive;
            self.compensation.to = curve.compensation(drive);
            if starts {
                self.curves[0] = curve;
                self.drive.settle();
                self.compensation.settle();
            }
        }
        if moved(&[index.cutoff, index.resonance]) {
            let damping = 1.0 / ramps.get(index.resonance);
            self.filter = SvfCoefficients::new(ramps.get(index.cutoff), damping, rate);
        }
    }

    /// Process a part of one channel. `wet` has the delayed band input at the
    /// start and the distorted signal at the end.
    fn process(&self, chain: &mut Chain, input: &[f32], start: usize, wet: &mut [f32]) {
        let mut buffer = [0.0; PART];
        let dry = &mut buffer[..wet.len()];
        dry.copy_from_slice(wet);
        if self.running.kind != Kind::Clean {
            self.distort(chain, input, start, wet);
        }
        chain.filter(self, wet);
        self.fade(start, wet, dry);
    }

    /// Run the curve with its drive on a part of one channel, or delay it for a clean band.
    fn distort(&self, chain: &mut Chain, input: &[f32], start: usize, out: &mut [f32]) {
        if self.running.kind == Kind::Clean {
            chain.clean.process(input, out);
        } else {
            out.copy_from_slice(input);
            self.drive.apply(start, out);
            chain.distort(self, start, out);
            self.compensation.apply(start, out);
        }
    }

    /// Fade between the band input and the distorted signal in `wet`.
    fn fade(&self, start: usize, wet: &mut [f32], dry: &[f32]) {
        if self.voiced.from != 1.0 || self.voiced.to != 1.0 {
            let value = self.voiced.values(start);
            for (frame, (y, dry)) in wet.iter_mut().zip(dry).enumerate() {
                *y = *dry + (*y - *dry) * value(frame);
            }
        }
    }
}

/// The distortion.
#[derive(Debug, Clone)]
pub struct Distortion {
    rate: f32,
    ramps: Ramps<PARAM_COUNT>,
    splits: Splits,
    crossovers: [Crossover; 2],
    bands: [Band; BANDS],
    /// The number of bands that run.
    running: usize,
    /// The fade of a change of the number of bands, to the delayed input.
    whole: Switch,
    delays: [FrameDelay; 2],
    input: Glide,
    /// The gains of the sum of the bands, of the dry signal, and of the
    /// delayed input during a change of the number of bands.
    wet: Glide,
    dry: Glide,
    bare: Glide,
    /// The band (from 0) that sounds alone.
    solo: Option<usize>,
    /// The band (from 0) whose level the window shows, and its peak after the drive.
    watch: Option<usize>,
    peak: f32,
    /// Tells that each input so far had the same left and right sample: only
    /// the left channel runs.
    mono: bool,
    /// The number of frames of the lines that are done, or `None` if no value moves.
    line: Option<usize>,
    /// Tells if a step or the solo changed, or if a fade runs.
    switching: bool,
}

impl Distortion {
    /// Make a distortion for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let mut device = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            splits: Splits::new([1_000.0; MAX_SPLITS], 1, rate),
            crossovers: [Crossover::default(); 2],
            bands: std::array::from_fn(|n| Band::new(n, rate)),
            running: 0,
            whole: Switch::new(true, rate),
            delays: [FrameDelay::new(); 2],
            input: Glide::at(1.0),
            wet: Glide::at(1.0),
            dry: Glide::at(0.0),
            bare: Glide::at(0.0),
            solo: None,
            watch: None,
            peak: 0.0,
            mono: true,
            line: None,
            switching: false,
        };
        device.start_bands();
        device.plan(0, true);
        device.settle();
        // No sound was there before: the first sound goes into the loops at once.
        (device.bands.iter_mut()).for_each(|band| band.feedback.rest());
        device
    }

    /// Give the number of bands that the parameters want.
    fn wanted_bands(&self) -> usize {
        bands_of_value(self.ramps.get(COUNT))
    }

    /// Start the wanted number of bands from a clear state. Nobody hears them now.
    fn start_bands(&mut self) {
        let before = self.running;
        self.running = self.wanted_bands();
        self.crossovers = [Crossover::default(); 2];
        for band in self.bands.iter_mut().skip(before) {
            band.reset();
        }
    }

    /// Tell if a value changes from frame to frame.
    fn is_moving(&self) -> bool {
        self.switching || !self.ramps.is_idle()
    }

    /// Move all values by the frames of one part and set the lines to them.
    fn start_line(&mut self) {
        let mut changed: Changes = 0;
        for _ in 0..PART {
            if !self.ramps.advance_each(|index, _| changed |= 1 << index) {
                break;
            }
        }
        let same = self.running == self.wanted_bands();
        let mut fresh = false;
        if self.whole.is_off() {
            if !same {
                self.start_bands();
                fresh = true;
            }
            self.whole.set(true);
        } else {
            self.whole.set(same);
        }
        self.plan(changed, fresh);
        self.line = Some(0);
        self.switching = self.whole.is_fading()
            || self.running != self.wanted_bands()
            || (self.bands[..self.running].iter()).any(|band| band.is_fading(&self.ramps));
    }

    /// Set the values for the end of the next part (see [`Band::plan`]).
    fn plan(&mut self, changed: Changes, fresh: bool) {
        let split = (1 << SPLIT | 1 << (SPLIT + 1) | 1 << (SPLIT + 2)) & changed != 0;
        if split || fresh {
            let hz = std::array::from_fn(|n| self.ramps.get(SPLIT + n));
            self.splits = Splits::new(hz, self.running, self.rate);
        }
        for (n, band) in self.bands[..self.running].iter_mut().enumerate() {
            let solo = self.solo.is_some_and(|solo| solo != n);
            band.plan(&self.ramps, (changed, solo, fresh), self.rate);
        }
        let whole = self.whole.skip(PART);
        let mix = self.ramps.get(MIX);
        let output = db_to_gain(self.ramps.get(OUTPUT)) * mix;
        self.input.to = db_to_gain(self.ramps.get(INPUT));
        self.wet.to = output * whole;
        self.dry.to = (1.0 - mix) * whole;
        self.bare.to = (output + 1.0 - mix) * (1.0 - whole);
    }

    /// End the lines of all values.
    fn settle(&mut self) {
        self.line = None;
        for glide in [
            &mut self.input,
            &mut self.wet,
            &mut self.dry,
            &mut self.bare,
        ] {
            glide.settle();
        }
        for band in &mut self.bands[..self.running] {
            band.settle();
        }
    }

    /// Process at most [`PART`] frames, `start` frames after the start of the lines.
    fn process_part(&mut self, start: usize, part: &mut [(f32, f32)]) {
        let frames = part.len();
        if self.mono && part.iter().any(|(left, right)| left != right) {
            // The first stereo input: the right state starts as a copy of the left one.
            self.mono = false;
            self.crossovers[1] = self.crossovers[0];
            self.delays[1] = self.delays[0];
            for band in &mut self.bands {
                band.delays[1] = band.delays[0];
                band.chains[1] = band.chains[0];
                band.feedback.copy_left();
            }
        }
        let used = if self.mono { 1 } else { 2 };
        let mut input: Stereo = [[0.0; PART]; 2];
        for (n, (left, right)) in part.iter().enumerate() {
            input[0][n] = *left;
            input[1][n] = *right;
        }
        let mut split = [[[0.0; PART]; MAX_BANDS]; 2];
        let mut bare: Stereo = [[0.0; PART]; 2];
        for channel in 0..used {
            let input = &mut input[channel][..frames];
            self.input.apply(start, input);
            self.delays[channel].process(input, &mut bare[channel][..frames]);
            self.crossovers[channel].process(&self.splits, input, &mut split[channel]);
        }
        if self.mono {
            bare[1] = bare[0];
        }
        let mut peaks = [0.0; PART];
        if (self.bands[..self.running].iter()).any(|band| band.shaping && band.gate.running) {
            dynamics::peaks(&input[..used], &mut peaks[..frames]);
        }

        let mut wet: Stereo = [[0.0; PART]; 2];
        let mut dry: Stereo = [[0.0; PART]; 2];
        let mixes = !self.dry.is_zero();
        for (n, band) in self.bands[..self.running].iter_mut().enumerate() {
            let input = [split[0][n], split[1][n]];
            let through = mixes.then_some(&mut dry);
            let part = (&input, &peaks, start, frames);
            band.process(part, self.mono, &mut wet, through);
        }
        self.watch(&split, frames, used);
        for channel in 0..2 {
            let out = &mut wet[channel][..frames];
            self.wet.apply(start, out);
            self.dry.add(start, &dry[channel], out);
            self.bare.add(start, &bare[channel], out);
        }
        for (n, frame) in part.iter_mut().enumerate() {
            *frame = (wet[0][n], wet[1][n]);
        }
    }

    /// Follow the peak of the band that the window shows.
    fn watch(&mut self, split: &[BandParts; 2], frames: usize, used: usize) {
        let Some(n) = self.watch.filter(|n| *n < self.running) else {
            return;
        };
        let band = &self.bands[n];
        let peak = if band.shaping && band.is_active() {
            band.peak
        } else {
            let channels = split[..used].iter().flat_map(|bands| &bands[n][..frames]);
            channels.fold(0.0_f32, |peak, x| peak.max(x.abs()))
        };
        let drive = self.bands[n].tone.drive.to;
        let fall = 1.0 - frames as f32 / (WATCH_SECONDS * self.rate);
        self.peak = (peak * drive).max(self.peak * fall);
    }

    /// Start the lines soon: a step or the solo changed.
    fn switch(&mut self) {
        self.switching = true;
    }
}

/// Give the band (from 0) of a number from 1, or `None`.
fn band_number(value: f32) -> Option<usize> {
    (value.max(0.0) as usize)
        .checked_sub(1)
        .filter(|n| *n < BANDS)
}

impl Device for Distortion {
    fn at_rest(&self) -> bool {
        // The filters decay to silence: the engine skips blocks only after
        // silence longer than the latency of the device. The gates and the
        // loops need more time.
        self.bands[..self.running].iter().all(Band::at_rest)
    }

    fn has_echo(&self) -> bool {
        (self.bands[..self.running].iter()).any(|band| band.is_active() && band.feedback.has_echo())
    }

    fn skip_silence(&mut self, frames: usize) -> bool {
        // A mono input runs only the left channel.
        let used = if self.mono { 1 } else { 2 };
        let clear = self.line.is_none()
            && !self.is_moving()
            && self.delays[..used].iter().all(FrameDelay::is_clear)
            && self.crossovers[..used].iter().all(Crossover::is_clear)
            && (self.bands[..self.running].iter()).all(|band| band.is_clear(used));
        if clear {
            self.peak = 0.0;
            for band in &mut self.bands[..self.running] {
                band.idle(frames);
            }
        }
        clear
    }

    /// Change parameter `index`, the band to listen to ([`SOLO`]) or the band
    /// that the window shows ([`WATCH`]).
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            SOLO => {
                let solo = band_number(value);
                if solo != self.solo {
                    self.solo = solo;
                    self.switch();
                }
            }
            WATCH => {
                self.watch = band_number(value);
                for (n, band) in self.bands.iter_mut().enumerate() {
                    band.watched = self.watch == Some(n);
                }
                self.peak = 0.0;
            }
            _ => {
                let before = self.ramps.target_of(index);
                self.ramps.set(index, value);
                let is_step = PARAMS.get(index).is_some_and(|p| !p.steps.is_empty());
                if is_step && self.ramps.target_of(index) != before {
                    self.switch();
                }
            }
        }
    }

    /// Set all parameters. A new project state ends the solo, if it has no
    /// value for [`SOLO`].
    fn set_params(&mut self, params: &[f32]) {
        for (index, value) in params.iter().enumerate().take(PARAM_COUNT) {
            self.set_param(index, *value);
        }
        self.set_param(SOLO, params.get(SOLO).copied().unwrap_or(0.0));
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut frame = [(left, right)];
        self.process_frames(&mut frame);
        frame[0]
    }

    fn process_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.chunks_mut(PART).zip(right.chunks_mut(PART)) {
            let mut frames = [(0.0, 0.0); PART];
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
        let mut rest = frames;
        while !rest.is_empty() {
            if self.line.is_none() && self.is_moving() {
                self.start_line();
            }
            let start = self.line.unwrap_or(0);
            let count = rest.len().min(PART - start);
            let (part, after) = rest.split_at_mut(count);
            self.process_part(start, part);
            if let Some(line) = &mut self.line {
                *line += count;
                if *line == PART {
                    self.settle();
                }
            }
            rest = after;
        }
    }

    fn display_value(&self) -> f32 {
        self.watch.map_or(f32::NAN, |_| level_db(self.peak))
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    fn reset(&mut self) {
        self.crossovers = [Crossover::default(); 2];
        self.delays = [FrameDelay::new(); 2];
        for band in &mut self.bands {
            band.reset();
        }
        self.mono = true;
        self.peak = 0.0;
    }
}

/// The curves of a distortion for the window, from the coefficients and the
/// formulas that the engine uses. They have the target values, without the ramps.
#[derive(Debug, Clone)]
pub struct Response {
    rate: f32,
    splits: Splits,
    values: [f32; PARAM_COUNT],
}

impl Response {
    /// Make the curves for the values `params` (a missing value has its
    /// default) at a sample rate in Hz.
    pub fn new(params: &[f32], rate: f32) -> Self {
        let values = std::array::from_fn(|n| {
            let info = &PARAMS[n];
            info.clamp(params.get(n).copied().unwrap_or(info.default))
        });
        let hz = std::array::from_fn(|n| values[SPLIT + n]);
        Self {
            rate,
            splits: Splits::new(hz, bands_of_value(values[COUNT]), rate),
            values,
        }
    }

    /// Give the number of bands that run.
    pub fn bands(&self) -> usize {
        self.splits.hz().len() + 1
    }

    /// Give the frequencies in Hz between the bands, as the engine uses them.
    pub fn splits(&self) -> &[f32] {
        self.splits.hz()
    }

    /// Give the lowest and the highest frequency in Hz of band `n` (from 0)
    /// in the range from 20 Hz to 20 kHz.
    pub fn range(&self, n: usize) -> (f32, f32) {
        let hz = self.splits();
        let low = n.checked_sub(1).and_then(|n| hz.get(n));
        (
            low.copied().unwrap_or(20.0),
            hz.get(n).copied().unwrap_or(20_000.0),
        )
    }

    /// Give the gain of band `n` (from 0) in dB at a frequency in Hz: the
    /// crossover, the filter and the level. The distortion itself has no
    /// gain that depends on the frequency.
    pub fn band_db(&self, n: usize, hz: f32) -> f32 {
        let place = &BAND[n];
        let value = |index: usize| self.values[index];
        let mut power = self.splits.power(n, hz, self.rate);
        // A band that is bypassed has no filter and no level.
        let is_on = value(place.state) != STATE_BYPASS;
        if is_on {
            let damping = 1.0 / value(place.resonance);
            let filter = SvfCoefficients::new(value(place.cutoff), damping, self.rate);
            let [low, band, high] = filter.powers(hz, self.rate);
            power *= match FilterKind::from_value(value(place.filter)) {
                FilterKind::Off => 1.0,
                FilterKind::LowPass => low,
                FilterKind::HighPass => high,
                FilterKind::BandPass => band * f64::from(damping).powi(2),
            };
        }
        let level = if is_on { value(place.level) } else { 0.0 };
        (10.0 * power.max(1e-20).log10()) as f32 + level
    }

    /// Give the curve of band `n` (from 0) with its drive.
    pub fn transfer(&self, n: usize) -> Transfer {
        let place = &BAND[n];
        let value = |index: usize| self.values[index];
        let kind = Kind::from_value(value(place.kind));
        let curve = Curve::new(kind, value(place.shape), value(place.bias));
        let drive = if kind == Kind::Clean {
            1.0
        } else {
            db_to_gain(value(place.drive))
        };
        Transfer { curve, drive }
    }
}

/// The curve of one band with its drive, before the gain that keeps the level.
#[derive(Debug, Clone, Copy)]
pub struct Transfer {
    curve: Curve,
    /// The drive as a gain.
    pub drive: f32,
}

impl Transfer {
    /// Give the output for a sample of the band.
    pub fn at(&self, x: f32) -> f32 {
        self.curve.at(x * self.drive)
    }
}

#[cfg(test)]
mod tests;
