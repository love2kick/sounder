//! The tail of the types with a tank: allpass filters and 16 delay lines
//! that feed each other through a matrix without loss.
//!
//! Each line loses the same part of its level for each second, so all
//! resonances of a band decay together: no single one rings on.

use super::shape::{self, ALLPASSES, Geometry, INJECT, LINES, Loss};
use super::{Kind, Stereo};
use crate::approx;
use crate::effects::OnePole;
use crate::oversample::PART;
use crate::silence::is_silent;
use crate::smoothed::{Glide, Switch};

/// The frames after the end of a line that repeat its start, so each read
/// of a part is one slice.
const GUARD: usize = PART + 8;

/// The level under which a sound in a line ends (-180 dB). Without it a tail
/// decays into subnormal numbers and never ends.
const END: f32 = 1e-9;

/// The cutoff in Hz of the DC blocker before the tank.
const DC_CUTOFF: f32 = 10.0;

/// The number of lines that move: each second one, from the second line.
const MOVING: usize = LINES / 2;

/// The rates in Hz of the lines that move, from the shortest to the longest.
const MOVE_RATES: [f32; MOVING] = [1.10, 0.91, 0.75, 0.62, 0.51, 0.42, 0.35, 0.29];

/// The largest change of the pitch in cents, at a modulation of 1.
const MOVE_CENTS: f32 = 6.0;

/// The longest way of a line in ms (6 cents at the slowest rate need 1.91 ms),
/// and the largest part of its length.
const MOVE_MS: f32 = 2.0;
const MOVE_PART: f32 = 0.2;

/// The time in seconds in which the modulation goes from 0 to 1. A faster
/// change is a bend of the pitch.
const MOVE_SECONDS: f32 = 0.5;

/// Give 0 for a sound that ends.
#[inline(always)]
fn end(x: f32) -> f32 {
    if x.abs() < END { 0.0 } else { x }
}

/// A delay line that gives its frames as slices.
#[derive(Debug, Clone)]
pub(super) struct Line {
    /// The frames, and [`GUARD`] frames that repeat the first ones.
    buffer: Box<[f32]>,
    len: usize,
    write: usize,
}

impl Line {
    /// Make a line for delays of at most `longest` frames.
    pub(super) fn new(longest: usize) -> Self {
        let len = longest + GUARD;
        Self {
            buffer: vec![0.0; len + GUARD].into_boxed_slice(),
            len,
            write: 0,
        }
    }

    /// Give `count` frames from the one that is `delay` frames before the
    /// next write. `count` is at most [`GUARD`].
    #[inline]
    pub(super) fn frames(&self, delay: usize, count: usize) -> &[f32] {
        debug_assert!(count <= delay.min(GUARD) && delay <= self.len);
        let at = self.write + self.len - delay;
        let at = if at >= self.len { at - self.len } else { at };
        &self.buffer[at..at + count]
    }

    /// Write at most [`PART`] frames.
    #[inline]
    pub(super) fn write(&mut self, samples: &[f32]) {
        let first = samples.len().min(self.len - self.write);
        let (head, rest) = samples.split_at(first);
        self.put(self.write, head);
        self.put(0, rest);
        self.write += samples.len();
        if self.write >= self.len {
            self.write -= self.len;
        }
    }

    fn put(&mut self, at: usize, samples: &[f32]) {
        self.buffer[at..at + samples.len()].copy_from_slice(samples);
        if at < GUARD {
            let count = samples.len().min(GUARD - at);
            self.buffer[self.len + at..][..count].copy_from_slice(&samples[..count]);
        }
    }

    /// Fill the line with silence.
    pub(super) fn clear(&mut self) {
        self.buffer.fill(0.0);
    }
}

/// The lengths of a part: the old and the new ones, and the place of the
/// cross-fade between them (0 is the old one).
#[derive(Debug, Clone, Copy)]
pub(super) struct Crossing {
    pub(super) old: Geometry,
    pub(super) new: Geometry,
    pub(super) place: Glide,
}

impl Crossing {
    /// Tell if the two lengths are not the same now.
    pub(super) fn runs(&self) -> bool {
        !self.place.is_zero()
    }
}

