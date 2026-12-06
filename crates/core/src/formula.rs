//! Formulas over fields of volumetric data, such as `A - B - C` for a
//! charge density difference or `sqrt(abs(A))`.
//!
//! A formula combines operands named by single letters (A to Z, each a
//! field given by the caller), numbers (`2`, `0.5`, `1e-3`), the operators
//! `+ - * / ^` (also `−`, `×`, `÷`) with the usual precedence, `^` binding
//! tightest and to the right, parentheses, and the functions `abs`, `sqrt`,
//! `exp`, `log` (natural), `log10`, `min` and `max`. It is parsed once into
//! a program for a small stack machine, which then runs over the grid in
//! parallel, a few thousand points at a time, in double precision.

use std::fmt;

use rayon::prelude::*;

/// Why a formula cannot be read or evaluated.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum FormulaError {
    #[error("the formula is empty")]
    Empty,
    #[error("unexpected `{found}` at character {at}")]
    Unexpected { found: String, at: usize },
    #[error("the formula ends too soon")]
    UnexpectedEnd,
    #[error("unknown function `{0}` (there are abs, sqrt, exp, log, log10, min and max)")]
    UnknownFunction(String),
    #[error("`{name}` takes {expected} argument(s), not {found}")]
    Arguments { name: String, expected: usize, found: usize },
    #[error("{0} values were given for {1} operands")]
    OperandCount(usize, usize),
    #[error("operand {letter} has {found} values, the grid {expected}")]
    WrongLength { letter: char, found: usize, expected: usize },
}

/// One instruction of the stack machine.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Number(f64),
    /// The operand at this index of [`Formula::variables`].
    Operand(usize),
    Negate,
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Function(Function),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Function {
    Abs,
    Sqrt,
    Exp,
    Log,
    Log10,
    Min,
    Max,
}

impl Function {
    fn named(name: &str) -> Option<Self> {
        Some(match name.to_lowercase().as_str() {
            "abs" => Self::Abs,
            "sqrt" => Self::Sqrt,
            "exp" => Self::Exp,
            "log" | "ln" => Self::Log,
            "log10" => Self::Log10,
            "min" => Self::Min,
            "max" => Self::Max,
            _ => return None,
        })
    }

    fn arguments(self) -> usize {
        match self {
            Self::Min | Self::Max => 2,
            _ => 1,
        }
    }
}

/// A parsed formula.
#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    text: String,
    program: Vec<Op>,
    /// The operand letters used, in alphabetical order.
    variables: Vec<char>,
    /// Most values the program holds at once.
    depth: usize,
}

impl fmt::Display for Formula {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// Points evaluated together.
const CHUNK: usize = 4096;

impl Formula {
    /// Reads a formula.
    pub fn parse(text: &str) -> Result<Self, FormulaError> {
        let tokens = tokenize(text)?;
        if tokens.is_empty() {
            return Err(FormulaError::Empty);
        }
        let mut parser =
            Parser { tokens: &tokens, at: 0, program: Vec::new(), letters: Vec::new() };
        parser.expression()?;
        if let Some(token) = tokens.get(parser.at) {
            return Err(token.unexpected());
        }
        let mut variables = parser.letters.clone();
        variables.sort_unstable();
        variables.dedup();
        let program: Vec<Op> = parser
            .program
            .into_iter()
            .map(|op| match op {
                // While parsing, operands hold their letter.
                Op::Operand(letter) => {
                    let letter = char::from_u32(letter as u32).unwrap_or('A');
                    Op::Operand(variables.binary_search(&letter).unwrap_or(0))
                }
                other => other,
            })
            .collect();
        let depth = stack_depth(&program);
        Ok(Self { text: text.trim().to_owned(), program, variables, depth })
    }

    /// The formula as written (trimmed).
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The operand letters the formula uses, in alphabetical order.
    pub fn variables(&self) -> &[char] {
        &self.variables
    }

    /// The formula at each of `len` points, given the values of its
    /// operands in the order of [`variables`](Self::variables), `len` each.
    pub fn evaluate(&self, len: usize, operands: &[&[f32]]) -> Result<Vec<f32>, FormulaError> {
        if operands.len() != self.variables.len() {
            return Err(FormulaError::OperandCount(operands.len(), self.variables.len()));
        }
        for (&letter, values) in self.variables.iter().zip(operands) {
            if values.len() != len {
                return Err(FormulaError::WrongLength {
                    letter,
                    found: values.len(),
                    expected: len,
                });
            }
        }
        let mut out = vec![0.0f32; len];
        out.par_chunks_mut(CHUNK).enumerate().for_each(|(chunk, out)| {
            let start = chunk * CHUNK;
            self.run(start, out, operands);
        });
        Ok(out)
    }

