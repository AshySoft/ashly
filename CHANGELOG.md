# Changelog

Every release of Ashly, newest first.

## Unreleased

This release fixes bugs and adds no features. Three of the bugs changed what a script did without giving an error, so update from 0.2.0 if yours does any of these:

- It passes a variable to `file:write`, `file:append` or another function that changes a file, and reads the variable afterwards. The variable held `()` from then on.
- It appends to a file, runs a program that replaces the file, and appends again. The second append was lost.
- It has an `if` whose test is a `let` that gives its variable when it is true and tests it again when it is false. The `if` could take the wrong branch.

## 0.2.0 - 2026-12-13

### Highlights

The first release of Ashly, an interactive, embeddable Lisp-2 with value semantics, imperative lexical state, data-oriented storage and an unusually performance-conscious runtime. This section sums up what Ashly offers, and each later release lists what changed since the one before it.

### Language

- Functions and variables have names of their own, only `false` is false, and `=` is the one equality test, comparing numbers by value and collections by what they hold.
- Lists, strings, tables, sets, vectors and records never change. A changed copy shares what it kept with the original, and a value nothing else holds is changed in place.
- Local variables can be set, and every closure over a variable sees each change to it. A file's top-level values are constants.
- `if` takes any number of tests before its else, `let` binds in order and `flet` binds local functions. `case`, `typecase`, `for`, `while`, `until`, `block` and `defer` cover the rest of control.
- Required, rest and keyword parameters, patterns that take lists, vectors, tables and records apart, and `...` to spread a series into a call.
- Methods chosen by the types or values of their arguments, over records and type groups of your own.
- Macros written with backquote templates, with `gensym`, `with-gensyms` and `once-only` for hygiene and `expand` and `expand-all` to see what a macro makes.
- Every error has one of a closed set of kinds and names the line and column it came from and each call it passed through. `try` catches one and hands its kind and data to a handler.
- Tail calls are guaranteed, so a function that calls itself last runs as a loop at any depth.
- A file is a module that exports the names others may use, and a package is a directory of modules found on the module path.

### Core library

- Integers that grow as large as they need to, fixed-width integers from `int8` to `uint64` for working with bits, and floats of 64 and 32 bits.
- Tables and sets beside lists and vectors, each keeping the order its keys or members were added in.
- Vectors that hold numbers of one element type packed in memory, from `:int8` to `:float64`, with arithmetic that takes a whole vector at once.
- Series functions such as `map`, `filter`, `reduce`, `sort` and `zip` that take any collection, and streams that compute each item only when asked for it.
- Strings with case mapping, normalization and splitting into graphemes, words and sentences as Unicode defines them, and `format` for filling templates.

### Standard library

- Files and directories: reading, writing and streaming files, walking directories, paths, temporary files, and replacing a file whole so a failed write leaves the old one in place.
- Processes, the environment, standard streams and exit status.
- Networking: TCP and UDP sockets, TLS, URLs, an HTTP client and server, and WebSockets.
- Data formats: JSON, CSV, TOML, YAML, Base64, hexadecimal and numbers in bytes.
- Regular expressions, dates and time zones, decimals, math, statistics, random numbers, bits and hashes, with compression in deflate, gzip, zlib and zstd.
- Property tests that shrink a failing input to a small one that still fails, shown with the seed that repeats it.

### Tools

- `ashly` is one program with nothing else to install. Each release carries it for Linux, macOS and Windows on x86_64 and 64-bit ARM, and Cargo builds it on FreeBSD, NetBSD and OpenBSD as well.
- It runs scripts and a REPL that edits whole entries with Emacs's keys, keeps its history across sessions, completes names and shows signatures as you type.
- `ashly test` runs the tests below a directory, `ashly fmt` lays out code and `ashly lint` warns of unused names, hidden core names and unreachable forms.
- `--profile` prints each function's time and the values it made, and `--flame` writes a flame graph.
- `--grant-read`, `--grant-write`, `--grant-net` and `--grant-run` give a script only the files, network hosts and programs they name.
- The interpreter is a Rust library. A host embeds it to load code and call functions, adds modules of its own and decides what its scripts may reach.

### Editors

- The Emacs package edits `.ash` files and runs a REPL beside them, sharing one interpreter with the commands that load and compile your code.
- Completion, signatures at point, a jump to any definition including core's own Ashly text, and macro expansion in place.
- An inspector that opens any value part by part, and a debugger that stops on an uncaught error with every call alive, runs code in any frame and runs a call again once its function is fixed.
- Tracing that records each call of a function as a tree, stickers that record each value a form gives, and the profiler's report and flame graph.
- Tests run from the editor, formatting through `ashly fmt` and lint warnings through Flymake.
