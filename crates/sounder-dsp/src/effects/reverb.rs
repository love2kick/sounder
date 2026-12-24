//! A reverb with five types: the old one, and a room, a hall, a plate and an
//! ambience with a decay time in seconds.
//!
//! [`Kind::Classic`] is the reverb of older projects ([`Classic`]) with its 5
//! parameters. The other types are one structure with four tables
//! ([`shape`]): a pre-delay, early reflections from its line, and a tail from a
//! tank of 16 lines ([`tank`]). After them come the width, two cut filters and
//! the ducking.
//!
//! Values change in steps of [`PART`] frames with a line between them. New
//! lengths have a cross-fade, and a change of the type fades out and in. The
//! steps are at fixed frames after the first sound, so the size of the calls
//! does not change the samples.

use super::{Ramps, level_db, mix};
use crate::device::Device;
use crate::oversample::PART;
use crate::param::{ParamInfo, Unit};
use crate::silence::is_silent;
use crate::smoothed::{Glide, Switch};
use output::{Cut, Ducker};
use shape::{Decay, Geometry, Loss};
use tank::{Crossing, Line, Tank, Tone};

mod classic;
mod output;
mod response;
mod shape;
mod tank;

#[cfg(test)]
mod tests;

pub use classic::{CLASSIC_PARAMS, Classic};
pub use response::{Early, Response};

/// The parameter index of the room size. In `Classic` it sets the decay.
pub const SIZE: usize = 0;
/// The parameter index of the high frequency damping.
pub const DAMPING: usize = 1;
/// The parameter index of the stereo width.
pub const WIDTH: usize = 2;
/// The parameter index of the pre-delay.
pub const PRE_DELAY: usize = 3;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 4;
/// The parameter index of the type (see [`Kind`]).
pub const TYPE: usize = 5;
/// The parameter index of the time in seconds in which the tail loses 60 dB.
pub const DECAY: usize = 6;
/// The parameter index of the balance of the early reflections and the tail.
pub const BALANCE: usize = 7;
/// The parameter index of the diffusion.
pub const DIFFUSION: usize = 8;
/// The parameter index of the modulation of the tail.
pub const MODULATION: usize = 9;
/// The parameter index of the freeze.
pub const FREEZE: usize = 10;
/// The parameter index of the factor of the decay of low frequencies.
pub const LOW_DECAY: usize = 11;
/// The parameter index of the frequency under which the low decay works.
pub const LOW_FREQ: usize = 12;
/// The parameter index of the frequency above which the damping works.
pub const HIGH_FREQ: usize = 13;
/// The parameter index of the low cut of the wet sound.
pub const LOW_CUT: usize = 14;
/// The parameter index of the high cut of the wet sound.
pub const HIGH_CUT: usize = 15;
/// The parameter index of the ducking.
pub const DUCKING: usize = 16;

/// The number of parameters.
const COUNT: usize = 17;

/// The time in seconds of the cross-fade to new lengths.
const CROSS_SECONDS: f32 = 0.05;
/// The time in seconds in which the freeze starts and ends.
const HOLD_SECONDS: f32 = 0.02;
/// The time in seconds in which the shown level falls to about 1/3.
const SHOWN_SECONDS: f32 = 0.25;

/// The type of a reverb. The value of [`TYPE`] is its place in [`Kind::ALL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The reverb of older projects.
    Classic,
    /// A natural room.
    Room,
    /// A large hall.
    Hall,
    /// A dense plate without a room.
    Plate,
    /// A short space around a dry sound.
    Ambience,
}

impl Kind {
    /// All types in the order of the parameter.
    pub const ALL: [Self; 5] = [
        Self::Classic,
        Self::Room,
        Self::Hall,
        Self::Plate,
        Self::Ambience,
    ];

    /// Give the type of a parameter value.
    pub fn from_value(value: f32) -> Self {
        Self::ALL[(value.max(0.0).round() as usize).min(Self::ALL.len() - 1)]
    }

