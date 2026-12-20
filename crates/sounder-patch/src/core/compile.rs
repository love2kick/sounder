//! The compiler of Core: a parser that emits the bytecode in one pass.

use std::collections::{HashMap, HashSet};

use super::lexer::{Kind, Token, tokens};
use super::{
    Bin, CoreError, CoreParam, CoreProgram, MAX_DELAY_SECONDS, MAX_INSTRUCTIONS, MAX_PORTS, Op,
    Reg, Un,
};

/// What a name means.
#[derive(Debug, Clone, Copy)]
enum Name {
    Input(Reg),
    /// An output and its value, if it has one.
    Output(usize, Option<Reg>),
    Param(Reg),
    /// A state cell, its value in this frame (after a read or an
    /// assignment) and if the frame assigns it.
    State(usize, Option<Reg>, bool),
    Delay(usize),
    Local(Reg),
}

/// The parser state and the program that it makes.
struct Compiler {
    tokens: Vec<Token>,
    at: usize,
    names: HashMap<String, Name>,
    /// The names that a statement `name = ...` assigns somewhere in the text.
    assigned: HashSet<String>,
    /// The place of each output declaration, for the error of an output without a value.
    output_places: Vec<(usize, usize)>,
    /// The constant registers by the bits of their value.
    constant_regs: HashMap<u32, Reg>,
    ops: Vec<Op>,
    program: CoreProgram,
}

/// Compile a program text (see [`CoreProgram::compile`]).
pub(super) fn compile(source: &str) -> Result<CoreProgram, CoreError> {
    let tokens = tokens(source)?;
    let assigned = tokens
        .windows(2)
        .filter_map(|pair| match (&pair[0].kind, &pair[1].kind) {
            (Kind::Name(name), Kind::Symbol("=")) => Some(name.clone()),
            _ => None,
        })
        .collect();
    let mut compiler = Compiler {
        tokens,
        at: 0,
        names: HashMap::new(),
        assigned,
        output_places: Vec::new(),
        constant_regs: HashMap::new(),
        ops: Vec::new(),
        program: CoreProgram {
            inputs: Vec::new(),
            outputs: Vec::new(),
            params: Vec::new(),
            input_regs: Vec::new(),
            output_regs: Vec::new(),
            param_regs: Vec::new(),
            constants: Vec::new(),
            rate_reg: None,
            registers: 0,
            cells: Vec::new(),
            delays: Vec::new(),
            noises: 0,
            block: Vec::new(),
            looped: Vec::new(),
        },
    };
    while compiler.peek() != &Kind::End {
        compiler.statement()?;
    }
    compiler.finish()
}

/// Give the function of one value with this name.
fn unary(name: &str) -> Option<Un> {
    Some(match name {
        "sin" => Un::Sin,
        "cos" => Un::Cos,
        "tan" => Un::Tan,
        "tanh" => Un::Tanh,
        "exp" => Un::Exp,
        "exp2" => Un::Exp2,
        "log" => Un::Log,
        "log2" => Un::Log2,
        "sqrt" => Un::Sqrt,
        "abs" => Un::Abs,
        "floor" => Un::Floor,
        "ceil" => Un::Ceil,
        "round" => Un::Round,
        "fract" => Un::Fract,
        "sign" => Un::Sign,
        _ => return None,
    })
}

/// Give the function of two values with this name.
fn binary(name: &str) -> Option<Bin> {
    Some(match name {
        "min" => Bin::Min,
        "max" => Bin::Max,
        "pow" => Bin::Pow,
        "atan2" => Bin::Atan2,
        _ => return None,
    })
}

/// The names that a program cannot declare.
const RESERVED: [&str; 8] = ["pi", "sr", "in", "out", "param", "state", "delay", "let"];

impl Compiler {
    fn peek(&self) -> &Kind {
        &self.tokens[self.at].kind
    }

    /// Tell if the next token is the symbol `symbol`.
    fn is(&self, symbol: &str) -> bool {
        matches!(self.peek(), Kind::Symbol(s) if *s == symbol)
    }

    fn token(&self) -> &Token {
        &self.tokens[self.at]
    }

    fn next(&mut self) -> Token {
        let token = self.tokens[self.at].clone();
        if token.kind != Kind::End {
            self.at += 1;
        }
        token
    }

    /// Make an error at the current token.
    fn error<T>(&self, message: impl Into<String>) -> Result<T, CoreError> {
        let token = self.token();
        Err(at(token, message))
    }

