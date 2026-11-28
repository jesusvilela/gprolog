// SPDX-License-Identifier: LGPL-3.0-or-later OR GPL-2.0-or-later
//! Direct Rust-native Prolog interpreter (core ISO subset, finite terms).
//! Intentionally does not link, load, or require the C GNU Prolog runtime.
pub mod syntax;
pub mod engine;
mod builtins;

pub use engine::{solve, Limits, Solution, SolveError};
pub use syntax::{parse_program, parse_program_with, parse_query, parse_query_with, Clause, OpTable, OpType, Program, Query, SyntaxError, Term};