    /// Give the parameter value of the type.
    pub fn value(self) -> f32 {
        self as u8 as f32
    }

    /// Give the name of the type.
    pub fn name(self) -> &'static str {
        TYPES[self as usize]
    }
}

const TYPES: &[&str] = &["Classic", "Room", "Hall", "Plate", "Ambience"];

const fn part(name: &'static str, min: f32, default: f32) -> ParamInfo {
    ParamInfo::linear(name, min, 1.0, default, Unit::Percent)
}

const fn hertz(name: &'static str, min: f32, max: f32, default: f32) -> ParamInfo {
    ParamInfo::log(name, min, max, default, Unit::Hertz).in_group(TONE)
}

const TAIL: &str = "Tail";
const TONE: &str = "Tone";
const LEVEL: &str = "Level";

/// The parameters of the reverb. The first five are the ones of `Classic`.
pub static PARAMS: [ParamInfo; COUNT] = {
    let old = classic::PARAM_LIST;
    [
        old[SIZE],
        old[DAMPING],
        old[WIDTH],
        old[PRE_DELAY],
        old[MIX],
        ParamInfo::stepped("Type", TYPES, 0),
        ParamInfo::log("Decay", 0.1, 30.0, 2.0, Unit::Seconds).in_group(TAIL),
        part("Balance", -1.0, 0.0).in_group(LEVEL),
        part("Diffusion", 0.0, 0.7).in_group(TAIL),
        part("Modulation", 0.0, 0.25).in_group(TAIL),
        ParamInfo::stepped("Freeze", &["Off", "On"], 0).in_group(TAIL),
        ParamInfo::log("Low decay", 0.25, 2.0, 1.0, Unit::Suffix("x")).in_group(TONE),
        hertz("Low freq", 50.0, 1_000.0, 250.0),
        hertz("High freq", 1_000.0, 16_000.0, 6_000.0),
        hertz("Low cut", 20.0, 2_000.0, 20.0),
        hertz("High cut", 200.0, 20_000.0, 20_000.0),
        part("Ducking", 0.0, 0.0).in_group(LEVEL),
    ]
};

/// Give the values of a new reverb: a hall. The defaults of [`PARAMS`] are
/// the ones of an older reverb.
pub fn start_values() -> Vec<f32> {
    let mut values = crate::param::defaults(&PARAMS);
    values[TYPE] = Kind::Hall.value();
    values[DAMPING] = 0.35;
    values
}

/// The samples of both channels of a part of a block.
type Stereo = [[f32; PART]; 2];

/// A bit for each parameter that moved.
type Changes = u32;

/// The gains that change in a line over a part.
#[derive(Debug, Clone, Copy)]
struct Gains {
    early: Glide,
    tail: Glide,
    /// The part of the same side and of the other side, for the width.
    same: Glide,
    other: Glide,
    /// The gain of the wet signal for a change of the type.
    voice: Glide,
    /// The gain of the input of the pre-delay line.
    inlet: Glide,
    mix: Glide,
}

impl Gains {
    fn all(&mut self) -> [&mut Glide; 7] {
        [
            &mut self.early,
            &mut self.tail,
            &mut self.same,
            &mut self.other,
            &mut self.voice,
            &mut self.inlet,
            &mut self.mix,
        ]
    }

    fn settle(&mut self) {
        self.all().into_iter().for_each(Glide::settle);
    }
}

