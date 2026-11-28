// SPDX-License-Identifier: LGPL-3.0-or-later OR GPL-2.0-or-later
use gprolog_native::{parse_program, parse_query_with, solve, Limits, SolveError};
use std::{env, fs, process};

const USAGE: &str = "Usage: gprolog-rs <source.pl> '<query.>' [--max-steps N] [--max-solutions N]\nRust-native Prolog subset: operator-precedence syntax with op/3, DCG rules, cut,\nif-then-else (->, *->), negation (\\+), call/N, catch/throw, findall/bagof/setof,\nassert/retract, integer and float arithmetic, and list/atom builtins.\nUnsupported: bignums, strings, streams and modules (beyond single-file loading),\nrational trees, attributed variables, finite-domain constraints and the WAM.";

fn execute() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    if args.len() < 2 { return Err(USAGE.into()); }
    let mut limits = Limits::default();
    let mut index = 2;
    while index < args.len() {
        if index + 1 >= args.len() { return Err("missing numeric flag value".into()); }
        let value = args[index + 1].parse::<usize>()
            .map_err(|_| format!("invalid limit for {}", args[index]))?;
        match args[index].as_str() {
            "--max-steps" => limits.max_steps = value,
            "--max-solutions" => limits.max_solutions = value,
            _ => return Err(format!("unknown flag: {}", args[index])),
        }
        index += 2;
    }
    let metadata = fs::metadata(&args[0])
        .map_err(|e| format!("cannot inspect {}: {e}", args[0]))?;
    if metadata.len() > gprolog_native::syntax::MAX_SOURCE_BYTES as u64 {
        return Err("source exceeds size limit".into());
    }
    let text = fs::read_to_string(&args[0])
        .map_err(|e| format!("cannot read {}: {e}", args[0]))?;
    let program = parse_program(&text).map_err(|e| e.to_string())?;
    let query = parse_query_with(&args[1], program.next_var, &program.ops)
        .map_err(|e| e.to_string())?;
    let solutions = match solve(&program, &query, limits) {
        Ok(solutions) => solutions,
        Err(SolveError::Halt(code)) => {
            use std::io::Write;
            let _ = std::io::stdout().flush();
            process::exit(code);
        }
        Err(error) => return Err(error.to_string()),
    };
    if solutions.is_empty() {
        println!("false.");
    } else {
        for solution in solutions {
            if solution.bindings.is_empty() {
                println!("true.");
            } else {
                println!("{}.", solution.bindings.iter().map(|(name, value)|
                    format!("{name} = {value}")).collect::<Vec<_>>().join(", "));
            }
        }
    }
    Ok(())
}
fn main() {
    // Some term walks (copying, renaming, writing nested compounds) still
    // recurse; a larger reserved stack makes overflow on deep terms unlikely.
    // 256 MiB of address space is reserved, not committed, on both ABIs.
    let worker = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(execute)
        .expect("spawn interpreter thread");
    let result = worker.join().unwrap_or_else(|_| Err("internal error".into()));
    {
        use std::io::Write;
        let _ = std::io::stdout().flush();
    }
    if let Err(error) = result {
        eprintln!("{error}");
        process::exit(2);
    }
}