    /// Take the symbol `symbol`, or give an error.
    fn expect(&mut self, symbol: &str) -> Result<(), CoreError> {
        if self.is(symbol) {
            self.next();
            Ok(())
        } else {
            self.error(format!("expected `{symbol}`"))
        }
    }

    /// Take the symbol `symbol` if it comes next.
    fn accept(&mut self, symbol: &str) -> bool {
        let found = self.is(symbol);
        if found {
            self.next();
        }
        found
    }

    /// Take a name, or give an error.
    fn name(&mut self) -> Result<(String, Token), CoreError> {
        let token = self.next();
        match &token.kind {
            Kind::Name(name) => Ok((name.clone(), token)),
            _ => Err(at(&token, "expected a name")),
        }
    }

    /// Take a number with an optional `-`, or give an error.
    fn signed_number(&mut self) -> Result<f32, CoreError> {
        let sign = if self.accept("-") { -1.0 } else { 1.0 };
        match self.next() {
            Token {
                kind: Kind::Number(value),
                ..
            } => Ok(sign * value),
            token => Err(at(&token, "expected a number")),
        }
    }

    /// Declare a name, or give an error if it exists or is reserved.
    fn declare(&mut self, name: &str, token: &Token, meaning: Name) -> Result<(), CoreError> {
        if RESERVED.contains(&name) {
            return Err(at(token, format!("`{name}` is a reserved name")));
        }
        if self.names.contains_key(name) {
            return Err(at(token, format!("`{name}` is declared two times")));
        }
        self.names.insert(name.to_owned(), meaning);
        Ok(())
    }

    fn new_reg(&mut self) -> Reg {
        self.program.registers += 1;
        (self.program.registers - 1) as Reg
    }

    /// Add an instruction with a new destination register and give it.
    fn emit(&mut self, make: impl FnOnce(Reg) -> Op) -> Result<Reg, CoreError> {
        let reg = self.new_reg();
        self.push(make(reg))?;
        Ok(reg)
    }

    /// Add an instruction without a destination register.
    fn push(&mut self, op: Op) -> Result<(), CoreError> {
        if self.ops.len() >= MAX_INSTRUCTIONS {
            return self.error(format!(
                "the program has more than {MAX_INSTRUCTIONS} instructions"
            ));
        }
        self.ops.push(op);
        Ok(())
    }

    fn constant(&mut self, value: f32) -> Reg {
        if let Some(reg) = self.constant_regs.get(&value.to_bits()) {
            return *reg;
        }
        let reg = self.new_reg();
        self.constant_regs.insert(value.to_bits(), reg);
        self.program.constants.push((reg, value));
        reg
    }

    fn statement(&mut self) -> Result<(), CoreError> {
        let Kind::Name(word) = self.peek().clone() else {
            return self.error("expected a statement");
        };
        match word.as_str() {
            "in" | "out" => self.ports(word == "in")?,
            "param" => self.param()?,
            "state" => self.states()?,
            "delay" => self.delay()?,
            "let" => {
                self.next();
                let (name, token) = self.name()?;
                if RESERVED.contains(&name.as_str()) {
                    return Err(at(&token, format!("`{name}` is a reserved name")));
                }
                if matches!(self.names.get(&name), Some(Name::Local(_)) | None) {
                    self.expect("=")?;
                    let value = self.expression()?;
                    self.names.insert(name, Name::Local(value));
                } else {
                    return Err(at(&token, format!("`{name}` is declared two times")));
                }
            }
            _ => {
                let (name, token) = self.name()?;
                if self.accept(".") {
                    self.delay_write(&name, &token)?;
                } else {
                    self.expect("=")?;
                    let value = self.expression()?;
                    self.assign(&name, &token, value)?;
                }
            }
        }
        self.expect(";")
    }

    /// Read `in a, b` or `out y, z`.
    fn ports(&mut self, input: bool) -> Result<(), CoreError> {
        self.next();
        loop {
            let (name, token) = self.name()?;
            let count = if input {
                self.program.inputs.len()
            } else {
                self.program.outputs.len()
            };
            if count >= MAX_PORTS {
                return Err(at(&token, format!("more than {MAX_PORTS} ports")));
            }
            if input {
                let reg = self.new_reg();
                self.declare(&name, &token, Name::Input(reg))?;
                self.program.inputs.push(name);
                self.program.input_regs.push(reg);
            } else {
                self.declare(&name, &token, Name::Output(count, None))?;
                self.program.outputs.push(name);
                self.output_places.push((token.line, token.column));
            }
            if !self.accept(",") {
                return Ok(());
            }
        }
    }

