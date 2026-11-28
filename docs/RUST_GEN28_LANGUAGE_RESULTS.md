# Generation 28 — Rust-native language surface: results

**Date:** 28 November 2026. **Verdict:** The standalone Rust engine now
reads standard operator syntax and executes if-then-else, soft-cut,
negation, `call/N`, `catch/throw` with ISO error terms, `findall`,
`bagof`/`setof`, a dynamic clause database, DCGs, integer/float arithmetic
and more than 100 builtin and library predicates. On a frozen **192-case**
differential against live **SWI-Prolog 9.0.4** it matches **188/192**
complete ordered outputs; the **4** divergences were each recorded as
expected, with a reason. **Every historical gate re-run unchanged**
(264 + 241 + 165 + 149 exact-output cases, 12 profile-counter cases, the
Gen25 upstream SWI oracle). No C bridge or WAM was introduced.

This is **not** full ISO or GNU Prolog. See *Limitations*.

## Claim and evidence ledger

| Claim | Witness | Result |
|---|---|---|
| Previously supported programs keep their exact behaviour | Gen18→candidate 264-case exact stdout/stderr/exit (Gen25 script); Gen17→candidate 241-case goal-stack differential; Gen16→candidate 165-case shared-continuation differential; snapshot→candidate 149-case trail differential | 264/264, 241/241, 165/165, 149/149 |
| Internal choicepoint accounting is unchanged for old programs | Exact `choicepoint-profile` unit tests and 12-case probe | All pass |
| Original upstream `likes.pl` still matches SWI | Gen25 `verify_original.py` + `validate_gen25.py` | 12/12, PASS |
| New language surface agrees with an independent implementation | 192 frozen cases vs SWI-Prolog 9.0.4, variable names normalised | 188/192; 4 preregistered divergences, 0 unexpected |
| New features hold on both native ABIs | `cargo test --all-targets`, default and profile feature, ELF64 and i686 | 85/85 and 91/91 per ABI (62 before) |
| The engine does not panic on combinations of the new constructs | Seeded test, 1,500 random compositions of 46 goal fragments with `,` `;` `->` `\+` `*->` | No panic |
| No hot-path slowdown for Horn programs | Gen18 solve-only harness, candidate vs pre-change head `e541690`, 5 cases × 480 interleaved samples | Quietest of 3 runs: all within ±3.4%; noisier runs swung −24%…+51% in both directions (see *Performance*) |

## SWI differential (192 cases)

Corpus: `tests/rust_gen28_language/cases.py` (10 programs). The per-case
outcomes are in
[`gen28_swi_differential.csv`](../tests/rust_gen28_language/results/gen28_swi_differential.csv).

| Area | Cases |
|---|---:|
| Operator syntax, user operators and the term writer | 23 |
| Arithmetic and arithmetic errors | 24 |
| Control constructs | 22 |
| Exceptions | 16 |
| All-solutions and aggregates | 17 |
| Clause database | 12 |
| DCGs | 7 |
| Term inspection and construction, standard order | 18 |
| Atoms and characters | 13 |
| Library list predicates | 25 |
| Output (`write` family, `format/1,2`, `tab/1`) | 9 |
| Classic family program (Horn clauses with negation) | 6 |
| **Total** | **192** |

Normalisation is limited to renaming fresh variables (`_G123`, `_123` →
`_V1`, …, per line) and reducing reader errors to the class `SYNTAX`.
The driver reads with `double_quotes=codes` (the ISO/GNU default).

### The four divergences (expected, documented)

| Query | gprolog-rs | SWI-Prolog 9.0.4 | Reason |
|---|---|---|---|
| `exclude([X] >> (X > 2), [1,2,3], L).` | existence error | `L = [1,2]` | `library(yall)` lambdas are not implemented |
| `X = [a,b\|c], Y = '[]', Z = [].` | `Y = []` | `Y = '[]'` | SWI 7+ separates `[]` from `'[]'`; ISO/GNU do not |
| `X = f(X).` | `false.` | rational tree | Occurs check on by design (finite terms) |
| `catch(atom_length(f(x), L), error(E, _), true).` | `type_error(atomic, f(x))` | `type_error(text, f(x))` | Error-term detail differs; both are `type_error` |

### Bugs found during development and fixed

The differential corrected the candidate before it was frozen. These
changes were made before the final run: (1) a prefix operator whose
priority is above the context maximum (`X = \+a`) is now a syntax error,
as in SWI, instead of being accepted; (2) `retract/1` is non-deterministic;
(3) `~e` prints a C-style signed two-digit exponent; (4) a bare operator
atom is not bracketed at the top of an answer (`O = <`); (5) `min/max` on
a mixed int/float tie return the float, as in SWI; (6) floats outside
`[1e-4, 1e15)` are written `1.5e-7` / `1.0e+15`. The first harness run
also had a driver bug (SWI did not load the program) that made every
SWI result an exception. It was fixed before any engine change was judged.

## Deliberate behaviour changes for previously accepted input

None of these is covered by the 264/241/165/149 historical cases. All of
them pass unchanged.

* **Deep terms are exact now.** Gen27 unification and the occurs check
  *failed* past nesting depth 256, so binding a variable to a list of
  more than about 256 elements failed. Answers longer than 256 list
  cells were printed as `<list-depth-limit>`. Both now continue with an
  explicit stack and print in full.
