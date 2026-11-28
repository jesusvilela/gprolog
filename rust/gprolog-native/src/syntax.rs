// SPDX-License-Identifier: LGPL-3.0-or-later OR GPL-2.0-or-later
//! Direct Rust Prolog reader: tokenizer plus an operator-precedence parser
//! over a mutable ISO/GNU-style operator table (`op/3` directives apply
//! while a source file is read). DCG rules (`-->`) are translated here.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::OnceLock;

pub const MAX_SOURCE_BYTES: usize = 2_000_000;
/// Bracketed nesting: arguments, lists, parentheses, braces, prefix operators.
const MAX_NESTING: usize = 128;
/// Right-recursive operator chains such as long conjunctions.
const MAX_OPERATOR_CHAIN: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    Var(usize),
    Atom(String),
    Integer(i64),
    Float(u64),
    Struct(String, Vec<Term>),
}

impl Term {
    pub fn functor(&self) -> Option<(&str, usize)> {
        match self {
            Self::Atom(name) => Some((name, 0)),
            Self::Struct(name, args) => Some((name, args.len())),
            _ => None,
        }
    }
    pub fn atom(name: &str) -> Self { Self::Atom(name.to_string()) }
    pub fn compound(name: &str, args: Vec<Term>) -> Self {
        if args.is_empty() { Self::atom(name) } else { Self::Struct(name.to_string(), args) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpType { Xfx, Xfy, Yfx, Fy, Fx, Xf, Yf }

impl OpType {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "xfx" => Self::Xfx, "xfy" => Self::Xfy, "yfx" => Self::Yfx,
            "fy" => Self::Fy, "fx" => Self::Fx, "xf" => Self::Xf, "yf" => Self::Yf,
            _ => return None,
        })
    }
    fn class(self) -> usize {
        match self {
            Self::Xfx | Self::Xfy | Self::Yfx => 0,
            Self::Fy | Self::Fx => 1,
            Self::Xf | Self::Yf => 2,
        }
    }
}

/// Operator definitions, keyed by name: (infix, prefix, postfix).
#[derive(Clone, Debug, PartialEq)]
pub struct OpTable {
    entries: HashMap<String, [Option<(u16, OpType)>; 3]>,
}

impl Default for OpTable {
    fn default() -> Self {
        let mut table = Self { entries: HashMap::new() };
        let defaults: &[(u16, &str, &[&str])] = &[
            (1200, "xfx", &[":-", "-->"]),
            (1200, "fx", &[":-", "?-"]),
            (1150, "fx", &["dynamic", "discontiguous", "initialization",
                "multifile", "module_transparent", "public", "meta_predicate", "table"]),
            (1100, "xfy", &[";", "|"]),
            (1105, "xfy", &["|"]),
            (1050, "xfy", &["->", "*->"]),
            (1000, "xfy", &[","]),
            (990, "xfx", &[":="]),
            (900, "fy", &["\\+"]),
            (700, "xfx", &["=", "\\=", "==", "\\==", "@<", "@>", "@=<", "@>=",
                "=..", "is", "=:=", "=\\=", "<", ">", "=<", ">=", "as", ">:<", ":<",
                "=@=", "\\=@="]),
            (600, "xfy", &[":"]),
            (500, "yfx", &["+", "-", "/\\", "\\/", "xor"]),
            (400, "yfx", &["*", "/", "//", "rem", "mod", "div", "<<", ">>", "divmod", "rdiv"]),
            (200, "xfx", &["**"]),
            (200, "xfy", &["^"]),
            (200, "fy", &["-", "+", "\\"]),
            (100, "yfx", &["."]),
            (1, "fx", &["$"]),
        ];
        for (priority, kind, names) in defaults {
            for name in *names {
                table.set(name, *priority, OpType::parse(kind).expect("static op type"));
            }
        }
        table
    }
}

/// The standard operator table, built once and shared by every reader
/// that does not change it (building and dropping a fresh table for each
/// parse would churn the allocator before every solve).
pub fn default_ops() -> &'static OpTable {
    static DEFAULT: OnceLock<OpTable> = OnceLock::new();
    DEFAULT.get_or_init(OpTable::default)
}

impl OpTable {
    pub fn set(&mut self, name: &str, priority: u16, kind: OpType) {
        let slot = self.entries.entry(name.to_string()).or_insert([None; 3]);
        slot[kind.class()] = if priority == 0 { None } else { Some((priority, kind)) };
    }
    pub fn infix(&self, name: &str) -> Option<(u16, OpType)> {
        self.entries.get(name).and_then(|e| e[0])
    }
    pub fn prefix(&self, name: &str) -> Option<(u16, OpType)> {
        self.entries.get(name).and_then(|e| e[1])
    }
    pub fn postfix(&self, name: &str) -> Option<(u16, OpType)> {
        self.entries.get(name).and_then(|e| e[2])
    }
    pub fn is_op(&self, name: &str) -> bool {
        self.entries.get(name).is_some_and(|e| e.iter().any(Option::is_some))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clause {
    pub head: Term,
    pub body: Vec<Term>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub clauses: Vec<Clause>,
    pub next_var: usize,
    /// Operator table as left by the source's `op/3` directives. It borrows
    /// the shared default table unless a directive changed it.
    pub ops: Cow<'static, OpTable>,
    /// Predicates declared `dynamic`: calling them without clauses fails.
    pub dynamic: HashSet<(String, usize)>,
    /// Directives other than op/3 and declarations, kept in source order.
    /// The CLI does not execute them; `initialization/1` goals are recorded.
    pub directives: Vec<Term>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub goals: Vec<Term>,
    pub variables: Vec<(String, usize)>,
    pub next_var: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SyntaxError {
    pub offset: usize,
    pub message: String,
}

impl SyntaxError {
    fn new(offset: usize, message: impl Into<String>) -> Self {
        Self { offset, message: message.into() }
    }
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "syntax at byte {}: {}", self.offset, self.message)
    }
}
impl std::error::Error for SyntaxError {}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// Any name token; `quoted` names are never operators.
    Name { text: String, quoted: bool },
    Variable(String),
    Integer(i64),
    Float(u64),
    /// Double-quoted text, read as a list of character codes.
    Codes(Vec<i64>),
    /// `(` with `functional` true when it immediately follows a name.
    LParen { functional: bool },
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Bar,
    End,
    Eof,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    pos: usize,
    /// True when layout (whitespace or comment) precedes this token.
    layout_before: bool,
}