    /// Read `param name = default [min, max]`.
    fn param(&mut self) -> Result<(), CoreError> {
        self.next();
        let (name, token) = self.name()?;
        self.expect("=")?;
        let default = self.signed_number()?;
        let (min, max) = if self.accept("[") {
            let min = self.signed_number()?;
            self.expect(",")?;
            let max = self.signed_number()?;
            self.expect("]")?;
            if min > max || !(min..=max).contains(&default) {
                return Err(at(
                    &token,
                    format!("the default of `{name}` is not in its range"),
                ));
            }
            (min, max)
        } else {
            (default.min(0.0), default.max(1.0))
        };
        let reg = self.new_reg();
        self.declare(&name, &token, Name::Param(reg))?;
        self.program.params.push(CoreParam {
            name,
            default,
            min,
            max,
        });
        self.program.param_regs.push(reg);
        Ok(())
    }

    /// Read `state a, b = 0.5`.
    fn states(&mut self) -> Result<(), CoreError> {
        self.next();
        loop {
            let (name, token) = self.name()?;
            let start = if self.accept("=") {
                self.signed_number()?
            } else {
                0.0
            };
            let cell = self.program.cells.len();
            self.declare(&name, &token, Name::State(cell, None, false))?;
            self.program.cells.push(start);
            if !self.accept(",") {
                return Ok(());
            }
        }
    }

    /// Read `delay d[seconds]`.
    fn delay(&mut self) -> Result<(), CoreError> {
        self.next();
        let (name, token) = self.name()?;
        self.expect("[")?;
        let seconds = self.signed_number()?;
        if seconds <= 0.0 || seconds > MAX_DELAY_SECONDS {
            return Err(at(
                &token,
                format!(
                    "the delay line `{name}` must be above 0 and at most {MAX_DELAY_SECONDS} seconds"
                ),
            ));
        }
        self.expect("]")?;
        let line = self.program.delays.len();
        self.declare(&name, &token, Name::Delay(line))?;
        self.program.delays.push(seconds);
        Ok(())
    }

    /// Read the rest of `d.write(x)` after the point.
    fn delay_write(&mut self, name: &str, token: &Token) -> Result<(), CoreError> {
        let line = self.delay_line(name, token)?;
        let (method, method_token) = self.name()?;
        if method != "write" {
            return Err(at(
                &method_token,
                format!("a statement can only `write` the delay line `{name}`"),
            ));
        }
        self.expect("(")?;
        let value = self.expression()?;
        self.expect(")")?;
        self.push(Op::Write(line, value))
    }

    /// Give the delay line with this name, or an error.
    fn delay_line(&self, name: &str, token: &Token) -> Result<usize, CoreError> {
        match self.names.get(name) {
            Some(Name::Delay(line)) => Ok(*line),
            _ => Err(at(token, format!("`{name}` is not a delay line"))),
        }
    }

    /// Give the value `value` to a name.
    fn assign(&mut self, name: &str, token: &Token, value: Reg) -> Result<(), CoreError> {
        let meaning = match self.names.get(name) {
            None | Some(Name::Local(_)) => Name::Local(value),
            Some(Name::Output(index, _)) => Name::Output(*index, Some(value)),
            Some(Name::State(cell, _, _)) => Name::State(*cell, Some(value), true),
            Some(Name::Input(_)) => {
                return Err(at(token, format!("cannot assign to the input `{name}`")));
            }
            Some(Name::Param(_)) => {
                return Err(at(token, format!("cannot assign to the param `{name}`")));
            }
            Some(Name::Delay(_)) => {
                return Err(at(
                    token,
                    format!("`{name}` is a delay line: use `{name}.write(x)`"),
                ));
            }
        };
        if RESERVED.contains(&name) {
            return Err(at(token, format!("`{name}` is a reserved name")));
        }
        self.names.insert(name.to_owned(), meaning);
        Ok(())
    }

