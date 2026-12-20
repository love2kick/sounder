//! The interpreter of the Core bytecode.

use super::{Bin, CoreProgram, Op, Un};
use crate::BLOCK;

/// The smallest size of a value that a store keeps. Smaller values become 0.
const TINY: f32 = 1e-20;

/// The seed of the first noise generator of a [`CoreState`].
const FIRST_SEED: u32 = 0x9E37_79B9;

/// A delay line of a [`CoreState`].
#[derive(Debug, Clone)]
struct Line {
    samples: Box<[f32]>,
    /// The index that the write of this frame uses.
    position: usize,
}

/// The state of one voice of a Core module: the state cells, the delay
/// lines and the noise generators. Make it on the UI thread: it allocates.
#[derive(Debug, Clone)]
pub struct CoreState {
    cells: Vec<f32>,
    starts: Vec<f32>,
    lines: Vec<Line>,
    seeds: Vec<u32>,
    first_seed: u32,
}

impl CoreState {
    /// Make the state of `program` at a sample rate in Hz.
    pub fn new(program: &CoreProgram, sample_rate: f32) -> Self {
        let lines = program
            .delays
            .iter()
            .map(|seconds| {
                // One more sample than the longest delay: a read of the full length
                // never meets the write of the frame.
                let length = (seconds * sample_rate).ceil().max(1.0) as usize + 1;
                Line {
                    samples: vec![0.0; length].into_boxed_slice(),
                    position: 0,
                }
            })
            .collect();
        let mut state = Self {
            cells: program.cells.clone(),
            starts: program.cells.clone(),
            lines,
            seeds: vec![0; program.noises],
            first_seed: FIRST_SEED,
        };
        state.reset_seeds();
        state
    }

    /// Set the seed of the noise generators and start them again. Give each
    /// voice its own seed, so the voices make different noise.
    pub fn set_seed(&mut self, seed: u32) {
        self.first_seed = seed;
        self.reset_seeds();
    }

    /// Put the state cells to their start values, clear the delay lines and
    /// start the noise generators again.
    pub fn reset(&mut self) {
        self.cells.copy_from_slice(&self.starts);
        for line in &mut self.lines {
            line.samples.fill(0.0);
            line.position = 0;
        }
        self.reset_seeds();
    }

    fn reset_seeds(&mut self) {
        for (index, seed) in self.seeds.iter_mut().enumerate() {
            // A seed of 0 stays 0 in xorshift.
            *seed = self
                .first_seed
                .wrapping_add((index as u32).wrapping_mul(0x6C07_8965))
                .max(1);
        }
    }

    /// Tell if the state has the cells, lines and generators of `program`.
    fn fits(&self, program: &CoreProgram) -> bool {
        self.cells.len() == program.cells.len()
            && self.lines.len() == program.delays.len()
            && self.seeds.len() == program.noises
    }
}

/// The register file of a Core module. The voices of the module share it.
/// Make it on the UI thread: it allocates.
#[derive(Debug, Clone)]
pub struct CoreVm {
    registers: Vec<[f32; BLOCK]>,
}

impl CoreVm {
    /// Make the registers of `program` with its constants, at a sample rate in Hz.
    pub fn new(program: &CoreProgram, sample_rate: f32) -> Self {
        let mut registers = vec![[0.0; BLOCK]; program.registers];
        for (reg, value) in &program.constants {
            registers[*reg as usize] = [*value; BLOCK];
        }
        if let Some(reg) = program.rate_reg {
            registers[reg as usize] = [sample_rate; BLOCK];
        }
        Self { registers }
    }

