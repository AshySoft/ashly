<p align="center">
  <img src="site/static/wordmark.svg" alt="Ashly" width="420">
</p>

<p align="center">
  <a href="https://github.com/AshySoft/ashly/actions/workflows/tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/AshySoft/ashly/tests.yml?branch=dev&label=tests" alt="Tests"></a>
  <a href="https://github.com/AshySoft/ashly/releases/latest"><img src="https://img.shields.io/github/v/release/AshySoft/ashly?color=ff7701" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AshySoft/ashly?color=78848f" alt="MIT license"></a>
  <a href="https://ashysoft.github.io/ashly/"><img src="https://img.shields.io/badge/docs-ashysoft.github.io-ff7701" alt="Documentation"></a>
</p>

<p align="center">
  <b>An interactive, embeddable Lisp-2 with value semantics, imperative lexical state, data-oriented storage and an unusually performance-conscious runtime.</b>
</p>

<p align="center">
  <a href="https://ashysoft.github.io/ashly/">Documentation</a> |
  <a href="https://ashysoft.github.io/ashly/manual/">Manual</a> |
  <a href="https://ashysoft.github.io/ashly/core-reference/">Core Reference</a> |
  <a href="https://ashysoft.github.io/ashly/standard-library/">Standard Library</a> |
  <a href="editors/emacs">Emacs package</a>
</p>

Ashly is a Lisp for programs you write by hand and keep changing while they run. You grow them at a REPL one function at a time, and every value you make stays exactly as you made it. Your code still keeps its state in plain local variables and updates them the way imperative code does. Underneath, the runtime keeps those values cheap. A new value shares whatever it has in common with the old one, and a value nothing else holds is changed in place.

## A Taste

```lisp
user> (record point x y)
point
user> (const origin (point :x 0 :y 0))
origin
user> (put origin :x 3)
#[point :x 3 :y 0]
user> origin
#[point :x 0 :y 0]
user> (let ((visits 0)) (fn visit () (inc visits)))
visit
user> (list (visit) (visit) (visit))
(1 2 3)
user> (method describe ([p point]) "a point")
describe
user> (method describe ([n :number]) "a number")
describe
user> (list (describe origin) (describe 2.5))
("a point" "a number")
user> (* [1.5 2.5 4.0] 2)
[3.0 5.0 8.0]
```

`put` gave back a new point and left `origin` as it was. `visits` is an ordinary variable that `visit` closes over and changes. `describe` has a method for each type it handles, and the last entry multiplies a whole vector of packed floats at once.

## What It Offers

- **Interactive.** Ashly is built around the REPL. Redefine a function at the prompt and the code calling it uses the new definition from the next call on. The [Emacs package](editors/emacs) puts a REPL beside your files, with completion, signatures as you type and a jump to any definition. Its inspector opens any value part by part, and an error your code doesn't catch stops in its debugger with every call still waiting, so you can fix a function and run the call again. It traces calls and profiles your code, and a sticker on a form records each value the form gives as your code runs.
- **Embeddable.** The interpreter is a Rust library. A host program loads Ashly code and calls its functions, passing values back and forth. It can add modules of its own, written in Rust or in Ashly, and it decides which files, network hosts and programs its scripts may reach.
- **A Lisp-2.** Functions and variables have names of their own, as in Common Lisp, so a variable named `list` leaves the `list` function alone.
- **Value semantics.** Lists, strings, tables, sets, vectors and records never change. Sharing one is always safe, and a changed copy shares everything it didn't change with the original.
- **Imperative lexical state.** Local variables can be set, and a closure keeps changing the variables it captured. State lives in the scope of the code that uses it, where you can see it.
- **Data-oriented storage.** A vector of numbers holds them packed in memory as one type, from `:uint8` to `:float64`, and arithmetic takes a whole vector at once. Integers grow as large as they need to, and the fixed widths are there when you work with bits.
- **Performance-conscious.** Each form compiles to bytecode for a register machine. A value nothing else holds is changed in place, so a loop that builds a table one key at a time doesn't copy the table at each step. A call in tail position reuses its caller's frame, so recursion in tail position runs as a loop at any depth.

## Where It Comes From

Ashly draws on Common Lisp, Clojure, Scheme, Julia, Arc and Rust. It takes separate names for functions and variables from Common Lisp, persistent collections from Clojure, guaranteed tail calls from Scheme, methods chosen by the types of their arguments and packed numeric arrays from Julia, short forms such as `fn` from Arc, and ownership from Rust. Several of them let the implementation do less work. A value that never changes is shared without a copy, and ownership tells the runtime when it can change one in place. A homogeneous numeric vector stores its elements in packed, unboxed form, and arithmetic operates directly on that representation.

The result is immutability without the dogma of functional programming. Persistent collections, ownership the compiler helps track, packed numeric data, multimethods and imperative lexical bindings are designed to work together, so you write a loop that updates a variable whenever that is the clearest way to say what you mean, and every value you pass around stays safe to share.

## Batteries

The `ashly` command is a single program with nothing else to install, and it runs on Linux, macOS, Windows, FreeBSD, NetBSD and OpenBSD. Besides running scripts and the REPL, it runs your tests, formats and lints your code, prints a profile or writes a flame graph, and can run a script with only the files, network hosts and programs you grant it.

The standard library has modules for files and directories, processes, sockets, HTTP clients and servers, WebSockets, URLs, JSON, CSV, TOML, YAML, regular expressions, dates and time zones, decimals, statistics, random numbers, hashes, Base64 and compression.

## Getting Started

The [documentation](https://ashysoft.github.io/ashly/) starts with [installing Ashly](https://ashysoft.github.io/ashly/manual/#installation) and a first REPL session, then teaches the whole language. The [changelog](CHANGELOG.md) lists what each release changed.

## License

Ashly is released under the [MIT license](LICENSE).