/// The reverb.
#[derive(Debug, Clone)]
pub struct Reverb {
    rate: f32,
    ramps: Ramps<COUNT>,
    /// The type that runs.
    running: Kind,
    /// The fade of the wet signal for a change of the type.
    voice: Switch,
    /// The fade of the input after a type starts in a sound.
    inlet: Switch,
    classic: Classic,
    /// The pre-delay line of each side, and its silence as in [`Tank`].
    lines: [Line; 2],
    written: u32,
    silent: usize,
    longest: usize,
    crossing: Crossing,
    /// The values of Size and Pre-delay of the newest lengths, and whether the tank kept its own.
    made_for: (f32, f32, bool),
    tank: Tank,
    /// Tells if the tank runs: it does not if only the early reflections sound.
    tail_runs: bool,
    decay: Decay,
    /// The gain of the input of the tank for its lengths and its decay.
    level: f32,
    /// The part of the freeze: 0 is off, 1 is frozen.
    hold: f32,
    tone: Tone,
    gains: Gains,
    cuts: [Cut; 2],
    ducker: Ducker,
    /// The frames of the part that are done.
    place: usize,
    /// Tells that no sound is left and nothing moves: silence costs nothing,
    /// and the next sound starts a part.
    resting: bool,
    /// The followed peak of the wet signal, for the window.
    peak: f32,
}

