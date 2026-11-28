# 侘未来 / gprolog-rs — Rust-native vertical slice

**Rust is the runtime. No C engine. No permanent interoperability layer.**

This experimental executable is an initial direct rewrite, **not full GNU
Prolog compatibility**. It contains its own source tokenizer, AST parser,
finite-term unifier, clause instantiation, depth-first backtracking,
solution rendering and command-line entrypoint. It is independent of the
earlier Rust C-ABI float-decimal experiment and can run without building
any part of the historical GNU Prolog source tree.

## Build and try

```sh
cargo +1.85.1 test --manifest-path rust/gprolog-native/Cargo.toml
cargo +1.85.1 run --manifest-path rust/gprolog-native/Cargo.toml -- \
  rust/gprolog-native/examples/ancestors.pl 'ancestor(ada,Who).'
cargo +1.85.1 run --manifest-path rust/gprolog-native/Cargo.toml -- \
  rust/gprolog-native/examples/lists.pl 'append([a,b],[c],Out).'
```

Expected ancestor answers: `Who = noah.` then `Who = mei.`.
Expected append answer: `Out = [a,b,c].`

## What works now

- **Reader:** an operator-precedence parser over the standard ISO/GNU
  operator table, changed by `op/3` directives while a file is read;
  quoted atoms with escapes, `0'c`, `0x`/`0o`/`0b` integers, i64 integers,
  finite f64 floats, `"text"` as code lists, `{}`/1, lists, nested block
  comments, SWI-style Unicode identifiers and solo symbol atoms, and DCG
  rules (`-->`) translated at read time.
- **Directives:** `op/3`, `dynamic/1` and `module/2` (exported operators)
  are applied. `use_module`, `ensure_loaded`, `discontiguous`, `multifile`
  and similar declarations are accepted and ignored. Other directives,
  such as `initialization/1`, are recorded in `Program::directives` but
  are not executed.
- **Control:** conjunction, disjunction, invocation-scoped cut,
  if-then(-else) `->`, soft-cut `*->`, negation `\+`/`not/1`, `call/1..N`
  (opaque to cut), `catch/3` and `throw/1`, `findall/3,4`, `forall/2`,
  `once/1`, `ignore/1`, `halt/0,1`.
- **Errors:** ISO-shaped `error(Formal, Context)` balls, such as
  `instantiation_error`, `type_error/2`, `evaluation_error/1` and
  `existence_error(procedure, PI)`. They can all be caught. An uncaught
  ball is reported on stderr with exit status 2.
- **Arithmetic:** `is/2` and comparison, using checked i64 (overflow is an
  error, there are no bignums) and finite f64. The usual ISO and SWI
  functions are available (`//`, `mod`, `rem`, `div`, `**`, `^`, bit
  operations, `min`/`max`, rounding, trigonometry, `sqrt`/`exp`/`log`).
- **Terms and atoms:** standard order (`==`, `@<`, `compare/3`, `msort`,
  `sort/2,4`, `keysort`), `=@=`, type tests, `functor/arg/=../copy_term`,
  `term_variables`, `atom_codes/chars/length/concat`, `sub_atom/5`,
  `char_code`, `number_codes`, `atom_number`, `atomic_list_concat/2,3`,
  `upcase_atom`, `term_to_atom`.
- **Database:** `assert/asserta/assertz`, non-deterministic `retract/1`,
  `retractall/1` and `clause/2`, all under the logical update view.
- **Library (in Prolog):** `append`, `member(chk)`, `length`, `reverse`,
  `nth0/nth1`, `last`, `between`, `numlist`, `select`, `permutation`,
  `msort`, `sum/max/min_list`, `delete`, `subtract`, `union`,
  `intersection`, `list_to_set`, `flatten`, `maplist/2..5`, `foldl/4,5`,
  `include/exclude/partition`, `pairs_*`, `bagof/setof` (with `^`),
  `aggregate_all/3`. A user definition of the same name and arity takes
  precedence.
- **Output:** `write`, `print`, `writeq`, `write_canonical`, `nl`, `tab`,
  `put_char`, and `format/1,2` with `~w ~p ~q ~a ~d ~f ~e ~g ~s ~c ~n ~~`.
  Answers are written with operators, as `writeq` writes them.
- Finite-term occurs check **enabled**, explicitly not GNU Prolog's
  rational-tree default. User-controlled limits on search steps and
  solutions, with errors instead of silent resource exhaustion.
- Rust-only implementation: no `dlopen`, `libgprolog`, `gcc` or
  external Rust crate in the live interpreter.

## Not yet implemented

Bignums and rationals, strings as a distinct type, streams and
`read/1`, real module namespaces, execution of `initialization/1`,
`library(yall)`, global variables, tabling, cyclic terms, attributed
variables, constraints and the finite-domain solver, the WAM, native code
generation, garbage collection, foreign predicates, and full
bootstrap/compatibility tests.