/// End of an identifier: ASCII alphanumerics, `_`, and any non-ASCII
/// alphanumeric character (including super/subscript digits).
fn name_tail(source: &str, mut at: usize) -> usize {
    for ch in source[at..].chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || (!ch.is_ascii() && ch.is_alphanumeric()) {
            at += ch.len_utf8();
        } else {
            break;
        }
    }
    at
}

fn is_symbol_char(b: u8) -> bool {
    b"+-*/\\^<>=~:.?@#&$".contains(&b)
}

/// Reads one escape sequence after a backslash inside quotes.
fn read_escape(source: &str, at: &mut usize) -> Result<Option<char>, SyntaxError> {
    let bytes = source.as_bytes();
    let begin = *at;
    let Some(&c) = bytes.get(*at) else {
        return Err(SyntaxError::new(begin, "unterminated escape sequence"));
    };
    *at += 1;
    Ok(Some(match c {
        b'n' => '\n',
        b't' => '\t',
        b'r' => '\r',
        b'a' => '\u{7}',
        b'b' => '\u{8}',
        b'f' => '\u{c}',
        b'v' => '\u{b}',
        b'e' => '\u{1b}',
        b's' => ' ',
        b'0'..=b'7' | b'x' => {
            let radix = if c == b'x' { 16 } else { 8 };
            let start = if c == b'x' { *at } else { *at - 1 };
            while bytes.get(*at).is_some_and(|b| b.is_ascii_hexdigit()) { *at += 1; }
            if bytes.get(*at) != Some(&b'\\') {
                return Err(SyntaxError::new(begin, "unterminated numeric escape"));
            }
            let code = u32::from_str_radix(&source[start..*at], radix)
                .map_err(|_| SyntaxError::new(begin, "invalid numeric escape"))?;
            *at += 1;
            match char::from_u32(code) {
                Some(ch) if code > 1 => ch,
                _ => return Err(SyntaxError::new(begin, "invalid character code in escape")),
            }
        }
        b'\\' | b'\'' | b'"' | b'`' => c as char,
        b'\n' => return Ok(None), // line continuation
        _ => return Err(SyntaxError::new(begin, "undefined escape sequence")),
    }))
}

/// Reads quoted text after the opening quote; returns the decoded text.
fn read_quoted(source: &str, at: &mut usize, quote: u8, begin: usize)
    -> Result<String, SyntaxError>
{
    let bytes = source.as_bytes();
    let mut text = String::new();
    loop {
        let Some(&c) = bytes.get(*at) else {
            return Err(SyntaxError::new(begin, if quote == b'"' {
                "unterminated string" } else { "unterminated quoted atom" }));
        };
        if c == quote {
            *at += 1;
            if bytes.get(*at) == Some(&quote) {
                *at += 1;
                text.push(quote as char);
                continue;
            }
            return Ok(text);
        }
        if c == b'\\' {
            *at += 1;
            if let Some(ch) = read_escape(source, at)? { text.push(ch); }
            continue;
        }
        if c == b'\n' || (c < 0x20 && c != b'\t') {
            return Err(SyntaxError::new(*at, "unsupported character in quoted atom"));
        }
        let ch = source[*at..].chars().next().expect("valid UTF-8 boundary");
        text.push(ch);
        *at += ch.len_utf8();
    }
}