    /// Read an expression: the ternary level.
    fn expression(&mut self) -> Result<Reg, CoreError> {
        let condition = self.binary_level(0)?;
        if !self.accept("?") {
            return Ok(condition);
        }
        let yes = self.expression()?;
        self.expect(":")?;
        let no = self.expression()?;
        self.emit(|d| Op::Select(d, condition, yes, no))
    }

    /// Read the binary operators of precedence `level` and higher.
    fn binary_level(&mut self, level: usize) -> Result<Reg, CoreError> {
        const LEVELS: [&[(&str, Bin)]; 5] = [
            &[("||", Bin::Or)],
            &[("&&", Bin::And)],
            &[("==", Bin::Eq), ("!=", Bin::Ne)],
            &[
                ("<", Bin::Lt),
                (">", Bin::Gt),
                ("<=", Bin::Le),
                (">=", Bin::Ge),
            ],
            &[("+", Bin::Add), ("-", Bin::Sub)],
        ];
        const PRODUCT: &[(&str, Bin)] = &[("*", Bin::Mul), ("/", Bin::Div), ("%", Bin::Rem)];
        let operators = match LEVELS.get(level) {
            Some(operators) => *operators,
            None if level == LEVELS.len() => PRODUCT,
            None => return self.unary(),
        };
        let mut left = self.binary_level(level + 1)?;
        loop {
            let found = operators.iter().find(|(symbol, _)| self.is(symbol));
            let Some(&(_, op)) = found else {
                return Ok(left);
            };
            self.next();
            let right = self.binary_level(level + 1)?;
            left = self.emit(|d| Op::Bin(op, d, left, right))?;
        }
    }

    fn unary(&mut self) -> Result<Reg, CoreError> {
        let op = if self.accept("-") {
            Un::Neg
        } else if self.accept("!") {
            Un::Not
        } else {
            return self.primary();
        };
        let value = self.unary()?;
        self.emit(|d| Op::Un(op, d, value))
    }

    fn primary(&mut self) -> Result<Reg, CoreError> {
        let token = self.next();
        match &token.kind {
            Kind::Number(value) => Ok(self.constant(*value)),
            Kind::Symbol("(") => {
                let value = self.expression()?;
                self.expect(")")?;
                Ok(value)
            }
            Kind::Name(name) => {
                let name = name.clone();
                if self.accept("(") {
                    self.call(&name, &token)
                } else if self.accept(".") {
                    self.delay_read(&name, &token)
                } else {
                    self.read(&name, &token)
                }
            }
            _ => Err(at(&token, "expected a value")),
        }
    }

    /// Read the rest of `d.read(t)` after the point.
    fn delay_read(&mut self, name: &str, token: &Token) -> Result<Reg, CoreError> {
        let line = self.delay_line(name, token)?;
        let (method, method_token) = self.name()?;
        if method != "read" {
            return Err(at(
                &method_token,
                format!("an expression can only `read` the delay line `{name}`"),
            ));
        }
        self.expect("(")?;
        let delay = self.expression()?;
        self.expect(")")?;
        self.emit(|d| Op::Read(d, line, delay))
    }

    /// Give the register of a name in an expression.
    fn read(&mut self, name: &str, token: &Token) -> Result<Reg, CoreError> {
        match (name, self.names.get(name).copied()) {
            ("pi", _) => Ok(self.constant(std::f32::consts::PI)),
            ("sr", _) => Ok(match self.program.rate_reg {
                Some(reg) => reg,
                None => {
                    let reg = self.new_reg();
                    self.program.rate_reg = Some(reg);
                    reg
                }
            }),
            (_, Some(Name::Input(reg) | Name::Param(reg) | Name::Local(reg))) => Ok(reg),
            (_, Some(Name::Output(_, Some(reg)))) => Ok(reg),
            (_, Some(Name::State(_, Some(reg), _))) => Ok(reg),
            (_, Some(Name::State(cell, None, assigned))) => {
                let reg = self.emit(|d| Op::Load(d, cell))?;
                self.names
                    .insert(name.to_owned(), Name::State(cell, Some(reg), assigned));
                Ok(reg)
            }
            (_, Some(Name::Delay(_))) => Err(at(
                token,
                format!("`{name}` is a delay line: use `{name}.read(t)`"),
            )),
            (_, Some(Name::Output(_, None))) => {
                Err(at(token, format!("`{name}` is read before its assignment")))
            }
            (_, None) if self.assigned.contains(name) => {
                Err(at(token, format!("`{name}` is read before its assignment")))
            }
            (_, None) => Err(at(token, format!("unknown name `{name}`"))),
        }
    }

