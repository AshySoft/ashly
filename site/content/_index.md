+++
title = "Ashly Documentation"
description = "Ashly is a Lisp for writing scripts by hand. These pages teach the language and list every operator it has."
sort_by = "weight"
+++

## Introduction {#introduction}

Ashly code is made of lists. The first element of a list names an operator and the rest are its arguments. Here is how adding two numbers looks at the REPL, where `user>` is the prompt and the line under each entry is what Ashly prints back:

```ashly-repl
user> (+ 1 2)
3
```

You define a function with `fn`, and defining one prints the name it defined:

```ashly-repl
user> (fn greet (name) (string "Hello, " name "!"))
greet
user> (greet "elf")
"Hello, elf!"
```

Values never change once they are made. A function that looks like it changes a table gives you a new table and leaves the old one as it was:

```ashly-repl
user> (const stats {hp 10 mp 3})
stats
user> (put stats 'hp 5)
{hp 5 mp 3}
user> stats   ; the table you made is untouched
{hp 10 mp 3}
```

The [Manual](@/manual.md) walks through the language, from a first REPL session to methods and modules. The [Core Reference](@/core-reference.md) lists every operator that is always there, and the [Standard Library](@/standard-library.md) lists the modules you load yourself.

## Differences From Other Lisps {#differences}

If you know Common Lisp, Scheme or Clojure, most of Ashly will look familiar. This section covers the places where it behaves differently, so that habits from those languages don't catch you out.

Only `false` is false. The empty list is a true value, and so is 0:

```ashly-repl
user> (if () 'yes 'no)
yes
```

There is no `nil` standing in for a missing value. Asking for something that isn't there is an error, where Common Lisp would give `nil`:

```ashly-repl
user> (first ())
1:1: first of ()
user> (get {hp 10} 'xp)
1:1: no such key: xp
```

A list ends in `()` and nothing else, so there are no dotted pairs, and the second argument of `cons` has to be a list:

```ashly-repl
user> (cons 1 2)
1:1: not of type :list: 2
```

A file's top-level values are constants, defined with `const`, and there is no `defvar` or `defparameter`. Code uses a constant's value in place of its name, and `set` refuses one. A value that changes lives in a variable that the functions using it close over:

```ashly-repl
user> (const limit 3)
limit
user> (set limit 4)
1:1: constant: limit
user> (let ((count 0))
        (fn hit () (inc count)))
hit
user> (list (hit) (hit))
(1 2)
```

Functions and variables have names of their own, as in Common Lisp. A function held in a variable is called through `call`:

```ashly-repl
user> (let ((double (fn (x) (* x 2)))) (call double 21))
42
```

There is one equality test, `=`. It compares numbers by value across integers and floats, and lists, strings and tables by what they hold:

```ashly-repl
user> (= 1 1.0)
true
user> (= '(1 2) (list 1 2.0))
true
```

Brackets write a vector of what they hold without evaluating it, as `#()` does in Common Lisp. Clojure evaluates what its brackets hold, and in Ashly a backquote does that job:

```ashly-repl
user> (let ((hp 10)) [hp (* hp 2)])
[hp (* hp 2)]
user> (let ((hp 10)) `[,hp ,(* hp 2)])
[10 20]
```

There are no fractions, so dividing two integers truncates. Integers grow as large as they need to:

```ashly-repl
user> (/ 7 2)
3
user> (pow 2 100)
1_267_650_600_228_229_401_496_703_205_376
```

`if` takes any number of tests and values in turn, with an else value last, so there is no `cond`. `let` binds its names in order, as Common Lisp's `let*` does, so a later binding sees the earlier ones:

```ashly-repl
user> (fn grade (score) (if (>= score 90) 'a (>= score 80) 'b 'c))
grade
user> (list (grade 95) (grade 85) (grade 40))
(a b c)
user> (let ((hp 10) (half (/ hp 2))) half)
5
```

A rest parameter is written with three dots after its name, and a keyword parameter as a keyword and its default, in place of `&rest` and `&key`. The same three dots after an argument spread a list into the call, which is why there is no `apply`:

```ashly-repl
user> (fn shout (words...) (join (map 'up-case words) :separator " "))
shout
user> (shout "an" "orc" "appears")
"AN ORC APPEARS"
user> (fn tag (name :open "<" :close ">") (string open name close))
tag
user> (tag "b" :open "[" :close "]")
"[b]"
user> (const parts '(1 2 3))
parts
user> (+ parts...)
6
```

A call in tail position is guaranteed to reuse its caller's frame, so a function that calls itself last runs as a loop at any depth. In the `ashly` command, recursion that isn't in tail position stops with an error once it is 100,000 calls deep:

```ashly-repl
user> (fn count-down (n) (if (= n 0) 'done (count-down (- n 1))))
count-down
user> (count-down 1000000)
done
user> (fn sum-to (n) (if (= n 0) 0 (+ n (sum-to (- n 1)))))
sum-to
user> (sum-to 1000000)
1:35: recursion deeper than 100_000
  in sum-to at 1:35, 100_000 times
  in top level at 1:1
```

Names are case-insensitive, and the reader writes them in lower case:

```ashly-repl
user> 'Elf
elf
```

Lists, strings, tables, sets, vectors and records never change, as in Clojure. Ashly has no lazy sequences, though: a [stream](@/manual.md#streams) runs only when it is asked for its next value. A file is a module, and a name with a colon after its first letter, as `os:time`, is a symbol of the module a `require` named, so there are no packages to declare. A plain name that core has means core's in every file, and a file that wants it for its own [shadows](@/core-reference.md#shadow) it. A keyword such as `:size` is a symbol of no module, and evaluates to itself. A type is any symbol a `record` or `type-group` defines, or a list such as `(vector :int64)`. A function can have [methods](@/manual.md#methods) chosen by the types or values of its arguments, and a method cannot call the next one.

## Advantages {#advantages}

Ashly is made for scripts that a person writes, reads and changes while they run. Several of its properties follow from that.

A mistake shows up where you made it. A malformed form is refused when the script loads, before anything runs, and every error names the line and column it came from:

```ashly-repl
user> (if 1 2)   ; an if needs its else value
1:1: malformed if
```

Sharing a value is always safe, since nothing can change it under you. Making a new value from an old one is cheap. A table that differs in one key shares the rest of the old table, and a value that nothing else holds is written over in place. One that others hold has one key, element or end changed in place too, and each of them goes on seeing the version it had.

Integers never overflow, and the fixed widths of C are there when you work with bits. Vectors hold numbers packed in memory, and arithmetic takes a whole vector at once:

```ashly-repl
user> (* [1 2 3] 2)
[2 4 6]
user> (uint8 300)   ; the lowest 8 bits of 300
44
```

Ashly compiles each form to bytecode for a register machine. The `ashly` command is one program with nothing else to install, on Linux, macOS, Windows and the BSDs. The [Emacs package](https://github.com/AshySoft/ashly/tree/main/editors/emacs) gives you a REPL beside your files, completion, signatures as you type and a jump to any definition, including the parts of core written in Ashly. Its inspector opens any value the REPL shows part by part, down to the variables a function closes over. An error your code doesn't catch stops in its debugger with every call still waiting, so you can read each call's arguments and variables, run code inside one, and run a call again once you have fixed its function. Tracing a function records each of its calls with its arguments and the value it returned, and shows them as a tree you can open in the inspector, without printing anything to the REPL. A sticker placed on a form records each value the form gives as your code runs. The newest shows on the form itself, and a replay steps through every value in the order it came, opening any of them in the inspector.

## Links {#links}

- [Source code](https://github.com/AshySoft/ashly) of the interpreter and the `ashly` command
- [Emacs package](https://github.com/AshySoft/ashly/tree/main/editors/emacs) for editing Ashly with a running REPL
- The [Manual](@/manual.md), which teaches the language
- The [Core Reference](@/core-reference.md), which lists every operator of core
- The [Standard Library](@/standard-library.md), which lists the modules you load yourself