    /// Runs the program over the points from `start`, as many as `out`
    /// holds.
    fn run(&self, start: usize, out: &mut [f32], operands: &[&[f32]]) {
        let n = out.len();
        let mut stack: Vec<Vec<f64>> = Vec::with_capacity(self.depth);
        let mut free: Vec<Vec<f64>> = Vec::with_capacity(self.depth);
        let fresh = |free: &mut Vec<Vec<f64>>| free.pop().unwrap_or_else(|| vec![0.0; n]);
        for &op in &self.program {
            match op {
                Op::Number(c) => {
                    let mut values = fresh(&mut free);
                    values.fill(c);
                    stack.push(values);
                }
                Op::Operand(i) => {
                    let mut values = fresh(&mut free);
                    for (v, &x) in values.iter_mut().zip(&operands[i][start..start + n]) {
                        *v = f64::from(x);
                    }
                    stack.push(values);
                }
                Op::Negate => unary(&mut stack, |x| -x),
                Op::Function(f) if f.arguments() == 1 => unary(
                    &mut stack,
                    match f {
                        Function::Abs => f64::abs,
                        Function::Sqrt => f64::sqrt,
                        Function::Exp => f64::exp,
                        Function::Log => f64::ln,
                        _ => f64::log10,
                    },
                ),
                Op::Add => binary(&mut stack, &mut free, |a, b| a + b),
                Op::Subtract => binary(&mut stack, &mut free, |a, b| a - b),
                Op::Multiply => binary(&mut stack, &mut free, |a, b| a * b),
                Op::Divide => binary(&mut stack, &mut free, |a, b| a / b),
                Op::Power => binary(&mut stack, &mut free, power),
                Op::Function(Function::Min) => binary(&mut stack, &mut free, nan_min),
                Op::Function(_) => binary(&mut stack, &mut free, nan_max),
            }
        }
        if let Some(result) = stack.pop() {
            for (o, v) in out.iter_mut().zip(result) {
                *o = v as f32;
            }
        }
    }
}

/// `a^b`, with whole powers multiplied out (so negative bases work).
fn power(a: f64, b: f64) -> f64 {
    if b == b.trunc() && b.abs() <= 64.0 { a.powi(b as i32) } else { a.powf(b) }
}

/// The smaller value, NaN if either is NaN.
fn nan_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}

fn nan_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

fn unary(stack: &mut [Vec<f64>], f: impl Fn(f64) -> f64) {
    if let Some(top) = stack.last_mut() {
        top.iter_mut().for_each(|v| *v = f(*v));
    }
}

fn binary(stack: &mut Vec<Vec<f64>>, free: &mut Vec<Vec<f64>>, f: impl Fn(f64, f64) -> f64) {
    let (Some(b), Some(a)) = (stack.pop(), stack.last_mut()) else { return };
    a.iter_mut().zip(&b).for_each(|(a, &b)| *a = f(*a, b));
    free.push(b);
}

/// Most values `program` holds on its stack at once.
fn stack_depth(program: &[Op]) -> usize {
    let (mut depth, mut most) = (0usize, 0usize);
    for op in program {
        match op {
            Op::Number(_) | Op::Operand(_) => depth += 1,
            Op::Negate => {}
            Op::Function(f) if f.arguments() == 1 => {}
            _ => depth = depth.saturating_sub(1),
        }
        most = most.max(depth);
    }
    most
}

#[derive(Clone, Debug, PartialEq)]
enum TokenKind {
    Number(f64),
    Name(String),
    Symbol(char),
}

#[derive(Clone, Debug, PartialEq)]
struct Token {
    kind: TokenKind,
    /// Character position, from 1.
    at: usize,
}

impl Token {
    fn unexpected(&self) -> FormulaError {
        let found = match &self.kind {
            TokenKind::Number(_) => "a number".to_owned(),
            TokenKind::Name(name) => name.clone(),
            TokenKind::Symbol(c) => c.to_string(),
        };
        FormulaError::Unexpected { found, at: self.at }
    }

