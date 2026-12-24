//! The full path of the delay: two times, the loop with its functions, width and ducking.
//!
//! Values change in steps of [`PART`] frames with a line between them, at
//! fixed frames after the first sound, so the size of the calls does not
//! change the samples. The parts of the loop that are off do no work.

use std::ops::Range;

use super::blur::Blur;
use super::movement::{self, Movement};
use super::shape::{self, Drive};
use super::windows::{Clock, Windows};
use super::*;
use crate::effects::ducker::Ducker;
use crate::effects::line::{self, CROSS_SECONDS, Crossing, end};
use crate::oversample::PART;
use crate::silence::is_silent;
use crate::smoothed::{Glide, Switch, approach};

/// The samples of both sides of a part of a block.
type Stereo = [[f32; PART]; 2];

/// The values that change in a line over a part.
#[derive(Debug, Clone, Copy)]
struct Gains {
    /// The feedback, divided by the level after the curve.
    feedback: Glide,
    /// The gain before the curve, the part of the curve and the level after it.
    input: Glide,
    blend: Glide,
    level: Glide,
    /// The part of the curve `Digital`.
    digital: Glide,
    ping_pong: Glide,
    /// The part of the reverse read.
    reverse: Glide,
    /// The part of the held loop in the write.
    hold: Glide,
    /// The coefficients of the two cuts.
    low: Glide,
    high: Glide,
    /// The part of the same side and of the other side, for the width.
    same: Glide,
    other: Glide,
    mix: Glide,
}

impl Gains {
    const OFF: Self = {
        let (zero, one) = (Glide { from: 0.0, to: 0.0 }, Glide { from: 1.0, to: 1.0 });
        Self {
            feedback: zero,
            input: one,
            blend: zero,
            level: one,
            digital: zero,
            ping_pong: zero,
            reverse: zero,
            hold: zero,
            low: zero,
            high: zero,
            same: one,
            other: zero,
            mix: zero,
        }
    };

    fn settle(&mut self) {
        for glide in [
            &mut self.feedback,
            &mut self.input,
            &mut self.blend,
            &mut self.level,
            &mut self.digital,
            &mut self.ping_pong,
            &mut self.reverse,
            &mut self.hold,
            &mut self.low,
            &mut self.high,
            &mut self.same,
            &mut self.other,
            &mut self.mix,
        ] {
            glide.settle();
        }
    }
}

/// The state of the full path.
#[derive(Debug, Clone)]
pub(super) struct Full {
    /// Tells if the full path runs, not the plain one.
    pub(super) runs: bool,
    /// Tells that no sound is left and nothing moves: silence costs nothing,
    /// and the next sound starts a part.
    pub(super) resting: bool,
    /// The frames of the part that are done.
    place: usize,
    /// The delay of the right side in frames, with a glide.
    right: SmoothedValue,
    /// The cross-fade to new times (`Digital`).
    crossing: Crossing<[f32; 2]>,
    ping_pong: Switch,
    digital: Switch,
    reverse: Switch,
    /// The part of the frozen loop in the write.
    hold: f32,
    gains: Gains,
    movement: Movement,
    blur: Blur,
    windows: [Windows; 2],
    pub(super) clock: Clock,
    /// The length of the frozen loop of each side in frames.
    held: [usize; 2],
    pub(super) ducker: Ducker,
}

impl Full {
    pub(super) fn new(rate: f32) -> Self {
        let off = Switch::new(false, rate);
        Self {
            runs: false,
            resting: false,
            place: 0,
            right: SmoothedValue::new(1.0, 0),
            crossing: Crossing::at([1.0; 2]),
            ping_pong: off,
            digital: off,
            reverse: off,
            hold: 0.0,
            gains: Gains::OFF,
            movement: Movement::new(rate),
            blur: Blur::new(rate),
            windows: [Windows::new(rate); 2],
            clock: Clock::default(),
            held: [1; 2],
            ducker: Ducker::new(rate),
        }
    }

    /// Remove all sound.
    pub(super) fn clear(&mut self) {
        self.blur.clear();
        self.ducker.reset();
    }
}

impl Echo {
    fn is_on(&self, index: usize) -> bool {
        self.ramps.target(index) > 0.5
    }

    /// Tell if a new value of a parameter needs the full path.
    pub(super) fn needs_full(&self, index: usize, value: f32) -> bool {
        let Some(info) = PARAMS.get(index).filter(|_| !self.full.runs) else {
            return false;
        };
        match index {
            // The change has a fade, if a sound can be in the line.
            PING_PONG => info.clamp(value) != self.ramps.target(index) && !self.line.is_clear(),
            // These have no sound without another value.
            0..RIGHT_TIME | MOD_RATE => false,
            _ => info.clamp(value) != info.default,
        }
    }

