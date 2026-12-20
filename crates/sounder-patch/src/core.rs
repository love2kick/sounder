//! "Core": a small block language for the DSP code of a patch module.
//!
//! A Core module has a program text. [`CoreProgram::compile`] reads it on the
//! UI thread and makes a bytecode. [`CoreVm::run`] runs the bytecode on the
//! audio thread for a block of frames. It does not allocate or lock.
//!
//! # The language
//!
//! A program is a list of statements. Each statement ends with `;`. A
//! comment starts with `//` and goes to the end of the line. A name has ASCII
//! letters, digits and `_`, and does not start with a digit.
//!
//! Declarations:
//!
//! - `in a, b;` declares the audio inputs, in port order.
//! - `out y, z;` declares the audio outputs, in port order.
//! - `param cut = 1000 [20, 20000];` declares a knob with its default and its
//!   range. Without a range, the range is 0 to 1, made wider to include the
//!   default. The value comes from the module parameters, clamped into the range.
//! - `state s1, s2 = 0.5;` declares state cells with a start value (default
//!   0). A cell keeps its value from frame to frame, for each voice.
//! - `delay d[1.5];` declares a delay line of at most 1.5 seconds (10 seconds
//!   or less).
//!
//! Each program has at most [`MAX_PORTS`] inputs and [`MAX_PORTS`] outputs.
//!
//! Assignments and delay writes:
//!
//! - `let x = expr;` or `x = expr;` gives a value to a local, an output or a
//!   state cell. A local can get a new value later. A read of a state cell
//!   before its assignment in the frame gives the value of the frame before.
//!   After the assignment it gives the new value. The cell keeps the last
//!   value of the frame.
//! - `d.write(x);` writes the sample of this frame into the delay line `d`.
//!   `d.read(t)` gives the sample of `t` frames before (with a part between
//!   two frames: a linear interpolation). `t` is clamped from 1 to the length.
//!   The write position moves after each frame.
//!
//! Each output must get a value. An input or a param cannot get a value.
//!
//! Expressions, from the lowest to the highest precedence:
//!
//! - `c ? a : b` gives `a` if `c` is not 0, else `b`. Both sides are calculated.
//! - `||`, `&&`: logic. A value that is not 0 is true. The result is 1 or 0.
//! - `==`, `!=`, `<`, `>`, `<=`, `>=`: comparisons. The result is 1 or 0.
//! - `+`, `-`, then `*`, `/`, `%` (the remainder of the division, with the
//!   sign of the first value).
//! - unary `-` and `!` (`!x` is 1 if `x` is 0, else 0).
//! - numbers (`1`, `0.5`, `1e-3`), names, `pi`, `sr` (the sample rate in Hz),
//!   parentheses, `d.read(t)` and calls.
//!
//! Functions: `sin`, `cos`, `tan`, `tanh`, `exp`, `exp2`, `log`, `log2`,
//! `sqrt`, `abs`, `floor`, `ceil`, `round`, `fract` (`x - floor(x)`), `sign`
//! (-1, 0 or 1) with one value; `min`, `max`, `pow`, `atan2` with two values;
//! `clamp(x, lo, hi)`, `mix(a, b, t)` (`a + (b - a) * t`) with three values;
//! `noise()` (white noise from -1 to 1, one generator for each call place).
//!
//! A store into a state cell or a delay line keeps 0 for a value that is not
//! finite, and for a value below 1e-20 in size. Thus a filter does not stay
//! at NaN and does not make denormal numbers.
//!
//! # The bytecode
//!
//! Each instruction writes a new register: a block of [`crate::BLOCK`]
//! samples. An instruction that reads a state cell or a delay line, or that
//! uses the result of one in the same frame, runs in the loop phase: sample
//! by sample. All other instructions run in the block phase: one
//! instruction for all samples of the block. The block phase runs first.

mod compile;
mod lexer;
mod vm;

#[cfg(test)]
mod tests;