    fn is(&self, symbol: char) -> bool {
        self.kind == TokenKind::Symbol(symbol)
    }
}

fn tokenize(text: &str) -> Result<Vec<Token>, FormulaError> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let at = i + 1;
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            // An exponent: e or E, a sign, digits.
            if i < chars.len() && matches!(chars[i], 'e' | 'E') {
                let mut j = i + 1;
                if j < chars.len() && matches!(chars[j], '+' | '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    while j < chars.len() && chars[j].is_ascii_digit() {
                        j += 1;
                    }
                    i = j;
                }
            }
            let literal: String = chars[start..i].iter().collect();
            let value = literal
                .parse::<f64>()
                .map_err(|_| FormulaError::Unexpected { found: literal.clone(), at })?;
            tokens.push(Token { kind: TokenKind::Number(value), at });
        } else if c.is_alphabetic() {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            tokens.push(Token { kind: TokenKind::Name(chars[start..i].iter().collect()), at });
        } else {
            let symbol = match c {
                '−' => '-',
                '×' | '·' => '*',
                '÷' => '/',
                '+' | '-' | '*' | '/' | '^' | '(' | ')' | ',' => c,
                _ => return Err(FormulaError::Unexpected { found: c.to_string(), at }),
            };
            tokens.push(Token { kind: TokenKind::Symbol(symbol), at });
            i += 1;
        }
    }
    Ok(tokens)
}

