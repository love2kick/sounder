//! The expression language of the formula frames of the wavetable editor.
//!
//! An expression gives the value of a sample from its place: `x` is the
//! phase in the cycle (0 to 1) and `y` the position of the frame in the
//! table (0 to 1). For example `sin(2*pi*x) * (1 - y) + (2*x - 1) * y`
//! morphs a sine into a saw over the frames.
//!
//! - Numbers: `0.5`, `2`, `1e-3`. Names: `x`, `y`, `pi`, `e` and `rand` (a
//!   random value from -1 to 1, a new one for each sample and frame, the
//!   same in each run).
//! - Operators, from the lowest priority: `c ? a : b`, `||`, `&&`, `==`
//!   `!=` `<` `<=` `>` `>=`, `+` `-`, `*` `/` `%`, the signs `-` `+` `!`,
//!   and `^` (power, from the right). A comparison gives 1 or 0. Each value
//!   that is not 0 is true.
//! - Functions: `sin cos tan abs sign floor min max pow exp log sqrt` and
//!   `select(c, a, b)` (the same as `c ? a : b`).

use std::f64::consts::{E, PI};
use std::fmt;

/// An error of a formula: a message and the place of the problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprError {
    /// The character from 0 where the problem is.
    pub position: usize,
    /// The message for people.
    pub message: String,
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at character {})", self.message, self.position + 1)
    }
}

impl std::error::Error for ExprError {}

/// The functions with one argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Func1 {
    Sin,
    Cos,
    Tan,
    Abs,
    Sign,
    Floor,
    Exp,
    Log,
    Sqrt,
}

/// The operators with two operands and the functions with two arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Min,
    Max,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

/// A node of a parsed expression.
#[derive(Debug, Clone, PartialEq)]
enum Node {
    Number(f64),
    X,
    Y,
    Rand,
    Neg(Box<Node>),
    Not(Box<Node>),
    Call(Func1, Box<Node>),
    Binary(Op, Box<Node>, Box<Node>),
    Select(Box<Node>, Box<Node>, Box<Node>),
}

/// A parsed formula, ready to give values.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    root: Node,
}

impl Expr {
    /// Read the formula `text`.
    ///
    /// # Errors
    ///
    /// Gives the place and the cause of the first problem: an unknown name,
    /// a missing bracket, a wrong number of arguments or text after the end.
    pub fn parse(text: &str) -> Result<Self, ExprError> {
        let mut parser = Parser {
            chars: text.chars().collect(),
            at: 0,
        };
        parser.skip_space();
        if parser.at == parser.chars.len() {
            return Err(parser.error("The formula is empty"));
        }
        let root = parser.ternary()?;
        parser.skip_space();
        if parser.at < parser.chars.len() {
            return Err(parser.error("Unexpected text"));
        }
        Ok(Self { root })
    }

    /// Give the value at phase `x` and frame position `y`. `rand` is the
    /// random value of this place.
    pub fn eval(&self, x: f64, y: f64, rand: f64) -> f64 {
        eval(&self.root, x, y, rand)
    }

    /// Tell if the formula uses `y`: else all frames are the same.
    pub fn uses_y(&self) -> bool {
        fn find(node: &Node) -> bool {
            match node {
                Node::Y => true,
                Node::Number(_) | Node::X | Node::Rand => false,
                Node::Neg(a) | Node::Not(a) | Node::Call(_, a) => find(a),
                Node::Binary(_, a, b) => find(a) || find(b),
                Node::Select(c, a, b) => find(c) || find(a) || find(b),
            }
        }
        find(&self.root)
    }
}

/// Give 1 for true and 0 for false.
fn truth(value: bool) -> f64 {
    if value { 1.0 } else { 0.0 }
}