pub use vm::{CoreState, CoreVm};

/// The largest number of inputs, and of outputs, of a Core program.
pub const MAX_PORTS: usize = 8;

/// The largest number of instructions of a Core program.
pub const MAX_INSTRUCTIONS: usize = 4096;

/// The longest delay line in seconds.
pub const MAX_DELAY_SECONDS: f32 = 10.0;

/// An error in a Core program text, with its place.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}, column {column}: {message}")]
pub struct CoreError {
    /// The line, from 1.
    pub line: usize,
    /// The column in characters, from 1.
    pub column: usize,
    /// What is wrong.
    pub message: String,
}

/// A knob of a Core program (`param`).
#[derive(Debug, Clone, PartialEq)]
pub struct CoreParam {
    /// The name in the program.
    pub name: String,
    /// The value without a module parameter.
    pub default: f32,
    /// The lowest value.
    pub min: f32,
    /// The highest value.
    pub max: f32,
}

/// A register index.
type Reg = u32;

/// A function of one value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Un {
    Neg,
    Not,
    Sin,
    Cos,
    Tan,
    Tanh,
    Exp,
    Exp2,
    Log,
    Log2,
    Sqrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Fract,
    Sign,
}

/// A function of two values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bin {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    Min,
    Max,
    Pow,
    Atan2,
}

/// One instruction. The first register is the destination.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Un(Un, Reg, Reg),
    Bin(Bin, Reg, Reg, Reg),
    /// `clamp(x, lo, hi)`.
    Clamp(Reg, Reg, Reg, Reg),
    /// `mix(a, b, t)`.
    Mix(Reg, Reg, Reg, Reg),
    /// `c ? a : b`.
    Select(Reg, Reg, Reg, Reg),
    /// White noise from generator `usize`.
    Noise(Reg, usize),
    /// Read state cell `usize`.
    Load(Reg, usize),
    /// Store a register into state cell `usize`.
    Store(usize, Reg),
    /// Read delay line `usize` at the delay of a register.
    Read(Reg, usize, Reg),
    /// Write a register into delay line `usize`.
    Write(usize, Reg),
    /// Move the write position of delay line `usize`.
    Advance(usize),
}

/// A compiled Core program: immutable bytecode that voices share.
#[derive(Debug, Clone)]
pub struct CoreProgram {
    inputs: Vec<String>,
    outputs: Vec<String>,
    params: Vec<CoreParam>,
    /// The register of each input.
    input_regs: Vec<Reg>,
    /// The register of each output.
    output_regs: Vec<Reg>,
    /// The register of each param.
    param_regs: Vec<Reg>,
    /// The constant registers and their values.
    constants: Vec<(Reg, f32)>,
    /// The register of `sr`, if the program uses it.
    rate_reg: Option<Reg>,
    /// The number of registers.
    registers: usize,
    /// The start values of the state cells.
    cells: Vec<f32>,
    /// The length of each delay line in seconds.
    delays: Vec<f32>,
    /// The number of noise generators.
    noises: usize,
    block: Vec<Op>,
    looped: Vec<Op>,
}

impl CoreProgram {
    /// Compile a program text into bytecode.
    ///
    /// # Errors
    ///
    /// Gives the first error of the text with its line and column.
    pub fn compile(source: &str) -> Result<Self, CoreError> {
        compile::compile(source)
    }

    /// The names of the inputs, in port order.
    pub fn inputs(&self) -> &[String] {
        &self.inputs
    }

    /// The names of the outputs, in port order.
    pub fn outputs(&self) -> &[String] {
        &self.outputs
    }

    /// The knobs, in declaration order.
    pub fn params(&self) -> &[CoreParam] {
        &self.params
    }

    /// The number of instructions of the block phase.
    pub fn block_ops(&self) -> usize {
        self.block.len()
    }

    /// The number of instructions of the loop phase.
    pub fn loop_ops(&self) -> usize {
        self.looped.len()
    }
}
