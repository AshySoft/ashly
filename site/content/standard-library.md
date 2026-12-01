+++
title = "Standard Library"
description = "The standard library is a set of modules you load yourself in each file that uses them, and one the REPL loads for you. Their names start with a slash, and a module you load as `/random` is reached as `#random/` and a name, as any module is. Each section opens with a short tour of its module, then a table of its functions, each linking to its full entry."
weight = 3
+++

## /bits {#bits}

`/bits` works on the bits of integers, a negative one's as two's complement, and on the 64-bit [words](#bits-words) that hashing and random number generators use. Its functions are core's own under names that read well after the module's short name, so calling one costs no more than calling core's `+`:

```ashly-repl
user> (load /bits)
true
user> (#bits/and 0b1100 0b1010)
8
user> (#bits/<< 1 4)
16
user> (#bits/string 10)
"1010"
```

[`(#bits/and integer...)`](#bits-and)
: The bits that all have

[`(#bits/or integer...)`](#bits-and)
: The bits that any has

[`(#bits/xor integer...)`](#bits-and)
: The bits that an odd number of them has

[`(#bits/not integer)`](#bits-not)
: The bits it lacks

[`(#bits/<< integer count :length false)`](#bits-shift)
: Its bits moved up

[`(#bits/>> integer count :length false)`](#bits-shift)
: Its bits moved down

[`(#bits/rotate-left integer count :length 64)`](#bits-rotate-left)
: Its lowest bits moved up and around

[`(#bits/rotate-right integer count :length 64)`](#bits-rotate-left)
: Its lowest bits moved down and around

[`(#bits/+ integer...)`](#bits-+)
: The sum, wrapped

[`(#bits/- integer more...)`](#bits-+)
: The first less the others, or one negated, wrapped

[`(#bits/* integer...)`](#bits-+)
: The product, wrapped

[`(#bits/wide* a b :length 64)`](#bits-wide*)
: The low and the high half of a product

[`(#bits/set? integer position)`](#bits-set?)
: Whether it has the bit

[`(#bits/field integer :from 0 :to 64)`](#bits-field)
: Its bits between two positions

[`(#bits/count integer)`](#bits-count)
: How many bits it has

[`(#bits/length integer)`](#bits-length)
: The position after its highest bit

[`(#bits/string integer :length 1)`](#bits-string)
: Its bits as text

These functions are in the standard library module `/bits`, so a file loads it with `(load /bits)` before calling them. An integer's bits are at positions from 0 up. A negative one is in two's complement, with 1s going on without end, so -1 has every bit. These take integers alone, or [vectors](@/core-reference.md#vector-numbers) of them, of which they keep as many bits as the vector's type holds.

The functions that work with a fixed number of bits take the lowest ones. Those that give 64 bits by default give them as a number with a sign, so -1 is all 64, and [`uint64`](@/core-reference.md#uint8) gives the number they are without one.

### Words {#bits-words}

A word is an integer's lowest 64 bits. [`#bits/+`](#bits-+), `#bits/-` and `#bits/*`, the [rotations](#bits-rotate-left), and the [shifts](#bits-shift) given `:length 64` give a word as an integer from `int64-min` to `int64-max`. A word is then never a big integer, so a loop over words stays quick. Code written for C's `uint64_t` carries over this way:

- Put [`int64`](@/core-reference.md#uint8) around a number past `int64-max` that comes in, such as a seed, and [`uint64`](@/core-reference.md#uint8) around a word that goes out.
- Write `x >> n` as `(#bits/>> x n :length 64)`, which shifts 0s in, and `x << n` as `(#bits/<< x n :length 64)`.
- `#bits/+`, `#bits/-` and `#bits/*` take a constant such as `0x9e3779b97f4a7c15` as it is written. [`#bits/and`](#bits-and), `#bits/or` and `#bits/xor` take integers with all their bits, so a constant past `int64-max` goes through `int64` before it meets a word below 0.

This is splitmix64, a generator of 64-bit random numbers:

```ashly
(load /bits)                                     ; true
(fn splitmix (seed)
  (let ((state (int64 seed)))
    (generator
     (fn (_)
       (let ((x (set state (#bits/+ state 0x9e3779b97f4a7c15)))
             (x (#bits/* (#bits/xor x (#bits/>> x 30 :length 64)) 0xbf58476d1ce4e5b9))
             (x (#bits/* (#bits/xor x (#bits/>> x 27 :length 64)) 0x94d049bb133111eb)))
         (uint64 (#bits/xor x (#bits/>> x 31 :length 64))))))))
(collect (take (splitmix 1) 2))                  ; (10_451_216_379_200_822_465 13_757_245_211_066_428_519)
(#bits/xor -1 0x9e3779b97f4a7c15)                ; -11_400_714_819_323_198_486
(#bits/xor -1 (int64 0x9e3779b97f4a7c15))        ; 7_046_029_254_386_353_130
```

### `(#bits/and integer...)`<br>`(#bits/or integer...)`<br>`(#bits/xor integer...)` {#bits-and}

Combine the bits of any number of integers. With none, `#bits/and` gives -1 and the others 0.

```ashly
(load /bits)       ; true
(#bits/and 12 10)  ; 8
(#bits/or 12 10)   ; 14
(#bits/xor 12 10)  ; 6
```

### `(#bits/not integer)` {#bits-not}

Gives 1 for each bit that is 0, and 0 for each that is 1.

```ashly
(load /bits)                  ; true
(#bits/not 0)                 ; -1
(#bits/and 15 (#bits/not 4))  ; 11
```

### `(#bits/<< integer count :length false)`<br>`(#bits/>> integer count :length false)` {#bits-shift}

`#bits/<<` moves the bits up by the count, and `#bits/>>` moves them down by it, keeping the sign. A count below 0 is an error, so each goes one way. Given a `:length` from 1 to 64, both shift a [word](#bits-words) of that many bits: `#bits/<<` keeps only that many of the lowest bits, and `#bits/>>` takes that many of the lowest bits without a sign and shifts 0s in.

```ashly
(load /bits)                 ; true
(#bits/<< 1 4)               ; 16
(#bits/>> -16 2)             ; -4
(#bits/<< 1 64)              ; 18_446_744_073_709_551_616
(#bits/<< 1 64 :length 64)   ; 0
(#bits/<< 0xff 4 :length 8)  ; 240
(#bits/>> -16 2 :length 8)   ; 60
(#bits/>> -1 60 :length 64)  ; 15
(#bits/>> 16 -2)             ; error: below 0: -2
```

### `(#bits/rotate-left integer count :length 64)`<br>`(#bits/rotate-right integer count :length 64)` {#bits-rotate-left}

Move the lowest bits, as many as `:length` says, up or down by the count. Those that leave at one end come back at the other, and the bits above are 0. A count below 0 is an error.

```ashly
(load /bits)                                 ; true
(#bits/rotate-left 0b10000001 1 :length 8)   ; 3
(#bits/rotate-right 0b10000001 1 :length 8)  ; 192
(#bits/rotate-left 1 3 :length 0)            ; error: not from 1 to 64: 0
```

### `(#bits/+ integer...)`<br>`(#bits/- integer more...)`<br>`(#bits/* integer...)` {#bits-+}

Add, subtract and multiply as [`+`](@/core-reference.md#+), [`-`](@/core-reference.md#-) and [`*`](@/core-reference.md#*) do, but a result past [`int64`](@/core-reference.md#limits)'s limits starts over from the other end. For fewer bits, put [`uint8`](@/core-reference.md#uint8) or its kin around them.

```ashly
(load /bits)                              ; true
(#bits/+ int64-max 1)                     ; -9_223_372_036_854_775_808
(#bits/* 3 5 7)                           ; 105
(uint32 (#bits/* uint32-max uint32-max))  ; 1
(int8 (#bits/+ 100 100))                  ; -56
```

### `(#bits/wide* a b :length 64)` {#bits-wide*}

Multiplies the lowest bits of two integers, as many as `:length` says, as numbers that are never negative. Gives a list of the product's low half, which has as many bits, and its high half.

```ashly
(load /bits)                                            ; true
(#bits/wide* 255 255 :length 8)                         ; (1 254)
(#bits/wide* int64-max 4)                               ; (-4 1)
(let (((low high) (#bits/wide* 10 7 :length 3))) high)  ; 1
```

### `(#bits/set? integer position)` {#bits-set?}

Tells whether the bit at the position is 1.

```ashly
(load /bits)      ; true
(#bits/set? 5 2)  ; true
(#bits/set? 5 1)  ; false
```

### `(#bits/field integer :from 0 :to 64)` {#bits-field}

Gives the bits from one position up to another, moved down to 0, as a number that is never negative. The second position is not included.

```ashly
(load /bits)                         ; true
(#bits/field 0xabcd :from 4 :to 12)  ; 188
(#bits/field -1 :from 60)            ; 15
(#bits/field -1)                     ; 18_446_744_073_709_551_615
```

### `(#bits/count integer)` {#bits-count}

Gives how many of the bits are 1, or how many are 0 when the integer is negative.

```ashly
(load /bits)               ; true
(#bits/count 255)          ; 8
(#bits/count -1)           ; 0
(#bits/count (uint64 -1))  ; 64
```

### `(#bits/length integer)` {#bits-length}

Gives how many bits it takes to write the integer, its sign left out.

```ashly
(load /bits)                 ; true
(#bits/length 255)           ; 8
(#bits/length -256)          ; 8
(#bits/length (expt 10 30))  ; 100
```

### `(#bits/string integer :length 1)` {#bits-string}

Gives the bits as text, from the highest that is 1. `:length` fills it up with 0s in front. A negative integer is an error, its bits having no end.

```ashly
(load /bits)                 ; true
(#bits/string 10)            ; "1010"
(#bits/string 10 :length 8)  ; "00001010"
(#bits/string (uint8 -2))    ; "11111110"
(#bits/string -2)            ; error: below 0: -2
```

## /file {#file}

`/file` reads files and lists directories. A path is a string, and a relative one starts from the directory you run `ashly` in. With this file there, in a directory `songs`:

```text,name=songs/elf.txt
Elf
```

you can read its bytes one at a time or many at once:

```ashly-repl
user> (load /file)
true
user> (#file/list "songs")
("songs/elf.txt")
user> (#file/size "songs/elf.txt")
3
user> (#file/byte "songs/elf.txt" 0)
69
user> (#file/read (vector :uint8 (repeat 0 :n 3)) "songs/elf.txt" 0)
[:uint8 69 108 102]
user> (join (map 'character #1))
"Elf"
```

[`(#file/read buffer path position)`](#file-read)
: Fills the buffer with the file's bytes

[`(#file/byte path position)`](#file-byte)
: The file's byte at a position

[`(#file/size path)`](#file-size)
: How many bytes the file holds

[`(#file/list path)`](#file-list)
: The paths of a directory's entries

[`(#file/directory? path)`](#file-directory?)
: Whether the path is a directory

These functions are in the standard library module `/file`, so a file loads it with `(load /file)` before calling them. They give the bytes of a file, and what those bytes mean is up to your script: [`character`](@/core-reference.md#character) turns a byte of Latin-1 text into its character, and [`/bits`](#bits) combines bytes into larger numbers.

A position counts bytes from 0, and reading before the start or past the end of a file is an error of kind `:missing`. A path that can't be read, or a directory given where a file is wanted, is an error of kind `:system` that names the path and the reason the system gives. `~` is a shell's shorthand that the system doesn't expand, so a path holding it names a directory called `~`.

A name that isn't valid UTF-8 can't be a string, so [`#file/list`](#file-list) and [`#os/arguments`](#arguments) give such a name as a `:uint8` vector of its bytes, and every function here takes a path written that way too.

### `(#file/read buffer path position)` {#file-read}

Fills the buffer, a `:uint8` [vector](@/core-reference.md#vectors), with the file's bytes from the position on, as many as the buffer holds, and gives it back. When nothing else holds the buffer, as when a variable is set to a read of itself, the bytes go over the buffer's own memory, so a loop reading a large file in pieces makes no new vector after its first. When something else holds it, that stays as it was and the read gives a new vector. A buffer reaching past the file's end is an error, so read the last piece into a shorter buffer, sized with [`#file/size`](#file-size).

```ashly
(load /file)                                                   ; true
(#file/read (vector :uint8 (repeat 0 :n 2)) "songs/elf.txt" 1)  ; [:uint8 108 102]
(#file/read (vector :uint8 (repeat 0 :n 2)) "songs/elf.txt" 2)  ; error: no such byte in songs/elf.txt: 3
(#file/read [1 2] "songs/elf.txt" 0)                           ; error: not of type (vector :uint8): [1 2]
```

### `(#file/byte path position)` {#file-byte}

Gives the file's byte at the position, an integer from 0 to 255, and makes no vector, so it suits formats read a few bytes at a time. A function of yours that reads a number from bytes can take the function that gives them, so it works over a file and over a vector alike.

```ashly
(load /file)                                            ; true
(#file/byte "songs/elf.txt" 2)                          ; 102
(fn word (byte at)
  (+ (call byte at) (* 256 (call byte (+ at 1)))))      ; #user/word
(word (partial '#file/byte "songs/elf.txt") 0)          ; 27_717
(word (partial 'get [:uint8 69 108]) 0)                 ; 27_717
(#file/byte "songs/elf.txt" 3)                          ; error: no such byte in songs/elf.txt: 3
```

### `(#file/size path)` {#file-size}

Gives how many bytes the file holds. A directory isn't a file, so it is an error.

```ashly
(load /file)                     ; true
(#file/size "songs/elf.txt")     ; 3
(#file/size "songs")             ; error: cannot read songs: Is a directory (os error 21)
(#file/size "songs/king.txt")    ; error: cannot read songs/king.txt: No such file or directory (os error 2)
```

### `(#file/list path)` {#file-list}

Gives a list of the paths of the directory's entries, each the directory's path joined to the entry's name, so each can go straight to another function here. The list holds every name but `.` and `..`, hidden ones included, sorted by the bytes of their names, which for names that are valid UTF-8 is the order of their characters.

```ashly
(load /file)                               ; true
(#file/list "songs")                       ; ("songs/elf.txt")
(map '#file/size (#file/list "songs"))     ; (3)
(#file/list "songs/elf.txt")               ; error: cannot list songs/elf.txt: Not a directory (os error 20)
```

### `(#file/directory? path)` {#file-directory?}

Tells whether the path is a directory, following a symbolic link to what it names. A path that names nothing, or that the system won't let you reach, isn't one.

```ashly
(load /file)                          ; true
(#file/directory? "songs")            ; true
(#file/directory? "songs/elf.txt")    ; false
(#file/directory? "songs/king.txt")   ; false
```

## /math {#math}

`/math` holds the trigonometric and hyperbolic functions, logarithms and `pi`. Its functions are core's own under names that read well after the module's short name, so calling one costs no more than calling core's `sqrt`:

```ashly-repl
user> (load /math)
true
user> (#math/sin (/ #math/pi 2))
1.0
user> (#math/log 8 :base 2)
3.0
```

[`(#math/log number :base 2.718281828459045)`](#log)
: The logarithm, natural by default

[`(#math/sin angle)`](#sin)
: The sine

[`(#math/cos angle)`](#sin)
: The cosine

[`(#math/tan angle)`](#sin)
: The tangent

[`(#math/asin number)`](#asin)
: The angle with that sine

[`(#math/acos number)`](#asin)
: The angle with that cosine

[`(#math/atan y :x 1)`](#atan)
: The angle with that tangent, or of a point

[`(#math/sinh number)`](#sinh)
: The hyperbolic sine

[`(#math/cosh number)`](#sinh)
: The hyperbolic cosine

[`(#math/tanh number)`](#sinh)
: The hyperbolic tangent

[`(#math/asinh number)`](#sinh)
: The number with that hyperbolic sine

[`(#math/acosh number)`](#sinh)
: The number with that hyperbolic cosine

[`(#math/atanh number)`](#sinh)
: The number with that hyperbolic tangent

[`#math/pi`](#pi)
: The number 3.141592653589793

These are in the standard library module `/math`, so a file loads it with `(load /math)` before using them. Each takes [vectors](@/core-reference.md#vector-numbers) in place of numbers, as core's arithmetic does.

### `(#math/log number :base 2.718281828459045)` {#log}

Gives a float. The number has to be above 0, and so does the base, which cannot be 1. Without a base it is the natural logarithm.

```ashly
(load /math)               ; true
(#math/log 1)              ; 0.0
(#math/log 8 :base 2)      ; 3.0
(#math/log 1000 :base 10)  ; 3.0
(#math/log 0)              ; error: logarithm of 0
(#math/log 8 :base 1)      ; error: logarithm to base 1
```

### `(#math/sin angle)`<br>`(#math/cos angle)`<br>`(#math/tan angle)` {#sin}

Take an angle in radians and give a float.

```ashly
(load /math)                         ; true
(#math/sin (/ #math/pi 2))           ; 1.0
(#math/cos 0)                        ; 1.0
(#math/tan (/ #math/pi 4))           ; 0.9999999999999999
(#math/sin (* 30 (/ #math/pi 180)))  ; 0.49999999999999994
```

### `(#math/asin number)`<br>`(#math/acos number)` {#asin}

Take a number from -1 to 1 and give an angle in radians.

```ashly
(load /math)     ; true
(#math/asin 1)   ; 1.5707963267948966
(#math/acos -1)  ; 3.141592653589793
(#math/acos 2)   ; error: not between -1 and 1: 2
```

### `(#math/atan y :x 1)` {#atan}

Gives an angle in radians: the one of the point `:x`, `y` as seen from 0, 0. When `:x` is left out, that is the angle with the tangent `y`.

```ashly
(load /math)           ; true
(#math/atan 1)         ; 0.7853981633974483
(#math/atan 2 :x 0)    ; 1.5707963267948966
(#math/atan 0 :x -1)   ; 3.141592653589793
(#math/atan -1 :x -1)  ; -2.356194490192345
```

### `(#math/sinh number)`<br>`(#math/cosh number)`<br>`(#math/tanh number)`<br>`(#math/asinh number)`<br>`(#math/acosh number)`<br>`(#math/atanh number)` {#sinh}

The hyperbolic functions and their inverses. `#math/acosh` takes a number of 1 or above, and `#math/atanh` one between -1 and 1.

```ashly
(load /math)       ; true
(#math/cosh 0)     ; 1.0
(#math/tanh 1)     ; 0.7615941559557649
(#math/asinh 0)    ; 0.0
(#math/acosh 0.5)  ; error: below 1: 0.5
```

### `#math/pi` {#pi}

A constant, the float nearest to pi. [`set`](@/core-reference.md#set) cannot change it.

```ashly
(load /math)      ; true
(* 2 #math/pi)    ; 6.283185307179586
(set #math/pi 3)  ; error: constant: #/math/pi
```

## /os {#os}

`/os` holds what the operating system gives. Load it before you call it:

```ashly-repl
user> (load /os)
true
user> (<= 0 (#os/urandom 8) 255)
true
```

[`(#os/arguments)`](#arguments)
: The words after `--` on the command line

[`(#os/urandom count)`](#urandom)
: An integer of that many random bits

[`(#os/time)`](#time)
: Microseconds since 1970

These functions are in the standard library module `/os`, so a file loads it with `(load /os)` before calling them.

### `(#os/arguments)` {#arguments}

Gives the words after `--` on the `ashly` command line as a list of strings, and `()` when there is no `--`. A program embedding Ashly chooses the words itself, and gives `()` unless it passes some. `ashly` loads none of them, so `ashly scan.ash -- ~/music` runs `scan.ash` and gives it one word, the directory your shell expanded `~/music` to. A word that isn't valid UTF-8 comes as a `:uint8` vector of its bytes, which [`/file`](#file)'s functions take as a path. [Getting Started](@/manual.md#getting-started) shows a script using them.

```ashly
(load /os)               ; true
(#os/arguments)          ; ()
(#os/arguments "elf")    ; error: wrong number of arguments: #/os/arguments
```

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
(#random/int 6.0)           ; error: not of type :int: 6.0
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

The values of the last three entries, `#1` the latest. Each entry that gives a value pushes the others along, and one that ends in an error leaves them as they were. They hold `()` until there are entries to remember, and they only read at the prompt, so a file that holds `#1` fails to load. Nothing you name can hide them, because they're full names of constants in `/repl`. An entry reads them as they are when it is typed, so a function defined at the prompt that reads `#1` keeps the value `#1` held then.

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
