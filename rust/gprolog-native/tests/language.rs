// SPDX-License-Identifier: LGPL-3.0-or-later OR GPL-2.0-or-later
//! Generation 28 language surface: operator syntax, control constructs,
//! arithmetic, exceptions, all-solutions, the clause database and DCGs.
use gprolog_native::{parse_program, parse_query_with, solve, Limits, SolveError};
use std::process::Command;

fn run(program: &str, query: &str) -> Result<Vec<String>, SolveError> {
    let program = parse_program(program).expect("program parses");
    let query = parse_query_with(query, program.next_var, &program.ops).expect("query parses");
    let solutions = solve(&program, &query, Limits { max_steps: 1_000_000, max_solutions: 64 })?;
    Ok(solutions.into_iter().map(|s| {
        if s.bindings.is_empty() { "true".to_string() } else {
            normalise(&s.bindings.iter().map(|(n, v)| format!("{n} = {v}"))
                .collect::<Vec<_>>().join(", "))
        }
    }).collect())
}

/// Renames fresh variables `_G<n>` to `_V1`, `_V2`, ... in order of first
/// appearance, so expectations do not depend on internal numbering.
fn normalise(text: &str) -> String {
    let mut seen: Vec<String> = Vec::new();
    let mut out = String::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'_' && bytes.get(i + 1) == Some(&b'G')
            && bytes.get(i + 2).is_some_and(u8::is_ascii_digit)
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_digit() { j += 1; }
            let name = &text[i..j];
            let index = seen.iter().position(|s| s == name).unwrap_or_else(|| {
                seen.push(name.to_string());
                seen.len() - 1
            });
            out.push_str(&format!("_V{}", index + 1));
            i = j;
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

fn answers(program: &str, query: &str) -> Vec<String> {
    run(program, query).unwrap_or_else(|e| panic!("{query}: {e}"))
}

fn one(program: &str, query: &str) -> String {
    let all = answers(program, query);
    assert_eq!(all.len(), 1, "{query}: {all:?}");
    all.into_iter().next().unwrap()
}

#[test]
fn operator_terms_read_and_write_with_standard_priorities() {
    assert_eq!(one("", "X = 1+2*3, Y = (1+2)*3."), "X = 1+2*3, Y = (1+2)*3");
    assert_eq!(one("", "X = 1-2-3, Y = 1-(2-3)."), "X = 1-2-3, Y = 1-(2-3)");
    assert_eq!(one("", "X = 2^3^4, Y = (2^3)^4."), "X = 2^3^4, Y = (2^3)^4");
    assert_eq!(one("", "X = - 1, Y = -1, Z = 1 - -1."), "X = - 1, Y = -1, Z = 1- -1");
    assert_eq!(one("", "X = (a :- b, c ; d -> e)."), "X = (a:-b,c;d->e)");
    assert_eq!(one("", "X = f((a,b)), Y = [(a:-b)]."), "X = f((a,b)), Y = [(a:-b)]");
    assert_eq!(one("", "X = {a,b}, Y = 'hello world', Z = f(;, '|', !)."),
        "X = {a,b}, Y = 'hello world', Z = f(;,'|',!)");
    assert_eq!(one("", "X = (a mod b), Y = (a is b)."), "X = a mod b, Y = (a is b)");
    assert_eq!(one("", "X = [1.0e10, 1.5e-7, 1.0e15]."), "X = [10000000000.0,1.5e-7,1.0e+15]");
}

#[test]
fn user_operators_from_op_directives_apply_to_later_clauses_and_queries() {
    let src = ":- op(700, xfx, ===>). :- op(200, xfy, likes).\n\
               rule(a ===> b). fact(john likes mary likes wine).";
    assert_eq!(one(src, "rule(X)."), "X = (a===>b)");
    assert_eq!(one(src, "fact(A likes B)."), "A = john, B = mary likes wine");
}

#[test]
fn integer_and_float_arithmetic() {
    let src = "fact(0, 1) :- !. fact(N, F) :- N > 0, M is N-1, fact(M, G), F is N*G.";
    assert_eq!(one(src, "fact(20, F)."), "F = 2432902008176640000");
    assert_eq!(one("", "X is 7/2, Y is 8/2, Z is 7//2, W is -7//2."), "X = 3.5, Y = 4, Z = 3, W = -3");
    assert_eq!(one("", "X is -7 mod 3, Y is -7 rem 3, Z is -7 div 2."), "X = 2, Y = -1, Z = -4");
    assert_eq!(one("", "X is 2**10, Y is 2** -1, Z is 2^62."), "X = 1024, Y = 0.5, Z = 4611686018427387904");
    assert_eq!(one("", "X is max(3, 3.0), Y is min(1, 2.0), Z is abs(-5)."), "X = 3.0, Y = 1, Z = 5");
    assert_eq!(one("", "X is 5 /\\ 3, Y is 5 \\/ 3, Z is \\ 5, W is 1 << 10."), "X = 1, Y = 7, Z = -6, W = 1024");
    assert_eq!(one("", "X is truncate(3.7), Y is round(-2.5), Z is sqrt(16)."), "X = 3, Y = -3, Z = 4.0");
    assert_eq!(one("", "1 =:= 1.0, 1 < 2.0, 3 =< 3.0, 1 =\\= 2."), "true");
    assert_eq!(one("", "9007199254740993 > 9007199254740992.0."), "true");
}

#[test]
fn arithmetic_errors_are_catchable_iso_error_terms() {
    for (expr, error) in [
        ("1 / 0", "evaluation_error(zero_divisor)"),
        ("7 mod 0", "evaluation_error(zero_divisor)"),
        ("foo + 1", "type_error(evaluable,foo/0)"),
        ("Y + 1", "instantiation_error"),
        ("2.5 mod 2", "type_error(integer,2.5)"),
        ("9223372036854775807 + 1", "evaluation_error(int_overflow)"),
    ] {
        let query = format!("catch(_ is {expr}, error(E, _), true).");
        let found = one("", &query);
        assert!(found.ends_with(&format!("E = {error}")), "{query}: {found}");
    }
    assert!(matches!(run("", "X is foo + 1."), Err(SolveError::Uncaught(_))));
}

#[test]
fn if_then_else_soft_cut_and_negation() {
    let src = "p(1). p(2). p(3). \
        sign(X, S) :- ( X < 0 -> S = neg ; X =:= 0 -> S = zero ; S = pos ). \
        soft(X) :- ( p(X) *-> true ; X = none ).";
    assert_eq!(one(src, "sign(-3, A), sign(0, B), sign(9, C)."), "A = neg, B = zero, C = pos");
    assert_eq!(answers(src, "( p(X), X > 1 -> Y = big ; Y = small )."), ["X = 2, Y = big"]);
    assert_eq!(answers(src, "( fail -> X = a ; X = b )."), ["X = b"]);
    assert_eq!(answers(src, "( p(X) -> true )."), ["X = 1"]);
    assert_eq!(answers(src, "soft(X)."), ["X = 1", "X = 2", "X = 3"]);
    assert_eq!(answers(src, "( fail *-> X = a ; X = b )."), ["X = b"]);
    assert_eq!(answers(src, "\\+ p(4)."), ["true"]);
    assert!(answers(src, "\\+ p(1).").is_empty());
    assert_eq!(answers(src, "\\+ \\+ X = 1."), ["X = _V1"]);
    // Cut inside the condition is local to the condition.
    assert_eq!(answers(src, "( p(X), ! -> true ; true ), p(Y)."),
        ["X = 1, Y = 1", "X = 1, Y = 2", "X = 1, Y = 3"]);
    // Cut in the then-branch cuts the enclosing clause.
    let cut = "p(1). p(2). q(X) :- ( true -> p(X), ! ; true ). q(9).";
    assert_eq!(answers(cut, "q(X)."), ["X = 1"]);
}

#[test]
fn call_n_once_ignore_forall_and_opaque_cut() {
    let src = "p(1). p(2). add(X, Y, Z) :- Z is X + Y.";
    assert_eq!(one(src, "G = add(10), call(G, 5, R)."), "G = add(10), R = 15");
    assert_eq!(answers(src, "call((p(X), !)), p(Y)."), ["X = 1, Y = 1", "X = 1, Y = 2"]);
    assert_eq!(answers(src, "once(p(X))."), ["X = 1"]);
    assert_eq!(answers(src, "ignore(fail)."), ["true"]);
    assert_eq!(answers(src, "forall(p(X), X > 0)."), ["X = _V1"]);
    assert!(answers(src, "forall(p(X), X > 1).").is_empty());
    assert!(matches!(run(src, "call(1)."), Err(SolveError::UnsupportedGoal(_))));
}

#[test]
fn catch_and_throw_unwind_to_the_innermost_matching_active_handler() {
    let src = "deep(0) :- throw(bottom). deep(N) :- N > 0, M is N - 1, deep(M). \
        inner :- catch(throw(inner), outer, true). \
        p(1). p(2). p(3).";
    assert_eq!(one(src, "catch(deep(200), B, true)."), "B = bottom");
    assert_eq!(one(src, "catch(inner, inner, R = handled)."), "R = handled");
    assert_eq!(one(src, "catch((p(X), X >= 2, throw(found(X))), found(Y), true)."), "X = _V1, Y = 2");
    // The ball is copied (ISO): the catcher does not bind the thrower's Z.
    assert_eq!(one(src, "catch(throw(f(1, Z)), f(A, b), true)."), "Z = _V1, A = 1");
    // Bindings made inside the protected goal are undone before recovery.
    assert_eq!(one(src, "catch((X = 1, throw(t)), t, true)."), "X = _V1");
    // A catch that already exited does not handle later exceptions.
    assert!(matches!(run(src, "catch(true, _, true), throw(late)."),
        Err(SolveError::Uncaught(ball)) if ball == "late"));
    assert_eq!(one(src, "catch(nope(1), error(existence_error(procedure, PI), _), true)."),
        "PI = nope/1");
    assert!(matches!(run(src, "nope(1)."), Err(SolveError::UnknownPredicate(n, 1)) if n == "nope"));
    // catch/3 is transparent to choice points of its goal.
    assert_eq!(answers(src, "catch(p(X), _, true)."), ["X = 1", "X = 2", "X = 3"]);
}

#[test]
fn findall_bagof_setof_and_aggregates() {
    let src = "age(peter, 7). age(ann, 11). age(pat, 8). age(tom, 5). age(mike, 11). \
        likes(mary, wine). likes(john, wine). likes(john, mary).";
    assert_eq!(one(src, "findall(N, age(N, _), L)."), "N = _V1, L = [peter,ann,pat,tom,mike]");
    assert_eq!(one(src, "findall(X, fail, L)."), "X = _V1, L = []");
    assert_eq!(one(src, "findall(X, member(X, [a]), L, [z])."), "X = _V1, L = [a,z]");
    assert_eq!(answers(src, "bagof(N, age(N, A), L)."), [
        "N = _V1, A = 5, L = [tom]", "N = _V1, A = 7, L = [peter]",
        "N = _V1, A = 8, L = [pat]", "N = _V1, A = 11, L = [ann,mike]"]);
    assert!(answers(src, "bagof(N, age(N, 99), L).").is_empty());
    assert_eq!(one(src, "setof(X, Y^likes(X, Y), L)."), "X = _V1, Y = _V2, L = [john,mary]");
    assert_eq!(one(src, "aggregate_all(count, age(_, _), C), aggregate_all(sum(A), age(_, A), S)."),
        "C = 5, A = _V1, S = 42");
    // Nested findall inside catch, and collected copies keep sharing.
    assert_eq!(one(src, "catch(findall(X-Y-X, member(Y, [1,2]), L), _, true)."),
        "X = _V1, Y = _V2, L = [_V3-1-_V3,_V4-2-_V4]");
}

#[test]
fn dynamic_database_assert_retract_and_logical_update_view() {
    let src = ":- dynamic counter/1, edge/2.\n counter(0).\n\
        bump :- retract(counter(N)), M is N + 1, assertz(counter(M)).";
    assert_eq!(one(src, "bump, bump, bump, counter(X)."), "X = 3");
    assert!(answers(src, "edge(_, _).").is_empty(), "declared dynamic predicates fail");
    assert_eq!(one(src, "assertz(edge(a,b)), asserta(edge(z,a)), findall(X-Y, edge(X,Y), L)."),
        "X = _V1, Y = _V2, L = [z-a,a-b]");
    assert_eq!(one(src, "assertz((sq(X, Y) :- Y is X * X)), sq(7, R)."), "X = _V1, Y = _V2, R = 49");
    // retract/1 is non-deterministic over the clauses present at the call.
    assert_eq!(answers(src, "assertz(t(1)), assertz(t(2)), retract(t(X))."), ["X = 1", "X = 2"]);
    // Logical update view: clauses added during iteration are not seen.
    assert_eq!(answers(src, "assertz(u(1)), assertz(u(2)), u(X), assertz(u(3))."), ["X = 1", "X = 2"]);
    assert_eq!(one(src, "retractall(counter(_)), findall(X, counter(X), L)."), "X = _V1, L = []");
    assert_eq!(one(src, "clause(bump, B)."),
        "B = (retract(counter(_V1)),_V2 is _V1+1,assertz(counter(_V2)))");
    assert_eq!(one(src, "catch(assertz((foo :- 1)), error(E, _), true)."), "E = type_error(callable,1)");
}

#[test]
fn dcg_rules_and_phrase() {
    let src = "greeting --> [hello], name. name --> [world]. name --> [prolog].\n\
        digits([D|T]) --> digit(D), digits(T). digits([D]) --> digit(D).\n\
        digit(D) --> [D], { D >= 0'0, D =< 0'9 }.\n\
        expr(V) --> num(A), \"+\", !, expr(B), { V is A + B }. expr(V) --> num(V).\n\
        num(V) --> digits(Ds), { number_codes(V, Ds) }.\n\
        anbn --> []. anbn --> [a], anbn, [b].";
    assert_eq!(answers(src, "phrase(greeting, [hello, W])."), ["W = world", "W = prolog"]);
    assert_eq!(answers(src, "phrase(expr(V), \"12+30+0\")."), ["V = 42"]);
    assert_eq!(answers(src, "phrase(anbn, [a,a,b,b])."), ["true"]);
    assert!(answers(src, "phrase(anbn, [a,b,b]).").is_empty());
    assert_eq!(answers(src, "phrase(([a], [b]), L)."), ["L = [a,b]"]);
}

#[test]
fn term_inspection_standard_order_and_atoms() {
    assert_eq!(one("", "functor(foo(a,b), N, A), functor(T, p, 2)."), "N = foo, A = 2, T = p(_V1,_V2)");
    assert_eq!(answers("", "arg(N, f(a,b), X)."), ["N = 1, X = a", "N = 2, X = b"]);
    assert_eq!(one("", "foo(a, b) =.. L, T =.. [bar, 1]."), "L = [foo,a,b], T = bar(1)");
    assert_eq!(one("", "copy_term(f(X, Y, X), C)."), "X = _V1, Y = _V2, C = f(_V3,_V4,_V3)");
    assert_eq!(one("", "msort([b, 1, a, 2.0, f(x), Z], L)."), "Z = _V1, L = [_V1,1,2.0,a,b,f(x)]");
    assert_eq!(one("", "sort(0, @>=, [1,3,2,3], D), keysort([b-1,a-2,b-0], K)."),
        "D = [3,3,2,1], K = [a-2,b-1,b-0]");
    assert_eq!(one("", "compare(O, 1.0, 1), f(A) =@= f(B), \\+ f(A, A) =@= f(A, B)."),
        "O = <, A = _V1, B = _V2");
    assert_eq!(answers("", "atom_concat(X, Y, ab)."), ["X = '', Y = ab", "X = a, Y = b", "X = ab, Y = ''"]);
    assert_eq!(one("", "atom_codes(A, \"hi\"), atom_chars(abc, C), atom_length(hello, N)."),
        "A = hi, C = [a,b,c], N = 5");
    assert_eq!(one("", "number_codes(N, \" -3.5\"), atom_number('17', K), char_code(Ch, 65)."),
        "N = -3.5, K = 17, Ch = 'A'");
    assert_eq!(one("", "atomic_list_concat([a, b, 1], '-', X), atomic_list_concat(P, ',', 'x,y')."),
        "X = 'a-b-1', P = [x,y]");
    assert_eq!(answers("", "sub_atom(hello, B, 2, A, ll)."), ["B = 2, A = 1"]);
}

#[test]
fn library_list_predicates_and_user_definitions_take_precedence() {
    assert_eq!(answers("", "append(X, Y, [1])."), ["X = [], Y = [1]", "X = [1], Y = []"]);
    assert_eq!(one("", "length(L, 2), length([a,b,c], N)."), "L = [_V1,_V2], N = 3");
    assert_eq!(answers("", "between(1, 3, X)."), ["X = 1", "X = 2", "X = 3"]);
    assert_eq!(one("", "numlist(1, 5, L), sum_list(L, S), max_list(L, M), reverse(L, R)."),
        "L = [1,2,3,4,5], S = 15, M = 5, R = [5,4,3,2,1]");
    assert_eq!(one("", "maplist(succ, [1,2,3], L), foldl(plus, L, 0, S)."), "L = [2,3,4], S = 9");
    assert_eq!(answers("", "permutation([1,2,3], P).").len(), 6);
    // A user definition replaces both library predicates and Rust builtins.
    let own = "member(mine, _). atom(always).";
    assert_eq!(answers(own, "member(X, [a, b])."), ["X = mine"]);
    assert_eq!(answers(own, "atom(X)."), ["X = always"]);
}

#[test]
fn long_lists_are_finite_terms_not_depth_failures() {
    let src = "len([], 0). len([_|T], N) :- len(T, M), N is M + 1.";
    assert_eq!(one(src, "numlist(1, 2000, L), len(L, N), last(L, X), msort(L, S), S == L."),
        format!("L = [{}], N = 2000, X = 2000, S = [{}]",
            (1..=2000).map(|i| i.to_string()).collect::<Vec<_>>().join(","),
            (1..=2000).map(|i| i.to_string()).collect::<Vec<_>>().join(",")));
    assert_eq!(answers(src, "numlist(1, 1000, L), X = L, X = L, length(X, N), N =:= 1000.").len(), 1);
}

fn cli(source: &str, query: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("gprolog-gen28-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("p{}.pl", query.len()));
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_gprolog-rs"))
        .arg(&path).arg(query).output().expect("CLI runs");
    (output.status.code().unwrap_or(-1),
     String::from_utf8(output.stdout).unwrap(),
     String::from_utf8(output.stderr).unwrap())
}

#[test]
fn cli_output_halt_and_errors() {
    let (code, out, err) = cli("main :- format(\"~w+~a=~d~n\", [one, two, 3]), write(f('A')), nl.", "main.");
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "one+two=3\nf(A)\ntrue.\n");
    let (code, out, _) = cli("", "write(bye), nl, halt(3).");
    assert_eq!((code, out.as_str()), (3, "bye\n"));
    let (code, _, err) = cli("", "X is 1/0.");
    assert_eq!(code, 2);
    assert!(err.starts_with("uncaught exception: error(evaluation_error(zero_divisor)"), "{err}");
    let (code, _, err) = cli(":- op(700, xfx, ===>).", "X = (a ===> b ===> c).");
    assert_eq!(code, 2);
    assert!(err.starts_with("syntax at byte"), "{err}");
}

#[test]
fn seeded_goal_combinations_never_panic() {
    let program = ":- dynamic d/1.\n p(1). p(2). p(3). q(a). q(b).\n\
        r(X) :- p(X), X > 1. s --> [a], s. s --> [].";
    let atoms = [
        "p(X)", "q(Y)", "r(Z)", "!", "fail", "true", "X = Y", "X == Y", "X is Y + 1",
        "Y is 2 ** 70", "X is 1 / 0", "throw(t)", "catch(p(X), _, true)",
        "catch(throw(Z), W, true)", "findall(X, p(X), L)", "bagof(X, p(X), L)",
        "setof(X-Y, (p(X), q(Y)), L)", "assertz(d(X))", "retract(d(_))", "d(X)",
        "call(X)", "call(p, X)", "X =.. L", "functor(T, f, 3)", "arg(N, f(a, b), A)",
        "atom_codes(A, L)", "atom_length(X, N)", "length(L, N)", "between(1, 3, X)",
        "msort(L, S)", "sort(0, @>=, [Y, X, 1], S)", "copy_term(f(X, Y), C)",
        "phrase(s, [a, a])", "atom_concat(X, Y, ab)", "sub_atom(abc, B, 1, A, S)",
        "number_codes(N, \"12\")", "succ(X, Y)", "plus(X, 1, 3)", "nope(X)",
        "X @< Y", "compare(O, X, Y)", "keysort([b-1, a-2], K)", "nb(1)",
        "atomic_list_concat(L, ',', 'a,b')", "char_code(C, 1)", "format(\"~w\", [X])",
    ];
    let program = parse_program(program).unwrap();
    let mut state: u64 = 0x2b99_2ddf_a232_49d6;
    let mut next = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    for _ in 0..1500 {
        let mut goal = atoms[next(atoms.len())].to_string();
        for _ in 0..next(4) {
            let other = atoms[next(atoms.len())];
            goal = match next(5) {
                0 => format!("({goal}, {other})"),
                1 => format!("({goal} ; {other})"),
                2 => format!("({goal} -> {other} ; true)"),
                3 => format!("\\+ ({goal})"),
                _ => format!("({goal} *-> {other} ; fail)"),
            };
        }
        let text = format!("{goal}.");
        let Ok(query) = parse_query_with(&text, program.next_var, &program.ops) else { continue };
        let outcome = std::panic::catch_unwind(|| {
            solve(&program, &query, Limits { max_steps: 2_000, max_solutions: 8 })
        });
        assert!(outcome.is_ok(), "engine panicked on {text}");
    }
}