impl Reverb {
    /// Make a reverb for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let value = |index: usize| ramps.get(index);
        let running = Kind::from_value(value(TYPE));
        let longest = (PARAMS[PRE_DELAY].max * rate) as usize + shape::longest_tap(rate) + PART + 2;
        let geometry = Geometry::new(running, value(SIZE), value(PRE_DELAY), rate);
        let still = Glide::at(0.0);
        let cut = |is_low, index: usize, off_at| Cut::new(is_low, off_at, value(index), rate);
        let mut device = Self {
            rate,
            running,
            voice: Switch::new(true, rate),
            inlet: Switch::new(true, rate),
            classic: Classic::new(rate, params),
            lines: [Line::new(longest), Line::new(longest)],
            written: 0,
            silent: usize::MAX,
            longest: longest + 2 * PART,
            crossing: Crossing {
                old: geometry,
                new: geometry,
                place: still,
            },
            made_for: (value(SIZE), value(PRE_DELAY), false),
            tank: Tank::new(running, rate),
            tail_runs: false,
            decay: Decay::new(value, rate),
            level: 0.0,
            hold: 0.0,
            tone: Tone {
                loss: [Loss::NONE; 2],
                poles: (0.0, 0.0),
                diffusion: still,
                inlet: still,
            },
            gains: Gains {
                early: still,
                tail: still,
                same: still,
                other: still,
                voice: still,
                inlet: still,
                mix: still,
            },
            cuts: [
                cut(true, LOW_CUT, PARAMS[LOW_CUT].min),
                cut(false, HIGH_CUT, PARAMS[HIGH_CUT].max),
            ],
            ducker: Ducker::new(rate),
            place: 0,
            resting: running != Kind::Classic,
            peak: 0.0,
            ramps,
        };
        if running != Kind::Classic {
            device.start_kind(running, false);
        }
        device
    }

    /// Give the type that the parameter wants.
    fn wanted(&self) -> Kind {
        Kind::from_value(self.ramps.target(TYPE))
    }

    /// Start a type with a tank from a clear state. `sounding` tells that a
    /// sound can come in now, so it fades in.
    fn start_kind(&mut self, kind: Kind, sounding: bool) {
        if self.running == Kind::Classic {
            // The line did not get the sound of before.
            self.lines.iter_mut().for_each(Line::clear);
            (self.written, self.silent) = (0, usize::MAX);
            self.inlet = Switch::new(!sounding, self.rate);
            self.inlet.set(true);
            for (cut, index) in self.cuts.iter_mut().zip([LOW_CUT, HIGH_CUT]) {
                cut.restart(self.ramps.target(index), self.rate);
            }
            self.ducker.reset();
        }
        self.running = kind;
        let (size, pre_delay) = (self.ramps.target(SIZE), self.ramps.target(PRE_DELAY));
        let geometry = Geometry::new(kind, size, pre_delay, self.rate);
        self.made_for = (size, pre_delay, false);
        self.crossing = Crossing {
            old: geometry,
            new: geometry,
            place: Glide::at(0.0),
        };
        self.tank.restart(kind, self.rate, sounding);
        self.tail_runs = true;
        self.hold = self.ramps.target(FREEZE);
        self.place = 0;
        self.plan(Changes::MAX, true);
    }

    /// Start `Classic` from a clear state. The mix goes on from its value now.
    fn start_classic(&mut self) {
        let mut values: [f32; classic::COUNT] =
            std::array::from_fn(|index| self.ramps.target(index));
        let mix = std::mem::replace(&mut values[MIX], self.ramps.get(MIX));
        self.classic.restart(&values);
        self.classic.set_param(MIX, mix);
        self.running = Kind::Classic;
        self.inlet = Switch::new(false, self.rate);
        self.inlet.set(true);
    }

    /// Leave `Classic` for another type.
    fn leave_classic(&mut self, kind: Kind) {
        let mut values: [f32; COUNT] = std::array::from_fn(|index| self.ramps.target(index));
        let mix = std::mem::replace(&mut values[MIX], self.classic.mix());
        self.ramps = Ramps::new(&PARAMS, &values, self.rate);
        self.ramps.set(MIX, mix);
        self.start_kind(kind, true);
    }

    /// Move all values by one part and set the lines to them. Give `false`
    /// if `Classic` runs now.
    fn start_part(&mut self) -> bool {
        self.gains.settle();
        self.tone.diffusion.settle();
        self.tone.inlet.settle();
        self.tone.loss[0] = self.tone.loss[1];
        let mut changed: Changes = 0;
        if !self.ramps.is_idle() {
            for _ in 0..PART {
                if !self.ramps.advance_each(|index, _| changed |= 1 << index) {
                    break;
                }
            }
        }
        let wanted = self.wanted();
        if wanted != self.running && self.voice.is_off() {
            if wanted == Kind::Classic {
                self.start_classic();
                return false;
            }
            self.start_kind(wanted, true);
        }
        self.voice.set(wanted == self.running);
        self.plan(changed, false);
        true
    }

    /// Set the values for the end of the next part. `fresh` tells that the
    /// type starts now: the values have no line from the old ones.
    fn plan(&mut self, changed: Changes, fresh: bool) {
        let moved = |list: &[usize]| list.iter().any(|index| changed & 1 << index != 0);
        let crossed = self.plan_lengths();
        let frozen = self.ramps.target(FREEZE) > 0.5;
        let (hold, target) = (self.hold, if frozen { 1.0 } else { 0.0 });
        let step = PART as f32 / (HOLD_SECONDS * self.rate);
        self.hold += (target - hold).clamp(-step, step);

        let ramps = &self.ramps;
        let balance = ramps.get(BALANCE);
        self.plan_tail(balance > -1.0 || frozen);
        let ramps = &self.ramps;
        let (early, tail) = shape::balance(balance);
        if moved(&shape::DECAY_PARAMS) {
            self.decay = Decay::new(|index| ramps.get(index), self.rate);
            self.tone.poles = (self.decay.low, self.decay.high);
        }
        if crossed || hold != self.hold || moved(&shape::DECAY_PARAMS) {
            let place = self.crossing.place.to;
            let (old, new) = (&self.crossing.old.lines, &self.crossing.new.lines);
            let lengths = std::array::from_fn(|i| {
                let (old, new) = (old[i] as f32, new[i] as f32);
                old + (new - old) * place
            });
            let (loss, level) = self.decay.loss(&lengths);
            self.level = level;
            self.tone.loss[1] = loss.held(self.hold);
        }
        self.gains.early.to = early;
        self.gains.tail.to = tail;
        self.tone.diffusion.to = shape::diffusion(ramps.get(DIFFUSION));
        let width = ramps.get(WIDTH);
        self.gains.same.to = width / 2.0 + 0.5;
        self.gains.other.to = (1.0 - width) / 2.0;
        self.gains.mix.to = ramps.get(MIX);
        self.gains.voice.to = self.voice.skip(PART);
        self.gains.inlet.to = self.inlet.skip(PART);
        // The level is in the input: a new Decay does not make the sound that
        // is in the tank louder.
        self.tone.inlet.to = self.level * self.tank.fill.skip(PART) * (1.0 - self.hold);
        for (cut, index) in self.cuts.iter_mut().zip([LOW_CUT, HIGH_CUT]) {
            cut.plan(ramps.target(index), self.rate);
        }
        self.ducker.plan(ramps.get(DUCKING));
        if self.tail_runs {
            let modulation = if frozen {
                0.0
            } else {
                ramps.target(MODULATION)
            };
            self.tank.step_movement(modulation, &self.crossing);
        }
        if fresh {
            let Gains { voice, inlet, .. } = self.gains;
            self.gains.settle();
            (self.gains.voice, self.gains.inlet) = (voice, inlet);
            self.tone.diffusion.settle();
            self.tone.loss[0] = self.tone.loss[1];
            if self.tank.fill.is_full() {
                self.tone.inlet.settle();
            }
        }
    }

    /// Start or continue the cross-fade to new lengths. Give `true` if the
    /// lengths of this part are not the ones of the part before.
    fn plan_lengths(&mut self) -> bool {
        let place = &mut self.crossing.place;
        place.settle();
        if place.to >= 1.0 {
            self.crossing.old = self.crossing.new;
            *place = Glide::at(0.0);
        } else if place.to > 0.0 {
            let step = PART as f32 / (CROSS_SECONDS * self.rate);
            place.to = (place.to + step).min(1.0);
            return true;
        }
        // A cross-fade takes energy away: the lines of a frozen tank stay.
        let frozen = self.ramps.target(FREEZE) > 0.5;
        let (size, pre_delay) = (self.ramps.target(SIZE), self.ramps.target(PRE_DELAY));
        if (size, pre_delay) != (self.made_for.0, self.made_for.1) || self.made_for.2 && !frozen {
            self.made_for = (size, pre_delay, frozen);
            let mut new = Geometry::new(self.running, size, pre_delay, self.rate);
            if frozen {
                new.lines = self.crossing.old.lines;
            }
            if new != self.crossing.old {
                self.crossing.new = new;
                self.crossing.place.to = PART as f32 / (CROSS_SECONDS * self.rate);
                return true;
            }
        }
        false
    }

    /// Start or stop the tank. It runs until its gain is 0.
    fn plan_tail(&mut self, wanted: bool) {
        if wanted && !self.tail_runs {
            self.tail_runs = true;
            self.tank.restart(self.running, self.rate, true);
        } else if !wanted && self.gains.tail.is_zero() {
            self.tail_runs = false;
        }
    }

    /// Process at most [`PART`] frames, `start` frames after the start of the part.
    fn process_part(&mut self, start: usize, part: &mut [(f32, f32)]) {
        let count = part.len();
        if self.ramps.get(DUCKING) > 0.0 {
            self.ducker.follow(part);
        }
        let mut input: Stereo = [[0.0; PART]; 2];
        for (n, (left, right)) in part.iter().enumerate() {
            input[0][n] = *left;
            input[1][n] = *right;
        }
        for (line, input) in self.lines.iter_mut().zip(&mut input) {
            let input = &mut input[..count];
            self.gains.inlet.apply(start, input);
            self.written |= input.iter().fold(0, |bits, x| {
                bits | if is_silent(*x) { 0 } else { x.to_bits() }
            });
            line.write(input);
        }

        let mut wet: Stereo = [[0.0; PART]; 2];
        if !self.gains.early.is_zero() {
            for (side, wet) in wet.iter_mut().enumerate() {
                self.reflect(side, start, &mut wet[..count]);
            }
        }
        if self.tail_runs {
            let mut sides: Stereo = [[0.0; PART]; 2];
            let crossing = &self.crossing;
            for (line, side) in self.lines.iter().zip(&mut sides) {
                let delays = [crossing.old.pre_delay, crossing.new.pre_delay];
                add_tap(line, delays, crossing, 1.0, start, &mut side[..count]);
            }
            (self.tank).process(&self.tone, crossing, start, count, &mut sides);
            for (wet, side) in wet.iter_mut().zip(&sides) {
                self.gains.tail.add(start, side, &mut wet[..count]);
            }
        }
        if self.gains.same.from != 1.0 || self.gains.same.to != 1.0 {
            let (same, other) = (self.gains.same.line(start), self.gains.other.line(start));
            for n in 0..count {
                let (left, right) = (wet[0][n], wet[1][n]);
                wet[0][n] = left * same[n] + right * other[n];
                wet[1][n] = right * same[n] + left * other[n];
            }
        }
        for cut in &mut self.cuts {
            cut.process(start, count, &mut wet);
        }
        let mut peak = 0.0_f32;
        for wet in &mut wet {
            let wet = &mut wet[..count];
            self.ducker.gain.apply(start, wet);
            self.gains.voice.apply(start, wet);
            peak = wet.iter().fold(peak, |peak, x| peak.max(x.abs()));
        }
        self.show(peak, count);
        let amount = self.gains.mix.line(start);
        for (n, frame) in part.iter_mut().enumerate() {
            *frame = mix(*frame, (wet[0][n], wet[1][n]), amount[n]);
        }
    }

    /// Give the early reflections of a side.
    fn reflect(&self, side: usize, start: usize, out: &mut [f32]) {
        let crossing = &self.crossing;
        for (tap, gain) in shape::TAP_GAINS.into_iter().enumerate() {
            let delays = [crossing.old.taps[side][tap], crossing.new.taps[side][tap]];
            add_tap(&self.lines[side], delays, crossing, gain, start, out);
        }
        self.gains.early.apply(start, out);
    }

    /// Follow the peak of the wet signal of some frames for the window.
    fn show(&mut self, peak: f32, frames: usize) {
        let fall = 1.0 - frames as f32 / (SHOWN_SECONDS * self.rate);
        self.peak = peak.max(self.peak * fall);
    }

    /// End a part: count its silence, and rest if nothing is left.
    fn end_part(&mut self) {
        self.silent = tank::silence_after(self.silent, &mut self.written);
        if self.tail_runs {
            self.tank.end_part();
        }
        self.resting = self.silent >= self.longest
            && (!self.tail_runs || self.tank.is_clear())
            && self.is_idle()
            && self.cuts.iter().all(Cut::is_clear)
            && self.ducker.is_clear();
        if self.resting {
            self.tank.start_movement();
        }
    }

    /// Tell if no value and no fade moves.
    fn is_idle(&self) -> bool {
        let frozen = self.ramps.target(FREEZE);
        let modulation = self.ramps.target(MODULATION) * (1.0 - frozen);
        self.ramps.is_idle()
            && self.wanted() == self.running
            && self.voice.is_full()
            && self.inlet.is_full()
            && !self.crossing.runs()
            && self.made_for
                == (
                    self.ramps.target(SIZE),
                    self.ramps.target(PRE_DELAY),
                    self.made_for.2 && frozen > 0.5,
                )
            && self.hold == frozen
            && (self.cuts.iter().zip([LOW_CUT, HIGH_CUT]))
                .all(|(cut, index)| cut.is_idle(self.ramps.target(index)))
            && (!self.tail_runs || self.tank.fill.is_full() && self.tank.movement() == modulation)
    }

    /// Process frames with `Classic`. Give the number of the frames that are
    /// done: another type runs after them.
    fn process_classic(&mut self, frames: &mut [(f32, f32)]) -> usize {
        let wanted = self.wanted();
        self.voice.set(wanted == Kind::Classic);
        let mut peak = 0.0_f32;
        let mut done = 0;
        for frame in &mut *frames {
            if self.voice.is_off() {
                self.leave_classic(wanted);
                break;
            }
            let (mut wet, amount) = if self.voice.is_full() && self.inlet.is_full() {
                self.classic.wet(frame.0, frame.1)
            } else {
                let gain = self.inlet.next_level();
                let (wet, amount) = self.classic.wet(frame.0 * gain, frame.1 * gain);
                let level = self.voice.next_level();
                ((wet.0 * level, wet.1 * level), amount)
            };
            peak = peak.max(wet.0.abs()).max(wet.1.abs());
            wet = mix(*frame, wet, amount);
            *frame = wet;
            done += 1;
        }
        self.show(peak, done);
        done
    }

    /// Give the silent frames at the start of `frames` without work.
    fn rest(&mut self, frames: &mut [(f32, f32)]) -> usize {
        let silent = |frame: &&mut (f32, f32)| is_silent(frame.0) && is_silent(frame.1);
        let amount = self.ramps.get(MIX);
        let mut done = 0;
        for frame in frames.iter_mut().take_while(silent) {
            *frame = mix(*frame, (0.0, 0.0), amount);
            done += 1;
        }
        self.peak = 0.0;
        done
    }
}