    /// Run `n` frames of `program` (at most [`BLOCK`]) for one voice.
    ///
    /// `inputs[i]` gives the samples of input `i`: a missing input or missing
    /// samples are 0. `params[i]` gives the value of param `i`, clamped into
    /// its range: a missing value is the default. Output `p` goes to
    /// `out[p * BLOCK..p * BLOCK + n]`. A VM or a state of another program
    /// gives silence. Does not allocate, lock or panic.
    pub fn run(
        &mut self,
        program: &CoreProgram,
        state: &mut CoreState,
        inputs: &[&[f32]],
        params: &[f32],
        out: &mut [f32],
        n: usize,
    ) {
        let n = n.min(BLOCK);
        if self.registers.len() != program.registers || !state.fits(program) {
            out.fill(0.0);
            return;
        }
        let regs = &mut self.registers;
        for (index, reg) in program.input_regs.iter().enumerate() {
            let target = &mut regs[*reg as usize][..n];
            let source = inputs.get(index).copied().unwrap_or(&[]);
            let count = source.len().min(n);
            target[..count].copy_from_slice(&source[..count]);
            target[count..].fill(0.0);
        }
        for ((reg, param), value) in program.param_regs.iter().zip(&program.params).zip(
            params
                .iter()
                .copied()
                .map(Some)
                .chain(std::iter::repeat(None)),
        ) {
            let value = value.unwrap_or(param.default).max(param.min).min(param.max);
            regs[*reg as usize][..n].fill(value);
        }
        for op in &program.block {
            block_step(op, regs, state, n);
        }
        if !program.looped.is_empty() {
            for i in 0..n {
                for op in &program.looped {
                    step(op, regs, state, i);
                }
            }
        }
        for (port, reg) in program.output_regs.iter().enumerate() {
            if let Some(target) = out.get_mut(port * BLOCK..port * BLOCK + n) {
                target.copy_from_slice(&regs[*reg as usize][..n]);
            }
        }
    }
}

/// Run one instruction over the first `n` samples of the block.
fn block_step(op: &Op, regs: &mut [[f32; BLOCK]], state: &mut CoreState, n: usize) {
    match *op {
        Op::Bin(Bin::Add, d, a, b) => map2(regs, d, a, b, n, |x, y| x + y),
        Op::Bin(Bin::Sub, d, a, b) => map2(regs, d, a, b, n, |x, y| x - y),
        Op::Bin(Bin::Mul, d, a, b) => map2(regs, d, a, b, n, |x, y| x * y),
        Op::Bin(Bin::Div, d, a, b) => map2(regs, d, a, b, n, |x, y| x / y),
        Op::Bin(f, d, a, b) => map2(regs, d, a, b, n, |x, y| binary(f, x, y)),
        Op::Un(f, d, a) => {
            let (low, high) = regs.split_at_mut(d as usize);
            for (out, x) in high[0][..n].iter_mut().zip(&low[a as usize][..n]) {
                *out = unary(f, *x);
            }
        }
        _ => {
            for i in 0..n {
                step(op, regs, state, i);
            }
        }
    }
}

/// Write `f(a, b)` into `d` for the first `n` samples. `d` is above `a` and `b`.
#[inline(always)]
fn map2(
    regs: &mut [[f32; BLOCK]],
    d: super::Reg,
    a: super::Reg,
    b: super::Reg,
    n: usize,
    f: impl Fn(f32, f32) -> f32,
) {
    let (low, high) = regs.split_at_mut(d as usize);
    let (a, b) = (&low[a as usize][..n], &low[b as usize][..n]);
    for ((out, x), y) in high[0][..n].iter_mut().zip(a).zip(b) {
        *out = f(*x, *y);
    }
}

