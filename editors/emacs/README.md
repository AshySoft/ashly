# ashly.el

Emacs support for ashly, the scripting language of Ashyo.

- `ashly-mode` edits `.ash` files, with highlighting, indentation, and `[]` and `{}` as delimiters for structural editing.
- `ashly-format-buffer` lays out the buffer the way `ashly fmt` lays out a file and keeps your place in it. `ashly-mode` indents the way `ashly fmt` lays code out, so a line holding only a comment indents like the code after it.
- `M-x ashly` starts the `ashly` runner for the current project and opens a REPL connected to it. A `,` typed at an empty prompt offers to quit, restart or clear it, and `C-c C-c` there stops what is running.
- Each value the REPL shows has a number, counted from 0. When you type `##` in the REPL, every value shows its number, and the one your digits complete changes color. `##3` in an entry is that value. Clearing the REPL empties this history, so the numbers start again at 0.
- In a script's buffer, `ashly-load-file` loads the file into that process, `ashly-compile-defun` (`C-c C-c`) compiles the top-level form at point as part of the file's module, and `ashly-sync` switches the REPL to the file's module.
- With `flymake-mode` on, loading a file or compiling a form marks the warnings `ashly lint` gives for that code: unused locals and requires, local names that hide core's, forms that never run and calls with the wrong number of arguments.
- `ashly-test-at-point` compiles the `test` form at point and runs that test, `ashly-test-file` loads the file and runs its tests, and `ashly-test-project` runs `ashly test` at the project's root. The echo area shows how many passed and failed, and each failure lands in a buffer where `RET` on its place, or `next-error`, goes to the line that failed.
- `RET` on a value the REPL shows, or on the last error it shows, opens it in the inspector, as `ashly-inspect-defun` and `ashly-inspect-last-expression` do for a form in a script's buffer. The inspector lists the value's parts, a page at a time for a long one, down to the variables a function closes over. `RET` opens the part at point, `l` and `n` go back and forward, `g` reads the value again, `q` closes the inspector and `M-RET` copies the part at point to the REPL as a new numbered value.
- `xref-find-definitions` finds where a name is defined, in any file the process has loaded. A name core defines in ashly opens a read-only copy of core's text as the process runs it, and `macrostep-expand` expands macro calls in place.
- ElDoc shows the signature of the call around point, with the parameter the argument at point fills highlighted. Core's signatures are built in, and those of the file's own functions, macros, methods and records come from the running process.
- Completion at point offers the names the buffer's module can write: core's, built in, and the module's own and those of the modules it loaded, from the running process. Names match flexibly, so `tw` finds `take-while`, and company's popup shows each name's kind.

The runner has to be on `exec-path`, or named by `ashly-program`. Setting `ashly-core-frames` starts it with `--core-frames`, so an error lists the calls inside core's own functions too, from the next start or restart. It runs in the project's root, or in the file's directory outside a project, and every `.ash` file is a module it can load and switch the REPL to. A file in the module path is its package's module, and any other goes by its path.

The tests run with `emacs --batch -L . -l ashly-tests.el -f ert-run-tests-batch-and-exit`. Those that talk to a running ashly use the runner `ASHLY_PROGRAM` names, or a debug build of the ashly repository at `~/code/rust/ashly`, and are skipped when neither exists.
