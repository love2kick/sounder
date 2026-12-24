//! The parts of a band around its curve: the gate, the dynamics and the
//! feedback. A part that is off costs nothing.

use sounder_core::level::db_to_gain;

use super::{BandParams, DC_CUTOFF, PARAM_COUNT, PARAMS, Stereo};
use crate::approx;
use crate::effects::{Ramps, flush_tiny, time_coefficient};
use crate::oversample::{LATENCY, PART};
use crate::silence::is_silent;
use crate::smoothed::Glide;

/// The gate closes at this gain below its threshold: -3 dB.
const RETURN: f32 = 0.707_945_8;

/// The time in seconds in which an open gate waits for the next peak: half a
/// period of 20 Hz. A gate without it opens and closes in each period.
const GATE_HOLD: f32 = 0.025;

/// The time in seconds in which a gate opens.
const GATE_ATTACK: f32 = 0.001;

/// The difference to its target at which the gain of a gate is there.
const GATE_NEAR: f32 = 1e-6;

/// The lowest level of the followers of the dynamics: -100 dB. A stop there
/// lets them come to rest.
const FLOOR: f32 = 1e-5;

/// The time in seconds in which the fast follower falls to about 1/3. It
/// rises at once: a loud start after a quiet part gets no gain.
const FAST_RELEASE: f32 = 0.1;

/// The times in seconds in which the slow follower rises and falls.
const SLOW_ATTACK: f32 = 0.02;
const SLOW_RELEASE: f32 = 0.3;

/// The time in seconds in which both followers are equal after the dynamics
/// go on in a sound: else a turn of the knob is an attack.
const WARM: f32 = 0.025;

/// The largest gain change of Sharp in octaves of level: 12 dB.
const SHARP_RANGE: f32 = 2.0;

/// The level in octaves under which Thick lifts a sound (-12 dB), the part of
/// the difference that it adds, and the largest difference (36 dB).
const THICK_LEVEL: f32 = -2.0;
const THICK_PART: f32 = 0.6;
const THICK_RANGE: f32 = 6.0;

/// The input level that keeps the loop of the feedback closed: -70 dB.
const LOOP_LEVEL: f32 = 3.162_277_7e-4;

/// The time in seconds in which the feedback sounds on after the last input,
/// and the time of its fade after it.
const LOOP_HOLD: f32 = 1.0;
const LOOP_FADE: f32 = 1.0;

/// The time in seconds in which the sound fades into a loop that goes on.
const LOOP_FILL: f32 = 0.01;

/// The largest change of the loop in frames for each frame. A quick turn of
/// the frequency glides, as a tape does, and does not jump.
const LOOP_SPEED: f32 = 0.5;

/// The gate of one band. The louder channel of the input of the device moves it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Gate {
    /// Tells if the gate runs: its threshold is above the lowest value, or its
    /// gain goes back to 1.
    pub(super) running: bool,
    /// Tells if the threshold is above the lowest value.
    on: bool,
    /// The levels at which the gate opens and closes.
    levels: [f32; 2],
    /// The gains of the closed and of the open gate.
    gains: [f32; 2],
    release: f32,
    attack: f32,
    hold: u32,
    is_open: bool,
    hold_left: u32,
    gain: f32,
}

