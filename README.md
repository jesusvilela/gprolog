<div align="center">

![gprolog — original Wabi-Futurist illustration of Prolog search and backtracking](assets/gprolog-wabi-futurism.svg)

<sub>侘未来 / WABI-FUTURISM · LOGIC / NATIVE CODE / CONSTRAINTS</sub>

# gprolog

### the quiet logic.

*A small query. A whole search space.*

**Old soul. Native spine. New questions. Exact answers.**

</div>

---

## 現在 / A Rust-native future

**The direction changed on 17 November 2026.** Rather than growing a
permanent C/Rust interoperability layer, this fork now develops a
**self-contained Rust Prolog runtime** as its primary forward
implementation. The original GNU Prolog/C distribution is preserved
for historical continuity and *offline differential tests*, not as a
dependency of the new executable.

The first runnable system is [gprolog-rs](rust/gprolog-native/README.md):
a Rust lexer, parser, Horn-clause interpreter, unifier and depth-first
search engine. From the repository root:

```sh
cargo +1.85.1 test
cargo +1.85.1 run -- rust/gprolog-native/examples/ancestors.pl 'ancestor(ada,Who).'
```

The initial [ELF64/i686 native CI](https://github.com/jesusvilela/gprolog/actions/runs/44052988720) has passed **20/20 unit/integration/metamorphic tests per ABI**, including deterministic parser stress cases. This is a working *finite Horn-clause subset*, not full GNU Prolog. Read the [exact evidence and remaining obligations](docs/RUST_NATIVE_AUDIT.json).

The standalone Rust engine now also implements **semicolon disjunction,
parenthesized goal groups, and invocation-scoped cut**, with the 10
control-scope and two black-box CLI additions tested on both Linux
ABIs. The [control protocol](docs/RUST_NATIVE_CONTROL.md) and [claim-level evidence](docs/RUST_NATIVE_CONTROL_AUDIT.json) documents
nested-call pruning, cut-and-failure, answer order and the known
semantic boundaries.

**Rust-owned trail, without a portability scaffold.** The
[trail-backed engine](docs/RUST_NATIVE_TRAIL_PROTOCOL.md) replaces
per-choice substitution-map copies with a single mutable Rust binding
store, an undo trail and lazy choicepoint continuations.
On ELF64 and i686 ELF32, **45/45 native Rust tests passed per ABI**.
Against the pinned [pre-trail Rust baseline](https://github.com/jesusvilela/gprolog/commit/2f4c7b9346c7bcdfcd177907049f67cfe957f4d4),
the new binary matched **149/149 complete CLI program/query results**,
including 128 seeded representation attacks. The
[typed trail evidence ledger](docs/RUST_NATIVE_TRAIL_AUDIT.json)
preserves the failures, controls and raw observations.

On a synthetic 20,000-fact source retrieving 256 answers, five paired
runs **within each native ABI** produced the following descriptive
medians (prior Rust snapshot / new trail+lazy engine):

| ABI | Wall time | Peak resident memory |
|---|---|---|
| ELF64 | 22.62 / 16.51 ms | 16,492 / 14,200 KiB |
| i686 ELF32 | 14.37 / 8.62 ms | 9,980 / 8,480 KiB |

Both ABIs also matched **149/149 exact ordered CLI outputs** against
the pinned snapshot reference. These numbers do not isolate trailing
from lazy clause evaluation, nor establish broad Prolog performance.
The earlier ELF64 result (20.99 / 15.03 ms) is retained in the
audit's raw historical record rather than averaged across runners.

**On-demand predicate signature memoization (Generation 14).** After a failed eager-index benchmark, the Rust engine now caches the ordered clause indices **only for signatures actually called** during a solve. On a preregistered synthetic query with 10,000 unrelated heads and 96 target calls, identical external Rust harnesses recorded **1.344 ms -> 0.076 ms (94.33% less solve time) on ELF64** and **1.512 ms -> 0.103 ms (93.18% less) on i686 ELF32**, relative to the immutable Generation 13 baseline. These are 20-sample, solve-only medians per ABI; they do not include parsing, and they do **not** establish universal speedups. The tiny-program control regressed by **10.57% on i686**. Full negative results, controls, per-ABI raw artifact references, and the correction history are in [Generation 14 correction ledger](docs/RUST_NATIVE_DISPATCH_CORRECTION.md). No C bridge or WAM is introduced.

**From Horn subset to core Prolog (Generation 28).** The Rust engine now reads standard **operator syntax** (with `op/3`, DCG rules and SWI-style Unicode identifiers) and executes **if-then-else, soft-cut, negation, `call/N`, `catch/throw` with ISO error terms, `findall`/`bagof`/`setof`, `assert`/`retract`, checked integer and float arithmetic** and more than 100 builtin and library predicates:

```sh
cargo +1.85.1 run -- rust/gprolog-native/examples/language.pl 'demo.'
```

On a frozen **192-case differential against live SWI-Prolog 9.0.4** it matches **188/192** complete ordered outputs. Each of the four divergences was preregistered and explained: yall lambdas are not implemented, `'[]'` and `[]` are the same atom (ISO), the occurs check is on, and one error term differs in detail. Every historical gate was re-run with unchanged results: **264/264** Gen18, **241/241** Gen17, **165/165** Gen16 and **149/149** trail exact CLI outputs, plus the exact choicepoint-profile counters. Native tests: **85/85 on ELF64 and i686**. See the [protocol](docs/RUST_GEN28_LANGUAGE_PROTOCOL.md) and [results, divergences and limitations](docs/RUST_GEN28_LANGUAGE_RESULTS.md).

This **does not** mean GNU Prolog has been fully rewritten.
Bignums, strings, streams, real module namespaces, the WAM compiler/runtime,
rational trees, finite-domain constraints and native backends remain missing.
See the [direct rewrite contract](docs/RUST_NATIVE_REWRITE.md).
The earlier [R0/R1 compatibility experiments](docs/RUST_PORT_PLAN.md)
are historical evidence; they will not be expanded into a production
fallback/bridge architecture.

---

## 00 / Inheritance is part of the program

**GNU Prolog** is the native-code Prolog compiler and finite-domain constraint system developed by **Daniel Diaz**. Its compact compiled executables, ISO-oriented semantics, Warren Abstract Machine (WAM) pipeline and Prolog/C interface are the point of departure here—not legacy baggage to be discarded.

This repository is **a personal fork of GNU Prolog**, not a separate implementation or an official replacement for upstream. Its `master` branch retains the **GNU Prolog 1.6.0** base ([VERSION](VERSION), [NEWS](NEWS)), with two explicitly experimental extensions merged **in this fork**: [guarded goal expansion](https://github.com/jesusvilela/gprolog/pull/1) and [static float first-argument indexing](https://github.com/jesusvilela/gprolog/pull/2). Neither is an upstream GNU Prolog release feature or a universal compatibility promise.

The original GNU Prolog [README](README) remains preserved, alongside a [verbatim archive](docs/UPSTREAM_README_1.6.0.txt). The upstream project's language, history, and licensing stay visible even as this fork's landing page evolves.

> **Change the compiler carefully. Keep the language recognizable.**

No invented benchmarks. No new semantics by renaming an old mechanism. No compatibility claim without executable evidence.

## 01 / One question, many paths

A small Prolog program is enough to remember what makes this language different:

```prolog
parent(ada, noah).
parent(noah, mei).

ancestor(X, Y) :- parent(X, Y).
ancestor(X, Y) :- parent(X, Z), ancestor(Z, Y).
```

Ask:

```prolog
?- ancestor(ada, mei).
```

The query can succeed through the recursive rule. The hero illustration is an **original, schematic proof-search tree**: a failed direct-parent attempt and a successful recursive path, not a captured debugger trace.

A Prolog query is not only a computation. It is a request to search the consequences of clauses, bindings and procedural control. That means optimizations must preserve more than an attractive final answer: **solution order, variable bindings, cut, exceptions and side effects** can all matter.

## 02 / The native spine

GNU Prolog is already a compiler. We are not proposing a JIT merely to make the project sound modern.

```mermaid
flowchart LR
    A["Prolog source"] --> B["Pl2Wam"]
    B --> C["WAM representation"]
    C --> D["Wam2Ma"]
    D --> E["Ma2Asm"]
    E --> F["Assembly + linking"]
    F --> G["Native executable"]
    H["Runtime · built-ins · FD solver"] --> G
```

This is a **high-level orientation**, not a complete account of every supported input, intermediate representation or link-time step. The actual compiler components live in [`src/Pl2Wam/`](src/Pl2Wam/), [`src/Wam2Ma/`](src/Wam2Ma/) and [`src/Ma2Asm/`](src/Ma2Asm/).

The established GNU Prolog system includes native standalone compilation, an interactive top-level, debugging facilities, clause indexing, DCGs, a bidirectional C interface and an integrated finite-domain constraint solver. For complete scope and language semantics, consult the [upstream manual](doc/README).

## 03 / A guarded mutation

<sub>IN THIS FORK'S `master` · EXPERIMENTAL · NOT AN UPSTREAM GNU PROLOG FEATURE</sub>

**[Merged PR #1 — guarded goal expansion](https://github.com/jesusvilela/gprolog/pull/1)** introduces optional `goal_expansion/2` compilation hooks and the explicit `expand_goal/2` predicate. The intention is precise: specialize selected calls *before* WAM/native compilation without replacing GNU Prolog's compiler.

```prolog
goal_expansion(square(X, Y), Y is X * X).

area_of_square(Side, Area) :- square(Side, Area).
```

The implementation traverses documented control constructs rather than arbitrary data arguments, rejects hooks that bind or alias source-goal variables, and detects finite rewrite cycles. Hook definitions are protected from self-expansion; consulted code can inherit active hooks.

**Evidence:** 29/29 semantic checks in each of native and consulted execution, an expected rejection of unsafe rewrites, and native/emulated/interpreted bootstrap checks on the reviewed commit. These checks establish the tested subset; they are **not** full SWI-Prolog compatibility, a guarantee against infinite distinct rewrites, or a measured performance gain.

See [the exact scope and tests](docs/COMPILER_EVOLUTION.md). **Upstream GNU Prolog does not thereby acquire this feature.**

## 04 / The float-shaped question

<sub>EXPERIMENTAL · MERGED INTO THIS FORK'S `master` · NOT AN UPSTREAM GNU PROLOG FEATURE</sub>

**[Merged PR #2 — static first-argument float indexing](https://github.com/jesusvilela/gprolog/pull/2)** extends, rather than replaces, GNU Prolog's WAM clause indexing. Where static float-headed clauses occur, this fork emits `switch_on_term_flt/6` and `switch_on_float/1` backed by full `double` keys. Float-free groups retain the historical `switch_on_term/5` path.

```mermaid
flowchart LR
    A["Static predicate heads"] --> B{"Float heads?"}
    B -->|No| C["Historical switch_on_term/5"]
    B -->|Yes| D["Float-aware WAM dispatch"]
    D --> E["Full-double-key switch table"]
    C --> F["Original clause semantics"]
    E --> F
```

The implementation has passed 13 semantic checks per native/consulted path; targeted finite-float differential tests on Linux ELF64 and i686 ELF32; and deliberate near-full hash-collision tests (17 distinct keys sharing one starting bucket in an 18-slot table), including missing lookups and source-order duplicate answers. All results are **bounded to their fixtures**.

**The path matters.** A later [test-only C probe audit](docs/FLOAT_INDEX_PROBE_AUDIT.md) directly measured native ELF64 and i686 ELF32 insertion depths of 1–17 and an 18-probe missing-key lookup in these collision fixtures. Consulted Prolog returned the correct answers but did not emit a trace from the instrumented C function. The original assumption that both modes traverse that function was **retired**; the narrower native result survived. No instrumentation was added to the production runtime.

**Finite at the gate.** A separate [numeric lexer safety correction (merged PR #5)](https://github.com/jesusvilela/gprolog/pull/5) now rejects decimal float tokens outside the representable finite range before constructing a Prolog term. The triggering historical fault was a fatal segmentation diagnostic when consulting a single positive-overflow fact, reproduced in both the pre-index baseline and the fork. After the change, **six overflowing signed literals are rejected with syntax diagnostics**, while seven finite/atom controls pass on both tested Linux ABIs. The consulted command may return exit status 0 after printing a syntax error, so callers should not infer successful consultation from exit status alone. Read the [failed original audit](docs/FLOAT_INDEX_NONFINITE_PROTOCOL.md) and [bounded remediation evidence](docs/FLOAT_LEXER_GUARD.md); neither establishes general NaN/infinity semantics or cross-platform conformance.

**Exactness, not an illusion of precision.** A [44-case decimal-to-binary64 audit](docs/EXACT_DECIMAL_BINARY64_PROTOCOL.md) now checks actual C lexer values, Prolog term creation, and the **final native `Pl_Get_Float` constant** against a separately implemented exact-rational, ties-to-even reference. On Linux ELF64 and i686 ELF32, **39 finite cases per ABI** matched the pinned historical compiler and the current fork bit-for-bit; five infinity-rounded cases were rejected by the finite lexer guard. Across both compiler versions there were **78 direct native constant witnesses per ABI, zero mismatches**. All instrumentation ran only in disposable CI checkouts. Read the [claim-level evidence ledger](docs/EXACT_DECIMAL_BINARY64_AUDIT.json). This verifies a deliberately small, adversarial corpus—not every decimal string or CPU/locale combination.

**Locale is state, not geography.** GNU Prolog’s startup calls `Set_Locale()`, explicitly returning `LC_NUMERIC` to `C` even when the environment requests a comma-decimal locale. The [numeric-locale audit](docs/NUMERIC_LOCALE_AUDIT.md) measured **16/16 correct compiled/consulted source conversions per ABI** under C and German startup environments on Linux ELF64 and i686 ELF32. In contrast, a **test-only** locale mutation at a selected user numeric token caused **14/16 wrong `double` values**, failed all eight compiled cases, and produced fatal consulted diagnostics in all eight cases per ABI. That deliberately induced state is not ordinary German-language execution; it exposes a potential **foreign-code/embedding integration hazard**. No process-global locale workaround was added to the production lexer. See the [separate claim statuses](docs/NUMERIC_LOCALE_AUDIT.json) before treating a green workflow as general locale robustness.

**Historical R0 Rust/C experiment (not the current architecture).** [Rust R0](rust/float-decimal/README.md) is now a measured **standalone decimal-conversion and C ABI component**, not a replacement GNU Prolog engine. A pinned Rust 1.85.1 library returns exact finite binary64 bits without depending on the mutable C numeric locale. On actual Linux ELF64 and i686 ELF32, the [R0 compatibility protocol](docs/RUST_PORT_PLAN.md) passed **59/59 tokens per C/German locale, 118 C ABI calls per ABI, and 4/4 Rust unit tests**, with zero mismatches against our fixed exact-rational oracle. Crucially, the C negative control misread `0.5` as `0.0` in the German locale while Rust preserved the correct bits. No existing GNU Prolog lexer, WAM engine or constraint solver has yet been replaced. The [port evidence ledger](docs/RUST_PORT_AUDIT.json) separates the measured R0 bridge from the unimplemented [R1–R5 migration stages](docs/RUST_PORT_PLAN.md). GNU Prolog's original dual LGPL/GPL licensing and authorship remain part of the work.

**Historical R1 lexer shadow experiment (not the current architecture).** The follow-on [R1 experiment](docs/RUST_R1_SHADOW_PROTOCOL.md) now calls the Rust C ABI from GNU Prolog's actual `Lexer_Number` path in **throwaway instrumented builds**, while the original `sscanf` and finite guard remain authoritative. On ELF64 and i686 ELF32, the 44 exact decimal source fixtures across C/German startup environments and native-compiled/consulted paths generated **188 observed Rust shadow events per ABI, with zero recorded mismatches**. All existing semantic regressions passed with the shadow disabled. See the [typed R1 ledger](docs/RUST_R1_SHADOW_AUDIT.json). This strengthens the compatibility case; it still does **not** ship a Rust production lexer, much less a rewritten WAM, compiler or finite-domain solver. That proposed C/Rust fallback route is **retired**; the active implementation is the standalone [Rust-native executable](rust/gprolog-native/README.md), not a permanent mixed-language compiler.

**Performance, carefully scoped:** three matched CI runs found approximately **6.01×–7.22×** native speedups for a synthetic 128-key float-heavy workload. Atom-only and variable-call controls were approximately unchanged. This is *not* a general GNU Prolog speedup, nor independent replication. NaN/infinity behavior, additional ABIs, and real-world workloads remain open.

Read the [benchmark protocol](docs/FLOAT_INDEX_BENCHMARK.md), [collision experiment](docs/FLOAT_INDEX_COLLISION_PROTOCOL.md), and [evidence ledger](docs/FLOAT_INDEX_AUDIT.json). **PR #2 is merged into this fork; the scientific and portability limits remain unresolved.**

### Elsewhere in the search space

The following are research directions, not features of this fork's `master`:

| Direction | Reference ecosystems | Evidence needed before implementation |
| :-- | :-- | :-- |
| Wider and multi-argument indexing | SWI-Prolog, YAP | Source-order and backtracking preservation on representative applications |
| Assertions and modes | Ciao/CiaoPP | Explicit contracts and rejected unsafe assumptions |
| Incremental compilation | Modern iterative compiler workflows | Dependency correctness and compile-time measurements |
| Selective tabling | XSB | Precise recursion, negation, answer and memory semantics |
| Cleaner embedding | Trealla, Scryer, Clausal | Foreign resource ownership and backtracking-safe interfaces |

These projects inform design; they are **not an implied code source**. Any contribution must respect licensing, document a bounded contract, and bring reproducible evidence.

## 05 / Enter the machine

For an existing GNU Prolog installation with its executables on `PATH`:

```console
$ gprolog
| ?- write('hello from Prolog'), nl.
```

The standalone compiler is `gplc`. To compile an actual Prolog program stored in `hello.pl`:

```console
$ gplc hello.pl
```

To build from the source tree on a supported Unix-like environment:

```sh
cd src
./configure --with-install-dir=in-place
make
make install
make check
make check-e
make check-i
python3 ../tests/goal_expansion/run.py --bin-dir "$PWD/../bin"
python3 ../tests/float_indexing/run.py --bin-dir "$PWD/../bin"
```

Consult [INSTALL](INSTALL), [src/WINDOWS](src/WINDOWS), [PROBLEMS](PROBLEMS) and the [manual](doc/README) for the exact platform, toolchain, execution and troubleshooting requirements. Both compiler-extension regression suites now run on this fork's `master`. These are local reproduction commands; historical baseline comparisons and the heavier i686/collision experiments have separate CI workflows and preserved evidence.

## 06 / An evidence ledger, not a leaderboard

Every compiler change should answer the same questions: *What is changed? What is preserved? Where can it fail? What evidence would make us withdraw the claim?*

- **Semantics before speed:** check substitutions, success/failure, answer order, cut, exceptions, side effects and dynamic predicates as applicable.
- **Native and interpreted paths:** compare the execution modes that the implementation actually touches.
- **Adversarial tests:** an invalid rewrite or a malformed goal must fail for the correct reason.
- **Reproducibility:** record toolchain, platform, exact commit and commands.
- **Attribution:** distinguish GNU Prolog's established features from this fork's additions and from other Prolog implementations' ideas.
- **Scientific humility:** a passing test suite validates its tested contract, not universal ISO conformance or a performance advantage.

Both merged extensions are traceable through their original PRs and CI runs. The float measurements came from matched GitHub Actions builds and a separate, project-authored *source-order oracle*—not an independent third-party laboratory. **A green CI suite establishes only the exercised contract, not universal semantics or performance.**

## 07 / Provenance never gets optimized away

**GNU Prolog was developed by Daniel Diaz.** Its upstream development and bug tracker are at [didoudiaz/gprolog](https://github.com/didoudiaz/gprolog). The project site is [gprolog.org](https://www.gprolog.org/).

Since version 1.4.0, the GNU Prolog distribution has been available under a dual-license choice: **LGPL version 3 or later**, or **GPL version 2 or later**, or both in parallel, subject to the applicable notices and conditions. See [COPYING](COPYING) for the actual terms. This fork does not claim a new license over upstream code.

Please report whether a defect reproduces in upstream GNU Prolog or only in a proposed fork-specific feature. That single distinction preserves a surprising amount of engineering truth.

---

<div align="center">

### 間 — ma

*Between a goal and its proof, leave room for another path.*

**Keep the native spine. Let the logic breathe.**

<sub>gprolog · an evolutionary compiler study · no unearned claims</sub>

</div>