* **ISO reading of signs.** `+1` used to lex as the integer `1`; it is now
  `+(1)`. `-1` (no layout) is still the integer. In infix position,
  `X-1` is `-(X, 1)`.
* **Writer.** Unquoted symbolic atoms (`+`, `:-`) are no longer quoted.
  Operator terms are written with operators. Floats outside
  `[1e-4, 1e15)` use exponent notation.
* **Calling a variable or a number.** Calling an unbound variable now
  raises a catchable `instantiation_error` instead of
  `unsupported callable goal: _G…`. A number still reports
  `unsupported callable goal` when uncaught.
* **New predicates exist.** A query that called, for example,
  `append/3` without defining it used to fail with `unknown predicate`.
  It now uses the library definition. User definitions still take
  precedence.

## Upstream source cohorts (Gen26/Gen27)

With the operator parser and directive handling, these original files now
load (parse plus `true.`; this says nothing about their libraries):

| Source | Gen27 Rust | Gen28 Rust |
|---|---|---|
| `swi/demo/likes.pl` | accepted | accepted |
| `swi/tests/core_lang/test_list.pl` | rejected | **accepted** |
| `swi/tests/core_lang/test_unify.pl` | rejected | rejected: SWI-only `f()` zero-argument compound |
| `swi/tests/core_lang/test_bags.pl` | rejected | rejected: SWI-only digit groups `10 000` |
| `scryer/…/least_time.pl`, `plres.pl`, `echo_server.pl` | rejected | **accepted** syntactically. Their `library(...)` imports are ignored, so this is *not* execution |
| `rust_demo_coverage/upstream/unicode.pl`, `trace.pl` | rejected | **accepted** |
| `rust_demo_coverage/upstream/colours.pl` | rejected | rejected: SWI rationals `1r3` |

The single plunit test body in `test_list.pl` (`memberchk` unbinding after
a failed unification) gives the asserted `X == y` when run directly via
`clause(test(N, C), B), call(B), call(C).` plunit itself is not available.

## Performance

The Gen18 harness (`tests/rust_choicepoint/bench_continuations.rs`) was
built against the candidate and the immutable pre-change head. In 3
complete runs of 480 interleaved samples per case on this shared
container, the quietest run gave builtin_r128 +3.3%, single_clause_r128
−3.4%, t16_r64 −0.6%, t1_r1 +2.7%, t16_r64_all16 +0.5%. The other two runs
moved by −24% to +51% in both directions, and a control run in which
the pre-change head was compared with Gen17 failed the Gen18 gate too.
So this environment cannot resolve differences below about 5%. Two real
costs were found and removed during development: a per-call `String`
allocation for builtin-override checks, and a per-call control-construct
name match. Both decisions are now made once per signature. The GitHub
runners' Gen17/Gen18 benchmark workflows remain the authoritative timing
gate.

**Correction after the first CI run.** On the first PR run, the Gen17→Gen18
ELF64 gate rejected the candidate: `t1_r1` (one fact, one goal) was
**−16.4%, 0/5 wins**, where the pre-change head had measured −1.4%.
Deterministic callgrind instruction counts traced the cause. The built-in
Prolog library was parsed on the first `solve()`, and its long-lived
allocations made later `malloc`/`free` calls costlier, even for
programs that never call a library predicate. A per-signature
control-name comparison added a little more. The library is now loaded
only when a call first falls through to it, and control detection
dispatches on the first byte and arity. Per tiny solve, the instruction
excess over the pre-change head fell from +512 to +172 (about +2.5%).
A tight 200,000-solve wall-clock loop now measures 376 → 382 ns.

**Second correction (i686).** The next run passed on ELF64, but on i686
both the Gen17 and the Gen16 gates rejected `t16_r1` (16 facts, first
answer only): **2.2 → 3.5 µs, 0/5 wins**. The tight loop showed no
difference. Reproducing the gates' 3-warm-up/4-sample protocol showed
that the same number of allocations had become far more expensive. The
cause was the new inline `Catch`/`Findall` variants, which enlarged every
`ChoicePoint` from 48 to 72 bytes on i686 (96 → 144 on x86-64). At
capacity 8, the choice stack's buffer then fell outside glibc's per-thread
cache. Both frames are now boxed, which restores the original sizes. Two
smaller allocation-churn sources were also removed: the default operator
table is now a shared static and is copied only when `op/3` changes it,
and the control-construct handler runs out of line. The local i686 gate
scripts then passed: Gen17→candidate `t16_r1` −0.5%, Gen16→candidate
`t16_r1_first` +10.5%, no kills.

## Limitations (what is still missing)

Bignums (integer overflow raises `evaluation_error(int_overflow)`),
rationals, strings as a distinct type, streams and `read/1`, real module
namespaces (a module file's predicates share one namespace; `use_module`
is ignored), `initialization/1` execution (recorded, not run), `yall`,
global variables, tabling, attributed
variables and CLP(FD), cyclic terms, garbage collection and the WAM.
`write/1` output is emitted during the search while answers are printed
afterwards, so with several solutions side output is not interleaved with
answers as an interactive top level would show it.

## Evidence tags

**M**: the 192-case SWI agreement, the four historical differentials and
both-ABI test results on this runner. **H**: generalisation to arbitrary
Prolog programs and to timing on other hardware. **R**: none retracted.
