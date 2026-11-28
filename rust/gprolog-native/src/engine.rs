// SPDX-License-Identifier: LGPL-3.0-or-later OR GPL-2.0-or-later
//! Standalone Rust depth-first Prolog execution (no C or WAM bridge):
//! Horn clauses with cut, if-then-else, soft-cut, negation, call/N,
//! catch/throw, findall, a dynamic clause database and Rust builtins.
use crate::builtins::{self, copy_resolved, make_list, resolve, Ctx, Outcome, Writer};
use crate::syntax::{dcg_body, parse_program, Clause, OpTable, Program, Query, Term};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, OnceLock};

#[cfg(feature = "choicepoint-profile")]
use std::cell::RefCell;

/// Diagnostic-only logical operation counters: not heap bytes or time attribution.
#[cfg(feature = "choicepoint-profile")]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChoicepointProfile {
    pub user_predicate_dispatches: u64,
    pub try_clause_tasks: u64,
    pub work_resume_tasks: u64,
    pub clause_choices_pushed: u64,
    pub disjunction_choices_pushed: u64,
    pub clause_continuation_vectors_cloned: u64,
    pub clause_continuation_goals_cloned: u64,
    pub shared_continuation_anchors: u64,
    pub shared_continuation_handle_clones: u64,
    pub shared_continuation_fallback_copies: u64,
    pub resume_suffix_goals_materialized: u64,
    pub disjunction_rest_goals_cloned: u64,
    pub choicepoints_redone: u64,
    pub cut_choicepoints_pruned: u64,
    pub binding_writes: u64,
    pub binding_undo_writes: u64,
    pub maximum_pending_choices: usize,
    pub total_search_steps: u64,
}

#[cfg(feature = "choicepoint-profile")]
std::thread_local! {
    static CHOICEPOINT_COUNTERS: RefCell<ChoicepointProfile> =
        RefCell::new(ChoicepointProfile::default());
}

/// Reset this thread's counters before one instrumented solve. No production effect.
#[cfg(feature = "choicepoint-profile")]
pub fn clear_choicepoint_profile() {
    CHOICEPOINT_COUNTERS.with(|cell| *cell.borrow_mut() = ChoicepointProfile::default());
}

/// Snapshot this thread's counters after an instrumented solve.
#[cfg(feature = "choicepoint-profile")]
pub fn read_choicepoint_profile() -> ChoicepointProfile {
    CHOICEPOINT_COUNTERS.with(|cell| cell.borrow().clone())
}

#[cfg(feature = "choicepoint-profile")]
fn profile_update(f: impl FnOnce(&mut ChoicepointProfile)) {
    CHOICEPOINT_COUNTERS.with(|cell| {
        let mut state = cell.borrow_mut();
        f(&mut *state);
    });
}


const MAX_RESOLUTION_DEPTH: usize = 256;

// Internal control markers. Their names contain U+0001, which neither the
// reader nor the atom-building builtins produce, so programs cannot name
// them; a forged marker shape still only raises an existence error.
const MARK_CUT: &str = "\u{1}cut";
const MARK_SOFT_CUT: &str = "\u{1}softcut";
const MARK_COLLECT: &str = "\u{1}collect";
const MARK_CATCH_EXIT: &str = "\u{1}catch_exit";
const MARK_RETRACT: &str = "\u{1}retract";

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_steps: usize,
    pub max_solutions: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self { max_steps: 100_000, max_solutions: 256 }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    pub bindings: Vec<(String, String)>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum SolveError {
    InvalidLimits,
    StepBudgetExceeded(usize),
    UnknownPredicate(String, usize),
    UnsupportedGoal(String),
    InvalidCutBarrier { boundary: usize, available: usize },
    /// An exception ball that no catch/3 handled, written with writeq/1.
    Uncaught(String),
    /// halt/0 or halt/1 was called with this exit status.
    Halt(i32),
}
impl fmt::Display for SolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLimits => write!(f, "search limits must be positive"),
            Self::StepBudgetExceeded(limit) => write!(f, "search exhausted {limit} steps"),
            Self::UnknownPredicate(name, arity) =>
                write!(f, "unknown predicate {name}/{arity}"),
            Self::UnsupportedGoal(goal) =>
                write!(f, "unsupported callable goal: {goal}"),
            Self::InvalidCutBarrier { boundary, available } =>
                write!(f, "cut barrier {boundary} exceeds {available} remaining alternatives"),
            Self::Uncaught(ball) => write!(f, "uncaught exception: {ball}"),
            Self::Halt(code) => write!(f, "halt({code})"),
        }
    }
}
impl std::error::Error for SolveError {}