    /// Tell if the plain path can give the sound of the values now.
    pub(super) fn has_plain_values(&self) -> bool {
        (RIGHT_TIME..COUNT)
            .filter(|index| *index != MOD_RATE)
            .all(|index| {
                let neutral = PARAMS[index].default;
                self.ramps.target(index) == neutral && self.ramps.get(index) == neutral
            })
    }

    /// Start the full path at the sound of the plain path now.
    pub(super) fn leave_plain(&mut self) {
        self.follow_cuts();
        let movement = movement::Target {
            amount: 0.0,
            ..self.movement_target()
        };
        let off = Switch::new(false, self.rate);
        let full = &mut self.full;
        full.runs = true;
        (full.resting, full.place) = (false, 0);
        full.right = self.delay;
        full.crossing = Crossing::at([self.delay.target(); 2]);
        let ping_pong = self.ramps.get(PING_PONG) >= 0.5;
        full.ping_pong = Switch::new(ping_pong, self.rate);
        (full.digital, full.reverse) = (off, off);
        full.hold = 0.0;
        full.gains = Gains {
            feedback: Glide::at(self.ramps.get(FEEDBACK)),
            ping_pong: Glide::at(if ping_pong { 1.0 } else { 0.0 }),
            low: Glide::at(self.coefficients.0),
            high: Glide::at(self.coefficients.1),
            mix: Glide::at(self.ramps.get(MIX)),
            ..Gains::OFF
        };
        full.movement.start(movement);
        full.blur.start(0.0);
        full.ducker.reset();
    }

    /// Start the full path without a sound: each value is at its target.
    pub(super) fn start_clear(&mut self) {
        self.leave_plain();
        let times = self.target_times();
        self.delay.set_target_in(times[0], 0);
        self.full.right.set_target_in(times[1], 0);
        self.full.crossing = Crossing::at(times);
        self.full.held = self.loop_frames();
        let [ping_pong, digital, reverse] =
            [PING_PONG, CHARACTER, REVERSE].map(|index| Switch::new(self.is_on(index), self.rate));
        let hold = self.ramps.target(FREEZE);
        let full = &mut self.full;
        (full.ping_pong, full.digital) = (ping_pong, digital);
        (full.reverse, full.hold) = (reverse, hold);
        self.rest();
        self.plan();
        self.full.gains.settle();
        self.full.movement.settle();
        self.full.resting = true;
    }

    /// Go back to the first places of all that moves: no sound is left.
    fn rest(&mut self) {
        let target = self.movement_target();
        let blur = self.wanted_blur();
        self.full.movement.start(target);
        self.full.blur.start(blur);
        self.full.resting = true;
        self.full.place = 0;
    }

    /// Leave the rest if a value moves now.
    pub(super) fn wake(&mut self) {
        if self.full.resting && !self.is_idle() {
            (self.full.resting, self.full.place) = (false, 0);
        }
    }

    /// Start the glide to new times. A frozen loop keeps its length, and
    /// `Digital` starts a cross-fade with the next part.
    pub(super) fn glide_to_times(&mut self) {
        let [left, right] = self.target_times();
        if !self.full.runs {
            self.delay.set_target(left);
        } else if !self.is_on(CHARACTER) && !self.is_on(FREEZE) && !self.full.crossing.runs() {
            self.delay.set_target(left);
            self.full.right.set_target(right);
        }
    }

    /// Give the delays that the glides go to.
    fn planned_times(&self) -> [f32; 2] {
        [self.delay.target(), self.full.right.target()]
    }

    /// Start or continue the way to new times.
    fn plan_times(&mut self) {
        let step = PART as f32 / (CROSS_SECONDS * self.rate);
        let crossed = self.full.crossing.runs();
        if self.full.crossing.go(step) {
            return;
        }
        if crossed {
            let [left, right] = self.full.crossing.new;
            self.delay.set_target_in(left, 0);
            self.full.right.set_target_in(right, 0);
        }
        let wanted = self.target_times();
        if self.is_on(FREEZE) || wanted == self.planned_times() {
            return;
        }
        if !self.is_on(CHARACTER) {
            self.glide_to_times();
        } else if !self.delay.is_smoothing() && !self.full.right.is_smoothing() {
            self.full.crossing.start(wanted, step);
        }
    }