/// The slow movement of the lines.
#[derive(Debug, Clone)]
struct Movement {
    rate: f32,
    /// The amount, from 0 to 1. It follows its target slowly.
    amount: f32,
    phases: [f32; MOVING],
    /// The way of each line in frames, for the old and the new lengths.
    ways: [[Glide; MOVING]; 2],
}

impl Movement {
    /// Move by one part.
    fn step(&mut self, target: f32, lengths: [&[usize; LINES]; 2]) {
        let step = PART as f32 / (MOVE_SECONDS * self.rate);
        self.amount += (target - self.amount).clamp(-step, step);
        for way in self.ways.as_flattened_mut() {
            way.settle();
        }
        if self.amount == 0.0 {
            for way in self.ways.as_flattened_mut() {
                way.to = 0.0;
            }
            return;
        }
        // The change of the pitch is the change of the delay for each frame.
        let bend = approx::exp2(self.amount * MOVE_CENTS / 1_200.0) - 1.0;
        for (n, hz) in MOVE_RATES.into_iter().enumerate() {
            let phase = &mut self.phases[n];
            *phase += hz * PART as f32 / self.rate;
            if *phase >= 1.0 {
                *phase -= 1.0;
            }
            let sine = approx::sin_cycles_positive(*phase);
            let depth = bend / (std::f32::consts::TAU * hz) * self.rate;
            for (ways, lengths) in self.ways.iter_mut().zip(lengths) {
                let longest = lengths[2 * n + 1] as f32 * MOVE_PART;
                ways[n].to = sine * depth.min(longest);
            }
        }
    }
}

/// Read a line at a delay that moves, between the frames (cubic).
fn read_moving(line: &Line, delay: usize, way: Glide, start: usize, out: &mut [f32]) {
    let value = way.values(start);
    let count = out.len();
    let (first, last) = (value(0).floor(), value(count - 1).floor());
    // The oldest frame that the four points need.
    let oldest = first.max(last) as i32 + 2;
    let spread = (first - last).abs() as usize;
    let place = (delay as i32 + oldest) as usize;
    let frames = line.frames(place, count + spread + 3);
    let point = |frames: &[f32], f: f32| {
        // The points at the delays 2, 1, 0 and -1 from the whole frame.
        let (c, b, a, z) = (frames[0], frames[1], frames[2], frames[3]);
        let (up, down) = (f + 1.0, 1.0 - f);
        let far = 2.0 - f;
        a * up * down * far * 0.5 + b * f * up * far * 0.5
            - z * f * down * far * (1.0 / 6.0)
            - c * f * up * down * (1.0 / 6.0)
    };
    if spread == 0 {
        // The whole part of the delay is the same: the processor takes four frames at a time.
        for (n, (out, frames)) in out.iter_mut().zip(frames.windows(4)).enumerate() {
            *out = point(frames, value(n) - first);
        }
    } else {
        for (n, out) in out.iter_mut().enumerate() {
            let way = value(n);
            let whole = way.floor();
            let at = n + (oldest - 2 - whole as i32) as usize;
            *out = point(&frames[at..at + 4], way - whole);
        }
    }
}

/// The values of the tank for one part.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tone {
    /// The filters of the lines at the start and at the end of the part.
    pub(super) loss: [Loss; 2],
    /// The one-pole coefficients of the low shelf and of the high shelf.
    pub(super) poles: (f32, f32),
    pub(super) diffusion: Glide,
    /// The gain of the input of the lines.
    pub(super) inlet: Glide,
}

/// The tank with its allpass filters.
#[derive(Debug, Clone)]
pub(super) struct Tank {
    lines: [Line; LINES],
    /// The states of the shelves of each line.
    lows: [f32; LINES],
    highs: [f32; LINES],
    allpasses: [[Line; ALLPASSES]; 2],
    allpass_frames: [[usize; ALLPASSES]; 2],
    dc: [OnePole; 2],
    dc_coefficient: f32,
    movement: Movement,
    /// The fade of the input after the tank starts in a sound. A cut in the
    /// sound would come back after each line.
    pub(super) fill: Switch,
    /// The bits of all frames that went into a line or an allpass filter in this part.
    written: u32,
    /// The frames since the last sound went into one of them, in whole parts.
    silent: usize,
    /// The frames after which a silent tank is empty.
    longest: usize,
}

