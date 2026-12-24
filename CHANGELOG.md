# Changelog

Every release of Ashly, newest first.

## Unreleased

## 0.2.2 - 2026-12-24

### Highlights

This release fixes bugs and adds no features. Four of the bugs gave a wrong result without an error, so update if your script does any of these:

- It appends to a log that another program renames while the script runs, as log rotation does. The appends kept going to the renamed file. They now start a new one.
- It gives `random:shuffle` a string of 80 characters or more. The result was a list of copies of the string. It is now the error that a shorter string has always given.
- It reads times with `time:parse`. Seconds from 61 to 99 were read as 59. They are now an error.
- It writes a table with the key `<<` as YAML. `yaml:parse` read that key back as a merge, so the data changed.

Saving a REPL session also keeps a symbolic link in place, where it used to leave a plain file. In Emacs, `indent-region` lays out quoted data as `ashly fmt` does, and stickers work after a tab or a wide character.

### Language

#### Bug fixes

- a frame of a standard module shown with --core-frames names its module, where only those of ashly/os, random and regex had
- a return out of many nested bodies with deferred forms takes time in proportion to their number, where it looked for its block and cleared every register again after each

### Standard library

#### Bug fixes

- yaml:string writes the string << in quotes, where yaml:parse read it back as a merge key
- csv:string quotes a field starting with U+FEFF, where csv:parse refused text whose first field did
- random:shuffle refuses a string of 80 characters or more as it does a shorter one, where it gave a list of copies of the string
- time:parse refuses the seconds 61 to 99, where it read them as 59 as it does a leap second's 60
- file:append, write and resize open their path anew once another program has renamed, replaced or removed the file kept open, where they went on changing the old one

### Tools

#### Bug fixes

- saving a session or rewriting a full history keeps a symbolic link at its path and writes the file it names, where a plain file took the link's place
- test, lint and fmt given the directory / read the files below it, where they looked for them from the working directory
- a debugger callback that replaces its interpreter ends the run with its error, where the run panicked, and the replacement runs on

### Editors

#### Bug fixes

- a sticker after a tab or a wide character arms, its column sent in characters, where the column on the screen was sent
- visiting a place from the inspector or the trace lands on its form after a tab or a wide character, where point stopped short of it
- the trace buffer's more button shows the next entries while a traced call still runs, where it repeated the entries shown
- N and P in a sticker replay showing no recording say so, where they ended in a Lisp type error
- indent-region lays out data as ashly fmt does after a line closing one list and opening another, where it moved the line after it

## 0.2.1 - 2026-12-24

### Highlights

This release fixes bugs and adds no features. Three of the bugs changed what a script did without giving an error, so update from 0.2.0 if yours does any of these:

- It passes a variable to `file:write`, `file:append` or another function that changes a file, and reads the variable afterwards. The variable held `()` from then on.
- It appends to a file, runs a program that replaces the file, and appends again. The second append was lost.
- It has an `if` whose test is a `let` that gives its variable when it is true and tests it again when it is false. The `if` could take the wrong branch.

### Language

#### Bug fixes

- an interpreter a host's thread-local holds drops at its thread's end once the thread's list of noted structures has ended, collecting no noted structure then, where reading the ended list aborted the process
- a variable read only after a block a function returns to keeps its value for that return, where bytecode read it as () once every other way through the block left past the reading
- a test that is a let shaped as an or keeps its variable where more than the or reads it, where a third part naming it read another variable, so the wrong branch ran

### Core library

#### Bug fixes

- a line, WebSocket frame or decompressed piece is given without moving the bytes held after it, where http:lines copied all that was left of its chunk twice for every line
- each lane of the string hash starts from a secret of its own, two more drawn once in each process, so keys repeating a word in two lanes no longer share a hash once in 2^30 pairs
- a record held in another's field by default is made by its maker, where one whose maker has a name of its own had failed as an undefined function
- a variable set to a failing put, append or with of itself keeps what an argument of the call set it to, where bytecode had put its old value back over that

### Standard library

#### Bug fixes

- a member's name, comment and extra field are passed as they arrive, where a header over many chunks was held and searched again from its start at every chunk
- process:wait gives all the output not yet read when asked again after a stop, where what it had read before the stop was lost
- process:lines searches a line a stop cut short on from where it ran out, where it searched it again from its start
- a stop cutting os:input-bytes short leaves what it had read for the next read, where it was lost, and os:input-lines searches a cut line on from where it ran out
- a relative program is found from a relative :directory, where the directory was joined twice
- http:lines searches each chunk for a line's end once, where a line over many chunks was joined and searched again from its start at every chunk
- an item of a body stream that is a list is a type error, where it was sent as the chunk that ends the body
- a line of http:lines that is not text is passed as it is refused, where every later read failed on it again
- a program that cannot start leaves the output of the process given as its input unread, where it was lost and reading it said it went to another process
- a lookaround calling a group the pattern lacks is refused as not a pattern, where it panicked
- a call of ashly/process closes the file kept open, so an append after a program replaced the file is not lost
- a variable given to file:write, append, resize, replace, copy, rename, remove or make-directory keeps its value, where it became () once the file was changed

### Tools

#### Bug fixes

- a let's variables leave a bytecode frame's list as the let ends, where the let's value had kept them listed reading that value

### Editors

#### Bug fixes

- a long message from ashly is joined once it is whole and each message is taken without copying those after it, where all that had arrived was copied again at every piece and every message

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