    /// Give the length in frames of the loop of each side that Freeze holds.
    fn loop_frames(&self) -> [usize; 2] {
        let times = if self.full.crossing.runs() {
            self.full.crossing.new
        } else {
            self.planned_times()
        };
        shape::held(times, self.is_on(PING_PONG), self.rate)
    }

    /// Give the values that the modulation goes to. A reverse or frozen sound has none.
    fn movement_target(&self) -> movement::Target {
        let off = self.is_on(REVERSE) || self.is_on(FREEZE);
        movement::Target {
            amount: if off {
                0.0
            } else {
                self.ramps.target(MODULATION)
            },
            shape: self.ramps.target(CHARACTER),
            hz: self.ramps.target(MOD_RATE),
        }
    }

    /// Give the coefficient of the diffusion filters, or 0 for no filter.
    fn wanted_blur(&self) -> f32 {
        let now = [self.delay.current(), self.full.right.current()];
        let has_time = [now, self.planned_times(), self.target_times()]
            .into_iter()
            .all(|times| shape::has_blur(times, self.rate));
        if has_time && !self.is_on(REVERSE) && !self.is_on(FREEZE) {
            line::diffusion(self.ramps.target(DIFFUSION))
        } else {
            0.0
        }
    }

    /// Give the lengths of the reverse windows the times of now.
    fn plan_windows(&mut self) {
        let value = |index: usize| self.ramps.target(index);
        let (times, beats) = if self.is_on(FREEZE) {
            (self.planned_times(), None)
        } else {
            (self.target_times(), shape::beats(value))
        };
        let factors = [1.0, f64::from(value(RIGHT_TIME))];
        for ((windows, time), factor) in self.full.windows.iter_mut().zip(times).zip(factors) {
            let beats = beats.map(|beats| beats * factor);
            if windows.set_time(time, beats, self.rate) {
                windows.align(&self.full.clock);
            }
        }
    }

    /// Start the reverse windows now.
    fn start_windows(&mut self) {
        self.plan_windows();
        for windows in &mut self.full.windows {
            windows.start(&self.full.clock);
        }
    }

    /// Put the reverse windows on the grid of the song.
    pub(super) fn align_windows(&mut self) {
        if self.full.runs && self.is_on(REVERSE) {
            for windows in &mut self.full.windows {
                windows.align(&self.full.clock);
            }
        }
    }

    /// Set the fades to the values of the switches.
    fn set_switches(&mut self) {
        let on = [PING_PONG, CHARACTER, REVERSE].map(|index| self.is_on(index));
        let full = &mut self.full;
        let switches = [&mut full.ping_pong, &mut full.digital, &mut full.reverse];
        for (switch, on) in switches.into_iter().zip(on) {
            switch.set(on);
        }
    }

    /// Move all values by one part and set the lines to them.
    fn start_part(&mut self) {
        self.full.gains.settle();
        if !self.ramps.is_idle() {
            for _ in 0..PART {
                if !self.ramps.advance() {
                    break;
                }
            }
        }
        self.plan_times();
        self.plan();
    }

    /// Set the values for the end of the next part.
    fn plan(&mut self) {
        if self.is_on(FREEZE) && self.full.hold == 0.0 {
            self.full.held = self.loop_frames();
        }
        if self.is_on(REVERSE) && self.full.reverse.is_off() {
            self.start_windows();
        } else if !self.full.reverse.is_off() {
            self.plan_windows();
        }
        self.set_switches();
        self.follow_cuts();
        let blur = self.wanted_blur();
        let movement = self.movement_target();
        let now = [self.delay.current(), self.full.right.current()];
        // A longer fade than the loop would mix the loop with itself.
        let fade = shape::edge_frames(self.rate)
            .min(self.full.held[0])
            .min(self.full.held[1]);
        let hold = self.ramps.target(FREEZE);
        let (ramps, full) = (&self.ramps, &mut self.full);
        let gains = &mut full.gains;
        let drive = Drive::new(ramps.get(DRIVE));
        (gains.input.to, gains.blend.to, gains.level.to) = (drive.input, drive.blend, drive.level);
        gains.feedback.to = ramps.get(FEEDBACK) / drive.level;
        gains.digital.to = full.digital.skip(PART);
        gains.ping_pong.to = full.ping_pong.skip(PART);
        gains.reverse.to = full.reverse.skip(PART);
        full.hold = approach(full.hold, hold, PART as f32 / fade as f32);
        gains.hold.to = full.hold;
        (gains.low.to, gains.high.to) = self.coefficients;
        let width = ramps.get(WIDTH);
        gains.same.to = width / 2.0 + 0.5;
        gains.other.to = (1.0 - width) / 2.0;
        gains.mix.to = ramps.get(MIX);
        full.blur.plan(blur);
        full.movement.step(movement, [now, full.crossing.new]);
        full.ducker.plan(ramps.get(DUCKING));
        if self.holds() {
            // The filters do not run: an old sound in them would come back.
            self.clear_filters();
        }
    }

