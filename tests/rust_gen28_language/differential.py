#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-3.0-or-later OR GPL-2.0-or-later
"""Gen28: gprolog-rs language surface versus live SWI-Prolog 9.0.4.

Runs every frozen (program, query, limit) case of cases.py through the
candidate Rust CLI and through SWI-Prolog with swi_driver.pl, normalises
only variable *names* (`_G123`, `_123` -> `_V1`, `_V2` in order of first
appearance on each line) and compares complete ordered stdout. A Rust
exit status of 2 with an uncaught-exception/unknown-predicate diagnostic
is the counterpart of the driver's `EXCEPTION` line.

Every case is recorded, matched or not. Exit status is 0 only when the
observed mismatch set equals the preregistered expected set in
EXPECTED_MISMATCHES (known, documented gaps), so a new divergence or an
unexpectedly fixed gap both fail loudly.
"""
import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from cases import CASES, PROGRAMS  # noqa: E402

# Preregistered, documented divergences (see docs/RUST_GEN28_LANGUAGE_RESULTS.md).
EXPECTED_MISMATCHES = {
    # library(yall) lambdas are not implemented in gprolog-rs.
    'exclude([X] >> (X > 2), [1, 2, 3], L).',
    # SWI-Prolog 7+ distinguishes the reserved [] from the atom '[]';
    # gprolog-rs follows ISO/GNU Prolog, where they are the same atom.
    "X = [a,b|c], Y = '[]', Z = [].",
    # gprolog-rs unifies with the occurs check (finite terms, by design);
    # SWI-Prolog builds a rational tree.
    'X = f(X).',
    # Error-term detail: SWI reports type_error(text, _) for atom_length/2,
    # gprolog-rs reports type_error(atomic, _). Both are error(type_error).
    'catch(atom_length(f(x), L), error(E, _), true).',
}

VAR = re.compile(r"(?<![A-Za-z0-9_'])_(?:G)?[0-9]+\b")


def normalise(text):
    lines = []
    for line in text.splitlines():
        names = {}

        def rename(match):
            return names.setdefault(match.group(0), f"_V{len(names) + 1}")
        lines.append(VAR.sub(rename, line))
    return lines


def run_rust(exe, source, query, limit):
    p = subprocess.run([str(exe), str(source), query, "--max-solutions", str(limit),
                        "--max-steps", "2000000"],
                       capture_output=True, text=True, timeout=60,
                       env={"LANG": "C", "LC_ALL": "C", "PATH": "/usr/bin:/bin"})
    lines = normalise(p.stdout)
    if p.returncode == 2 and p.stderr.startswith("syntax at byte"):
        lines.append("SYNTAX")
    elif p.returncode == 2 and ("uncaught exception" in p.stderr
                              or "unknown predicate" in p.stderr
                              or "unsupported callable" in p.stderr):
        lines.append("EXCEPTION")
    elif p.returncode != 0:
        lines.append(f"EXIT {p.returncode}: {p.stderr.strip()}")
    return lines, p.returncode, p.stderr


def prolog_atom(text):
    return "'" + text.replace("\\", "\\\\").replace("'", "\\'") + "'"


def run_swi(swipl, source, query, limit):
    goal = f"gen28_run({prolog_atom(str(source))}, {prolog_atom(query)}, {limit})"
    p = subprocess.run([swipl, "-q", "-f", "none", "-s", str(HERE / "swi_driver.pl"),
                        "-g", goal, "-t", "halt"],
                       capture_output=True, text=True, timeout=60,
                       env={"LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "PATH": "/usr/bin:/bin"})
    # Only the class of a reader error is compared, not its message.
    lines = ["SYNTAX" if line.startswith("SYNTAX ") else line for line in normalise(p.stdout)]
    return lines, p.returncode, p.stderr


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--swi", default="swipl")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    version = subprocess.run([args.swi, "--version"], capture_output=True,
                             text=True).stdout.strip()
    records, mismatches = [], []
    with tempfile.TemporaryDirectory() as tmp:
        sources = {}
        for name, text in PROGRAMS.items():
            path = Path(tmp) / f"{name}.pl"
            path.write_text(text)
            sources[name] = path
        for index, (program, query, limit) in enumerate(CASES):
            rust, rust_exit, rust_err = run_rust(args.candidate, sources[program], query, limit)
            swi, swi_exit, swi_err = run_swi(args.swi, sources[program], query, limit)
            match = rust == swi
            if not match:
                mismatches.append(query)
            records.append({"index": index, "program": program, "query": query,
                            "limit": limit, "match": match, "rust": rust,
                            "rust_exit": rust_exit, "rust_stderr": rust_err[:400],
                            "swi": swi, "swi_exit": swi_exit,
                            "swi_stderr": swi_err[:400]})
            print(f"CASE {index:3d} {'MATCH' if match else 'DIFF '} {program:10s} {query}")
            if not match:
                print(f"      rust: {rust}\n      swi:  {swi}")
    unexpected = sorted(set(mismatches) - EXPECTED_MISMATCHES)
    fixed = sorted(EXPECTED_MISMATCHES - set(mismatches))
    passed = not unexpected and not fixed
    report = {"swi_version": version, "cases": len(CASES),
              "matched": len(CASES) - len(mismatches), "mismatched": len(mismatches),
              "expected_mismatches": sorted(EXPECTED_MISMATCHES),
              "unexpected_mismatches": unexpected, "unexpectedly_fixed": fixed,
              "passed": passed, "records": records}
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(f"RESULT {len(CASES) - len(mismatches)}/{len(CASES)} match; "
          f"unexpected {unexpected}; unexpectedly fixed {fixed}; passed {passed}")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