/// One mutable binding store per search, never per-choice copied maps.
#[derive(Default)]
pub(crate) struct BindingStore {
    values: HashMap<usize, Term>,
    trail: Vec<usize>,
}
impl BindingStore {
    pub(crate) fn mark(&self) -> usize { self.trail.len() }
    fn bind(&mut self, var: usize, value: Term) {
        debug_assert!(!self.values.contains_key(&var));
        self.values.insert(var, value);
        self.trail.push(var);
        #[cfg(feature = "choicepoint-profile")]
        profile_update(|p| p.binding_writes += 1);
    }
    pub(crate) fn undo_to(&mut self, mark: usize) {
        assert!(mark <= self.trail.len(), "invalid trail checkpoint");
        #[cfg(feature = "choicepoint-profile")]
        profile_update(|p| p.binding_undo_writes += (self.trail.len() - mark) as u64);
        while self.trail.len() > mark {
            let var = self.trail.pop().expect("checked trail length");
            self.values.remove(&var);
        }
    }
}
#[derive(Clone)]
struct PendingGoal {
    term: Term,
    cut_barrier: usize,
}
/// A single-clause or empty suffix stays uniquely owned. Multi-clause
/// alternatives share only immutable nonempty suffixes until execution.
/// This never shares substitutions, modifies pending terms, or changes steps.
enum ClauseContinuation {
    Owned(Vec<PendingGoal>),
    Shared(Arc<Vec<PendingGoal>>),
}
impl ClauseContinuation {
    fn copy_for_choice(&self) -> Self {
        match self {
            Self::Owned(goals) => {
                #[cfg(feature = "choicepoint-profile")]
                profile_update(|p| {
                    p.clause_continuation_vectors_cloned += 1;
                    p.clause_continuation_goals_cloned += goals.len() as u64;
                });
                Self::Owned(goals.clone())
            }
            Self::Shared(goals) => {
                #[cfg(feature = "choicepoint-profile")]
                profile_update(|p| p.shared_continuation_handle_clones += 1);
                Self::Shared(Arc::clone(goals))
            }
        }
    }
    fn into_owned(self) -> Vec<PendingGoal> {
        match self {
            Self::Owned(goals) => goals,
            Self::Shared(goals) => match Arc::try_unwrap(goals) {
                Ok(unique) => unique,
                Err(shared) => {
                    #[cfg(feature = "choicepoint-profile")]
                    profile_update(|p| {
                        p.shared_continuation_fallback_copies += 1;
                        p.clause_continuation_vectors_cloned += 1;
                        p.clause_continuation_goals_cloned += shared.len() as u64;
                    });
                    (*shared).clone()
                }
            },
        }
    }
}
/// Deferred branch; only the chosen clause is unified with live bindings.
enum Work {
    Resume(Vec<PendingGoal>),
    TryClause {
        goal: Term,
        clause_index: usize,
        continuation: ClauseContinuation,
        invocation_barrier: usize,
    },
    /// catch/3 frame: inert on backtracking, a handler while active.
    Catch {
        id: usize,
        catcher: Term,
        recovery: Term,
        continuation: Vec<PendingGoal>,
    },
    /// findall/3,4 frame: reached once the generator is exhausted.
    Findall {
        id: usize,
        result: Term,
        tail: Term,
        continuation: Vec<PendingGoal>,
    },
    /// Else branch of a soft-cut, skipped once its condition succeeded.
    SoftElse { id: usize, goals: Vec<PendingGoal> },
}
struct ChoicePoint {
    trail_mark: usize,
    next: Work,
}
pub(crate) fn root(term: &Term, bindings: &BindingStore) -> Term {
    let mut node = term.clone();
    for _ in 0..MAX_RESOLUTION_DEPTH * 1024 {
        match &node {
            Term::Var(id) => {
                if let Some(bound) = bindings.values.get(id) {
                    node = bound.clone();
                    continue;
                }
                return node;
            }
            _ => return node,
        }
    }
    node
}
fn occurs(variable: usize, term: &Term, bindings: &BindingStore, depth: usize) -> bool {
    if depth >= MAX_RESOLUTION_DEPTH { return occurs_iterative(variable, term, bindings); }
    match root(term, bindings) {
        Term::Var(id) => id == variable,
        Term::Struct(_, args) =>
            args.iter().any(|arg| occurs(variable, arg, bindings, depth + 1)),
        _ => false,
    }
}
/// Explicit-stack occurs check for terms nested deeper than the recursive
/// fast path (long lists are finite terms, not cycles).
fn occurs_iterative(variable: usize, term: &Term, bindings: &BindingStore) -> bool {
    let mut stack = vec![term.clone()];
    while let Some(next) = stack.pop() {
        match root(&next, bindings) {
            Term::Var(id) => if id == variable { return true },
            Term::Struct(_, args) => stack.extend(args),
            _ => {}
        }
    }
    false
}
/// Destructive unifier: caller must undo writes after any failed match.
/// Recursive up to MAX_RESOLUTION_DEPTH, then an explicit stack that
/// visits argument pairs in the same left-to-right order.
pub(crate) fn unify(a: &Term, b: &Term, bindings: &mut BindingStore, depth: usize) -> bool {
    if depth >= MAX_RESOLUTION_DEPTH { return unify_iterative(a, b, bindings); }
    let lhs = root(a, bindings);
    let rhs = root(b, bindings);
    match (lhs, rhs) {
        (Term::Var(a), Term::Var(b)) if a == b => true,
        (Term::Var(id), value) | (value, Term::Var(id)) => {
            if occurs(id, &value, bindings, 0) { return false; }
            bindings.bind(id, value);
            true
        }
        (Term::Atom(a), Term::Atom(b)) => a == b,
        (Term::Integer(a), Term::Integer(b)) => a == b,
        (Term::Float(a), Term::Float(b)) => a == b,
        (Term::Struct(an, aa), Term::Struct(bn, ba)) => {
            an == bn && aa.len() == ba.len() &&
                aa.iter().zip(ba.iter())
                    .all(|(x, y)| unify(x, y, bindings, depth + 1))
        }
        _ => false,
    }
}
fn unify_iterative(a: &Term, b: &Term, bindings: &mut BindingStore) -> bool {
    let mut stack = vec![(a.clone(), b.clone())];
    while let Some((x, y)) = stack.pop() {
        let lhs = root(&x, bindings);
        let rhs = root(&y, bindings);
        match (lhs, rhs) {
            (Term::Var(a), Term::Var(b)) if a == b => {}
            (Term::Var(id), value) | (value, Term::Var(id)) => {
                if occurs(id, &value, bindings, 0) { return false; }
                bindings.bind(id, value);
            }
            (Term::Atom(a), Term::Atom(b)) => if a != b { return false },
            (Term::Integer(a), Term::Integer(b)) => if a != b { return false },
            (Term::Float(a), Term::Float(b)) => if a != b { return false },
            (Term::Struct(an, aa), Term::Struct(bn, ba)) => {
                if an != bn || aa.len() != ba.len() { return false; }
                stack.extend(aa.into_iter().zip(ba).rev());
            }
            _ => return false,
        }
    }
    true
}

fn fresh_term(
    term: &Term,
    mapping: &mut HashMap<usize, usize>,
    next: &mut usize,
) -> Term {
    match term {
        Term::Var(old) => {
            Term::Var(*mapping.entry(*old).or_insert_with(|| {
                let var = *next;
                *next += 1;
                var
            }))
        }
        Term::Struct(name, args) =>
            Term::Struct(name.clone(),
                args.iter().map(|t| fresh_term(t, mapping, next)).collect()),
        other => other.clone(),
    }
}

fn fresh_clause(clause: &Clause, next: &mut usize) -> Clause {
    let mut mapping = HashMap::new();
    Clause {
        head: fresh_term(&clause.head, &mut mapping, next),
        body: clause.body.iter()
            .map(|t| fresh_term(t, &mut mapping, next))
            .collect(),
    }
}

/// Answer text: writeq-style with operators, as the right side of `=`.
fn show_term(term: &Term, bindings: &BindingStore, ops: &OpTable) -> String {
    Writer { bindings, ops, quoted: true, ignore_ops: false }.write(term, 699)
}

