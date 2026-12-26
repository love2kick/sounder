//! The convolution reverb device: the work for each frame.

use std::sync::Arc;

use super::exchange::{Exchange, Stage};
use super::kernel::{Kernel, longest};
use super::segment::Segment;
use super::shape::Shape;
use super::wet::Tone;
use super::{
    BLOCK, COUNT, DRY, PARAMS, PRE_DELAY, TAIL_BLOCK, TAIL_START, WET, factory_impulse, prepare,
    space,
};
use crate::device::Device;
use crate::effects::{Ramps, flush_tiny, level_db, shown_peak};
use crate::oversample::PART;

/// The longest pre-delay in seconds.
const MAX_PRE_DELAY: f32 = 0.25;

/// The frames in which the input of a tail that starts in a sound fades in.
const INLET: usize = TAIL_BLOCK / 2;

/// The frames between two shares of the work of a block. A part takes longer than this.
const SHARE: usize = 8;

/// The slots of the output of the tail: two tail blocks.
const TAIL_SLOTS: usize = 2 * TAIL_BLOCK;

/// The convolution reverb. See the documentation of [`super`].
pub struct Convolution {
    ramps: Ramps<COUNT>,
    impulse: Exchange,
    head: Segment,
    tail: Segment,
    /// Tells if the tail takes its input: an impulse has a tail.
    tail_runs: bool,
    /// The frames that the fade of the input of the tail has made, at most [`INLET`].
    tail_inlet: usize,
    /// The wet output of the head for the current block, for each side.
    wet: [Box<[f32]>; 2],
    /// The wet output of the tail for the next two tail blocks, a ring for each side.
    tail_wet: [Box<[f32]>; 2],
    /// Tells if the tail has an input block to work on.
    tail_pending: bool,
    /// The frame count at the start of the current tail block.
    tail_block_start: usize,
    /// The dry input of the last block, for the dry delay.
    dry: [Box<[f32]>; 2],
    /// The frame in the current head block.
    fill: usize,
    /// The frames since the start or the last reset (it wraps).
    time: usize,
    /// The pre-delay line of the wet input, and its write index.
    pre: [Box<[f32]>; 2],
    pre_index: usize,
    /// The shelves, the cuts, the width and the ducking of the wet sound.
    tone: Tone,
    /// Tells if `tone` has the wet sound of this part of [`PART`] frames.
    tone_runs: bool,
    /// The followed peak of the wet signal, for the window.
    peak: f32,
    sample_rate: f32,
}

impl Convolution {
    /// Make a convolution reverb for a sample rate in Hz with parameter values
    /// in index order. `impulse` is the left and the right impulse at the same
    /// sample rate, or `None` for the factory space of the [`super::SPACE`]
    /// parameter. The values of [`Shape`] change the impulse.
    pub fn new(sample_rate: f32, values: &[f32], impulse: Option<[&[f32]; 2]>) -> Self {
        let factory;
        let sides = match impulse {
            Some(sides) => sides,
            None => {
                factory = factory_impulse(space(values), sample_rate);
                [factory[0].as_slice(), factory[1].as_slice()]
            }
        };
        let (kernel, _) = prepare(sides, &Shape::new(values), sample_rate);
        Self::with_kernel(sample_rate, values, Arc::new(kernel))
    }

