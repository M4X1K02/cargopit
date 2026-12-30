//! Bounded, numeric subset of SimHub's NCalc expressions for offline evaluation.
//!
//! This deliberately supports only numeric literals, versioned RPM and speed properties,
//! arithmetic, comparisons, boolean operators, `if`, and common numeric
//! functions. Numeric
//! calculations use f64 and do not yet reproduce NCalc's integer/decimal types.
//! No user-defined functions, I/O, loops, reflection, or host callbacks exist.
//! Imported expressions remain disabled and this module is not wired to playback.
//! Syntax reference: <https://github.com/SHWotever/SimHub/wiki/NCalc-scripting---Language-basics>

use crate::shaker_formula::FormulaProperty;

#[cfg(test)]
use crate::shaker_formula::{RPM_PROPERTY, SPEED_KMH_PROPERTY};

const MAX_SOURCE_BYTES: usize = 16 * 1024;
const MAX_TOKENS: usize = 512;
const MAX_NODES: usize = 256;
const MAX_NESTING: usize = 32;
const MAX_ROUND_DIGITS: f64 = 15.0;
const ROUND_UNCHANGED_ABOVE: f64 = 1e16;

#[derive(Clone, Debug, PartialEq)]
pub enum NCalcError {
    SourceTooLong,
    ComplexityLimit,
    Syntax,
    UnknownProperty(String),
    MissingProperty(FormulaProperty),
    InvalidTelemetry(FormulaProperty),
    UnsupportedFunction(String),
    InvalidArguments,
    InvalidOutput,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Property(String),
    Identifier(String),
    Operator(Op),
    Open,
    Close,
    Comma,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Not,
}

impl Op {
    fn precedence(self) -> Option<u8> {
        match self {
            Self::Or => Some(1),
            Self::And => Some(2),
            Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge => Some(3),
            Self::Add | Self::Sub => Some(4),
            Self::Mul | Self::Div | Self::Rem => Some(5),
            Self::Not => None,
        }
    }
}

#[derive(Clone, Debug)]
enum Node {
    Number(f64),
    Boolean(bool),
    Property(String),
    Unary(Op, usize),
    Binary(Op, usize, usize),
    If(usize, usize, usize),
    Round(usize, usize),
    UnaryMath(UnaryMath, usize),
    BinaryMath(BinaryMath, usize, usize),
}

#[derive(Clone, Copy, Debug)]
enum UnaryMath {
    Abs,
    Acos,
    Asin,
    Atan,
    Ceiling,
    Cos,
    Exp,
    Floor,
    Ln,
    Log10,
    Sign,
    Sin,
    Sqrt,
    Tan,
    Truncate,
}