impl Gate {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            running: false,
            on: false,
            levels: [0.0; 2],
            gains: [1.0; 2],
            release: 0.0,
            attack: time_coefficient(GATE_ATTACK, rate),
            hold: (GATE_HOLD * rate) as u32,
            is_open: false,
            hold_left: 0,
            gain: 1.0,
        }
    }

    /// Read the values. `fresh` tells that the gate starts at rest.
    pub(super) fn plan(
        &mut self,
        ramps: &Ramps<PARAM_COUNT>,
        index: &BandParams,
        (changed, fresh): (bool, bool),
        rate: f32,
    ) {
        if changed {
            let threshold = ramps.get(index.gate);
            self.on = threshold > PARAMS[index.gate].min;
            let open = db_to_gain(threshold);
            self.levels = [open, open * RETURN];
            let amount = ramps.get(index.gate_amount);
            self.gains = if self.on {
                [1.0 - amount.max(0.0), 1.0 + amount.min(0.0)]
            } else {
                [1.0; 2]
            };
            self.release = time_coefficient(ramps.get(index.gate_release), rate);
        }
        if fresh {
            self.rest();
        }
        self.running = self.on || self.gain != 1.0;
    }

    /// Go to the state after a long silence.
    pub(super) fn rest(&mut self) {
        self.is_open = false;
        self.hold_left = 0;
        self.gain = self.gains[0];
    }

    /// Tell if the gate is open.
    #[cfg(test)]
    pub(super) fn is_open(&self) -> bool {
        self.is_open
    }

    /// Tell if the gate goes off: its gain is on the way to 1.
    pub(super) fn is_leaving(&self) -> bool {
        self.running && !self.on
    }

    /// Move over a part of at most [`PART`] frames in which the gain stays as
    /// it is, and tell if this was one: most parts of a sound are.
    fn stay(&mut self, peaks: &[f32]) -> bool {
        let frames = peaks.len() as u32;
        let [open, close] = self.levels;
        if self.gain != self.gains[usize::from(self.is_open)] {
            return false;
        }
        if !self.is_open {
            // With a wait from before, the slow way counts it to its end.
            return self.hold_left == 0 && !any_reaches(peaks, open);
        }
        if self.hold_left < frames || self.hold < frames {
            return false;
        }
        self.hold_left = match peaks.iter().rposition(|peak| *peak >= close) {
            Some(last) => self.hold - (frames - 1 - last as u32),
            None => self.hold_left - frames,
        };
        true
    }

    /// Give the gain of each frame for the levels `peaks` of the input.
    fn run(&mut self, peaks: &[f32], gains: &mut [f32]) {
        // Local copies: the compiler keeps the values in registers.
        let Self {
            levels: [open, close],
            gains: [closed_gain, open_gain],
            ..
        } = *self;
        let (mut is_open, mut left, mut gain) = (self.is_open, self.hold_left, self.gain);
        let release = if self.on { self.release } else { self.attack };
        for (peak, out) in peaks.iter().zip(gains) {
            if *peak >= if is_open { close } else { open } {
                is_open = true;
                left = self.hold;
            } else if left > 0 {
                left -= 1;
            } else {
                is_open = false;
            }
            let (target, coefficient) = if is_open {
                (open_gain, self.attack)
            } else {
                (closed_gain, release)
            };
            gain = target + coefficient * (gain - target);
            if (gain - target).abs() < GATE_NEAR {
                gain = target;
            }
            *out = gain;
        }
        (self.is_open, self.hold_left, self.gain) = (is_open, left, gain);
    }

    /// Multiply a part of the band with the gain of the gate.
    pub(super) fn apply(&mut self, peaks: &[f32], channels: &mut [[f32; PART]]) {
        if self.stay(peaks) {
            if self.gain != 1.0 {
                multiply(channels, &[self.gain; PART][..peaks.len()]);
            }
            return;
        }
        let mut buffer = [0.0; PART];
        let gains = &mut buffer[..peaks.len()];
        self.run(peaks, gains);
        multiply(channels, gains);
    }

    /// Tell if silence does not move the gate.
    pub(super) fn at_rest(&self) -> bool {
        !self.running || !self.is_open && self.gain == self.gains[0]
    }

    /// Move the gate over frames of silence.
    pub(super) fn idle(&mut self, frames: usize) {
        let mut rest = frames;
        while rest > 0 && !self.at_rest() {
            let count = rest.min(PART);
            self.run(&[0.0; PART][..count], &mut [0.0; PART]);
            rest -= count;
        }
    }
}

/// Multiply the frames of the channels with gains.
fn multiply(channels: &mut [[f32; PART]], gains: &[f32]) {
    for channel in channels {
        for (x, gain) in channel.iter_mut().zip(gains) {
            *x *= gain;
        }
    }
}