This first proof of executability must not be confused with a completed
rewrite. The C GNU Prolog implementation remains an *offline test oracle*,
not a hidden execution dependency. See
[direct rewrite decision](../../docs/RUST_NATIVE_REWRITE.md).

Dual license: LGPL-3.0-or-later OR GPL-2.0-or-later. Historic GNU Prolog
material and authorship remain governed by root `COPYING`.


## The new control-flow path

The example program at examples/control.pl exercises both commitment
and choices created after commitment:

- Run query commit(X). to obtain X = a. only, even though other
  clauses and choices exist.
- Run query late(X). to obtain X = a. followed by X = b.,
  since those choices were created **after** the cut.
- Run query outer(X). to obtain left, left, right, right:
  the cut inside inner/1 does not erase outer/1's alternatives.

The directly executed tests and their expectations are in
tests/control.rs and tests/cli.rs. Consult the frozen operational
protocol at ../../docs/RUST_NATIVE_CONTROL.md and bounded measurements
in ../../docs/RUST_NATIVE_CONTROL_AUDIT.json.

**Representation boundary (updated):** the engine now keeps a single
mutable Rust binding map with a LIFO undo trail and deferred choice
frames recording exact trail checkpoints. It no longer clones the
substitution map for each branch. The original control-flow audit
described the earlier, snapshot-based implementation.

See ../../docs/RUST_NATIVE_TRAIL_PROTOCOL.md and
../../docs/RUST_NATIVE_TRAIL_AUDIT.json. This is NOT a WAM term heap:
AST terms remain separately owned. Full term-cell allocation,
garbage collection, attributed constraints and compiled WAM execution
are still Rust implementation obligations. No C fallback.

## Generation 14 — demand-cached predicate signatures

The standalone Rust solver now builds a per-`solve` cache **only after a
user-defined predicate signature is requested**. The first request gathers
the exact source-ordered matching indices; subsequent calls reuse them.
All clause candidates still pass through unchanged `TryClause` and undo-
trail execution, so this is not first-argument indexing or a WAM heap.

The initial **eager** global catalogue was retired after a benchmark
regression. Its corrected demand cache reduced direct `solve()` time on
the fixed 10,000-distractor/96-call synthetic experiment by 94.33% on
ELF64 and 93.18% on i686 ELF32 relative to immutable Generation 13.
The tiny-program control regressed on i686 by 10.57%. Neither result
generalizes to real Prolog applications. See
[the correction and evidence ledger](../../docs/RUST_NATIVE_DISPATCH_CORRECTION.md).

## Generation 28 — from a Horn subset to core Prolog

`examples/language.pl` tours the new surface (`'demo.'`). Its output is
byte-identical to SWI-Prolog 9.0.4. A frozen 192-case differential against
SWI matches 188/192; the four documented divergences, the historical
regression results and the limitations are in
[Generation 28 results](../../docs/RUST_GEN28_LANGUAGE_RESULTS.md).

## Generations 16–18 — measured native Rust execution costs

**Generation 16 (feature-only profiler):** the T=16 matching heads / R=64
straight-line first-answer workload creates 960 clause alternatives and
clones 30,240 continuation goal-elements, yet resumes none of those
alternatives. These are logical operation counts, not heap bytes or time.

**Generation 17 (shared immutable clause continuations):** an internal
`Arc<Vec<PendingGoal>>` representation reduced actual cloned
continuation elements in that fixed case to 2,016. Frozen Gen16→17
ELF64/i686 solve-only timings improved roughly 89% for that case,
though a two-clause control regressed slightly. See
[Generation 17 results](../../docs/RUST_NATIVE_SHARED_CONTINUATIONS_RESULTS.md).

**Generation 18 (reversed goal stack):** storing the remaining goal
sequence in reverse permits `Vec::pop()` instead of rebuilding the
suffix on every Resume step. On two preregistered R=128 workloads,
solve-only medians fell 29.56%/28.02% (builtin, ELF64/i686) and
29.64%/23.22% (single clause, ELF64/i686), against immutable Gen17.
All 241 complete output differential cases per ABI passed. Smaller
and deep-term controls improved much less, and some short i686
controls regressed by around 3%. Full [protocol](../../docs/RUST_NATIVE_REVERSED_GOAL_STACK_PROTOCOL.md),
[results](../../docs/RUST_NATIVE_REVERSED_GOAL_STACK_RESULTS.md) and
[source identity correction](../../docs/RUST_NATIVE_REVERSED_GOAL_STACK_CORRECTION.md).

These bounded synthetic tests do **not** establish full ISO/GNU Prolog
language conformance, a compiled WAM or general-application speedups.
