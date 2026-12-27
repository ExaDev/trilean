# trilean-regex

A portable regular-expression grammar over UTF-16 code units, with a Thompson-construction matcher that never backtracks. The grammar is a true regular language, so a pattern means the same wherever it is compiled to: here, in a database's own engine, or in an ECMAScript `RegExp` when `compile_ecmascript_subset` accepts it.

`compile_ecmascript` is the crate's other language: the whole of an unflagged ECMAScript `RegExp` (lookarounds, backreferences, named groups, modifiers and the Annex B forms), for a host with no JavaScript engine that has to answer as one does. A pattern that needs backtracking has its work and its pending alternatives bounded, and returns an error past them.

The [`trilean-regex`](https://www.npmjs.com/package/trilean-regex) npm package is built from this crate as WebAssembly. Part of [trilean](https://github.com/ExaDev/trilean).

MIT licensed.