fn tokenize(source: &str) -> Result<Vec<Token>, SyntaxError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(SyntaxError::new(0, "input exceeds source-byte limit"));
    }
    let bytes = source.as_bytes();
    let mut at = 0;
    let mut output: Vec<Token> = Vec::new();
    let mut layout = true;
    while at < bytes.len() {
        let begin = at;
        let c = bytes[at];
        if c.is_ascii_whitespace() {
            at += 1;
            layout = true;
            continue;
        }
        if c == b'%' {
            while at < bytes.len() && bytes[at] != b'\n' { at += 1; }
            layout = true;
            continue;
        }
        if c == b'/' && bytes.get(at + 1) == Some(&b'*') {
            // A block comment is lexical whitespace, including nested
            // comments as supported by SWI-Prolog. Iterative traversal
            // avoids recursion and cannot change goal/term parse state.
            at += 2;
            let mut depth = 1usize;
            while depth != 0 && at + 1 < bytes.len() {
                if bytes[at] == b'/' && bytes[at + 1] == b'*' {
                    depth += 1;
                    at += 2;
                } else if bytes[at] == b'*' && bytes[at + 1] == b'/' {
                    depth -= 1;
                    at += 2;
                } else {
                    at += 1;
                }
            }
            if depth != 0 {
                return Err(SyntaxError::new(begin, "unterminated block comment"));
            }
            layout = true;
            continue;
        }
        let after_name = !layout && matches!(output.last(),
            Some(Token { kind: Kind::Name { .. }, .. }));
        let kind = match c {
            b'(' => { at += 1; Kind::LParen { functional: after_name } }
            b')' => { at += 1; Kind::RParen }
            b'[' => { at += 1; Kind::LBracket }
            b']' => { at += 1; Kind::RBracket }
            b'{' => { at += 1; Kind::LBrace }
            b'}' => { at += 1; Kind::RBrace }
            b',' => { at += 1; Kind::Comma }
            b'|' if bytes.get(at + 1) == Some(&b'|') => {
                at += 2;
                Kind::Name { text: "||".into(), quoted: false }
            }
            b'|' => { at += 1; Kind::Bar }
            b'!' => { at += 1; Kind::Name { text: "!".into(), quoted: false } }
            b';' => { at += 1; Kind::Name { text: ";".into(), quoted: false } }
            // An end token is '.' not followed by another symbol char or '('.
            // ISO additionally demands layout; we keep the historical
            // acceptance of `p(a).q(b).` while reading `=..` and `'.'(`.
            b'.' if !bytes.get(at + 1).is_some_and(|&b| is_symbol_char(b) || b == b'(')
                || (bytes.get(at + 1) == Some(&b'/') && bytes.get(at + 2) == Some(&b'*')) =>
            {
                at += 1;
                Kind::End
            }
            b'\'' => {
                at += 1;
                Kind::Name { text: read_quoted(source, &mut at, b'\'', begin)?, quoted: true }
            }
            b'"' => {
                at += 1;
                let text = read_quoted(source, &mut at, b'"', begin)?;
                Kind::Codes(text.chars().map(|ch| ch as i64).collect())
            }
            b'`' => {
                at += 1;
                let text = read_quoted(source, &mut at, b'`', begin)?;
                Kind::Codes(text.chars().map(|ch| ch as i64).collect())
            }
            b'a'..=b'z' => {
                at = name_tail(source, at + 1);
                Kind::Name { text: source[begin..at].to_string(), quoted: false }
            }
            b'A'..=b'Z' | b'_' => {
                at = name_tail(source, at + 1);
                Kind::Variable(source[begin..at].to_string())
            }
            0x80..=0xff => {
                // SWI-Prolog reader rules for non-ASCII source text:
                // uppercase letters start variables, other letters start
                // names, and any other symbol is a solo atom of one char.
                let ch = source[at..].chars().next().expect("UTF-8 boundary");
                if ch.is_uppercase() {
                    at = name_tail(source, at + ch.len_utf8());
                    Kind::Variable(source[begin..at].to_string())
                } else if ch.is_alphabetic() {
                    at = name_tail(source, at + ch.len_utf8());
                    Kind::Name { text: source[begin..at].to_string(), quoted: false }
                } else if ch.is_whitespace() {
                    at += ch.len_utf8();
                    layout = true;
                    continue;
                } else {
                    at += ch.len_utf8();
                    Kind::Name { text: ch.to_string(), quoted: false }
                }
            }
            b'0'..=b'9' => number(source, &mut at)?,
            _ if is_symbol_char(c) => {
                at += 1;
                while at < bytes.len() && is_symbol_char(bytes[at]) {
                    if bytes[at] == b'/' && bytes.get(at + 1) == Some(&b'*') { break; }
                    at += 1;
                }
                Kind::Name { text: source[begin..at].to_string(), quoted: false }
            }
            _ => {
                return Err(SyntaxError::new(begin,
                    format!("unsupported token byte 0x{c:02x}")));
            }
        };
        output.push(Token { kind, pos: begin, layout_before: layout });
        layout = false;
    }
    output.push(Token { kind: Kind::Eof, pos: source.len(), layout_before: true });
    Ok(output)
}

fn number(source: &str, at: &mut usize) -> Result<Kind, SyntaxError> {
    let bytes = source.as_bytes();
    let begin = *at;
    if bytes[begin] == b'0' {
        match bytes.get(begin + 1) {
            Some(b'\'') => {
                *at = begin + 2;
                let Some(&c) = bytes.get(*at) else {
                    return Err(SyntaxError::new(begin, "missing character code"));
                };
                if c == b'\\' {
                    *at += 1;
                    let ch = read_escape(source, at)?
                        .ok_or_else(|| SyntaxError::new(begin, "invalid character code"))?;
                    return Ok(Kind::Integer(ch as i64));
                }
                if c == b'\'' {
                    // ISO writes 0''' for the quote; SWI also accepts 0''.
                    *at += 1;
                    if bytes.get(*at) == Some(&b'\'') { *at += 1; }
                    return Ok(Kind::Integer(39));
                }
                let ch = source[*at..].chars().next().expect("UTF-8 boundary");
                *at += ch.len_utf8();
                return Ok(Kind::Integer(ch as i64));
            }
            Some(&(prefix @ b'x' | prefix @ b'o' | prefix @ b'b')) => {
                let radix = match prefix { b'x' => 16, b'o' => 8, _ => 2 };
                let digits = begin + 2;
                let mut end = digits;
                while bytes.get(end).is_some_and(|b| b.is_ascii_alphanumeric()
                    && (*b as char).is_digit(radix)) { end += 1; }
                if end > digits {
                    *at = end;
                    return i64::from_str_radix(&source[digits..end], radix)
                        .map(Kind::Integer)
                        .map_err(|_| SyntaxError::new(begin, "integer outside i64 range"));
                }
            }
            _ => {}
        }
    }
    while *at < bytes.len() && bytes[*at].is_ascii_digit() { *at += 1; }
    let has_fraction =
        bytes.get(*at) == Some(&b'.') &&
        bytes.get(*at + 1).is_some_and(u8::is_ascii_digit);
    if has_fraction {
        *at += 1;
        while *at < bytes.len() && bytes[*at].is_ascii_digit() { *at += 1; }
        if matches!(bytes.get(*at), Some(b'e' | b'E')) {
            *at += 1;
            if matches!(bytes.get(*at), Some(b'+' | b'-')) { *at += 1; }
            let exponent_start = *at;
            while *at < bytes.len() && bytes[*at].is_ascii_digit() {
                *at += 1;
            }
            if exponent_start == *at {
                return Err(SyntaxError::new(*at, "missing exponent digits"));
            }
        }
        let raw = &source[begin..*at];
        let parsed = raw.parse::<f64>()
            .map_err(|_| SyntaxError::new(begin, "invalid floating literal"))?;
        if !parsed.is_finite() {
            return Err(SyntaxError::new(begin, "non-finite floating literal"));
        }
        Ok(Kind::Float(parsed.to_bits()))
    } else {
        source[begin..*at].parse::<i64>()
            .map(Kind::Integer)
            .map_err(|_| SyntaxError::new(begin, "integer outside i64 range"))
    }
}

