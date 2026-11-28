// SPDX-License-Identifier: LGPL-3.0-or-later OR GPL-2.0-or-later
//! Deterministic Rust builtins: arithmetic, standard order, type tests,
//! term construction/inspection, atoms and character codes, sorting and
//! an operator-aware term writer. Errors are ISO-shaped `error/2` balls.
use crate::engine::{root, unify, BindingStore};
use crate::syntax::{OpTable, OpType, Term};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::Write;

/// Result of a builtin: success, failure, or an ordered set of goals,
/// each tried as one alternative (used by non-deterministic builtins).
pub(crate) enum Outcome {
    True,
    False,
    Alternatives(Vec<Term>),
}

pub(crate) type BuiltinResult = Result<Outcome, Term>;

pub(crate) struct Ctx<'a> {
    pub bindings: &'a mut BindingStore,
    pub next_var: &'a mut usize,
    pub ops: &'a OpTable,
}

impl Ctx<'_> {
    fn fresh(&mut self) -> Term {
        let v = *self.next_var;
        *self.next_var += 1;
        Term::Var(v)
    }
    fn deref(&self, t: &Term) -> Term { root(t, self.bindings) }
    fn unify(&mut self, a: &Term, b: &Term) -> Outcome {
        let mark = self.bindings.mark();
        if unify(a, b, self.bindings, 0) {
            Outcome::True
        } else {
            self.bindings.undo_to(mark);
            Outcome::False
        }
    }
    fn error(&mut self, formal: Term) -> Term {
        let context = self.fresh();
        Term::Struct("error".into(), vec![formal, context])
    }
    fn instantiation(&mut self) -> Term { self.error(Term::atom("instantiation_error")) }
    fn type_error(&mut self, kind: &str, culprit: Term) -> Term {
        let culprit = resolve(&culprit, self.bindings);
        self.error(Term::Struct("type_error".into(), vec![Term::atom(kind), culprit]))
    }
    fn domain_error(&mut self, kind: &str, culprit: Term) -> Term {
        let culprit = resolve(&culprit, self.bindings);
        self.error(Term::Struct("domain_error".into(), vec![Term::atom(kind), culprit]))
    }
    fn evaluation_error(&mut self, kind: &str) -> Term {
        self.error(Term::Struct("evaluation_error".into(), vec![Term::atom(kind)]))
    }
    fn representation_error(&mut self, kind: &str) -> Term {
        self.error(Term::Struct("representation_error".into(), vec![Term::atom(kind)]))
    }
    fn text(&mut self, t: &Term) -> Result<String, Term> {
        match self.deref(t) {
            Term::Var(_) => Err(self.instantiation()),
            Term::Atom(a) => Ok(a),
            Term::Integer(n) => Ok(n.to_string()),
            Term::Float(bits) => Ok(format_float(f64::from_bits(bits))),
            other => Err(self.type_error("atomic", other)),
        }
    }
    fn integer(&mut self, t: &Term) -> Result<i64, Term> {
        match self.deref(t) {
            Term::Var(_) => Err(self.instantiation()),
            Term::Integer(n) => Ok(n),
            other => Err(self.type_error("integer", other)),
        }
    }
    /// A proper list of elements, or an error for partial/improper lists.
    fn list(&mut self, t: &Term) -> Result<Vec<Term>, Term> {
        let mut items = Vec::new();
        let mut cell = self.deref(t);
        loop {
            match cell {
                Term::Atom(ref n) if n == "[]" => return Ok(items),
                Term::Struct(ref n, ref args) if n == "." && args.len() == 2 => {
                    items.push(args[0].clone());
                    cell = self.deref(&args[1]);
                }
                Term::Var(_) => return Err(self.instantiation()),
                _ => return Err(self.type_error("list", t.clone())),
            }
        }
    }
}

pub(crate) fn make_list(items: Vec<Term>, tail: Term) -> Term {
    items.into_iter().rev().fold(tail, |tail, item|
        Term::Struct(".".into(), vec![item, tail]))
}

/// Fully dereferences a term (no bound variables remain).
pub(crate) fn resolve(term: &Term, bindings: &BindingStore) -> Term {
    match root(term, bindings) {
        Term::Struct(name, args) if name == "." && args.len() == 2 => {
            // Iterate along list spines to avoid deep recursion.
            let mut items = Vec::new();
            let mut cell = Term::Struct(name, args);
            loop {
                match cell {
                    Term::Struct(ref n, ref a) if n == "." && a.len() == 2 => {
                        items.push(resolve(&a[0], bindings));
                        cell = root(&a[1], bindings);
                    }
                    tail => return make_list(items, resolve(&tail, bindings)),
                }
            }
        }
        Term::Struct(name, args) =>
            Term::Struct(name, args.iter().map(|a| resolve(a, bindings)).collect()),
        other => other,
    }
}

/// Renames every variable of an already resolved term to a fresh one.
pub(crate) fn rename(term: &Term, map: &mut HashMap<usize, usize>, next: &mut usize) -> Term {
    match term {
        Term::Var(v) => Term::Var(*map.entry(*v).or_insert_with(|| {
            let id = *next;
            *next += 1;
            id
        })),
        Term::Struct(name, args) =>
            Term::Struct(name.clone(), args.iter().map(|a| rename(a, map, next)).collect()),
        other => other.clone(),
    }
}

pub(crate) fn copy_resolved(term: &Term, bindings: &BindingStore, next: &mut usize) -> Term {
    rename(&resolve(term, bindings), &mut HashMap::new(), next)
}