impl Tank {
    pub(super) fn new(kind: Kind, rate: f32) -> Self {
        let way = (MOVE_MS * 0.001 * rate) as usize + 2;
        let lines = std::array::from_fn(|i| shape::longest_line(i, rate) + way);
        let sides = Kind::ALL.map(|kind| shape::allpass_frames(kind, rate));
        let allpass = |side: usize, n: usize| {
            let longest = sides.iter().map(|frames| frames[side][n]).max();
            Line::new(longest.unwrap_or(0))
        };
        Self {
            lines: lines.map(Line::new),
            lows: [0.0; LINES],
            highs: [0.0; LINES],
            allpasses: std::array::from_fn(|side| std::array::from_fn(|n| allpass(side, n))),
            allpass_frames: shape::allpass_frames(kind, rate),
            dc: [OnePole::default(); 2],
            dc_coefficient: OnePole::coefficient(DC_CUTOFF, rate),
            movement: Movement {
                rate,
                amount: 0.0,
                phases: [0.0; MOVING],
                ways: [[Glide::at(0.0); MOVING]; 2],
            },
            fill: Switch::new(true, rate),
            written: 0,
            silent: usize::MAX,
            longest: lines.into_iter().max().unwrap_or(0) + GUARD,
        }
    }

    /// Start empty with the filters of a type. `sounding` tells that a sound
    /// can come in now, so it fades in.
    pub(super) fn restart(&mut self, kind: Kind, rate: f32, sounding: bool) {
        self.clear();
        self.allpass_frames = shape::allpass_frames(kind, rate);
        self.fill = Switch::new(!sounding, rate);
        self.fill.set(true);
    }

    /// Remove all sound.
    pub(super) fn clear(&mut self) {
        if !self.is_clear() {
            let allpasses = self.allpasses.iter_mut().flatten();
            self.lines.iter_mut().chain(allpasses).for_each(Line::clear);
            self.silent = usize::MAX;
        }
        self.lows = [0.0; LINES];
        self.highs = [0.0; LINES];
        self.dc = [OnePole::default(); 2];
    }

    /// Tell if no sound is in the tank.
    pub(super) fn is_clear(&self) -> bool {
        self.silent >= self.longest
            && self.dc.iter().all(OnePole::is_clear)
            && self.lows.iter().chain(&self.highs).all(|&x| is_silent(x))
    }

    /// Start the movement of the lines from its first place: a sound comes
    /// into an empty tank.
    pub(super) fn start_movement(&mut self) {
        self.movement.phases = [0.0; MOVING];
        self.movement.ways = [[Glide::at(0.0); MOVING]; 2];
    }

    /// Move the lines by one part towards the amount `target`.
    pub(super) fn step_movement(&mut self, target: f32, crossing: &Crossing) {
        let lengths = [&crossing.old.lines, &crossing.new.lines];
        self.movement.step(target, lengths);
    }

    /// Give the amount of the movement now.
    pub(super) fn movement(&self) -> f32 {
        self.movement.amount
    }

    /// Process `count` frames that start `start` frames after the start of
    /// the part. `sides` has the input of the tail and gets its output.
    pub(super) fn process(
        &mut self,
        tone: &Tone,
        crossing: &Crossing,
        start: usize,
        count: usize,
        sides: &mut Stereo,
    ) {
        let mut bits = 0;
        for (side, samples) in sides.iter_mut().enumerate() {
            let samples = &mut samples[..count];
            for x in &mut *samples {
                *x = self.dc[side].high(*x, self.dc_coefficient);
            }
            let coefficients = tone.diffusion.line(start);
            for (line, frames) in self.allpasses[side]
                .iter_mut()
                .zip(self.allpass_frames[side])
            {
                bits |= allpass(line, frames, &coefficients, samples);
            }
            tone.inlet.apply(start, samples);
        }

        let mut waves = [[0.0; PART]; LINES];
        self.read(crossing, start, count, &mut waves);
        let output = outputs(&waves, count);
        self.lose(tone, start, count, &mut waves);
        mix_lines(&mut waves, count);
        for (i, (line, wave)) in self.lines.iter_mut().zip(&mut waves).enumerate() {
            let wave = &mut wave[..count];
            let gain = if i % 8 < 4 { INJECT } else { -INJECT };
            for (x, input) in wave.iter_mut().zip(&sides[i % 2]) {
                *x = end(*x + gain * input);
                bits |= x.to_bits();
            }
            line.write(wave);
        }
        *sides = output;
        self.written |= bits;
    }

