# SPDX-License-Identifier: LGPL-3.0-or-later OR GPL-2.0-or-later
"""Gen28 frozen differential corpus: programs and ordered queries.

Each case is (program-name, query, solution-limit). Queries are chosen to
exercise the Gen28 language surface (operator syntax, control, arithmetic,
exceptions, all-solutions, database, DCGs, atoms and the term writer) on
behaviour that SWI-Prolog 9.0.4 and ISO agree on. Cases are not edited to
fit results: a mismatch is a recorded finding, never a silent removal.
"""

PROGRAMS = {
    "empty": "",
    "family": """
parent(tom, bob). parent(tom, liz). parent(bob, ann). parent(bob, pat).
parent(pat, jim).
male(tom). male(bob). male(jim). female(liz). female(ann). female(pat).
grandparent(X, Z) :- parent(X, Y), parent(Y, Z).
ancestor(X, Y) :- parent(X, Y).
ancestor(X, Y) :- parent(X, Z), ancestor(Z, Y).
mother(M, C) :- parent(M, C), female(M).
childless(P) :- ( male(P) ; female(P) ), \\+ parent(P, _).
""",
    "arith": """
fact(0, 1) :- !.
fact(N, F) :- N > 0, N1 is N - 1, fact(N1, F1), F is N * F1.
fib(0, 0).
fib(1, 1).
fib(N, F) :- N > 1, A is N - 1, B is N - 2, fib(A, FA), fib(B, FB), F is FA + FB.
gcd(A, 0, A) :- !.
gcd(A, B, G) :- C is A mod B, gcd(B, C, G).
sign(X, S) :- ( X < 0 -> S = negative ; X =:= 0 -> S = zero ; S = positive ).
sum_to(0, 0) :- !.
sum_to(N, S) :- M is N - 1, sum_to(M, T), S is T + N.
collatz(1, [1]) :- !.
collatz(N, [N|T]) :- ( N mod 2 =:= 0 -> M is N // 2 ; M is 3 * N + 1 ), collatz(M, T).
""",
    "control": """
p(1). p(2). p(3).
q(a). q(b).
first_p(X) :- p(X), !.
max_p(M) :- p(M), \\+ ( p(Y), Y > M ).
soft(X) :- ( p(X) *-> true ; X = none ).
soft_none(X) :- ( fail *-> X = some ; X = none ).
ite_cut(X) :- ( p(X), ! -> true ; X = none ).
not_member(X, L) :- \\+ member(X, L).
twice(G) :- call(G), call(G).
apply_to(G, X, Y) :- call(G, X, Y).
add(X, Y, Z) :- Z is X + Y.
""",
    "exceptions": """
safe_div(X, Y, Z) :- catch(Z is X / Y, error(E, _), Z = caught(E)).
guarded(G, R) :- catch((G, R = ok), Ball, R = thrown(Ball)).
deep(0) :- throw(bottom).
deep(N) :- N > 0, M is N - 1, deep(M).
rethrow :- catch(throw(inner), outer, true).
cleanup(R) :- catch(rethrow, inner, R = handled_inner).
choice_then_throw(X) :- member(X, [1,2,3]), X >= 2, throw(found(X)).
""",
    "allsol": """
age(peter, 7). age(ann, 11). age(pat, 8). age(tom, 5). age(mike, 11).
likes(mary, wine). likes(john, wine). likes(john, mary). likes(sue, beer).
class(X, child) :- age(X, A), A < 10.
class(X, preteen) :- age(X, A), A >= 10.
""",
    "database": """
:- dynamic counter/1, item/1, edge/2.
counter(0).
item(a). item(b). item(c).
bump :- retract(counter(N)), N1 is N + 1, assertz(counter(N1)).
bump(K) :- forall(between(1, K, _), bump).
add_edges :- assertz(edge(a, b)), assertz(edge(b, c)), asserta(edge(z, a)).
""",
    "dcg": """
greeting --> [hello], name.
name --> [world].
name --> [prolog].
digits([D|T]) --> digit(D), digits(T).
digits([D]) --> digit(D).
digit(D) --> [D], { D >= 0'0, D =< 0'9 }.
expr(V) --> term(T), expr_rest(T, V).
expr_rest(Acc, V) --> "+", !, term(T), { A1 is Acc + T }, expr_rest(A1, V).
expr_rest(Acc, V) --> "-", !, term(T), { A1 is Acc - T }, expr_rest(A1, V).
expr_rest(V, V) --> [].
term(V) --> digits(Ds), { number_codes(V, Ds) }.
anbn --> [].
anbn --> [a], anbn, [b].
""",
    "ops": """
:- op(700, xfx, ===>).
:- op(200, xfy, likes).
:- op(900, fy, not_).
rule(a ===> b).
rule((x, y) ===> z).
fact(john likes mary likes wine).
neg(not_ not_ p).
""",
    "lists": """
my_len([], 0).
my_len([_|T], N) :- my_len(T, M), N is M + 1.
""",
}