/// Run one instruction for sample `i`.
#[inline]
fn step(op: &Op, regs: &mut [[f32; BLOCK]], state: &mut CoreState, i: usize) {
    let r = |regs: &[[f32; BLOCK]], reg: super::Reg| regs[reg as usize][i];
    match *op {
        Op::Un(f, d, a) => regs[d as usize][i] = unary(f, r(regs, a)),
        Op::Bin(f, d, a, b) => regs[d as usize][i] = binary(f, r(regs, a), r(regs, b)),
        Op::Clamp(d, x, lo, hi) => {
            regs[d as usize][i] = r(regs, x).max(r(regs, lo)).min(r(regs, hi));
        }
        Op::Mix(d, a, b, t) => {
            let (a, b) = (r(regs, a), r(regs, b));
            regs[d as usize][i] = a + (b - a) * r(regs, t);
        }
        Op::Select(d, c, a, b) => {
            regs[d as usize][i] = if r(regs, c) != 0.0 {
                r(regs, a)
            } else {
                r(regs, b)
            };
        }
        Op::Noise(d, generator) => {
            let seed = &mut state.seeds[generator];
            let mut x = *seed;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *seed = x;
            regs[d as usize][i] = (x as f32 / u32::MAX as f32) * 2.0 - 1.0;
        }
        Op::Load(d, cell) => regs[d as usize][i] = state.cells[cell],
        Op::Store(cell, a) => state.cells[cell] = clean(r(regs, a)),
        Op::Read(d, line, t) => regs[d as usize][i] = read(&state.lines[line], r(regs, t)),
        Op::Write(line, a) => {
            let line = &mut state.lines[line];
            line.samples[line.position] = clean(r(regs, a));
        }
        Op::Advance(line) => {
            let line = &mut state.lines[line];
            line.position = (line.position + 1) % line.samples.len();
        }
    }
}

/// Give the sample of `delay` frames before the write position, with a
/// linear interpolation. The delay is clamped from 1 to the length.
fn read(line: &Line, delay: f32) -> f32 {
    let size = line.samples.len();
    // `max` first: a NaN delay becomes 1.
    let delay = delay.max(1.0).min((size - 1) as f32);
    let whole = delay as usize;
    let part = delay - whole as f32;
    let at = |back: usize| line.samples[(line.position + size - back % size) % size];
    let near = at(whole);
    if part == 0.0 {
        near
    } else {
        near + (at(whole + 1) - near) * part
    }
}

/// Give 0 for a value that is not finite or is below [`TINY`] in size.
fn clean(x: f32) -> f32 {
    if x.is_finite() && x.abs() >= TINY {
        x
    } else {
        0.0
    }
}

/// Give 1 for true, 0 for false.
fn truth(value: bool) -> f32 {
    f32::from(u8::from(value))
}

fn unary(f: Un, x: f32) -> f32 {
    match f {
        Un::Neg => -x,
        Un::Not => truth(x == 0.0),
        Un::Sin => x.sin(),
        Un::Cos => x.cos(),
        Un::Tan => x.tan(),
        Un::Tanh => x.tanh(),
        Un::Exp => x.exp(),
        Un::Exp2 => x.exp2(),
        Un::Log => x.ln(),
        Un::Log2 => x.log2(),
        Un::Sqrt => x.sqrt(),
        Un::Abs => x.abs(),
        Un::Floor => x.floor(),
        Un::Ceil => x.ceil(),
        Un::Round => x.round(),
        Un::Fract => x - x.floor(),
        Un::Sign => {
            if x > 0.0 {
                1.0
            } else if x < 0.0 {
                -1.0
            } else {
                0.0
            }
        }
    }
}

fn binary(f: Bin, a: f32, b: f32) -> f32 {
    match f {
        Bin::Add => a + b,
        Bin::Sub => a - b,
        Bin::Mul => a * b,
        Bin::Div => a / b,
        Bin::Rem => a % b,
        Bin::Lt => truth(a < b),
        Bin::Gt => truth(a > b),
        Bin::Le => truth(a <= b),
        Bin::Ge => truth(a >= b),
        Bin::Eq => truth(a == b),
        Bin::Ne => truth(a != b),
        Bin::And => truth(a != 0.0 && b != 0.0),
        Bin::Or => truth(a != 0.0 || b != 0.0),
        Bin::Min => a.min(b),
        Bin::Max => a.max(b),
        Bin::Pow => a.powf(b),
        Bin::Atan2 => a.atan2(b),
    }
}