    /// Read the arguments of a call after `(` and emit the function.
    fn call(&mut self, name: &str, token: &Token) -> Result<Reg, CoreError> {
        let mut args = Vec::new();
        if !self.accept(")") {
            loop {
                args.push(self.expression()?);
                if !self.accept(",") {
                    break;
                }
            }
            self.expect(")")?;
        }
        let wanted = match name {
            "noise" => 0,
            "clamp" | "mix" => 3,
            _ if unary(name).is_some() => 1,
            _ if binary(name).is_some() => 2,
            _ => return Err(at(token, format!("unknown function `{name}`"))),
        };
        if args.len() != wanted {
            let plural = if wanted == 1 { "" } else { "s" };
            return Err(at(
                token,
                format!(
                    "`{name}` takes {wanted} argument{plural}, not {}",
                    args.len()
                ),
            ));
        }
        match (name, args.as_slice()) {
            ("noise", []) => {
                let generator = self.program.noises;
                self.program.noises += 1;
                self.emit(|d| Op::Noise(d, generator))
            }
            ("clamp", &[x, lo, hi]) => self.emit(|d| Op::Clamp(d, x, lo, hi)),
            ("mix", &[a, b, t]) => self.emit(|d| Op::Mix(d, a, b, t)),
            (_, &[x]) => {
                let op = unary(name).unwrap_or(Un::Abs);
                self.emit(|d| Op::Un(op, d, x))
            }
            (_, &[a, b]) => {
                let op = binary(name).unwrap_or(Bin::Min);
                self.emit(|d| Op::Bin(op, d, a, b))
            }
            _ => Err(at(token, format!("unknown function `{name}`"))),
        }
    }

    /// Store the state cells, move the delay lines, check the outputs and
    /// split the instructions into the two phases.
    fn finish(mut self) -> Result<CoreProgram, CoreError> {
        let mut stores: Vec<(usize, Reg)> = self
            .names
            .values()
            .filter_map(|meaning| match meaning {
                Name::State(cell, Some(reg), true) => Some((*cell, *reg)),
                _ => None,
            })
            .collect();
        stores.sort_unstable();
        for (cell, reg) in stores {
            self.push(Op::Store(cell, reg))?;
        }
        for line in 0..self.program.delays.len() {
            self.push(Op::Advance(line))?;
        }
        let mut outputs = vec![None; self.program.outputs.len()];
        for meaning in self.names.values() {
            if let Name::Output(index, value) = meaning {
                outputs[*index] = *value;
            }
        }
        for (index, value) in outputs.iter().enumerate() {
            match value {
                Some(reg) => self.program.output_regs.push(*reg),
                None => {
                    let (line, column) = self.output_places[index];
                    return Err(CoreError {
                        line,
                        column,
                        message: format!(
                            "the output `{}` never gets a value",
                            self.program.outputs[index]
                        ),
                    });
                }
            }
        }
        self.split();
        Ok(self.program)
    }

    /// Put each instruction into the block phase or the loop phase.
    fn split(&mut self) {
        let mut looped = vec![false; self.program.registers];
        for op in &self.ops {
            let (destination, sources, stateful): (Option<Reg>, &[Reg], bool) = match op {
                Op::Un(_, d, a) => (Some(*d), &[*a][..], false),
                Op::Bin(_, d, a, b) => (Some(*d), &[*a, *b][..], false),
                Op::Clamp(d, a, b, c) | Op::Mix(d, a, b, c) | Op::Select(d, a, b, c) => {
                    (Some(*d), &[*a, *b, *c][..], false)
                }
                Op::Noise(d, _) => (Some(*d), &[][..], false),
                Op::Load(d, _) | Op::Read(d, _, _) => (Some(*d), &[][..], true),
                Op::Store(..) | Op::Write(..) | Op::Advance(_) => (None, &[][..], true),
            };
            let in_loop = stateful || sources.iter().any(|s| looped[*s as usize]);
            if let Some(d) = destination {
                looped[d as usize] = in_loop;
            }
            if in_loop {
                self.program.looped.push(*op);
            } else {
                self.program.block.push(*op);
            }
        }
    }
}

/// Make an error at a token.
fn at(token: &Token, message: impl Into<String>) -> CoreError {
    CoreError {
        line: token.line,
        column: token.column,
        message: message.into(),
    }
}