    /// Tell if the loop of this part is only the frozen one.
    fn holds(&self) -> bool {
        let hold = self.full.gains.hold;
        hold.from == 1.0 && hold.to == 1.0
    }

    /// Process frames from the start of `frames`, at most to the end of a
    /// part. Give the number of the frames that are done.
    pub(super) fn process_full(&mut self, frames: &mut [(f32, f32)]) -> usize {
        if self.full.resting {
            return self.process_rest(frames);
        }
        if self.full.place == 0 {
            self.start_part();
        }
        let start = self.full.place;
        let count = frames.len().min(PART - start);
        self.process_part(start, &mut frames[..count]);
        self.full.clock.go(count);
        self.full.place += count;
        if self.full.place == PART {
            self.full.place = 0;
            self.end_part();
        }
        count
    }

    /// Give the silent frames at the start of `frames` without work.
    fn process_rest(&mut self, frames: &mut [(f32, f32)]) -> usize {
        let silent = |frame: &&mut (f32, f32)| is_silent(frame.0) && is_silent(frame.1);
        let amount = self.ramps.get(MIX);
        let mut done = 0;
        for frame in frames.iter_mut().take_while(silent) {
            *frame = mix(*frame, (0.0, 0.0), amount);
            done += 1;
        }
        self.peak = 0.0;
        self.full.clock.go(done);
        if done < frames.len() {
            self.leave_rest();
        }
        done
    }

    fn leave_rest(&mut self) {
        (self.full.resting, self.full.place) = (false, 0);
        if self.is_on(REVERSE) {
            self.start_windows();
        }
    }

    /// End a part: go back to the plain path, or rest if nothing is left.
    fn end_part(&mut self) {
        self.full.blur.end_part();
        let full = &self.full;
        let still = self.delay.is_still() && full.right.is_still();
        if self.has_plain_values()
            && still
            && self.delay.current() == full.right.current()
            && !full.crossing.runs()
            && !full.ping_pong.is_fading()
            && full.digital.is_off()
            && full.reverse.is_off()
            && full.hold == 0.0
            && full.movement.is_off()
            && !full.blur.runs()
            && full.ducker.is_clear()
        {
            self.full.runs = false;
        } else if self.line.is_clear()
            && self.filters_are_clear()
            && (!full.blur.runs() || full.blur.is_clear())
            && full.ducker.is_clear()
            && self.is_idle()
        {
            self.rest();
        }
    }

    /// Tell if no value and no fade moves.
    fn is_idle(&self) -> bool {
        let full = &self.full;
        let at = |switch: &Switch, index: usize| {
            if self.is_on(index) {
                switch.is_full()
            } else {
                switch.is_off()
            }
        };
        self.ramps.is_idle()
            && at(&full.ping_pong, PING_PONG)
            && at(&full.digital, CHARACTER)
            && at(&full.reverse, REVERSE)
            && full.hold == self.ramps.target(FREEZE)
            && !full.crossing.runs()
            && self.delay.is_still()
            && full.right.is_still()
            && (self.is_on(FREEZE) || self.target_times() == self.planned_times())
            && full.movement.is_at(self.movement_target())
            && full.blur.is_at(self.wanted_blur())
    }