/// Add the sound of a line at a delay after its newest frames. `delays` has
/// the old and the new delay of a cross-fade.
fn add_tap(
    line: &Line,
    delays: [usize; 2],
    crossing: &Crossing,
    gain: f32,
    start: usize,
    out: &mut [f32],
) {
    let count = out.len();
    let [old, new] = delays.map(|delay| line.frames(delay + count, count));
    if crossing.runs() && delays[0] != delays[1] {
        let place = crossing.place.values(start);
        for (n, (out, (old, new))) in out.iter_mut().zip(old.iter().zip(new)).enumerate() {
            *out += gain * (old + (new - old) * place(n));
        }
    } else {
        for (out, x) in out.iter_mut().zip(old) {
            *out += gain * x;
        }
    }
}

impl Device for Reverb {
    fn at_rest(&self) -> bool {
        self.resting
    }

    fn has_echo(&self) -> bool {
        // `Classic` does not know when its tail ends.
        self.running != Kind::Classic && !self.resting
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        if self.resting {
            self.peak = 0.0;
        }
        self.resting
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
        if self.running == Kind::Classic {
            self.classic.set_param(index, value);
        } else if self.resting && !self.is_idle() {
            (self.resting, self.place) = (false, 0);
        }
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
            let done = if self.running == Kind::Classic {
                let count = rest.len().min(8 * PART);
                self.process_classic(&mut rest[..count])
            } else if self.resting {
                let done = self.rest(rest);
                if done < rest.len() {
                    (self.resting, self.place) = (false, 0);
                }
                done
            } else if self.place > 0 || self.start_part() {
                let count = rest.len().min(PART - self.place);
                self.process_part(self.place, &mut rest[..count]);
                self.place += count;
                if self.place == PART {
                    self.place = 0;
                    self.end_part();
                }
                count
            } else {
                0
            };
            rest = &mut rest[done..];
        }
    }

    fn gain_reduction(&self) -> f32 {
        if self.running == Kind::Classic {
            0.0
        } else {
            self.ducker.reduction
        }
    }

    /// The peak of the wet signal in dB, which falls slowly.
    fn display_value(&self) -> f32 {
        level_db(self.peak)
    }

    fn reset(&mut self) {
        self.classic.reset();
        self.lines.iter_mut().for_each(Line::clear);
        (self.written, self.silent) = (0, usize::MAX);
        self.tank.clear();
        self.tank.start_movement();
        self.cuts.iter_mut().for_each(Cut::reset);
        self.ducker.reset();
        self.peak = 0.0;
    }
}