fn eval(node: &Node, x: f64, y: f64, rand: f64) -> f64 {
    let go = |n: &Node| eval(n, x, y, rand);
    match node {
        Node::Number(value) => *value,
        Node::X => x,
        Node::Y => y,
        Node::Rand => rand,
        Node::Neg(a) => -go(a),
        Node::Not(a) => truth(go(a) == 0.0),
        Node::Call(func, a) => {
            let a = go(a);
            match func {
                Func1::Sin => a.sin(),
                Func1::Cos => a.cos(),
                Func1::Tan => a.tan(),
                Func1::Abs => a.abs(),
                // `signum` gives 1 for 0: a sign of 0 is 0 here.
                Func1::Sign => {
                    if a == 0.0 {
                        0.0
                    } else {
                        a.signum()
                    }
                }
                Func1::Floor => a.floor(),
                Func1::Exp => a.exp(),
                Func1::Log => a.ln(),
                Func1::Sqrt => a.sqrt(),
            }
        }
        Node::Binary(op, a, b) => {
            // `&&` and `||` read the second operand only when they need it.
            match op {
                Op::And => return truth(go(a) != 0.0 && go(b) != 0.0),
                Op::Or => return truth(go(a) != 0.0 || go(b) != 0.0),
                _ => {}
            }
            let (a, b) = (go(a), go(b));
            match op {
                Op::Add => a + b,
                Op::Sub => a - b,
                Op::Mul => a * b,
                Op::Div => a / b,
                Op::Rem => a % b,
                Op::Pow => a.powf(b),
                Op::Min => a.min(b),
                Op::Max => a.max(b),
                Op::Lt => truth(a < b),
                Op::Le => truth(a <= b),
                Op::Gt => truth(a > b),
                Op::Ge => truth(a >= b),
                Op::Eq => truth(a == b),
                Op::Ne => truth(a != b),
                Op::And | Op::Or => unreachable!("handled above"),
            }
        }
        Node::Select(c, a, b) => {
            if go(c) != 0.0 {
                go(a)
            } else {
                go(b)
            }
        }
    }
}

/// A recursive descent parser over the characters of a formula.
struct Parser {
    chars: Vec<char>,
    at: usize,
}

impl Parser {
    fn error(&self, message: &str) -> ExprError {
        ExprError {
            position: self.at,
            message: message.to_owned(),
        }
    }

    fn skip_space(&mut self) {
        while self.chars.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }

    /// Take `token` if the text continues with it (after spaces).
    fn eat(&mut self, token: &str) -> bool {
        self.skip_space();
        let end = self.at + token.chars().count();
        if end <= self.chars.len() && self.chars[self.at..end].iter().copied().eq(token.chars()) {
            self.at = end;
            true
        } else {
            false
        }
    }