    /// Count the silence at the end of each whole part, so the size of the
    /// calls does not matter.
    pub(super) fn end_part(&mut self) {
        self.silent = silence_after(self.silent, &mut self.written);
    }

    /// Read all lines.
    fn read(&self, crossing: &Crossing, start: usize, count: usize, waves: &mut [[f32; PART]]) {
        let read = |i: usize, geometry: usize, out: &mut [f32]| {
            let lengths = [&crossing.old, &crossing.new][geometry];
            let (line, delay) = (&self.lines[i], lengths.lines[i]);
            let way = self.movement.ways[geometry][i / 2];
            if i.is_multiple_of(2) || way.is_zero() {
                out.copy_from_slice(line.frames(delay, count));
            } else {
                read_moving(line, delay, way, start, out);
            }
        };
        for (i, wave) in waves.iter_mut().enumerate() {
            let wave = &mut wave[..count];
            read(i, 0, wave);
            if crossing.runs() {
                let mut new = [0.0; PART];
                read(i, 1, &mut new[..count]);
                let place = crossing.place.values(start);
                for (n, (x, new)) in wave.iter_mut().zip(new).enumerate() {
                    *x += (new - *x) * place(n);
                }
            }
        }
    }

    /// Run the filters of the lines.
    fn lose(&mut self, tone: &Tone, start: usize, count: usize, waves: &mut [[f32; PART]; LINES]) {
        // Each frame of a filter needs the frame before it, so the processor
        // can work on four lines at a time, but not on four frames.
        let mut frames = [[0.0; LINES]; PART];
        for (n, frame) in frames[..count].iter_mut().enumerate() {
            for (x, wave) in frame.iter_mut().zip(&*waves) {
                *x = wave[n];
            }
        }
        let [from, to] = &tone.loss;
        let mut loss = *to;
        let moves = from != to;
        let (mut lows, mut highs) = (self.lows, self.highs);
        for (n, frame) in frames[..count].iter_mut().enumerate() {
            if moves {
                let place = (start + n + 1) as f32 / PART as f32;
                for i in 0..LINES {
                    loss.low[i] = from.low[i] + (to.low[i] - from.low[i]) * place;
                    loss.through[i] = from.through[i] + (to.through[i] - from.through[i]) * place;
                    loss.rest[i] = from.rest[i] + (to.rest[i] - from.rest[i]) * place;
                }
            }
            for i in 0..LINES {
                let x = frame[i];
                let low = lows[i] + tone.poles.0 * (x - lows[i]);
                let y = x + loss.low[i] * low;
                let high = highs[i] + tone.poles.1 * (y - highs[i]);
                lows[i] = settle(low);
                highs[i] = settle(high);
                frame[i] = loss.through[i] * y + loss.rest[i] * high;
            }
        }
        (self.lows, self.highs) = (lows, highs);
        for (n, frame) in frames[..count].iter().enumerate() {
            for (x, wave) in frame.iter().zip(&mut *waves) {
                wave[n] = *x;
            }
        }
    }
}

/// Give the frames of silence after a part with the sample bits `written`, and clear them.
pub(super) fn silence_after(silent: usize, written: &mut u32) -> usize {
    match std::mem::take(written) {
        0 => silent.saturating_add(PART),
        _ => 0,
    }
}

/// Give 0 for the state of a filter that is far below the end of a sound.
#[inline(always)]
fn settle(x: f32) -> f32 {
    if x.abs() < END * 1e-6 { 0.0 } else { x }
}