/// Tell if a level is `limit` or more. It looks at all of them: the compiler
/// takes some at a time.
fn any_reaches(levels: &[f32], limit: f32) -> bool {
    levels
        .iter()
        .fold(false, |any, level| any | (*level >= limit))
}

/// Add the product of `taps` and `gains` to the first `frames` samples.
fn add_product(x: &mut [f32; PART], taps: &[f32; PART], gains: &[f32; PART], frames: usize) {
    for ((x, tap), gain) in x[..frames].iter_mut().zip(taps).zip(gains) {
        *x += tap * gain;
    }
}

/// Multiply the difference of the two channels with `widths`.
pub(super) fn widen(channels: &mut Stereo, widths: &[f32; PART]) {
    let [left, right] = channels;
    for ((left, right), width) in left.iter_mut().zip(right).zip(widths) {
        let mid = 0.5 * (*left + *right);
        let side = 0.5 * (*left - *right) * width;
        (*left, *right) = (mid + side, mid - side);
    }
}

/// Give the louder channel of each frame.
pub(super) fn peaks(channels: &[[f32; PART]], out: &mut [f32]) {
    out.fill(0.0);
    for channel in channels {
        for (peak, x) in out.iter_mut().zip(channel) {
            // Without the NaN rules of `max`: the compiler takes some frames at a time.
            let x = x.abs();
            *peak = if x > *peak { x } else { *peak };
        }
    }
}

/// The dynamics of one band before its curve. Both channels get one gain.
#[derive(Debug, Clone, Copy)]
pub(super) struct Dynamics {
    /// The amount: under 0 lifts quiet parts, above 0 sharpens the attacks.
    pub(super) amount: Glide,
    fast: f32,
    slow: f32,
    /// The frames in which both followers are still equal.
    warm: u32,
    warm_frames: u32,
    fast_release: f32,
    slow_attack: f32,
    slow_release: f32,
}

impl Dynamics {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            amount: Glide::at(0.0),
            fast: FLOOR,
            slow: FLOOR,
            warm: 0,
            warm_frames: (WARM * rate) as u32,
            fast_release: time_coefficient(FAST_RELEASE, rate),
            slow_attack: time_coefficient(SLOW_ATTACK, rate),
            slow_release: time_coefficient(SLOW_RELEASE, rate),
        }
    }

    pub(super) fn is_on(&self) -> bool {
        !self.amount.is_zero()
    }

    /// Go to `amount`. `starts` tells that the band did not run before.
    pub(super) fn plan(&mut self, amount: f32, starts: bool) {
        if starts || !self.is_on() {
            self.rest();
            self.warm = self.warm_frames;
        }
        self.amount.to = amount;
    }

    /// Go to the state after a long silence.
    pub(super) fn rest(&mut self) {
        (self.fast, self.slow, self.warm) = (FLOOR, FLOOR, 0);
    }

    /// Move the followers and give their levels for each frame.
    fn follow(&mut self, levels: &[f32], fasts: &mut [f32], slows: &mut [f32]) {
        // Local copies: the compiler keeps the values in registers.
        let (mut fast, mut slow, mut warm) = (self.fast, self.slow, self.warm);
        for (level, (a, b)) in levels.iter().zip(fasts.iter_mut().zip(slows)) {
            let fallen = fast * self.fast_release;
            fast = if *level > fallen { *level } else { fallen };
            fast = if fast > FLOOR { fast } else { FLOOR };
            let coefficient = if fast > slow {
                self.slow_attack
            } else {
                self.slow_release
            };
            slow = fast + coefficient * (slow - fast);
            if warm > 0 {
                warm -= 1;
                slow = fast;
            } else if fast <= FLOOR && slow < 1.01 * FLOOR {
                // The last part of the way has no end in this precision.
                slow = FLOOR;
            }
            (*a, *b) = (fast, slow);
        }
        (self.fast, self.slow, self.warm) = (fast, slow, warm);
    }

    /// Multiply a part of the band with the gain of its level, `start` frames
    /// after the start of the line of the amount.
    pub(super) fn apply(&mut self, start: usize, frames: usize, channels: &mut [[f32; PART]]) {
        let mut levels = [0.0; PART];
        let mut fasts = [FLOOR; PART];
        let mut slows = [FLOOR; PART];
        let mut gains = [1.0; PART];
        peaks(channels, &mut levels[..frames]);
        self.follow(&levels[..frames], &mut fasts, &mut slows);
        let amounts = self.amount.line(start);
        let is_thick = self.amount.from.min(self.amount.to) < 0.0;
        let is_sharp = self.amount.from.max(self.amount.to) > 0.0;
        if is_thick {
            for ((gain, fast), amount) in gains.iter_mut().zip(&fasts).zip(&amounts) {
                let under = (THICK_LEVEL - approx::log2(*fast)).clamp(0.0, THICK_RANGE);
                *gain = approx::exp2(-amount.min(0.0) * THICK_PART * under);
            }
        }
        if is_sharp {
            let levels = fasts.iter().zip(&slows);
            for ((gain, (fast, slow)), amount) in gains.iter_mut().zip(levels).zip(&amounts) {
                let above = approx::log2(*fast / *slow).clamp(-SHARP_RANGE, SHARP_RANGE);
                *gain *= approx::exp2(amount.max(0.0) * above);
            }
        }
        multiply(channels, &gains[..frames]);
    }

    /// Tell if silence does not move the followers.
    pub(super) fn at_rest(&self) -> bool {
        !self.is_on() || self.fast == FLOOR && self.slow == FLOOR && self.warm == 0
    }

    /// Move the followers over frames of silence.
    pub(super) fn idle(&mut self, frames: usize) {
        let mut rest = frames;
        while rest > 0 && !self.at_rest() {
            let count = rest.min(PART);
            let levels = [0.0; PART];
            self.follow(&levels[..count], &mut [0.0; PART], &mut [0.0; PART]);
            rest -= count;
        }
    }
}

