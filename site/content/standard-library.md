+++
title = "Standard Library"
description = "The standard library is a set of modules you load yourself in each file that uses them, and one the REPL loads for you. Their names start with a slash, and a module you load as `/random` is reached as `#random/` and a name, as any module is. Each section opens with a short tour of its module, then a table of its functions, each linking to its full entry."
weight = 3
+++

## /os {#os}

`/os` holds what the operating system gives. Load it before you call it:

```ashly-repl
user> (load /os)
true
user> (<= 0 (#os/urandom 8) 255)
true
```

[`(#os/urandom count)`](#urandom)
: An integer of that many random bits

[`(#os/time)`](#time)
: Microseconds since 1970

These functions are in the standard library module `/os`, so a file loads it with `(load /os)` before calling them.

### `(#os/urandom count)` {#urandom}

Takes a count not below 0 and gives an integer made of that many random bits from the system's `/dev/urandom`, so `(#os/urandom 8)` is a byte from 0 to 255. Its numbers are fit for anything that must not be guessed, such as a secret or a seed. A count past a million is an error.

```ashly
(load /os)               ; true
(#os/urandom 0)          ; 0
(< (#os/urandom 8) 256)  ; true
(#os/urandom -1)         ; error: count below 0: -1
```

### `(#os/time)` {#time}

Gives the system clock's time as an integer, the microseconds since the start of 1970 in UTC. It follows the clock as it is set, so it can jump when the clock is corrected, and tells when something happened rather than how long it took.

```ashly
(load /os)                            ; true
(int? (#os/time))                     ; true
(< 1_700_000_000_000_000 (#os/time))  ; true
(#os/time 1)                          ; error: wrong number of arguments: #/os/time
```

## /random {#random}

`/random` holds random numbers, drawn from the operating system:

```ashly-repl
user> (load /random)
true
user> (<= 0 (#random/int 6) 6)
true
```

[`(#random/int limit)`](#random-int)
: A random integer from 0 to the limit

These functions are in the standard library module `/random`, so a file loads it with `(load /random)` before calling them.

### `(#random/int limit)` {#random-int}

Takes an integer not below 0 and gives a random integer from 0 up to and including it, each as likely as any other. It draws from the system's `/dev/urandom`, as [`#os/urandom`](#urandom) does, so a die roll is `(+ 1 (#random/int 5))` and `(#random/int uint64-max)` can give any number up to `0xffffffffffffffff`.

```ashly
(load /random)              ; true
(#random/int 0)             ; 0
(<= 0 (#random/int 6) 6)    ; true
(#random/int -1)            ; error: below 0: -1
(#random/int 6.0)           ; error: not an integer: 6.0
```

## /repl {#repl}

`/repl` holds what you use only at a REPL. Every REPL loads it for you, whether you run `ashly --repl` or use the Emacs package, and what you type at the prompt calls its names plainly. A file can't load it, so a file means the same thing inside a REPL as outside one. With this file in your project:

```ashly,name=user1/dice.ash
(fn double (n) (* n 2))
```

you can move the REPL into its module and back:

```ashly-repl
user> (load user1/dice)
true
user> (in-module user1/dice)
true
user1/dice> (in-module user)
true
```

[`(in-module module)`](#in-module)
: Switches the REPL to a module

[`#1`, `#2` and `#3`](#recent)
: The values of the last three entries

[`(history number)`](#history)
: A value the REPL showed, by its number

A name you define at the prompt comes before one of `/repl`'s, so defining your own `in-module` there hides this one.

### `(in-module module)` {#in-module}

Macro. Switches the REPL to a module the run has loaded, and gives `true`. The module's name is written as it is, without a quote. Entries after it, and the forms after the one calling it in the same entry, are read and run as that module's file is, so its own names need no `#`, the short names of the modules it loads work, and a definition is the module's. The prompt names the module, and `(in-module user)` switches back.

```ashly-repl
user> (load user1/dice)
true
user> (in-module user1/dice)
true
user1/dice> (double 4)
8
user1/dice> (in-module /os)
1:1: reserved name: /os
```

### `#1`, `#2` and `#3` {#recent}

The values of the last three entries, `#1` the latest. Each entry that gives a value pushes the others along, and one that ends in an error leaves them as they were. They hold `()` until there are entries to remember, and they only read at the prompt, so a file that holds `#1` fails to load. Nothing you name can hide them, because they're full names of variables in `/repl`.

```ashly-repl
user> (+ 1 2)
3
user> (* #1 10)
30
user> (first ())
1:1: first of ()
user> (list #1 #2)
(30 3)
```

### `(history number)` {#history}

Gives a value the REPL showed earlier, by its number. Only the Emacs package's REPL keeps this history. Each entry there that gives a value adds it, numbered from 0, and you can write `##3` for `(history 3)`. When you type `##`, every value in the REPL buffer shows its number, and the number your digits complete changes color. Clearing the REPL from its `,` menu empties the history, so numbering starts again at 0, and sets `#1`, `#2` and `#3` back to `()`. In `ashly --repl`, which keeps no history, every number is an error and `##3` can't be read.

```
user> (+ 1 2)
3
user> (* ##0 10)
30
user> (history 7)
1:1: not in the history: 7
```