    /// Make a convolution reverb with a finished impulse for the same sample rate.
    pub fn with_kernel(sample_rate: f32, values: &[f32], kernel: Arc<Kernel>) -> Self {
        let ramps = Ramps::new(&PARAMS, values, sample_rate);
        let block = |n: usize| vec![0.0_f32; n].into_boxed_slice();
        let pre_len = (MAX_PRE_DELAY * sample_rate) as usize + 1;
        // Room for the input of the longest impulse, so an exchange can go to it.
        let tail_parts = longest(sample_rate).saturating_sub(TAIL_START);
        let tail_parts = tail_parts.div_ceil(TAIL_BLOCK).max(1);
        let impulse = Exchange::new(kernel);
        let kernel = impulse.newest();
        Self {
            head: Segment::new(&kernel.head_transforms, TAIL_START / BLOCK),
            tail: Segment::new(&kernel.tail_transforms, tail_parts),
            tail_runs: impulse.has_tail(),
            tail_inlet: INLET,
            impulse,
            wet: [block(BLOCK), block(BLOCK)],
            tail_wet: [block(TAIL_SLOTS), block(TAIL_SLOTS)],
            tail_pending: false,
            tail_block_start: 0,
            dry: [block(BLOCK), block(BLOCK)],
            fill: 0,
            time: 0,
            pre: [block(pre_len), block(pre_len)],
            pre_index: 0,
            tone: Tone::new(&ramps, sample_rate),
            tone_runs: false,
            peak: 0.0,
            ramps,
            sample_rate,
        }
    }

    /// The number of parts of the newest impulse (see [`Kernel::parts`]).
    pub fn parts(&self) -> usize {
        self.impulse.newest().parts()
    }

    /// Take the impulse of `fresh`, a reverb for the same sample rate, and
    /// fade to it. The sound goes on. `fresh` gets the old impulses, so the
    /// audio thread frees nothing.
    pub fn take_from(&mut self, fresh: &mut Self) {
        self.impulse.take_from(&mut fresh.impulse);
    }

    /// Start the exchange with an impulse that waits, at the start of a head block.
    fn start_exchange(&mut self) {
        if self.impulse.start() && !self.tail_runs && self.impulse.has_tail() {
            // The tail had no input until now.
            self.tail.reset();
            self.tail_pending = false;
            self.tail_runs = true;
            // Without the fade the cut edge of the sound comes back in the tail.
            self.tail_inlet = 0;
        }
    }

    fn end_exchange(&mut self) {
        self.impulse.finish();
        self.tail_runs = self.impulse.has_tail();
        self.tail_pending &= self.tail_runs;
    }

    /// Do the head work for the frame `fill` ([`SHARE`] to [`BLOCK`]) of the current
    /// block: a share of the products of the older parts, and at the block
    /// end the newest part and the wet block.
    fn head_frame(&mut self, fill: usize) {
        let head = &mut self.head;
        let kernels = self.impulse.heads();
        // The parts 1.. use input blocks that exist now. They are for the next
        // block end, when the block of now is the newest one.
        let parts = kernels.iter().flatten().map(|k| k.parts).max();
        let older = parts.unwrap_or(1) - 1;
        let target = (older * fill).div_ceil(BLOCK);
        while head.done < target {
            head.done += 1;
            for (which, kernel) in kernels.iter().enumerate() {
                if let Some(kernel) = kernel {
                    head.multiply(which, kernel, head.done, head.done - 1);
                }
            }
        }
        if fill < BLOCK {
            return;
        }
        head.take_window();
        head.forward();
        for (which, kernel) in kernels.iter().enumerate() {
            let Some(kernel) = kernel else { continue };
            head.multiply(which, kernel, 0, 0);
            let wet = &mut self.wet;
            if which == 0 {
                head.inverse(which, |i, frame| (wet[0][i], wet[1][i]) = frame);
            } else {
                head.inverse(which, |i, frame| {
                    let part = fade(i, BLOCK);
                    wet[0][i] += (frame.0 - wet[0][i]) * part;
                    wet[1][i] += (frame.1 - wet[1][i]) * part;
                });
            }
        }
        head.done = 0;
        self.show_peak();
        if self.impulse.stage == Stage::HeadFade {
            self.impulse.stage = Stage::TailWait;
            if !self.tail_runs {
                self.end_exchange();
            }
        }
    }

