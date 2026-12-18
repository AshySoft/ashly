+++
title = "Core Reference"
description = "Core holds the operators every module has without loading anything. Each section opens with a short tour of its operators, then a table of their signatures, each linking to its full entry."
weight = 2
+++

### How to read the entries {#reading}

- **Signatures** are written as calls. `name...` stands for any number of arguments, none included, and `more...` for any number more of what stands before it. `[key value]...` stands for any number of such pairs, none included, and the brackets are left out of the call. Only a [vector](#vector-literal) is written with brackets of its own. A keyword such as `:by 1` may be left out, and is shown with the value it then has.
- **Every entry is a function** unless it says macro, special form or defining form. Only a function can be passed to another, as in `(map 'first lists)`.
- **A series** is whatever [`for`](#for) goes over, and its **items** are what `for` gives each turn: a list's elements, a vector's, the numbers from 0 up to an integer, a table's `(key value)` lists, a set's members, a string's characters, or what a [stream](#streams) gives.
- **A sequence** is a list or a vector.
- **A mapping** is a table, or a list of keys and values. The [Mappings](#mappings) section shows the shapes.
- **A holder** is whatever holds values by key: a mapping, a vector, whose positions are its keys, or a [record](#records). An entry that takes only some of these says so.
- **A collection** is a list, a vector, a table or a string. An entry that takes only some of these says so.
- **Only `false` is false.** A test holds for every other value, `()` and 0 included.
- **Examples** show what a form gives after a semicolon. Where the form is an error, its message follows `error:`, without the line and column it prints with.

## Defining {#defining}

Defining forms give a global name to a function, a constant, a macro, a method, a test, a type of record or a type group. They stand at a script's top level, and each gives back the symbol it defined:

```ashly-repl
user> (const limit 3)
limit
user> (fn twice (x) (* x 2))
twice
user> (twice limit)
6
```

[`(fn name (parameter...) form more...)`](#fn)
: Defines a function

[`(declare (name... type)... :inline false :debug true)`](#declare)
: Gives the types of a function's variables

[`(declare (name... type)... :result type :inline false :debug true)`](#declare)
: Gives the types of a function's variables and of its result

[`(method name (parameter...) form more...)`](#method)
: Defines what a function does for some types

[`(const name value)`](#const)
: Defines a constant

[`(macro name (parameter...) form more...)`](#macro)
: Defines a macro

[`(test name form more...)`](#test)
: Defines a test

[`(require path)`](#require)
: Loads a module, once, and names it by its path's last part

[`(require path :as name)`](#require)
: Loads a module and names it as you choose

[`(shadow (name...) :as name)`](#shadow)
: Makes some of core's names the module's own

[`(export name...)`](#export)
: Lets other modules reach some of a module's names

These stand at the top of a script. A definition gives back the symbol it defined, as `twice`. Text given with `-e` or typed at a prompt is the module `user`.

### `(fn name (parameter...) form more...)` {#fn}

Defining form. Defines a function for every script to call. A call runs the forms in order and gives the last one's value. `(return name value)` leaves the function early.

It also stands in the body of a `let` at the top of a script, where it closes over the variables bound there. Defining a name again in a later load replaces the old definition, and defining it twice in one load is an error. A name core has, such as `map` or `if`, is refused unless the file [shadows](#shadow) it, as [Names](#names) explains.

```ashly
(fn twice (x) (+ x x))           ; twice
(twice 21)                       ; 42
(let ((n 0))
  (fn tick () (set n (+ n 1))))  ; tick
(tick)                           ; 1
```

### Parameters {#parameters}

`fn`, `flet` and `macro` all take the same parameter lists, though only `fn` and `flet` take types in them.

| Written | Takes |
|---|---|
| `(a b)` | Two arguments. |
| `(a others...)` | One or more, those after the first as the list `others`. |
| `(a :size 10)` | One, and after it `:size` with a value. Left out, `size` is 10. |
| `((a b) c)` | Two, the first a list of two, taken apart. |
| `([a b] c)` | Two, the first a vector of two, taken apart. |
| `({:a a} c)` | Two, the first a table or a record with the key `:a`, taken apart. |
| `((w h : :float64) n)` | Three, the first two of the type `:float64`. |
| `(a (:size : :int) 10)` | One, and after it `:size` with an integer. Left out, `size` is 10. |

```ashly
(fn show (a others...) (list a others))
(show 1 2 3)                   ; (1 (2 3))
(fn build (parts :separator " ") (list parts separator))
(build '(1 2))                 ; ((1 2) " ")
(build '(1 2) :separator "-")  ; ((1 2) "-")
(build '(1 2) :color 1)        ; error: unknown keyword: :color
(fn swap ((a b)) (list b a))
(swap '(1 2))                  ; (2 1)
(swap '(1 2 3))                ; error: does not match its pattern: (1 2 3)
(swap [3 4])                   ; error: does not match its pattern: [3 4]
(fn flip ([a b]) `[,b ,a])
(flip [3 4])                   ; [4 3]
(fn tail ([_ more...]) more)
(tail (vector :uint8 1 2 3))   ; [2 3]
(fn named ({:name n}) n)
(named {:name "elf" :hp 3})    ; "elf"
(named {:hp 3})                ; error: does not match its pattern: {:hp 3}
(fn area ((w h : :float64) n) (* w h n))
(area 2.0 3.0 2)               ; 12.0
(area 2 3.0 2)                 ; error: not of type :float64: 2, in parameter w
(fn zoom ((:scale : :float64) 1.0) scale)
(zoom :scale 2)                ; error: not of type :float64: 2, in parameter scale
(fn halve ((n : :int)) (set n (* n 0.5)))
(halve 3)                      ; error: not of type :int: 1.5, in parameter n
```

A default is evaluated at each call that leaves its keyword out, and sees the parameters before it. A rest parameter and keyword parameters never stand in one list. A list in place of a name is a pattern. It is written as a parameter list is and matches a list as the parameters match a call's arguments. A rest in it is a list. A pattern in brackets matches a vector instead, and holds names, patterns and a rest, which is a vector of the same type, but no keyword parameters. Neither matches the other's kind. A pattern in braces is written as a table is, with a name or a pattern under each key, and takes a table or a [record](#records) apart by key. It ignores other keys, and a key it names that is missing is an error. `_` is a name for what you do not need, and may be used any number of times.

A list of names, a colon standing alone and a type gives each of those parameters the type, and a list of one keyword, a colon and a type gives a keyword parameter one, with its default after the list. The type is any that [`type?`](#type?) takes, an integer width meaning an integer that fits it. It has to be defined above the function. A call giving such a parameter a value of another type is an error, of kind `:type`, as is a default of another type and a `set` of the parameter to one. A rest parameter and the names in a pattern take no type, and neither do a macro's parameters. A function's other variables and its result take their types from a [declare form](#declare).

### `(declare (name... type)... :inline false :debug true)`<br>`(declare (name... type)... :result type :inline false :debug true)` {#declare}

Special form, standing first in the body of a function that [`fn`](#fn), [`method`](#method), [`flet`](#flet) or [`test`](#test) makes. Gives the types of the function's variables and of the value it gives. Each list holds names and then the type they take, any that [`type?`](#type?) takes, defined above the function. A name's type holds for every variable of that name the function's body binds, with [`let`](#let), [`for`](#for) or a pattern, its [`defer`](#defer) forms included and the functions written inside it left out. Binding or setting such a variable to a value of another type is an error, of kind `:type`, and so is a result of a type other than `:result`'s, raised at the [`return`](#return) or last form that gave it. The result is checked as it leaves the function, once the deferred forms of the bodies a `return` leaves have run, so no [`try`](#try) the `return` leaves catches the error.

```ashly
(fn share (gold heroes)
  (declare (each :int) :result :int)
  (let ((each (/ gold heroes)))
    (if (> each 0) each 'none)))       ; share
(share 10 3)                           ; 3
(share 10.0 4)                         ; error: not of type :int: 2.5, in variable each
(share 1 3)                            ; error: not of type :int: none, in result of share
(fn twice (x) (declare (x :int)) x)    ; error: typed in its parameter list: x
(fn same (x) (declare (y :int)) x)     ; error: not a local: y
```

A parameter takes its type in the [parameter list](#parameters), so a declare form naming one is an error, as is a name the body never binds and a name written twice. The lists come first and the options after, each at most once. A macro call standing first in the body declares when it expands to a declare form, and a declare form anywhere else is an error.

`:inline` and `:debug` take `true` or `false` and are meant for a compiler: `:inline true` lets one copy the function into each of its calls, and `:debug false` lets it keep less of the function for the debugger. Ashly runs every function as it is written, so neither changes what a function does. [`ashly lint`](@/manual.md#linting) warns of `:inline true` on a function that reads a `let`'s variables, and of a call written above the definition of the inline function it calls, since neither call could be inlined.

### `(method name (parameter...) form more...)` {#method}

Defining form, standing where [`fn`](#fn) may. Defines one method of a function, which may have many. A call runs the one that fits its arguments most closely. A parameter takes any argument, unless it stands in brackets.

| Written | Takes |
|---|---|
| `a` | Anything. |
| `[a orc]` | A value of that type, or of that [group](#type-group) of types. |
| `[a :string]` | A value of one of core's [types](#type) or groups, such as `:int` or `:sequence`. |
| `[a (vector :uint8)]` | A vector of that type, whatever its length. |
| `[a b orc]` | Two arguments, each of that type or group. |
| `[a (is 0)]` | A value equal to that one, which is a number, a string, a quoted symbol or another atom. |

```ashly
(record orc)                                      ; orc
(record elf)                                      ; elf
(type-group creature orc elf)                     ; creature
(method meet ([a orc] [b creature]) "grunts")     ; meet
(method meet ([a b orc]) "shouts")                ; meet
(method meet ([a creature] [b (is 0)]) "leaves")  ; meet
(meet (orc) (elf))                                ; "grunts"
(meet (orc) (orc))                                ; "shouts"
(meet (elf) 0)                                    ; "leaves"
(meet (elf) (orc))                                ; error: no method: meet of elf and orc
```

Arguments count from left to right, so a method closer on the first is run whatever the others are. A value is closer than a type, a type than a group, a group than one it is in, and any of these than a parameter that takes anything. Two groups that hold the argument's type, neither of them in the other, are an error at the call, which a method for the type itself settles.

A number is chosen by `:int`, `:float` or `:number`. An integer's width, such as `:uint8`, and `:bigint` are refused in brackets, since an integer that grows past one would run another method, or none. A vector's type never changes, so a method may be chosen by one. Brackets in a method's parameters hold a type, so a vector's [pattern](#parameters) stands inside them before one, as `[[w h] :vector]`. A pattern in braces stands alone or before a type, as `[{:hp hp} orc]`.

```ashly
(method size ([n :int]) 'whole)                 ; size
(method size ([n (vector :uint8)]) 'bytes)      ; size
(list (size 300) (size (vector :uint8 1 2)))    ; (whole bytes)
(method area ([[w h] :vector]) (* w h))         ; area
(area [3 4])                                    ; 12
(method size ([n :uint8]) 'small)               ; error: no method or group goes by an integer's size: :uint8, write :int
```

The types have to be defined above. All methods of a function take the same number of arguments, and none takes a rest parameter. Keywords are each method's own and have no part in the choice. A keyword parameter takes a type as a function's does, written as `((:speed : :int) 1)`, while brackets are the only types a positional parameter takes.

```ashly
(method hit (a [b :int] :speed 1) (list a speed))       ; hit
(method hit (a [b :string] :thorns 2) (list a thorns))  ; hit
(hit 'x 5 :speed 3)                                     ; (x 3)
(hit 'x "rose")                                         ; (x 2)
(hit 'x "rose" :speed 3)                                ; error: unknown keyword: :speed
```

Another module's function is given a method by writing it with that module's name, as in `(method their:hit ([a orc] b) a)`, if it already has methods. Core's functions have none, but a file that [shadows](#shadow) one of their names may define methods of its own under it, and reach core's function by the `:as` name. What a file defines is replaced when it is loaded again. A name has methods or is defined with [`fn`](#fn), and both in one load is an error. In a later load a `fn` replaces all the methods, which is also how a name at the prompt gets methods with another number of arguments.

```ashly
(shadow (+) :as base)                         ; true
(method + (a b) (base:+ a b))                 ; +
(method + ([a b :string]) (join (list a b)))  ; +
(+ 1 2)                                       ; 3
(+ "half" "ling")                             ; "halfling"
```

### `(const name value)` {#const}

Defining form, at the top of a script only. Gives a name to a value for good. Code written below it uses the value in place of the name, so nothing can set it, and a sum of constants is worked out once, when the code is read. Code that reads a constant has to stand below its definition.

Loading a file again defines its constants again, and code read from then on uses the new values. Code another file loaded earlier keeps the old value until that file is loaded again, as it keeps a macro's old expansion. A value that changes lives in a variable that functions close over, as `tick` does in the [`fn`](#fn) examples.

```ashly
(const gold 10)  ; gold
(+ gold 5)       ; 15
(set gold 20)    ; error: constant: gold
```

### `(macro name (parameter...) form more...)` {#macro}

Defining form, at the top of a script only. A call to the macro binds its parameters to the forms written in the call, unevaluated, and runs the form it gives in place of the call. A macro is defined before its first use. See [quoting and macros](#macros) for the templates it is usually written with.

A name written out in a [template](#backquote) is the symbol the macro's file reads it as, wherever the macro is used, so the expansion calls the macro file's own functions and reads its constants, those it does not export included.

```ashly
(macro unless (test form other)
  `(if ,test ,other ,form))
(unless false 1 2)  ; 1
```

### `(test name form more...)` {#test}

Defining form, standing where [`method`](#method) may. Defines a test, a function of no arguments that runs the forms in order and gives the last one's value, as [`fn`](#fn) would define it. A test passes when its forms run without an error, and fails when one raises an error, as a failed [`assert`](#assert) does. `ashly test` runs the tests of the files you give it, as the [manual](@/manual.md#testing) shows, and at the REPL you call a test as you call any function. A test may stand in the file of the code it tests, where it reaches the names that file does not export.

```ashly
(fn twice (x) (* x 2))         ; twice
(test twice-doubles
  (assert (= (twice 21) 42)))  ; twice-doubles
(twice-doubles)                ; true
(test twice-triples
  (assert (= (twice 2) 6)))    ; twice-triples
(twice-triples)                ; error: assertion failed: (= (twice 2) 6), as (= 4 6)
```

### `(require path)`<br>`(require path :as name)` {#require}

Special form, at the top of a script only, before its other forms but [`shadow`](#shadow). Loads a module and gives `true`. The path says where the module is. `(ashly random)` is a module of the [standard library](@/standard-library.md), which comes with Ashly, `(pkg dice)` a package's in the [module path](@/manual.md#module-paths), and a plain `dice` the file `dice.ash` in the directory of the file the `require` stands in, or `util/dice` one in a directory below it. Each part of a path holds lowercase letters, digits and hyphens, and starts with a letter.

The module then goes by its path's last part in the module that requires it, so `(require (pkg dice/roll))` lets a file write `roll:double`, and `:as` gives it another name, as `(require (pkg dice/roll) :as r)` for `r:double`. These names belong to the requiring module alone, and a file gives each one once. At the prompt, a later entry may give a name again to another module.

A module loads once, however many files require it, at the prompt too. A module that does not exist is an error, as is a plain path in text that has no file, as at the `user` prompt or in `-e` text. A program embedding Ashly may leave out modules of the standard library, and requiring one it left out is an error.

```ashly,name=user1/dice.ash
(export double)
(fn double (n) (* n 2))
```

```ashly
(require (pkg user1/dice))        ; true
(dice:double 4)                   ; 8
(require (pkg user1/dice) :as d)  ; true
(d:double 5)                      ; 10
```

### `(shadow (name...) :as name)` {#shadow}

Special form, standing among a script's `require` forms, before its other forms, once in a script. Makes each of core's names listed the file's own, so the plain name reads as the file's symbol in code, in quoted data and in templates, and the file may define it. The `:as` name, which is required, reaches core's symbols in the file, as `base:length` for core's `length`. It follows the rule of a `require`'s name, and giving it to a module as well is an error. Naming anything core does not have is an error. Gives `true`.

Another module reaches the file's own symbol by the file's name, as `stats:length`, while its plain `length` is still core's. Text sent later into the same module, at the prompt or from the editor, keeps the module's shadowing, and loading the file again starts it afresh from what the file says.

```ashly
(shadow (max length) :as base)        ; true
(fn max (xs) (base:max xs...))        ; max
(fn length (x) (* 2 (base:length x)))  ; length
(max '(3 9 4))                        ; 9
(length '(1 2))                       ; 4
(shadow (nothing) :as base)           ; error: not core's: nothing
```

### `(export name...)` {#export}

Special form, at the top of a script only. Lets other modules reach the names given, and gives `true`. Each is a name the file defines, as a function, a macro, a constant, a record type with its making function, or a type group. A module offers nothing it does not export, and another module writing one of its other names is the error `private`, in code or quoted.

Privacy is a rule of reading. A symbol the module's own code gives out, in a macro's [template](#backquote), in a value it returns or in what [`expand`](#expand) gives, is never read again, so it reaches its definition wherever it goes, as a template's call of the macro's own helper does in the file using it. At the prompt inside a module, after [`in-module`](#in-module), you write as that module and reach all of its names.

A file's exports are those of its last load to finish, so loading it again with fewer takes the others back.

```ashly,name=user1/coins.ash
(export flip sides)
(const sides '(heads tails))
(fn flip (n) (nth sides (rem n 2)))
(fn weight () 1)
```

```ashly
(require (pkg user1/coins))  ; true
(coins:flip 3)               ; coins:tails
coins:sides                  ; (coins:heads coins:tails)
(coins:weight)               ; error: private: coins:weight
'coins:weight                ; error: private: coins:weight
```

### Names {#names}

A plain name is core's when core has it, as the operators and constants on this page are, and otherwise the file's own. A name with a colon after its first letter, as `dice:double`, is a symbol of the module a `require` of the file named `dice`, and one that module exports. A local variable or function hides what its name means elsewhere, core's names included, within its scope alone. [Quoted](#quote) names are read the same way, so `'map` is one symbol in every module, while `'roll` written in two files is two symbols.

A symbol prints with the name the printing module gives its module, as `dice:double`, and with its module's own name where no `require` named it, as `pkg/user1/dice:double`. An error names symbols as the module whose code raised it does, and the prompt shows values as its current module does.

Defining one of core's names is an error, so a file that wants one for its own [shadows](#shadow) it.

```ashly
(fn reverse (x) (- x))                    ; error: core's name: reverse
(let ((reverse 5)) (+ reverse 1))         ; 6
(flet ((if (test then) (list test then)))
  (if 1 2))                               ; (1 2)
```

Special and defining forms are core's names too, and a local function of [`flet`](#flet) hides one only inside the `flet`. A quote and a backquote always mean core's forms, whatever the file shadows.

## Variables {#binding}

These bind and change variables. `let` makes them, `set` gives one a new value, and `inc` and `dec` count one up or down:

```ashly-repl
user> (let ((x 1)) (set x (+ x 1)) x)
2
```

[`(let ((target value)...) form more...)`](#let)
: Binds variables around its forms

[`(set name value [name value]...)`](#set)
: Assigns variables

[`(inc name :by 1)`](#inc)
: Adds to a variable

[`(dec name :by 1)`](#inc)
: Takes from a variable

[`(flet ((name (parameter...) form more...)...) form more...)`](#flet)
: Defines local functions

### `(let ((target value)...) form more...)` {#let}

Special form. Binds in order, each value seeing the targets before it, then runs the forms and gives the last one's value. A target is a name or a [pattern](#parameters).

```ashly
(let ((a 1) (b (+ a 1))) (list a b))                    ; (1 2)
(let (((a b others...) '(1 2 3 4))) (list a b others))  ; (1 2 (3 4))
(let (((a :size 0) '(1 :size 5))) (list a size))        ; (1 5)
(let (((a b) '(1))) a)                                  ; error: does not match its pattern: (1)
```

### `(set name value [name value]...)` {#set}

Special form. Assigns names and values in turn and gives the last value. Each name is a variable that a `let`, a `for` or a function's parameters made, so a [constant](#const) is refused. A parameter or variable with a type, given in its [parameter list](#parameters) or a [declare form](#declare), takes only a value of that type.

```ashly
(let ((a 1) (b 2))
  (set a 5 b (+ a 1)))  ; 6
(set nothing 1)         ; error: undefined variable: nothing
(set float64-max 1)     ; error: constant: float64-max
```

### `(inc name :by 1)`<br>`(dec name :by 1)` {#inc}

Macros. Set a variable to its value plus or minus `:by`, and give that.

```ashly
(let ((n 0)) (inc n) (inc n) n)  ; 2
(let ((n 10)) (dec n :by 3))     ; 7
(inc 5)                          ; error: not a name: 5
```

### `(flet ((name (parameter...) form more...)...) form more...)` {#flet}

Special form. Defines functions for its forms alone and gives the last form's value. They can call each other and themselves, and [`(fn name)`](#fn-name) gives one to pass along. Their [parameters](#parameters) are written as a global function's are, types included.

```ashly
(flet ((down (n) (if (= n 0) 'done (down (- n 1))))
       (start () (down 3)))
  (start))  ; done
```

## Functions and Calls {#calling}

Functions are values. You hand them to other functions, call them through `call`, and make small ones with `always` and `is`:

```ashly-repl
user> (call 'max 3 9)
9
user> (map (always 0) '(a b))
(0 0)
user> (filter (is 'b) '(a b c))
(b)
```

[`(fn (parameter...) form more...)`](#fn-value)
: A function

[`(fn name)`](#fn-name)
: The function a name names

[`#'name`](#fn-name)
: The same, written short

[`(call function argument...)`](#call)
: What the function gives for the arguments

[`value...`](#spread)
: In a call, a sequence's elements or a table's keys and values as arguments

[`(identity value)`](#identity)
: Its argument

[`(always value)`](#always)
: A function that always gives the value

[`(is value)`](#is)
: A function that tells whether a value is equal to it

[`(once function)`](#once)
: A function that calls it the first time alone

[`(compose function more...)`](#compose)
: A function calling them from right to left

[`(partial function argument...)`](#partial)
: A function calling it with those arguments first

### `(fn (parameter...) form more...)` {#fn-value}

Special form. Gives a function that remembers the variables around it. It prints with the name of the function it is written in, a [`flet`](#flet)'s local one included, so you can tell where each one came from, and as `#[function]` when it is written in none.

```ashly
(map (fn (x) (* x x)) '(1 2 3))               ; (1 4 9)
(let ((add (fn (x) (+ x 10)))) (call add 5))  ; 15
(fn adder (n) (fn (x) (+ x n)))               ; adder
(adder 1)                                     ; #[function in adder]
(fn (x) x)                                    ; #[function]
```

### `(fn name)`<br>`#'name` {#fn-name}

Special form. Gives the function a name names, to hand to another function. The name is written without a quote, and a [`flet`](#flet)'s local function of that name is the one given. `#'name` is read as `(fn name)`, as `'form` is read as `(quote form)`.

A global function is one value from its first definition on. Defining it again, with `fn` or [`method`](#method), changes what that value runs, so whatever holds it calls the newest definition, and `(fn name)` gives the same value after its file is loaded again. A name that names no function where the form stands, such as one defined further down the file, a macro or a special form, is an error as the form loads. A quoted name, as in `(map 'twice xs)`, is looked up each time it is called instead, so it may name a function defined later.

```ashly
(fn twice (x) (* x 2))
(map #'twice '(1 2 3))         ; (2 4 6)
(map (fn twice) '(4))          ; (8)
(list #'twice (= #'twice (fn twice)))  ; (#[function twice] true)
(reduce #'+ '(1 2 3) 0)        ; 6
(flet ((step (x) (+ x 1)))
  (map #'step '(1 2)))         ; (2 3)
(fn nowhere)                   ; error: undefined function: nowhere
(map #'and '(true))            ; error: undefined function: and
```

### `(call function argument...)` {#call}

Calls a function held in a variable, or one named by a symbol, as `'first` or `'twice`.

```ashly
(call 'first '(1 2))  ; 1
(fn twice (x) (+ x x))
(call 'twice 4)       ; 8
```

### `value...` in a call {#spread}

The dots are written in the call itself. An argument followed by `...` has to be a sequence, a table or a [set](#sets), and the call is the one with its elements written out, a table's keys and values in its order, or a set's members in its order. Any number of arguments can be spread, and a table of keywords spread into a call gives its keyword arguments. `,@` in a [template](#backquote) takes sequences alone. Only a function's call spreads: a special form refuses the `...`, and a macro is given it as it stands. In [brackets](#vector-literal) the `...` is a symbol like any other.

```ashly
(list 1 '(2 3)... 4)                ; (1 2 3 4)
(+ '(1 2 3)...)                     ; 6
(max [1 2 3]...)                    ; 3
(call 'list '(1 2)... '(3)...)      ; (1 2 3)
(fn wrap (arguments...) (list arguments...))
(wrap 1 2)                          ; (1 2)
(list {:a 1 :b 2}...)               ; (:a 1 :b 2)
(fn build (parts :separator " ") (list parts separator))
(build '(1 2) {:separator "-"}...)  ; ((1 2) "-")
(list 5...)                         ; error: not of type :sequence, :table or :set: 5
```

### `(identity value)` {#identity}

Gives its argument back.

```ashly
(filter 'identity '(1 false 2))  ; (1 2)
```

### `(always value)` {#always}

Gives a function that takes any arguments and gives the value. Given to [`stream`](#stream), it makes a stream of the value that never ends.

```ashly
(map (always 0) '(a b c))              ; (0 0 0)
(zip '(a b) (stream (always 0)))       ; ((a 0) (b 0))
```

### `(is value)` {#is}

Gives a function that takes one argument and tells whether it is equal to the value.

```ashly
(remove (is 'b) '(a b c))         ; (a c)
(count (is "a") "banana")         ; 3
(drop-until (is " ") "elf king")  ; "king"
```

### `(once function)` {#once}

Gives a function that calls the one given the first time it is called, and gives that same value every time after, whatever its arguments.

```ashly
(let ((rolls 0))
  (fn roll (sides) (inc rolls) sides)
  (fn rolls () rolls))
(const first-roll (once 'roll))
(call first-roll 6)   ; 6
(call first-roll 20)  ; 6
(rolls)               ; 1
```

### `(compose function more...)` {#compose}

Macro. Gives a function that calls the functions from right to left, each on what the one after it gave, the last on all the arguments the function is given. A function's name is written without a quote and means what it means where `compose` stands, a local function included, and a keyword there is refused as it is at the head of a call. Any other form is evaluated once, when the function is made, and what it gives is called with [`call`](#call).

```ashly
(filter (compose not zero?) [0 1 0 2 0 3])  ; [1 2 3]
(call (compose not =) 1 2)                  ; true
(call (compose - +) 1 2)                    ; -3
(map (compose not (is 3)) '(1 3))           ; (true false)
(compose)                                   ; error: malformed compose
(compose not :zero)                         ; error: not a name: :zero
```

### `(partial function argument...)` {#partial}

Macro. Gives a function that calls the function with the arguments given here, followed by the ones it is called with. The function is written as [`compose`](#compose) takes one. An argument that is a number, a string, a keyword, `true`, `false`, `()` or a quoted form stands in the call as written. Any other argument is evaluated once, when the function is made, so a variable's value at that moment is the one used.

```ashly
(call (partial * 3) 4)                   ; 12
(map (partial * 3) '(1 2))               ; (3 6)
(call (partial - 10) 3)                  ; 7
(map (partial map 'abs) '((-1 2) (-3)))  ; ((1 2) (3))
(let ((n 2))
  (let ((triple (partial * n)))
    (set n 5)
    (call triple 3)))                    ; 6
(partial)                                ; error: malformed partial
(partial :max 3)                         ; error: not a name: :max
```

## Choosing {#choosing}

These choose what runs. `and` and `or` give back the value that decided them, and only `false` counts as false:

```ashly-repl
user> (and 1 2)
2
user> (or false 'found)
found
user> (not ())
false
```

[`(if test value [test value]... else)`](#if)
: The value of the first test that holds

[`(case key clause more...)`](#case)
: The clause holding the key's value

[`(typecase key clause more...)`](#typecase)
: The clause holding the key's type

[`(and form form more...)`](#and)
: The first false value, or the last value

[`(or form form more...)`](#or)
: The first value that is not false

[`(not value)`](#not)
: Whether the value is false

[`(true? value)`](#true?)
: Whether the value is `true` itself

[`(false? value)`](#true?)
: Whether the value is `false` itself

### `(if test value [test value]... else)` {#if}

Special form. Evaluates the tests in order and gives the value after the first that holds, or the last value when none does. The else is required.

```ashly
(if (< 1 2) 'yes 'no)     ; yes
(if false 1 (= 1 1) 2 3)  ; 2
(if 1 2)                  ; error: malformed if
```

### `(case key clause more...)` {#case}

Special form. Runs the forms of the first clause holding a value equal to the key and gives the last one's value. Each clause is `(value form more...)` or `((value more...) form more...)`, and one `case` may have both kinds. Values are written bare and never evaluated: symbols, keywords, numbers, strings, `true`, `false` or `()`. A key no clause holds is an error.

```ashly
(case 'orc (elf 1) ((orc dwarf) 2))  ; 2
(case 5 (1 'one))                    ; error: no case for: 5
```

### `(typecase key clause more...)` {#typecase}

Macro. Runs the forms of the first clause holding a type the key is of, as [`type?`](#type?) tells it, and gives the last one's value. Each clause is `(type form more...)` or `((type more...) form more...)`. A type is written as `type?` takes it, without the quote: one of core's types or groups, a vector's type such as `(vector :uint8)`, or a [record](#record) type or [group](#type-group) by its name, as `rgb`, which has to be defined above. An integer width tells whether the key fits it. A key no clause holds is an error, and so is a name of neither a type nor a group.

```ashly
(typecase "elf" ((:symbol :string) 'name) (:number 'number))  ; name
(typecase 2.5 ((:symbol :string) 'name) (:number 'number))    ; number
(typecase 300 (:uint8 'byte) (:uint16 'word))                 ; word
(typecase (vector :uint8 1) ((vector :uint8) 'bytes))         ; bytes
(record rgb (r :uint8))                                       ; rgb
(typecase (rgb :r 5) (rgb 'color) (:number 'number))          ; color
(typecase 'elf (:string 'text))                               ; error: no typecase for: elf
(typecase 1 (hsv 1))                                          ; error: not a type: hsv
```

### `(and form form more...)` {#and}

Macro. Evaluates its forms in order, stops at the first that gives `false`, and otherwise gives the last one's value.

```ashly
(and 1 2)        ; 2
(and 1 false 3)  ; false
```

### `(or form form more...)` {#or}

Macro. Evaluates its forms in order, stops at the first that gives anything but `false` and gives it, and otherwise gives `false`.

```ashly
(or false 2)      ; 2
(or false false)  ; false
```

### `(not value)` {#not}

Gives `true` for `false` and `false` for everything else.

```ashly
(not false)  ; true
(not ())     ; false
```

### `(true? value)`<br>`(false? value)` {#true?}

`true?` gives `true` for `true` alone, and `false?` gives `true` for `false` alone. Every other value, `()` and `0` included, gives `false` to both. `false?` gives what [`not`](#not) gives, and reads as its pair beside `true?`.

```ashly
(true? true)                              ; true
(true? 1)                                 ; false
(false? ())                               ; false
(count 'true? (list true 1 true false))   ; 2
(count 'false? (list true 1 true false))  ; 1
```

## Order and Leaving Early {#order}

These run forms in order and leave early, and `defer` cleans up however a body is left. `return` leaves the `block` it names with a value:

```ashly-repl
user> (block outer (for (x '(1 2 3)) (if (= x 2) (return outer 'found) ())) 'missing)
found
```

[`(begin form more...)`](#begin)
: The last form's value

[`(block name form more...)`](#block)
: The last form's value, or a value returned

[`(return name value)`](#return)
: Leaves a block or function

[`(defer form more...)`](#defer)
: Runs forms when the body around it is left

[`(sleep seconds)`](#sleep)
: Waits

[`(time form)`](#time)
: The seconds the form took and its value

[`version`](#version)
: The version of Ashly running

### `(begin form more...)` {#begin}

Special form. Runs its forms in order. At the top of a script its forms are at the top too, so it can hold definitions.

```ashly
(begin 1 2)  ; 2
```

### `(block name form more...)` {#block}

Special form. Runs its forms in order. [`return`](#return) with its name leaves it with a value.

```ashly
(block search
  (for (n 10) (if (> (* n n) 30) (return search n) ()))
  'none)  ; 6
```

### `(return name value)` {#return}

Special form. Leaves the block or function of that name, which gives the value. The name is that of a `block` around it, or of the `fn`, `flet` function or `macro` it stands in.

```ashly
(fn positive (x)
  (if (< x 0) (return positive 0) ())
  x)
(positive -5)       ; 0
(return nowhere 1)  ; error: no enclosing block: nowhere
```

### `(defer form more...)` {#defer}

Special form. Runs its forms later, when the body it stands in is left, and gives `()`. Write it right after making something that needs cleaning up, so the cleanup stands beside it and runs however the code after it ends. A body is the forms of a function, a `let`, `flet`, `for`, `while`, `block` or `begin`, and a `for` or `while` body is left at the end of each pass.

However the body is left, by its last value, an error, a [`return`](#return) or a stop, its deferred forms run first, the last one reached running first, and then the body is left the same way. The forms see variables as they are when they run. An error in a deferred form takes the place of how the body was being left, and the body's other deferred forms still run, though a stop always goes on stopping. A `defer` has to stand inside a body, and its forms can't `return` out of themselves.

```ashly-repl
user> (let ((n 1))
        (defer (print "second"))
        (defer (print "first") (print n))
        (set n 2)
        'done)
first
2
second
done
```

```ashly
(let ((n 1)) (defer (print n)) (set n 2) 'done)                              ; prints 2, gives done
(try (let () (defer (print "cleaned")) (error "oops")) (fn (e kind) kind))   ; prints cleaned, gives :error
(block b (let () (defer (print "left")) (return b 1) 2))                     ; prints left, gives 1
(defer (print 1))                                                            ; error: defer outside a body
```

### `(sleep seconds)` {#sleep}

Waits for a number of seconds, an integer or a float, and gives `()`.

```ashly
(sleep 0.25)                                ; ()
(for (n 3) (print n :end " ") (sleep 0.1))  ; prints 0 1 2
(sleep -1)                                  ; error: below 0: -1
```

### `(time form)` {#time}

Macro. Runs the form and gives a table of `:seconds`, the time it took as a float, and `:value`, the value it gave, so `(time (sleep 0.25))` gives something like `{:seconds 0.250068066 :value ()}`. It prints nothing, so a script can read the time as a number. It uses a clock that never jumps when the system clock is set, and it times only running the form, since reading and expanding it come first.

```ashly
(keys (time (+ 1 2)))                       ; (:seconds :value)
(get (time (+ 1 2)) :value)                 ; 3
(<= 0.1 (get (time (sleep 0.1)) :seconds))  ; true
(time)                                      ; error: malformed time
```

### `version` {#version}

A constant holding the version of Ashly running, as `ashly --version` prints it after the name. A release holds its version alone, such as `"0.2.0"`, and a build of any other commit adds `-git-` and the commit's short hash. A program that embeds Ashly sees the version alone.

```ashly
(string? version)  ; true
(set version "1")  ; error: constant: version
```

## Loops {#loops}

Loops run their forms over a series or while a test holds, and give `()`. Keep what you need in a variable:

```ashly-repl
user> (let ((n 0)) (for (x 4) (inc n :by x)) n)
6
user> (let ((n 10)) (until (< n 3) (dec n :by 3)) n)
1
```

[`(for (target series) form more...)`](#for)
: Runs its forms for each item

[`(while test form more...)`](#while)
: Runs its forms as long as the test holds

[`(until test form more...)`](#until)
: Runs its forms until the test holds

Loops give `()`. Their forms run where they are written, so they can `set` the variables around them and leave with `return`.

### `(for (target series) form more...)` {#for}

Special form. Goes over a list's elements, a vector's, the numbers from 0 up to an integer, a table's `(key value)` lists, a set's members, a string's characters, or what a [stream](#streams) gives, with the target bound to each in turn. The target is a name or a [pattern](#parameters). A `range` or `zip` written as the value is walked without making its list.

```ashly
(let ((sum 0))
  (for (n '(1 2 3)) (set sum (+ sum n)))
  sum)           ; 6
(let ((seen ()))
  (for (n 3) (set seen (cons n seen)))
  seen)          ; (2 1 0)
(let ((sum 0))
  (for ((_ value) {elf 1 orc 2}) (set sum (+ sum value)))
  sum)           ; 3
(for (x 1.5) x)  ; error: not of type :series: 1.5
```

### `(while test form more...)` {#while}

Special form. Evaluates the test before each turn and stops when it gives `false`.

```ashly
(let ((n 1))
  (while (< n 100) (set n (* n 2)))
  n)  ; 128
```

### `(until test form more...)` {#until}

Macro. Evaluates the test before each turn and stops when it gives anything but `false`.

```ashly
(let ((n 1))
  (until (> n 100) (set n (* n 2)))
  n)  ; 128
```

## Comparing {#comparing}

`=` compares any values by what they hold, and the ordering tests take any number of arguments. Floats rarely come out exact, and `~=` allows for that:

```ashly-repl
user> (< 1 2 3)
true
user> (= "Elf" "elf")
false
user> (= (+ 0.1 0.2) 0.3)
false
user> (~= (+ 0.1 0.2) 0.3)
true
```

[`(= value more...)`](#=)
: Whether all are equal

[`(~= x y :rel 0.000001 :abs 0.000001)`](#~=)
: Whether two numbers or vectors are nearly equal

[`(< value more...)`](#less)
: Whether each is less than the next

[`(> value more...)`](#less)
: Whether each is greater than the next

[`(<= value more...)`](#less)
: Whether each is at most the next

[`(>= value more...)`](#less)
: Whether each is at least the next

### `(= value more...)` {#=}

Compares values of any kind, different kinds never being equal. Lists are equal when their elements are, as vectors are whatever their types, tables when they hold the same keys with equal values, in any order, and [records](#record) of one type when their fields are. Numbers compare by value, integers with floats included, strings compare with case, and a function is equal only to itself.

```ashly
(= 1 1.0)                     ; true
(= 1 1 2)                     ; false
(= '(1 (2)) '(1 (2)))         ; true
(= {a 1 b 2} {b 2 a 1})       ; true
(= [1 2] (vector :uint8 1 2)) ; true
(= [1 2] '(1 2))              ; false
(= "Elf" "elf")               ; false
(= 1 'a)                      ; false
```

### `(~= x y :rel 0.000001 :abs 0.000001)` {#~=}

Tells whether two numbers are no further apart than `:abs`, or than `:rel` times the one further from 0. Of two vectors of one length it tells whether that is so at every position, and vectors of different lengths give `false`. It works in floats, and exactly when a number is too large for a float, so a large integer is compared by its value and never refused.

```ashly
(= (+ 0.1 0.2) 0.3)                      ; false
(~= (+ 0.1 0.2) 0.3)                     ; true
(~= (- (* 3 0.1) 0.3) 0)                 ; true
(~= 1 1.0001)                            ; false
(~= 1 1.0001 :rel 0.001)                 ; true
(~= (+ [0.1] 0.2) [0.3])                 ; true
(~= (pow 2 2000) (+ (pow 2 2000) 1))     ; true
(~= 1 (pow 2 2000))                      ; false
```

### `(< value more...)`<br>`(> value more...)`<br>`(<= value more...)`<br>`(>= value more...)` {#less}

Compare each value with the one after it, by the order [`sort`](#sort) gives. The values have to be of one kind.

```ashly
(< 1 2 3)          ; true
(< 1 3 2)          ; false
(< "ant" "elf")    ; true
(<= "a" "e" "z")   ; true
(> '(1 3) '(1 2))  ; true
(< 1 "a")          ; error: can't be ordered: "a"
```

## Numbers {#numbers}

Arithmetic takes integers and floats, and gives a float when any argument is one. Most of the functions here that give a number also take vectors, as the [Vectors](#vectors) section shows:

```ashly-repl
user> (mod -1 5)
4
user> (round 2.5)
2.0
user> (sqrt 16)
4.0
user> (max 3 1.5 7)
7
```

[`(+ number...)`](#+)
: The sum

[`(- number more...)`](#-)
: The first less the others, or one negated

[`(* number...)`](#*)
: The product

[`(/ number more...)`](#/)
: The first divided by the others, or 1 divided by one

[`(mod number divisor)`](#mod)
: What a division leaves, rounded down

[`(rem number divisor)`](#mod)
: What a division leaves, rounded toward zero

[`(div number divisor)`](#div)
: The quotient rounded down

[`(pow base power)`](#pow)
: The base raised to the power

[`(sqrt number)`](#sqrt)
: The square root

[`(isqrt integer)`](#isqrt)
: The square root of an integer, rounded down

[`int8-min`](#limits) [`int8-max`](#limits)
: \-128 and 127

[`int16-min`](#limits) [`int16-max`](#limits)
: \-32_768 and 32_767

[`int32-min`](#limits) [`int32-max`](#limits)
: \-2_147_483_648 and 2_147_483_647

[`int64-min`](#limits) [`int64-max`](#limits)
: \-9_223_372_036_854_775_808 and 9_223_372_036_854_775_807

[`uint8-min`](#limits) [`uint8-max`](#limits)
: 0 and 255

[`uint16-min`](#limits) [`uint16-max`](#limits)
: 0 and 65_535

[`uint32-min`](#limits) [`uint32-max`](#limits)
: 0 and 4_294_967_295

[`uint64-min`](#limits) [`uint64-max`](#limits)
: 0 and 18_446_744_073_709_551_615

[`float64-min`](#limits) [`float64-max`](#limits) [`float32-min`](#limits) [`float32-max`](#limits)
: A float's least and greatest

[`(uint8 integer)`](#uint8)
: Its lowest 8 bits

[`(uint16 integer)`](#uint8)
: Its lowest 16 bits

[`(uint32 integer)`](#uint8)
: Its lowest 32 bits

[`(uint64 integer)`](#uint8)
: Its lowest 64 bits

[`(int8 integer)`](#uint8)
: Its lowest 8 bits, the highest of them the sign

[`(int16 integer)`](#uint8)
: Its lowest 16 bits, the highest of them the sign

[`(int32 integer)`](#uint8)
: Its lowest 32 bits, the highest of them the sign

[`(int64 integer)`](#uint8)
: Its lowest 64 bits, the highest of them the sign

[`(gcd integer...)`](#gcd)
: The greatest common divisor

[`(lcm integer...)`](#gcd)
: The least common multiple

[`(min value more...)`](#min)
: The least of them

[`(max value more...)`](#min)
: The greatest of them

[`(clamp value low high)`](#clamp)
: The value kept from low to high

[`(lerp from to fraction)`](#lerp)
: The point a fraction of the way from one number to another

[`(abs number)`](#abs)
: The number without its sign

[`(sign number)`](#sign)
: \-1, 0 or 1

[`(floor number)`](#floor)
: The whole number at or below

[`(ceiling number)`](#floor)
: The whole number at or above

[`(round number)`](#floor)
: The nearest whole number

[`(number string)`](#number)
: The number it reads as, or `false`

[`(int number)`](#int)
: The number as an integer

[`(float64 number)`](#float64)
: The number as a float

[`(float32 number)`](#float64)
: The number as a 32-bit float

[`(zero? number)`](#zero?)
: Whether it is 0

[`(minus? number)`](#zero?)
: Whether it is below 0

[`(plus? number)`](#zero?)
: Whether it is above 0

[`(even? integer)`](#even?)
: Whether it is even

[`(odd? integer)`](#even?)
: Whether it is odd

A number is an integer, such as `42`, `0xff` or `0b101`, or a float. A float is a 64-bit `:float64`, such as `1.5`, or a 32-bit `:float32`, written with an `f` after its digits, such as `1.5f`. Digits may be grouped: by thousands, as in `1_000_000` and `1_000.5`, hexadecimal ones by 2 or 4, as in `0x89_ab` and `0x89ab_cdef`, and binary ones by 4 or 8, as in `0b1111_0000`. The first group may be shorter, and a number grouped any other way is refused. A number is shown with its digits grouped by thousands. An integer mixed with a float becomes a float, and a `:float32` mixed with a `:float64` becomes a `:float64`. Arithmetic on `:float32` numbers rounds each step as 32-bit arithmetic does, and a `:float64` put into a `:float32` vector or record field is an error. A float that would be infinite is an error. Integers are exact at any size up to a million bits, about 300,000 digits. Those of up to 64 bits are the quickest.

The functions here that give numbers take [vectors](#vector-numbers) in place of numbers.

### `(+ number...)` {#+}

Adds. With no numbers it gives 0.

```ashly
(+ 1 2 3)     ; 6
(+ 1 0.5)     ; 1.5
(+ 1 0.5f)    ; 1.5f
(+ 0.5f 0.5)  ; 1.0
(+)           ; 0
```

### `(- number more...)` {#-}

Subtracts the others from the first. One number alone is negated.

```ashly
(- 10 3 2)  ; 5
(- 3)       ; -3
```

### `(* number...)` {#*}

Multiplies. With no numbers it gives 1.

```ashly
(* 2 3 4)  ; 24
(*)        ; 1
```

### `(/ number more...)` {#/}

Divides the first by the others in turn. One number alone divides 1. Integers divide toward zero, unless any number in the call is a float.

```ashly
(/ 7 2)    ; 3
(/ 7 2.0)  ; 3.5
(/ 2.0)    ; 0.5
(/ 1 0)    ; error: division by zero
```

### `(mod number divisor)`<br>`(rem number divisor)` {#mod}

Give what is left after dividing. What `mod` gives has the divisor's sign. What `rem` gives has the number's, and is what [`/`](#/) leaves out when it divides integers.

```ashly
(mod 7 3)     ; 1
(mod -1 5)    ; 4
(mod 5.5 2)   ; 1.5
(rem 7 3)     ; 1
(rem -1 5)    ; -1
(rem -5.5 2)  ; -1.5
```

### `(div number divisor)` {#div}

Divides and rounds the quotient down, toward negative infinity, where [`/`](#/) rounds toward zero. It goes with [`mod`](#mod) as `/` goes with `rem`: the divisor times what `div` gives, plus what `mod` gives, is the number again. Two integers give an exact integer, and a float on either side gives a whole float. A float divisor is the float nearest what you wrote, so 0.1, a little more than a tenth, goes into 7.0 only 69 times.

```ashly
(div 7 2)      ; 3
(div -7 2)     ; -4
(/ -7 2)       ; -3
(mod -7 2)     ; 1
(div 7.5 2)    ; 3.0
(div 7.0 0.1)  ; 69.0
(div 1 0)      ; error: division by zero
```

### `(pow base power)` {#pow}

Two integers give an exact integer, and a power below 0 between them is an error. A float on either side gives a float, a `:float32` when no `:float64` is there, and a negative base to a fractional power is an error, since the result is no real number. A float power is the same to its last digit on every system.

```ashly
(pow 2 10)    ; 1_024
(pow 2.0 -3)  ; 0.125
(pow 2 0.5)   ; 1.4142135623730951
(pow 2 -1)    ; error: integer to a negative power: -1
(pow -8 0.5)  ; error: no real result: pow
```

### `(sqrt number)` {#sqrt}

Gives a float, a `:float32` of a `:float32`. A number below 0 is an error.

```ashly
(sqrt 16)    ; 4.0
(sqrt 2)     ; 1.4142135623730951
(sqrt 2.0f)  ; 1.4142135f
(sqrt -1)    ; error: below 0: -1
```

### `(isqrt integer)` {#isqrt}

Gives the greatest integer whose square is no more than the integer, exactly, whatever its size. An integer below 0 is an error, and so is a float, even a whole one.

```ashly
(isqrt 17)           ; 4
(isqrt 16)           ; 4
(isqrt (pow 10 40))  ; 100_000_000_000_000_000_000
(isqrt -1)           ; error: below 0: -1
(isqrt 4.0)          ; error: not of type :int: 4.0
```

### `int8-min` `int8-max`<br>`int16-min` `int16-max`<br>`int32-min` `int32-max`<br>`int64-min` `int64-max`<br>`uint8-min` `uint8-max`<br>`uint16-min` `uint16-max`<br>`uint32-min` `uint32-max`<br>`uint64-min` `uint64-max`<br>`float64-min` `float64-max`<br>`float32-min` `float32-max` {#limits}

Constants holding the least and the greatest number of a kind.

```ashly
int8-min                         ; -128
int8-max                         ; 127
int16-min                        ; -32_768
int16-max                        ; 32_767
int32-min                        ; -2_147_483_648
int32-max                        ; 2_147_483_647
int64-min                        ; -9_223_372_036_854_775_808
int64-max                        ; 9_223_372_036_854_775_807
uint8-min                        ; 0
uint8-max                        ; 255
uint16-min                       ; 0
uint16-max                       ; 65_535
uint32-min                       ; 0
uint32-max                       ; 4_294_967_295
uint64-min                       ; 0
uint64-max                       ; 18_446_744_073_709_551_615
(= float64-min (- float64-max))  ; true
float32-max                      ; 340_282_350_000_000_000_000_000_000_000_000_000_000.0f
(= float32-min (- float32-max))  ; true
```

### `(uint8 integer)`<br>`(uint16 integer)`<br>`(uint32 integer)`<br>`(uint64 integer)`<br>`(int8 integer)`<br>`(int16 integer)`<br>`(int32 integer)`<br>`(int64 integer)` {#uint8}

Give the integer's lowest bits as a number of that many, so one past the [limits](#limits) starts over from the other end.

```ashly
(uint8 300)                 ; 44
(uint8 -1)                  ; 255
(int8 200)                  ; -56
(uint64 -1)                 ; 18_446_744_073_709_551_615
(int64 0xffffffffffffffff)  ; -1
```

### `(gcd integer...)`<br>`(lcm integer...)` {#gcd}

Give the greatest integer that divides all of them, and the least that all of them divide. Neither is ever below 0. With no integers, `gcd` gives 0 and `lcm` gives 1.

```ashly
(gcd 12 18)    ; 6
(gcd 12 18 4)  ; 2
(lcm 4 6)      ; 12
(lcm 4 -6)     ; 12
(gcd 4 2.0)    ; error: not of type :int: 2.0
```

### `(min value more...)`<br>`(max value more...)` {#min}

Give one of the values as it is, by the order [`sort`](#sort) gives.

```ashly
(min 3 1 2)        ; 1
(max 3 1.5 2)      ; 3
(max '(3 1 2)...)  ; 3
(min "elf" "ant")  ; "ant"
```

### `(clamp value low high)` {#clamp}

Gives `low` when the value is below it, `high` when the value is above it, and the value as it is otherwise. It takes anything [`min`](#min) and [`max`](#min) take, in the order they use. A `low` above `high` is an error.

```ashly
(clamp 300 0 255)         ; 255
(clamp -5 0 255)          ; 0
(clamp 1.0 1 2)           ; 1.0
(clamp "q" "a" "m")       ; "m"
(clamp [300 -5 7] 0 255)  ; [255 0 7]
(clamp 5 3 1)             ; error: low above high: 3, 1
```

### `(lerp from to fraction)` {#lerp}

Gives the point that fraction of the way from one number to the other: `from` at 0, `to` at 1, and the point on the line through them at any other fraction, below 0 and past 1 included. Integers alone give an exact integer. With floats it gives `from` and `to` exactly at the ends, stays between them for every fraction from 0 to 1, and never steps back as the fraction grows.

```ashly
(lerp 0 10 0.25)                        ; 2.5
(lerp 0 10 2)                           ; 20
(lerp -3 -0.9 1.0)                      ; -0.9
(lerp 1.0 2.0 0.2)                      ; 1.2
(map (partial 'lerp 0 100) '(0 0.5 1))  ; (0 50.0 100)
(lerp [0 0 0] [255 128 64] 0.5)         ; [127.5 64.0 32.0]
```

### `(abs number)` {#abs}

Gives a number of the same kind.

```ashly
(abs -3)    ; 3
(abs -3.5)  ; 3.5
```

### `(sign number)` {#sign}

Gives -1, 0 or 1 for a number below, at or above zero, as the kind of number it was given.

```ashly
(sign -7)   ; -1
(sign 0)    ; 0
(sign 2.5)  ; 1.0
```

### `(floor number)`<br>`(ceiling number)`<br>`(round number)` {#floor}

Give a number of the same kind, and leave an integer as it is. `round` takes a half to the even number. Use [`int`](#int) on the result for an integer.

```ashly
(floor 2.7)                     ; 2.0
(ceiling 2.1)                   ; 3.0
(round 2.7)                     ; 3.0
(list (round 2.5) (round 3.5))  ; (2.0 4.0)
(int (round 2.7))               ; 3
```

### `(number string)` {#number}

Gives the number a string reads as, with any spaces around it, or `false` when it reads as anything else. A number is given back as it is.

```ashly
(number "42")                             ; 42
(number " -1.5 ")                         ; -1.5
(number "0xff")                           ; 255
(number "42 elves")                       ; false
(or (number "elf") 0)                     ; 0
(number (take-while 'number "42 elves"))  ; 42
(number 'elf)                             ; error: not of type :number or :string: elf
```

### `(int number)` {#int}

Cuts a float toward zero.

```ashly
(int 2.7)           ; 2
(int -2.7)          ; -2
(int (pow 2.0 70))  ; 1_180_591_620_717_411_303_424
```

### `(float64 number)`<br>`(float32 number)` {#float64}

Gives the nearest `:float64` or `:float32` to a number. A number past the kind's [limits](#limits) is an error.

```ashly
(float64 3)            ; 3.0
(float32 3)            ; 3.0f
(float32 0.1)          ; 0.1f
(float64 0.1f)         ; 0.10000000149011612
(float32 (pow 10 39))  ; error: float out of range: 1_000_000_000_000_000_000_000_000_000_000_000_000_000
```

### `(zero? number)`<br>`(minus? number)`<br>`(plus? number)` {#zero?}

Tell where a number of either kind stands.

```ashly
(zero? 0.0)  ; true
(minus? -2)  ; true
(plus? 0)    ; false
```

### `(even? integer)`<br>`(odd? integer)` {#even?}

Take integers only.

```ashly
(even? 4)    ; true
(odd? 4)     ; false
(even? 2.0)  ; error: not of type :int: 2.0
```

## Kinds of Value {#kinds}

These tell what kind of value you have. `type` names a value's type, and `type?` tests for a type or a group:

```ashly-repl
user> (type "elf")
:string
user> (type? 3 :int)
true
user> (list? ())
true
```

[`(type value)`](#type)
: Its type

[`(type? value type)`](#type?)
: Whether it is of the type, or of a group

[`(type-group name type...)`](#type-group)
: Puts types in a group

[`(group-types group)`](#group-types)
: The types a group holds

[`(type-groups type)`](#type-groups)
: The groups that hold a type

[`(type-group? name)`](#type-group?)
: Whether it is a group

[`(symbol? value)`](#kinds)
: Whether it is a symbol or a keyword

[`(keyword? value)`](#kinds)
: Whether it is a keyword

[`(number? value)`](#kinds)
: Whether it is an integer or a float

[`(int? value)`](#kinds)
: Whether it is an integer

[`(float? value)`](#kinds)
: Whether it is a float

[`(string? value)`](#kinds)
: Whether it is a string

[`(boolean? value)`](#kinds)
: Whether it is `true` or `false`

[`(list? value)`](#kinds)
: Whether it is a list, `()` included

[`(table? value)`](#kinds)
: Whether it is a table

[`(set? value)`](#kinds)
: Whether it is a set

[`(vector? value)`](#kinds)
: Whether it is a vector

[`(alist? value)`](#kinds)
: Whether it is a list of `(key value)` lists

[`(plist? value)`](#kinds)
: Whether it is a list of keys and values in turn

[`(fn? value)`](#kinds)
: Whether it is a function

[`(stream? value)`](#kinds)
: Whether it is a stream

Each takes one value and tells whether it is of a kind.

| Call | True of |
|---|---|
| `(symbol? value)` | A symbol or a keyword |
| `(keyword? value)` | A keyword |
| `(number? value)` | An integer or a float |
| `(int? value)` | An integer |
| `(float? value)` | A float |
| `(string? value)` | A string |
| `(boolean? value)` | `true` or `false` |
| `(list? value)` | A list, `()` included |
| `(table? value)` | A table |
| `(set? value)` | A [set](#sets) |
| `(vector? value)` | A vector |
| `(alist? value)` | A list of `(key value)` lists, or `()` |
| `(plist? value)` | A list of keys and values in turn, such as `(a 1 b 2)`, or `()` |
| `(fn? value)` | A function |
| `(stream? value)` | A [stream](#streams) |

```ashly
(symbol? 'elf)               ; true
(symbol? :elf)               ; true
(int? 1.0)                   ; false
(list? ())                   ; true
(fn? (fn (x) x))             ; true
(fn? (stream '(1)))          ; false
(stream? (stream 3))         ; true
```

### `(type value)` {#type}

Gives `:float32`, `:float64`, `:string`, `:symbol`, `:keyword`, `:boolean`, `:list`, `:table`, `:set`, `:fn` or `:stream`, for [`case`](#case) to choose by, or for a network handle `:socket`, `:listener`, `:udp` or `:websocket`, as [`ashly/net`](@/standard-library.md#net) and [`ashly/websocket`](@/standard-library.md#websocket) have them. Of a [record](#record) it gives its type's symbol. Of a [vector](#vectors) it gives the list `(vector` and the type of what it holds`)`, whatever its length.

Of an integer it gives the narrowest width that holds it, keeping its sign: `:uint8`, `:uint16` or `:uint32` when it is 0 or more, `:int8`, `:int16` or `:int32` when it is below 0, `:int64` for the rest of the 64-bit range, and `:bigint` past it. It never gives `:uint64`, which is a width for vectors and record fields alone. To ask whether a value is an integer of any size, use [`type?`](#type?) with `:int`.

```ashly
(type 42)                                                  ; :uint8
(type -1000)                                               ; :int16
(type (pow 2 63))                                          ; :bigint
(type ())                                                  ; :list
(type 1.5f)                                                ; :float32
(type (vector :uint8 1 2))                                 ; (vector :uint8)
(case (type 2.5) ((:float64 :uint8) 'number) (:string 'text))  ; number
(case (type 'elf) (:string 'text))                         ; error: no case for: :symbol
```

### `(type? value type)` {#type?}

Tells whether the type is the one [`type`](#type) gives of the value, or a [group](#type-group) holding that one. An integer width tells whether an integer fits it, `:uint64` included, and `:bigint` holds the integers past the 64-bit range. A name of neither a type nor a group is an error. [`typecase`](#typecase) chooses by it.

```ashly
(type? 5 :int)                 ; true
(type? 5 :int8)                ; true
(type? 300 :uint8)             ; false
(type? (pow 2 63) :uint64)     ; true
(type? () :table)              ; false
(type? :a :symbol)             ; false
(type? [1 2] '(vector :int64)) ; true
(record rgb (r :uint8))        ; rgb
(type? (rgb :r 5) 'rgb)        ; true
(type? (rgb :r 5) 'hsv)        ; error: not a type: hsv
```

### `(type-group name type...)` {#type-group}

Defining form, at the top of a script only. Puts types in a group, whose name [`type?`](#type?) and [`method`](#method) take as they take a type's. A type may be a record's, one of core's, a vector's or another group, and may be in any number of groups. It has to be defined above. An integer width and `:bigint` are refused, as they are in a [method's](#method) brackets.

Core's own groups are `:int`, of every integer width and `:bigint`, `:float`, of `:float32` and `:float64`, `:number`, of `:int` and `:float`, `:vector`, of every vector's type, `:sequence`, of `:list` and `:vector`, `:collection`, of `:sequence`, `:table`, `:set` and `:string`, and `:series`, of `:collection`, `:int` and `:stream`, every type [`for`](#for) goes over.

```ashly
(record rgb (r :uint8))          ; rgb
(record gray (v :uint8))         ; gray
(type-group pixel rgb gray)      ; pixel
(type-group drawn pixel :string)  ; drawn
(type? (gray :v 5) 'pixel)        ; true
(type? (gray :v 5) 'drawn)        ; true
(type? 2.5 :number)               ; true
(type? [1] :sequence)             ; true
(type? (stream 3) :series)        ; true
(type (gray :v 5))                ; gray
(type-group cold ice)             ; error: not a type: ice
(type-group :number gray)         ; error: core's group, which no file joins: :number
```

### `(group-types group)` {#group-types}

Gives a list of the types and groups put in a group directly, sorted by how they print. The group is written as [`type?`](#type?) takes it, and anything that is no group is an error. `:vector`, which holds every vector's type, gives the vectors of the number types and of each [record type of numbers](#record-vectors) loaded.

```ashly
(group-types :sequence)      ; (:list :vector)
(group-types :collection)    ; (:sequence :set :string :table)
(record rgb (r :uint8))      ; rgb
(record gray (v :uint8))     ; gray
(type-group pixel rgb gray)  ; pixel
(group-types 'pixel)         ; (gray rgb)
(group-types :vector)        ; ((vector :any) (vector :float32) (vector :float64) (vector :int16) (vector :int32) (vector :int64) (vector :int8) (vector :uint16) (vector :uint32) (vector :uint64) (vector :uint8) (vector gray) (vector rgb))
(group-types :list)          ; error: not a type group: :list
```

### `(type-groups type)` {#type-groups}

Gives a list of the groups that hold a type or a group directly, sorted by how they print, and `()` for one in no group. Anything that is no type or group is an error.

```ashly
(type-groups :list)             ; (:sequence)
(type-groups :uint8)            ; (:int)
(type-groups '(vector :uint8))  ; (:vector)
(type-groups :symbol)           ; ()
(type-groups 'list)             ; error: not a type: list
```

### `(type-group? name)` {#type-group?}

Tells whether a name, written as [`type?`](#type?) takes one, is a group, core's or your own. It is false of a type and of anything else. Since [`group-types`](#group-types) refuses what is no group, a walk through groups asks this first.

```ashly
(type-group? :sequence)  ; true
(type-group? :list)      ; false
(record rgb (r :uint8))  ; rgb
(type-group pixel rgb)   ; pixel
(type-group? 'pixel)     ; true
(fn leaves (name)
  (if (type-group? name)
      (chain (map 'leaves (group-types name)))
      (list name)))      ; leaves
(leaves :sequence)       ; (:list (vector :any) (vector :float32) (vector :float64) (vector :int16) (vector :int32) (vector :int64) (vector :int8) (vector :uint16) (vector :uint32) (vector :uint64) (vector :uint8) (vector rgb))
```

Another module's group is joined by writing it with that module's name, so `(type-group their:pixel gray)` puts your type where their functions look. Core's groups are not joined, since a function written for them would meet types it was never written for. What a file puts in groups is replaced when it is loaded again.

## Symbols {#symbols}

These make symbols and keywords from names, so a macro can make the names of what it defines:

```ashly-repl
user> (symbol "Elf-King")
elf-king
user> (keyword "hp")
:hp
```

[`(symbol name)`](#symbol)
: The symbol a name reads as

[`(keyword name)`](#keyword)
: The keyword of a symbol's or a string's name

A symbol is a name used as data, such as `elf` in `'elf`, and is read in lower case. It belongs to core when core has the name and otherwise to the module that reads it, as [Names](#names) explains. A keyword, such as `:elf`, is a symbol of no module that needs no quote.

### `(symbol name)` {#symbol}

Takes a string, a keyword or a symbol, and reads its name as a plain name of the module whose code calls it, so `(symbol "map")` is core's `map` and `(symbol 'dice:double)` is the calling module's own `double`. A string is put in lower case, and is an error when it would read as anything but a plain symbol. With [`join`](#join) a macro makes names for what it defines, and a call its template runs as it expands reads in the macro's module.

```ashly
(symbol "Elf-King")           ; elf-king
(symbol :elf)                 ; elf
(symbol (join '(make- elf)))  ; make-elf
(symbol "42")                 ; error: not a name: "42"

(macro maker (name)
  `(fn ,(symbol (join (list 'make- name))) (age) (list ',name age)))
(maker elf)
(make-elf 300)  ; (elf 300)
```

### `(keyword name)` {#keyword}

Takes a symbol or a string. A keyword is given back as it is, and any other symbol gives the keyword of its name. A string is put in lower case, and is an error when no keyword has that name.

```ashly
(keyword 'elf)        ; :elf
(keyword "Elf-King")  ; :elf-king
(keyword :elf)        ; :elf
(keyword "42")        ; :42
(keyword "elf king")  ; error: not a name: "elf king"
(keyword ":elf")      ; error: not a name: ":elf"
(keyword 42)          ; error: not of type :symbol, :keyword or :string: 42
```

## Strings {#strings}

A string never changes, so the functions here that make one give a new string. `string` writes any values as one:

```ashly-repl
user> (string "hp: " 10)
"hp: 10"
user> (split "a b c")
("a" "b" "c")
user> (join '("a" "b") :separator ", ")
"a, b"
user> (up-case "elf")
"ELF"
```

[`(string value...)`](#string)
: The values as one string

[`(format template value...)`](#format)
: The values written into the template

[`(decimals number count)`](#decimals)
: The number to that many decimals, as a string

[`(pad value :start 0 :end 0 :with " ")`](#pad)
: The value as a string of a width

[`(join series :separator "")`](#join)
: One string of the items

[`(split string :separator " ")`](#split)
: The strings between the separators

[`(up-case string)`](#up-case)
: It in upper case

[`(down-case string)`](#up-case)
: It in lower case

[`(title-case string)`](#title-case)
: It with each word capitalized

[`(fold-case string)`](#fold-case)
: It with case folded away, for comparing

[`(normalize string :form :nfc)`](#normalize)
: It in a Unicode normal form

[`(graphemes string)`](#graphemes)
: The characters a reader sees in it

[`(words string)`](#graphemes)
: Its words

[`(sentences string)`](#graphemes)
: Its sentences

[`(lowercase? string)`](#lowercase?)
: Whether its letters are all in lower case

[`(uppercase? string)`](#lowercase?)
: Whether its letters are all in upper case

[`(alpha? string)`](#alpha?)
: Whether it is all letters

[`(digit? string)`](#alpha?)
: Whether it is all digits

[`(alphanumeric? string)`](#alpha?)
: Whether it is all letters and digits

[`(whitespace? string)`](#alpha?)
: Whether it is all white space

[`(ascii? string)`](#alpha?)
: Whether it is all ASCII

[`(character code-point)`](#character)
: The character of a code point

[`(code string)`](#character)
: The code point of a character

[`(trim string :of false :start true :end true)`](#trim)
: It without the white space around it

[`(encode string)`](#encode)
: Its UTF-8 bytes

[`(decode bytes)`](#encode)
: The string of UTF-8 bytes

[`(print value :end "\n")`](#print)
: Writes it and gives it

A string is text in double quotes, with `\"` for a quote, `\\` for a backslash, `\n` for a newline, which may also be written as itself, and `\u` with four hexadecimal digits for the character of that code point. A string shows each control character but newline and tab by its code point, so showing one never moves your terminal.

```ashly
"caf\u00e9"     ; "café"
(character 27)  ; "\u001b"
```

A raw string, written with `#` before its opening quote, keeps every backslash as it is written, as a [regex pattern](@/standard-library.md#regex) needs. A backslash and the character after it are both kept, so `\"` inside it is a backslash and a quote, and does not end it. Once read it is an ordinary string, and prints as one.

```ashly
#"\d+-\d+"       ; "\\d+-\\d+"
(length #"\d+")  ; 3
(= #"\n" "\\n")  ; true
#"say \"hi\""    ; "say \\\"hi\\\""
```

A string's items are its characters, each a string of one, as [`for`](#for) goes over them. [`nth`](#nth), [`has?`](#has?) and [`distinct`](#distinct) take a string as they take a list, and [`append`](#append) adds text to its end.

```ashly
(nth "elf" 1)          ; "l"
(has? "elf" "f")       ; true
(distinct "hello")     ; "helo"
(append "hp: " 10)     ; "hp: 10"
```

### `(string value...)` {#string}

Gives one string of the values, each in turn. A string stands as it is, a symbol or a keyword as its name, and any other value as it is shown, but for numbers, whose digits are never grouped in a string and whose `:float32` floats have no `f`.

```ashly
(string 'elf)             ; "elf"
(string "HP: " 5 "/" 10)  ; "HP: 5/10"
(string 1_500)            ; "1500"
(string 0.5f)             ; "0.5"
(string '(1 "a"))         ; "(1 \"a\")"
```

### `(format template value...)` {#format}

Gives the template with each directive in it replaced by the next value, written as the directive says. `%s` writes any value whole and on one line, as the REPL shows it but with its digits ungrouped and a `:float32` without its `f`, so a string keeps its quotes and a keyword its colon. `%d` writes an integer, and `%f` a float, with the decimals the REPL shows, or with as many as a `.` and a count say, rounded as [`decimals`](#decimals) rounds them. Neither takes a number of the other kind, so an integer goes to `%f` through [`float64`](#float64). `%x` and `%b` write an integer in hexadecimal and in binary, after a `-` when it is below 0. `%%` writes `%` and `%n` a newline. To write the string out, give it to [`print`](#print).

A width after the `%` fills with spaces at the start, or with zeros after the sign when it starts with `0`. A `,` after the `%` groups the digits of `%d` and `%f` by thousands. A directive without a value, a value left over and a value of the wrong kind are errors.

```ashly
(format "%s" "hi")            ; "\"hi\""
(format "%s" :keyword)        ; ":keyword"
(format "%05d" -42)           ; "-0042"
(format "%.2f" 3.14159)       ; "3.14"
(format "%,.2f" 1234567.891)  ; "1,234,567.89"
(format "%x" 255)             ; "ff"
(format "%b" 15)              ; "1111"
(format "%d%%" 50)            ; "50%"
(format "%d and %d" 1)        ; error: no value for: %d
(format "%.2f" 3)             ; error: not of type :float: 3
```

### `(decimals number count)` {#decimals}

Gives a string of the number rounded to that many decimals.

```ashly
(decimals 3.14159 2)  ; "3.14"
(decimals 2 2)        ; "2.00"
(decimals 2.71 0)     ; "3"
```

### `(pad value :start 0 :end 0 :with " ")` {#pad}

Gives what [`string`](#string) does, filled up at the start to the first width and then at the end to the second. One that is wider already stays as it is. `:with` is the character to fill with.

```ashly
(pad 7 :start 3)            ; "  7"
(pad "elf" :end 6)          ; "elf   "
(pad 7 :start 2 :with "0")  ; "07"
(pad "elf-king" :end 6)     ; "elf-king"
```

### `(join series :separator "")` {#join}

Takes a [series](#series), and gives one string of each item as [`string`](#string) gives it, with the separator between them.

```ashly
(join '(1 2 3) :separator "-")  ; "1-2-3"
(join (list "HP: " 5 "/" 10))   ; "HP: 5/10"
(join 3 :separator ", ")        ; "0, 1, 2"
(join '(1) :separator 5)        ; error: not of type :string: 5
```

### `(split string :separator " ")` {#split}

Gives a list of the strings between the separators, empty ones included, so [`join`](#join) undoes it.

```ashly
(split "the elf king")                 ; ("the" "elf" "king")
(split "a,b,,c" :separator ",")        ; ("a" "b" "" "c")
(remove 'empty? (split " the  elf "))  ; ("the" "elf")
(split "elf" :separator "")            ; error: nothing to split at: ""
```

### `(up-case string)`<br>`(down-case string)` {#up-case}

Give the string in upper case and in lower case.

```ashly
(up-case "Élan")    ; "ÉLAN"
(down-case "Élan")  ; "élan"
(up-case 'elf)      ; error: not of type :string: elf
```

### `(title-case string)` {#title-case}

Gives the string with the first letter of each word in upper case. The other letters stay as they are.

```ashly
(title-case "the elf-king's hall")   ; "The Elf-King's Hall"
(title-case "McCoy at NASA")         ; "McCoy At NASA"
(title-case (down-case "ELF KING"))  ; "Elf King"
```

### `(fold-case string)` {#fold-case}

Gives the string with its case folded as Unicode folds it for comparing, so two strings that differ only in case fold to equal strings. Sorting by it puts words in order without regard to case. An accent can be written as one character or as a letter and a mark, so compare text from different places after [`normalize`](#normalize).

```ashly
(fold-case "Straße")                           ; "strasse"
(= (fold-case "ELF") (fold-case "elf"))        ; true
(sort '("orc" "Elf" "elf") :by 'fold-case)     ; ("Elf" "elf" "orc")
```

### `(normalize string :form :nfc)` {#normalize}

Gives the string in one of Unicode's normal forms, so text that looks the same is written the same. `:nfc` puts each letter and its accents together where one character holds them, and `:nfd` takes them apart. `:nfkc` and `:nfkd` also write compatibility characters, such as the ligature `ﬁ`, as the plain characters they stand for.

```ashly
(length "e\u0301")                    ; 2
(length (normalize "e\u0301"))        ; 1
(length (normalize "é" :form :nfd))   ; 2
(normalize "ﬁre" :form :nfkc)         ; "fire"
(normalize "elf" :form :nfx)          ; error: not a normal form: :nfx
```

### `(graphemes string)`<br>`(words string)`<br>`(sentences string)` {#graphemes}

Give a list of the string's pieces, cut where Unicode's rules for text put their bounds. `graphemes` gives what a reader sees as one character each, such as a letter with the accents written after it or an emoji made of several. `words` gives the words alone, leaving out the spaces and punctuation between them. `sentences` gives each sentence with the space after it, so joining them gives the string back. Unicode keeps no list of abbreviations, so a sentence ends after `Mr.` too.

```ashly
(graphemes "noe\u0308l")                 ; ("n" "o" "ë" "l")
(length (graphemes "noe\u0308l"))        ; 4
(words "The elf-king's 3.5 swords!")     ; ("The" "elf" "king's" "3.5" "swords")
(sentences "Run! The orcs are here.")    ; ("Run! " "The orcs are here.")
(words 'elf)                             ; error: not of type :string: elf
```

### `(lowercase? string)`<br>`(uppercase? string)` {#lowercase?}

Tell whether the string has a letter of that case and none of the other.

```ashly
(lowercase? "elf-king 3")  ; true
(lowercase? "Elf")         ; false
(uppercase? "E")           ; true
(uppercase? "42")          ; false
```

### `(alpha? string)`<br>`(digit? string)`<br>`(alphanumeric? string)`<br>`(whitespace? string)`<br>`(ascii? string)` {#alpha?}

Tell whether every character is of a kind. Of an empty string only `ascii?` is true.

```ashly
(alpha? "élan")                           ; true
(alpha? "elf-king")                       ; false
(digit? "42")                             ; true
(alphanumeric? "elf42")                   ; true
(whitespace? " \n")                       ; true
(ascii? "élan")                           ; false
(number (take-while 'digit? "42 elves"))  ; 42
```

### `(character code-point)`<br>`(code string)` {#character}

`character` gives the string of the one character a Unicode code point stands for, and `code` gives the code point of a string of one character, so each undoes the other. A code point is an integer from 0 to `0x10FFFF`, leaving out the surrogates from `0xD800` to `0xDFFF`. An accent written as a mark of its own after its letter is a character of its own, so `code` refuses the two together.

These are how a script reads text in encodings other than UTF-8 from bytes, as [`/file`](@/standard-library.md#file) gives them. A Latin-1 byte is its own code point, and the bytes of UTF-16 combine into one with [`/bits`](@/standard-library.md#bits). UTF-8 is read by [`decode`](#encode).

```ashly
(character 233)                       ; "é"
(code "é")                            ; 233
(map 'code "Elf")                     ; (69 108 102)
(join (map 'character [69 108 102]))  ; "Elf"
(character 0xd800)                    ; error: not a code point: 55_296
(code "elf")                          ; error: not a string of one character: "elf"
```

### `(trim string :of false :start true :end true)` {#trim}

Gives the string without the white space at its start and end. `:of` is a function that tells which characters to leave out instead. Give `:start` or `:end` as `false` to keep that side as it is.

```ashly
(trim "  elf king  ")              ; "elf king"
(trim "  elf  " :end false)        ; "elf  "
(trim "--elf-king-" :of (is "-"))  ; "elf-king"
(trim 'elf)                        ; error: not of type :string: elf
```

### `(encode string)`<br>`(decode bytes)` {#encode}

`encode` gives the string's UTF-8 bytes as a `:uint8` [vector](#vectors), and `decode` gives the string such bytes spell, so each undoes the other. Bytes that are not UTF-8 are an error, so text in another encoding is never read as the wrong characters.

```ashly
(encode "é")                          ; [195 169]
(decode (vector :uint8 104 105))      ; "hi"
(decode (encode "elf-king"))          ; "elf-king"
(decode (vector :uint8 255))          ; error: not valid UTF-8: [255]
(decode [104 105])                    ; error: not of type (vector :uint8): [104 105]
```

### `(print value :end "\n")` {#print}

Writes a value as [`string`](#string) gives it, then the string `:end`. It gives the value back, so it can stand around any part of an expression to show what that gives. On a screen, a printed list is broken over lines as a result is, and the REPL shows up to 10,000 characters of what one entry prints. When the runner's output goes to a file or another program, all of it is written, so `ashly corpus.ash > corpus.txt` keeps everything a script prints. [`os:print-error`](@/standard-library.md#print-error) writes to standard error instead.

```ashly
(print (join (list "HP: " 5)))  ; prints HP: 5
(print '(1 "a"))                ; prints (1 "a")
(+ 1 (print (* 2 3)))           ; prints 6, gives 7
(for (n 3) (print n :end " "))  ; prints 0 1 2
(print 5 :end 1)                ; error: not of type :string: 1
```

## Lists {#lists}

A list is `()`, or a first element and the list of the rest. These build lists and take them apart:

```ashly-repl
user> (cons 1 '(2 3))
(1 2 3)
user> (first '(1 2 3))
1
user> (rest '(1 2 3))
(2 3)
user> (range 1 5)
(1 2 3 4 5)
```

[`(cons value list)`](#cons)
: The list with a value in front

[`(first list)`](#first)
: Its first element

[`(rest list)`](#first)
: The list without its first element

[`(list value...)`](#list)
: A list of the values

[`(listed value)`](#listed)
: The value if it is a list, or a list of it

[`(append sequence value...)`](#append)
: The sequence with elements at its end

[`(nth sequence index)`](#nth)
: The element at an index

[`(put-nth sequence index value)`](#put-nth)
: The sequence with the element at an index replaced

[`(range first last :by 1)`](#range)
: The integers from one to another

[`(repeat value)`](#repeat)
: The value again and again, without end

[`(produce form)`](#produce)
: The form's value, evaluated again for each item, without end

[`(zip series more...)`](#zip)
: Rows of one item from each

[`(interleave series more...)`](#interleave)
: One item from each in turn

[`(distinct series)`](#distinct)
: The list, vector, string or stream without repeats

A list never changes once made. A function that adds to one or leaves something out gives another list.

### `(cons value list)` {#cons}

Puts a value in front of a list.

```ashly
(cons 1 '(2 3))  ; (1 2 3)
(cons 1 2)       ; error: not of type :list: 2
```

### `(first list)`<br>`(rest list)` {#first}

Take a list apart. Both are errors for `()`.

```ashly
(first '(1 2 3))  ; 1
(rest '(1 2 3))   ; (2 3)
(rest '(1))       ; ()
(first ())        ; error: first of ()
```

### `(list value...)` {#list}

Makes a list of its arguments.

```ashly
(list 1 (+ 1 1) 'a)  ; (1 2 a)
(list)               ; ()
```

### `(listed value)` {#listed}

Gives a list back as it is, and a list of any other value.

```ashly
(listed 5)     ; (5)
(listed '(5))  ; (5)
(listed ())    ; ()
```

### `(append sequence value...)` {#append}

Adds each value as one element at the end of a list or a vector, which keeps its type, so a vector of numbers takes numbers alone. The elements of another are added by [spreading](#spread) it, and a list of lists is joined by [`chain`](#chain). Of a [set](#sets) it adds each value as a member at the end, and one already there keeps its place. Of a string it adds each value's text, as [`string`](#string) writes it. A string that nothing else holds grows in place, so a loop building one copies nothing.

```ashly
(append '(a b) 'c)             ; (a b c)
(append '(a) '(b c))           ; (a (b c))
(append '(a) '(b c)... 'd)     ; (a b c d)
(append (vector :uint8 1 2) 3) ; [1 2 3]
(append [1] [2 3]...)          ; [1 2 3]
(append #{a b} 'c 'a)          ; #{a b c}
(append "hp: " 10 "/" 12)      ; "hp: 10/12"
(append [1] [2 3])             ; error: not of type :number: [2 3]
(append {a 1} 'b)              ; error: not of type :sequence, :set or :string: {a 1}
```

### `(nth sequence index)` {#nth}

Counts from 0. An index the sequence does not reach is an error. Of a vector it gives what [`get`](#get) does, and of a string the character there, as a string of one.

```ashly
(nth '(a b c) 1)  ; b
(nth [5 6] 1)     ; 6
(nth "elf" 2)     ; "f"
(nth '(a) 3)      ; error: no such element: 3
```

### `(put-nth sequence index value)` {#put-nth}

Gives the sequence with the value in the place of the element [`nth`](#nth) finds. Of a list it copies the elements before that one and shares those after it, and of a vector it gives what [`put`](#put) does.

```ashly
(put-nth '(a b c) 1 'x)  ; (a x c)
(put-nth [1 2 3] 1 9)    ; [1 9 3]
(put-nth '(a) 1 'x)      ; error: no such element: 1
```

### `(range first last :by 1)` {#range}

Gives a list of the integers from the first to the last, both included, `:by` apart. A negative step counts down, and a range that leads away from its last is `()`.

```ashly
(range 1 5)         ; (1 2 3 4 5)
(range 3 8 :by 2)   ; (3 5 7)
(range 5 1 :by -2)  ; (5 3 1)
(range 5 1)         ; ()
```

### `(repeat value)` {#repeat}

Gives a [stream](#streams) of the value, whatever it is, again and again without end. [`take`](#take) gives as many as you want, and [`collect`](#collect) makes them a list. For a vector of copies, use [`fill`](#fill). To evaluate a form again for each item, use [`produce`](#produce). To go around a series' items, use [`cycle`](#cycle).

```ashly
(collect (take (repeat 0) 3))       ; (0 0 0)
(collect (take (repeat '(a b)) 2))  ; ((a b) (a b))
(collect (zip '(x y) (repeat 0)))   ; ((x 0) (y 0))
(join (take (cycle "-") 5))         ; "-----"
```

### `(produce form)` {#produce}

Macro. Gives a [stream](#streams) without end that evaluates the form for each item asked of it, and gives its value. [`take`](#take) gives as many as you want, and [`collect`](#collect) makes them a list. The form runs inside the stream when an item is asked for, so it sets the variables around it, and a [`return`](#block) in it leaves only a block still running then.

```ashly
(let ((n 0)) (collect (take (produce (set n (+ n 1))) 4)))           ; (1 2 3 4)
(let ((g (stream '(x y z)))) (collect (take (produce (next g)) 2)))  ; (x y)
(let (((a b) (collect (take (produce 5) 2)))) (+ a b))               ; 10
```

### `(zip series more...)` {#zip}

Goes over the first as [`for`](#for) would, with the others beside it. A list, a vector, a table or a [stream](#streams) among those is gone over too, and anything else repeats, strings and numbers included. Gives a list of rows, as many as the shortest has items, or a stream of them when the first is one.

```ashly
(zip '(a b) '(1 2 3))    ; ((a 1) (b 2))
(zip '((a 1) (b 2))...)  ; ((a b) (1 2))
(zip '(a b) 0)           ; ((a 0) (b 0))
(zip "elf" "!")          ; (("e" "!") ("l" "!") ("f" "!"))
(zip '(a b) (stream 9))  ; ((a 0) (b 1))
```

### `(interleave series more...)` {#interleave}

Takes what [`zip`](#zip) does and gives the next from each in turn, all in one of the kind of the first. An integer gives a list.

```ashly
(interleave '(1 2 3) '(4 5 6))    ; (1 4 2 5 3 6)
(interleave '("elf" "orc") ", ")  ; ("elf" ", " "orc" ", ")
(interleave "foo" "bar")          ; "fbarobarobar"
(interleave {a 1 b 2} {c 3 d 4})  ; {a 1 c 3 b 2 d 4}
```

### `(distinct series)` {#distinct}

Keeps the first of the items equal to each other, in their order, of a list, a vector, a string or a [stream](#streams). Of a stream it gives a stream, which asks for items until it finds one not given before, so it never asks for more than it needs.

```ashly
(distinct '(1 2 1 (3) (3)))                           ; (1 2 (3))
(distinct (vector :uint8 3 1 3))                      ; [3 1]
(distinct "hello")                                    ; "helo"
(collect (take (distinct (cycle '(a b a c))) 3))      ; (a b c)
```

## Going Over a Series {#series}

These take a function, then a series, and call the function on each item, so they work on every kind of series alike:

```ashly-repl
user> (map (fn (x) (* x 10)) '(1 2 3))
(10 20 30)
user> (reduce '+ '(1 2 3) 0)
6
user> (find 'even? '(1 3 4 5))
4
user> (count 'odd? 10)
5
```

[`(map function series)`](#map)
: A list of what the function gives

[`(reduce function series start)`](#reduce)
: One value made of the items

[`(filter function series)`](#filter)
: The items the function accepts

[`(remove function series)`](#filter)
: The items the function does not accept

[`(count function series)`](#count)
: How many the function accepts

[`(find function series)`](#find)
: The first item the function accepts

[`(position function series)`](#position)
: Where the first item the function accepts is

[`(any? function series)`](#any?)
: Whether the function accepts any

[`(every? function series)`](#any?)
: Whether the function accepts all

[`(take-while function series)`](#take-while)
: The items before the first not accepted

[`(drop-while function series)`](#take-while)
: The items from the first not accepted on

[`(take-until function series)`](#take-while)
: The items up to and with the first accepted

[`(drop-until function series)`](#take-while)
: The items after the first accepted

[`(separate function series)`](#separate)
: The items the function accepts, and the others

[`(partition series count :even false)`](#partition)
: Groups of so many of the items

[`(chain series)`](#chain)
: The items of the series it holds

[`(flatten series)`](#flatten)
: The items, with every list among them opened

These take a function of one argument and then a series. They call the function on each item in order. Given a [stream](#streams), `map`, `filter` and `remove` give another, and call the function only as its items are asked for.

### `(map function series)` {#map}

Gives a list of the function's values.

```ashly
(map 'abs '(-1 2 -3))                   ; (1 2 3)
(map (fn (n) (* n n)) 4)                ; (0 1 4 9)
(map (fn ((_ value)) value) {a 1 b 2})  ; (1 2)
```

### `(reduce function series start)` {#reduce}

Calls the function, which takes two arguments, with the start and the first item, then with what it gave and the next item, to the end. Gives the last result, or the start when there are no items.

```ashly
(reduce '+ '(1 2 3) 0)                     ; 6
(reduce '+ () 0)                           ; 0
(reduce (fn (made x) (cons x made)) 3 ())  ; (2 1 0)
```

### `(filter function series)`<br>`(remove function series)` {#filter}

Give the items the function gives anything but `false` for, or the others, as the kind of series given: a table of a table, a set of a set and a string of a string.

```ashly
(filter 'even? '(1 2 3 4))                       ; (2 4)
(remove 'even? '(1 2 3 4))                       ; (1 3)
(filter (fn ((_ value)) (> value 1)) {a 1 b 2})  ; {b 2}
(remove (fn (c) (= c "l")) "elf")                ; "ef"
```

### `(count function series)` {#count}

Counts the items the function gives anything but `false` for.

```ashly
(count 'even? '(1 2 3 4))  ; 2
```

### `(find function series)` {#find}

Stops at the first and gives it, or gives `false` when there is none.

```ashly
(find 'even? '(1 2 3 4))                       ; 2
(find 'even? '(1 3))                           ; false
(find (fn ((_ value)) (> value 1)) {a 1 b 2})  ; (b 2)
```

### `(position function series)` {#position}

Stops at the first item the function accepts and gives how many come before it, or gives `false` when there is none. [`is`](#is) makes a function that accepts one value.

```ashly
(position 'even? '(1 3 4 6))    ; 2
(position 'even? '(1 3))        ; false
(position (is "-") "elf-king")  ; 3
```

### `(any? function series)`<br>`(every? function series)` {#any?}

Stop as soon as they know. Of nothing, `any?` is `false` and `every?` is `true`.

```ashly
(any? 'even? '(1 2 3))    ; true
(every? 'even? '(1 2 3))  ; false
(every? 'even? ())        ; true
```

### `(take-while function series)`<br>`(drop-while function series)`<br>`(take-until function series)`<br>`(drop-until function series)` {#take-while}

Split the series in two, and give the part before or the part after, as the kind of series given. `while` splits before the first item the function does not accept, and `until` after the first it does.

```ashly
(take-while 'even? '(2 4 5 6))              ; (2 4)
(drop-while 'even? '(2 4 5 6))              ; (5 6)
(take-until 'odd? '(2 4 5 6))               ; (2 4 5)
(drop-until 'odd? '(2 4 5 6))               ; (6)
(take-until (fn (c) (= c " ")) "elf king")  ; "elf "
```

### `(separate function series)` {#separate}

Gives a list of two: what [`filter`](#filter) would give, and what `remove` would. The function is called once on each item.

```ashly
(separate 'even? '(1 2 3 4))                       ; ((2 4) (1 3))
(separate (fn ((_ value)) (> value 1)) {a 1 b 2})  ; ({b 2} {a 1})
```

### `(partition series count :even false)` {#partition}

Gives a list of groups of so many items each, in order: tables of a table, strings of a string, vectors of a vector and lists of anything else. The last holds what is left over, unless `:even` is anything but `false`. Of a [stream](#streams) it gives a stream of groups.

```ashly
(partition '(1 2 3 4 5 6) 4)             ; ((1 2 3 4) (5 6))
(partition '(1 2 3 4 5 6) 4 :even true)  ; ((1 2 3 4))
(partition {a 1 b 2 c 3} 2)              ; ({a 1 b 2} {c 3})
(partition "abcde" 2)                    ; ("ab" "cd" "e")
(partition '(1 2) 0)                     ; error: count below 1: 0
```

### `(chain series)` {#chain}

Goes over each of the items in turn, and gives a list of all that is in them. An integer among them is an error. Of a [stream](#streams), or of a list that holds one, it gives a stream.

```ashly
(chain '((1 2) () (3 (4))))             ; (1 2 3 (4))
(chain '("ab" [1 2]))                   ; ("a" "b" 1 2)
(chain {a 1 b 2})                       ; (a 1 b 2)
(chain (map 'reverse (partition 6 4)))  ; (3 2 1 0 5 4)
(chain '((1 2) 3))                      ; error: not of type :collection or :stream: 3
```

### `(flatten series)` {#flatten}

Gives a list of the items with each list among them, however deep, opened into its elements. Only lists are opened. Of a [stream](#streams) it gives a stream.

```ashly
(flatten '(1 (2 (3 ())) 4))   ; (1 2 3 4)
(flatten '("ab" ({a (1)})))   ; ("ab" {a (1)})
```

## Streams {#streams}

A stream gives its items one at a time, as they are asked for. These make one and read from it:

```ashly-repl
user> (collect (stream "abc"))
("a" "b" "c")
user> (next (stream '(x y)))
x
```

[`(stream source)`](#stream)
: A stream calling a function, or of a series' items

[`(collect series :as ())`](#collect)
: A list, a vector or a table of the items

[`(next stream)`](#next)
: Its next item

[`(cycle series)`](#cycle)
: Its items again and again, without end

A stream is a value of its own type that gives the next item each time it is called. [`stream`](#stream) makes one from a function of one argument, which gives that argument back when there is no more. A function itself is no stream, and giving one where a series is wanted is an error. [`for`](#for) goes over a stream, and so does every function that goes over a series, each passing it a value of its own as the end.

Nothing runs until an item is asked for, so a stream can go on forever, and it can be gone over once. A stream prints as the [function](#fn-value) it calls does, such as `#[stream in map]` for one [`map`](#map) made.

```ashly
(fn counter (last)
  (let ((n 0))
    (stream (fn (end) (if (< n last) (set n (+ n 1)) end)))))
(let ((g (counter 2)))
  (list (call g 'done) (call g 'done) (call g 'done)))           ; (1 2 done)
(join (counter 3) :separator "-")                                ; "1-2-3"
(find 'even? (counter 1000000))                                  ; 2
```

A chain of series functions begun with a stream gives a stream at each step, so no list is made between the steps. [`collect`](#collect) at its end makes the list, vector or table you ask for. Each item then goes through every step as it is asked for, which saves the memory of the lists between steps but takes longer than going over lists.

```ashly
(collect (map (fn (x) (* x x)) (filter 'odd? (stream 10))) :as (vector :int64)) ; [1 9 25 49 81]
```

### `(stream source)` {#stream}

Makes a stream from a function of one argument, or from a [series](#series), giving its items one at a time without making a list of them. The function is called for each item with a value standing for the end, and gives the next item, or that value once there are no more. A stream is given back as it is.

```ashly
(let ((n 0))
  (collect (stream (fn (end) (if (< n 3) (set n (+ n 1)) end)))))  ; (1 2 3)
(let ((g (stream '(a b))))
  (list (call g 0) (call g 0) (call g 0)))                         ; (a b 0)
(stream (fn (a b) a))                                              ; error: not a function of one argument: #[function]
```

### `(collect series :as ())` {#collect}

Gives a list of a series' items, or a [vector](#vectors), a [table](#mappings) or a [set](#sets) of them when `:as` is an empty one. A vector takes the type of the one given, as `(vector :uint8)` or `(vector 'pixel)` for [records](#record-vectors), and its items go in as [`append`](#append) adds them. `[]` gathers them into a vector of `:any`. A table takes `(key value)` lists, as going over a table gives them, and a later key's value replaces an earlier one's. A set holds each item once, in the place it first came. A series already of that kind is given back as it is. To gather from a stream that never ends, [`take`](#take) as many items as you want first, since `take` asks a stream for no more.

```ashly
(collect (map 'abs (stream '(-1 2 -3))))          ; (1 2 3)
(collect 3)                                       ; (0 1 2)
(collect (take (stream (always 0)) 2))            ; (0 0)
(collect (take (repeat 0) 4) :as (vector :uint8)) ; [0 0 0 0]
(collect (zip '(a b a) '(1 2 3)) :as {})          ; {a 3 b 2}
(collect '(b a b) :as #{})                        ; #{b a}
(collect '(1 2) :as [1 2])                        ; error: not empty: [1 2]
```

### `(next stream)` {#next}

Gives the stream's next item. A stream with no more, and anything that is no stream, are errors. A list has no place to remember how far it was read, so make a stream of it first.

```ashly
(let ((g (stream '(a b))))
  (list (next g) (next g)))  ; (a b)
(next (stream ()))           ; error: no next item: #[stream in stream]
(next '(a b))                ; error: not of type :stream: (a b)
```

### `(cycle series)` {#cycle}

Gives a stream that goes around the items of a series without end, starting over from the first each time they run out. Use [`drop`](#drop) to choose where it starts and [`take`](#take) to choose how many items you keep. A table's items are its `(key value)` lists, and an integer counts up to itself again. A stream given to `cycle` is asked for its items until it ends, and `cycle` keeps them to go around again. An empty series gives a stream that has already ended.

```ashly
(collect (take (cycle '(a b c)) 7))             ; (a b c a b c a)
(collect (take (drop (cycle '(a b c d)) 1) 4))  ; (b c d a)
(join (take (cycle "ab") 5))                    ; "ababa"
(collect (take (cycle 2) 5))                    ; (0 1 0 1 0)
(collect (cycle ()))                            ; ()
(cycle 'a)                                      ; error: not of type :series: a
```

## Mappings {#mappings}

A table holds values by key, and so does a list of keys and values. These read and build both, and give a new mapping where they seem to change one:

```ashly-repl
user> (const stats {hp 10 mp 3})
stats
user> (get stats 'hp)
10
user> (put stats 'hp 5)
{hp 5 mp 3}
user> (keys stats)
(hp mp)
user> (get '(:size 3 :color red) :color)
red
```

[`{[key value]...}`](#literal)
: A table, written out

[`(table [key value]...)`](#table)
: A table of keys and values

[`(put holder key more... value)`](#put)
: The holder with the value at a key, or further in

[`(with mapping more...)`](#with)
: The first mapping with the others' keys added or replaced

[`(without mapping key...)`](#without)
: The mapping without keys

[`(only mapping key...)`](#only)
: The mapping with those keys alone

[`(get holder key more...)`](#get)
: The value at a key, or further in by more keys

[`(get-each holder key...)`](#get-each)
: A list of the values at keys

[`(has-key? holder key more...)`](#has-key?)
: Whether `get` would find the last key

[`(pairs holder)`](#pairs)
: A list of its (key value) lists

[`(keys holder)`](#pairs)
: A list of its keys

[`(values holder)`](#pairs)
: A list of its values

A table holds values by key, in the order its keys were added, and finds one as fast in a large table as in a small one. A key is a symbol, keyword, number, string, `true`, `false` or `()`, and a value is anything. A table never changes once made. One of up to 16 keys is kept as a plain array, so small tables are quick to make and go over.

Some functions also read a list as a mapping. These are the three shapes a mapping has:

| Mapping | Written | Its keys |
|---|---|---|
| Table | `{a 1 b 2}` | Those above. |
| List of keys and values in turn | `(a 1 b 2)` | Those above. |
| List of pairs | `((a 1) (b 2))` | Anything, lists included. |

A list whose first element is a list is a list of pairs, and any other holds keys and values in turn. In a list, the first entry of a key is the one found.

### `{[key value]...}` {#literal}

Keys are written bare and never evaluated. Values are evaluated in order. A key named twice is refused.

```ashly
{elf 1 orc (+ 1 1)}  ; {elf 1 orc 2}
{}                   ; {}
```

### `(table [key value]...)` {#table}

Takes keys and values in turn. A key given twice takes its last value.

```ashly
(table 'elf 1 'orc 2)              ; {elf 1 orc 2}
(table '(a 1 b 2)...)              ; {a 1 b 2}
(table (chain '((a 1) (b 2)))...)  ; {a 1 b 2}
(table 'a 1 'b)                    ; error: no value for key: b
```

### `(put holder key more... value)` {#put}

Takes what [`get`](#get) does and gives it with the value under the key, which takes the place it had or else the last. It is what [`with`](#with) gives for a mapping of that key alone, so a list keeps each key once. `()` is an error, as a list of no shape.

A record's keys are its fields' names as keywords, such as `:hp`, and no others. A vector's positions are its keys. A vector of `:any` takes any value at one, another vector included, and a vector of numbers takes numbers. A vector put into one of numbers has its numbers go one after another from the position on, so with [`slice`](#slice) it copies any part of one into another. The positions have to be there, and [`append`](#append) adds to the end.

The value is the last argument. With more than one key, it is put in what the keys before the last lead to, which have to be there, and the whole is given with that changed.

What is given stays as it was. When nothing else holds a table, a vector or a record, its place is used for the new one, so a loop that sets a variable to one made from its own value copies nothing. It holds for what is changed further in too. `put-nth`, `append` and `with` do the same. A change of one key, element or end of a table, vector, set or string that something else holds uses its place as well, and whatever held it still sees it as it was.

```ashly
(put {a 1 b 2} 'a 9)                       ; {a 9 b 2}
(put '(:size 3) :color 'red)               ; (:size 3 :color red)
(put '((a 1) (b 2)) 'b 9)                  ; ((a 1) (b 9))
(put {a {b 1}} 'a 'b 9)                    ; {a {b 9}}
(put {a {b [1 2]}} '(a b)... 0 9)          ; {a {b [9 2]}}
(put [1 2 3] 0 9)                          ; [9 2 3]
(put [1 2 3 4 5] 2 [42 43])                ; [1 2 42 43 5]
(put [0 0 0] 1 (slice [5 6 7 8] :from 2))  ; [0 7 8]
(let ((v [1 2])) (list (put v 0 9) v))     ; ([9 2] [1 2])
(put [1 2] 2 9)                            ; error: no such element: 2
(put (vector :uint8 1) 0 300)              ; error: out of range for uint8: 300
(put {a 1} 'z 'b 9)                        ; error: no such key: z
```

### `(with mapping more...)` {#with}

Merges mappings of one shape and gives one of that shape. Keys are added or replaced, one mapping after another, so the last to hold a key gives its value. A replaced key keeps its place, and the result holds each key once.

Of a [record](#record) and tables it gives the record with the tables' values in the fields their keys name.

An empty list is of either list shape, so the first list with anything in it decides. To add one computed key, use [`put`](#put).

```ashly
(with {a 1 b 2} {c 3 a 4})   ; {a 4 b 2 c 3}
(with '(a 1) '(b 2) '(a 3))  ; (a 3 b 2)
(with '((a 1)) '((b 2)))     ; ((a 1) (b 2))
(with () '((a 1)))           ; ((a 1))
(with {} '({a 1} {b 2})...)  ; {a 1 b 2}
(with {a 1} '(b 2))          ; error: not of type :table: (b 2)
(with '(a 1) '((b 2)))       ; error: not a key: (b 2)
```

### `(without mapping key...)` {#without}

Gives the mapping without any entry of the keys, in the same shape. A key that is not there is no error. Of a [set](#sets) it drops the members given.

```ashly
(without {a 1 b 2 c 3} 'a 'c)       ; {b 2}
(without '(a 1 b 2 a 3) 'a)         ; (b 2)
(without '((a 1) (b 2)) '(a c)...)  ; ((b 2))
(without #{a b c} 'b 'z)            ; #{a c}
```

### `(only mapping key...)` {#only}

Gives the mapping with every entry of those keys and no other, in the same shape and order. It keeps what [`without`](#without) takes out. A key that is not there is no error. Of a [set](#sets) it keeps the members given, in the set's order.

```ashly
(only {a 1 b 2 c 3} 'c 'a)       ; {a 1 c 3}
(only '(a 1 b 2 a 3) 'a)         ; (a 1 a 3)
(only '((a 1) (b 2)) '(b z)...)  ; ((b 2))
(only #{a b c} 'c 'a 'z)         ; #{a c}
```

### `(get holder key more...)` {#get}

Takes a mapping, a vector or a record. A key that is not there is an error. Ask [`has-key?`](#has-key?) first when it may not be. A vector's positions, counted from 0, are its keys here, as they are to [`get-each`](#get-each) and `has-key?`, and a [record's](#record) are its fields' names as keywords.

With more than one key, each goes on from the value the one before it gave.

```ashly
(get {a 1 b 2} 'b)                          ; 2
(get '(:size 3 :color red) :color)          ; red
(get '(((0 1) wall) ((1 1) floor)) '(1 1))  ; floor
(get [10 20 30] 1)                          ; 20
(get {a {b [10 20 30]}} 'a 'b 2)            ; 30
(get {a {b 1}} '(a b)...)                   ; 1
(get {a 1} 'z)                              ; error: no such key: z
```

### `(get-each holder key...)` {#get-each}

Looks up each key as [`get`](#get) does and gives a list of the values, in the order of the keys. A key that is not there is an error. With [`let`](#let) it takes a mapping or a record apart.

```ashly
(get-each {a 1 b 2 c 3} 'c 'a)  ; (3 1)
(let (((name hp) (get-each {hp 5 name "Elf"} 'name 'hp)))
  (list name hp))               ; ("Elf" 5)
(get-each {a 1} 'a 'z)          ; error: no such key: z
```

### `(has-key? holder key more...)` {#has-key?}

Is `true` when `get` would find the last key, and `false` too when one before it is missing.

```ashly
(has-key? {a 1} 'a)               ; true
(has-key? '(:color :size) :size)  ; false
(has-key? {a {b 1}} 'a 'b)        ; true
(has-key? {a {b 1}} 'z 'b)        ; false
```

### `(pairs holder)`<br>`(keys holder)`<br>`(values holder)` {#pairs}

Take a mapping or a record and give one element for each entry, in order. A list is read to its end, so one that is no mapping is an error.

```ashly
(pairs {a 1 b 2})      ; ((a 1) (b 2))
(pairs '(a 1 b 2))     ; ((a 1) (b 2))
(keys '((a 1) (b 2)))  ; (a b)
(values {a 1 b 2})     ; (1 2)
(keys '(a 1 b))        ; error: no value for key: b
```

### From one mapping to another {#conversions}

| From | To a table | To a list of pairs | To keys and values in turn |
|---|---|---|---|
| Table |  | `(pairs x)` | `(chain (pairs x))` |
| List of pairs | `(table (chain x)...)` |  | `(chain x)` |
| Keys and values in turn | `(table x...)` | `(pairs x)` |  |

## Sets {#sets}

A set holds values once each, in the order they were first added, and tells whether it holds one as fast in a large set as in a small one:

```ashly-repl
user> (const seen #{elf orc})
seen
user> (has? seen 'orc)
true
user> (append seen 'troll 'elf)
#{elf orc troll}
user> (union seen #{orc goblin})
#{elf orc goblin}
user> (difference seen #{orc})
#{elf}
```

[`#{member...}`](#set-literal)
: A set, written out

[`(set-of member...)`](#set-of)
: A set of the members

[`(union set more...)`](#union)
: The members of any of the sets

[`(intersection set more...)`](#union)
: The members every set holds

[`(difference set more...)`](#union)
: The first set's members no other set holds

[`(subset? set other)`](#subset?)
: Whether the other holds every member

A member is what a [table's](#mappings) key can be: a symbol, keyword, number, string, `true`, `false` or `()`. Members match by [`=`](#=), so `1` and `1.0` are one member, and a set keeps the kind of number it was first given. Sets are equal when they hold the same members, in any order.

A set never changes once made. [`has?`](#has?) asks whether a value is a member, [`append`](#append) gives the set with members added at the end, and [`without`](#without) and [`only`](#only) give it with members dropped or kept. When nothing else holds a set, its place is used for the new one, as [`put`](#put) does with a table's. [`for`](#for) and the [series functions](#series) go over the members in order. What gives the kind it is given, such as [`filter`](#filter), [`take`](#take) or [`sort`](#sort), gives a set, and [`map`](#map) gives a list. [`collect`](#collect) with `:as #{}` gathers a series into a set, and a set [spread](#spread) into a call gives its members.

### `#{member...}` {#set-literal}

Members are written bare and never evaluated, as a table's keys are. A member written twice is refused, and so is a value no set can hold. To fill in members you compute, write the set as a [template](#backquote), where members that come out equal stand once, or call [`set-of`](#set-of).

```ashly
#{elf 1 "two"}                  ; #{elf 1 "two"}
#{}                             ; #{}
(let ((x 'orc)) `#{elf ,x})     ; #{elf orc}
(let ((xs '(1 2 1))) `#{,@xs})  ; #{1 2}
#{a b a}                        ; error: named twice: a
#{(1 2)}                        ; error: not a key: (1 2)
```

### `(set-of member...)` {#set-of}

Makes a set of its arguments in order, a member given twice standing once. A list's or a vector's elements go in by [spreading](#spread) it.

```ashly
(set-of 'b 'a 'b)       ; #{b a}
(set-of 1 1.0)          ; #{1}
(set-of '(x y z x)...)  ; #{x y z}
(set-of '(1 2))         ; error: not a key: (1 2)
```

### `(union set more...)`<br>`(intersection set more...)`<br>`(difference set more...)` {#union}

Take sets alone, and give one set alone back as it is. `union` gives the first set's members in its order, then each other set's members it does not hold yet. `intersection` keeps the first set's members that every other set holds, and `difference` those no other set holds, both in the first set's order. A member several sets hold keeps the kind of number the first of them gives it.

```ashly
(union #{a b} #{c a} #{d})       ; #{a b c d}
(intersection #{a b c} #{c a})   ; #{a c}
(difference #{a b c} #{b} #{z})  ; #{a c}
(union #{1} #{1.0 2})            ; #{1 2}
(union #{a} '(b))                ; error: not of type :set: (b)
```

### `(subset? set other)` {#subset?}

Tells whether every member of the set is a member of the other, so a set is a subset of itself and `#{}` of every set.

```ashly
(subset? #{a} #{a b})    ; true
(subset? #{a c} #{a b})  ; false
(subset? #{} #{a})       ; true
(subset? '(a) #{a})      ; error: not of type :set: (a)
```

## Vectors {#vectors}

A vector reaches each element by its position, as quickly at the end as at the start. A vector of numbers holds them packed in memory, all of one type, and arithmetic takes it whole. A vector of `:any` holds values of every kind, other vectors among them:

```ashly-repl
user> (const v (vector :uint8 1 2 3))
v
user> (* v 2)
[2 4 6]
user> (vector-type (* v 2))
:uint8
user> (nth v 1)
2
user> (const team ["Ann" :archer [3 4]])
team
user> (get team 2 0)
3
```

[`[element...]`](#vector-literal)
: A vector, written out

[`(vector type element...)`](#vector)
: A vector of the elements

[`(fill type n :with 0)`](#fill)
: A vector of one value at every position

[`(vector-type vector)`](#vector-type)
: The type of what it holds

[`(broadcast function value more...)`](#broadcast)
: What the function gives at every position

A vector of numbers holds them in as many bytes each as its type has, and nothing else. Its types are `:int8`, `:int16`, `:int32`, `:int64`, `:uint8`, `:uint16`, `:uint32`, `:uint64`, `:float32` and `:float64`. A number past a type's [limits](#limits) is an error, and [`uint8`](#uint8) and its kin wrap one beforehand. An integer put among floats becomes the nearest float of their type, and a `:float32` put among `:float64` floats becomes one. A `:float64` put among `:float32` floats is an error, as is a float put among integers. A vector can also hold [records](#record-vectors) of one type whose fields are numbers.

A vector of `:any` holds any value, a record of any type included. Arithmetic refuses it even when it holds numbers alone, and [`vector`](#vector) makes a vector of numbers from it.

[`put`](#put) and [`append`](#append) make a new vector that shares what stays the same, and a vector never changes once made. What gives the same kind as it is given, such as [`filter`](#filter), [`slice`](#slice) or [`sort`](#sort), gives a vector of the same type. [`map`](#map) gives a list.

### `[element...]` {#vector-literal}

Brackets are a vector of what they hold, as a quoted list is a list, and nothing in them is evaluated. Integers alone make a vector of `:int64`, `:float64` floats alone one of `:float64`, and `:float32` floats alone one of `:float32`. Anything else makes a vector of `:any`, empty brackets included.

A vector prints the same whatever its type, so `[1 2]` may be a vector of `:uint8`, and [`vector-type`](#vector-type) tells which. To build a vector from values you compute, write it as a [template](#backquote) or call [`vector`](#vector).

```ashly
[1 2 3]                             ; [1 2 3]
(vector-type [1 2 3])               ; :int64
(vector-type [1 2.5])               ; :any
["Ann" :archer [3 4]]               ; ["Ann" :archer [3 4]]
(let ((x 1.5)) [x (* x 2)])         ; [x (* x 2)]
(let ((x 1.5)) `[,x ,(* x 2)])      ; [1.5 3.0]
(let ((more '(2 3))) `[1 ,@more])   ; [1 2 3]
(vector-type [])                    ; :any
```

### `(vector type element...)` {#vector}

Makes a vector of the type holding the elements. The type is `:any`, a type of numbers, or the quoted name of a [record type](#record-vectors). Each element goes in as [`append`](#append) adds one. To make a vector of a list's or another vector's elements, spread it with [`...`](#spread), and to make one of a [stream's](#streams) items, [`collect`](#collect) them.

```ashly
(vector :uint8 1 2 3)                                       ; [1 2 3]
(vector :float64 [1 2]...)                                  ; [1.0 2.0]
(vector :any 'a [1 2])                                      ; [a [1 2]]
(vector :int16)                                             ; []
(collect (take (stream (always 7)) 3) :as (vector :uint64)) ; [7 7 7]
(vector :uint8 300)                                         ; error: out of range for uint8: 300
(vector :int 1)                                             ; error: not a vector's type: :int
```

### `(fill type n :with 0)` {#fill}

Makes a vector of the type, `n` long, with `:with` at every position. The type is written as [`vector`](#vector) takes it, so the quoted name of a [record type](#record-vectors) makes a vector of its records, and `:with` is then one of them.

```ashly
(fill :uint64 4)                    ; [0 0 0 0]
(fill :uint32 2 :with 0xff000000)   ; [4_278_190_080 4_278_190_080]
(fill :float64 3 :with 1)           ; [1.0 1.0 1.0]
(fill :any 2 :with 'elf)            ; [elf elf]
(fill :int8 0)                      ; []
(fill :uint8 2 :with 300)           ; error: out of range for uint8: 300
(fill :uint8 -1)                    ; error: count below 0: -1
```

### `(vector-type vector)` {#vector-type}

Gives the type of what it holds, as the keyword it is written with or the symbol of a [record's](#record-vectors) type. [`type`](#type) gives the vector's own type.

```ashly
(vector-type [1 2])                ; :int64
(vector-type (vector :uint8 1))    ; :uint8
(vector-type ["a" 1])              ; :any
```

### Vectors in place of numbers {#vector-numbers}

Any function of core that gives a number from numbers, such as [`+`](#+), [`sqrt`](#sqrt) or [`max`](#min), takes vectors of one length and gives a vector of what it gives at each position. Whatever stands beside a vector stands at every position, the value of a keyword included. Those that tell `true` or `false`, such as [`<`](#less) and [`even?`](#even?), take no vectors. The functions of [`/bits`](@/standard-library.md#bits) and [`/math`](@/standard-library.md#math) that give a number take them too.

```ashly
(+ [1 2 3] [4 5 6])               ; [5 7 9]
(* [1 2 3] 2)                     ; [2 4 6]
(sqrt [1 4 9])                    ; [1.0 2.0 3.0]
(min (max [-5 100 300] 0) 255)    ; [0 100 255]
(abs [-1 2 -3])                   ; [1 2 3]
(reduce '+ '([1 2] [3 4]) [0 0])  ; [4 6]
(+ (* [1 2 3] [4 5 6])...)        ; 32
(max [1 5 2]...)                  ; 5
(+ [1 2] [1 2 3])                 ; error: lengths differ: 2 and 3
```

The result holds floats when the function gives floats alone, as `sqrt` does, or when there is a float or a vector of them among what it takes. It is of `:float64` when a `:float64` number or vector is among them, and of `:float32` otherwise. Any other result has the first vector's type. [`int`](#int) of floats gives `:int64`, and [`float64`](#float64), [`float32`](#float64), [`uint8`](#uint8) and its kin give the type they are named for.

A number past the type's limits is an error, except that the functions of [`/bits`](@/standard-library.md#bits) keep only as many bits as the type has.

```ashly
(* [1 2 3] 0.5)                    ; [0.5 1.0 1.5]
(int [1.5 -2.5])                   ; [1 -2]
(uint8 [1 300])                    ; [1 44]
(+ (vector :uint8 200) 100)        ; error: out of range for uint8: 300
(uint8 [-1 256])                   ; [255 0]
(+ [1 2.5] 1)                      ; error: not of type :number: [1 2.5]
(+ (vector :float64 [1 2.5]...) 1) ; [2.0 3.5]
```

### `(broadcast function value more...)` {#broadcast}

Calls a function of your own once for each position of the vectors among the values, with what they hold there, and gives a vector of what it gives. Any other value is passed as it is each time. One value at least has to be a vector of numbers or records, and vectors have to be of one length. Integer results make a vector of `:int64`, `:float64` floats one of `:float64`, `:float32` floats one of `:float32`, and records one of their type. An empty one is of `:int64`.

```ashly
(broadcast (fn (x) (if (> x 0) 1 0)) [-2 5])                   ; [0 1]
(broadcast (fn (x y) (sqrt (+ (* x x) (* y y)))) [3 6] [4 8])  ; [5.0 10.0]
(broadcast (fn (x least) (if (< x least) least x)) [1 5] 3)    ; [3 5]
(broadcast 'abs 4)                                             ; error: not of type :vector: 4
```

## Records {#records}

A record holds named fields. Defining one also defines the function that makes it, and a typed field left out takes its type's zero:

```ashly-repl
user> (record item name (count :uint8))
item
user> (item :name "torch")
#[item :name "torch" :count 0]
user> (put (item :name "torch") :count 3)
#[item :name "torch" :count 3]
```

[`(record name field...)`](#record)
: Defines a type of value and a function making it

[`(record (name :maker maker) field...)`](#record)
: Defines a type of value and a function of another name making it

A record is a value of a type of your own, with a value for each of the type's fields. It is neither a table nor a collection: it has the fields its type names and no others, and they lie one after another in memory. A record never changes once made.

### `(record name field...)`<br>`(record (name :maker maker) field...)` {#record}

Defining form, at the top of a script only. Defines a type and one function, its maker, which makes a record of it, and gives the type's name. The maker has the type's name unless `:maker` gives it another. A field is a name, or a list of a name, a [type](#field-types) or none, and `:default` with a form or neither.

The function takes a keyword for each field. The form of a default is evaluated at each call that leaves its field out, and sees the fields before it. A field with a type and no default takes its type's zero, as [fields of numbers](#field-types) and [fields of other types](#held-types) show, and a field with neither has to be given.

```ashly
(record monster
  name
  (hp :default 10)
  (most :default hp))                            ; monster
(monster :name "orc" :hp 25)                     ; #[monster :name "orc" :hp 25 :most 25]
(const rat (monster :name "rat" :hp 2))          ; rat
(get rat :hp)                                    ; 2
(put rat :hp 1)                                  ; #[monster :name "rat" :hp 1 :most 2]
(with rat {:hp 5 :most 5})                       ; #[monster :name "rat" :hp 5 :most 5]
(get-each rat :most :name)                       ; (2 "rat")
(keys rat)                                       ; (:name :hp :most)
(type rat)                                       ; monster
(case (type rat) (:float64 'number) (monster 'foe))   ; foe
(monster :hp 3)                                  ; error: not given: :name
(monster :name "bat" :mp 3)                      ; error: unknown keyword: :mp
(put rat 'mp 3)                                  ; error: no such key: mp
```

A maker of another name leaves the type's name free for a function of your own, such as one that checks what it is given. It also lets a module [export](#export) the type without the maker, so other modules can test for the type and choose methods by it while making records only through the functions the module exports:

```ashly
(record (coin :maker mint) (value :uint8))       ; coin
(fn coin (value) (mint :value (min value 100)))  ; coin
(coin 250)                                       ; #[coin :value 100]
(type? (coin 5) 'coin)                           ; true
(mint :value 7)                                  ; #[coin :value 7]
```

Two records are equal when they are of one type and their fields are equal. A type is its symbol and its fields, so loading the same definition again changes nothing, and after loading a changed one, the records made before keep the fields they have.

[`get`](#get), [`get-each`](#get-each), [`has-key?`](#has-key?), [`put`](#put), [`with`](#with) and [`pairs`](#pairs) with its kin go into a record, naming each field by the keyword the making function takes, and nothing else does. Its printed form names its type, as `#[monster ...]` does, and does not read back.

### Fields of numbers {#field-types}

A field with the type of a [vector](#vectors) holds a number of it, in as many bytes as the type has. A field typed `(vector type size)` holds that many numbers of the type, one after another, and `(vector type name...)` holds as many as there are names. Such a group is one field, whose value is a vector. With names, each of them is another name for one number in it.

```ashly
(record body
  name
  (id :uint32)
  (at (vector :float64 x y) :default [0 0])
  (rgb (vector :uint8 r g b))
  (palette (vector :uint8 4)))                           ; body
(const sun (body :name "Sun" :id 1 :rgb [255 200 0]))    ; sun
(get sun :rgb)                                           ; [255 200 0]
(get sun :g)                                             ; 200
(get (put sun :g 180) :rgb)                              ; [255 180 0]
(get (put sun :at (+ (get sun :at) 1.5)) :y)             ; 1.5
(get (body :name "Moon" :id 2 :r 9 :g 9 :b 9 :y 4) :at)  ; [0.0 4.0]
(get sun :palette 3)                                     ; 0
(keys sun)                                               ; (:name :id :at :rgb :palette)
(put sun :id -1)                                         ; error: out of range for uint32: -1
(get (body :name "Moon" :id 2 :r 9) :rgb)                ; [9 0 0]
(put sun :rgb [1 2])                                     ; error: lengths differ: 3 and 2
```

The function takes a group whole, as a vector, or by its names, and both are an error. A group's default is a vector of all its numbers and is used for each name left out, and a field of numbers left out without one is 0. `pairs`, `keys` and `values` have the group and not its names. A size below 1 and a size beside names are refused, and `(vector type)` with neither is a [held](#held-types) vector of any length.

The numbers of a record are one block of bytes, laid out as C lays out a struct of the same fields, and its other values are beside it.

### Vectors of records {#record-vectors}

The records of a type whose fields are all numbers can be held in a [vector](#vectors), as their bytes one after another. [`vector`](#vector) and [`fill`](#fill) make one, taking the type's quoted name in place of a keyword. Such a vector works as one of numbers does, apart from arithmetic, and whatever reads it gets records. A [template](#backquote) of records makes a vector of `:any` holding them.

```ashly
(record pixel
  (r :uint8)
  (g :uint8)
  (b :uint8))                                                           ; pixel
(const image (vector 'pixel (map (fn (i) (pixel :r i :g 0 :b 9)) 2)...))  ; image
image                                                                      ; [#[pixel :r 0 :g 0 :b 9] #[pixel :r 1 :g 0 :b 9]]
(get image 1 :r)                                                           ; 1
(put image 0 (pixel :r 5 :g 5 :b 5))                                       ; [#[pixel :r 5 :g 5 :b 5] #[pixel :r 1 :g 0 :b 9]]
(map (fn (p) (get p :b)) image)                                            ; (9 9)
(vector-type image)                                                        ; pixel
(vector 'pixel (pixel :r 1 :g 2 :b 3))                                     ; [#[pixel :r 1 :g 2 :b 3]]
(vector-type `[,(pixel :r 1 :g 2 :b 3)])                                   ; :any
(fill 'pixel 2 :with (pixel :r 0 :g 0 :b 0))                               ; [#[pixel :r 0 :g 0 :b 0] #[pixel :r 0 :g 0 :b 0]]
(append image 5)                                                           ; error: not of type pixel: 5
```

### Records in records {#record-fields}

A field whose type is the name of a record type defined before, with numbers alone, holds one record of it, and `(vector type size)` or `(vector type name...)` holds several. Their bytes lie among the record's own, with nothing in between, so reading one gives a copy of it. Left out, such a field takes the record its type's defaults make. A field with no type holds any record as it holds any value, and one typed by a record type that is not all numbers holds that type's records, as a [held](#held-types) field.

```ashly
(record hand
  (fingers :uint8)
  (grip :float64))                                                     ; hand
(record arm
  (length :float64)
  (hand hand))                                                         ; arm
(record person
  name
  (arms (vector arm left right)))                                      ; person
(fn arm-of (n) (arm :length n :hand (hand :fingers 5 :grip 2)))        ; arm-of
(const bob (person :name "Bob" :left (arm-of 70) :right (arm-of 71)))  ; bob
(get bob :left)                                                        ; #[arm :length 70.0 :hand #[hand :fingers 5 :grip 2.0]]
(get bob :right :hand :fingers)                                        ; 5
(get bob :arms 1 :length)                                              ; 71.0
(get (put bob :left :hand :fingers 4) :left)                           ; #[arm :length 70.0 :hand #[hand :fingers 4 :grip 2.0]]
(put bob :left 5)                                                      ; error: not of type arm: 5
(get (person :name "Ann") :left :hand :fingers)                        ; 0
```

More keys read or write one number in its place, with no record made on the way.

### Fields of other types {#held-types}

A field may have any type a [method's](#method) brackets take: one of core's [types](#type) such as `:string`, one of core's groups such as `:int` or `:number`, a vector's type `(vector type)` of any length, a record type whose fields are not all numbers, or a [group](#type-group) of your own. Such a field holds its value as a field without a type does, and refuses a value [`type?`](#type?) refuses for its type, where the record is made and by [`put`](#put) and [`with`](#with). `:bigint` is refused as a field's type, since `:int` holds any integer.

A field left out takes its type's zero: 0 of `:int`, `""` of `:string`, `()` of `:list`, `{}` of `:table`, `#{}` of `:set`, `false` of `:boolean`, an empty vector of `(vector type)`, and the record a record type's defaults make. `:symbol`, `:keyword`, `:fn`, `:stream`, the network handles' types, every group but `:int`, and a record type with a field that has to be given have no zero, so a field of one has to be given.

```ashly
(record hero
  (name :string)
  (level :int)
  (bag :list)
  (hp :number :default 10)
  (bytes (vector :uint8)))                ; hero
(hero)                                    ; #[hero :name "" :level 0 :bag () :hp 10 :bytes []]
(hero :name 'ann)                         ; error: not of type :string: ann, in field :name
(put (hero) :level 1.5)                   ; error: not of type :int: 1.5
(record ghost (hp :number))               ; ghost
(ghost)                                   ; error: not given: :hp
(record broken (n :uint8 :default 300))   ; error: out of range for uint8: 300, in field :n
```

A default that is a value, as `300` or `(+ 1 2)`, is checked when the record is defined. One that runs, as `(+ x y)`, is checked each time it does, and a value a field refuses where a record is made names the field.

## Any Collection {#collections}

These take a list, a vector, a table, a set or a string. Those that give a collection give back the kind they were given:

```ashly-repl
user> (length "elf")
3
user> (reverse '(1 2 3))
(3 2 1)
user> (sort '(3 1 2))
(1 2 3)
user> (take "dwarf" 3)
"dwa"
```

[`(length collection)`](#length)
: How many it holds

[`(empty? collection)`](#empty?)
: Whether it holds nothing

[`(reverse collection)`](#reverse)
: Its contents from the end to the start

[`(sort series :by 'identity :reverse false)`](#sort)
: The items in order

[`(take series count)`](#take)
: The first items, or the last

[`(drop series count)`](#drop)
: The items without the first, or without the last

[`(search series part)`](#search)
: The first position where the part is

[`(starts-with? series part)`](#starts-with?)
: Whether the part is at the start

[`(ends-with? series part)`](#starts-with?)
: Whether the part is at the end

[`(replace series part new)`](#replace)
: The items with the part replaced everywhere

[`(mismatch a b)`](#mismatch)
: The first position where they differ

[`(cut series :at false)`](#cut)
: The items in two parts

[`(slice series :from 0 :to false)`](#slice)
: The items between two positions

[`(has? collection value)`](#has?)
: Whether it holds a value

### `(length collection)` {#length}

Counts a list's or a vector's elements, a table's keys, a set's members or a string's characters.

```ashly
(length '(a b c))  ; 3
(length {a 1})     ; 1
(length #{a b})    ; 2
(length "elf")     ; 3
(length 5)         ; error: not of type :collection: 5
```

### `(empty? collection)` {#empty?}

Takes a list, a vector, a table, a set or a string.

```ashly
(empty? ())     ; true
(empty? {a 1})  ; false
(empty? "")     ; true
```

### `(reverse collection)` {#reverse}

Takes a list, a vector or a string.

```ashly
(reverse '(1 2 3))  ; (3 2 1)
(reverse "elf")     ; "fle"
```

### `(sort series :by 'identity :reverse false)` {#sort}

Takes a [series](#series) and gives the same kind, in order. What is ordered is what the function `:by` gives for each item, and it is called once on each. Equal items keep their places.

Numbers go by value, strings by character, symbols and keywords by name, `false` before `true`, and lists by their first elements that differ. Values of different kinds have no order, and tables, vectors, records and functions have none at all.

```ashly
(sort '(3 1 2))                              ; (1 2 3)
(sort '(3 1 2) :reverse true)                ; (3 2 1)
(sort '("bb" "a" "cc") :by 'length)          ; ("a" "bb" "cc")
(sort {b 2 a 3})                             ; {a 3 b 2}
(sort {a 3 b 2} :by (fn ((_ value)) value))  ; {b 2 a 3}
(sort '((1 b) (1 a) (0 c)))                  ; ((0 c) (1 a) (1 b))
(sort '(1 a))                                ; error: can't be ordered: a
```

### `(take series count)` {#take}

Takes a [series](#series) and gives the same kind, holding its first so many items, or its last when the count is below 0. When there are no more than that, it holds them all.

```ashly
(take '(a b c) 2)                       ; (a b)
(take '(a b c) -2)                      ; (b c)
(take "elf" 9)                          ; "elf"
(take {a 1 b 2} 1)                      ; {a 1}
(collect (take (stream (always 0)) 2))  ; (0 0)
```

### `(drop series count)` {#drop}

Gives what [`take`](#take) with the same count leaves, as the same kind.

```ashly
(drop '(a b c) 1)              ; (b c)
(drop '(a b c) -1)             ; (a b)
(drop "elf" 9)                 ; ""
(drop {a 1 b 2} 1)             ; {b 2}
(collect (drop (stream 4) 2))  ; (2 3)
```

### `(search series part)` {#search}

Takes two of a list, a vector, a string, an integer or a [stream](#streams), and gives the first position in the series where those of the part follow one another, or `false` when there is none. For the position of one item, use [`position`](#position).

```ashly
(search "elf-king" "king")  ; 4
(search "elf-king" "orc")   ; false
(search '(1 2 3 4) '(3 4))  ; 2
(search (stream 9) '(3 4))  ; 3
```

### `(starts-with? series part)`<br>`(ends-with? series part)` {#starts-with?}

Take two of a list, a vector, a string, an integer or a [stream](#streams).

```ashly
(starts-with? "elf-king" "elf")  ; true
(ends-with? "elf-king" "elf")    ; false
(ends-with? '(1 2 3) '(2 3))     ; true
```

### `(replace series part new)` {#replace}

Takes three of a list, a vector, a string, an integer or a [stream](#streams). Gives the first with the items of `new` in every place where [`search`](#search) finds the part, as the same kind.

```ashly
(replace "elf-king-dom" "-" " ")  ; "elf king dom"
(replace '(a b a) '(a) '(x y))    ; (x y b x y)
(replace "elf" "" "-")            ; error: nothing to replace: ""
```

### `(mismatch a b)` {#mismatch}

Takes two of a list, a vector, a string, an integer or a [stream](#streams), and gives the first position where their items aren't [equal](#=), or `false` when there is none.

```ashly
(mismatch '(a b c) '(a x c))    ; 1
(mismatch "elf" "elfking")      ; 3
(mismatch '(a b) '(a b))        ; false
(mismatch (stream 9) '(0 1 5))  ; 2
```

### `(cut series :at false)` {#cut}

Gives a list of two of the same kind: the items before the position `:at` and those from there on. A position below 0 counts from the end, and `false` is half way, with the odd item in the first part.

```ashly
(cut '(a b c))                         ; ((a b) (c))
(cut "elfking" :at 3)                  ; ("elf" "king")
(cut {a 1 b 2 c 3} :at -1)             ; ({a 1 b 2} {c 3})
(map 'collect (cut (stream 5) :at 2))  ; ((0 1) (2 3 4))
```

### `(slice series :from 0 :to false)` {#slice}

Takes a [series](#series) and gives the same kind, holding the items from `:from` up to `:to`, which is left out. Positions count from 0, and one past the end is the end. `false` for `:to` is the end too. A slice of a vector shares what it can with it.

```ashly
(slice '(a b c d) :from 1 :to 3)             ; (b c)
(slice "elfking" :to 3)                      ; "elf"
(slice {a 1 b 2 c 3} :from 1)                ; {b 2 c 3}
(collect (slice (stream (always 0)) :to 3))  ; (0 0 0)
(slice '(a b) :from -1)                      ; error: count below 0: -1
```

### `(has? collection value)` {#has?}

Looks for a value equal to the one given among a list's or a vector's elements or a table's values. For a table's key, ask [`has-key?`](#has-key?). Of a [set](#sets) it tells whether the value is a member, as fast in a large set as in a small one, and a value no set can hold is an error. Of a string it tells whether a character is among its characters, and anything but a string of one character is an error, so a part of a string is found by [`search`](#search).

```ashly
(has? '(1 2 3) 2)  ; true
(has? {a 1} 1)     ; true
(has? {a 1} 'a)    ; false
(has? #{a b} 'b)   ; true
(has? "elf" "l")   ; true
(has? "elf" "el")  ; error: not a string of one character: "el"
```

## Quoting and Macros {#macros}

Quoting gives you code as data, and a backquote template fills values into it. Macros are built from these:

```ashly-repl
user> (quote (+ 1 2))
(+ 1 2)
user> `(a ,(+ 1 2))
(a 3)
user> (gensym :prefix 'value)
#:value1
```

[`(quote form)`](#quote)
: The form itself, as data

[`'form`](#quote)
: The same, for short

[`(backquote form)`](#backquote)
: A template, as data

[`` `form ``](#backquote)
: The same, for short

[`,form`](#backquote)
: A value in a template

[`,@form`](#backquote)
: A sequence's elements in a template

[`(gensym :prefix 'g)`](#gensym)
: A symbol equal to no other

[`(with-gensyms (name...) form more...)`](#with-gensyms)
: The last form's value, with fresh symbols named

[`(once-only (name...) form more...)`](#once-only)
: A form that evaluates those named once

[`(expand form)`](#expand)
: What a macro makes of a form

[`(expand-all form)`](#expand)
: The form with every macro call in it expanded

Code is made of lists and symbols, so a [`macro`](#macro) builds it as it would any list.

### `(quote form)`<br>`'form` {#quote}

Special form. Gives the form without evaluating it.

```ashly
'(a (b 1))        ; (a (b 1))
(quote elf)       ; elf
(first '(+ 1 2))  ; +
```

### `(backquote form)`<br>`` `form ``<br>`,form`<br>`,@form` {#backquote}

Special form. Gives the form as data, except that each `,form` in it is evaluated and each `,@form` is evaluated to a sequence whose elements stand in its place. Brackets holding a comma give a vector of `:any`, whatever is filled in.

```ashly
`(1 ,(+ 1 1) ,@'(3 4))       ; (1 2 3 4)
(let ((x 'elf)) `{name ,x})  ; {name elf}
(let ((x 'elf)) `[,x 2])     ; [elf 2]
`(a ,@1)                     ; error: not of type :sequence: 1
```

### `(gensym :prefix 'g)` {#gensym}

Gives a fresh symbol, for a macro to name a variable that cannot clash with one of the caller's. It is named after `:prefix`, a symbol or a string, and a count kept for that prefix, and it prints with `#:` before its name. Reading `#:` and a name gives another fresh symbol, so a symbol `gensym` makes is equal to no symbol you write, and never means one of core's functions whatever its name.

```ashly
(gensym)                 ; #:g1
(gensym :prefix 'value)  ; #:value1
(gensym :prefix 'value)  ; #:value2
(= (gensym) 'g2)         ; false
(macro twice (form)
  (let ((value (gensym :prefix 'value)))
    `(let ((,value ,form)) (+ ,value ,value))))
(expand '(twice (f)))    ; (let ((#:value3 (f))) (+ #:value3 #:value3))
(let ((value 1)) (twice (+ value 4)))  ; 10
```

### `(with-gensyms (name...) form more...)` {#with-gensyms}

Macro. Binds each name to what [`gensym`](#gensym) gives with the name as its prefix, around the forms, so an expansion names its symbols after the names.

```ashly
(macro swap (a b)
  (with-gensyms (held)
    `(let ((,held ,a))
       (set ,a ,b ,b ,held))))
(expand '(swap x y))                       ; (let ((#:held1 x)) (set x y y #:held1))
(let ((x 1) (y 2)) (swap x y) (list x y))  ; (2 1)
```

### `(once-only (name...) form more...)` {#once-only}

Macro. Stands around a template in a macro, and makes the forms held by the names evaluate once, in the order of the names, however often the template uses them.

```ashly
(macro square (x)
  (once-only (x)
    `(* ,x ,x)))
(square (print 3))  ; prints 3, gives 9
```

### `(expand form)`<br>`(expand-all form)` {#expand}

Take a form as data. `expand` does one step, and gives back a form that is no macro call as it is. `expand-all` goes on until no macro call is left, inside the form as well.

```ashly
(expand '(and a b c))      ; (if a (and b c) false)
(expand-all '(and a b c))  ; (if a (if b c false) false)
(expand '(+ 1 2))          ; (+ 1 2)
```

## Errors {#errors}

`error` stops the script with your message, placed at the form that raised it:

```ashly-repl
user> (error "too many orcs")
1:1: too many orcs
user> (first 3)
1:1: not of type :list: 3
```

An error raised inside functions also lists the calls it was raised in, as the [manual](@/manual.md#getting-started) shows, and `ashly --core-frames` adds the calls inside core's own functions.

Every error has a kind, a keyword that sorts it with the errors like it, and a message of one line that says what went wrong. A type error names what it wanted as [`type?`](#type?) takes it, a type or one of core's [groups](#type-group), so `(first 3)` wanted a `:list`. The kinds are fixed, and a program embedding Ashly sees the same kind for an error as a script does.

| Kind | Raised when |
|---|---|
| `:error` | `error` is called without `:kind`, or an [`assert`](#assert) fails |
| `:type` | a value is of a type the operation does not take |
| `:value` | a value of the right type is one the operation does not take, such as a count below 0 or an empty separator |
| `:arguments` | a call's arguments do not fit: too many or too few, or a keyword unknown, given twice or without a value |
| `:undefined` | a function or variable has no definition |
| `:missing` | a key, element or next item is not there, or `first` or `rest` is given `()` |
| `:arithmetic` | a calculation has no number for its result, such as a division by zero |
| `:pattern` | a value does not match its pattern |
| `:no-case` | no clause of a `case` or `typecase` holds the key |
| `:no-method` | no method fits a call |
| `:depth` | calls nest past the depth limit |
| `:exited` | `return` names a block already left |
| `:definition` | a definition is refused, such as a name defined twice in one load |
| `:system` | the operating system refuses a read, or the script reaches what it hasn't been granted |
| `:stopped` | the script is stopped from outside |
| `:form` | code is malformed or misplaced |
| `:module` | a module cannot be named, found or loaded |
| `:read` | the reader refuses text |

`try` catches an error so the script goes on. It runs a form, and when the form raises an error, it calls a handler with the error and its kind and gives what the handler gives. The error is a table of its `:kind`, `:message`, `:place` and `:frames`, and of `:data` when the error carries some. A handler whose methods choose by kind treats each kind its own way:

```ashly-repl
user> (method on-error (e [kind (is :arithmetic)]) 0)
on-error
user> (method on-error (e kind) (get e :message))
on-error
user> (try (/ 1 0) 'on-error)
0
user> (try (first 3) 'on-error)
"not of type :list: 3"
```

`assert` raises an error when a check fails. When the check calls a function, the error shows the call again with its arguments' values, so you see both sides of a comparison:

```ashly-repl
user> (const hp 3)
hp
user> (assert (> hp 5))
1:1: assertion failed: (> hp 5), as (> 3 5)
```

[`(error message :kind :error :data {})`](#error)
: Raises an error

[`(assert form)`](#assert)
: Raises an error when the form gives false, showing its values

[`(try form handler)`](#try)
: The form's value, or the handler's when the form raises an error

### `(error message :kind :error :data {})` {#error}

Takes a string and raises an error with it as the message, which stops the script unless a [`try`](#try) catches it. `:kind` gives the error its kind, so your own checks read as core's do. A script may give `:error`, `:type`, `:value`, `:arguments`, `:undefined`, `:missing`, `:arithmetic`, `:pattern`, `:no-case`, `:no-method` and `:system`. The other kinds happen only when the interpreter does what they name, and giving one is an error. A shown error writes the message's control characters but newline and tab by their code points, as a shown string does, and a file name's newlines and tabs as `\n` and `\t` too, so no name can pass for a line of its own, while a `try` handler gets the message as raised.

`:data` gives the error a table that a handler reads under the error's `:data`, so it can act on what went wrong without reading the message. The kinds are fixed, so a key in the data, as `:reason`, tells your own errors apart. A table with no keys gives no data, and anything else but a table is an error. An error that nothing catches prints without its data.

```ashly
(error "no gold left")                 ; error: no gold left
(error "no gold left" :kind :missing)  ; error: no gold left
(error 'gold)                          ; error: not of type :string: gold
(error "no gold left" :kind :read)     ; error: not a kind a script raises: :read
(error "no gold left" :data {:need 5}) ; error: no gold left
(try (error "no gold left" :data {:need 5}) (fn (e k) (get e :data :need)))  ; 5
(error "no gold left" :data '(:need 5))                                      ; error: not of type :table: (:need 5)
```

### `(assert form)` {#assert}

Macro. Gives `true` when the form gives anything but `false`, and otherwise raises an error of kind `:error` with the message `assertion failed` and the form. When the form calls a function, its arguments are evaluated once, from left to right, and the message adds the call with their values in place, as `(> 3 5)` for `(> hp 5)`. That part is left out when it reads as the form does. A special form or a macro call, as `and`, shows the form alone. [`test`](#test) uses it to check what a script does.

```ashly
(assert (= (+ 1 1) 2))                ; true
(let ((hp 3)) (assert (> hp 5)))      ; error: assertion failed: (> hp 5), as (> 3 5)
(assert (= (list 1 2) '(1 2 3)))      ; error: assertion failed: (= (list 1 2) '(1 2 3)), as (= (1 2) (1 2 3))
(assert (= 1 2))                      ; error: assertion failed: (= 1 2)
(assert (and true false))             ; error: assertion failed: (and true false)
```

### `(try form handler)` {#try}

Special form. Runs the form and gives its value. When the form raises an error, `try` calls the handler with the error and its kind and gives what the handler gives. The error is a table of `:kind`, `:message`, `:place` and `:frames`, with `:data` after `:message` when the error carries a table of data, as [`error`](#error) can give it. Ask for one key of the data as `(has-key? e :data :status)`, which is also false when the error carries no data. The place is the file, line and column the error prints with. `:frames` lists the calls that were waiting when the error was raised, innermost first, each a table of `:function`, the function's name as a string, `:place`, `:tail-called`, the place of the last tail call that took the frame over or `()`, and `:times`, the number of such calls in a row from one place. It holds every frame, as an error prints them but never cut off. The handler is a function of two arguments, or a function's name quoted as [`call`](#call) takes it, as `'on-error` for a file's own. It is evaluated before the form runs, and an error raised while evaluating it or while it runs goes past its own `try`. A handler takes two arguments when it requires two, or fewer and has a rest parameter, since a keyword parameter would read the kind as an option's name. One that cannot is an error before the form runs, whether it is your own function or core's.

A stop is never caught, and neither is an error refused as the script loads. An error from a stream made inside the form and asked after it is not caught either. The form is not in tail position, so a call ending it costs depth, while the handler's call ending a function costs none.

```ashly
(try (+ 1 2) (fn (e k) k))                 ; 3
(try (first 3) (fn (e k) k))               ; :type
(try (/ 1 0) (fn (e k) (get e :message)))  ; "division by zero"
(try (first 3) 'list)                      ; ({:kind :type :message "not of type :list: 3" :place "1:6" :frames ({:function "top level" :place "1:6" :tail-called () :times 1})} :type)
(try 1 (first 3))                          ; error: not of type :list: 3
(try (first 3) 'first)                     ; error: not a function of two arguments: first
(try (first 3) (fn (e :x 1) e))            ; error: not a function of two arguments: #[function]
```

## The REPL {#repl}

These work only at the REPL, whether you run `ashly --repl` or use the Emacs package. `in-module` moves the REPL into a module, and the prompt names the module you're in. With this package in your module path:

```ashly,name=user1/dice.ash
(export double)
(fn double (n) (* n 2))
(fn half (n) (/ n 2))
```

you can move into the module, use its own names plainly and come back:

```ashly-repl
user> (require (pkg user1/dice))
true
user> (in-module 'dice)
true
pkg/user1/dice> (half (double 4))
4
pkg/user1/dice> (in-module)
true
user> (dice:double #2)
8
```

[`(in-module name)`](#in-module)
: Moves the REPL into a module the current one required

[`(in-module path)`](#in-module)
: Moves the REPL into a file's module

[`(in-module)`](#in-module)
: Moves the REPL back to `user`

[`#1`, `#2` and `#3`](#recent)
: The values of the last three entries

[`##`](#history)
: A value the REPL showed, by its number

### `(in-module name)`<br>`(in-module path)`<br>`(in-module)` {#in-module}

Moves the REPL into a module and gives `true`. A name, quoted, is one a [`require`](#require) of the module you are in gave, so `(in-module 'dice)` follows `(require (pkg user1/dice))`. A path is a string naming a file's module the run has loaded, from the directory you started `ashly` in or from the top, as `(in-module "game/dice.ash")`. With nothing, `in-module` goes back to `user`. Entries after it, and the forms after the one calling it in the same entry, are read and run as the module's own file is, so its own names are plain, the names its `require` forms gave work, a plain path finds files from its file's directory, and a definition is the module's. The prompt names the module, a file outside the module path by its path.

Moving into core or a module of the standard library is an error, as is moving into a file the run has not loaded, and `in-module` is an error outside the REPL.

```ashly-repl
user> (require (pkg user1/dice))
true
user> (in-module 'dice)
true
pkg/user1/dice> (double 4)
8
pkg/user1/dice> (in-module 'dice)
1:1: no module dice
pkg/user1/dice> (in-module)
true
user> (require (ashly os))
true
user> (in-module 'os)
1:1: reserved name: ashly/os
```

### `#1`, `#2` and `#3` {#recent}

The values of the last three entries, `#1` the latest. Each entry that gives a value pushes the others along, and one that ends in an error leaves them as they were. They hold `()` until there are entries to remember, and they only read at the prompt, so a file that holds `#1` fails to load. No name hides them, since they stand for the values and name nothing. An entry reads them as they are when it is typed, so a function defined at the prompt that reads `#1` keeps the value `#1` held then. They count only where code runs, so a macro given one may put it in the code it makes, and one inside quoted data is an error.

```ashly-repl
user> (+ 1 2)
3
user> (* #1 10)
30
user> (first ())
1:1: first of ()
user> (list #1 #2)
(30 3)
user> '#1
1:2: misplaced #1
```

### `##` {#history}

`##` and a number, as `##3`, give a value the REPL showed earlier, by its number. Only the Emacs package's REPL keeps this history. Each entry there that gives a value adds it, numbered from 0. When you type `##`, every value in the REPL buffer shows its number, and the number your digits complete changes color. A number not in the history is an error. Clearing the REPL from its `,` menu empties the history, so numbering starts again at 0, and sets `#1`, `#2` and `#3` back to `()`. In `ashly --repl`, which numbers no values, `##3` can't be read. Like `#1`, it counts only where code runs.

```
user> (+ 1 2)
3
user> (* ##0 10)
30
user> ##7
1:1: not in the history: 7
```