    /// Process at most [`PART`] frames, `start` frames after the start of the part.
    fn process_part(&mut self, start: usize, part: &mut [(f32, f32)]) {
        let count = part.len();
        if self.ramps.get(DUCKING) > 0.0 {
            self.full.ducker.follow(part);
        }
        let reads = self.reads(start, count);
        let mut wet: Stereo = [[0.0; PART]; 2];
        let mut from = 0;
        while from < count {
            // A repeat can need the frames before it of the same part.
            let to = count.min(from + self.reach(&reads));
            self.process_loop(start, from..to, &reads, part, &mut wet);
            from = to;
        }

        let full = &mut self.full;
        let gains = &full.gains;
        if gains.same.from != 1.0 || gains.same.to != 1.0 {
            let (same, other) = (gains.same.line(start), gains.other.line(start));
            for n in 0..count {
                let (left, right) = (wet[0][n], wet[1][n]);
                wet[0][n] = left * same[n] + right * other[n];
                wet[1][n] = right * same[n] + left * other[n];
            }
        }
        let mut peak = 0.0_f32;
        for wet in &mut wet {
            full.ducker.gain.apply(start, &mut wet[..count]);
            peak = wet[..count].iter().fold(peak, |peak, x| peak.max(x.abs()));
        }
        self.peak = shown_peak(self.peak, peak, count, self.rate);
        let amount = gains.mix.line(start);
        for (n, frame) in part.iter_mut().enumerate() {
            *frame = mix(*frame, (wet[0][n], wet[1][n]), amount[n]);
        }
    }

    /// Give the delays of the frames of a part and move the glides on.
    fn reads(&mut self, start: usize, count: usize) -> Reads {
        let full = &mut self.full;
        let mut reads = Reads {
            old: [[0.0; PART]; 2],
            new: full.crossing.runs().then_some([[0.0; PART]; 2]),
            nearest: f32::MAX,
        };
        let glides = [&mut self.delay, &mut full.right];
        for (side, (delays, glide)) in reads.old.iter_mut().zip(glides).enumerate() {
            let delays = &mut delays[..count];
            if glide.is_smoothing() {
                delays.fill_with(|| glide.next_value());
            } else {
                delays.fill(glide.current());
            }
            full.movement.ways[0][side].add(start, &[1.0; PART], delays);
        }
        if let Some(new) = &mut reads.new {
            for (side, (delays, time)) in new.iter_mut().zip(full.crossing.new).enumerate() {
                let delays = &mut delays[..count];
                delays.fill(time);
                full.movement.ways[1][side].add(start, &[1.0; PART], delays);
            }
        }
        for delays in reads.old.iter().chain(reads.new.iter().flatten()) {
            reads.nearest = delays[..count].iter().fold(reads.nearest, |a, b| a.min(*b));
        }
        reads
    }

    /// Give the most frames of one step of the loop: all that it reads is
    /// in the line before the step.
    fn reach(&self, reads: &Reads) -> usize {
        let full = &self.full;
        let mut reach = PART;
        if !full.gains.hold.is_zero() {
            reach = reach.min(full.held[0]).min(full.held[1]);
        }
        if !full.gains.reverse.is_zero() {
            reach = reach
                .min(full.windows[0].reach())
                .min(full.windows[1].reach());
        }
        reach.min(reads.nearest as usize).max(1)
    }

    /// Give the wet sound of the frames `range` of a part and write the loop.
    fn process_loop(
        &mut self,
        start: usize,
        range: Range<usize>,
        reads: &Reads,
        part: &[(f32, f32)],
        wet: &mut Stereo,
    ) {
        let (start, count) = (start + range.start, range.len());
        let holds = self.holds();
        let mut back: Stereo = [[0.0; PART]; 2];
        for side in 0..2 {
            let wet = &mut wet[side][range.clone()];
            self.tap(side, start, range.clone(), reads, wet);
            if holds {
                continue;
            }
            let back = &mut back[side][..count];
            back.copy_from_slice(wet);
            if self.full.blur.runs() {
                self.blur(side, start, range.clone(), reads, back);
            }
        }
        let held = self.full.held;
        if holds {
            for (side, back) in back.iter_mut().enumerate() {
                for (ahead, x) in back[..count].iter_mut().enumerate() {
                    *x = end(self.line.whole(side, held[side], ahead));
                }
            }
            self.line.write_sides(&back[0][..count], &back[1][..count]);
            return;
        }
        self.filter(start, count, &mut back);
        let gains = &self.full.gains;
        let (feedback, input) = (gains.feedback.line(start), gains.input.line(start));
        let ping_pong = gains.ping_pong.line(start);
        for (n, (left, right)) in part[range].iter().enumerate() {
            let p = ping_pong[n];
            // The input goes to the left side; the repeats cross from side to side.
            let sides = [left + (0.5 * (left + right) - left) * p, right - right * p];
            let repeats = [
                back[0][n] + (back[1][n] - back[0][n]) * p,
                back[1][n] + (back[0][n] - back[1][n]) * p,
            ];
            for side in 0..2 {
                back[side][n] = sides[side] * input[n] + repeats[side] * feedback[n];
            }
        }
        if !gains.blend.is_zero() {
            let (blend, digital) = (gains.blend.line(start), gains.digital.line(start));
            // The level is in the line, so a new drive changes no repeat of before.
            let level = gains.level.line(start);
            for back in &mut back {
                for (n, x) in back[..count].iter_mut().enumerate() {
                    *x = shape::curve(*x, blend[n], digital[n]) * level[n];
                }
            }
        }
        let hold = (!gains.hold.is_zero()).then(|| gains.hold.line(start));
        for (side, back) in back.iter_mut().enumerate() {
            for (n, x) in back[..count].iter_mut().enumerate() {
                if let Some(hold) = &hold {
                    *x += (self.line.whole(side, held[side], n) - *x) * hold[n];
                }
                *x = end(*x);
            }
        }
        self.line.write_sides(&back[0][..count], &back[1][..count]);
    }