/// Run an allpass filter in place. Give the bits of the frames that went into its line.
fn allpass(line: &mut Line, frames: usize, coefficients: &[f32; PART], samples: &mut [f32]) -> u32 {
    let mut written = [0.0; PART];
    let written = &mut written[..samples.len()];
    let mut bits = 0;
    let delayed = line.frames(frames, samples.len());
    let values = delayed.iter().zip(coefficients);
    for ((x, v), (d, c)) in samples.iter_mut().zip(&mut *written).zip(values) {
        *v = end(*x + c * d);
        *x = d - c * *v;
        bits |= v.to_bits();
    }
    line.write(written);
    bits
}

/// Give the left and the right output: two sums of all lines that have
/// nothing in common.
fn outputs(waves: &[[f32; PART]; LINES], count: usize) -> Stereo {
    let mut out = [[0.0; PART]; 2];
    for (i, wave) in waves.iter().enumerate() {
        let signs = [i < LINES / 2, i % 2 == 0];
        for (out, plus) in out.iter_mut().zip(signs) {
            let pairs = out[..count].iter_mut().zip(wave);
            if plus {
                pairs.for_each(|(out, x)| *out += x);
            } else {
                pairs.for_each(|(out, x)| *out -= x);
            }
        }
    }
    out
}

/// Multiply the lines with the Hadamard matrix of order 16, with the factor
/// 0.25: each line goes into all lines, and no energy is lost.
fn mix_lines(waves: &mut [[f32; PART]; LINES], count: usize) {
    // Two steps with four lines at a time.
    for (step, gain) in [(4, 0.25), (1, 1.0)] {
        for first in (0..LINES).filter(|i| i / step % 4 == 0) {
            let [a, b, c, d] = waves
                .get_disjoint_mut([first, first + step, first + 2 * step, first + 3 * step])
                .unwrap_or_else(|_| unreachable!("the four lines are different"));
            for n in 0..count.min(PART) {
                let (p, q) = (a[n] + b[n], a[n] - b[n]);
                let (r, s) = (c[n] + d[n], c[n] - d[n]);
                a[n] = (p + r) * gain;
                b[n] = (q + s) * gain;
                c[n] = (p - r) * gain;
                d[n] = (q - s) * gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_gives_the_frames_of_each_delay_over_its_end() {
        let mut line = Line::new(100);
        let mut written: Vec<f32> = vec![0.0; 200];
        for part in 0..40 {
            let samples: Vec<f32> = (0..part % PART + 1)
                .map(|n| (part * 100 + n) as f32)
                .collect();
            line.write(&samples);
            written.extend(samples);
            for delay in [1, 7, PART, 99, 100] {
                let count = delay.min(GUARD);
                let from = written.len() - delay;
                assert_eq!(line.frames(delay, count), &written[from..from + count]);
            }
        }
    }

    #[test]
    fn the_matrix_is_the_hadamard_matrix_and_keeps_the_energy() {
        for from in 0..LINES {
            let mut waves = [[0.0; PART]; LINES];
            waves[from][3] = 1.0;
            mix_lines(&mut waves, 5);
            for (to, wave) in waves.iter().enumerate() {
                let sign = if (from & to).count_ones() % 2 == 0 {
                    0.25
                } else {
                    -0.25
                };
                assert_eq!(wave[3], sign, "from {from} to {to}");
                assert_eq!(wave[4], 0.0);
            }
        }
    }

    #[test]
    fn a_moving_read_follows_a_slow_sine() {
        let mut line = Line::new(300);
        let sine = |n: f32| (n * 0.05).sin();
        let mut written = 0;
        for _ in 0..12 {
            let samples: Vec<f32> = (0..PART).map(|n| sine((written + n) as f32)).collect();
            line.write(&samples);
            written += PART;
        }
        // The way passes a whole frame in the part.
        for way in [
            Glide {
                from: -3.2,
                to: -2.7,
            },
            Glide { from: 4.1, to: 3.9 },
            Glide::at(0.5),
        ] {
            let mut out = [0.0; PART];
            read_moving(&line, 200, way, 0, &mut out);
            let value = way.values(0);
            for (n, x) in out.iter().enumerate() {
                let at = (written + n) as f32 - 200.0 - value(n);
                assert!((x - sine(at)).abs() < 1e-4, "{n}: {x} {}", sine(at));
            }
        }
    }
}