/// The feedback of one band: its output goes back to its input after one
/// period of a frequency.
#[derive(Debug, Clone)]
pub(super) struct Feedback {
    rate: f32,
    pub(super) amount: Glide,
    /// The place of the other channel: -1 is crossed, 0 is mono, 1 is stereo.
    pub(super) spread: Glide,
    /// The delay of the line in frames: the loop without the oversampler.
    pub(super) delay: Glide,
    /// The delay that the frequency wants.
    wanted: f32,
    lines: [Box<[f32]>; 2],
    /// The number of frames that went into the lines. Its low bits are the place.
    written: usize,
    /// The frames of silence since the last sound went into the lines.
    silent: usize,
    /// The frames since the last sound of the input, up to [`Self::end`].
    quiet: u32,
    /// The gain of the loop: it goes to 0 after the input ends.
    open: f32,
    /// The gain of the sound that goes into the lines: it fades in when the
    /// feedback goes on in a sound. Else that sound comes back with a click.
    fill: f32,
}

impl Feedback {
    pub(super) fn new(rate: f32, index: &BandParams) -> Self {
        let longest = delay_of(PARAMS[index.feedback_freq].min, rate);
        // A power of two: a bit mask gives the place in the line.
        let frames = (longest as usize + 2 * PART).next_power_of_two();
        Self {
            rate,
            amount: Glide::at(0.0),
            spread: Glide::at(0.0),
            delay: Glide::at(1.0),
            wanted: 1.0,
            lines: std::array::from_fn(|_| vec![0.0; frames].into_boxed_slice()),
            written: 0,
            silent: usize::MAX,
            quiet: 0,
            open: 1.0,
            fill: 1.0,
        }
    }

    pub(super) fn is_on(&self) -> bool {
        !self.amount.is_zero()
    }

    /// Go to the values of the band. `starts` tells that the band did not run before.
    pub(super) fn plan(&mut self, ramps: &Ramps<PARAM_COUNT>, index: &BandParams, starts: bool) {
        let was_on = self.is_on() && !starts;
        self.amount.to = ramps.get(index.feedback);
        self.spread.to = ramps.get(index.spread);
        self.wanted = delay_of(ramps.get(index.feedback_freq), self.rate);
        if was_on {
            let step = LOOP_SPEED * PART as f32;
            let from = self.delay.from;
            self.delay.to = from + (self.wanted - from).clamp(-step, step);
        } else {
            self.delay = Glide::at(self.wanted);
            self.clear();
            (self.quiet, self.open, self.fill) = (0, 1.0, 0.0);
        }
    }