/// Recursive descent, writing the program in postfix order.
struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    program: Vec<Op>,
    /// Letters seen, in order.
    letters: Vec<char>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Result<&Token, FormulaError> {
        let token = self.tokens.get(self.at).ok_or(FormulaError::UnexpectedEnd)?;
        self.at += 1;
        Ok(token)
    }

    fn eat(&mut self, symbol: char) -> bool {
        let found = self.peek().is_some_and(|t| t.is(symbol));
        if found {
            self.at += 1;
        }
        found
    }

    fn expect(&mut self, symbol: char) -> Result<(), FormulaError> {
        let token = self.next()?;
        if token.is(symbol) { Ok(()) } else { Err(token.unexpected()) }
    }

    /// Terms joined by `+` and `-`.
    fn expression(&mut self) -> Result<(), FormulaError> {
        self.term()?;
        loop {
            if self.eat('+') {
                self.term()?;
                self.program.push(Op::Add);
            } else if self.eat('-') {
                self.term()?;
                self.program.push(Op::Subtract);
            } else {
                return Ok(());
            }
        }
    }

    /// Signed factors joined by `*` and `/`.
    fn term(&mut self) -> Result<(), FormulaError> {
        self.signed()?;
        loop {
            if self.eat('*') {
                self.signed()?;
                self.program.push(Op::Multiply);
            } else if self.eat('/') {
                self.signed()?;
                self.program.push(Op::Divide);
            } else {
                return Ok(());
            }
        }
    }

    /// A power with signs before it: `-A^2` is `-(A^2)`.
    fn signed(&mut self) -> Result<(), FormulaError> {
        if self.eat('-') {
            self.signed()?;
            self.program.push(Op::Negate);
            Ok(())
        } else if self.eat('+') {
            self.signed()
        } else {
            self.power()
        }
    }

    /// `x ^ y`, grouping to the right; the exponent may carry a sign.
    fn power(&mut self) -> Result<(), FormulaError> {
        self.primary()?;
        if self.eat('^') {
            self.signed()?;
            self.program.push(Op::Power);
        }
        Ok(())
    }

    fn primary(&mut self) -> Result<(), FormulaError> {
        let token = self.next()?.clone();
        match &token.kind {
            TokenKind::Number(value) => self.program.push(Op::Number(*value)),
            TokenKind::Symbol('(') => {
                self.expression()?;
                self.expect(')')?;
            }
            TokenKind::Name(name) if name.chars().count() == 1 => {
                let letter = name.chars().next().unwrap_or('A').to_ascii_uppercase();
                if !letter.is_ascii_uppercase() {
                    return Err(token.unexpected());
                }
                self.letters.push(letter);
                self.program.push(Op::Operand(letter as usize));
            }
            TokenKind::Name(name) => {
                let function = Function::named(name)
                    .ok_or_else(|| FormulaError::UnknownFunction(name.clone()))?;
                self.expect('(')?;
                let mut found = 0;
                if !self.eat(')') {
                    loop {
                        self.expression()?;
                        found += 1;
                        if self.eat(',') {
                            continue;
                        }
                        self.expect(')')?;
                        break;
                    }
                }
                if found != function.arguments() {
                    return Err(FormulaError::Arguments {
                        name: name.to_lowercase(),
                        expected: function.arguments(),
                        found,
                    });
                }
                self.program.push(Op::Function(function));
            }
            TokenKind::Symbol(_) => return Err(token.unexpected()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> f32 {
        Formula::parse(text).unwrap().evaluate(1, &[]).unwrap()[0]
    }

    #[test]
    fn precedence_and_grouping() {
        assert_eq!(value("1 + 2 * 3"), 7.0);
        assert_eq!(value("(1 + 2) * 3"), 9.0);
        assert_eq!(value("2 ^ 3 ^ 2"), 512.0);
        assert_eq!(value("-2 ^ 2"), -4.0);
        assert_eq!(value("2 ^ -1"), 0.5);
        assert_eq!(value("10 - 4 - 3"), 3.0);
        assert_eq!(value("8 / 4 / 2"), 1.0);
        assert_eq!(value("3 − 1 × 2 ÷ 4"), 2.5);
        assert_eq!(value("1.5e1 + .5 + 2E-1"), 15.7);
        assert_eq!(value("(-8) ^ (1 + 0)"), -8.0);
        assert_eq!(value("--3"), 3.0);
    }

    #[test]
    fn functions() {
        assert_eq!(value("abs(-2) + sqrt(9)"), 5.0);
        assert!((value("exp(log(3))") - 3.0).abs() < 1e-6);
        assert_eq!(value("log10(1000)"), 3.0);
        assert_eq!(value("min(2, -1) + max(2, LN(1))"), 1.0);
        assert!(value("sqrt(-1)").is_nan());
        assert_eq!(value("1 / 0"), f32::INFINITY);
    }

    #[test]
    fn operands_by_letter() {
        let f = Formula::parse("a - B - c").unwrap();
        assert_eq!(f.variables(), &['A', 'B', 'C']);
        let (a, b, c) = ([5.0, 1.0], [1.0, 1.0], [2.0, -1.0]);
        assert_eq!(f.evaluate(2, &[&a, &b, &c]).unwrap(), vec![2.0, 1.0]);
        let g = Formula::parse("B*B + 2*A").unwrap();
        assert_eq!(g.variables(), &['A', 'B']);
        assert_eq!(g.evaluate(2, &[&a, &c]).unwrap(), vec![14.0, 3.0]);
        assert_eq!(g.evaluate(2, &[&a]), Err(FormulaError::OperandCount(1, 2)),);
        assert_eq!(
            g.evaluate(3, &[&a, &c]),
            Err(FormulaError::WrongLength { letter: 'A', found: 2, expected: 3 }),
        );
    }

    #[test]
    fn large_grids_run_in_chunks() {
        let n = 3 * CHUNK + 17;
        let a: Vec<f32> = (0..n).map(|i| i as f32).collect();
        let out = Formula::parse("2 * A + 1").unwrap().evaluate(n, &[&a]).unwrap();
        assert!(out.iter().enumerate().all(|(i, &v)| v == 2.0 * i as f32 + 1.0));
    }

    #[test]
    fn mistakes_are_reported() {
        let error = |text: &str| Formula::parse(text).unwrap_err();
        assert_eq!(error("  "), FormulaError::Empty);
        assert_eq!(error("A +"), FormulaError::UnexpectedEnd);
        assert_eq!(error("(A"), FormulaError::UnexpectedEnd);
        assert_eq!(error("A )"), FormulaError::Unexpected { found: ")".into(), at: 3 });
        assert_eq!(error("2A"), FormulaError::Unexpected { found: "A".into(), at: 2 });
        assert_eq!(error("A % B"), FormulaError::Unexpected { found: "%".into(), at: 3 });
        assert_eq!(error("cos(A)"), FormulaError::UnknownFunction("cos".into()));
        assert_eq!(
            error("min(A)"),
            FormulaError::Arguments { name: "min".into(), expected: 2, found: 1 }
        );
        assert!(matches!(error("1..2"), FormulaError::Unexpected { .. }));
        assert!(matches!(error("Ω + 1"), FormulaError::Unexpected { .. }));
    }
}
