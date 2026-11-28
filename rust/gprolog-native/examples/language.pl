% Generation 28 tour of the Rust-native language surface.
% Run:  gprolog-rs examples/language.pl 'demo.'

:- dynamic visited/1.
:- op(700, xfx, ===>).

% N-queens: arithmetic, negation, between/3 and findall/3.
queens(N, Qs) :- numlist(1, N, Ns), permutation(Ns, Qs), safe(Qs).
safe([]).
safe([Q|Qs]) :- \+ attacks(Q, Qs, 1), safe(Qs).
attacks(Q, [Q1|_], D) :- ( Q - Q1 =:= D ; Q1 - Q =:= D ).
attacks(Q, [_|Qs], D) :- D1 is D + 1, attacks(Q, Qs, D1).

% A DCG over character codes: sums such as "12+30+0".
sum(V) --> num(A), ( "+" -> sum(B), { V is A + B } ; { V = A } ).
num(V) --> digits(Ds), { number_codes(V, Ds) }.
digits([D|T]) --> digit(D), ( digits(T) -> [] ; { T = [] } ).
digit(D) --> [D], { code_type_digit(D) }.
code_type_digit(D) :- D >= 0'0, D =< 0'9.

% Exceptions with ISO error terms.
safe_div(X, Y, R) :- catch(R is X / Y, error(E, _), R = failed(E)).

% The clause database: a graph walk that records visited nodes.
edge(a, b). edge(b, c). edge(c, a). edge(c, d).
walk(N) :- visited(N), !.
walk(N) :- assertz(visited(N)), forall(edge(N, M), walk(M)).

% User-defined operators.
rule(rain ===> wet).

demo :-
    findall(Q, queens(6, Q), Solutions), length(Solutions, Count),
    Solutions = [First|_],
    format("6-queens: ~d solutions, first ~w~n", [Count, First]),
    phrase(sum(S), "12+30+0"),
    format("parsed 12+30+0 = ~d~n", [S]),
    safe_div(7, 2, A), safe_div(1, 0, B),
    format("7/2 = ~w, 1/0 = ~w~n", [A, B]),
    walk(a), findall(N, visited(N), Seen),
    format("visited from a: ~w~n", [Seen]),
    rule(If ===> Then),
    format("~w implies ~w; ~q~n", [If, Then, 'quoted atom']),
    setof(K-V, member(K-V, [b-2, a-1, c-3, a-1]), Set),
    format("setof: ~w~n", [Set]).