pub(crate) fn variables(term: &Term, bindings: &BindingStore, out: &mut Vec<usize>) {
    match root(term, bindings) {
        Term::Var(v) => if !out.contains(&v) { out.push(v) },
        Term::Struct(_, args) => for a in &args { variables(a, bindings, out) },
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Standard order of terms: Var < Number < Atom < Compound.

fn type_rank(t: &Term) -> u8 {
    match t {
        Term::Var(_) => 0,
        Term::Float(_) | Term::Integer(_) => 1,
        Term::Atom(_) => 3,
        Term::Struct(..) => 4,
    }
}

fn compare_numbers(a: &Term, b: &Term) -> Ordering {
    match (a, b) {
        (Term::Integer(x), Term::Integer(y)) => x.cmp(y),
        (Term::Float(x), Term::Float(y)) =>
            f64::from_bits(*x).total_cmp(&f64::from_bits(*y)),
        (Term::Integer(x), Term::Float(y)) => match num_cmp(Num::I(*x), Num::F(f64::from_bits(*y))) {
            Ordering::Equal => Ordering::Greater, // Float precedes Int when equal
            other => other,
        },
        (Term::Float(x), Term::Integer(y)) => match num_cmp(Num::F(f64::from_bits(*x)), Num::I(*y)) {
            Ordering::Equal => Ordering::Less,
            other => other,
        },
        _ => Ordering::Equal,
    }
}

pub(crate) fn compare(a: &Term, b: &Term, bindings: &BindingStore) -> Ordering {
    let a = root(a, bindings);
    let b = root(b, bindings);
    let (ra, rb) = (type_rank(&a), type_rank(&b));
    if ra != rb { return ra.cmp(&rb); }
    match (&a, &b) {
        (Term::Var(x), Term::Var(y)) => x.cmp(y),
        (Term::Atom(x), Term::Atom(y)) => x.cmp(y),
        (Term::Struct(fa, aa), Term::Struct(fb, ab)) => aa.len().cmp(&ab.len())
            .then_with(|| fa.cmp(fb))
            .then_with(|| {
                for (x, y) in aa.iter().zip(ab.iter()) {
                    let order = compare(x, y, bindings);
                    if order != Ordering::Equal { return order; }
                }
                Ordering::Equal
            }),
        _ => compare_numbers(&a, &b),
    }
}

/// Structural equivalence up to a consistent renaming of variables.
pub(crate) fn variant(a: &Term, b: &Term, bindings: &BindingStore) -> bool {
    fn walk(a: &Term, b: &Term, bindings: &BindingStore,
        left: &mut HashMap<usize, usize>, right: &mut HashMap<usize, usize>) -> bool {
        match (root(a, bindings), root(b, bindings)) {
            (Term::Var(x), Term::Var(y)) => {
                *left.entry(x).or_insert(y) == y && *right.entry(y).or_insert(x) == x
            }
            (Term::Struct(fa, aa), Term::Struct(fb, ab)) => fa == fb && aa.len() == ab.len()
                && aa.iter().zip(ab.iter()).all(|(x, y)| walk(x, y, bindings, left, right)),
            (x, y) => !matches!(x, Term::Var(_)) && !matches!(y, Term::Var(_))
                && compare(&x, &y, bindings) == Ordering::Equal,
        }
    }
    walk(a, b, bindings, &mut HashMap::new(), &mut HashMap::new())
}

// ---------------------------------------------------------------------------
// Arithmetic over i64 (checked, no bignums) and finite IEEE-754 binary64.

#[derive(Clone, Copy, Debug)]
pub(crate) enum Num { I(i64), F(f64) }

impl Num {
    fn to_f64(self) -> f64 { match self { Num::I(i) => i as f64, Num::F(f) => f } }
    fn to_term(self) -> Term {
        match self { Num::I(i) => Term::Integer(i), Num::F(f) => Term::Float(f.to_bits()) }
    }
}

fn num_cmp(a: Num, b: Num) -> Ordering {
    match (a, b) {
        (Num::I(x), Num::I(y)) => x.cmp(&y),
        (Num::F(x), Num::F(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        (Num::I(x), Num::F(y)) => int_float_cmp(x, y),
        (Num::F(x), Num::I(y)) => int_float_cmp(y, x).reverse(),
    }
}

/// 2^63, the first float above i64::MAX (exactly representable).
const TWO_POW_63: f64 = 9_223_372_036_854_775_808_u64 as f64;

/// Exact comparison of an integer with a float (no lossy conversion).
fn int_float_cmp(i: i64, f: f64) -> Ordering {
    if f.is_nan() { return Ordering::Equal; }
    if f >= TWO_POW_63 { return Ordering::Less; }
    if f < -TWO_POW_63 { return Ordering::Greater; }
    let truncated = f.trunc();
    match i.cmp(&(truncated as i64)) {
        Ordering::Equal => 0.0f64.partial_cmp(&(f - truncated)).unwrap_or(Ordering::Equal),
        other => other,
    }
}

fn float_result(ctx: &mut Ctx, value: f64) -> Result<Num, Term> {
    if value.is_nan() { Err(ctx.evaluation_error("undefined")) }
    else if value.is_infinite() { Err(ctx.evaluation_error("float_overflow")) }
    else { Ok(Num::F(value)) }
}

fn to_integer(ctx: &mut Ctx, value: f64) -> Result<Num, Term> {
    if value.is_finite() && (-TWO_POW_63..TWO_POW_63).contains(&value) {
        Ok(Num::I(value as i64))
    } else {
        Err(ctx.evaluation_error("int_overflow"))
    }
}

fn overflow(ctx: &mut Ctx) -> Term { ctx.evaluation_error("int_overflow") }

fn need_int(ctx: &mut Ctx, n: Num) -> Result<i64, Term> {
    match n {
        Num::I(i) => Ok(i),
        Num::F(f) => Err(ctx.type_error("integer", Term::Float(f.to_bits()))),
    }
}

pub(crate) fn eval(ctx: &mut Ctx, term: &Term) -> Result<Num, Term> {
    let value = ctx.deref(term);
    match value {
        Term::Integer(i) => Ok(Num::I(i)),
        Term::Float(bits) => Ok(Num::F(f64::from_bits(bits))),
        Term::Var(_) => Err(ctx.instantiation()),
        Term::Atom(name) => match name.as_str() {
            "pi" => Ok(Num::F(std::f64::consts::PI)),
            "e" => Ok(Num::F(std::f64::consts::E)),
            "inf" | "infinite" => Ok(Num::F(f64::INFINITY)),
            "nan" => Ok(Num::F(f64::NAN)),
            "epsilon" => Ok(Num::F(f64::EPSILON)),
            "max_tagged_integer" => Ok(Num::I((1 << 60) - 1)),
            "min_tagged_integer" => Ok(Num::I(-(1 << 60))),
            "random" => Ok(Num::I(0)),
            "[]" => Err(ctx.type_error("evaluable", Term::Atom(name))),
            _ => Err(ctx.type_error("evaluable",
                Term::Struct("/".into(), vec![Term::Atom(name), Term::Integer(0)]))),
        },
        Term::Struct(name, args) if name == "." && args.len() == 2
            && matches!(ctx.deref(&args[1]), Term::Atom(ref n) if n == "[]") =>
            eval(ctx, &args[0]),
        Term::Struct(name, args) if args.len() == 1 => {
            let x = eval(ctx, &args[0])?;
            unary(ctx, &name, x)
        }
        Term::Struct(name, args) if args.len() == 2 => {
            let x = eval(ctx, &args[0])?;
            let y = eval(ctx, &args[1])?;
            binary(ctx, &name, x, y)
        }
        Term::Struct(name, args) => Err(ctx.type_error("evaluable",
            Term::Struct("/".into(), vec![Term::Atom(name), Term::Integer(args.len() as i64)]))),
    }
}

fn unary(ctx: &mut Ctx, name: &str, x: Num) -> Result<Num, Term> {
    use Num::{F, I};
    Ok(match (name, x) {
        ("-", I(i)) => I(i.checked_neg().ok_or_else(|| overflow(ctx))?),
        ("-", F(f)) => F(-f),
        ("+", n) => n,
        ("abs", I(i)) => I(i.checked_abs().ok_or_else(|| overflow(ctx))?),
        ("abs", F(f)) => F(f.abs()),
        ("sign", I(i)) => I(i.signum()),
        ("sign", F(f)) => F(if f == 0.0 { 0.0 } else { f.signum() }),
        ("min" | "max", _) => unreachable!(),
        ("\\", n) => I(!need_int(ctx, n)?),
        ("msb", n) => {
            let i = need_int(ctx, n)?;
            if i <= 0 { return Err(ctx.type_error("not_less_than_one", Term::Integer(i))); }
            I(63 - i.leading_zeros() as i64)
        }
        ("succ", n) => I(need_int(ctx, n)?.checked_add(1).ok_or_else(|| overflow(ctx))?),
        ("float", n) => F(n.to_f64()),
        ("integer", I(i)) => I(i),
        ("integer", F(f)) => to_integer(ctx, f.round())?,
        ("float_integer_part", n) => F(n.to_f64().trunc()),
        ("float_fractional_part", n) => F(n.to_f64().fract()),
        ("truncate", I(i)) | ("round", I(i)) | ("ceiling", I(i)) | ("floor", I(i)) => I(i),
        ("truncate", F(f)) => to_integer(ctx, f.trunc())?,
        ("round", F(f)) => to_integer(ctx, f.round())?,
        ("ceiling", F(f)) => to_integer(ctx, f.ceil())?,
        ("floor", F(f)) => to_integer(ctx, f.floor())?,
        ("sqrt", n) => {
            let v = n.to_f64();
            if v < 0.0 { return Err(ctx.evaluation_error("undefined")); }
            F(v.sqrt())
        }
        ("log", n) => {
            let v = n.to_f64();
            if v <= 0.0 { return Err(ctx.evaluation_error("undefined")); }
            F(v.ln())
        }
        ("log2", n) => {
            let v = n.to_f64();
            if v <= 0.0 { return Err(ctx.evaluation_error("undefined")); }
            F(v.log2())
        }
        ("exp", n) => float_result(ctx, n.to_f64().exp())?,
        ("sin", n) => F(n.to_f64().sin()),
        ("cos", n) => F(n.to_f64().cos()),
        ("tan", n) => float_result(ctx, n.to_f64().tan())?,
        ("asin", n) => float_result(ctx, n.to_f64().asin())?,
        ("acos", n) => float_result(ctx, n.to_f64().acos())?,
        ("atan", n) => F(n.to_f64().atan()),
        ("sinh", n) => float_result(ctx, n.to_f64().sinh())?,
        ("cosh", n) => float_result(ctx, n.to_f64().cosh())?,
        ("tanh", n) => F(n.to_f64().tanh()),
        _ => return Err(ctx.type_error("evaluable",
            Term::Struct("/".into(), vec![Term::atom(name), Term::Integer(1)]))),
    })
}

fn int_pow(ctx: &mut Ctx, base: i64, exp: i64) -> Result<Num, Term> {
    if exp < 0 {
        return match base {
            1 => Ok(Num::I(1)),
            -1 => Ok(Num::I(if exp % 2 == 0 { 1 } else { -1 })),
            0 => Err(ctx.evaluation_error("zero_divisor")),
            _ => Err(ctx.type_error("float", Term::Integer(base))),
        };
    }
    let exp = u32::try_from(exp).map_err(|_| overflow(ctx))?;
    base.checked_pow(exp).map(Num::I).ok_or_else(|| overflow(ctx))
}

fn binary(ctx: &mut Ctx, name: &str, x: Num, y: Num) -> Result<Num, Term> {
    use Num::{F, I};
    let float_op = |ctx: &mut Ctx, f: fn(f64, f64) -> f64| float_result(ctx, f(x.to_f64(), y.to_f64()));
    match name {
        "+" => match (x, y) {
            (I(a), I(b)) => a.checked_add(b).map(I).ok_or_else(|| overflow(ctx)),
            _ => float_op(ctx, |a, b| a + b),
        },
        "-" => match (x, y) {
            (I(a), I(b)) => a.checked_sub(b).map(I).ok_or_else(|| overflow(ctx)),
            _ => float_op(ctx, |a, b| a - b),
        },
        "*" => match (x, y) {
            (I(a), I(b)) => a.checked_mul(b).map(I).ok_or_else(|| overflow(ctx)),
            _ => float_op(ctx, |a, b| a * b),
        },
        "/" => match (x, y) {
            (_, I(0)) => Err(ctx.evaluation_error("zero_divisor")),
            (I(a), I(b)) => match a.checked_rem(b) {
                Some(0) => a.checked_div(b).map(I).ok_or_else(|| overflow(ctx)),
                Some(_) => float_result(ctx, a as f64 / b as f64),
                None => Err(overflow(ctx)),
            },
            (_, F(_)) if y.to_f64() == 0.0 => Err(ctx.evaluation_error("zero_divisor")),
            _ => float_op(ctx, |a, b| a / b),
        },
        "//" | "mod" | "rem" | "div" | "gcd" | ">>" | "<<" | "/\\" | "\\/" | "xor" => {
            let a = need_int(ctx, x)?;
            let b = need_int(ctx, y)?;
            let zero = matches!(name, "//" | "mod" | "rem" | "div") && b == 0;
            if zero { return Err(ctx.evaluation_error("zero_divisor")); }
            let value = match name {
                "//" => a.checked_div(b),
                "rem" => a.checked_rem(b),
                "mod" => a.checked_rem(b).map(|r| if r != 0 && (r < 0) != (b < 0) { r + b } else { r }),
                "div" => a.checked_div(b).map(|q| if (a % b != 0) && ((a < 0) != (b < 0)) { q - 1 } else { q }),
                "gcd" => {
                    let (mut p, mut q) = (a.unsigned_abs(), b.unsigned_abs());
                    while q != 0 { let r = p % q; p = q; q = r; }
                    i64::try_from(p).ok()
                }
                ">>" => Some(if b >= 64 { if a < 0 { -1 } else { 0 } }
                    else if b < 0 { return binary(ctx, "<<", x, I(-b)); } else { a >> b }),
                "<<" => {
                    if b < 0 { return binary(ctx, ">>", x, I(-b)); }
                    if b >= 64 { if a == 0 { Some(0) } else { None } } else {
                        let shifted = a << b;
                        (shifted >> b == a).then_some(shifted)
                    }
                }
                "/\\" => Some(a & b),
                "\\/" => Some(a | b),
                _ => Some(a ^ b),
            };
            value.map(I).ok_or_else(|| overflow(ctx))
        }
        // As SWI-Prolog: on a numeric tie between mixed types, the float.
        "min" | "max" => Ok(match (num_cmp(x, y), name) {
            (Ordering::Equal, _) => if matches!(y, F(_)) { y } else { x },
            (Ordering::Less, "min") | (Ordering::Greater, "max") => x,
            _ => y,
        }),
        "**" => match (x, y) {
            (I(a), I(b)) if b >= 0 => int_pow(ctx, a, b),
            _ => float_op(ctx, f64::powf),
        },
        "^" => match (x, y) {
            (I(a), I(b)) => int_pow(ctx, a, b),
            _ => float_op(ctx, f64::powf),
        },
        "atan2" | "atan" => float_op(ctx, f64::atan2),
        "copysign" => float_op(ctx, f64::copysign),
        "log" => {
            let (base, v) = (x.to_f64(), y.to_f64());
            if base <= 0.0 || v <= 0.0 { return Err(ctx.evaluation_error("undefined")); }
            float_result(ctx, v.ln() / base.ln())
        }
        "truncate" => Err(ctx.type_error("evaluable", Term::atom("truncate/2"))),
        _ => Err(ctx.type_error("evaluable",
            Term::Struct("/".into(), vec![Term::atom(name), Term::Integer(2)]))),
    }
}

// ---------------------------------------------------------------------------
// Term writer (writeq/print style for answers, unquoted for write/1).

fn is_symbol_char(c: char) -> bool { "+-*/\\^<>=~:.?@#&$".contains(c) }
fn is_solo(name: &str) -> bool { matches!(name, "[]" | "!" | ";" | "{}") }

pub(crate) fn atom_needs_quotes(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else { return true };
    if is_solo(name) { return false; }
    if first.is_ascii_lowercase() {
        return !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    }
    if name.chars().all(is_symbol_char) {
        return name.starts_with("/*") || name == ".";
    }
    true
}

pub(crate) fn quote_atom(name: &str) -> String {
    if !atom_needs_quotes(name) { return name.to_string(); }
    let mut out = String::from("'");
    for c in name.chars() {
        match c {
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// Shortest round-trip float text, as SWI-Prolog writes it: positional
/// for decimal exponents in [-4, 15), otherwise `<mantissa>e<exp>` with
/// an explicit `+` on positive exponents (`1.0e+20`, `1.5e-7`).
pub(crate) fn format_float(f: f64) -> String {
    if f.is_infinite() { return if f > 0.0 { "inf".into() } else { "-inf".into() }; }
    if f.is_nan() { return "nan".into(); }
    let scientific = format!("{f:e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("LowerExp has an exponent");
    let exponent: i32 = exponent.parse().expect("integer exponent");
    if f != 0.0 && !(-4..15).contains(&exponent) {
        let mantissa = if mantissa.contains('.') { mantissa.to_string() } else { format!("{mantissa}.0") };
        let sign = if exponent > 0 { "+" } else { "" };
        return format!("{mantissa}e{sign}{exponent}");
    }
    let mut text = f.to_string();
    if !text.contains('.') {
        text.push_str(".0");
    }
    text
}

pub(crate) struct Writer<'a> {
    pub bindings: &'a BindingStore,
    pub ops: &'a OpTable,
    pub quoted: bool,
    pub ignore_ops: bool,
}

const MAX_WRITE_DEPTH: usize = 10_000;

impl Writer<'_> {
    fn atom(&self, name: &str) -> String {
        if self.quoted { quote_atom(name) } else { name.to_string() }
    }

    pub(crate) fn write(&self, term: &Term, max: u16) -> String {
        // A bare atom is never bracketed at the top (SWI: `X = <`); the
        // bracketing rule applies to operator atoms used as operands.
        if let Term::Atom(name) = root(term, self.bindings) {
            return self.atom(&name);
        }
        let mut out = String::new();
        self.emit(term, max, 0, &mut out);
        out
    }

    fn emit(&self, term: &Term, max: u16, depth: usize, out: &mut String) {
        if depth > MAX_WRITE_DEPTH {
            out.push_str("...");
            return;
        }
        match root(term, self.bindings) {
            Term::Var(id) => out.push_str(&format!("_G{id}")),
            Term::Integer(n) => out.push_str(&n.to_string()),
            Term::Float(bits) => out.push_str(&format_float(f64::from_bits(bits))),
            Term::Atom(name) => {
                let text = self.atom(&name);
                let is_op = max < 999 && !self.ignore_ops
                    && self.ops.prefix(&name).or(self.ops.infix(&name))
                        .is_some_and(|(p, _)| p > max);
                if is_op {
                    out.push('(');
                    out.push_str(&text);
                    out.push(')');
                } else {
                    out.push_str(&text);
                }
            }
            Term::Struct(name, args) if name == "." && args.len() == 2 => {
                out.push('[');
                self.emit(&args[0], 999, depth + 1, out);
                let mut tail = root(&args[1], self.bindings);
                loop {
                    match tail {
                        Term::Struct(ref n, ref a) if n == "." && a.len() == 2 => {
                            out.push(',');
                            self.emit(&a[0], 999, depth + 1, out);
                            tail = root(&a[1], self.bindings);
                        }
                        Term::Atom(ref n) if n == "[]" => break,
                        other => {
                            out.push('|');
                            self.emit(&other, 999, depth + 1, out);
                            break;
                        }
                    }
                }
                out.push(']');
            }
            Term::Struct(name, args) if name == "{}" && args.len() == 1 && !self.ignore_ops => {
                out.push('{');
                self.emit(&args[0], 1200, depth + 1, out);
                out.push('}');
            }
            Term::Struct(name, args) => {
                if !self.ignore_ops {
                    if args.len() == 2 {
                        if let Some((p, kind)) = self.ops.infix(&name) {
                            let (lp, rp) = match kind {
                                OpType::Xfx => (p - 1, p - 1),
                                OpType::Xfy => (p - 1, p),
                                _ => (p, p - 1),
                            };
                            let left = self.write_at(&args[0], lp, depth);
                            let right = self.write_at(&args[1], rp, depth);
                            let mut text = left;
                            if name == "," {
                                text.push(',');
                            } else if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                                text.push(' ');
                                text.push_str(&self.atom(&name));
                                text.push(' ');
                            } else {
                                let op = self.atom(&name);
                                if text.ends_with(is_symbol_char) { text.push(' '); }
                                text.push_str(&op);
                                if right.starts_with(is_symbol_char)
                                    || (op.ends_with(|c: char| c.is_alphanumeric()) &&
                                        right.starts_with(|c: char| c.is_alphanumeric())) {
                                    text.push(' ');
                                }
                            }
                            text.push_str(&right);
                            return self.bracket(text, p > max, out);
                        }
                    }
                    if args.len() == 1 {
                        if let Some((p, kind)) = self.ops.prefix(&name) {
                            {
                                let ap = if kind == OpType::Fy { p } else { p - 1 };
                                let arg = self.write_at(&args[0], ap, depth);
                                let op = self.atom(&name);
                                let numeric = matches!(root(&args[0], self.bindings),
                                    Term::Integer(_) | Term::Float(_));
                                let space = name.chars().all(|c| c.is_alphanumeric() || c == '_')
                                    || arg.starts_with(is_symbol_char) || arg.starts_with('(')
                                    || ((name == "-" || name == "+") && numeric)
                                    || (op.ends_with(|c: char| c.is_alphanumeric())
                                        && arg.starts_with(|c: char| c.is_alphanumeric()));
                                let text = format!("{op}{}{arg}", if space { " " } else { "" });
                                return self.bracket(text, p > max, out);
                            }
                        }
                        if let Some((p, kind)) = self.ops.postfix(&name) {
                            let ap = if kind == OpType::Yf { p } else { p - 1 };
                            let text = format!("{}{}", self.write_at(&args[0], ap, depth),
                                self.atom(&name));
                            return self.bracket(text, p > max, out);
                        }
                    }
                }
                out.push_str(&self.atom(&name));
                out.push('(');
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 { out.push(','); }
                    self.emit(arg, 999, depth + 1, out);
                }
                out.push(')');
            }
        }
    }

    fn write_at(&self, term: &Term, max: u16, depth: usize) -> String {
        let mut s = String::new();
        self.emit(term, max, depth + 1, &mut s);
        s
    }

    fn bracket(&self, text: String, wrap: bool, out: &mut String) {
        if wrap {
            out.push('(');
            out.push_str(&text);
            out.push(')');
        } else {
            out.push_str(&text);
        }
    }
}

/// Upper bound for caller-controlled output repetition (tab/1, ~Nc, ~Nn).
const MAX_REPEAT: usize = 1 << 20;

pub(crate) fn emit_output(text: &str) {
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    let _ = lock.write_all(text.as_bytes());
}

fn format_directives(ctx: &mut Ctx, format: &str, args: Vec<Term>) -> Result<String, Term> {
    let mut out = String::new();
    let mut args = args.into_iter();
    let mut chars = format.chars().peekable();
    let mut next_arg = |ctx: &mut Ctx| args.next().ok_or_else(||
        ctx.error(Term::Struct("format".into(), vec![Term::atom("not enough arguments")])));
    while let Some(c) = chars.next() {
        if c != '~' { out.push(c); continue; }
        let mut numeric = String::new();
        while let Some(d) = chars.peek().copied().filter(char::is_ascii_digit) {
            numeric.push(d);
            chars.next();
        }
        let count: Option<usize> = numeric.parse().ok();
        if count.is_some_and(|c| c > MAX_REPEAT) {
            return Err(ctx.representation_error("format_column_count"));
        }
        let Some(directive) = chars.next() else {
            return Err(ctx.error(Term::Struct("format".into(), vec![Term::atom("truncated directive")])));
        };
        match directive {
            '~' => out.push('~'),
            'n' => for _ in 0..count.unwrap_or(1) { out.push('\n') },
            'w' | 'p' | 'q' | 'a' => {
                let arg = next_arg(ctx)?;
                let writer = Writer { bindings: ctx.bindings, ops: ctx.ops,
                    quoted: directive == 'q', ignore_ops: false };
                out.push_str(&writer.write(&arg, 1200));
            }
            'd' => {
                let arg = next_arg(ctx)?;
                let n = ctx.integer(&arg)?;
                match count {
                    Some(places) if places > 0 => {
                        let digits = n.unsigned_abs().to_string();
                        let padded = format!("{digits:0>width$}", width = places + 1);
                        let (int, frac) = padded.split_at(padded.len() - places);
                        if n < 0 { out.push('-'); }
                        out.push_str(int);
                        out.push('.');
                        out.push_str(frac);
                    }
                    _ => out.push_str(&n.to_string()),
                }
            }
            'f' | 'e' | 'g' => {
                let arg = next_arg(ctx)?;
                let v = eval(ctx, &arg)?.to_f64();
                let places = count.unwrap_or(6);
                out.push_str(&match directive {
                    'f' => format!("{v:.places$}"),
                    'e' => {
                        // C printf style: signed exponent, at least two digits.
                        let text = format!("{v:.places$e}");
                        let (mantissa, exponent) = text.split_once('e').expect("LowerExp");
                        let exponent: i32 = exponent.parse().expect("exponent");
                        let sign = if exponent < 0 { '-' } else { '+' };
                        format!("{mantissa}e{sign}{:02}", exponent.abs())
                    }
                    _ => format!("{v}"),
                });
            }
            's' => {
                let arg = next_arg(ctx)?;
                for code in ctx.list(&arg)? {
                    let code = ctx.integer(&code)?;
                    out.push(char::from_u32(code as u32).unwrap_or('?'));
                }
            }
            'c' => {
                let arg = next_arg(ctx)?;
                let code = ctx.integer(&arg)?;
                let ch = char::from_u32(code as u32).unwrap_or('?');
                for _ in 0..count.unwrap_or(1) { out.push(ch); }
            }
            'i' => { next_arg(ctx)?; }
            't' | '|' | '+' => {} // column alignment is not implemented: ignored
            other => return Err(ctx.error(Term::Struct("format".into(),
                vec![Term::Atom(format!("unsupported directive ~{other}"))]))),
        }
    }
    Ok(out)
}

/// A character from a code. Codes 0 and 1 are not representable: the
/// reader never produces them and U+0001 names engine-internal goals.
fn code_char(ctx: &mut Ctx, code: i64) -> Result<char, Term> {
    u32::try_from(code).ok().filter(|&c| c > 1).and_then(char::from_u32)
        .ok_or_else(|| ctx.representation_error("character_code"))
}

fn chars_of(ctx: &mut Ctx, t: &Term, codes: bool) -> Result<String, Term> {
    let mut s = String::new();
    for item in ctx.list(t)? {
        match ctx.deref(&item) {
            Term::Integer(c) if codes => s.push(code_char(ctx, c)?),
            Term::Atom(a) if !codes && a.chars().count() == 1 => s.push_str(&a),
            Term::Var(_) => return Err(ctx.instantiation()),
            other => return Err(ctx.type_error(if codes { "integer" } else { "character" }, other)),
        }
    }
    Ok(s)
}

fn text_list(text: &str, codes: bool) -> Term {
    make_list(text.chars().map(|c| if codes { Term::Integer(c as i64) }
        else { Term::Atom(c.to_string()) }).collect(), Term::atom("[]"))
}

/// Parses number syntax (optionally signed) for number_codes/atom_number.
fn parse_number(text: &str) -> Option<Term> {
    let trimmed = text.trim_start();
    let (negative, body) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    if !body.starts_with(|c: char| c.is_ascii_digit()) { return None; }
    let query = format!("{body} .");
    let parsed = crate::syntax::parse_query(&query, 0).ok()?;
    match parsed.goals.first()? {
        Term::Integer(n) => Some(Term::Integer(if negative { n.checked_neg()? } else { *n })),
        Term::Float(bits) => {
            let f = f64::from_bits(*bits);
            Some(Term::Float((if negative { -f } else { f }).to_bits()))
        }
        _ => None,
    }
}

/// Stable sort by standard order of the whole term (key 0) or argument
/// `key`; `@<` and `@>` also drop elements whose keys compare equal.
fn sorted(ctx: &mut Ctx, list: &Term, key: usize, order: &str) -> Result<Term, Term> {
    let items = ctx.list(list)?;
    let mut keyed = Vec::with_capacity(items.len());
    for item in items {
        let k = if key == 0 { item.clone() } else {
            match ctx.deref(&item) {
                Term::Struct(_, args) if args.len() >= key => args[key - 1].clone(),
                Term::Var(_) => return Err(ctx.instantiation()),
                other => return Err(ctx.type_error("compound", other)),
            }
        };
        keyed.push((k, item));
    }
    let bindings = &*ctx.bindings;
    keyed.sort_by(|a, b| {
        let o = compare(&a.0, &b.0, bindings);
        if order.starts_with("@>") { o.reverse() } else { o }
    });
    if order == "@<" || order == "@>" {
        keyed.dedup_by(|b, a| compare(&a.0, &b.0, bindings) == Ordering::Equal);
    }
    Ok(make_list(keyed.into_iter().map(|(_, item)| item).collect(), Term::atom("[]")))
}

fn is_callable(t: &Term) -> bool { matches!(t, Term::Atom(_) | Term::Struct(..)) }

/// Dispatches a deterministic builtin; None when `name/arity` is not one.
pub(crate) fn call_builtin(ctx: &mut Ctx, name: &str, args: &[Term]) -> Option<BuiltinResult> {
    let r = |b: bool| Ok(if b { Outcome::True } else { Outcome::False });
    Some(match (name, args.len()) {
        ("var", 1) => r(matches!(ctx.deref(&args[0]), Term::Var(_))),
        ("nonvar", 1) => r(!matches!(ctx.deref(&args[0]), Term::Var(_))),
        ("atom", 1) => r(matches!(ctx.deref(&args[0]), Term::Atom(_))),
        ("number", 1) => r(matches!(ctx.deref(&args[0]), Term::Integer(_) | Term::Float(_))),
        ("integer", 1) => r(matches!(ctx.deref(&args[0]), Term::Integer(_))),
        ("float", 1) => r(matches!(ctx.deref(&args[0]), Term::Float(_))),
        ("atomic", 1) => r(!matches!(ctx.deref(&args[0]), Term::Var(_) | Term::Struct(..))),
        ("compound", 1) => r(matches!(ctx.deref(&args[0]), Term::Struct(..))),
        ("callable", 1) => r(is_callable(&ctx.deref(&args[0]))),
        ("is_list", 1) => r(ctx.list(&args[0]).is_ok()),
        ("ground", 1) => {
            let mut vars = Vec::new();
            variables(&args[0], ctx.bindings, &mut vars);
            r(vars.is_empty())
        }
        ("==", 2) => r(compare(&args[0], &args[1], ctx.bindings) == Ordering::Equal),
        ("\\==", 2) => r(compare(&args[0], &args[1], ctx.bindings) != Ordering::Equal),
        ("@<", 2) => r(compare(&args[0], &args[1], ctx.bindings) == Ordering::Less),
        ("@>", 2) => r(compare(&args[0], &args[1], ctx.bindings) == Ordering::Greater),
        ("@=<", 2) => r(compare(&args[0], &args[1], ctx.bindings) != Ordering::Greater),
        ("@>=", 2) => r(compare(&args[0], &args[1], ctx.bindings) != Ordering::Less),
        ("=@=", 2) => r(variant(&args[0], &args[1], ctx.bindings)),
        ("\\=@=", 2) => r(!variant(&args[0], &args[1], ctx.bindings)),
        ("compare", 3) => {
            let symbol = match compare(&args[1], &args[2], ctx.bindings) {
                Ordering::Less => "<", Ordering::Equal => "=", Ordering::Greater => ">",
            };
            Ok(ctx.unify(&args[0], &Term::atom(symbol)))
        }
        ("is", 2) => match eval(ctx, &args[1]) {
            Ok(value) => Ok(ctx.unify(&args[0], &value.to_term())),
            Err(e) => Err(e),
        },
        ("=:=" | "=\\=" | "<" | ">" | "=<" | ">=", 2) => {
            let x = match eval(ctx, &args[0]) { Ok(x) => x, Err(e) => return Some(Err(e)) };
            let y = match eval(ctx, &args[1]) { Ok(y) => y, Err(e) => return Some(Err(e)) };
            let o = num_cmp(x, y);
            r(match name {
                "=:=" => o == Ordering::Equal,
                "=\\=" => o != Ordering::Equal,
                "<" => o == Ordering::Less,
                ">" => o == Ordering::Greater,
                "=<" => o != Ordering::Greater,
                _ => o != Ordering::Less,
            })
        }
        ("succ", 2) => (|| {
            match ctx.deref(&args[0]) {
                Term::Integer(n) if n >= 0 => {
                    let s = n.checked_add(1).ok_or_else(|| overflow(ctx))?;
                    Ok(ctx.unify(&args[1], &Term::Integer(s)))
                }
                Term::Integer(n) => Err(ctx.type_error("not_less_than_zero", Term::Integer(n))),
                Term::Var(_) => {
                    let m = ctx.integer(&args[1])?;
                    if m < 0 { return Err(ctx.type_error("not_less_than_zero", Term::Integer(m))); }
                    if m == 0 { return Ok(Outcome::False); }
                    Ok(ctx.unify(&args[0], &Term::Integer(m - 1)))
                }
                other => Err(ctx.type_error("integer", other)),
            }
        })(),
        ("plus", 3) => (|| {
            let a = ctx.deref(&args[0]);
            let b = ctx.deref(&args[1]);
            let c = ctx.deref(&args[2]);
            let ov = |ctx: &mut Ctx, v: Option<i64>| v.map(Term::Integer).ok_or_else(|| overflow(ctx));
            match (a, b, c) {
                (Term::Integer(x), Term::Integer(y), _) => { let s = ov(ctx, x.checked_add(y))?; Ok(ctx.unify(&args[2], &s)) }
                (Term::Integer(x), _, Term::Integer(z)) => { let s = ov(ctx, z.checked_sub(x))?; Ok(ctx.unify(&args[1], &s)) }
                (_, Term::Integer(y), Term::Integer(z)) => { let s = ov(ctx, z.checked_sub(y))?; Ok(ctx.unify(&args[0], &s)) }
                _ => Err(ctx.instantiation()),
            }
        })(),
        ("functor", 3) => (|| {
            match ctx.deref(&args[0]) {
                Term::Var(_) => {
                    let name = ctx.deref(&args[1]);
                    let arity = ctx.integer(&args[2])?;
                    if arity < 0 { return Err(ctx.domain_error("not_less_than_zero", Term::Integer(arity))); }
                    if arity == 0 {
                        if matches!(name, Term::Var(_)) { return Err(ctx.instantiation()); }
                        if matches!(name, Term::Struct(..)) { return Err(ctx.type_error("atomic", name)); }
                        return Ok(ctx.unify(&args[0], &name));
                    }
                    let Term::Atom(functor) = name else {
                        if matches!(name, Term::Var(_)) { return Err(ctx.instantiation()); }
                        return Err(ctx.type_error(if matches!(name, Term::Struct(..)) { "atomic" } else { "atom" }, name));
                    };
                    if arity > 65_535 { return Err(ctx.representation_error("max_arity")); }
                    let fresh: Vec<Term> = (0..arity).map(|_| ctx.fresh()).collect();
                    Ok(ctx.unify(&args[0], &Term::Struct(functor, fresh)))
                }
                Term::Struct(functor, fargs) => {
                    let n = Term::Integer(fargs.len() as i64);
                    let pair = Term::Struct("-".into(), vec![Term::Atom(functor), n]);
                    Ok(ctx.unify(&Term::Struct("-".into(), vec![args[1].clone(), args[2].clone()]), &pair))
                }
                atomic => {
                    let pair = Term::Struct("-".into(), vec![atomic, Term::Integer(0)]);
                    Ok(ctx.unify(&Term::Struct("-".into(), vec![args[1].clone(), args[2].clone()]), &pair))
                }
            }
        })(),
        ("arg", 3) => (|| {
            let Term::Struct(_, fargs) = ctx.deref(&args[1]) else {
                let t = ctx.deref(&args[1]);
                if matches!(t, Term::Var(_)) { return Err(ctx.instantiation()); }
                return Err(ctx.type_error("compound", t));
            };
            match ctx.deref(&args[0]) {
                Term::Integer(n) => {
                    if n >= 1 && (n as usize) <= fargs.len() {
                        Ok(ctx.unify(&args[2], &fargs[n as usize - 1]))
                    } else { Ok(Outcome::False) }
                }
                Term::Var(_) => Ok(Outcome::Alternatives((0..fargs.len()).map(|i| {
                    Term::Struct("=".into(), vec![
                        Term::Struct("-".into(), vec![args[0].clone(), args[2].clone()]),
                        Term::Struct("-".into(), vec![Term::Integer(i as i64 + 1), fargs[i].clone()]),
                    ])
                }).collect())),
                other => Err(ctx.type_error("integer", other)),
            }
        })(),
        ("=..", 2) => (|| {
            match ctx.deref(&args[0]) {
                Term::Var(_) => {
                    let items = ctx.list(&args[1])?;
                    let Some(head) = items.first() else {
                        return Err(ctx.domain_error("non_empty_list", Term::atom("[]")));
                    };
                    let head = ctx.deref(head);
                    let term = match (head, items.len()) {
                        (Term::Var(_), _) => return Err(ctx.instantiation()),
                        (h, 1) if !matches!(h, Term::Struct(..)) => h,
                        (Term::Atom(f), _) => Term::Struct(f, items[1..].to_vec()),
                        (h, _) => return Err(ctx.type_error(
                            if matches!(h, Term::Struct(..)) { "atomic" } else { "atom" }, h)),
                    };
                    Ok(ctx.unify(&args[0], &term))
                }
                Term::Struct(f, fargs) => {
                    let mut items = vec![Term::Atom(f)];
                    items.extend(fargs);
                    Ok(ctx.unify(&args[1], &make_list(items, Term::atom("[]"))))
                }
                atomic => Ok(ctx.unify(&args[1], &make_list(vec![atomic], Term::atom("[]")))),
            }
        })(),
        ("copy_term", 2) => {
            let copy = copy_resolved(&args[0], ctx.bindings, ctx.next_var);
            Ok(ctx.unify(&args[1], &copy))
        }
        ("term_variables", 2) => {
            let mut vars = Vec::new();
            variables(&args[0], ctx.bindings, &mut vars);
            let list = make_list(vars.into_iter().map(Term::Var).collect(), Term::atom("[]"));
            Ok(ctx.unify(&args[1], &list))
        }
        ("atom_codes" | "atom_chars" | "number_codes" | "number_chars", 2) => (|| {
            let codes = name.ends_with("codes");
            let numeric = name.starts_with("number");
            match ctx.deref(&args[0]) {
                Term::Var(_) => {
                    let text = chars_of(ctx, &args[1], codes)?;
                    let value = if numeric {
                        parse_number(&text).ok_or_else(|| ctx.error(Term::Struct(
                            "syntax_error".into(), vec![Term::atom("illegal_number")])))?
                    } else { Term::Atom(text) };
                    Ok(ctx.unify(&args[0], &value))
                }
                t => {
                    if numeric && !matches!(t, Term::Integer(_) | Term::Float(_)) {
                        return Err(ctx.type_error("number", t));
                    }
                    let text = ctx.text(&t)?;
                    Ok(ctx.unify(&args[1], &text_list(&text, codes)))
                }
            }
        })(),
        ("char_code", 2) => (|| {
            match ctx.deref(&args[0]) {
                Term::Atom(a) if a.chars().count() == 1 =>
                    Ok(ctx.unify(&args[1], &Term::Integer(a.chars().next().unwrap() as i64))),
                Term::Var(_) => {
                    let code = ctx.integer(&args[1])?;
                    let ch = code_char(ctx, code)?;
                    Ok(ctx.unify(&args[0], &Term::Atom(ch.to_string())))
                }
                other => Err(ctx.type_error("character", other)),
            }
        })(),
        ("atom_length", 2) => (|| {
            let text = ctx.text(&args[0])?;
            Ok(ctx.unify(&args[1], &Term::Integer(text.chars().count() as i64)))
        })(),
        ("atom_number", 2) => (|| {
            match ctx.deref(&args[0]) {
                Term::Var(_) => {
                    let n = ctx.deref(&args[1]);
                    if !matches!(n, Term::Integer(_) | Term::Float(_)) { return Err(ctx.instantiation()); }
                    let text = ctx.text(&n)?;
                    Ok(ctx.unify(&args[0], &Term::Atom(text)))
                }
                t => {
                    let text = ctx.text(&t)?;
                    match parse_number(&text) {
                        Some(n) => Ok(ctx.unify(&args[1], &n)),
                        None => Ok(Outcome::False),
                    }
                }
            }
        })(),
        ("upcase_atom" | "downcase_atom", 2) => (|| {
            let text = ctx.text(&args[0])?;
            let mapped = if name == "upcase_atom" { text.to_uppercase() } else { text.to_lowercase() };
            Ok(ctx.unify(&args[1], &Term::Atom(mapped)))
        })(),
        ("atom_concat", 3) => (|| {
            let a = ctx.deref(&args[0]);
            let b = ctx.deref(&args[1]);
            if !matches!(a, Term::Var(_)) && !matches!(b, Term::Var(_)) {
                let joined = ctx.text(&a)? + &ctx.text(&b)?;
                return Ok(ctx.unify(&args[2], &Term::Atom(joined)));
            }
            let whole = ctx.text(&args[2])?;
            let splits = whole.char_indices().map(|(i, _)| i).chain(std::iter::once(whole.len()));
            Ok(Outcome::Alternatives(splits.map(|i| Term::Struct("=".into(), vec![
                Term::Struct("-".into(), vec![args[0].clone(), args[1].clone()]),
                Term::Struct("-".into(), vec![Term::Atom(whole[..i].to_string()),
                    Term::Atom(whole[i..].to_string())]),
            ])).collect()))
        })(),
        ("sub_atom", 5) => (|| {
            let whole = ctx.text(&args[0])?;
            let chars: Vec<char> = whole.chars().collect();
            let n = chars.len();
            if let Term::Atom(sub) = ctx.deref(&args[4]) {
                // Known sub-atom: enumerate its occurrences only.
                let sub_chars: Vec<char> = sub.chars().collect();
                let m = sub_chars.len();
                let mut alternatives = Vec::new();
                for start in 0..=n.saturating_sub(m) {
                    if m <= n && chars[start..start + m] == sub_chars[..] {
                        alternatives.push(Term::Struct("=".into(), vec![
                            Term::Struct("s".into(), vec![args[1].clone(), args[2].clone(), args[3].clone()]),
                            Term::Struct("s".into(), vec![Term::Integer(start as i64),
                                Term::Integer(m as i64), Term::Integer((n - start - m) as i64)]),
                        ]));
                    }
                }
                return Ok(Outcome::Alternatives(alternatives));
            }
            let mut alternatives = Vec::new();
            for start in 0..=n {
                for len in 0..=(n - start) {
                    let sub: String = chars[start..start + len].iter().collect();
                    alternatives.push(Term::Struct("=".into(), vec![
                        Term::Struct("s".into(), vec![args[1].clone(), args[2].clone(),
                            args[3].clone(), args[4].clone()]),
                        Term::Struct("s".into(), vec![Term::Integer(start as i64),
                            Term::Integer(len as i64), Term::Integer((n - start - len) as i64),
                            Term::Atom(sub)]),
                    ]));
                }
            }
            Ok(Outcome::Alternatives(alternatives))
        })(),
        ("atomic_list_concat", 2) => (|| {
            let mut joined = String::new();
            for item in ctx.list(&args[0])? { joined += &ctx.text(&item)?; }
            Ok(ctx.unify(&args[1], &Term::Atom(joined)))
        })(),
        ("atomic_list_concat", 3) => (|| {
            let separator = ctx.text(&args[1])?;
            if let Ok(items) = ctx.list(&args[0]) {
                let mut parts = Vec::new();
                let mut ground = true;
                for item in &items {
                    if matches!(ctx.deref(item), Term::Var(_)) { ground = false; break; }
                    parts.push(ctx.text(item)?);
                }
                if ground { return Ok(ctx.unify(&args[2], &Term::Atom(parts.join(&separator)))); }
            }
            if separator.is_empty() {
                return Err(ctx.domain_error("non_empty_atom", Term::Atom(separator)));
            }
            let whole = ctx.text(&args[2])?;
            let parts = make_list(whole.split(separator.as_str())
                .map(|p| Term::Atom(p.to_string())).collect(), Term::atom("[]"));
            Ok(ctx.unify(&args[0], &parts))
        })(),
        ("term_to_atom", 2) => {
            let writer = Writer { bindings: ctx.bindings, ops: ctx.ops, quoted: true, ignore_ops: false };
            let text = writer.write(&args[0], 1200);
            Ok(ctx.unify(&args[1], &Term::Atom(text)))
        }
        ("msort", 2) => sorted(ctx, &args[0], 0, "@=<").map(|s| ctx.unify(&args[1], &s)),
        ("sort", 2) => sorted(ctx, &args[0], 0, "@<").map(|s| ctx.unify(&args[1], &s)),
        ("sort", 4) => (|| {
            let key = ctx.integer(&args[0])?;
            if key < 0 { return Err(ctx.domain_error("not_less_than_zero", Term::Integer(key))); }
            let order = match ctx.deref(&args[1]) {
                Term::Atom(o) if matches!(o.as_str(), "@<" | "@=<" | "@>" | "@>=") => o,
                Term::Var(_) => return Err(ctx.instantiation()),
                other => return Err(ctx.domain_error("order", other)),
            };
            let s = sorted(ctx, &args[2], key as usize, &order)?;
            Ok(ctx.unify(&args[3], &s))
        })(),
        ("keysort", 2) => (|| {
            let items = ctx.list(&args[0])?;
            for item in &items {
                match ctx.deref(item) {
                    Term::Struct(n, a) if n == "-" && a.len() == 2 => {}
                    Term::Var(_) => return Err(ctx.instantiation()),
                    other => return Err(ctx.type_error("pair", other)),
                }
            }
            let s = sorted(ctx, &args[0], 1, "@=<")?;
            Ok(ctx.unify(&args[1], &s))
        })(),
        ("write" | "print" | "writeq" | "write_canonical" | "write_term", n) if n == 1
            || (name == "write_term" && n == 2) => {
            let writer = Writer { bindings: ctx.bindings, ops: ctx.ops,
                quoted: name != "write", ignore_ops: name == "write_canonical" };
            emit_output(&writer.write(&args[0], 1200));
            Ok(Outcome::True)
        }
        ("nl", 0) => { emit_output("\n"); Ok(Outcome::True) }
        ("tab", 1) => match eval(ctx, &args[0]) {
            Ok(Num::I(n)) if n > MAX_REPEAT as i64 => Err(ctx.representation_error("tab_width")),
            Ok(Num::I(n)) => { emit_output(&" ".repeat(n.max(0) as usize)); Ok(Outcome::True) }
            Ok(Num::F(f)) => Err(ctx.type_error("integer", Term::Float(f.to_bits()))),
            Err(e) => Err(e),
        },
        ("put_char", 1) => (|| {
            let c = ctx.text(&args[0])?;
            emit_output(&c);
            Ok(Outcome::True)
        })(),
        ("format", 1 | 2) => (|| {
            let format = match ctx.deref(&args[0]) {
                Term::Atom(a) => a,
                t @ Term::Struct(..) => chars_of(ctx, &t, true)?,
                Term::Var(_) => return Err(ctx.instantiation()),
                other => return Err(ctx.type_error("text", other)),
            };
            let values = if args.len() == 2 {
                match ctx.list(&args[1]) { Ok(items) => items, Err(_) => vec![args[1].clone()] }
            } else { Vec::new() };
            let text = format_directives(ctx, &format, values)?;
            emit_output(&text);
            Ok(Outcome::True)
        })(),
        ("$free_variables", 4) => {
            // bagof/setof support: strip V^ prefixes and compute the witness.
            let mut goal = ctx.deref(&args[1]);
            let mut bound = Vec::new();
            variables(&args[0], ctx.bindings, &mut bound);
            while let Term::Struct(n, a) = &goal {
                if n != "^" || a.len() != 2 { break; }
                variables(&a[0], ctx.bindings, &mut bound);
                goal = ctx.deref(&a[1]);
            }
            let mut free = Vec::new();
            variables(&goal, ctx.bindings, &mut free);
            free.retain(|v| !bound.contains(v));
            let witness = make_list(free.into_iter().map(Term::Var).collect(), Term::atom("[]"));
            let pair = Term::Struct("-".into(), vec![witness, goal]);
            Ok(ctx.unify(&Term::Struct("-".into(), vec![args[2].clone(), args[3].clone()]), &pair))
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_int_float_ordering() {
        assert_eq!(int_float_cmp(1, 1.0), Ordering::Equal);
        assert_eq!(int_float_cmp(1, 1.5), Ordering::Less);
        assert_eq!(int_float_cmp(-1, -1.5), Ordering::Greater);
        assert_eq!(int_float_cmp(i64::MAX, TWO_POW_63), Ordering::Less);
        assert_eq!(int_float_cmp(9_007_199_254_740_993, 9_007_199_254_740_992.0), Ordering::Greater);
    }

    #[test]
    fn atom_quoting_rules() {
        for (atom, text) in [("abc", "abc"), ("Abc", "'Abc'"), ("a b", "'a b'"), ("+", "+"),
            (":-", ":-"), ("[]", "[]"), ("!", "!"), (",", "','"), ("", "''"), ("it's", "'it\\'s'"),
            ("a\nb", "'a\\nb'"), ("é", "'é'")] {
            assert_eq!(quote_atom(atom), text);
        }
    }
}