fn library() -> &'static Program {
    static LIBRARY: OnceLock<Program> = OnceLock::new();
    LIBRARY.get_or_init(|| parse_program(include_str!("library.pl"))
        .expect("built-in Prolog library must parse"))
}

/// User clauses, library clauses and asserted clauses, addressed by one
/// index space: user clauses first, library clauses after them, asserted
/// clauses from ASSERTED_BASE. Dynamic predicates keep an explicit order.
/// The library is loaded only when a call first falls through to it, so
/// programs that never use it neither parse it nor carry it on the heap.
struct Database<'p> {
    program: &'p Program,
    library: Option<&'static Program>,
    asserted: Vec<Clause>,
    dynamic: HashMap<(String, usize), Vec<usize>>,
}

/// First index of asserted clauses. Program and library clauses stay far
/// below it (sources are limited to MAX_SOURCE_BYTES), and indices remain
/// representable as i64 marker arguments on both ABIs.
const ASSERTED_BASE: usize = 1 << 30;

impl Database<'_> {
    fn clause(&self, index: usize) -> &Clause {
        let user = self.program.clauses.len();
        if index < user {
            &self.program.clauses[index]
        } else if index >= ASSERTED_BASE {
            &self.asserted[index - ASSERTED_BASE]
        } else {
            &self.library.expect("library indices exist only after loading").clauses[index - user]
        }
    }
    fn has_clause(&self, index: usize) -> bool {
        let user = self.program.clauses.len();
        if index < user { return true; }
        if index >= ASSERTED_BASE { return index - ASSERTED_BASE < self.asserted.len(); }
        self.library.is_some_and(|lib| index - user < lib.clauses.len())
    }
    fn user_indices(&self, name: &str, arity: usize) -> Vec<usize> {
        self.program.clauses.iter().enumerate()
            .filter_map(|(i, clause)|
                (clause.head.functor() == Some((name, arity))).then_some(i))
            .collect()
    }
    fn library_indices(&mut self, name: &str, arity: usize) -> Vec<usize> {
        let offset = self.program.clauses.len();
        self.library.get_or_insert_with(library).clauses.iter().enumerate()
            .filter_map(|(i, clause)|
                (clause.head.functor() == Some((name, arity))).then_some(i + offset))
            .collect()
    }
    fn dynamic_entry(&mut self, name: &str, arity: usize) -> &mut Vec<usize> {
        let key = (name.to_string(), arity);
        if !self.dynamic.contains_key(&key) {
            let seed = self.user_indices(name, arity);
            self.dynamic.insert(key.clone(), seed);
        }
        self.dynamic.get_mut(&key).expect("inserted above")
    }
    fn add(&mut self, clause: Clause, front: bool) {
        let (name, arity) = {
            let (n, a) = clause.head.functor().expect("checked callable head");
            (n.to_string(), a)
        };
        let index = ASSERTED_BASE + self.asserted.len();
        self.asserted.push(clause);
        let list = self.dynamic_entry(&name, arity);
        if front { list.insert(0, index) } else { list.push(index) }
    }
}

fn clause_body_term(clause: &Clause) -> Term {
    match clause.body.as_slice() {
        [] => Term::atom("true"),
        [single] => single.clone(),
        many => many.iter().cloned().reduce(|a, b| Term::Struct(",".into(), vec![a, b]))
            .expect("non-empty"),
    }
}

fn error_term(formal: Term, next_var: &mut usize) -> Term {
    let context = Term::Var(*next_var);
    *next_var += 1;
    Term::Struct("error".into(), vec![formal, context])
}

fn type_error(kind: &str, culprit: Term, next_var: &mut usize) -> Term {
    error_term(Term::Struct("type_error".into(), vec![Term::atom(kind), culprit]), next_var)
}

fn instantiation_error(next_var: &mut usize) -> Term {
    error_term(Term::atom("instantiation_error"), next_var)
}

/// assert/1 argument to a stored clause (a fresh, binding-free copy).
fn term_to_clause(term: &Term, bindings: &BindingStore, next_var: &mut usize)
    -> Result<Clause, Term>
{
    let copy = copy_resolved(term, bindings, next_var);
    let (head, body) = match copy {
        Term::Struct(name, mut args) if name == ":-" && args.len() == 2 => {
            let body = args.pop().expect("two");
            (args.pop().expect("two"), body)
        }
        other => (other, Term::atom("true")),
    };
    match &head {
        Term::Var(_) => return Err(instantiation_error(next_var)),
        Term::Atom(_) | Term::Struct(..) => {}
        other => return Err(type_error("callable", other.clone(), next_var)),
    }
    let (name, arity) = head.functor().expect("callable head");
    if is_control(name, arity) || matches!((name, arity), (",", 2) | (";", 2) | ("!", 0)
        | ("true", 0) | ("fail", 0) | ("false", 0) | ("=", 2) | ("\\=", 2)) {
        let indicator = Term::Struct("/".into(), vec![
            Term::atom(name), Term::Integer(arity as i64)]);
        return Err(error_term(Term::Struct("permission_error".into(), vec![
            Term::atom("modify"), Term::atom("static_procedure"), indicator]), next_var));
    }
    let body = match body {
        Term::Var(v) => Term::Struct("call".into(), vec![Term::Var(v)]),
        Term::Integer(_) | Term::Float(_) => return Err(type_error("callable", body, next_var)),
        other => other,
    };
    let body = if body == Term::atom("true") { Vec::new() } else { vec![body] };
    Ok(Clause { head, body })
}

fn catch_markers(goals: &[PendingGoal], active: &mut HashSet<usize>) {
    for goal in goals {
        if let Term::Struct(name, args) = &goal.term {
            if name == MARK_CATCH_EXIT {
                if let [Term::Integer(id)] = args.as_slice() { active.insert(*id as usize); }
            }
        }
    }
}