    /// Do a share of the tail work for the frame `fill` ([`SHARE`] to [`TAIL_BLOCK`])
    /// of the current tail block. The steps: the FFT of the last input block,
    /// one product for each part, then the inverse FFT into the output ring.
    fn tail_frame(&mut self, fill: usize) {
        if self.tail_pending {
            let parts = self.impulse.tails().into_iter().flatten().map(|k| k.parts);
            let steps = parts.max().unwrap_or(0) + 2;
            let target = (steps * fill).div_ceil(TAIL_BLOCK);
            while self.tail.done < target {
                self.tail.done += 1;
                if self.tail.done == steps {
                    self.finish_tail_block();
                } else {
                    self.tail_step(self.tail.done - 1);
                }
            }
        }
        if fill == TAIL_BLOCK && self.tail_runs {
            self.tail.take_window();
            self.tail.done = 0;
            self.tail_pending = true;
            self.tail_block_start = self.time.wrapping_add(1);
            if self.impulse.stage == Stage::TailWait {
                self.impulse.stage = Stage::TailFade;
            }
        }
    }

    /// Do the FFT of the input block (step 0) or the products of one part.
    fn tail_step(&mut self, step: usize) {
        let Some(part) = step.checked_sub(1) else {
            self.tail.forward();
            return;
        };
        for (which, kernel) in self.impulse.tails().into_iter().enumerate() {
            if let Some(kernel) = kernel {
                self.tail.multiply(which, kernel, part, part);
            }
        }
    }

    /// Write the result of the block before this tail block. It plays in the
    /// next tail block: the output reads it [`BLOCK`] frames late.
    fn finish_tail_block(&mut self) {
        let at = self.tail_block_start.wrapping_add(TAIL_BLOCK);
        let wet = &mut self.tail_wet;
        let fades = self.impulse.stage == Stage::TailFade;
        for (which, kernel) in self.impulse.tails().into_iter().enumerate() {
            if kernel.is_none() {
                continue;
            }
            self.tail.inverse(which, |i, frame| {
                let slot = at.wrapping_add(i) % TAIL_SLOTS;
                let part = fade(i, TAIL_BLOCK);
                match (fades, which) {
                    (false, _) => (wet[0][slot], wet[1][slot]) = frame,
                    (true, 0) => {
                        let part = 1.0 - part;
                        (wet[0][slot], wet[1][slot]) = (frame.0 * part, frame.1 * part);
                    }
                    (true, _) => {
                        wet[0][slot] += frame.0 * part;
                        wet[1][slot] += frame.1 * part;
                    }
                }
            });
        }
        if fades {
            self.end_exchange();
        }
    }

    /// Follow the peak of the next wet block for the window.
    fn show_peak(&mut self) {
        let peak = if self.tone_runs {
            self.tone.take_peak()
        } else {
            let from = self.time.wrapping_add(1) % TAIL_SLOTS;
            let slots = from..from + BLOCK;
            let sides = self.wet.iter().zip(&self.tail_wet);
            sides.fold(0.0, |peak: f32, (head, tail)| {
                peak.max(highest(head, &tail[slots.clone()]))
            })
        };
        let peak = peak * self.ramps.get(WET);
        self.peak = shown_peak(self.peak, peak, BLOCK, self.sample_rate);
    }

    /// Prepare the wet sound of the next [`PART`] frames from the frame `n`
    /// of the block, if a function of the wet sound is on.
    fn start_part(&mut self, n: usize, slot: usize) {
        self.tone_runs = self.tone.is_on(&self.ramps);
        if self.tone_runs {
            let sides = self.wet.each_ref().map(|side| &side[n..n + PART]);
            let tails = self
                .tail_wet
                .each_ref()
                .map(|side| &side[slot..slot + PART]);
            // The input of the last block belongs to the wet sound of this one.
            let dry = self.dry.each_ref().map(|side| &side[n..n + PART]);
            self.tone.process(&self.ramps, sides, tails, dry);
        }
    }
}

/// Give the part of the new sound in the frame `n` of a fade over `frames`
/// frames. It starts and ends without a corner.
fn fade(n: usize, frames: usize) -> f32 {
    let place = (n + 1) as f32 / frames as f32;
    place * place * (3.0 - 2.0 * place)
}