struct Parser<'o> {
    tokens: Vec<Token>,
    at: usize,
    next_var: usize,
    scope: HashMap<String, usize>,
    order: Vec<(String, usize)>,
    ops: Cow<'o, OpTable>,
    chain: usize,
}

fn list_from(values: Vec<Term>, tail: Term) -> Term {
    values.into_iter().rev().fold(tail, |tail, value|
        Term::Struct(".".into(), vec![value, tail]))
}

impl Parser<'_> {
    fn current(&self) -> &Kind {
        &self.tokens[self.at].kind
    }

    fn peek(&self, ahead: usize) -> &Token {
        &self.tokens[(self.at + ahead).min(self.tokens.len() - 1)]
    }

    fn offset(&self) -> usize {
        self.tokens[self.at].pos
    }

    fn advance(&mut self) -> Kind {
        let token = self.tokens[self.at].kind.clone();
        if self.at + 1 < self.tokens.len() { self.at += 1; }
        token
    }

    fn consume(&mut self, expected: &Kind) -> bool {
        if self.current() == expected { self.advance(); true } else { false }
    }

    fn expect(&mut self, expected: &Kind, label: &str) -> Result<(), SyntaxError> {
        if self.consume(expected) {
            Ok(())
        } else {
            Err(SyntaxError::new(self.offset(), format!("expected {label}")))
        }
    }

    fn new_var(&mut self, name: String) -> usize {
        if name != "_" {
            if let Some(var) = self.scope.get(&name) { return *var; }
        }
        let id = self.next_var;
        self.next_var += 1;
        if name != "_" {
            self.scope.insert(name.clone(), id);
            self.order.push((name, id));
        }
        id
    }

    /// Whether the current token can begin a term (used to decide whether
    /// a prefix operator is applied or stands alone as an atom).
    fn starts_term(&self) -> bool {
        match self.current() {
            Kind::Name { text, quoted } => {
                // An infix operator directly after a prefix operator means
                // the prefix operator is itself an operand, e.g. `- = X`.
                *quoted || self.ops.infix(text).is_none()
                    || matches!(self.peek(1).kind, Kind::LParen { functional: true })
                    || self.ops.prefix(text).is_some()
            }
            Kind::Variable(_) | Kind::Integer(_) | Kind::Float(_) | Kind::Codes(_)
            | Kind::LParen { .. } | Kind::LBracket | Kind::LBrace => true,
            _ => false,
        }
    }

    fn arguments(&mut self, depth: usize) -> Result<Vec<Term>, SyntaxError> {
        let mut args = vec![self.parse(999, depth + 1)?];
        while self.consume(&Kind::Comma) {
            args.push(self.parse(999, depth + 1)?);
        }
        self.expect(&Kind::RParen, "')'")?;
        Ok(args)
    }

    /// Parses a primary term; returns it with its priority.
    fn primary(&mut self, max: u16, depth: usize) -> Result<(Term, u16), SyntaxError> {
        if depth > MAX_NESTING {
            return Err(SyntaxError::new(self.offset(), "term nesting limit exceeded"));
        }
        let pos = self.offset();
        match self.advance() {
            Kind::Variable(name) => Ok((Term::Var(self.new_var(name)), 0)),
            Kind::Integer(n) => Ok((Term::Integer(n), 0)),
            Kind::Float(bits) => Ok((Term::Float(bits), 0)),
            Kind::Codes(codes) => Ok((list_from(codes.into_iter()
                .map(Term::Integer).collect(), Term::atom("[]")), 0)),
            Kind::LParen { .. } => {
                let inner = self.parse(1200, depth + 1)?;
                self.expect(&Kind::RParen, "')'")?;
                Ok((inner, 0))
            }
            Kind::LBrace => {
                if self.consume(&Kind::RBrace) { return Ok((Term::atom("{}"), 0)); }
                let inner = self.parse(1200, depth + 1)?;
                self.expect(&Kind::RBrace, "'}'")?;
                Ok((Term::Struct("{}".into(), vec![inner]), 0))
            }
            Kind::LBracket => {
                if self.consume(&Kind::RBracket) {
                    return self.after_name("[]".into(), true, max, depth);
                }
                let mut values = vec![self.parse(999, depth + 1)?];
                while self.consume(&Kind::Comma) {
                    values.push(self.parse(999, depth + 1)?);
                }
                let tail = if self.consume(&Kind::Bar) {
                    self.parse(999, depth + 1)?
                } else {
                    Term::atom("[]")
                };
                self.expect(&Kind::RBracket, "']'")?;
                Ok((list_from(values, tail), 0))
            }
            Kind::Name { text, quoted } => self.after_name(text, quoted, max, depth),
            Kind::Bar if self.ops.infix("|").is_some() =>
                self.after_name("|".into(), false, max, depth),
            _ => Err(SyntaxError::new(pos, "expected a Prolog term")),
        }
    }

    fn after_name(&mut self, name: String, quoted: bool, max: u16, depth: usize)
        -> Result<(Term, u16), SyntaxError>
    {
        if matches!(self.current(), Kind::LParen { functional: true }) {
            self.advance();
            let args = self.arguments(depth)?;
            return Ok((Term::Struct(name, args), 0));
        }
        if name == "-" && !quoted {
            let token = self.tokens[self.at].clone();
            if !token.layout_before {
                match token.kind {
                    Kind::Integer(n) => {
                        self.advance();
                        return Ok((Term::Integer(n.checked_neg().ok_or_else(||
                            SyntaxError::new(token.pos, "integer outside i64 range"))?), 0));
                    }
                    Kind::Float(bits) => {
                        self.advance();
                        return Ok((Term::Float((-f64::from_bits(bits)).to_bits()), 0));
                    }
                    _ => {}
                }
            }
        }
        if !quoted {
            if let Some((priority, kind)) = self.ops.prefix(&name) {
                // A prefix operator whose priority exceeds the context
                // maximum cannot apply here (ISO; SWI reports a priority
                // clash), so it is read as a plain atom instead.
                if priority <= max && self.starts_term() {
                    let arg_max = if kind == OpType::Fy { priority } else { priority - 1 };
                    let save = self.at;
                    match self.parse(arg_max, depth + 1) {
                        Ok(arg) => return Ok((Term::Struct(name, vec![arg]), priority)),
                        // Fall back to reading the operator as an atom only
                        // when nothing was consumed (e.g. `- )`); no
                        // variable can have been introduced in that case.
                        Err(error) => if self.at != save { return Err(error); },
                    }
                }
                let priority = if priority > max { 0 } else { priority };
                return Ok((Term::Atom(name), priority));
            }
            if self.ops.is_op(&name) {
                let priority = self.ops.infix(&name).or(self.ops.postfix(&name))
                    .map_or(0, |(p, _)| p);
                return Ok((Term::Atom(name), if priority > max { 0 } else { priority }));
            }
        }
        Ok((Term::Atom(name), 0))
    }

    /// Operator-precedence parse of a term whose priority is at most `max`.
    fn parse(&mut self, max: u16, depth: usize) -> Result<Term, SyntaxError> {
        let (mut left, mut left_priority) = self.primary(max, depth)?;
        loop {
            let (name, is_bar) = match self.current() {
                Kind::Name { text, quoted: false } => (text.clone(), false),
                Kind::Comma => (",".to_string(), false),
                Kind::Bar => ("|".to_string(), true),
                _ => break,
            };
            if let Some((priority, kind)) = self.ops.infix(&name) {
                let (left_max, right_max) = match kind {
                    OpType::Xfx => (priority - 1, priority - 1),
                    OpType::Xfy => (priority - 1, priority),
                    _ => (priority, priority - 1),
                };
                if priority <= max && left_priority <= left_max {
                    self.advance();
                    self.chain += 1;
                    if self.chain > MAX_OPERATOR_CHAIN {
                        return Err(SyntaxError::new(self.offset(),
                            "operator chain limit exceeded"));
                    }
                    let right = self.parse(right_max, depth);
                    self.chain -= 1;
                    // ISO: a bar used as an infix operator denotes `;`.
                    let functor = if is_bar && priority >= 1100 { ";".to_string() } else { name };
                    left = Term::Struct(functor, vec![left, right?]);
                    left_priority = priority;
                    continue;
                }
            }
            if let Some((priority, kind)) = self.ops.postfix(&name) {
                let left_max = if kind == OpType::Yf { priority } else { priority - 1 };
                if priority <= max && left_priority <= left_max {
                    self.advance();
                    left = Term::Struct(name, vec![left]);
                    left_priority = priority;
                    continue;
                }
            }
            break;
        }
        Ok(left)
    }

    /// Reads one clause-level term terminated by an end token.
    fn read_clause(&mut self) -> Result<Term, SyntaxError> {
        self.scope.clear();
        self.order.clear();
        let term = self.parse(1200, 0)?;
        if !self.consume(&Kind::End) {
            let message = if matches!(self.current(), Kind::Eof) {
                "'.' after clause" } else { "operator or '.' after clause" };
            return Err(SyntaxError::new(self.offset(), format!("expected {message}")));
        }
        Ok(term)
    }
}

