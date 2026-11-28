% SPDX-License-Identifier: LGPL-3.0-or-later OR GPL-2.0-or-later
% Gen28 SWI-Prolog reference driver. Prints answers in the gprolog-rs CLI
% format: one line per solution, `Name = Value, ...` written with
% writeq/1 at priority 699, `true.` for a binding-free success and
% `false.` when there is none. An uncaught exception prints `EXCEPTION`.
:- set_prolog_flag(double_quotes, codes).

% File and Text are atoms (double_quotes=codes would make strings lists).
gen28_run(File, Text, Limit) :-
    consult(File),
    nb_setval(gen28_count, 0),
    (   catch(term_string(Goal, Text, [variable_names(Bindings)]), E,
              (format("SYNTAX ~q~n", [E]), fail))
    ->  catch(gen28_solve(Goal, Bindings, Limit), _,
              (format("EXCEPTION~n"), nb_setval(gen28_count, -1))),
        nb_getval(gen28_count, Count),
        ( Count =:= 0 -> format("false.~n") ; true )
    ;   true
    ).

gen28_solve(Goal, Bindings, Limit) :-
    (   call(Goal),
        nb_getval(gen28_count, N0),
        N is N0 + 1,
        nb_setval(gen28_count, N),
        gen28_print(Bindings),
        N >= Limit
    ->  true
    ;   true
    ).

gen28_print([]) :- !, format("true.~n").
gen28_print(Bindings) :-
    gen28_pairs(Bindings, Parts),
    atomic_list_concat(Parts, ', ', Line),
    format("~w.~n", [Line]).

gen28_pairs([], []).
gen28_pairs([Name=Value|T], [Part|Ps]) :-
    with_output_to(string(S),
        write_term(Value, [quoted(true), priority(699), portray(false),
                           numbervars(false), max_depth(0)])),
    format(atom(Part), "~w = ~w", [Name, S]),
    gen28_pairs(T, Ps).