/// Unwinds to the innermost active catch/3 whose catcher unifies with the
/// ball; a catch is active while its exit marker is in the continuation.
fn throw_ball(
    ball: Term,
    rest: &[PendingGoal],
    alternatives: &mut Vec<ChoicePoint>,
    bindings: &mut BindingStore,
    next_var: &mut usize,
    ops: &OpTable,
) -> Result<Work, SolveError> {
    let ball = copy_resolved(&ball, bindings, next_var);
    let mut active = HashSet::new();
    catch_markers(rest, &mut active);
    while let Some(point) = alternatives.pop() {
        match point.next {
            Work::Catch { id, catcher, recovery, mut continuation } if active.contains(&id) => {
                bindings.undo_to(point.trail_mark);
                let mark = bindings.mark();
                if unify(&catcher, &ball, bindings, 0) {
                    continuation.push(PendingGoal { term: recovery, cut_barrier: alternatives.len() });
                    return Ok(Work::Resume(continuation));
                }
                bindings.undo_to(mark);
            }
            Work::Findall { continuation, .. } => catch_markers(&continuation, &mut active),
            _ => {}
        }
    }
    bindings.undo_to(0);
    Err(uncaught(&ball, bindings, ops))
}

fn uncaught(ball: &Term, bindings: &BindingStore, ops: &OpTable) -> SolveError {
    if let Term::Struct(name, args) = ball {
        if name == "error" && args.len() == 2 {
            if let Term::Struct(kind, detail) = &args[0] {
                match (kind.as_str(), detail.as_slice()) {
                    ("existence_error", [Term::Atom(what), Term::Struct(slash, pi)])
                        if what == "procedure" && slash == "/" && pi.len() == 2 =>
                    {
                        if let (Term::Atom(n), Term::Integer(a)) = (&pi[0], &pi[1]) {
                            return SolveError::UnknownPredicate(n.clone(), *a as usize);
                        }
                    }
                    ("type_error", [Term::Atom(what), culprit]) if what == "callable" =>
                        return SolveError::UnsupportedGoal(show_term(culprit, bindings, ops)),
                    _ => {}
                }
            }
        }
    }
    SolveError::Uncaught(Writer { bindings, ops, quoted: true, ignore_ops: false }.write(ball, 1200))
}

/// How a requested signature is executed, decided on its first call.
enum Dispatch {
    /// User clauses (or library clauses when the user defines none).
    Clauses(Vec<usize>),
    /// A Rust builtin (no user clause defines this signature).
    Builtin,
    /// A control construct, never user-definable.
    Control,
}

/// A marker's integer argument when it addresses an existing slot.
fn marker_index(term: &Term, limit: usize) -> Option<usize> {
    match term {
        Term::Integer(n) if *n >= 0 && (*n as u64) < limit as u64 => Some(*n as usize),
        _ => None,
    }
}

fn unknown_procedure(name: &str, arity: usize, next_var: &mut usize) -> Term {
    let indicator = Term::Struct("/".into(),
        vec![Term::atom(name), Term::Integer(arity as i64)]);
    error_term(Term::Struct("existence_error".into(),
        vec![Term::atom("procedure"), indicator]), next_var)
}

/// Builds `G1 ; G2 ; ... ; Gn` (or `fail` for no alternatives).
fn disjunction(goals: Vec<Term>) -> Term {
    goals.into_iter().rev().reduce(|acc, g| Term::Struct(";".into(), vec![g, acc]))
        .unwrap_or_else(|| Term::atom("fail"))
}

fn is_if_then(term: &Term, bindings: &BindingStore) -> bool {
    let check = |t: &Term| matches!(t, Term::Struct(n, a)
        if (n == "->" || n == "*->") && a.len() == 2);
    match term {
        Term::Var(_) => check(&root(term, bindings)),
        other => check(other),
    }
}

/// Control constructs and database builtins that are never user-overridable.
/// Dispatches on the first byte and arity so that ordinary predicate names
/// are rejected without string comparisons.
fn is_control(name: &str, arity: usize) -> bool {
    let Some(&first) = name.as_bytes().first() else { return false };
    match first {
        b'-' => arity == 2 && name == "->",
        b'*' => arity == 2 && name == "*->",
        b'\\' => arity == 1 && name == "\\+",
        b'n' => arity == 1 && name == "not",
        b'c' => match arity {
            0 => false,
            2 => name == "call" || name == "clause",
            3 => name == "call" || name == "catch",
            _ => name == "call",
        },
        b't' => arity == 1 && name == "throw",
        b'f' => (arity == 3 || arity == 4) && name == "findall",
        b'a' => arity == 1 && matches!(name, "assert" | "asserta" | "assertz"),
        b'r' => arity == 1 && matches!(name, "retract" | "retractall"),
        b'h' => arity <= 1 && name == "halt",
        b'p' => (arity == 2 || arity == 3) && name == "phrase",
        1 => true,
        _ => false,
    }
}