/// Give the highest level of the sums of two signals.
fn highest(a: &[f32], b: &[f32]) -> f32 {
    // Lanes, so the compiler uses vectors.
    let mut lanes = [0.0_f32; 8];
    let (a, b) = (a.as_chunks::<8>().0, b.as_chunks::<8>().0);
    for (a, b) in a.iter().zip(b) {
        for ((lane, a), b) in lanes.iter_mut().zip(a).zip(b) {
            let level = (a + b).abs();
            *lane = if level > *lane { level } else { *lane };
        }
    }
    lanes.into_iter().fold(0.0, f32::max)
}

impl Device for Convolution {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let (pre_delay, dry, wet) = (
            self.ramps.get(PRE_DELAY),
            self.ramps.get(DRY),
            self.ramps.get(WET),
        );
        // The pre-delay of the wet input.
        let len = self.pre[0].len();
        self.pre[0][self.pre_index] = left;
        self.pre[1][self.pre_index] = right;
        let delay = ((pre_delay * 0.001 * self.sample_rate) as usize).min(len - 1);
        let read = (self.pre_index + len - delay) % len;
        let input = (self.pre[0][read], self.pre[1][read]);
        self.pre_index = (self.pre_index + 1) % len;

        let n = self.fill;
        let slot = self.time % TAIL_SLOTS;
        if n == 0 {
            self.start_exchange();
        }
        if n.is_multiple_of(PART) {
            self.start_part(n, slot);
        }
        let sound = if self.tone_runs {
            self.tone.frame(n % PART)
        } else {
            (
                flush_tiny(self.wet[0][n] + self.tail_wet[0][slot]),
                flush_tiny(self.wet[1][n] + self.tail_wet[1][slot]),
            )
        };
        self.tail_wet[0][slot] = 0.0;
        self.tail_wet[1][slot] = 0.0;
        let out = (
            self.dry[0][n] * dry + sound.0 * wet,
            self.dry[1][n] * dry + sound.1 * wet,
        );
        self.dry[0][n] = left;
        self.dry[1][n] = right;
        self.head.write(n, input);
        let tail_fill = self.time % TAIL_BLOCK;
        if self.tail_runs {
            let mut input = input;
            if self.tail_inlet < INLET {
                let gain = fade(self.tail_inlet, INLET);
                input = (input.0 * gain, input.1 * gain);
                self.tail_inlet += 1;
            }
            self.tail.write(tail_fill, input);
        }
        self.fill += 1;
        if self.fill.is_multiple_of(SHARE) {
            self.head_frame(self.fill);
            self.tail_frame(tail_fill + 1);
        }
        if self.fill == BLOCK {
            self.fill = 0;
        }
        self.time = self.time.wrapping_add(1);
        out
    }

    fn latency(&self) -> u32 {
        BLOCK as u32
    }

    fn instance_key(&self) -> u64 {
        self.impulse.newest().key
    }

    fn gain_reduction(&self) -> f32 {
        if self.tone_runs {
            self.tone.reduction()
        } else {
            0.0
        }
    }

    /// The peak of the wet signal in dB, which falls slowly.
    fn display_value(&self) -> f32 {
        level_db(self.peak)
    }

    fn reset(&mut self) {
        self.impulse.settle();
        self.tail_runs = self.impulse.has_tail();
        self.tail_inlet = INLET;
        self.head.reset();
        self.tail.reset();
        for side in 0..2 {
            self.wet[side].fill(0.0);
            self.tail_wet[side].fill(0.0);
            self.dry[side].fill(0.0);
            self.pre[side].fill(0.0);
        }
        self.tone.reset();
        self.tail_pending = false;
        self.tail_block_start = 0;
        self.fill = 0;
        self.time = 0;
        self.peak = 0.0;
    }

    /// The type of this device, for the exchange of the impulse at a graph swap.
    fn device_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}