    /// Run the two cuts over both sides: the processor can work on them at the same time.
    fn filter(&mut self, start: usize, count: usize, back: &mut Stereo) {
        let gains = &self.full.gains;
        let (low, high) = (gains.low.line(start), gains.high.line(start));
        let (mut low_cut, mut high_cut) = (self.low_cut, self.high_cut);
        let [left, right] = back;
        for n in 0..count {
            for (side, x) in [&mut left[n], &mut right[n]].into_iter().enumerate() {
                *x = low_cut[side].high(high_cut[side].low(*x, high[n]), low[n]);
            }
        }
        (self.low_cut, self.high_cut) = (low_cut, high_cut);
    }

    /// Read the line of a side at its time.
    fn tap(
        &mut self,
        side: usize,
        start: usize,
        range: Range<usize>,
        reads: &Reads,
        out: &mut [f32],
    ) {
        let reverse = self.full.gains.reverse;
        let backward = reverse.from == 1.0 && reverse.to == 1.0;
        if !backward {
            let place = self.full.crossing.place;
            reads.read(&self.line, side, range, (0.0, 1.0), place.line(start), out);
        }
        if !reverse.is_zero() {
            let mut sound = [0.0; PART];
            let sound = &mut sound[..out.len()];
            self.full.windows[side].read(&self.line, side, sound);
            let level = reverse.line(start);
            for (n, (out, x)) in out.iter_mut().zip(sound).enumerate() {
                *out = if backward {
                    *x
                } else {
                    *out + (*x - *out) * level[n]
                };
            }
        }
    }

    /// Replace the sound of the loop by the one of the diffusion filters.
    fn blur(
        &mut self,
        side: usize,
        start: usize,
        range: Range<usize>,
        reads: &Reads,
        back: &mut [f32],
    ) {
        let full = &mut self.full;
        let mut early = [0.0; PART];
        let early = &mut early[..back.len()];
        // The filters bring the sound back to its time.
        let shift = (full.blur.late(side), (PART + 2) as f32);
        let place = full.crossing.place.line(start);
        reads.read(&self.line, side, range, shift, place, early);
        full.blur.process(side, start, early);
        let level = full.blur.level;
        if level.from == 1.0 && level.to == 1.0 {
            back.copy_from_slice(early);
        } else if !level.is_zero() {
            let level = level.line(start);
            for (n, (back, x)) in back.iter_mut().zip(early).enumerate() {
                *back += (*x - *back) * level[n];
            }
        }
    }
}

/// The delays in frames of a part of a block, for each side.
struct Reads {
    old: Stereo,
    /// The delays that a cross-fade goes to.
    new: Option<Stereo>,
    /// The shortest of them.
    nearest: f32,
}

impl Reads {
    /// Read the frames `range` of a side. `shift` is the frames by which
    /// the read is earlier, and the shortest delay. `place` is the part of the new delays.
    fn read(
        &self,
        line: &FractionalDelay,
        side: usize,
        range: Range<usize>,
        shift: (f32, f32),
        place: [f32; PART],
        out: &mut [f32],
    ) {
        let sound = |delays: &Stereo, out: &mut [f32]| {
            let mut moved = [0.0; PART];
            let moved = &mut moved[..out.len()];
            for (moved, delay) in moved.iter_mut().zip(&delays[side][range.clone()]) {
                *moved = (delay - shift.0).max(shift.1);
            }
            line.read_run(side, moved, out);
        };
        sound(&self.old, out);
        if let Some(new) = &self.new {
            let mut other = [0.0; PART];
            let other = &mut other[..out.len()];
            sound(new, other);
            for (ahead, (out, x)) in out.iter_mut().zip(other).enumerate() {
                *out += (*x - *out) * place[ahead];
            }
        }
    }
}