impl UnaryMath {
    fn parse(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "abs" => Self::Abs,
            "acos" => Self::Acos,
            "asin" => Self::Asin,
            "atan" => Self::Atan,
            "ceiling" => Self::Ceiling,
            "cos" => Self::Cos,
            "exp" => Self::Exp,
            "floor" => Self::Floor,
            "ln" => Self::Ln,
            "log10" => Self::Log10,
            "sign" => Self::Sign,
            "sin" => Self::Sin,
            "sqrt" => Self::Sqrt,
            "tan" => Self::Tan,
            "truncate" => Self::Truncate,
            _ => return None,
        })
    }

    fn apply(self, value: f64) -> f64 {
        match self {
            Self::Abs => value.abs(),
            Self::Acos => value.acos(),
            Self::Asin => value.asin(),
            Self::Atan => value.atan(),
            Self::Ceiling => value.ceil(),
            Self::Cos => value.cos(),
            Self::Exp => value.exp(),
            Self::Floor => value.floor(),
            Self::Ln => value.ln(),
            Self::Log10 => value.log10(),
            Self::Sign if value == 0.0 => 0.0,
            Self::Sign => value.signum(),
            Self::Sin => value.sin(),
            Self::Sqrt => value.sqrt(),
            Self::Tan => value.tan(),
            Self::Truncate => value.trunc(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum BinaryMath {
    Log,
    Max,
    Min,
    Pow,
}

impl BinaryMath {
    fn parse(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "log" => Self::Log,
            "max" => Self::Max,
            "min" => Self::Min,
            "pow" => Self::Pow,
            _ => return None,
        })
    }

    fn apply(self, left: f64, right: f64) -> f64 {
        match self {
            Self::Log => left.log(right),
            Self::Max => left.max(right),
            Self::Min => left.min(right),
            Self::Pow => left.powf(right),
        }
    }
}

#[derive(Clone, Copy)]
enum Value {
    Number(f64),
    Boolean(bool),
}

impl Value {
    fn number(self) -> Result<f64, NCalcError> {
        match self {
            Self::Number(value) if value.is_finite() => Ok(value),
            _ => Err(NCalcError::InvalidOutput),
        }
    }
    fn boolean(self) -> Result<bool, NCalcError> {
        match self {
            Self::Boolean(value) => Ok(value),
            _ => Err(NCalcError::InvalidArguments),
        }
    }
}

#[derive(Default)]
struct Snapshot {
    rpm: Option<f64>,
    speed_kmh: Option<f64>,
}

/// An immutable expression with bounded source, token count, nesting and AST size.
pub struct NCalcFormula {
    nodes: Vec<Node>,
    root: usize,
}

impl NCalcFormula {
    pub fn new(source: &str) -> Result<Self, NCalcError> {
        if source.len() > MAX_SOURCE_BYTES {
            return Err(NCalcError::SourceTooLong);
        }
        let tokens = tokenize(source)?;
        let mut parser = Parser {
            tokens,
            position: 0,
            nodes: Vec::new(),
        };
        let root = parser.expression(0, 0)?;
        if parser.position != parser.tokens.len() {
            return Err(NCalcError::Syntax);
        }
        Ok(Self {
            nodes: parser.nodes,
            root,
        })
    }

    /// Evaluate only supplied telemetry; a boolean or non-finite result is invalid.
    pub fn evaluate(&self, values: &[(FormulaProperty, f64)]) -> Result<f64, NCalcError> {
        let mut snapshot = Snapshot::default();
        for &(property, value) in values {
            if !value.is_finite() {
                return Err(NCalcError::InvalidTelemetry(property));
            }
            match property {
                FormulaProperty::Rpm => snapshot.rpm = Some(value),
                FormulaProperty::SpeedKmh => snapshot.speed_kmh = Some(value),
            }
        }
        self.eval(self.root, &snapshot)?.number()
    }

    fn eval(&self, index: usize, snapshot: &Snapshot) -> Result<Value, NCalcError> {
        match &self.nodes[index] {
            Node::Number(value) => Ok(Value::Number(*value)),
            Node::Boolean(value) => Ok(Value::Boolean(*value)),
            Node::Property(name) => {
                let property = FormulaProperty::from_name(name)
                    .ok_or_else(|| NCalcError::UnknownProperty(name.clone()))?;
                let value = match property {
                    FormulaProperty::Rpm => snapshot.rpm,
                    FormulaProperty::SpeedKmh => snapshot.speed_kmh,
                };
                value
                    .map(Value::Number)
                    .ok_or(NCalcError::MissingProperty(property))
            }
            Node::Unary(op, value) => self.eval_unary(*op, *value, snapshot),
            Node::Binary(op, left, right) => self.eval_binary(*op, *left, *right, snapshot),
            Node::UnaryMath(function, argument) => Ok(Value::Number(
                function.apply(self.eval(*argument, snapshot)?.number()?),
            )),
            Node::BinaryMath(function, left, right) => Ok(Value::Number(function.apply(
                self.eval(*left, snapshot)?.number()?,
                self.eval(*right, snapshot)?.number()?,
            ))),
            Node::If(condition, yes, no) => {
                let branch = if self.eval(*condition, snapshot)?.boolean()? {
                    yes
                } else {
                    no
                };
                self.eval(*branch, snapshot)
            }
            Node::Round(number, digits) => {
                let number = self.eval(*number, snapshot)?.number()?;
                let digits = self.eval(*digits, snapshot)?.number()?;
                if !(0.0..=MAX_ROUND_DIGITS).contains(&digits) || digits.fract() != 0.0 {
                    return Err(NCalcError::InvalidArguments);
                }
                let value = if number.abs() >= ROUND_UNCHANGED_ABOVE {
                    number
                } else {
                    let factor = 10_f64.powi(digits as i32);
                    (number * factor).round_ties_even() / factor
                };
                Ok(Value::Number(value))
            }
        }
    }

    fn eval_unary(&self, op: Op, node: usize, snapshot: &Snapshot) -> Result<Value, NCalcError> {
        let value = self.eval(node, snapshot)?;
        match op {
            Op::Sub => Ok(Value::Number(-value.number()?)),
            Op::Add => Ok(Value::Number(value.number()?)),
            Op::Not => Ok(Value::Boolean(!value.boolean()?)),
            _ => Err(NCalcError::Syntax),
        }
    }

    fn eval_binary(
        &self,
        op: Op,
        left: usize,
        right: usize,
        snapshot: &Snapshot,
    ) -> Result<Value, NCalcError> {
        let left = self.eval(left, snapshot)?;
        if op == Op::And && !left.boolean()? {
            return Ok(Value::Boolean(false));
        }
        if op == Op::Or && left.boolean()? {
            return Ok(Value::Boolean(true));
        }
        let right = self.eval(right, snapshot)?;
        if op == Op::And || op == Op::Or {
            return Ok(Value::Boolean(right.boolean()?));
        }
        if op == Op::Eq || op == Op::Ne {
            let equal = match (left, right) {
                (Value::Number(a), Value::Number(b)) if a.is_finite() && b.is_finite() => a == b,
                (Value::Boolean(a), Value::Boolean(b)) => a == b,
                _ => return Err(NCalcError::InvalidArguments),
            };
            return Ok(Value::Boolean(if op == Op::Eq { equal } else { !equal }));
        }
        let (a, b) = (left.number()?, right.number()?);
        match op {
            Op::Add => Ok(Value::Number(a + b)),
            Op::Sub => Ok(Value::Number(a - b)),
            Op::Mul => Ok(Value::Number(a * b)),
            Op::Div => Ok(Value::Number(a / b)),
            Op::Rem => Ok(Value::Number(a % b)),
            Op::Lt => Ok(Value::Boolean(a < b)),
            Op::Le => Ok(Value::Boolean(a <= b)),
            Op::Gt => Ok(Value::Boolean(a > b)),
            Op::Ge => Ok(Value::Boolean(a >= b)),
            _ => Err(NCalcError::Syntax),
        }
    }
}

fn tokenize(source: &str) -> Result<Vec<Token>, NCalcError> {
    let mut tokens = Vec::new();
    let mut pos = 0;
    while pos < source.len() {
        if tokens.len() == MAX_TOKENS {
            return Err(NCalcError::ComplexityLimit);
        }
        let byte = source.as_bytes()[pos];
        if byte.is_ascii_whitespace() {
            pos += 1;
            continue;
        }
        let (token, next) = lex_one(source, pos)?;
        tokens.push(token);
        pos = next;
    }
    Ok(tokens)
}

fn lex_one(source: &str, pos: usize) -> Result<(Token, usize), NCalcError> {
    let bytes = source.as_bytes();
    let byte = bytes[pos];
    if byte == b'[' {
        let end = bytes[pos + 1..]
            .iter()
            .position(|byte| *byte == b']')
            .ok_or(NCalcError::Syntax)?
            + pos
            + 1;
        if end == pos + 1 {
            return Err(NCalcError::Syntax);
        }
        return Ok((Token::Property(source[pos + 1..end].to_owned()), end + 1));
    }
    if byte.is_ascii_digit() || byte == b'.' {
        return lex_number(source, pos);
    }
    if byte.is_ascii_alphabetic() || byte == b'_' {
        let mut end = pos + 1;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
        let name = &source[pos..end];
        let token = if name.eq_ignore_ascii_case("and") {
            Token::Operator(Op::And)
        } else if name.eq_ignore_ascii_case("or") {
            Token::Operator(Op::Or)
        } else if name.eq_ignore_ascii_case("not") {
            Token::Operator(Op::Not)
        } else {
            Token::Identifier(name.to_owned())
        };
        return Ok((token, end));
    }
    let pair = bytes.get(pos..pos + 2);
    let op = match pair {
        Some(b"==") => Some(Op::Eq),
        Some(b"!=") | Some(b"<>") => Some(Op::Ne),
        Some(b"<=") => Some(Op::Le),
        Some(b">=") => Some(Op::Ge),
        Some(b"&&") => Some(Op::And),
        Some(b"||") => Some(Op::Or),
        _ => None,
    };
    if let Some(op) = op {
        return Ok((Token::Operator(op), pos + 2));
    }
    let token = match byte {
        b'+' => Token::Operator(Op::Add),
        b'-' => Token::Operator(Op::Sub),
        b'*' => Token::Operator(Op::Mul),
        b'/' => Token::Operator(Op::Div),
        b'%' => Token::Operator(Op::Rem),
        b'=' => Token::Operator(Op::Eq),
        b'<' => Token::Operator(Op::Lt),
        b'>' => Token::Operator(Op::Gt),
        b'!' => Token::Operator(Op::Not),
        b'(' => Token::Open,
        b')' => Token::Close,
        b',' => Token::Comma,
        _ => return Err(NCalcError::Syntax),
    };
    Ok((token, pos + 1))
}

fn lex_number(source: &str, pos: usize) -> Result<(Token, usize), NCalcError> {
    let bytes = source.as_bytes();
    let mut end = pos;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if bytes.get(end) == Some(&b'.') {
        end += 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        end += 1;
        if matches!(bytes.get(end), Some(b'+' | b'-')) {
            end += 1;
        }
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
    }
    let number: f64 = source[pos..end].parse().map_err(|_| NCalcError::Syntax)?;
    if !number.is_finite() {
        return Err(NCalcError::InvalidOutput);
    }
    Ok((Token::Number(number), end))
}

struct Parser {
    tokens: Vec<Token>,
    position: usize,
    nodes: Vec<Node>,
}

impl Parser {
    fn node(&mut self, node: Node) -> Result<usize, NCalcError> {
        if self.nodes.len() == MAX_NODES {
            return Err(NCalcError::ComplexityLimit);
        }
        let index = self.nodes.len();
        self.nodes.push(node);
        Ok(index)
    }
    fn take(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.position)?.clone();
        self.position += 1;
        Some(token)
    }
    fn expect(&mut self, token: Token) -> Result<(), NCalcError> {
        if self.take() == Some(token) {
            Ok(())
        } else {
            Err(NCalcError::Syntax)
        }
    }
    fn expression(&mut self, precedence: u8, depth: usize) -> Result<usize, NCalcError> {
        if depth > MAX_NESTING {
            return Err(NCalcError::ComplexityLimit);
        }
        let mut left = self.primary(depth)?;
        while let Some(Token::Operator(op)) = self.tokens.get(self.position) {
            let Some(next_precedence) = op.precedence() else {
                break;
            };
            if next_precedence < precedence {
                break;
            }
            let op = *op;
            self.position += 1;
            let right = self.expression(next_precedence + 1, depth + 1)?;
            left = self.node(Node::Binary(op, left, right))?;
        }
        Ok(left)
    }
    fn primary(&mut self, depth: usize) -> Result<usize, NCalcError> {
        match self.take().ok_or(NCalcError::Syntax)? {
            Token::Number(number) => self.node(Node::Number(number)),
            Token::Property(name) => self.node(Node::Property(name)),
            Token::Open => {
                let value = self.expression(0, depth + 1)?;
                self.expect(Token::Close)?;
                Ok(value)
            }
            Token::Operator(op @ (Op::Add | Op::Sub | Op::Not)) => {
                let value = self.expression(6, depth + 1)?;
                self.node(Node::Unary(op, value))
            }
            Token::Identifier(name) if name.eq_ignore_ascii_case("true") => {
                self.node(Node::Boolean(true))
            }
            Token::Identifier(name) if name.eq_ignore_ascii_case("false") => {
                self.node(Node::Boolean(false))
            }
            Token::Identifier(name) => self.function(name, depth),
            _ => Err(NCalcError::Syntax),
        }
    }
    fn function(&mut self, name: String, depth: usize) -> Result<usize, NCalcError> {
        let unary = UnaryMath::parse(&name);
        let binary = BinaryMath::parse(&name);
        if !name.eq_ignore_ascii_case("if")
            && !name.eq_ignore_ascii_case("round")
            && unary.is_none()
            && binary.is_none()
        {
            return Err(NCalcError::UnsupportedFunction(name));
        }
        self.expect(Token::Open)?;
        let first = self.expression(0, depth + 1)?;
        if let Some(function) = unary {
            self.expect(Token::Close)?;
            return self.node(Node::UnaryMath(function, first));
        }
        self.expect(Token::Comma)?;
        let second = self.expression(0, depth + 1)?;
        let node = if name.eq_ignore_ascii_case("if") {
            self.expect(Token::Comma)?;
            let third = self.expression(0, depth + 1)?;
            Node::If(first, second, third)
        } else if name.eq_ignore_ascii_case("round") {
            Node::Round(first, second)
        } else {
            Node::BinaryMath(binary.ok_or(NCalcError::Syntax)?, first, second)
        };
        self.expect(Token::Close)?;
        self.node(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documented_rpm_expression_and_rounding() {
        let formula = NCalcFormula::new(&format!("Round([{RPM_PROPERTY}] / 1000, 0)")).unwrap();
        assert_eq!(formula.evaluate(&[(FormulaProperty::Rpm, 1646.0)]), Ok(2.0));
        assert_eq!(formula.evaluate(&[(FormulaProperty::Rpm, 2500.0)]), Ok(2.0));
        assert_eq!(
            formula.evaluate(&[]),
            Err(NCalcError::MissingProperty(FormulaProperty::Rpm))
        );
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::Rpm, f64::NAN)]),
            Err(NCalcError::InvalidTelemetry(FormulaProperty::Rpm))
        );
    }

    #[test]
    fn speed_snapshot_supports_zero_missing_and_invalid_values() {
        let formula = NCalcFormula::new(&format!("[{SPEED_KMH_PROPERTY}] / 2")).unwrap();
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::SpeedKmh, 0.0)]),
            Ok(0.0)
        );
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::SpeedKmh, 100.0)]),
            Ok(50.0)
        );
        assert_eq!(
            formula.evaluate(&[]),
            Err(NCalcError::MissingProperty(FormulaProperty::SpeedKmh))
        );
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::SpeedKmh, f64::NAN)]),
            Err(NCalcError::InvalidTelemetry(FormulaProperty::SpeedKmh))
        );
    }

    #[test]
    fn operators_precedence_and_lazy_branches() {
        let f = NCalcFormula::new(&format!(
            "if([{RPM_PROPERTY}] > 3000 and not false, 1 + 2 * 3, [unknown])"
        ))
        .unwrap();
        assert_eq!(f.evaluate(&[(FormulaProperty::Rpm, 4000.0)]), Ok(7.0));
        assert_eq!(
            f.evaluate(&[(FormulaProperty::Rpm, 1000.0)]),
            Err(NCalcError::UnknownProperty("unknown".into()))
        );
        let f = NCalcFormula::new("if(true or [unknown] > 1, 42, 0)").unwrap();
        assert_eq!(f.evaluate(&[]), Ok(42.0));
    }

    #[test]
    fn numeric_functions_compose_and_validate_arity_and_results() {
        let expression = format!("Min(100, Max(0, Abs([{RPM_PROPERTY}] - 4000) / 40))");
        let formula = NCalcFormula::new(&expression).unwrap();
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::Rpm, 3200.0)]),
            Ok(20.0)
        );
        assert_eq!(
            formula.evaluate(&[(FormulaProperty::Rpm, 10000.0)]),
            Ok(100.0)
        );
        for (expression, expected) in [
            ("Round(2.5,0)", 2.0),
            ("Round(3.5,0)", 4.0),
            ("Pow(3,2)", 9.0),
            ("Log(100,10)", 2.0),
            ("Sqrt(9)", 3.0),
            ("Sign(0)", 0.0),
            ("Truncate(-1.9)", -1.0),
        ] {
            assert_eq!(
                NCalcFormula::new(expression).unwrap().evaluate(&[]),
                Ok(expected)
            );
        }
        for expression in ["Abs()", "Abs(1,2)", "Pow(1)", "Min(1,2,3)", "Round(2.5)"] {
            assert!(NCalcFormula::new(expression).is_err());
        }
        for expression in ["Sqrt(-1)", "Log10(0)", "Pow(10,1000)"] {
            assert_eq!(
                NCalcFormula::new(expression).unwrap().evaluate(&[]),
                Err(NCalcError::InvalidOutput)
            );
        }
        assert!(matches!(
            NCalcFormula::new("IeeeRemainder(3,2)"),
            Err(NCalcError::UnsupportedFunction(_))
        ));
    }

    #[test]
    fn rejects_unsupported_unbounded_and_invalid_inputs() {
        assert!(matches!(
            NCalcFormula::new("Fetch(1)"),
            Err(NCalcError::UnsupportedFunction(_))
        ));
        assert!(matches!(
            NCalcFormula::new(&" ".repeat(MAX_SOURCE_BYTES + 1)),
            Err(NCalcError::SourceTooLong)
        ));
        assert!(matches!(
            NCalcFormula::new(&format!(
                "{}1{}",
                "(".repeat(MAX_NESTING + 1),
                ")".repeat(MAX_NESTING + 1)
            )),
            Err(NCalcError::ComplexityLimit)
        ));
        assert!(matches!(
            NCalcFormula::new(&vec!["1"; MAX_NODES + 1].join("+")),
            Err(NCalcError::ComplexityLimit)
        ));
        assert_eq!(
            NCalcFormula::new("1/0").unwrap().evaluate(&[]),
            Err(NCalcError::InvalidOutput)
        );
        assert!(NCalcFormula::new("if(1/0 = 1/0, 1, 0)")
            .unwrap()
            .evaluate(&[])
            .is_err());
        assert_eq!(
            NCalcFormula::new("Round(1,16)").unwrap().evaluate(&[]),
            Err(NCalcError::InvalidArguments)
        );
        assert_eq!(
            NCalcFormula::new("true").unwrap().evaluate(&[]),
            Err(NCalcError::InvalidOutput)
        );
        assert!(matches!(NCalcFormula::new("1 +"), Err(NCalcError::Syntax)));
    }
}