    /// Tell if the loop is on the way to a new length.
    pub(super) fn is_gliding(&self) -> bool {
        self.is_on() && self.delay.to != self.wanted
    }

    /// The number of frames after the last input at which the loop is open.
    fn end(&self) -> u32 {
        ((LOOP_HOLD + LOOP_FADE) * self.rate) as u32
    }

    /// Fill the lines with silence.
    fn clear(&mut self) {
        if !self.is_clear() {
            self.lines.iter_mut().for_each(|line| line.fill(0.0));
            self.silent = usize::MAX;
        }
    }

    /// Go to the state after a long silence.
    pub(super) fn rest(&mut self) {
        self.clear();
        (self.quiet, self.open, self.fill) = (self.end(), 0.0, 1.0);
    }

    /// Tell if the lines hold only silence.
    pub(super) fn is_clear(&self) -> bool {
        self.silent >= self.lines[0].len()
    }

    /// The right channel starts as a copy of the left one.
    pub(super) fn copy_left(&mut self) {
        if !self.is_clear() {
            let [left, right] = &mut self.lines;
            right.copy_from_slice(left);
        }
    }

    /// Give the number of frames, at most `frames`, that the loop can run at a
    /// time: a frame needs the output that is one delay before it.
    pub(super) fn room(&self, frames: usize) -> usize {
        (self.delay.from.min(self.delay.to) as usize).clamp(1, frames)
    }

    /// Move the loop gain over the frames of the input and give it for each frame.
    fn follow(&mut self, levels: &[f32], opens: &mut [f32]) {
        let end = self.end();
        let frames = levels.len() as u32;
        if self.open == 1.0 && self.quiet + frames < (LOOP_HOLD * self.rate) as u32 {
            // The loop stays closed: the usual case.
            self.quiet = match levels.iter().rposition(|level| *level > LOOP_LEVEL) {
                Some(last) => frames - 1 - last as u32,
                None => self.quiet + frames,
            };
            opens[..levels.len()].fill(1.0);
            return;
        }
        let fade = 1.0 / (LOOP_FADE * self.rate);
        for (level, out) in levels.iter().zip(opens) {
            self.quiet = if *level > LOOP_LEVEL {
                0
            } else {
                (self.quiet + 1).min(end)
            };
            let left = ((end - self.quiet) as f32 * fade).min(1.0);
            // The first frame of a new sound comes out after the latency:
            // the loop is full then.
            self.open = (left * left).min(self.open + 1.0 / LATENCY as f32);
            *out = self.open;
        }
    }

    /// Add the feedback to a part of the band, at most [`Self::room`] frames.
    /// `opens` gets the gain of the loop for each frame.
    pub(super) fn add(&mut self, start: usize, channels: &mut [[f32; PART]], opens: &mut [f32]) {
        let frames = opens.len();
        let mut levels = [0.0; PART];
        peaks(channels, &mut levels[..frames]);
        self.follow(&levels[..frames], opens);
        let mut taps: Stereo = [[0.0; PART]; 2];
        for (line, taps) in self.lines.iter().zip(&mut taps).take(channels.len()) {
            self.read(line, start, &mut taps[..frames]);
        }
        let mut gains = self.amount.line(start);
        gains
            .iter_mut()
            .zip(&*opens)
            .for_each(|(gain, open)| *gain *= open);
        if let [left, right] = channels {
            widen(&mut taps, &self.spread.line(start));
            add_product(left, &taps[0], &gains, frames);
            add_product(right, &taps[1], &gains, frames);
        } else {
            add_product(&mut channels[0], &taps[0], &gains, frames);
        }
    }