fn op_names(term: &Term) -> Vec<String> {
    match term {
        Term::Atom(name) if name != "[]" => vec![name.clone()],
        Term::Struct(name, args) if name == "." && args.len() == 2 => {
            let mut names = op_names(&args[0]);
            names.extend(op_names(&args[1]));
            names
        }
        _ => Vec::new(),
    }
}

fn indicators(term: &Term, out: &mut Vec<(String, usize)>) {
    match term {
        Term::Struct(name, args) if (name == "," || name == ".") && args.len() == 2 => {
            indicators(&args[0], out);
            indicators(&args[1], out);
        }
        Term::Struct(name, args) if name == "/" && args.len() == 2 => {
            if let (Term::Atom(n), Term::Integer(a)) = (&args[0], &args[1]) {
                if *a >= 0 { out.push((n.clone(), *a as usize)); }
            }
        }
        Term::Struct(name, args) if name == ":" && args.len() == 2 => indicators(&args[1], out),
        _ => {}
    }
}

/// Applies a directive at read time; returns false when it is retained.
fn apply_directive(directive: &Term, ops: &mut Cow<'_, OpTable>,
    dynamic: &mut HashSet<(String, usize)>, pos: usize) -> Result<bool, SyntaxError>
{
    match directive {
        Term::Struct(name, args) if name == "op" && args.len() == 3 => {
            let (Term::Integer(priority), Term::Atom(kind)) = (&args[0], &args[1]) else {
                return Err(SyntaxError::new(pos, "op/3 needs integer priority and type atom"));
            };
            let kind = OpType::parse(kind)
                .ok_or_else(|| SyntaxError::new(pos, "op/3: invalid operator type"))?;
            if !(0..=1200).contains(priority) {
                return Err(SyntaxError::new(pos, "op/3: priority outside 0..1200"));
            }
            for name in op_names(&args[2]) {
                if name == "," {
                    return Err(SyntaxError::new(pos, "op/3: ',' cannot be redefined"));
                }
                ops.to_mut().set(&name, *priority as u16, kind);
            }
            Ok(true)
        }
        Term::Struct(name, args) if name == "dynamic" && args.len() == 1 => {
            let mut found = Vec::new();
            indicators(&args[0], &mut found);
            dynamic.extend(found);
            Ok(true)
        }
        Term::Struct(name, args) if args.len() == 1 && matches!(name.as_str(),
            "discontiguous" | "multifile" | "module_transparent" | "public"
            | "meta_predicate" | "ensure_loaded" | "use_module" | "table") => Ok(true),
        Term::Struct(name, args) if name == "use_module" && args.len() == 2 => Ok(true),
        Term::Struct(name, args) if name == "module" && args.len() == 2 => {
            // Single-file reading: the module's predicates share one
            // namespace; exported operators are installed as declared.
            let mut list = &args[1];
            while let Term::Struct(cons, cell) = list {
                if cons != "." || cell.len() != 2 { break; }
                if let Term::Struct(op, op_args) = &cell[0] {
                    if op == "op" && op_args.len() == 3 {
                        apply_directive(&cell[0], ops, dynamic, pos)?;
                    }
                }
                list = &cell[1];
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Program-reading options; the default table is used when none is given.
pub fn parse_program(source: &str) -> Result<Program, SyntaxError> {
    parse_program_ops(source, Cow::Borrowed(default_ops()))
}

pub fn parse_program_with(source: &str, ops: OpTable) -> Result<Program, SyntaxError> {
    parse_program_ops(source, Cow::Owned(ops))
}

fn parse_program_ops(source: &str, ops: Cow<'static, OpTable>) -> Result<Program, SyntaxError> {
    let mut parser = Parser { tokens: tokenize(source)?, at: 0, next_var: 0,
        scope: HashMap::new(), order: Vec::new(), ops, chain: 0 };
    let mut dynamic = HashSet::new();
    let mut directives = Vec::new();
    let mut clauses = Vec::new();
    // The table may change after every directive; each clause is read
    // with the operators defined by all earlier clauses.
    while !matches!(parser.current(), Kind::Eof) {
        let pos = parser.offset();
        let term = parser.read_clause()?;
        match term {
            Term::Struct(name, mut args) if name == ":-" && args.len() == 1 => {
                let directive = args.pop().expect("one argument");
                if !apply_directive(&directive, &mut parser.ops, &mut dynamic, pos)? {
                    directives.push(directive);
                }
            }
            Term::Struct(name, mut args) if name == ":-" && args.len() == 2 => {
                let body = args.pop().expect("two arguments");
                let head = args.pop().expect("two arguments");
                check_head(&head, pos)?;
                clauses.push(Clause { head, body: vec![body] });
            }
            Term::Struct(name, args) if name == "-->" && args.len() == 2 => {
                let clause = dcg_transform(&args[0], &args[1], &mut parser.next_var)
                    .map_err(|message| SyntaxError::new(pos, message))?;
                clauses.push(clause);
            }
            head => {
                check_head(&head, pos)?;
                clauses.push(Clause { head, body: Vec::new() });
            }
        }
    }
    Ok(Program { clauses, next_var: parser.next_var, ops: parser.ops, dynamic, directives })
}

fn check_head(head: &Term, pos: usize) -> Result<(), SyntaxError> {
    match head.functor() {
        Some((name, _)) if !matches!(name, "," | ";" | "->" | "|") => Ok(()),
        _ => Err(SyntaxError::new(pos, "clause head must be a callable atom or structure")),
    }
}

pub fn parse_query(source: &str, next_var: usize) -> Result<Query, SyntaxError> {
    parse_query_with(source, next_var, default_ops())
}

pub fn parse_query_with(source: &str, next_var: usize, ops: &OpTable)
    -> Result<Query, SyntaxError>
{
    let mut parser = Parser { tokens: tokenize(source)?, at: 0, next_var,
        scope: HashMap::new(), order: Vec::new(), ops: Cow::Borrowed(ops), chain: 0 };
    let mut goal = parser.parse(1200, 0)?;
    if let Term::Struct(name, args) = &mut goal {
        if name == "?-" && args.len() == 1 { goal = args.pop().expect("one argument"); }
    }
    parser.expect(&Kind::End, "'.' after query")?;
    parser.expect(&Kind::Eof, "end of query")?;
    Ok(Query {
        goals: vec![goal],
        variables: parser.order,
        next_var: parser.next_var,
    })
}

// ---------------------------------------------------------------------------
// DCG translation (standard phrase/3 expansion with explicit list difference).

fn dcg_transform(head: &Term, body: &Term, next: &mut usize) -> Result<Clause, String> {
    let mut fresh = || { let v = *next; *next += 1; Term::Var(v) };
    let s0 = fresh();
    let s = fresh();
    let (nonterminal, pushback) = match head {
        Term::Struct(name, args) if name == "," && args.len() == 2 =>
            (&args[0], Some(&args[1])),
        other => (other, None),
    };
    if nonterminal.functor().is_none() {
        return Err("DCG head must be a callable non-terminal".into());
    }
    let new_head;
    let goal;
    if let Some(list) = pushback {
        let mid = fresh();
        new_head = extend(nonterminal, s0.clone(), s.clone())?;
        let body_goal = dcg_body(body, s0, mid.clone(), next)?;
        let rest = terminals(list, s, mid)?;
        goal = Term::Struct(",".into(), vec![body_goal, rest]);
    } else {
        new_head = extend(nonterminal, s0.clone(), s.clone())?;
        goal = dcg_body(body, s0, s, next)?;
    }
    Ok(Clause { head: new_head, body: vec![goal] })
}

fn extend(term: &Term, s0: Term, s: Term) -> Result<Term, String> {
    match term {
        Term::Atom(name) => Ok(Term::Struct(name.clone(), vec![s0, s])),
        Term::Struct(name, args) => {
            let mut args = args.clone();
            args.push(s0);
            args.push(s);
            Ok(Term::Struct(name.clone(), args))
        }
        _ => Err("DCG non-terminal must be callable".into()),
    }
}

/// `List` as a terminal sequence: S0 = List ++ S.
fn terminals(list: &Term, s0: Term, s: Term) -> Result<Term, String> {
    let mut items = Vec::new();
    let mut cell = list;
    loop {
        match cell {
            Term::Atom(n) if n == "[]" => break,
            Term::Struct(n, args) if n == "." && args.len() == 2 => {
                items.push(args[0].clone());
                cell = &args[1];
            }
            _ => return Err("DCG terminal list must be a proper list".into()),
        }
    }
    Ok(Term::Struct("=".into(), vec![s0, list_from(items, s)]))
}

fn is_list_literal(term: &Term) -> bool {
    match term {
        Term::Atom(n) => n == "[]",
        Term::Struct(n, args) => n == "." && args.len() == 2,
        _ => false,
    }
}

pub(crate) fn dcg_body(body: &Term, s0: Term, s: Term, next: &mut usize) -> Result<Term, String> {
    let call = |args: Vec<Term>| Term::Struct("phrase".into(), args);
    Ok(match body {
        Term::Var(_) => call(vec![body.clone(), s0, s]),
        Term::Struct(name, args) if name == "," && args.len() == 2 => {
            let mid = Term::Var(*next);
            *next += 1;
            let left = dcg_body(&args[0], s0, mid.clone(), next)?;
            let right = dcg_body(&args[1], mid, s, next)?;
            Term::Struct(",".into(), vec![left, right])
        }
        Term::Struct(name, args) if (name == ";" || name == "|") && args.len() == 2 => {
            let left = dcg_body(&args[0], s0.clone(), s.clone(), next)?;
            let right = dcg_body(&args[1], s0, s, next)?;
            Term::Struct(";".into(), vec![left, right])
        }
        Term::Struct(name, args) if name == "->" && args.len() == 2 => {
            let mid = Term::Var(*next);
            *next += 1;
            let cond = dcg_body(&args[0], s0, mid.clone(), next)?;
            let then = dcg_body(&args[1], mid, s, next)?;
            Term::Struct("->".into(), vec![cond, then])
        }
        Term::Struct(name, args) if name == "\\+" && args.len() == 1 => {
            let mid = Term::Var(*next);
            *next += 1;
            let inner = dcg_body(&args[0], s0.clone(), mid, next)?;
            Term::Struct(",".into(), vec![
                Term::Struct("\\+".into(), vec![inner]),
                Term::Struct("=".into(), vec![s0, s]),
            ])
        }
        Term::Atom(name) if name == "!" => Term::Struct(",".into(), vec![
            Term::atom("!"), Term::Struct("=".into(), vec![s0, s])]),
        Term::Struct(name, args) if name == "{}" && args.len() == 1 =>
            Term::Struct(",".into(), vec![args[0].clone(),
                Term::Struct("=".into(), vec![s0, s])]),
        Term::Struct(name, args) if name == "call" && !args.is_empty() => {
            let mut args = args.clone();
            args.push(s0);
            args.push(s);
            Term::Struct("call".into(), args)
        }
        list if is_list_literal(list) => terminals(list, s0, s)?,
        other => extend(other, s0, s)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(term: &str) -> Term {
        parse_query(term, 0).unwrap().goals.remove(0)
    }

    #[test]
    fn parse_ancestor_and_vars() {
        let program = parse_program("parent(ada,noah). ancestor(X,Y):-parent(X,Y).").unwrap();
        assert_eq!(program.clauses.len(), 2);
        let query = parse_query("?- ancestor(ada, Who).", program.next_var).unwrap();
        assert_eq!(query.variables.len(), 1);
        assert_eq!(query.variables[0].0, "Who");
    }

    #[test]
    fn lists_and_quoted_atoms() {
        let program = parse_program("member(X,[X|_]). member(X,[_|T]):-member(X,T).").unwrap();
        assert_eq!(program.clauses.len(), 2);
        let query = parse_query("member(X,['two words',b]).", program.next_var).unwrap();
        assert_eq!(query.variables[0].0, "X");
    }

    #[test]
    fn invalid_input_and_nonfinite_are_errors() {
        assert!(parse_program("value(1.0e309).").is_err());
        assert!(parse_program("bad([a,b).").is_err());
        assert!(parse_program("p('unterminated).").is_err());
        assert!(parse_program("p(99999999999999999999999).").is_err());
        assert!(parse_query("p(a). q(b).", 0).is_err());
    }

    #[test]
    fn variable_scope_and_anonymous_vars() {
        let p = parse_program("p(_,X,_). p(X,X).").unwrap();
        let Term::Struct(_, ref args) = p.clauses[0].head else { panic!() };
        assert_ne!(args[0], args[1]);
        assert_ne!(args[0], args[2]);
        let Term::Struct(_, ref same) = p.clauses[1].head else { panic!() };
        assert_eq!(same[0], same[1]);
    }

    #[test]
    fn block_comments_are_lexical_whitespace_including_nested_and_pldoc() {
        let plain = parse_program("p(a). q(b).").unwrap();
        let commented = parse_program(
            "/* header */p(a)./** <examples> ?- p(a). */\n\
             /* outer /* nested % ignored */ outer */ q(b). /* trailing */"
        ).unwrap();
        assert_eq!(commented, plain);
        let q = parse_query("p(X).", plain.next_var).unwrap();
        let commented_q = parse_query(
            "/* query */p(/* arg */X)/* suffix */.", plain.next_var
        ).unwrap();
        assert_eq!(q, commented_q);
    }

    #[test]
    fn block_delimiters_inside_quoted_atoms_are_not_comments() {
        let p = parse_program("path('/* literal */').").unwrap();
        let Term::Struct(_, args) = &p.clauses[0].head else { panic!() };
        assert_eq!(args[0], Term::Atom("/* literal */".into()));
        let q = parse_query("path('/* literal */').", p.next_var).unwrap();
        assert_eq!(q.goals[0], p.clauses[0].head);
    }

    #[test]
    fn block_comments_reject_unterminated_and_stray_operator() {
        let e = parse_program("p(a). /* unterminated").unwrap_err();
        assert_eq!(e.offset, 6);
        assert_eq!(e.message, "unterminated block comment");
        let e = parse_program("/* outer /* inner */ not closed").unwrap_err();
        assert_eq!(e.offset, 0);
        assert_eq!(e.message, "unterminated block comment");
        // A lone `/` is now an atom (an infix operator name), so the
        // clause lacks its terminating end token.
        let e = parse_program("p(a). /").unwrap_err();
        assert!(e.message.contains("'.' after clause"), "{e}");
    }

    #[test]
    fn float_signed_zero_and_locale_independence() {
        let p = parse_program("p(-0.0). p(5.0e-324).").unwrap();
        let Term::Struct(_, ref a) = p.clauses[0].head else { panic!() };
        assert_eq!(a[0], Term::Float(0x8000_0000_0000_0000));
        let Term::Struct(_, ref b) = p.clauses[1].head else { panic!() };
        assert_eq!(b[0], Term::Float(1));
    }

    #[test]
    fn operator_priorities_and_associativity() {
        let int = Term::Integer;
        let s = |n: &str, a: Vec<Term>| Term::Struct(n.into(), a);
        assert_eq!(read("1+2*3."), s("+", vec![int(1), s("*", vec![int(2), int(3)])]));
        assert_eq!(read("1-2-3."), s("-", vec![s("-", vec![int(1), int(2)]), int(3)]));
        assert_eq!(read("2^3^4."), s("^", vec![int(2), s("^", vec![int(3), int(4)])]));
        assert_eq!(read("X is 3 - 1."), s("is", vec![Term::Var(0),
            s("-", vec![int(3), int(1)])]));
        assert_eq!(read("X = -1."), s("=", vec![Term::Var(0), int(-1)]));
        assert_eq!(read("X = - 1."), s("=", vec![Term::Var(0), s("-", vec![int(1)])]));
        assert_eq!(read("X = a- -1."), s("=", vec![Term::Var(0),
            s("-", vec![Term::atom("a"), int(-1)])]));
        assert!(parse_query("f(a:-b).", 0).is_err(), "argument priority is 999");
        assert_eq!(read("f((a:-b), (c,d))."), s("f", vec![
            s(":-", vec![Term::atom("a"), Term::atom("b")]),
            s(",", vec![Term::atom("c"), Term::atom("d")])]));
        assert_eq!(read("(a :- b, c ; d -> e)."), s(":-", vec![Term::atom("a"),
            s(";", vec![s(",", vec![Term::atom("b"), Term::atom("c")]),
                s("->", vec![Term::atom("d"), Term::atom("e")])])]));
        assert_eq!(read("\\+ a, b."), s(",", vec![s("\\+", vec![Term::atom("a")]),
            Term::atom("b")]));
        assert_eq!(read("X = - ."), s("=", vec![Term::Var(0), Term::atom("-")]));
        assert_eq!(read("X = [-]."), s("=", vec![Term::Var(0),
            s(".", vec![Term::atom("-"), Term::atom("[]")])]));
        assert_eq!(read("X =.. Y."), s("=..", vec![Term::Var(0), Term::Var(1)]));
        assert_eq!(read("- (1)."), s("-", vec![int(1)]));
        assert_eq!(read("-(1)."), s("-", vec![int(1)]));
        assert_eq!(read("f(;, '|', [])."), s("f", vec![Term::atom(";"),
            Term::atom("|"), Term::atom("[]")]));
        assert!(parse_query("1 = 2 = 3.", 0).is_err(), "xfx is non-associative");
    }

    #[test]
    fn numbers_strings_and_escapes() {
        assert_eq!(read("0'a."), Term::Integer(97));
        assert_eq!(read("0' ."), Term::Integer(32));
        assert_eq!(read("0x1F."), Term::Integer(31));
        assert_eq!(read("0b101."), Term::Integer(5));
        assert_eq!(read("0o17."), Term::Integer(15));
        assert_eq!(read("'a\\nb'."), Term::atom("a\nb"));
        assert_eq!(read("'it''s'."), Term::atom("it's"));
        assert_eq!(read("\"ab\"."), list_from(vec![Term::Integer(97), Term::Integer(98)],
            Term::atom("[]")));
        assert_eq!(read("{a,b}."), Term::Struct("{}".into(), vec![Term::Struct(
            ",".into(), vec![Term::atom("a"), Term::atom("b")])]));
        assert!(parse_query("'bad\\q'.", 0).is_err());
    }

    #[test]
    fn directives_ops_dynamic_and_modules() {
        let p = parse_program(
            ":- module(m, [p/1, op(700, xfx, ===>)]).\n\
             :- op(200, xfy, likes).\n\
             :- dynamic counter/1, seen/2.\n\
             :- initialization(main).\n\
             p(X) :- X = (a likes b likes c).\n\
             q(a ===> b).").unwrap();
        assert_eq!(p.clauses.len(), 2);
        assert!(p.dynamic.contains(&("counter".to_string(), 1)));
        assert!(p.dynamic.contains(&("seen".to_string(), 2)));
        assert_eq!(p.directives, vec![Term::Struct("initialization".into(),
            vec![Term::atom("main")])]);
        assert_eq!(p.ops.infix("likes"), Some((200, OpType::Xfy)));
        assert!(parse_program(":- op(700, xfx, ===>). bad :- (a ===> b ===> c).").is_err());
    }

    #[test]
    fn dcg_translation_threads_list_differences() {
        let p = parse_program("greeting --> [hello], name. name --> [world]. \
            digits([D|T]) --> digit(D), !, digits(T). digits([]) --> [].").unwrap();
        assert_eq!(p.clauses.len(), 4);
        assert_eq!(p.clauses[0].head.functor(), Some(("greeting", 2)));
        assert_eq!(p.clauses[2].head.functor(), Some(("digits", 3)));
    }

    #[test]
    fn long_conjunctions_are_not_nesting_errors() {
        let goals: Vec<String> = (0..1000).map(|i| format!("g{i}")).collect();
        let source = format!("p :- {}.", goals.join(", "));
        assert!(parse_program(&source).is_ok());
    }
}
