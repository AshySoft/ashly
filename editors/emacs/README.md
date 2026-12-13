<p align="center">
  <img src="../../site/static/logo.svg" alt="" width="96">
</p>

# Ashly for Emacs

`ashly.el` connects Emacs to a running Ashly, the way SLY does for Common Lisp. You edit `.ash` files with a REPL beside them, and the files and the REPL share one interpreter, so a function you compile from a file is the one the REPL calls next.

## Installing

The package needs Emacs 30.1 or later and the `ashly` program, which the [installation guide](https://ashysoft.github.io/ashly/manual/#installation) explains how to get. With `use-package`, this installs the package from this repository:

```elisp
(use-package ashly
  :vc (:url "https://github.com/AshySoft/ashly" :lisp-dir "editors/emacs"))
```

From a clone of the repository, put this directory on your `load-path` and `(require 'ashly)` instead.

If `ashly` isn't on your `exec-path`, set `ashly-program` to the program's file name. The [macrostep](https://github.com/emacsorphanage/macrostep) package adds macro expansion in place, and [company](https://company-mode.github.io/) shows each completion's kind in its popup. Neither is required.

## Getting Started

Open an `.ash` file and run `M-x ashly`. It starts `ashly` at your project's root and opens a REPL connected to it. Type an expression at the prompt and press `RET` to run it.

Back in the file, `C-c C-c` compiles the top-level form at point, and `M-x ashly-load-file` loads the whole file. `M-x ashly-sync` switches the REPL to the file's module, so the names the file defines are the ones the REPL sees.

## Writing Code

`ashly-mode` highlights and indents Ashly the way `ashly fmt` lays it out, and treats `[]` and `{}` as delimiters for structural editing. `M-x ashly-format-buffer` lays out the whole buffer through `ashly fmt` and keeps your place.

While the REPL runs, the editor knows what your code defines:

- Completion at point offers every name the buffer's module can write, matched flexibly, so `tw` finds `take-while`.
- ElDoc shows the signature of the call around point, with the parameter at point highlighted.
- `M-.` goes to a name's definition, including core's own Ashly source.
- `macrostep-expand` expands the macro call at point in place.
- With `flymake-mode` on, loading a file or compiling a form marks the warnings `ashly lint` gives, such as unused locals and calls with the wrong number of arguments.

## The REPL

Each value the REPL shows has a number. Type `##` to see every value's number, and write `##3` in an entry to use value 3.

| Key | Action |
|---|---|
| `RET` | Run the entry when its forms are whole, else start a new indented line |
| `M-RET` | Start a new line without running the entry |
| `,` at an empty prompt | Quit, restart or clear the REPL |
| `C-c C-c` | Stop the running entry in the debugger |

The REPL keeps its input history across sessions in `ashly-repl-history-file`.

## Testing

| Command | Runs |
|---|---|
| `ashly-test-at-point` | The `test` form at point |
| `ashly-test-file` | The file's tests, after loading it |
| `ashly-test-project` | `ashly test` at the project's root |

The echo area shows how many tests passed and failed. Failures land in a buffer where `RET` on a failure, or `next-error`, goes to the line that failed.

## Inspector

`RET` on a value the REPL shows, or on the last error, opens it in the inspector. `ashly-inspect-defun` and `ashly-inspect-last-expression` do the same for a form in a file. The inspector lists a value's parts, a page at a time for a long one, down to the variables a function closes over.

| Key | Action |
|---|---|
| `RET` | Open the part at point |
| `l` / `n` | Go back / forward |
| `g` | Read the value again |
| `M-RET` | Copy the part at point to the REPL as a new numbered value |
| `q` | Close the inspector |

## Debugger

An error your code doesn't catch stops in the debugger with every call still waiting. Each frame shows the arguments it was called with, and you can fix a function with `C-c C-c` in its file and then run the call again.

| Key | Action |
|---|---|
| `n` / `p` | Move to the next / previous frame |
| `t` or `RET` | Show the frame's place and variables |
| `v` | Show the frame's place in its file |
| `e` | Run a form in the frame and show its value |
| `i` | Run a form in the frame and inspect its value |
| `r` | Run the frame's call again with its arguments |
| `R` | Return a value you give from the frame |
| `0` to `9` | Choose that restart |
| `c` | Continue an entry that `C-c C-c` stopped |
| `a` | Let the error go on |
| `Q` | Give up every level |

An error in a form you run in a frame stops one level deeper.

## Tracing

`C-c C-t` traces the function named at point, or stops tracing it, and `M-x ashly-untrace-all` stops them all. Each call of a traced function is recorded with its arguments and its result, and `C-c T` shows the calls as a tree. `RET` on a call shows where its function is defined, and `RET` on an argument or result opens it in the inspector. In the tree, `g` reads new calls and `C-k` clears them.

## Stickers

A sticker records each value a form gives as your code runs. `C-c C-s C-s` puts one on the form at point, or takes it off, and loading the file or compiling the form arms it. A sticker's color tells whether it has recordings, and hovering over it shows the newest. `M-x ashly-inspect-sticker` opens the newest value in the inspector.

`C-c C-s C-r` replays every recording in the order it was made, showing its sticker in the file:

| Key | Action |
|---|---|
| `n` / `p` | Move to the next / previous recording |
| `x` | Skip this sticker's recordings |
| `F` | Clear the recordings |
| `q` | Leave the replay |

With `M-x ashly-toggle-break-on-stickers` on, reaching a sticker's form stops in the debugger, and `c` lets it go on.

## Profiler

`M-x ashly-toggle-profiling` turns profiling on or off. While it is on, the profiler notes about once a millisecond which functions are running, and counts each value every function makes. `M-x ashly-show-profile` shows each function's own time, its time including the functions it calls, and what it made. `RET` on a function goes to its definition. `M-x ashly-write-flame-graph` writes the samples as folded stacks, which [speedscope](https://www.speedscope.app/) draws as a flame graph.

## Settings

| Setting | What it does |
|---|---|
| `ashly-program` | The `ashly` program to run, by name or file name |
| `ashly-core-frames` | List the calls inside core's own functions in errors, from the next start |
| `ashly-repl-history-file` | Where the REPL keeps its history, or `nil` for none |

## Running the Package's Tests

```sh
emacs --batch -L . -l ashly-tests.el -f ert-run-tests-batch-and-exit
```

The tests that talk to a running Ashly use the program `ASHLY_PROGRAM` names, or a debug build in this repository, and are skipped when neither exists.

## License

The package is part of Ashly and released under the [MIT license](../../LICENSE).
