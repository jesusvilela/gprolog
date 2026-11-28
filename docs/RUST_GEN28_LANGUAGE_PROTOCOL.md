# Generation 28 — Rust-native language surface: protocol

**Date:** 28 November 2026. **Kind:** capability generation (interpreter
changes), unlike Generations 19–27, which were audits.

## Question

Can the standalone Rust engine move from a finite Horn-clause subset to a
usable core Prolog — operator syntax, if-then-else, negation, arithmetic,
exceptions, all-solutions, a clause database and DCGs — **without**
changing any previously supported behaviour and without a C bridge?

## What changes (live code)

| Layer | File | Change |
|---|---|---|
| Reader | `rust/gprolog-native/src/syntax.rs` | Operator-precedence parser over a mutable ISO/GNU-style table; `op/3`, `dynamic/1` and module/`use_module` declarations applied at read time; `0'c`, `0x/0o/0b`, escapes, `"codes"`, `{}`; SWI-style Unicode identifiers and solo symbol atoms; DCG translation. |
| Engine | `rust/gprolog-native/src/engine.rs` | If-then-else, soft-cut (`*->`), `\+`, `call/N`, `catch/3`/`throw/1` with ISO error terms, `findall/3,4`, `assert{,a,z}/1`, non-deterministic `retract/1`, `retractall/1`, `clause/2`, `phrase/2,3`, `halt/0,1`; per-signature dispatch cache (control / user clauses / builtin / library); unifier and occurs check fall back to an explicit stack past depth 256 instead of failing. |
| Builtins | `rust/gprolog-native/src/builtins.rs` (new) | Checked i64 + finite f64 arithmetic, standard order, type tests, `functor/arg/=../copy_term`, atoms and codes, sorting, `format/1,2`, `write`-family and an operator-aware writer. |
| Library | `rust/gprolog-native/src/library.pl` (new) | Lists, `between/3`, `maplist`, `foldl`, `bagof/setof`, `aggregate_all/3`, … written in Prolog; used only when the user program defines no clause for the same signature. |

User clauses take precedence over Rust builtins and library predicates for
the same name/arity (so historical programs that define `append/3` or
`member/2` keep their own definitions); control constructs cannot be
redefined or asserted.

## Preregistered gates

1. **Historical behaviour, unchanged.** The 264-case Gen18 exact
   stdout/stderr/exit regression (Gen25 script), the 241-case Gen17
   goal-stack differential, the 165-case Gen16 shared-continuation
   differential, the 149-case trail-vs-snapshot differential, the exact choicepoint
   profile counters and the Gen25 upstream `likes.pl` SWI oracle must all
   pass with the candidate.
2. **Existing native tests.** All prior unit/integration tests pass on
   ELF64 and i686, default and `choicepoint-profile` builds. One prior
   assertion — that `p :- true -> fail.` is a *syntax error* — encoded the
   old boundary and is inverted (documented in the test).
3. **New native tests** (`tests/language.rs`) on both ABIs, including a
   seeded no-panic combination test over control constructs and builtins.
4. **Independent semantics.** A frozen 192-case differential
   (`tests/rust_gen28_language/cases.py`) against live **SWI-Prolog
   9.0.4**. The comparison normalises variable *names* only. The gate
   passes only if the mismatch set **equals** the preregistered expected
   set in `differential.py` — a new divergence *or* an unexpectedly fixed
   one fails.
5. **No hot-path regression.** Candidate vs. the immutable pre-change head
   (`e541690`) on the Gen18 solve-only harness, interleaved, many samples.

## Kill / stop rules

* Any historical exact-output change, profile-counter change or panic is
  a kill.
* A divergence from SWI is either fixed or recorded as a documented
  expected mismatch with its reason; cases are never removed to pass.
* Out of scope (stop): bignums, rationals, strings as a type, streams,
  real module namespaces, attributed variables, CLP(FD), tabling, a WAM,
  garbage collection.