    /// Take `token` or give an error with `message`.
    fn expect(&mut self, token: &str, message: &str) -> Result<(), ExprError> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(self.error(message))
        }
    }

    fn ternary(&mut self) -> Result<Node, ExprError> {
        let condition = self.or()?;
        if !self.eat("?") {
            return Ok(condition);
        }
        let yes = self.ternary()?;
        self.expect(":", "Expected `:` of `c ? a : b`")?;
        let no = self.ternary()?;
        Ok(Node::Select(
            Box::new(condition),
            Box::new(yes),
            Box::new(no),
        ))
    }

    /// Read operands of `next` joined by the operators of `ops`, from the left.
    fn chain(
        &mut self,
        ops: &[(&str, Op)],
        next: fn(&mut Self) -> Result<Node, ExprError>,
    ) -> Result<Node, ExprError> {
        let mut left = next(self)?;
        'outer: loop {
            for (token, op) in ops {
                if self.eat(token) {
                    let right = next(self)?;
                    left = Node::Binary(*op, Box::new(left), Box::new(right));
                    continue 'outer;
                }
            }
            return Ok(left);
        }
    }

    fn or(&mut self) -> Result<Node, ExprError> {
        self.chain(&[("||", Op::Or)], Self::and)
    }

    fn and(&mut self) -> Result<Node, ExprError> {
        self.chain(&[("&&", Op::And)], Self::compare)
    }

    fn compare(&mut self) -> Result<Node, ExprError> {
        // The two-character operators come first: `<=` is not `<` and `=`.
        self.chain(
            &[
                ("==", Op::Eq),
                ("!=", Op::Ne),
                ("<=", Op::Le),
                (">=", Op::Ge),
                ("<", Op::Lt),
                (">", Op::Gt),
            ],
            Self::sum,
        )
    }

    fn sum(&mut self) -> Result<Node, ExprError> {
        self.chain(&[("+", Op::Add), ("-", Op::Sub)], Self::product)
    }

    fn product(&mut self) -> Result<Node, ExprError> {
        self.chain(
            &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Rem)],
            Self::unary,
        )
    }

    fn unary(&mut self) -> Result<Node, ExprError> {
        if self.eat("-") {
            return Ok(Node::Neg(Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return self.unary();
        }
        // `!=` is an operator after an operand, so a `!` here is a "not".
        if self.eat("!") {
            return Ok(Node::Not(Box::new(self.unary()?)));
        }
        self.power()
    }

    fn power(&mut self) -> Result<Node, ExprError> {
        let base = self.atom()?;
        if self.eat("^") {
            // `-x^2` is `-(x^2)` and `2^-1` is allowed: the exponent is a unary.
            let exponent = self.unary()?;
            return Ok(Node::Binary(Op::Pow, Box::new(base), Box::new(exponent)));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Node, ExprError> {
        self.skip_space();
        let start = self.at;
        let Some(&first) = self.chars.get(self.at) else {
            return Err(self.error("The formula ends too early"));
        };
        if first == '(' {
            self.at += 1;
            let inner = self.ternary()?;
            self.expect(")", "Expected `)`")?;
            return Ok(inner);
        }
        if first.is_ascii_digit() || first == '.' {
            return self.number();
        }
        if !first.is_ascii_alphabetic() {
            return Err(self.error(&format!("Unexpected `{first}`")));
        }
        while self
            .chars
            .get(self.at)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
        {
            self.at += 1;
        }
        let name: String = self.chars[start..self.at].iter().collect();
        let node = match name.as_str() {
            "x" => Node::X,
            "y" => Node::Y,
            "pi" => Node::Number(PI),
            "e" => Node::Number(E),
            "rand" => {
                // `rand()` is the same as `rand`.
                if self.eat("(") {
                    self.expect(")", "`rand` takes no arguments")?;
                }
                Node::Rand
            }
            _ => self.call(&name, start)?,
        };
        Ok(node)
    }

    /// Read the arguments of the function `name` that starts at `start`.
    fn call(&mut self, name: &str, start: usize) -> Result<Node, ExprError> {
        let unknown = || ExprError {
            position: start,
            message: format!("Unknown name `{name}`"),
        };
        let func = match name {
            "sin" => Some(Func1::Sin),
            "cos" => Some(Func1::Cos),
            "tan" => Some(Func1::Tan),
            "abs" => Some(Func1::Abs),
            "sign" => Some(Func1::Sign),
            "floor" => Some(Func1::Floor),
            "exp" => Some(Func1::Exp),
            "log" => Some(Func1::Log),
            "sqrt" => Some(Func1::Sqrt),
            "min" | "max" | "pow" | "select" => None,
            _ => return Err(unknown()),
        };
        self.expect("(", &format!("Expected `(` after `{name}`"))?;
        let mut args = vec![self.ternary()?];
        while self.eat(",") {
            args.push(self.ternary()?);
        }
        self.expect(")", "Expected `)` or `,`")?;
        let wanted = match (func, name) {
            (Some(_), _) => 1,
            (None, "select") => 3,
            _ => 2,
        };
        if args.len() != wanted {
            return Err(ExprError {
                position: start,
                message: format!("`{name}` takes {wanted} argument(s), not {}", args.len()),
            });
        }
        let mut args = args.into_iter().map(Box::new);
        let mut next = || args.next().expect("the count is checked");
        Ok(match (func, name) {
            (Some(func), _) => Node::Call(func, next()),
            (None, "select") => Node::Select(next(), next(), next()),
            (None, "min") => Node::Binary(Op::Min, next(), next()),
            (None, "max") => Node::Binary(Op::Max, next(), next()),
            _ => Node::Binary(Op::Pow, next(), next()),
        })
    }

    fn number(&mut self) -> Result<Node, ExprError> {
        let start = self.at;
        let digits = |p: &mut Self| {
            while p.chars.get(p.at).is_some_and(char::is_ascii_digit) {
                p.at += 1;
            }
        };
        digits(self);
        if self.chars.get(self.at) == Some(&'.') {
            self.at += 1;
            digits(self);
        }
        if matches!(self.chars.get(self.at), Some('e' | 'E'))
            && self
                .chars
                .get(self.at + 1)
                .is_some_and(|c| c.is_ascii_digit() || *c == '-' || *c == '+')
        {
            self.at += 2;
            digits(self);
        }
        let text: String = self.chars[start..self.at].iter().collect();
        text.parse().map(Node::Number).map_err(|_| ExprError {
            position: start,
            message: format!("`{text}` is not a number"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> f64 {
        Expr::parse(text).unwrap().eval(0.25, 0.5, 0.0)
    }

    #[test]
    fn evaluates_operators_with_their_priorities() {
        assert_eq!(value("1 + 2 * 3"), 7.0);
        assert_eq!(value("(1 + 2) * 3"), 9.0);
        assert_eq!(value("2 ^ 3 ^ 2"), 512.0);
        assert_eq!(value("-2 ^ 2"), -4.0);
        assert_eq!(value("2 ^ -1"), 0.5);
        assert_eq!(value("7 % 4 - 10 / 4"), 0.5);
        assert_eq!(value("1 < 2 && 3 >= 3 || 0"), 1.0);
        assert_eq!(value("!(1 == 1) + (2 != 2)"), 0.0);
        assert_eq!(value("x < 0.5 ? 1 : -1"), 1.0);
        assert_eq!(value("y > 0.6 ? 1 : y > 0.4 ? 2 : 3"), 2.0);
        assert_eq!(value("select(x > 0.5, 1, -1)"), -1.0);
        assert_eq!(value("1.5e1 + .5"), 15.5);
    }

    #[test]
    fn evaluates_names_and_functions() {
        assert!((value("sin(2*pi*x)") - 1.0).abs() < 1e-12);
        assert!((value("cos(pi)") + 1.0).abs() < 1e-12);
        assert!((value("tan(pi/4)") - 1.0).abs() < 1e-12);
        assert_eq!(value("abs(-3) + sign(-2) + sign(0) + floor(2.7)"), 4.0);
        assert_eq!(value("min(x, y) + max(x, y)"), 0.75);
        assert_eq!(value("pow(2, 10)"), 1024.0);
        assert!((value("log(exp(2)) + sqrt(16)") - 6.0).abs() < 1e-12);
        assert!((value("e") - E).abs() < 1e-12);
        let random = Expr::parse("rand + rand()").unwrap();
        assert_eq!(random.eval(0.0, 0.0, 0.25), 0.5);
        assert!(Expr::parse("sin(x*y)").unwrap().uses_y());
        assert!(!Expr::parse("sin(x)").unwrap().uses_y());
    }

    #[test]
    fn errors_tell_the_place() {
        let error = |text: &str| Expr::parse(text).unwrap_err();
        assert_eq!(error("").message, "The formula is empty");
        assert_eq!(error("sin(x").message, "Expected `)` or `,`");
        let unknown = error("2 * foo(x)");
        assert_eq!(
            (unknown.position, unknown.message.as_str()),
            (4, "Unknown name `foo`")
        );
        assert_eq!(error("min(1)").message, "`min` takes 2 argument(s), not 1");
        assert_eq!(
            error("sin(1, 2)").message,
            "`sin` takes 1 argument(s), not 2"
        );
        assert_eq!(error("1 +").message, "The formula ends too early");
        assert_eq!(error("x ? 1").message, "Expected `:` of `c ? a : b`");
        assert_eq!(error("(x").message, "Expected `)`");
        assert_eq!(error("x y").position, 2);
        assert_eq!(error("3 # 4").message, "Unexpected text");
        assert_eq!(error("# 4").message, "Unexpected `#`");
        assert_eq!(error("rand(1)").message, "`rand` takes no arguments");
        assert_eq!(error("x $").to_string(), "Unexpected text (at character 3)");
    }
}