CASES = [
    # Operator syntax and the writer.
    ("empty", "X = 1+2*3.", 4),
    ("empty", "X = (1+2)*3.", 4),
    ("empty", "X = 1-2-3, Y = 1-(2-3).", 4),
    ("empty", "X = 2^3^4, Y = (2^3)^4.", 4),
    ("empty", "X = - 1, Y = -1, Z = -(-(1)), W = 1 - -1.", 4),
    ("empty", "X = -(a), Y = -(-(a)), Z = \\+a.", 4),
    ("empty", "X = (a :- b, c ; d -> e).", 4),
    ("empty", "X = f((a,b)), Y = f((a:-b)), Z = [(a,b)].", 4),
    ("empty", "X = [a,b|c], Y = '[]', Z = [].", 4),
    ("empty", "X = {a,b}, Y = '{}'(x).", 4),
    ("empty", "X = 'hello world', Y = 'It''s', Z = abc_Def.", 4),
    ("empty", "X = f(;, '|', !, ',').", 4),
    ("empty", "X = (a mod b), Y = (a is b), Z = - (1+2).", 4),
    ("empty", "X = \"abc\".", 4),
    ("empty", "X = 0'a, Y = 0' , Z = 0x1F, W = 0b101, V = 0o17.", 4),
    ("empty", "X = 'a\\nb', atom_length(X, L).", 4),
    ("empty", "X = [1.0e10, 1.5e-7, 0.1, 1.0e15, -0.0].", 4),
    ("empty", "X = f(- 1), Y = f(-(1)), Z = 1 - (-(1)).", 4),
    ("empty", "X = (a = \\+ b), Y = (- (-)).", 4),
    ("ops", "rule(X).", 8),
    ("ops", "fact(F), F = (A likes B).", 4),
    ("ops", "neg(N).", 4),
    ("ops", "X = (p ===> q), X =.. L.", 4),
    # Arithmetic.
    ("arith", "fact(20, F).", 4),
    ("arith", "fib(15, F).", 4),
    ("arith", "gcd(1071, 462, G).", 4),
    ("arith", "sign(-3, A), sign(0, B), sign(7, C).", 4),
    ("arith", "sum_to(100, S).", 4),
    ("arith", "collatz(6, L).", 4),
    ("empty", "X is 7 / 2, Y is 8 / 2, Z is 7 // 2, W is -7 // 2.", 4),
    ("empty", "X is -7 mod 3, Y is -7 rem 3, Z is 7 mod -3, W is -7 div 2.", 4),
    ("empty", "X is 2 ** 10, Y is 2 ** -1, Z is 2.0 ** 3, W is 2 ^ 62.", 4),
    ("empty", "X is max(3, 4.0), Y is min(3, 3.0), Z is abs(-5), W is sign(-2.5).", 4),
    ("empty", "X is sqrt(16), Y is truncate(3.7), Z is round(-2.5), W is ceiling(2.1), V is floor(-2.1).", 4),
    ("empty", "X is 5 /\\ 3, Y is 5 \\/ 3, Z is 5 xor 3, W is \\ 5, V is 1 << 10, U is -16 >> 2.", 4),
    ("empty", "X is float(7), Y is integer(2.5), Z is float_integer_part(3.7).", 4),
    ("empty", "X is cot(1.0).", 4),
    ("empty", "X is pi, Y is e.", 4),
    ("empty", "X is 9223372036854775807 + 0.", 4),
    ("empty", "1 =:= 1.0, 1 =\\= 2, 1 < 2.0, 2 >= 2, 3 =< 3.0.", 4),
    ("empty", "catch(X is 1 / 0, error(E, _), true).", 4),
    ("empty", "catch(X is foo + 1, error(E, _), true).", 4),
    ("empty", "catch(X is Y + 1, error(E, _), true).", 4),
    ("empty", "catch(X is 1.0 / 0, error(E, _), true).", 4),
    ("empty", "catch(X is 7 mod 0, error(E, _), true).", 4),
    ("empty", "catch(X is 2.5 mod 2, error(E, _), true).", 4),
    ("empty", "succ(X, 4), succ(3, Y), plus(2, Z, 5).", 4),
    # Control.
    ("control", "first_p(X).", 8),
    ("control", "max_p(M).", 8),
    ("control", "soft(X).", 8),
    ("control", "soft_none(X).", 8),
    ("control", "ite_cut(X).", 8),
    ("control", "not_member(z, [a,b]).", 8),
    ("control", "not_member(a, [a,b]).", 8),
    ("control", "twice(p(X)).", 8),
    ("control", "apply_to(add(10), 5, R).", 8),
    ("control", "( p(X), X > 1 -> Y = big ; Y = small ).", 8),
    ("control", "( p(X) -> true ; X = none ).", 8),
    ("control", "( fail -> X = a ; X = b ).", 8),
    ("control", "( p(X), q(Y) ; X = z, Y = z ).", 16),
    ("control", "call((p(X), !)), q(Y).", 16),
    ("control", "G = p(X), call(G).", 8),
    ("control", "\\+ \\+ X = 1.", 8),
    ("control", "once(p(X)).", 8),
    ("control", "ignore(fail), ignore(p(X)).", 8),
    ("control", "forall(p(X), X > 0).", 8),
    ("control", "forall(p(X), X > 1).", 8),
    ("control", "not(p(4)).", 8),
    ("control", "p(X), X \\== 2.", 8),
    # Exceptions.
    ("exceptions", "safe_div(1, 0, Z).", 4),
    ("exceptions", "safe_div(7, 2, Z).", 4),
    ("exceptions", "guarded(true, R).", 4),
    ("exceptions", "guarded(throw(my_ball), R).", 4),
    ("exceptions", "catch(deep(50), B, true).", 4),
    ("exceptions", "cleanup(R).", 4),
    ("exceptions", "catch(choice_then_throw(X), found(Y), true).", 4),
    ("exceptions", "catch(throw(f(X, Y)), f(1, Z), true).", 4),
    ("exceptions", "catch(undefined_pred_xyz, error(existence_error(procedure, PI), _), true).", 4),
    ("exceptions", "catch(call(1), error(E, _), true).", 4),
    ("exceptions", "catch(call(_), error(E, _), true).", 4),
    ("exceptions", "catch(atom_length(X, L), error(E, _), true).", 4),
    ("exceptions", "catch(atom_length(f(x), L), error(E, _), true).", 4),
    ("exceptions", "catch(functor(T, foo, -1), error(E, _), true).", 4),
    ("exceptions", "X = 1, catch((X = 1, throw(t)), t, true).", 4),
    ("exceptions", "catch(throw(a), b, true).", 4),
    # All-solutions.
    ("allsol", "findall(N-A, age(N, A), L).", 4),
    ("allsol", "findall(X, member(X, []), L).", 4),
    ("allsol", "findall(X-Y, (member(X, [1,2]), member(Y, [a,b])), L).", 4),
    ("allsol", "findall(X, member(X, [a,b]), L, [z]).", 4),
    ("allsol", "bagof(N, age(N, 11), L).", 4),
    ("allsol", "bagof(N, age(N, 99), L).", 4),
    ("allsol", "bagof(N, age(N, A), L).", 8),
    ("allsol", "bagof(N, A^age(N, A), L).", 8),
    ("allsol", "setof(A-N, age(N, A), L).", 8),
    ("allsol", "setof(X, Y^likes(X, Y), L).", 8),
    ("allsol", "setof(X, likes(X, Y), L).", 8),
    ("allsol", "setof(C-Ns, setof(N, class(N, C), Ns), L).", 8),
    ("allsol", "aggregate_all(count, age(_, _), C).", 4),
    ("allsol", "aggregate_all(sum(A), age(_, A), S).", 4),
    ("allsol", "aggregate_all(max(A), age(_, A), M).", 4),
    ("allsol", "aggregate_all(bag(N), age(N, 11), B).", 4),
    ("allsol", "findall(X, (member(X, [3,1,2]), X > 1), L), msort(L, S).", 4),
    # Database.
    ("database", "bump, bump, counter(X).", 4),
    ("database", "bump(5), counter(X).", 4),
    ("database", "retract(item(b)), findall(X, item(X), L).", 4),
    ("database", "retract(item(X)).", 4),
    ("database", "retractall(item(_)), findall(X, item(X), L).", 4),
    ("database", "add_edges, findall(A-B, edge(A, B), L).", 4),
    ("database", "edge(X, Y).", 4),
    ("database", "assertz((sq(X, Y) :- Y is X * X)), sq(7, R).", 4),
    ("database", "assertz(fresh(1)), asserta(fresh(0)), findall(X, fresh(X), L).", 4),
    ("database", "clause(bump, Body).", 4),
    ("database", "assertz(t(1)), assertz(t(2)), t(X), assertz(t(3)).", 8),
    ("database", "catch(assertz((foo :- 1)), error(E, _), true).", 4),
    # DCG.
    ("dcg", "phrase(greeting, [hello, W]).", 8),
    ("dcg", "phrase(greeting, [hello, nobody]).", 8),
    ("dcg", "phrase(digits(Ds), \"123\", R).", 8),
    ("dcg", "phrase(expr(V), \"12+30-2\").", 8),
    ("dcg", "phrase(anbn, [a,a,b,b]).", 8),
    ("dcg", "phrase(anbn, [a,b,b]).", 8),
    ("dcg", "phrase(([a], [b]), L).", 8),
    # Term inspection and construction.
    ("empty", "functor(foo(a, b, c), N, A).", 4),
    ("empty", "functor(T, point, 3).", 4),
    ("empty", "functor(T, abc, 0), functor(7, N, A).", 4),
    ("empty", "arg(2, f(a, b, c), X).", 4),
    ("empty", "arg(N, f(a, b), X).", 8),
    ("empty", "foo(a, b) =.. L, T =.. [bar, 1, 2], X =.. [atom].", 4),
    ("empty", "copy_term(f(X, Y, X), C).", 4),
    ("empty", "term_variables(f(X, g(Y, X), _Z), Vs).", 4),
    ("empty", "X = f(A, B), A = 1, B = 2.", 4),
    ("empty", "f(X, b) = f(a, Y).", 4),
    ("empty", "X = f(X).", 4),
    ("empty", "f(X, Y) == f(X, Y), f(X) \\== f(Y).", 4),
    ("empty", "compare(O1, 1, a), compare(O2, f(a), g), compare(O3, 1.0, 1), compare(O4, X, 1).", 4),
    ("empty", "msort([b, 1, a, 2.0, f(x), \"s\", Z], L).", 4),
    ("empty", "sort([c, a, b, a], L), sort(0, @>=, [1, 3, 2, 3], D), sort(1, @<, [f(2, a), f(1, b), f(2, c)], K).", 4),
    ("empty", "keysort([b-1, a-2, b-0, a-1], L).", 4),
    ("empty", "f(A, B) =@= f(C, D), \\+ f(A, A) =@= f(C, D).", 4),
    ("empty", "atom(foo), \\+ atom(1), number(1.5), integer(3), float(3.0), atomic(\"\"), compound(f(x)), callable(foo), is_list([a]), \\+ is_list([a|_]), var(_), nonvar(a), ground(f(a)), \\+ ground(f(_)).", 4),
    # Atoms and characters.
    ("empty", "atom_codes(abc, C), atom_codes(A, [0'x, 0'y]).", 4),
    ("empty", "atom_chars(abc, C), atom_chars(A, [x, y]).", 4),
    ("empty", "char_code(C, 65), char_code(b, N).", 4),
    ("empty", "atom_length(hello, N).", 4),
    ("empty", "atom_concat(abc, def, X).", 4),
    ("empty", "atom_concat(X, Y, abc).", 8),
    ("empty", "sub_atom(hello, B, 2, A, ll).", 8),
    ("empty", "sub_atom(abc, B, L, A, S).", 16),
    ("empty", "number_codes(N, \"42\"), number_codes(M, \" -3.5\"), atom_number('17', K).", 4),
    ("empty", "atom_number(foo, N).", 4),
    ("empty", "atomic_list_concat([a, b, 1, 2.5], X), atomic_list_concat([a, b], '-', Y), atomic_list_concat(P, ',', 'x,y,z').", 4),
    ("empty", "upcase_atom('Hello World', U), downcase_atom('ABC', D).", 4),
    ("empty", "term_to_atom(f(X, 'A', [1]), A).", 4),
    # Library list predicates.
    ("empty", "append(X, Y, [1, 2]).", 8),
    ("empty", "append([[1], [2, 3], []], L).", 4),
    ("empty", "length(L, 2), length([a, b, c], N).", 4),
    ("empty", "length(L, N).", 3),
    ("empty", "reverse([1, 2, 3], R), last([1, 2, 3], La), nth0(1, [a, b, c], E0), nth1(1, [a, b, c], E1).", 4),
    ("empty", "nth1(I, [a, b, c], E).", 8),
    ("empty", "member(X, [a, b, c]), memberchk(b, [a, b, b]).", 8),
    ("empty", "select(b, [a, b, c], R), selectchk(a, [a, a], R2).", 8),
    ("empty", "select(X, [1, 2, 3], R).", 8),
    ("empty", "permutation([1, 2, 3], P).", 8),
    ("empty", "sum_list([1, 2, 3.5], S), max_list([3, 1, 4], Mx), min_list([3, 1, 4], Mn).", 4),
    ("empty", "numlist(1, 5, L), between(1, 3, X).", 8),
    ("empty", "between(3, 1, X).", 4),
    ("empty", "msort([c, a, b], S), list_to_set([a, b, a, c, b], T).", 4),
    ("empty", "delete([a, b, a, c], a, D), subtract([1, 2, 3, 4], [2, 4], S), intersection([1, 2, 3], [3, 1], I), union([1, 2], [2, 3], U).", 4),
    ("empty", "flatten([1, [2, [3, 4]], [], [[5]]], F).", 4),
    ("empty", "exclude([X] >> (X > 2), [1, 2, 3], L).", 4),
    ("empty", "maplist(succ, [1, 2, 3], L), foldl(plus, [1, 2, 3], 0, S).", 4),
    ("empty", "include(integer, [a, 1, b, 2], I), partition(atom, [a, 1, b, 2], A, N).", 4),
    ("empty", "maplist(=(Z), [X, Y]), Z = q.", 4),
    ("empty", "pairs_keys_values(P, [a, b], [1, 2]), pairs_values([x-1, y-2], V).", 4),
    ("empty", "max_member(M, [3, 1, 4]), min_member(N, [b, a, c]).", 4),
    ("lists", "my_len([a, b, c], N).", 4),
    ("lists", "numlist(1, 300, L), my_len(L, N), sum_list(L, S), last(L, La).", 4),
    ("lists", "length(L, 400), maplist(=(x), L), msort(L, [H|_]).", 4),
    # Output.
    ("empty", "write(f('A', b, \"c\")), nl.", 4),
    ("empty", "writeq(f('A', b, [1, 2])), nl.", 4),
    ("empty", "print(1 + 2), nl, write_canonical([a, 'B']), nl.", 4),
    ("empty", "format(\"~w and ~a: ~d~n\", [foo, bar, 42]).", 4),
    ("empty", "format(\"~q|~a|~s~n\", ['A b', 'A b', [104, 105]]).", 4),
    ("empty", "format(\"~2f ~e~n\", [3.14159, 2.5]).", 4),
    ("empty", "format(\"no args~n\"), format(\"~~ ~c~n\", [65]).", 4),
    ("empty", "format(\"~w~n\", hello).", 4),
    ("empty", "tab(3), write(x), nl.", 4),
    # Family program (classic Horn regression with negation).
    ("family", "grandparent(tom, X).", 8),
    ("family", "ancestor(tom, X).", 16),
    ("family", "mother(M, C).", 8),
    ("family", "childless(P).", 8),
    ("family", "setof(P, C^parent(P, C), Ps).", 4),
    ("family", "aggregate_all(count, ancestor(tom, _), N).", 4),
]