pub fn solve(program: &Program, query: &Query, limits: Limits)
    -> Result<Vec<Solution>, SolveError>
{
    if limits.max_solutions == 0 || limits.max_steps == 0 {
        return Err(SolveError::InvalidLimits);
    }
    let mut next_var = query.next_var.max(program.next_var);
    let mut bindings = BindingStore::default();
    // Cache only signatures that actually occur as user-defined calls.
    // Do not allocate entries for unrelated predicates or built-in-only runs.
    // The immutable Program is rescanned once per distinct requested signature.
    let mut predicate_cache: HashMap<(String, usize), Dispatch> = HashMap::new();
    let mut db = Database { program, library: None, asserted: Vec::new(),
        dynamic: HashMap::new() };
    for (name, arity) in &program.dynamic {
        db.dynamic_entry(name, *arity);
    }
    let mut collectors: Vec<Vec<Term>> = Vec::new();
    let mut soft_cut_taken: Vec<bool> = Vec::new();
    let mut catch_ids = 0usize;
    let mut alternatives: Vec<ChoicePoint> = Vec::new();
    // Internal stacks store pending goals in reverse execution order.
    // Popping the Vec tail removes only the next goal; no suffix rebuild.
    let mut active = Some(Work::Resume(query.goals.iter().rev().cloned()
        .map(|term| PendingGoal { term, cut_barrier: 0 }).collect()));
    let mut solutions = Vec::new();
    let mut steps = 0;
    loop {
        let task = match active.take() {
            Some(task) => task,
            None => match alternatives.pop() {
                Some(point) => {
                    // Redo from precisely the point saved for that choice.
                    bindings.undo_to(point.trail_mark);
                    #[cfg(feature = "choicepoint-profile")]
                    profile_update(|p| p.choicepoints_redone += 1);
                    point.next
                }
                None => break,
            },
        };
        if steps >= limits.max_steps {
            return Err(SolveError::StepBudgetExceeded(limits.max_steps));
        }
        steps += 1;
        #[cfg(feature = "choicepoint-profile")]
        profile_update(|p| p.total_search_steps += 1);
        match task {
            Work::TryClause { goal, clause_index, continuation, invocation_barrier } => {
                #[cfg(feature = "choicepoint-profile")]
                profile_update(|p| p.try_clause_tasks += 1);
                let fresh = fresh_clause(db.clause(clause_index), &mut next_var);
                let mark = bindings.mark();
                if unify(&goal, &fresh.head, &mut bindings, 0) {
                    // Continuation already stores the caller suffix in
                    // reverse order; push the clause body in reverse so
                    // its first term executes before the caller suffix.
                    let mut goals = continuation.into_owned();
                    goals.extend(fresh.body.into_iter().rev()
                        .map(|term| PendingGoal { term, cut_barrier: invocation_barrier }));
                    active = Some(Work::Resume(goals));
                } else {
                    // A mismatched compound head may have bound a prefix.
                    bindings.undo_to(mark);
                }
            }
            // Reached by backtracking: the protected goal has no more
            // solutions, so the frame itself simply fails.
            Work::Catch { .. } => {}
            Work::SoftElse { id, goals } => {
                if !soft_cut_taken[id] { active = Some(Work::Resume(goals)); }
            }
            Work::Findall { id, result, tail, continuation } => {
                let found = std::mem::take(&mut collectors[id]);
                let items: Vec<Term> = found.iter().map(|t|
                    builtins::rename(t, &mut HashMap::new(), &mut next_var)).collect();
                let list = make_list(items, tail);
                let mark = bindings.mark();
                if unify(&result, &list, &mut bindings, 0) {
                    active = Some(Work::Resume(continuation));
                } else {
                    bindings.undo_to(mark);
                }
            }
            Work::Resume(mut goals) => {
                #[cfg(feature = "choicepoint-profile")]
                profile_update(|p| p.work_resume_tasks += 1);
                if goals.is_empty() {
                    let answers = query.variables.iter().map(|(name, id)| {
                        (name.clone(), show_term(&Term::Var(*id), &bindings, &program.ops))
                    }).collect();
                    solutions.push(Solution { bindings: answers });
                    if solutions.len() >= limits.max_solutions { return Ok(solutions); }
                    // Redo via the nearest pending choicepoint.
                    continue;
                }
                // Vec::pop retains the entire remaining suffix in the
                // same allocation; no into_iter().collect() occurs.
                let pending = goals.pop().expect("nonempty checked");
                let mut rest = goals;
                let cut_barrier = pending.cut_barrier;
                let goal_value = root(&pending.term, &bindings);
                macro_rules! raise {
                    ($ball:expr) => {{
                        let ball = $ball;
                        active = Some(throw_ball(ball, &rest, &mut alternatives,
                            &mut bindings, &mut next_var, &program.ops)?);
                        continue;
                    }};
                }
                match &goal_value {
                    Term::Atom(name) if name == "!" => {
                        if cut_barrier > alternatives.len() {
                            return Err(SolveError::InvalidCutBarrier {
                                boundary: cut_barrier, available: alternatives.len(),
                            });
                        }
                        // Cut forgets alternatives, NOT live bindings.
                        #[cfg(feature = "choicepoint-profile")]
                        profile_update(|p| {
                            p.cut_choicepoints_pruned += (alternatives.len() - cut_barrier) as u64;
                        });
                        alternatives.truncate(cut_barrier);
                        active = Some(Work::Resume(rest));
                        continue;
                    }
                    Term::Struct(name, args) if name == "," && args.len() == 2 => {
                        let mut next = rest;
                        next.push(PendingGoal { term: args[1].clone(), cut_barrier });
                        next.push(PendingGoal { term: args[0].clone(), cut_barrier });
                        active = Some(Work::Resume(next));
                        continue;
                    }
                    Term::Struct(name, args) if name == ";" && args.len() == 2
                        && !is_if_then(&args[0], &bindings) =>
                    {
                        let mut right = rest.clone();
                        right.push(PendingGoal { term: args[1].clone(), cut_barrier });
                        alternatives.push(ChoicePoint {
                            trail_mark: bindings.mark(), next: Work::Resume(right),
                        });
                        #[cfg(feature = "choicepoint-profile")]
                        profile_update(|p| {
                            p.disjunction_choices_pushed += 1;
                            p.disjunction_rest_goals_cloned += rest.len() as u64;
                            p.maximum_pending_choices = p.maximum_pending_choices.max(alternatives.len());
                        });
                        let mut left = rest;
                        left.push(PendingGoal { term: args[0].clone(), cut_barrier });
                        active = Some(Work::Resume(left));
                        continue;
                    }
                    Term::Atom(name) if name == "true" => {
                        active = Some(Work::Resume(rest));
                        continue;
                    }
                    Term::Atom(name) if name == "fail" || name == "false" => continue,
                    Term::Struct(name, args) if name == "=" && args.len() == 2 => {
                        let mark = bindings.mark();
                        if unify(&args[0], &args[1], &mut bindings, 0) {
                            active = Some(Work::Resume(rest));
                        } else {
                            bindings.undo_to(mark);
                        }
                        continue;
                    }
                    Term::Struct(name, args) if name == "\\=" && args.len() == 2 => {
                        let mark = bindings.mark();
                        let unifiable = unify(&args[0], &args[1], &mut bindings, 0);
                        // Speculative unification never retains its writes.
                        bindings.undo_to(mark);
                        if !unifiable { active = Some(Work::Resume(rest)); }
                        continue;
                    }
                    _ => {}
                }

                let (name, arity) = match &goal_value {
                    Term::Var(_) => raise!(instantiation_error(&mut next_var)),
                    Term::Atom(name) => (name.as_str(), 0),
                    Term::Struct(name, args) => (name.as_str(), args.len()),
                    other => raise!(type_error("callable", other.clone(), &mut next_var)),
                };
                let args: &[Term] = match &goal_value {
                    Term::Struct(_, args) => args,
                    _ => &[],
                };

                // One cache lookup per call decides control construct, user
                // clauses, Rust builtin or library (the decision is made on
                // the first call of a signature). Dynamic predicates keep an
                // explicit, mutable clause order instead.
                let key = (name.to_owned(), arity);
                let snapshot = if db.dynamic.is_empty() { None } else {
                    db.dynamic.get(&key).cloned()
                };
                let is_dynamic = snapshot.is_some();
                let mut cached: Option<&mut Dispatch> = None;
                let control = if is_dynamic { false } else {
                    let entry = predicate_cache.entry(key).or_insert_with(|| {
                        if is_control(name, arity) || (name == ";" && arity == 2) {
                            return Dispatch::Control;
                        }
                        // Keep ALL compatible heads, including duplicates and
                        // structurally failing heads, in exact source order.
                        // Demand lookup changes no TryClause/step semantics.
                        // User clauses win over Rust builtins and library.
                        let user = db.user_indices(name, arity);
                        if user.is_empty() { Dispatch::Builtin } else { Dispatch::Clauses(user) }
                    });
                    let control = matches!(entry, Dispatch::Control);
                    cached = Some(entry);
                    control
                };

                // Control constructs: if-then-else, soft-cut, negation,
                // call/N, catch/throw, findall and the clause database.
                if control {
                    match (name, arity) {
                        (";", 2) | ("->", 2) | ("*->", 2) => {
                            let (condition, then, otherwise, soft) = if name == ";" {
                                let Term::Struct(kind, branch) = root(&args[0], &bindings) else {
                                    unreachable!("checked if-then");
                                };
                                (branch[0].clone(), branch[1].clone(), args[1].clone(), kind == "*->")
                            } else {
                                (args[0].clone(), args[1].clone(), Term::atom("fail"), name == "*->")
                            };
                            let base = alternatives.len();
                            let mut else_goals = rest.clone();
                            else_goals.push(PendingGoal { term: otherwise, cut_barrier });
                            let marker = if soft {
                                soft_cut_taken.push(false);
                                let id = soft_cut_taken.len() - 1;
                                alternatives.push(ChoicePoint { trail_mark: bindings.mark(),
                                    next: Work::SoftElse { id, goals: else_goals } });
                                Term::Struct(MARK_SOFT_CUT.into(), vec![Term::Integer(id as i64)])
                            } else {
                                alternatives.push(ChoicePoint { trail_mark: bindings.mark(),
                                    next: Work::Resume(else_goals) });
                                Term::Struct(MARK_CUT.into(), vec![Term::Integer(base as i64)])
                            };
                            rest.push(PendingGoal { term: then, cut_barrier });
                            rest.push(PendingGoal { term: marker, cut_barrier });
                            rest.push(PendingGoal { term: condition, cut_barrier: base + 1 });
                            active = Some(Work::Resume(rest));
                        }
                        ("\\+", 1) | ("not", 1) => {
                            let base = alternatives.len();
                            alternatives.push(ChoicePoint { trail_mark: bindings.mark(),
                                next: Work::Resume(rest) });
                            let goals = vec![
                                PendingGoal { term: Term::atom("fail"), cut_barrier },
                                PendingGoal { term: Term::Struct(MARK_CUT.into(),
                                    vec![Term::Integer(base as i64)]), cut_barrier },
                                PendingGoal { term: args[0].clone(), cut_barrier: base + 1 },
                            ];
                            active = Some(Work::Resume(goals));
                        }
                        (marker, 1) if marker == MARK_CUT => {
                            let Some(barrier) = marker_index(&args[0], alternatives.len() + 1) else {
                                raise!(unknown_procedure(name, arity, &mut next_var));
                            };
                            alternatives.truncate(barrier);
                            active = Some(Work::Resume(rest));
                        }
                        (marker, 1) if marker == MARK_SOFT_CUT => {
                            let Some(id) = marker_index(&args[0], soft_cut_taken.len()) else {
                                raise!(unknown_procedure(name, arity, &mut next_var));
                            };
                            soft_cut_taken[id] = true;
                            active = Some(Work::Resume(rest));
                        }
                        (marker, 1) if marker == MARK_CATCH_EXIT => {
                            active = Some(Work::Resume(rest));
                        }
                        (marker, 2) if marker == MARK_COLLECT => {
                            let Some(id) = marker_index(&args[0], collectors.len()) else {
                                raise!(unknown_procedure(name, arity, &mut next_var));
                            };
                            collectors[id].push(resolve(&args[1], &bindings));
                        }
                        ("call", _) => {
                            let target = root(&args[0], &bindings);
                            let goal = match target {
                                Term::Var(_) => raise!(instantiation_error(&mut next_var)),
                                Term::Atom(name) if arity == 1 => Term::Atom(name),
                                Term::Atom(name) => Term::Struct(name, args[1..].to_vec()),
                                Term::Struct(name, mut inner) => {
                                    inner.extend_from_slice(&args[1..]);
                                    Term::Struct(name, inner)
                                }
                                other => raise!(type_error("callable", other, &mut next_var)),
                            };
                            rest.push(PendingGoal { term: goal, cut_barrier: alternatives.len() });
                            active = Some(Work::Resume(rest));
                        }
                        ("findall", _) => {
                            let id = collectors.len();
                            collectors.push(Vec::new());
                            let tail = if arity == 4 { args[3].clone() } else { Term::atom("[]") };
                            alternatives.push(ChoicePoint { trail_mark: bindings.mark(),
                                next: Work::Findall { id, result: args[2].clone(), tail,
                                    continuation: rest } });
                            let barrier = alternatives.len();
                            let goals = vec![
                                PendingGoal { term: Term::Struct(MARK_COLLECT.into(),
                                    vec![Term::Integer(id as i64), args[0].clone()]),
                                    cut_barrier: barrier },
                                PendingGoal { term: args[1].clone(), cut_barrier: barrier },
                            ];
                            active = Some(Work::Resume(goals));
                        }
                        ("catch", 3) => {
                            let id = catch_ids;
                            catch_ids += 1;
                            alternatives.push(ChoicePoint { trail_mark: bindings.mark(),
                                next: Work::Catch { id, catcher: args[1].clone(),
                                    recovery: args[2].clone(), continuation: rest.clone() } });
                            rest.push(PendingGoal { term: Term::Struct(MARK_CATCH_EXIT.into(),
                                vec![Term::Integer(id as i64)]), cut_barrier });
                            rest.push(PendingGoal { term: args[0].clone(),
                                cut_barrier: alternatives.len() });
                            active = Some(Work::Resume(rest));
                        }
                        ("throw", 1) => {
                            if matches!(root(&args[0], &bindings), Term::Var(_)) {
                                raise!(instantiation_error(&mut next_var));
                            }
                            raise!(args[0].clone());
                        }
                        ("halt", _) => {
                            let code = match args.first().map(|a| root(a, &bindings)) {
                                None => 0,
                                Some(Term::Integer(n)) => n as i32,
                                Some(Term::Var(_)) => raise!(instantiation_error(&mut next_var)),
                                Some(other) => raise!(type_error("integer", other, &mut next_var)),
                            };
                            return Err(SolveError::Halt(code));
                        }
                        ("phrase", _) => {
                            let body = root(&args[0], &bindings);
                            if matches!(body, Term::Var(_)) {
                                raise!(instantiation_error(&mut next_var));
                            }
                            let tail = if arity == 3 { args[2].clone() } else { Term::atom("[]") };
                            match dcg_body(&body, args[1].clone(), tail, &mut next_var) {
                                Ok(goal) => {
                                    rest.push(PendingGoal { term: goal, cut_barrier: alternatives.len() });
                                    active = Some(Work::Resume(rest));
                                }
                                Err(_) => raise!(type_error("callable", body, &mut next_var)),
                            }
                        }
                        ("assert", 1) | ("asserta", 1) | ("assertz", 1) => {
                            match term_to_clause(&args[0], &bindings, &mut next_var) {
                                Ok(clause) => {
                                    db.add(clause, name == "asserta");
                                    active = Some(Work::Resume(rest));
                                }
                                Err(ball) => raise!(ball),
                            }
                        }
                        ("retract", 1) | ("retractall", 1) | ("clause", 2) => {
                            let target = resolve(&args[0], &bindings);
                            let (head, body) = match (name, target) {
                                ("retract", Term::Struct(n, mut a)) if n == ":-" && a.len() == 2 => {
                                    let b = a.pop().expect("two");
                                    (a.pop().expect("two"), b)
                                }
                                ("clause", h) => (h, args[1].clone()),
                                (_, h) => (h, Term::atom("true")),
                            };
                            let (key_name, key_arity) = match &head {
                                Term::Var(_) => raise!(instantiation_error(&mut next_var)),
                                Term::Atom(n) => (n.clone(), 0),
                                Term::Struct(n, a) => (n.clone(), a.len()),
                                other => raise!(type_error("callable", other.clone(), &mut next_var)),
                            };
                            let indices = if name == "clause"
                                && !db.dynamic.contains_key(&(key_name.clone(), key_arity)) {
                                db.user_indices(&key_name, key_arity)
                            } else {
                                db.dynamic_entry(&key_name, key_arity).clone()
                            };
                            if name == "clause" {
                                let pair = Term::Struct("-".into(), vec![head, body]);
                                let candidates = indices.iter().map(|&i| {
                                    let fresh = fresh_clause(db.clause(i), &mut next_var);
                                    Term::Struct("=".into(), vec![pair.clone(), Term::Struct(
                                        "-".into(), vec![fresh.head.clone(), clause_body_term(&fresh)])])
                                }).collect();
                                rest.push(PendingGoal { term: disjunction(candidates), cut_barrier });
                                active = Some(Work::Resume(rest));
                                continue;
                            }
                            if name == "retract" {
                                // ISO retract/1 is non-deterministic: one
                                // alternative per clause in the logical
                                // update view taken at the call.
                                let candidates = indices.iter().map(|&i| Term::Struct(
                                    MARK_RETRACT.into(), vec![Term::Integer(i as i64),
                                        head.clone(), body.clone()])).collect();
                                rest.push(PendingGoal { term: disjunction(candidates), cut_barrier });
                                active = Some(Work::Resume(rest));
                                continue;
                            }
                            let mut removed = Vec::new();
                            for &i in &indices {
                                let fresh = fresh_clause(db.clause(i), &mut next_var);
                                let mark = bindings.mark();
                                if unify(&head, &fresh.head, &mut bindings, 0) {
                                    removed.push(i);
                                }
                                bindings.undo_to(mark);
                            }
                            db.dynamic_entry(&key_name, key_arity).retain(|i| !removed.contains(i));
                            active = Some(Work::Resume(rest));
                        }
                        (marker, 3) if marker == MARK_RETRACT => {
                            let Some(index) = marker_index(&args[0], usize::MAX)
                                .filter(|&i| db.has_clause(i)) else {
                                raise!(unknown_procedure(name, arity, &mut next_var));
                            };
                            let Some((key_name, key_arity)) = db.clause(index).head.functor()
                                .map(|(n, a)| (n.to_string(), a)) else { continue };
                            if !db.dynamic_entry(&key_name, key_arity).contains(&index) { continue; }
                            let fresh = fresh_clause(db.clause(index), &mut next_var);
                            let mark = bindings.mark();
                            if unify(&args[1], &fresh.head, &mut bindings, 0)
                                && unify(&args[2], &clause_body_term(&fresh), &mut bindings, 0)
                            {
                                db.dynamic_entry(&key_name, key_arity).retain(|&i| i != index);
                                active = Some(Work::Resume(rest));
                            } else {
                                bindings.undo_to(mark);
                            }
                        }
                        // Only a forged internal marker (an atom built with
                        // U+0001 and an unexpected arity) can reach here.
                        _ => raise!(unknown_procedure(name, arity, &mut next_var)),
                    }
                    continue;
                }

                let no_clauses = Vec::new();
                let clauses = match &snapshot {
                    Some(list) => list,
                    None => {
                        let entry = cached.take().expect("non-dynamic signatures are cached");
                        if let Dispatch::Builtin = entry {
                            let mut ctx = Ctx { bindings: &mut bindings, next_var: &mut next_var,
                                ops: &program.ops };
                            match builtins::call_builtin(&mut ctx, name, args) {
                                Some(result) => {
                                    match result {
                                        Ok(Outcome::True) => active = Some(Work::Resume(rest)),
                                        Ok(Outcome::False) => {}
                                        Ok(Outcome::Alternatives(goals)) => {
                                            rest.push(PendingGoal { term: disjunction(goals), cut_barrier });
                                            active = Some(Work::Resume(rest));
                                        }
                                        Err(ball) => raise!(ball),
                                    }
                                    continue;
                                }
                                // Not a Rust builtin: Prolog library or unknown.
                                None => *entry = Dispatch::Clauses(db.library_indices(name, arity)),
                            }
                        }
                        match entry {
                            Dispatch::Clauses(list) => list,
                            Dispatch::Builtin | Dispatch::Control => &no_clauses,
                        }
                    }
                };
                #[cfg(feature = "choicepoint-profile")]
                profile_update(|p| p.user_predicate_dispatches += 1);
                if clauses.is_empty() {
                    if is_dynamic { continue; }
                    raise!(unknown_procedure(name, arity, &mut next_var));
                }
                // Capture the invocation's caller alternatives BEFORE
                // pushing this predicate's alternative clauses.
                let invocation_barrier = alternatives.len();
                let mark = bindings.mark();
                let continuation = if clauses.len() > 1 && !rest.is_empty() {
                    #[cfg(feature = "choicepoint-profile")]
                    profile_update(|p| p.shared_continuation_anchors += 1);
                    ClauseContinuation::Shared(Arc::new(rest))
                } else {
                    ClauseContinuation::Owned(rest)
                };
                for &index in clauses.iter().skip(1).rev() {
                    alternatives.push(ChoicePoint {
                        trail_mark: mark,
                        next: Work::TryClause {
                            goal: goal_value.clone(), clause_index: index,
                            continuation: continuation.copy_for_choice(), invocation_barrier,
                        },
                    });
                    #[cfg(feature = "choicepoint-profile")]
                    profile_update(|p| {
                        p.clause_choices_pushed += 1;
                        p.maximum_pending_choices = p.maximum_pending_choices.max(alternatives.len());
                    });
                }
                let first = clauses[0];
                active = Some(Work::TryClause {
                    goal: goal_value, clause_index: first,
                    continuation, invocation_barrier,
                });
            }
        }
    }
    Ok(solutions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::{parse_program, parse_query};

    fn answers(program: &str, query: &str) -> Vec<Solution> {
        let program = parse_program(program).unwrap();
        let query = parse_query(query, program.next_var).unwrap();
        solve(&program, &query, Limits::default()).unwrap()
    }

    #[test]
    fn ancestors_backtrack_in_source_order() {
        let src = "parent(ada,noah). parent(noah,mei). \
            ancestor(X,Y):-parent(X,Y). \
            ancestor(X,Y):-parent(X,Z),ancestor(Z,Y).";
        let found = answers(src, "ancestor(ada,Who).");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].bindings[0], ("Who".into(), "noah".into()));
        assert_eq!(found[1].bindings[0], ("Who".into(), "mei".into()));
    }

    #[test]
    fn list_member_and_append() {
        let member = "member(X,[X|_]). member(X,[_|T]):-member(X,T).";
        let found = answers(member, "member(V,[a,b,c]).");
        let vals: Vec<_> = found.iter().map(|x| x.bindings[0].1.as_str()).collect();
        assert_eq!(vals, ["a", "b", "c"]);
        let append = "append([],Ys,Ys). \
          append([X|Xs],Ys,[X|Zs]):-append(Xs,Ys,Zs).";
        let found = answers(append, "append([a,b],[c],Out).");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bindings[0], ("Out".into(), "[a,b,c]".into()));
    }

    #[test]
    fn repeated_variables_and_local_clause_scopes() {
        let found = answers("pair(a,a). pair(a,b).", "pair(X,X).");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bindings[0].1, "a");
        let found = answers("a(X):-b(X). b(z). b(k).", "a(Who).");
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn equality_inequality_and_occurs_check() {
        assert_eq!(answers("", "X = f(a), X \\= f(b).").len(), 1);
        assert_eq!(answers("", "X = f(X).").len(), 0);
        assert_eq!(answers("", "X = a, X \\= a.").len(), 0);
        assert_eq!(answers("", "true.").len(), 1);
        assert_eq!(answers("", "fail.").len(), 0);
    }

    #[test]
    fn depth_first_choice_limit_and_budget() {
        let p = parse_program("nat(z). nat(s(X)):-nat(X).").unwrap();
        let q = parse_query("nat(V).", p.next_var).unwrap();
        let result = solve(&p, &q, Limits { max_steps: 100, max_solutions: 3 }).unwrap();
        assert_eq!(result.len(), 3);
        let q = parse_query("loop.", p.next_var).unwrap();
        assert!(matches!(solve(&p, &q, Limits::default()),
                         Err(SolveError::UnknownPredicate(_, 0))));
        let p = parse_program("loop:-loop.").unwrap();
        let q = parse_query("loop.", p.next_var).unwrap();
        assert!(matches!(solve(&p, &q, Limits {max_steps: 10, max_solutions: 1}),
                         Err(SolveError::StepBudgetExceeded(10))));
    }

    #[test]
    fn floats_and_failure_rollback() {
        assert_eq!(answers("f(-0.0). f(0.0).", "f(X).").len(), 2);
        assert_eq!(answers("p(f(a,a)). p(f(a,b)).", "p(f(X,X)).").len(), 1);
        assert_eq!(answers("", "X = 1, X = 2.").len(), 0);
    }
    #[test]
    fn undo_trail_restores_partial_compound_unification() {
        let mut store = BindingStore::default();
        let before = store.mark();
        let pattern = Term::Struct("pair".into(), vec![Term::Var(100), Term::Var(100)]);
        let value = Term::Struct("pair".into(),
            vec![Term::Atom("a".into()), Term::Atom("b".into())]);
        assert!(!unify(&pattern, &value, &mut store, 0));
        assert_eq!(store.trail.len(), 1);
        assert!(store.values.contains_key(&100));
        store.undo_to(before);
        assert_eq!(store.mark(), before);
        assert!(store.values.is_empty());
    }

    #[test]
    fn trail_preserves_bindings_before_a_later_checkpoint() {
        let mut store = BindingStore::default();
        assert!(unify(&Term::Var(0), &Term::Var(1), &mut store, 0));
        let saved = store.mark();
        assert!(unify(&Term::Var(1), &Term::Atom("a".into()), &mut store, 0));
        assert_eq!(root(&Term::Var(0), &store), Term::Atom("a".into()));
        store.undo_to(saved);
        assert_eq!(root(&Term::Var(0), &store), Term::Var(1));
        assert!(!store.values.contains_key(&1));
        store.undo_to(0);
        assert_eq!(root(&Term::Var(0), &store), Term::Var(0));
    }

    #[test]
    fn not_unifiable_probe_never_commits_partial_bindings() {
        let p = parse_program("").unwrap();
        let q = parse_query("(X=f(A), X \\= f(b); X=g(c)).", p.next_var).unwrap();
        let result = solve(&p, &q, Limits::default()).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].bindings[0], ("X".into(), "g(c)".into()));
    }

}