    /// Read a line at the delay, between two frames.
    fn read(&self, line: &[f32], start: usize, out: &mut [f32]) {
        let mask = line.len() - 1;
        let place = |delay: f32| {
            let whole = delay as usize;
            (whole, delay - whole as f32)
        };
        if self.delay.from == self.delay.to {
            let (whole, part) = place(self.delay.to);
            // One slice in most cases: the compiler takes some frames at a time.
            let mut samples = [0.0; PART + 1];
            let samples = &mut samples[..=out.len()];
            let first = self.written.wrapping_sub(whole + 1) & mask;
            let count = samples.len().min(line.len() - first);
            let (head, tail) = samples.split_at_mut(count);
            head.copy_from_slice(&line[first..first + count]);
            tail.copy_from_slice(&line[..tail.len()]);
            for (y, pair) in out.iter_mut().zip(samples.windows(2)) {
                *y = pair[1] + (pair[0] - pair[1]) * part;
            }
        } else {
            let delay = self.delay.values(start);
            for (n, y) in out.iter_mut().enumerate() {
                let (whole, part) = place(delay(n));
                let newer = line[(self.written + n).wrapping_sub(whole) & mask];
                let older = line[(self.written + n).wrapping_sub(whole + 1) & mask];
                *y = newer + (older - newer) * part;
            }
        }
    }

    /// Put the output of the band into the lines. `voiced` is the part of the
    /// band that is not in a fade. A soft limit keeps the loop under 1.
    pub(super) fn write<'a>(
        &mut self,
        start: usize,
        voiced: Glide,
        taps: impl Iterator<Item = &'a mut [f32]>,
    ) {
        let mask = self.lines[0].len() - 1;
        let step = 1.0 / (LOOP_FILL * self.rate);
        let mut sounds = false;
        let mut frames = 0;
        for (line, taps) in self.lines.iter_mut().zip(taps) {
            frames = taps.len();
            for x in taps.iter_mut() {
                *x = flush_tiny(approx::tanh(*x));
            }
            voiced.apply(start, taps);
            if self.fill < 1.0 {
                let mut fill = self.fill;
                for x in taps.iter_mut() {
                    fill = (fill + step).min(1.0);
                    *x *= fill;
                }
            }
            sounds |= taps.iter().any(|x| !is_silent(*x));
            let first = self.written & mask;
            let count = taps.len().min(line.len() - first);
            let (head, tail) = taps.split_at(count);
            line[first..first + count].copy_from_slice(head);
            line[..tail.len()].copy_from_slice(tail);
        }
        for _ in 0..frames {
            if self.fill >= 1.0 {
                break;
            }
            self.fill = (self.fill + step).min(1.0);
        }
        self.written = self.written.wrapping_add(frames);
        self.silent = if sounds {
            0
        } else {
            self.silent.saturating_add(frames)
        };
    }

    /// Tell if a sound waits in the lines and can come out.
    pub(super) fn has_echo(&self) -> bool {
        self.is_on() && self.open > 0.0 && !self.is_clear()
    }

    /// Tell if silence does not move the loop.
    pub(super) fn at_rest(&self) -> bool {
        !self.is_on() || self.open == 0.0 && self.is_clear()
    }

    /// Move the loop gain over frames of silence.
    pub(super) fn idle(&mut self, frames: usize) {
        let mut rest = frames;
        while rest > 0 && self.is_on() && (self.quiet < self.end() || self.open > 0.0) {
            let count = rest.min(PART);
            self.follow(&[0.0; PART][..count], &mut [0.0; PART]);
            rest -= count;
        }
    }
}

/// Give the delay of the line in frames for a loop that rings at `hz`.
///
/// The oversampler is a part of the loop. The DC blocker moves the phase of a
/// low tone ahead: the ring of a quiet loop gets higher, and the square wave
/// of a loud loop does not. The line gets longer by the middle of both: from 30 Hz
/// the pitch is right within 3 %.
fn delay_of(hz: f32, rate: f32) -> f32 {
    let ahead = (DC_CUTOFF / hz).atan() / std::f32::consts::TAU;
    ((1.0 + 0.5 * ahead) * rate / hz - LATENCY as f32).max(1.0)
}
