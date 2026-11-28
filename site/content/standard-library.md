+++
title = "Standard Library"
description = "The standard library is a set of modules you load yourself. Their names start with a slash, and a module you load as `/random` is reached as `#random/` and a name, as any module is. Each section opens with a short tour of its module, then a table of its functions, each linking to its full entry."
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
