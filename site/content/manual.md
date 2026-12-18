+++
title = "Manual"
description = "This manual teaches Ashly by example, from your first REPL session to methods and modules. Every session on this page is real, so you can type it in and get the same output."
weight = 1
+++

## Getting Started {#getting-started}

You run Ashly with the `ashly` command. If you don't have it yet, [Installation](#installation) below builds it. The quickest way to try something is `-e`, which runs the text after it and prints the value of its last form:

```ashly-repl
$ ashly -e '(+ 1 2)'
3
```

Scripts live in files ending in `.ash`. Running one loads its forms from top to bottom and prints the value of the last one. Anything the script [`print`](@/core-reference.md#print)s appears as it runs:

```ashly,name=hello.ash
(print "Hello from a file")
(+ 40 2)
```

```ashly-repl
$ ashly hello.ash
Hello from a file
42
```

Words after `--` on the command line go to the script, which [`os:arguments`](@/standard-library.md#arguments) gives as a list of strings:

```ashly,name=greet.ash
(require (ashly os))
(for (name (os:arguments))
  (print (string "Hail, " name)))
(length (os:arguments))
```

```ashly-repl
$ ashly greet.ash -- elf "elf king"
Hail, elf
Hail, elf king
2
```

When an error stops a script, it prints where it stood and its message, then a line for each call that was still waiting on it, innermost first, with the function and the place it stood:

```ashly,name=party.ash
(fn check (hp)
  (if (< hp 0) (error "negative hp") hp))

(fn check-all (party)
  (map 'check party))

(print (check-all '(3 -1)))
```

```ashly-repl
$ ashly party.ash
party.ash:2:16: negative hp
  in check at party.ash:2:16
  in map at party.ash:5:3
  in top level at party.ash:7:8
```

Calls inside core's own functions are left out, so the line after `check` stands where your code called into core. `check-all` called `map` as the last thing it did, so `map` took over its line, standing at that call. A function calling itself from one place, as deep recursion does, shows as one line with the number of times, and past 20 lines the rest are counted. `ashly --core-frames` lists core's calls too.

In Emacs, the same error stops in a debugger instead of ending the entry. Each call still waiting shows the arguments it was called with, and opens to show its variables. You can run code inside a call, return a value from it in place of the error, or fix its function and run the call again.

A script can also work as a command of its own. Its first line, `#!/usr/bin/env -S ashly --script`, tells your shell to run it with `ashly --script`, and Ashly skips that line. `--script` runs the file and passes it every word after it, so no `--` is needed, and it prints no last value. A script writes its complaints with [`os:print-error`](@/standard-library.md#print-error), which goes to standard error apart from its output, and [`os:exit`](@/standard-library.md#exit) ends the run with a status your shell sees:

```ashly,name=shout.ash
#!/usr/bin/env -S ashly --script
(require (ashly os))
(if (empty? (os:arguments))
  (begin
    (os:print-error "usage: shout word...")
    (os:exit 2))
  (print (up-case (join (os:arguments) :separator " "))))
```

```ashly-repl
$ ashly --script shout.ash hail the elf king
HAIL THE ELF KING
$ ashly --script shout.ash
usage: shout word...
```

Once you make it executable with `chmod +x shout.ash`, `./shout.ash hail` runs it, and the file after `--script` may have any name, so you can install it on your path as `shout`. A script reads what you pipe to it with [`os:input-lines`](@/standard-library.md#input-lines).

The `--grant` options run a script you don't trust with only what you give it. `ashly` lets a script reach every file, network host and program you can, until you give any `--grant` option, and then the script reaches only what those options name. `--grant-read` names a file or directory the script may read, along with everything below it, and `--grant-write` one it may read and write. `--grant-net` names a host the script may reach, with a port after a `:` to allow that port alone, as `--grant-net example.com:443`. `--grant-run` lets it run other programs, which can reach everything you can. `--grant-nothing` grants nothing, and each option may be given many times:

```ashly-repl
$ ashly --grant-read songs -e '(require (ashly file)) (file:size "notes.txt")'
1:24: cannot read notes.txt: not granted
$ ashly --grant-nothing -e '(require (ashly process)) (process:granted?)'
false
```

A script asks what it has been granted with [`file:granted?`](@/standard-library.md#file-granted?), [`net:granted?`](@/standard-library.md#net-granted?) and [`process:granted?`](@/standard-library.md#process-granted?), so it can say what it needs before it starts.

`--profile` shows where a slow script spends its time. When `ashly` ends, it prints a report on standard error: how long the script ran, then each function with the time spent in the function itself and the time spent in it and the functions it called, and then how many values of each kind each function made. Ashly notes which functions are running about once a millisecond, so a function that runs for less than that may show no time, while the counts of values made are exact:

```ashly,name=elves.ash
(fn names (n)
  (map (fn (i) (string "elf" (mod i 500))) (range 0 n)))

(fn longest (names)
  (first (sort names :by 'length :reverse true)))

(print (longest (names 200000)))
```

```text
$ ashly --profile elves.ash
elf100
"elf100"
133 ms profiled
own ms  own %  total ms  total %  function     place
    40  30.1%        95    71.9%  map          ashly:311:1
    27  20.2%        27    20.2%  string       written in Rust
    17  13.2%        17    13.2%  sort         written in Rust
    15  11.6%        42    31.8%  fn in names  elves.ash:2:8
     9   7.1%         9     7.1%  length       written in Rust
     8   5.7%        56    42.0%  sort         ashly:576:1
     6   4.6%        62    46.6%  longest      elves.ash:4:1
     6   4.5%         6     4.5%  range        written in Rust
     4   2.9%         4     2.9%  reverse      written in Rust
     0   0.0%         0     0.0%  print        ashly:642:1
     0   0.0%       133   100.0%  top level    elves.ash:7:1
     0   0.0%         6     4.5%  names        elves.ash:1:1

  count  kind  function   place
400,002  list  map        ashly:311:1
200,001  list  range      written in Rust
200,001  list  sort       written in Rust
      1  fn    names      elves.ash:1:1
      1  fn    top level  elves.ash:1:1
      1  fn    top level  elves.ash:4:1
```

Core's functions and the built-in functions written in Rust each have a line of their own, so you can see that this script spends most of its time in `map` and in the `string` that makes each name. The names have no line among the counts: a string of 14 bytes or fewer is kept inside whatever holds it, as a number is, so making one counts as no value made. `names` has little time of its own because it calls `map` as the last thing it does, so `map` takes its place, as it does in an error's list of calls. `--flame` and a file name write the same samples as a flame graph, in the folded format that [speedscope](https://www.speedscope.app) and `flamegraph.pl` read.

`ashly --help` lists the rest of its options.

Most of the time you'll work at the REPL, which `--repl` starts. It shows a prompt, runs each entry you type and prints its value:

```ashly-repl
$ ashly --repl
user> (+ 1 2)
3
user> (fn area (w h)
        (* w h))
area
user> (area 3 4)
12
user> (area 3)   ; one argument short
1:1: wrong number of arguments: area
```

An entry ends when its forms are whole, so you can spread one over several lines, as `area` is above. The REPL indents each continued line to show that it is still reading. An error prints its line and column within the entry, and the session goes on. A value too wide for 100 columns is broken over lines, each further line starting below the first element of its list, and one longer than 10,000 characters is shown up to there, ending in `...` with its parentheses and quotes closed. Ctrl-C stops an entry that is running, and Ctrl-D at an empty prompt leaves.

### Editing at the Prompt {#editing}

At a terminal the REPL edits your entry with the keys Emacs and most shells use. Enter runs the entry once its forms are whole, wherever the cursor is in it, and otherwise starts a new line indented as [`ashly fmt`](#formatting) would indent it. The whole entry stays open, so you can go back to an earlier line and change it before you send it. Text you paste goes in as it is, without running anything.

| Keys | What they do |
|---|---|
| Enter | Run the entry, or start an indented line when it isn't whole |
| Alt-Enter | Start a new line without running the entry |
| Tab | Complete the name before the cursor, or indent the line when only spaces stand before the cursor |
| Up, Down | Go through the entries you sent before, kept from one session to the next |
| Ctrl-R | Search back through those entries for the text you type next |
| F1, Alt-H | Show the documentation of the name at the cursor |
| Ctrl-A, Ctrl-E | Go to the start or the end of the line |
| Ctrl-P, Ctrl-N | Go to the line above or below in the entry |
| Alt-B, Alt-F | Go back or forward a word |
| Ctrl-K, Ctrl-U | Delete to the end or the start of the line |
| Alt-Backspace, Alt-D | Delete the word before or after the cursor |
| Ctrl-Y | Put back the text you deleted last |
| Ctrl-_ | Undo the last change |
| Ctrl-L | Clear the screen |
| Ctrl-C | Drop the entry you are typing |
| Ctrl-D | Leave the REPL when the entry is empty, or delete the character after the cursor |

While the cursor is inside a call, the line under the entry shows the signatures of what it calls, as `(map function series)` once you have typed `(map`. Tab completes the names your module can write: core's, its own and those of the modules it required, as `os:time`. When several names start alike, Tab completes as far as they agree, and a second Tab lists them. The documentation of a name from core or a standard module is its entry from these pages, and for any other name it is its signatures and where it was defined. The entries you send are kept in `ashly/history` in your data directory, as `~/.local/share/ashly/history` on Linux.

When you leave the REPL, it saves the definitions you made in `user` to `ashly/session.ash` in the same directory: each function, macro, constant, record, method, test and `require`, as you last wrote it. The next time you start the REPL at a terminal, it asks whether to load them, and `y` runs them again, so the functions you wrote yesterday are there to call. A session that defined nothing leaves the saved one alone. The file is ordinary Ashly text, so you can change it or delete it.

## Installation {#installation}

Ashly runs on Linux, macOS, Windows, FreeBSD, OpenBSD and NetBSD, on x86_64 and on 64-bit ARM processors. You can download a ready-made `ashly` for Linux, macOS or Windows, or build it from source on any of them.

### Downloading a Release {#downloading}

Each [release](https://github.com/AshySoft/ashly/releases) has an archive for each system and processor, named for its version and target, as `ashly-0.2.0-x86_64-unknown-linux-musl.tar.gz`. The Windows ones are `.zip` files holding `ashly.exe`, and the others hold `ashly`. Pick the target for your system:

| System | x86_64 | 64-bit ARM |
|---|---|---|
| Linux | `x86_64-unknown-linux-musl` | `aarch64-unknown-linux-musl` |
| macOS | `x86_64-apple-darwin` | `aarch64-apple-darwin` |
| Windows | `x86_64-pc-windows-msvc` | `aarch64-pc-windows-msvc` |

Unpack it and put the program in a directory on your `PATH`. The Linux one is a static binary that runs on any distribution, and the Windows one needs no runtime installed beside it. The `SHA256SUMS` file in the release holds each archive's checksum, so you can check what you downloaded, and `gh attestation verify <archive> --repo AshySoft/ashly` shows that this repository's release workflow built it. The macOS one isn't signed, so macOS refuses to run it after a browser has downloaded it, until you clear the mark the browser left on the file:

```ashly-repl
$ xattr -d com.apple.quarantine ashly
```

### Building From Source {#building}

On every system, the BSDs included, Cargo builds `ashly` from its source and installs it in a directory on your `PATH`. You need Rust and a C compiler: Xcode's command line tools on macOS, Visual Studio's C++ build tools on Windows, and the system's own compiler elsewhere. On a BSD, the Rust your system packages builds it.

```ashly-repl
$ cargo install --locked --git https://github.com/AshySoft/ashly
$ ashly -e '(+ 1 2)'
3
```

A clone of the repository builds the static Linux binary instead, when Rust's `x86_64-unknown-linux-musl` target and the `musl-gcc` compiler wrapper are installed. The `musl-tools` package on Debian and Ubuntu holds the wrapper.

If you use Emacs, the [Emacs package](https://github.com/AshySoft/ashly/tree/main/editors/emacs) is in the `editors/emacs` directory of the repository. Point its `ashly-program` setting at your `ashly`, unless it is already on your `PATH`.

## Types {#types}

Every value has a type, and [`type`](@/core-reference.md#type) tells you which. Core's types are keywords, which start with a colon. A type you define yourself is a symbol, and a vector's type is a list of `vector` and the type of what it holds:

```ashly-repl
user> (type 1.5)
:float64
user> (type "elf")
:string
user> (type '(1 2))
:list
user> (record point x y)
point
user> (type (point :x 1 :y 2))
point
user> (type [1 2])
(vector :int64)
```

The sections below go through the types, how one value becomes another, and the groups that let you talk about several types at once.

### Primitive Types {#primitive-types}

Integers can be any size. `type` gives the narrowest width that holds one, so the type it reports grows with the number. Past 64 bits it is a `:bigint`:

```ashly-repl
user> (type 42)
:uint8
user> (type -1000)
:int16
user> (type (pow 2 64))
:bigint
```

You can write an integer with `_` between its thousands, in hexadecimal after `0x` or in binary after `0b`. Ashly prints integers with their thousands grouped, so long numbers stay readable:

```ashly-repl
user> 1_000_000
1_000_000
user> 0xff
255
user> 0b1010
10
```

Floats are 64 bits, and you write one with a decimal point. A float is always finite, so a calculation that would give infinity is an error:

```ashly-repl
user> (/ 1 3.0)
0.3333333333333333
```

A 32-bit float, written with an `f` after its digits, takes half the room in a vector. Arithmetic on 32-bit floats rounds as 32-bit arithmetic does, and a 64-bit float among the numbers makes the result 64-bit:

```ashly-repl
user> (/ 1 3.0f)
0.33333334f
user> (+ 0.5f 0.25)
0.75
```

Strings are written in double quotes. Symbols are names used as values, and keywords are symbols that start with a colon and stand for themselves. `true` and `false` are the two booleans, and only `false` is false when you test a value:

```ashly-repl
user> (type 'elf)
:symbol
user> (type :elf)
:keyword
user> (type true)
:boolean
user> (type ())
:list
```

### Composite Types {#composite-types}

Composite values hold other values. A list holds any values in order. A table holds values by key, and you write it with braces. Its keys stand bare and its values are evaluated:

```ashly-repl
user> (list 1 "two" 'three)
(1 "two" three)
user> {hp 10 name "Elf"}
{hp 10 name "Elf"}
user> (get {hp 10 name "Elf"} 'name)
"Elf"
```

A [set](@/core-reference.md#sets) holds values once each, in the order they were first added. You write it with `#{`, its members bare as a table's keys are, and `has?` tells whether it holds a value:

```ashly-repl
user> (has? #{elf orc} 'orc)
true
user> (union #{elf orc} #{orc troll})
#{elf orc troll}
```

A [vector](@/core-reference.md#vectors) reaches each element by its position. Brackets write one holding what you put in them, unevaluated, and `vector` makes one of a type you name, such as numbers of one type packed in memory:

```ashly-repl
user> [1 2 3]
[1 2 3]
user> ["Elf" :archer [3 4]]
["Elf" :archer [3 4]]
user> (vector :uint8 1 2)
[1 2]
user> (vector-type (vector :uint8 1 2))
:uint8
```

A [record](@/core-reference.md#record) holds named fields. `record` defines the type and a function of the same name that makes one, taking each field as a keyword argument. You read a field with `get` and the same keyword:

```ashly-repl
user> (point :x 1 :y 2)
#[point :x 1 :y 2]
user> (get (point :x 1 :y 2) :x)
1
```

Functions and streams are values too. Neither can be written back as text, so they print in brackets:

```ashly-repl
user> (fn (x) x)
#[function]
user> (stream 3)
#[stream in stream]
user> (type (stream 3))
:stream
```

### Explicit Conversion {#explicit-conversion}

When you want a value of another type, you ask for it by name. `int` truncates a float toward zero, and `float64` makes a float of an integer:

```ashly-repl
user> (int 2.7)
2
user> (float64 2)
2.0
```

`string` writes any values as one string. `number` reads a number from a string, and gives `false` when the string holds none:

```ashly-repl
user> (string 42 " orcs")
"42 orcs"
user> (number "42")
42
user> (number "elf")
false
```

`symbol` and `keyword` turn names into each other, and a string into either:

```ashly-repl
user> (symbol "Elf")
elf
user> (keyword 'hp)
:hp
```

The integer widths, from `uint8` to `int64`, keep an integer's lowest bits and read them as a number of that width:

```ashly-repl
user> (uint8 300)
44
user> (int8 200)
-56
```

### Implicit Conversion {#implicit-conversion}

Ashly changes a value's type by itself in only a few places. Arithmetic with a float in it gives a float, while arithmetic on integers alone stays exact. Dividing two integers truncates toward zero:

```ashly-repl
user> (+ 1 2.5)
3.5
user> (/ 7 2)
3
user> (/ 7 2.0)
3.5
```

An integer that outgrows 64 bits becomes a bigint without you asking:

```ashly-repl
user> (* 4294967296 4294967296)
18_446_744_073_709_551_616
user> (type (* 4294967296 4294967296))
:bigint
```

Integers and floats compare by value, so 1 and 1.0 are equal, and they are the same key in a table:

```ashly-repl
user> (= 1 1.0)
true
user> (get {1 "one"} 1.0)
"one"
```

An integer you add to a vector of floats becomes a float. Brackets that mix the two make a vector of `:any`, which keeps each number as it is and takes no part in arithmetic:

```ashly-repl
user> (append [1.5] 2)
[1.5 2.0]
user> (vector-type [1.5 2])
:any
```

### Type Groups {#type-groups}

A type group names several types at once. [`type?`](@/core-reference.md#type?) takes a group as it takes a type, and tells whether a value's type is in it:

```ashly-repl
user> (type? 5 :int)
true
user> (type? 5 :number)
true
user> (type? 5.0 :int)
false
user> (type? "abc" :collection)
true
user> (group-types :number)
(:float :int)
```

Core's groups are `:int`, `:float`, `:number`, `:vector`, `:sequence`, `:collection` and `:series`. You make your own with [`type-group`](@/core-reference.md#type-group), and use it wherever a type goes, in `type?` and in a [method](#methods)'s parameters:

```ashly-repl
user> (record circle r)
circle
user> (record square side)
square
user> (type-group shape circle square)
shape
user> (type? (circle :r 1) 'shape)
true
user> (type? (point :x 0 :y 0) 'shape)
false
user> (group-types 'shape)
(circle square)
```

A symbol names a type only once `record` or `type-group` has defined it, and `type?` refuses one that names nothing:

```ashly-repl
user> (type? (circle :r 1) 'triangle)
1:1: not a type: triangle
```

## Symbols {#symbols}

A symbol is a name, and also a value you can pass around and compare. Quoting one with `'` gives you the symbol itself rather than what it names. The reader writes symbols in lower case, so case never makes two symbols different:

```ashly-repl
user> 'elf
elf
user> (symbol? 'elf)
true
user> (= 'elf 'Elf)
true
```

A keyword starts with a colon and evaluates to itself, so you never quote one. Keywords are symbols too, and they name keyword arguments and core's types:

```ashly-repl
user> :hp
:hp
user> (symbol? :hp)
true
```

Every symbol but a keyword belongs to a module. A plain name is core's symbol when core has it, as `map` and `first`, and otherwise a symbol of the module reading it, which at the REPL is `user`. So `'map` is the same symbol in every file, while `'greet` written in two files is two symbols. A name with a colon after its first letter is a symbol of a module the file [required](#modules), written with the name the `require` gave it:

```ashly-repl
user> (require (ashly random))
true
user> 'random:rng
random:rng
user> (= 'greet 'greet)
true
```

### Allowed Names {#allowed-names}

Any token that doesn't read as a number reads as a symbol, so names can hold characters many languages reserve for operators:

```ashly-repl
user> (list 'elf-king '1+ '/= 'ok? '<-)
(elf-king 1+ /= ok? <-)
```

A few rules keep the reader unambiguous. A colon starts a keyword, or stands once inside a name, after a module's name, so no name holds another. A colon standing alone is a symbol that names nothing, which a parameter list writes before a [type](#functions). `#` stands only before a colon and a name, to make a fresh symbol no other equals, as [`gensym`](@/core-reference.md#gensym) does. A name ending in `...` reads as the name followed by `...`, which spreads it in a call. No name ends in a dot except `...` itself, so a dot at the end of a name always means spreading. `true` and `false` read as the two booleans, so neither is a symbol:

```ashly-repl
user> 'a:b:c
1:2: unreadable token: a:b:c
user> 'done.
1:2: unreadable token: done.
user> (symbol? 'true)
false
user> (symbol "a b")
1:1: not a name: "a b"
```

## Constants and Variables {#variables}

[`const`](@/core-reference.md#const) gives a name to a value for the module. Code written below it uses the value in place of the name, and `set` refuses to change it:

```ashly-repl
user> (const gold 100)
gold
user> (+ gold 50)
150
user> (set gold 150)
1:1: constant: gold
```

Core has constants of its own, such as the limits of each kind of number:

```ashly-repl
user> int8-max
127
user> (set int8-max 3)
1:1: constant: int8-max
```

`let` makes variables for the forms inside it. Each binding sees the ones before it, and none of them outlives the `let`. `set` gives a variable a new value, and `inc` and `dec` add to it and subtract from it, by 1 unless you give `:by`:

```ashly-repl
user> (let ((price 30) (left (- gold price))) left)
70
user> (let ((left gold)) (set left (- left 30)) (inc left :by 10))
80
```

A value that changes over time lives in a variable that functions close over. A function made inside a `let` keeps its variables alive, and each call sees what the last one set. Here each counter keeps a count of its own:

```ashly-repl
user> (fn make-counter ()
        (let ((n 0))
          (fn () (inc n))))
make-counter
user> (const tick (make-counter))
tick
user> (call tick)
1
user> (call tick)
2
```

A named function defined inside a `let` at the top of a file closes over it the same way, so only the functions written there can change the value:

```ashly-repl
user> (let ((last-id 0))
        (fn next-id () (inc last-id)))
next-id
user> (list (next-id) (next-id))
(1 2)
```

## Operators {#operators}

Every form in Ashly is a list whose first element names an operator. Most operators are functions, whose arguments are evaluated before the call. Special forms and macros decide for themselves which of their parts to evaluate, and when:

```ashly-repl
user> (+ 1 (* 2 3))   ; a function evaluates every argument
7
user> (if true 'yes (error "never"))   ; if evaluates one branch
yes
```

The sections below cover each kind. The [Core Reference](@/core-reference.md) lists every operator with its signature.

### Special Forms {#special-forms}

Special forms are the language's own building blocks. `if` takes a test, a value, more tests and values, and an else value last:

```ashly-repl
user> (const gold 160)
gold
user> (if (> gold 100) 'rich 'poor)
rich
```

`case` picks a clause by a value, and a value no clause holds is an error:

```ashly-repl
user> (case 'orc (elf "pointy ears") ((orc goblin) "green skin"))
"green skin"
user> (case 'troll (elf "pointy ears"))
1:1: no case for: troll
```

`for` goes over a list, a vector, a table, a set, a string, the numbers up to an integer or a stream. `while` loops while its test holds. Both give `()`, so you keep what you want in a variable:

```ashly-repl
user> (let ((total 0)) (for (x '(1 2 3)) (set total (+ total x))) total)
6
user> (let ((n 1)) (while (< n 100) (set n (* n 2))) n)
128
```

`block` names a place that `return` leaves with a value, from however deep inside it:

```ashly-repl
user> (block search (for (x '(3 8 12 5)) (if (> x 10) (return search x) ())) false)
12
```

`try` runs a form, and when the form raises an error, it calls a handler with the error and its kind in place of stopping. The error is a table, and [Errors](@/core-reference.md#errors) lists the kinds:

```ashly-repl
user> (try (first 3) (fn (e k) k))
:type
user> (let ((total 0)) (for (x '(1 "2" 3)) (set total (try (+ total x) (fn (e k) total)))) total)
4
```

`begin` runs forms in order and gives the last one's value. `flet` defines local functions, which can call each other:

```ashly-repl
user> (begin (print "first") (print "second") 'done)
first
second
done
user> (flet ((even-n? (n) (if (= n 0) true (odd-n? (- n 1))))
             (odd-n? (n) (if (= n 0) false (even-n? (- n 1)))))
        (even-n? 10))
true
```

### Functions {#functions}

[`fn`](@/core-reference.md#fn) with a name defines a global function. Its parameters take the arguments by position, and a call with the wrong number of them is an error:

```ashly-repl
user> (fn hit (hp damage) (- hp damage))
hit
user> (hit 10 3)
7
```

A keyword parameter has a default, used when the call leaves it out. A call passes one as the keyword and its value, and a keyword the function doesn't take is an error:

```ashly-repl
user> (fn heal (hp :by 5 :max 20) (min (+ hp by) max))
heal
user> (heal 10)
15
user> (heal 18)
20
user> (heal 10 :by 2)
12
user> (heal 10 :power 2)
1:1: unknown keyword: :power
```

A rest parameter, written with three dots after its name, takes every argument left over as a list:

```ashly-repl
user> (fn total (first-score scores...) (+ first-score scores...))
total
user> (total 1 2 3)
6
```

A parameter may say what type its argument has. Write the parameters in a list with a colon standing alone and the type at its end, and the function checks each call. A keyword parameter is typed the same way, its keyword alone before the colon and its default after the list. Setting a typed parameter to a value of another type is an error too:

```ashly-repl
user> (fn grow ((w h : :int) (:by : :int) 1) (list (+ w by) (+ h by)))
grow
user> (grow 3 4 :by 2)
(5 6)
user> (grow 3 4.5)
1:1: not of type :int: 4.5, in parameter h
user> (grow 3 4 :by 0.5)
1:1: not of type :int: 0.5, in parameter by
```

A declare form, standing first in a function's body, gives types to the variables the body binds and to the value the function gives. Each list in it holds names and then their type, and `:result` names the type of the result. A value of another type is an error where the variable takes it, or where the function gives it:

```ashly-repl
user> (fn share (gold heroes) (declare (each :int) :result :int) (let ((each (/ gold heroes))) (if (> each 0) each 'none)))
share
user> (share 10 3)
3
user> (share 10.0 4)
1:66: not of type :int: 2.5, in variable each
  in share at 1:66
  in top level at 1:1
user> (share 1 3)
1:60: not of type :int: none, in result of share
  in share at 1:60
  in top level at 1:1
```

`fn` without a name makes a function on the spot. You hand it to another function, or call it with `call`. To hand over a named function, write `#'` before its name. [`#'double`](@/core-reference.md#fn-name) is short for `(fn double)`, which gives the function `double` names:

```ashly-repl
user> (map (fn (x) (* x x)) '(1 2 3))
(1 4 9)
user> (filter #'even? '(1 2 3 4))
(2 4)
user> (fn double (n) (* n 2))
double
user> (map #'double '(1 2 3))
(2 4 6)
user> #'double
#[function double]
```

A quoted name, as in `(map 'double '(1 2 3))`, hands over a function too. [Performance Traps](#performance-traps) tells you when to write which.

A function's body is a block of its name, so `return` can leave it early:

```ashly-repl
user> (fn first-big (xs) (for (x xs) (if (> x 10) (return first-big x) ())) false)
first-big
user> (first-big '(4 15 30))
15
```

### Streams {#streams}

A stream gives one value at a time, when it is asked for the next. [`stream`](@/core-reference.md#stream) makes one from a series, `next` asks it for a value, and `collect` gathers the rest into a list. Once a stream has given everything, it is used up:

```ashly-repl
user> (const numbers (stream 5))
numbers
user> (next numbers)
0
user> (next numbers)
1
user> (collect numbers)
(2 3 4)
user> (next numbers)
1:1: no next item: #[stream in stream]
```

Given a function of one argument, `stream` calls it for each value. The function gives back its argument when it has nothing more, so a function that never does makes a stream that never ends. `take` asks for only as many values as you want, and `collect` gathers them:

```ashly-repl
user> (fn powers-of-two ()
        (let ((n 1))
          (stream (fn (end) (let ((now n)) (set n (* n 2)) now)))))
powers-of-two
user> (collect (take (powers-of-two) 5))
(1 2 4 8 16)
```

Functions that go over a series, such as `map` and `take`, give a stream when you give them one. Nothing runs until a value is asked for, so they work on endless streams too:

```ashly-repl
user> (take (map (fn (x) (+ x 1)) (powers-of-two)) 3)
#[stream in take]
user> (collect (take (map (fn (x) (+ x 1)) (powers-of-two)) 3))
(2 3 5)
```

### Macros {#macros}

A [macro](@/core-reference.md#macro) receives its arguments as code, unevaluated, and returns the code to run in their place. A backquote template builds that code: `,` puts a value in, and `,@` splices in the elements of a list:

```ashly-repl
user> (macro unless (test body...)
        `(if ,test false (begin ,@body)))
unless
user> (unless false 'ran)
ran
user> (unless true 'ran)
false
```

`expand` shows you what a macro call becomes, which is the quickest way to check a macro:

```ashly-repl
user> (expand '(unless done (print "go") 1))
(if done false (begin (print "go") 1))
```

A macro that binds a variable of its own should name it with a fresh symbol, so it never captures one of yours. `with-gensyms` makes those symbols for you:

```ashly-repl
user> (macro swap (a b)
        (with-gensyms (temp)
          `(let ((,temp ,a)) (set ,a ,b ,b ,temp))))
swap
user> (let ((x 1) (y 2))
        (swap x y)
        (list x y))
(2 1)
```

## Destructuring {#destructuring}

Wherever a variable is bound, by `let`, `for` or a function's parameters, you can write a pattern in place of the name. The pattern takes the value apart and binds each piece:

```ashly-repl
user> (let (((name hp) '("orc" 12))) (string name " has " hp " hp"))
"orc has 12 hp"
```

### Collection Destructuring {#collection-destructuring}

A pattern is written like a parameter list, so a rest name collects what's left, and `_` skips a piece you don't need. A pattern in parentheses takes a list apart, and one in brackets takes a vector apart, its rest staying a vector:

```ashly-repl
user> (let (((head tail...) '(1 2 3))) (list head tail))
(1 (2 3))
user> (let (((_ second _...) '(a b c d))) second)
b
user> (let (([x y] [10 20])) (+ x y))
30
user> (let (([x more...] (vector :uint8 1 2 3))) more)
[2 3]
user> (let (([name [x y]] ["Elf" [3 4]])) (list name x y))
("Elf" 3 4)
```

A pattern without a rest name needs exactly as many elements as it has names. A value that doesn't match is an error, and so is a vector given to a pattern in parentheses:

```ashly-repl
user> (let (((a b) '(1 2 3))) a)
1:7: does not match its pattern: (1 2 3)
user> (let (((a b) [1 2])) a)
1:7: does not match its pattern: [1 2]
```

A pattern can take keywords with defaults too, read from the list as a call's keyword arguments are:

```ashly-repl
user> (let (((name :hp 1) '("rat"))) (list name hp))
("rat" 1)
user> (let (((name :hp 1) '("troll" :hp 40))) (list name hp))
("troll" 40)
```

A pattern in braces is written like a table and takes a table or a record apart by key. Keys it doesn't name are ignored, and a key it names that is missing is an error:

```ashly-repl
user> (let (({:name name :hp hp} {:name "orc" :hp 12 :mp 0})) (list name hp))
("orc" 12)
user> (let (({:pos [x y]} {:pos [3 4]})) (+ x y))
7
user> (let (({:mp mp} {:hp 12})) mp)
1:7: does not match its pattern: {:hp 12}
```

Going over a table gives you each entry as a `(key value)` list, which a pattern takes apart. The same pattern works as a parameter of a function you hand to `map`, or of one you define:

```ashly-repl
user> (for ((key value) {hp 10 mp 3}) (print (string key "=" value)))
hp=10
mp=3
()
user> (map (fn ((key value)) value) {hp 10 mp 3})
(10 3)
user> (fn distance ((x1 y1) (x2 y2)) (+ (abs (- x2 x1)) (abs (- y2 y1))))
distance
user> (distance '(0 0) '(3 4))
7
```

### Sequence Spreading {#sequence-spreading}

Three dots after an argument spread the elements of a list or a vector into the call, each as an argument of its own. You can spread anywhere among the arguments, and more than once:

```ashly-repl
user> (const scores '(3 9 4))
scores
user> (max scores...)
9
user> (list 0 scores... 10)
(0 3 9 4 10)
user> (max [1 7 2]...)
7
```

To call a function held as a value with arguments in a list, spread them into `call`:

```ashly-repl
user> (call 'distance (list '(0 0) '(1 1))...)
2
```

A table spreads too, as its keys and values in order. Spread into a call, a table of keywords gives its keyword arguments, so a table can make a record:

```ashly-repl
user> (record point x y)
point
user> (const where {:x 3 :y 4})
where
user> (point where...)
#[point :x 3 :y 4]
```

A backquote template spreads with `,@` instead:

```ashly-repl
user> `(scores ,@scores)
(scores 3 9 4)
```

## Methods {#methods}

A function can have several methods, each written for the arguments it fits. A call runs the method closest to its arguments. Here one `area` function handles two kinds of shape:

```ashly-repl
user> (record circle r)
circle
user> (record square side)
square
user> (require (ashly math))
true
user> (method area ([c circle]) (* math:pi (get c :r) (get c :r)))
area
user> (method area ([s square]) (* (get s :side) (get s :side)))
area
user> (area (square :side 3))
9
user> (area (circle :r 1))
3.141592653589793
```

### Defining Methods {#defining-methods}

[`method`](@/core-reference.md#method) defines one method. Its parameters are written as a function's are, and a parameter in brackets says what its argument has to be: a type, a group or a value. A parameter outside brackets takes anything. Every method of a function takes the same number of positional arguments, and a call that no method fits is an error naming the types it was given:

```ashly-repl
user> (area 5)
1:1: no method: area of :uint8
```

Defining a method again with the same brackets replaces it, so you can change one method at the REPL and keep the others.

### Type Matching {#type-matching}

When several methods fit, the closer one runs. A type is closer than a group that holds it, and any bracket is closer than a parameter without one:

```ashly-repl
user> (method describe ([n :int]) "an integer")
describe
user> (method describe ([n :number]) "a number")
describe
user> (method describe (x) "something else")
describe
user> (list (describe 3) (describe 2.5) (describe "elf"))
("an integer" "a number" "something else")
```

The arguments are compared from left to right, and the first one on which two methods differ decides. Here both methods fit, and the first argument picks:

```ashly-repl
user> (method mix ([a :int] b) 'int-first)
mix
user> (method mix (a [b :int]) 'int-second)
mix
user> (mix 1 2)
int-first
```

Integer widths such as `:uint8` are refused in brackets, since an integer changes width as it grows. Use `:int`, `:number` or a group of your own.

### Value Matching {#value-matching}

`(is value)` in brackets fits an argument equal to that value, and a value is closer than any type. That lets you write the special case of a function as a method of its own:

```ashly-repl
user> (method factorial ([n (is 0)]) 1)
factorial
user> (method factorial (n) (* n (factorial (- n 1))))
factorial
user> (factorial 10)
3_628_800
```

A symbol in `is` is quoted, as it is anywhere else you mean the symbol itself:

```ashly-repl
user> (method greet ([who (is 'boss)]) "Welcome back.")
greet
user> (method greet (who) (string "Hello, " who "."))
greet
user> (list (greet 'boss) (greet "guard"))
("Welcome back." "Hello, guard.")
```

## Modules {#modules}

Every file is a module, and [`require`](@/core-reference.md#require) loads another module for the file it stands in. Here is a package, a directory holding a `main.ash` and the files it uses:

```ashly,name=game/text.ash
(export greeting shout)
(const greeting "hello")
(fn shout (text) (up-case text))
(fn whisper (text) (down-case text))
```

```ashly,name=game/main.ash
(require text)
(export intro)
(fn intro () (text:shout text:greeting))
```

`(require text)` in `game/main.ash` loads `text.ash` from the same directory and names the module `text` in the file that requires it. You reach its names by that name, a colon and the name, as `text:shout`. `:as` gives the module another name in place of its path's last part, as `(require text :as t)` for `t:shout`. A file's `require` forms stand at its top, before its other forms.

The REPL starts in an empty module of its own, `user`. With `game` in your module path, which [below](#module-paths) explains, the prompt reaches the package with `pkg`:

```ashly-repl
user> (require (pkg game))
true
user> (game:intro)
"HELLO"
```

Every module has a name, the same wherever you see it. `pkg/game/main` is the `main.ash` of the package `game`, `user` the prompt's module, and `ashly/random` a module of the [standard library](@/standard-library.md), which comes with Ashly and loads with `ashly`. Another module's symbol prints with the name your `require` gave its module, and with the module's own name where you gave it none:

```ashly-repl
user> (require (ashly random))
true
user> (type (random:rng))
random:rng
```

A module offers only the names its [`export`](@/core-reference.md#export) lists. Every other name it defines is its own, and naming one from another module is an error, in code or quoted:

```ashly-repl
user> (require (pkg game/text))
true
user> (text:whisper "HI")
1:2: private: text:whisper
user> 'text:whisper
1:2: private: text:whisper
```

A plain name that core has means core's in every module, so defining one is an error. [`shadow`](@/core-reference.md#shadow), standing among a file's `require` forms, makes some of core's names the file's own, and its `:as` name reaches core's:

```ashly-repl
user> (shadow (max) :as base)
true
user> (fn max (xs) (base:max xs...))
max
user> (max '(3 9 4))
9
```

A module that requires this file reaches its `max` by the name it gave the module, as `stats:max`, and its own plain `max` is still core's.

### Where Modules Are Found {#module-paths}

The path in a `require` says where its module is, so a path always means one module:

| Written | Found |
|---|---|
| `(ashly random)` | In Ashly itself, the [standard library](@/standard-library.md) |
| `(pkg game)` | In the module path, as `game/main.ash` |
| `(pkg game/dice)` | In the module path, as `game/dice/main.ash`, else `game/dice.ash` |
| `dice`, `util/dice` | Below the requiring file's directory, as `dice.ash` and `util/dice.ash` |

The module path is the directory holding your packages, each a directory of its own. It is `ashly/modules` in the data directory [`os:data-dir`](@/standard-library.md#os-dirs) gives, so on Linux `~/.local/share/ashly/modules` unless `$XDG_DATA_HOME` says otherwise. Set `ASHLY_MODULE_PATH` to use another directory, or name one for a single run with `ashly -M`. [`os:module-path`](@/standard-library.md#os-runner) tells a script which one it has. A `.ash` file lying in the module path itself belongs to no package, so no `require` reaches it.

A plain path is found from the directory of the file that writes it and never above it, so a script you download finds the files that came with it, whatever directory you run it from. The files you give `ashly` may lie anywhere, and a later one reaches an earlier one by requiring it. Text with no file, as at the `user` prompt or given with `-e`, reaches `ashly` and `pkg` modules alone. A file in the module path is named as its package's module, as `pkg/game/text`, however it is reached, and any other file by its whole path in braces, as `{/home/you/scripts/tool}`, which the prompt shows without its braces.

A module's file is found only when its path is written on disk exactly as the `require` writes it, letter case included. A name always reads in lower case, so `(require dice)` loads `dice.ash` and never `Dice.ash`, even on macOS and Windows, which would open either file by either name. That way a tree of modules that loads on one system loads on every other. For the same reason the names Windows keeps for its devices, `con`, `prn`, `aux`, `nul`, `com1` to `com9` and `lpt1` to `lpt9`, name no module on any system.

## Testing {#testing}

A test checks that your code does what you meant. [`test`](@/core-reference.md#test) defines one, and it can stand in the file of the code it checks, where it reaches even the names the file does not export. [`assert`](@/core-reference.md#assert) raises an error when a check fails:

```ashly,name=dice.ash
(require (ashly random))

(export roll)

(fn clamp-face (n)
  (min n 6))

(fn roll (rng sides)
  (clamp-face (+ 1 (random:bounded rng sides))))

(test clamp-keeps-faces
  (assert (= (clamp-face 9) 6))
  (assert (= (clamp-face 0) 1)))

(test roll-stays-on-the-die
  (let ((rng (random:rng :seed 7)))
    (for (_ 100)
      (assert (<= 1 (roll rng 6) 6)))))
```

`ashly test` loads the `.ash` files you name, and every one below the directories you name, or below the directory you're in when you name none. Then it runs the tests they define and prints each failure as an error prints, below the name of its test. The failed assertion shows its call again with the values it was given, so you see that `(clamp-face 0)` gave 0:

```ashly-repl
$ ashly test
clamp-keeps-faces failed
dice.ash:13:3: assertion failed: (= (clamp-face 0) 1), as (= 0 1)
  in clamp-keeps-faces at dice.ash:13:3

1 passed, 1 failed
```

It ends with a failing status when a test fails or a file can't be loaded, so a script or a build can tell. `-n` runs only the tests whose names hold its text, and you can give it more than once:

```ashly-repl
$ ashly test -n roll dice.ash
1 passed
```

A test is a function of no arguments, so at the REPL you run one by calling it:

```ashly-repl
user> (test adds-up
        (assert (= (+ 1 2) 3)))
adds-up
user> (adds-up)
true
```

[`ashly/property`](@/standard-library.md#property) checks a rule over inputs drawn at random. You give it a function that makes an input from a random generator and one that checks that input. When an input fails, it looks for the smallest input that fails the same way:

```ashly,name=lists.ash
(require (ashly random))
(require (ashly property))

(fn small-list (rng)
  (collect (take (produce (random:range rng 0 9)) (random:range rng 0 8))))

(test reverse-twice-is-the-list
  (property:check 'small-list
                  (fn (xs) (assert (= (reverse (reverse xs)) xs)))))

(test distinct-keeps-every-item
  (property:check 'small-list
                  (fn (xs) (assert (= (distinct xs) xs)))
                  :seed 1))
```

```ashly-repl
$ ashly test lists.ash
distinct-keeps-every-item failed
lists.ash:12:3: fails for (0 0), seed 1: assertion failed: (= (distinct xs) xs), as (= (0) (0 0))
  in check at lists.ash:12:3

1 passed, 1 failed
```

Each check draws differently unless you give it a `:seed`, as this one does so the page shows the same run each time. The seed a failure names repeats that whole check.

In Emacs, the package's `ashly-test-at-point` compiles the test at point and runs it, `ashly-test-file` loads the file and runs its tests, and `ashly-test-project` runs `ashly test` at your project's root. Each failure's place is a link to its line.

## Formatting {#formatting}

`ashly fmt` lays out your source so that code reads the same whoever wrote it. It changes only spaces and line breaks, and it keeps your comments and the way you wrote each name, number and string. Here is a file written in a hurry:

```ashly,name=dice.ash
(require (ashly random))

(fn roll (rng sides) (+ 1 (random:bounded rng sides)))

(fn pick (rng items)
  (if (empty? items) (error "nothing to pick" :kind :value)
      (nth items (random:bounded rng (length items)))))

(fn average (rolls)
  (let ((total 0) (count 0))
    (for (n rolls) (set total (+ total n) count (+ count 1)))
    (/ total count)))
```

`--check` lists the files that aren't laid out yet and changes nothing. It ends with a failing status when it lists one, so a build can refuse code that isn't laid out. Without `--check`, `ashly fmt` rewrites each file in place, and a directory stands for every `.ash` file below it:

```ashly-repl
$ ashly fmt --check dice.ash
dice.ash
$ ashly fmt dice.ash
```

The file now reads:

```ashly
(require (ashly random))

(fn roll (rng sides) (+ 1 (random:bounded rng sides)))

(fn pick (rng items)
  (if (empty? items)
      (error "nothing to pick" :kind :value)
      (nth items (random:bounded rng (length items)))))

(fn average (rolls)
  (let ((total 0)
        (count 0))
    (for (n rolls)
      (set total (+ total n)
           count (+ count 1)))
    (/ total count)))
```

Lines are indented the way Emacs's `ashly-mode` indents them, and no line goes past 100 columns unless a single long string or name needs more. A form you wrote on one line stays on one line while it fits, as `roll` does. A form you broke across lines stays broken, and the operator decides where its lines break:

- A call puts each argument on a line of its own, and keyword arguments go in pairs, each keyword with its value.
- [`if`](@/core-reference.md#if) gives every test and every value a line of its own, so the branches of `pick` line up under its test.
- [`set`](@/core-reference.md#set) always gives each name and value after the first its own line, even when they would fit on one, and [`let`](@/core-reference.md#let) always gives each of its bindings its own line.
- A definition, or a form with a body such as [`let`](@/core-reference.md#let) or [`for`](@/core-reference.md#for), puts its body two columns in.
- A table gives each key and value its own line.

A form too wide for its line breaks from the outside in, so its outer lines break before the forms inside it do. Quoted lists, vectors and sets are data, so they keep the line breaks you gave them and only wrap a line that gets too wide.

With no file named, `ashly fmt` lays out standard input and writes the result on standard output, which is how an editor uses it. In Emacs, `ashly-format-buffer` lays out the buffer and keeps your place in it. A file whose parentheses or strings don't close is left as it is, and the error says where.

## Linting {#linting}

`ashly lint` finds mistakes that would only show up when the code runs, or never. This file has four:

```ashly,name=shapes.ash
(require (ashly math))
(require (ashly random))

(fn area (shape width height)
  (case shape
    (square (* width width))
    (circle (* math:pi width width))))

(fn describe (shape width)
  (let ((size (area shape width)))
    (return describe (if (> size 100) 'big 'small))
    (print size)))

(print (describe 'circle 3))
```

```ashly-repl
$ ashly lint shapes.ash
shapes.ash:2:1: unused require: random
shapes.ash:4:10: unused local: height
shapes.ash:10:15: wrong number of arguments: area
shapes.ash:12:5: unreachable form: (print size)
```

It warns of:

- A local that nothing reads, such as a parameter, a [`let`](@/core-reference.md#let) or [`for`](@/core-reference.md#for) name or a local function. Setting a local doesn't count as using it. Name a value you mean to ignore `_`, as in `(fn (problem _) ...)`. Keyword parameters are left alone, since callers pass them by name.
- A [`require`](@/core-reference.md#require) whose module the file never names.
- A local function named like one of core's, which hides core's for the rest of its scope, and a local named like one of core's constants.
- A form that can never run, because the form before it always leaves its body through [`return`](@/core-reference.md#return) or [`error`](@/core-reference.md#error).
- A call with a number of arguments its function can't take.
- A function whose [declare form](@/core-reference.md#declare) asks to be inlined, written in a `let` whose variables it reads, and a call written above the definition of the inline function it calls. Neither call could be inlined.

To see inside your macros and know how many arguments each function takes, `ashly lint` loads your files. It runs only the forms that define something, such as `fn`, `macro`, `const` and `record`, and compiles the rest without running them. That's why the `print` at the end of `shapes.ash` printed nothing, and why linting a script never does the script's work. A definition can still run code, as a `const` computing its value or a macro building its expansion, so `ashly lint` grants that code nothing: a definition that reads a file or reaches the network fails, unless you name what it may reach with the `--grant` options before `lint`, as `ashly --grant-read data lint`. It takes the paths `ashly test` takes, and it ends with a failing status when it finds anything.

In Emacs, loading a file with `,cl` or compiling a form with `,ef` marks its warnings on the code through Flymake, when `flymake-mode` is on.

## Language Tips {#language-tips}

A few habits make Ashly easier to work with. The first section covers working at the REPL while a program grows, and the second covers code that runs slower than it looks.

### REPL Development {#repl-development}

Every definition can be replaced while your program runs. Defining a function again at the REPL replaces it everywhere it is called, so you can fix one function and try it at once. [`in-module`](@/core-reference.md#in-module) moves the REPL into a module the current one required, by the name its `require` gave, quoted. Inside it, the module's names are plain and new definitions are its own, and `(in-module)` goes back to `user`. The prompt shows which module you're in:

```ashly,name=game/text.ash
(export greeting shout)
(const greeting "hello")
(fn shout (text) (up-case text))
```

```ashly,name=game/main.ash
(require text)
(export intro)
(fn intro () (text:shout text:greeting))
```

```ashly-repl
user> (require (pkg game))
true
user> (in-module 'game)
true
pkg/game/main> (intro)
"HELLO"
pkg/game/main> (fn intro () (text:shout "changed"))
intro
pkg/game/main> (in-module)
true
user> (game:intro)
"CHANGED"
```

A module loads once, so a later `require` of it loads nothing. Loading a file again with the Emacs package's load command runs it afresh, so its constants take their new values in the code read from then on. Code in another file that reads one keeps the old value until you load that file again too, as it keeps a macro's old expansion. The [Emacs package](https://github.com/AshySoft/ashly/tree/main/editors/emacs) does all of this from the file you are editing, and adds completion, signatures as you type and a jump to any definition.

### Performance Traps {#performance-traps}

Each of these looks cheap and isn't, and each has a cheap way around it.

Recursion that isn't in tail position uses a level of depth for every call, and the `ashly` command stops it at 100,000 levels. Carry the result in a parameter, so the call is the last thing the function does and runs as a loop:

```ashly-repl
user> (fn sum-to (n :total 0)
        (if (= n 0) total (sum-to (- n 1) :total (+ total n))))
sum-to
user> (sum-to 1000000)
500_000_500_000
```

Collecting a stream that never ends never finishes, so `take` a number of values first:

```ashly-repl
user> (fn powers-of-two ()
        (let ((n 1))
          (stream (fn (end) (let ((now n)) (set n (* n 2)) now)))))
powers-of-two
user> (collect (take (powers-of-two) 4))
(1 2 4 8)
```

A list is reached from its front, so `length`, `nth` and `append` go through the elements before the place they need. When you reach elements by position, use a vector. When you build a list in a loop, put each element on the front with `cons` and reverse the list once at the end:

```ashly-repl
user> (let ((squares ()))
        (for (n 5) (set squares (cons (* n n) squares)))
        (reverse squares))
(0 1 4 9 16)
```

A quoted name handed to another function, as in `(map 'half numbers)`, is looked up each time it is called. `#'half` is the function itself, found once when the file loads, so nothing is looked up as the code runs, and a misspelled name is an error at load rather than when the call is reached. Whatever holds it still calls the newest definition when you define `half` again. Since `#'half` is checked where it is written, it is refused above `half`'s definition in a file, or at the prompt before you define `half`. Write a quoted name there:

```ashly-repl
user> (fn halves (numbers) (map #'half numbers))
1:27: undefined function: half
user> (fn halves (numbers) (map 'half numbers))
halves
user> (fn half (n) (/ n 2))
half
user> (halves '(2 4))
(1 2)
```

`range` and `zip` written as the value of a `for` count and pair their items without making a list. Anywhere else they build the whole list first, so give a stream to code that only needs one item at a time.

A function such as `put` or `append` writes over its first argument in place when nothing else holds that value. Setting a variable to the result of changing its own value keeps it that way. Keeping a second reference to the old value makes every change copy it instead.
