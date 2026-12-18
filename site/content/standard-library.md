+++
title = "Standard Library"
description = "The standard library is a set of modules that come with Ashly. A file requires each one it uses, as `(require (ashly random))`, and then calls its functions by the module's name, as `random:rng`. Each section opens with a short tour of its module, then a table of its functions, each linking to its full entry."
weight = 3
+++

## ashly/base64 {#base64}

`ashly/base64` writes bytes as base64 text, the 64 letters, digits and signs that carry binary data through places made for text, such as JSON, email and URLs, and reads them back. It follows RFC 4648 strictly, so a line break or any other character outside its alphabet is an error.

```ashly-repl
user> (require (ashly base64))
true
user> (base64:encode "Elf king")
"RWxmIGtpbmc="
user> (base64:decode #1)
[69 108 102 32 107 105 110 103]
user> (decode #1)
"Elf king"
user> (base64:encode (vector :uint8 251 255) :url true)
"-_8"
```

[`(base64:encode data :url false)`](#base64-encode)
: Bytes written as base64 text

[`(base64:decode text :url false)`](#base64-decode)
: The bytes base64 text holds

### `(base64:encode data :url false)` {#base64-encode}

Writes a `:uint8` vector, or a string as its UTF-8 bytes, as base64 text. It uses the standard alphabet of letters, digits, `+` and `/`, and pads the text with `=` to a multiple of four characters. With `:url true` it uses the alphabet made for URLs and file names, `-` and `_` in place of `+` and `/`, and writes no padding, as JSON Web Tokens do.

```ashly
(require (ashly base64))                                   ; true
(base64:encode "foob")                                     ; "Zm9vYg=="
(base64:encode (vector :uint8 251 255 191))                ; "+/+/"
(base64:encode (vector :uint8 251 255 191 0) :url true)    ; "-_-_AA"
```

### `(base64:decode text :url false)` {#base64-decode}

Reads base64 text, a string or a `:uint8` vector of its characters, and gives the bytes it holds as a `:uint8` vector, which [`decode`](@/core-reference.md#encode) turns into a string when they're text. `:url` chooses the alphabet as [`base64:encode`](#base64-encode) does, and the text may end with its `=` padding or leave it out.

A character outside the alphabet, white space and line breaks included, is an error of kind `:value` naming its place, counted from 1, so the lines of a PEM file are joined first. So is padding in the wrong place or of the wrong length, and a last character with bits left over that aren't zero, since then the text isn't the one base64 writes for any bytes.

```ashly
(require (ashly base64))                                   ; true
(base64:decode "Zm9vYg")                                   ; [102 111 111 98]
(base64:decode "-_8" :url true)                            ; [251 255]
(base64:decode "Zm9v\nYg==")                               ; error: not valid base64 at character 5
```

## ashly/bits {#bits}

`ashly/bits` works on the bits of integers, a negative one's as two's complement, and on the 64-bit [words](#bits-words) that hashing and random number generators use. Its functions are core's own under names that read well after the module's name, so calling one costs no more than calling core's `+`:

```ashly-repl
user> (require (ashly bits))
true
user> (bits:and 0b1100 0b1010)
8
user> (bits:<< 1 4)
16
user> (bits:string 10)
"1010"
```

[`(bits:and integer...)`](#bits-and)
: The bits that all have

[`(bits:or integer...)`](#bits-and)
: The bits that any has

[`(bits:xor integer...)`](#bits-and)
: The bits that an odd number of them has

[`(bits:not integer)`](#bits-not)
: The bits it lacks

[`(bits:<< integer count :length false)`](#bits-shift)
: Its bits moved up

[`(bits:>> integer count :length false)`](#bits-shift)
: Its bits moved down

[`(bits:rotate-left integer count :length 64)`](#bits-rotate-left)
: Its lowest bits moved up and around

[`(bits:rotate-right integer count :length 64)`](#bits-rotate-left)
: Its lowest bits moved down and around

[`(bits:+ integer...)`](#bits-+)
: The sum, wrapped

[`(bits:- integer more...)`](#bits-+)
: The first less the others, or one negated, wrapped

[`(bits:* integer...)`](#bits-+)
: The product, wrapped

[`(bits:wide* a b :length 64)`](#bits-wide*)
: The low and the high half of a product

[`(bits:set? integer position)`](#bits-set?)
: Whether it has the bit

[`(bits:field integer :from 0 :to 64)`](#bits-field)
: Its bits between two positions

[`(bits:count integer)`](#bits-count)
: How many bits it has

[`(bits:length integer)`](#bits-length)
: The position after its highest bit

[`(bits:string integer :length 1)`](#bits-string)
: Its bits as text

These functions are in `ashly/bits`, a module of the standard library, so a file requires it with `(require (ashly bits))` before calling them. An integer's bits are at positions from 0 up. A negative one is in two's complement, with 1s going on without end, so -1 has every bit. These take integers alone, or [vectors](@/core-reference.md#vector-numbers) of them, of which they keep as many bits as the vector's type holds.

The functions that work with a fixed number of bits take the lowest ones. Those that give 64 bits by default give them as a number with a sign, so -1 is all 64, and [`uint64`](@/core-reference.md#uint8) gives the number they are without one.

### Words {#bits-words}

A word is an integer's lowest 64 bits. [`bits:+`](#bits-+), `bits:-` and `bits:*`, the [rotations](#bits-rotate-left), and the [shifts](#bits-shift) given `:length 64` give a word as an integer from `int64-min` to `int64-max`. A word is then never a big integer, so a loop over words stays quick. Code written for C's `uint64_t` carries over this way:

- Put [`int64`](@/core-reference.md#uint8) around a number past `int64-max` that comes in, such as a seed, and [`uint64`](@/core-reference.md#uint8) around a word that goes out.
- Write `x >> n` as `(bits:>> x n :length 64)`, which shifts 0s in, and `x << n` as `(bits:<< x n :length 64)`.
- `bits:+`, `bits:-` and `bits:*` take a constant such as `0x9e3779b97f4a7c15` as it is written. [`bits:and`](#bits-and), `bits:or` and `bits:xor` take integers with all their bits, so a constant past `int64-max` goes through `int64` before it meets a word below 0.

This is splitmix64, a stream of 64-bit random numbers:

```ashly
(require (ashly bits))                     ; true
(fn splitmix (seed)
  (let ((state (int64 seed)))
    (stream
     (fn (_)
       (let ((x (set state (bits:+ state 0x9e3779b97f4a7c15)))
             (x (bits:* (bits:xor x (bits:>> x 30 :length 64)) 0xbf58476d1ce4e5b9))
             (x (bits:* (bits:xor x (bits:>> x 27 :length 64)) 0x94d049bb133111eb)))
         (uint64 (bits:xor x (bits:>> x 31 :length 64))))))))
(collect (take (splitmix 1) 2))            ; (10_451_216_379_200_822_465 13_757_245_211_066_428_519)
(bits:xor -1 0x9e3779b97f4a7c15)           ; -11_400_714_819_323_198_486
(bits:xor -1 (int64 0x9e3779b97f4a7c15))   ; 7_046_029_254_386_353_130
```

### `(bits:and integer...)`<br>`(bits:or integer...)`<br>`(bits:xor integer...)` {#bits-and}

Combine the bits of any number of integers. With none, `bits:and` gives -1 and the others 0.

```ashly
(require (ashly bits))  ; true
(bits:and 12 10)        ; 8
(bits:or 12 10)         ; 14
(bits:xor 12 10)        ; 6
```

### `(bits:not integer)` {#bits-not}

Gives 1 for each bit that is 0, and 0 for each that is 1.

```ashly
(require (ashly bits))        ; true
(bits:not 0)                  ; -1
(bits:and 15 (bits:not 4))    ; 11
```

### `(bits:<< integer count :length false)`<br>`(bits:>> integer count :length false)` {#bits-shift}

`bits:<<` moves the bits up by the count, and `bits:>>` moves them down by it, keeping the sign. A count below 0 is an error, so each goes one way. Given a `:length` from 1 to 64, both shift a [word](#bits-words) of that many bits: `bits:<<` keeps only that many of the lowest bits, and `bits:>>` takes that many of the lowest bits without a sign and shifts 0s in.

```ashly
(require (ashly bits))       ; true
(bits:<< 1 4)                ; 16
(bits:>> -16 2)              ; -4
(bits:<< 1 64)               ; 18_446_744_073_709_551_616
(bits:<< 1 64 :length 64)    ; 0
(bits:<< 0xff 4 :length 8)   ; 240
(bits:>> -16 2 :length 8)    ; 60
(bits:>> -1 60 :length 64)   ; 15
(bits:>> 16 -2)              ; error: below 0: -2
```

### `(bits:rotate-left integer count :length 64)`<br>`(bits:rotate-right integer count :length 64)` {#bits-rotate-left}

Move the lowest bits, as many as `:length` says, up or down by the count. Those that leave at one end come back at the other, and the bits above are 0. A count below 0 is an error.

```ashly
(require (ashly bits))                       ; true
(bits:rotate-left 0b10000001 1 :length 8)    ; 3
(bits:rotate-right 0b10000001 1 :length 8)   ; 192
(bits:rotate-left 1 3 :length 0)             ; error: not from 1 to 64: 0
```

### `(bits:+ integer...)`<br>`(bits:- integer more...)`<br>`(bits:* integer...)` {#bits-+}

Add, subtract and multiply as [`+`](@/core-reference.md#+), [`-`](@/core-reference.md#-) and [`*`](@/core-reference.md#*) do, but a result past [`int64`](@/core-reference.md#limits)'s limits starts over from the other end. For fewer bits, put [`uint8`](@/core-reference.md#uint8) or its kin around them.

```ashly
(require (ashly bits))                    ; true
(bits:+ int64-max 1)                      ; -9_223_372_036_854_775_808
(bits:* 3 5 7)                            ; 105
(uint32 (bits:* uint32-max uint32-max))   ; 1
(int8 (bits:+ 100 100))                   ; -56
```

### `(bits:wide* a b :length 64)` {#bits-wide*}

Multiplies the lowest bits of two integers, as many as `:length` says, as numbers that are never negative. Gives a list of the product's low half, which has as many bits, and its high half.

```ashly
(require (ashly bits))                                  ; true
(bits:wide* 255 255 :length 8)                          ; (1 254)
(bits:wide* int64-max 4)                                ; (-4 1)
(let (((low high) (bits:wide* 10 7 :length 3))) high)   ; 1
```

### `(bits:set? integer position)` {#bits-set?}

Tells whether the bit at the position is 1.

```ashly
(require (ashly bits))  ; true
(bits:set? 5 2)         ; true
(bits:set? 5 1)         ; false
```

### `(bits:field integer :from 0 :to 64)` {#bits-field}

Gives the bits from one position up to another, moved down to 0, as a number that is never negative. The second position is not included.

```ashly
(require (ashly bits))               ; true
(bits:field 0xabcd :from 4 :to 12)   ; 188
(bits:field -1 :from 60)             ; 15
(bits:field -1)                      ; 18_446_744_073_709_551_615
```

### `(bits:count integer)` {#bits-count}

Gives how many of the bits are 1, or how many are 0 when the integer is negative.

```ashly
(require (ashly bits))     ; true
(bits:count 255)           ; 8
(bits:count -1)            ; 0
(bits:count (uint64 -1))   ; 64
```

### `(bits:length integer)` {#bits-length}

Gives how many bits it takes to write the integer, its sign left out.

```ashly
(require (ashly bits))      ; true
(bits:length 255)           ; 8
(bits:length -256)          ; 8
(bits:length (pow 10 30))   ; 100
```

### `(bits:string integer :length 1)` {#bits-string}

Gives the bits as text, from the highest that is 1. `:length` fills it up with 0s in front. A negative integer is an error, its bits having no end.

```ashly
(require (ashly bits))       ; true
(bits:string 10)             ; "1010"
(bits:string 10 :length 8)   ; "00001010"
(bits:string (uint8 -2))     ; "11111110"
(bits:string -2)             ; error: below 0: -2
```

## ashly/bytes {#bytes}

`ashly/bytes` reads numbers and records out of a `:uint8` vector and writes them into one, at any byte position, for binary files and network protocols. A number takes as many bytes as its type, from one for `:uint8` to eight for `:float64`, and a [record](@/core-reference.md#records) of numbers takes the bytes its fields are laid out in, as C lays out the same struct. Numbers are little-endian, least significant byte first, unless you give `:order :big`.

```ashly-repl
user> (require (ashly bytes))
true
user> (bytes:write (fill :uint8 6) :uint32 2 305419896 :order :big)
[0 0 18 52 86 120]
user> (bytes:read #1 :uint32 2 :order :big)
305_419_896
user> (bytes:read #2 :uint16 2)
13_330
user> (record pixel (r :uint8) (g :uint8) (b :uint16))
pixel
user> (bytes:read (vector :uint8 9 8 1 0) 'pixel 0)
#[pixel :r 9 :g 8 :b 1]
```

[`(bytes:read bytes type position :order :little)`](#bytes-read)
: The number or record whose bytes start at a position

[`(bytes:write bytes type position value :order :little)`](#bytes-write)
: The bytes with a number or record written in at a position

### `(bytes:read bytes type position :order :little)` {#bytes-read}

Gives the number or record of a type whose bytes start at a position of a `:uint8` vector, the first byte being position 0. The type is a [vector](@/core-reference.md#vectors)'s number type, `:int8` to `:uint64`, `:float32` or `:float64`, or the quoted name of a record type whose fields are all numbers, as [`vector`](@/core-reference.md#vector) takes it. A `:uint64` past `int64-max` reads as a big integer.

With `:order :little` each number's least significant byte comes first, as every system Ashly runs on lays numbers out, and with `:order :big` its most significant byte, as network protocols and many file formats do. In a record each number of every field takes the order alone. Bytes reaching past the end of the vector, or a position below 0, are an error of kind `:missing`. Ashly's floats are always finite, so bytes that spell an infinite float or one that isn't a number are an error of kind `:arithmetic`.

```ashly
(require (ashly bytes))                                       ; true
(bytes:read (vector :uint8 1 2 3 4) :uint32 0)                ; 67_305_985
(bytes:read (vector :uint8 1 2 3 4) :int16 2 :order :big)     ; 772
(bytes:read (vector :uint8 0 0 192 63) :float32 0)            ; 1.5f
(bytes:read (vector :uint8 1 2 3 4) :uint32 1)                ; error: no such element: 4
```

### `(bytes:write bytes type position value :order :little)` {#bytes-write}

Gives the `:uint8` vector with the value's bytes written from the position, in the order `:order` chooses as [`bytes:read`](#bytes-read) does. The vector never grows, so the bytes must fit inside it. A number goes in as [`put`](@/core-reference.md#put) puts one into a vector of the type, so a number the type has no room for is an error, and a record must be of the type named. Like `put`, it writes over the vector in place when nothing else holds it, so a loop that fills a buffer with `set` copies nothing.

```ashly
(require (ashly bytes))                                       ; true
(bytes:write (fill :uint8 4) :int16 1 -2)                     ; [0 254 255 0]
(bytes:write (fill :uint8 4) :float32 0 1.5f :order :big)     ; [63 192 0 0]
(bytes:write (fill :uint8 4) :uint8 0 256)                    ; error: out of range for uint8: 256
```

## ashly/csv {#csv}

`ashly/csv` reads and writes CSV, the comma-separated text that spreadsheets and databases export, as RFC 4180 lays it out. Every field reads as a string exactly as written, spaces included, so you turn numbers into numbers yourself with [`number`](@/core-reference.md#number), and every row has as many fields as the first.

```ashly-repl
user> (require (ashly csv))
true
user> (csv:parse "name,songs\nElf,3\n\"King, the\",12\n")
(("name" "songs") ("Elf" "3") ("King, the" "12"))
user> (csv:parse "name,songs\nElf,3\n" :header true)
({"name" "Elf" "songs" "3"})
user> (csv:string (list (list "name" "note") (list "Elf" "says \"hi\", twice")))
"name,note\u000d
Elf,\"says \"\"hi\"\", twice\"\u000d
"
```

A large file, or a response's body, reads as a stream a row at a time:

```ashly-repl
user> (collect (csv:stream (list "id,name\n1,E" "lf\n2,King\n") :header true))
({"id" "1" "name" "Elf"} {"id" "2" "name" "King"})
```

[`(csv:parse text :header false)`](#csv-parse)
: The rows of CSV text

[`(csv:string rows)`](#csv-string)
: The rows written as CSV text

[`(csv:stream chunks :header false)`](#csv-stream)
: A stream of the rows of CSV text read in chunks

### `(csv:parse text :header false)` {#csv-parse}

Reads CSV text, a string or a `:uint8` vector of UTF-8 bytes, into a list of rows, each a list of its fields as strings. Fields are separated by commas and a row ends at `\r\n` or `\n`, so files written on any system read alike, and a line break after the last row is optional. A field in double quotes can hold commas, line breaks and quotes, each quote written twice as `""`. Every field is kept exactly as written, spaces and invisible characters such as no-break spaces included, and an empty field is `""`. CSV has no null, so `NULL` is just text.

With `:header true`, the first row names the columns, and each later row comes back as a [table](@/core-reference.md#mappings) of its fields by those names.

Every row has as many fields as the first, and a row with another count is an error naming the line it starts on. A quote inside a field without quotes, text after a closing quote, a quote left open, a byte order mark, a NUL byte and bytes that aren't UTF-8 are errors naming the line and column, and so is a column name given twice. Each is of kind `:value`.

```ashly
(require (ashly csv))                                  ; true
(csv:parse "a,b\n1,\"x, y\"\n")                        ; (("a" "b") ("1" "x, y"))
(csv:parse "id,name\n7,Elf" :header true)              ; ({"id" "7" "name" "Elf"})
(csv:parse " 1 ,,NULL")                                ; ((" 1 " "" "NULL"))
(csv:parse "a,b\n1,2,3")                               ; error: wrong number of fields at line 2: 3, not 2
(csv:parse "a\"b")                                     ; error: not valid CSV at line 1, column 2
```

### `(csv:string rows)` {#csv-string}

Writes rows as CSV text, each row a list or vector of fields, and ends every row with `\r\n`, the last one too. A field is a string, a number, written as [`string`](@/core-reference.md#string) writes it, or a symbol or keyword, written by its name. A field holding a comma, a double quote or a line break is written in double quotes with its quotes doubled, and any other field as it is.

Every row needs at least one field, and as many as the first. CSV has no null, so `()`, `true` and anything else that isn't a string, number, symbol or keyword is an error of kind `:type`, leaving you to choose what an empty value is written as.

```ashly
(require (ashly csv))                                  ; true
(csv:parse (csv:string (list (list "a,b" 1 :x))))      ; (("a,b" "1" "x"))
(csv:string (list (list "a") (list "a" "b")))          ; error: wrong number of fields in row 2: 2, not 1
(csv:string (list (list ())))                          ; error: not a CSV field: ()
```

### `(csv:stream chunks :header false)` {#csv-stream}

Gives a [stream](@/core-reference.md#streams) of the rows [`csv:parse`](#csv-parse) would give, from a series of strings and `:uint8` vectors read as one text run together. It takes a chunk only when the next row needs it, so a file's chunks from [`file:chunks`](#file-lines) or a response's body from [`http:request`](#http-request) is read a row at a time, whatever its size. The lines an error names count from the start of the first chunk.

```ashly
(require (ashly csv))                                                    ; true
(collect (csv:stream (list "a,b\u000d" "\n1,2\n")))                     ; (("a" "b") ("1" "2"))
(collect (csv:stream (list "a,b\n" "1,2,3\n")))                           ; error: wrong number of fields at line 2: 3, not 2
```

## ashly/decimal {#decimal}

`ashly/decimal` computes exactly in base ten, for money and anything else where 0.1 has to stay 0.1. A decimal is a record holding its digits as one integer and how many of them come after the point. Integers mix with decimals wherever a decimal is taken, but floats don't: a float has lost digits before any function sees it, so you make a decimal from its text.

```ashly-repl
user> (require (ashly decimal))
true
user> (+ 0.1 0.2)
0.30000000000000004
user> (decimal:string (decimal:+ (decimal:decimal "0.1") (decimal:decimal "0.2")))
"0.3"
user> (decimal:decimal "19.99")
#[decimal:decimal :digits 1_999 :places 2]
user> (decimal:string (decimal:/ (decimal:decimal "100") 3 :places 2) :places 2)
"33.33"
```

[`(decimal:decimal value)`](#decimal-decimal)
: A decimal made from text or an integer

[`(decimal:+ decimal...)`](#decimal-+)
: The exact sum

[`(decimal:- decimal more...)`](#decimal-+)
: The first less the others, or one negated

[`(decimal:* decimal...)`](#decimal-+)
: The exact product

[`(decimal:/ decimal divisor :places false :rounding :half-even)`](#decimal-/)
: The quotient, exact or rounded to places

[`(decimal:round decimal :places 0 :rounding :half-even)`](#decimal-round)
: The decimal rounded to places

[`(decimal:< decimal more...)`](#decimal-less)
: Whether each is below the next

[`(decimal:<= decimal more...)`](#decimal-less)
: Whether each is at most the next

[`(decimal:> decimal more...)`](#decimal-less)
: Whether each is above the next

[`(decimal:>= decimal more...)`](#decimal-less)
: Whether each is at least the next

[`(decimal:string decimal :places 0)`](#decimal-string)
: The decimal as text

[`(decimal:float64 decimal)`](#decimal-float64)
: The nearest float

[`(decimal:int decimal)`](#decimal-float64)
: The whole part

A decimal never keeps a zero at the end of its digits after the point, so 1.50 and 1.5 are the same decimal and [`=`](@/core-reference.md#=) holds between them. A decimal is never `=` to an integer, since a record is equal only to a record of its type, and it can't be a table key. Core's own arithmetic and comparisons don't take decimals, so a script uses the ones here.

### `(decimal:decimal value)` {#decimal-decimal}

Takes a string, an integer or a decimal. A string is an optional `-`, digits, and optionally a point and more digits, with whitespace around it left out. A float is an error, since it has already lost digits: `888_888_888_888_888.33` reads as the float 888_888_888_888_888.4.

```ashly
(require (ashly decimal))   ; true
(decimal:decimal "19.99")   ; #[decimal:decimal :digits 1_999 :places 2]
(decimal:decimal " -1.50")  ; #[decimal:decimal :digits -15 :places 1]
(decimal:decimal 42)        ; #[decimal:decimal :digits 42 :places 0]
(decimal:decimal "1e5")     ; error: not a decimal: "1e5"
(decimal:decimal 0.15)      ; error: not of type :int, :string or decimal: 0.15
```

### `(decimal:+ decimal...)`<br>`(decimal:- decimal more...)`<br>`(decimal:* decimal...)` {#decimal-+}

Add, subtract and multiply exactly, taking decimals and integers. With no arguments, `decimal:+` gives 0 and `decimal:*` gives 1, and `decimal:-` of one decimal negates it.

```ashly
(require (ashly decimal))                                 ; true
(decimal:string (decimal:+ (decimal:decimal "0.1") 2))    ; "2.1"
(decimal:string (decimal:- 1 (decimal:decimal "0.75")))   ; "0.25"
(decimal:string (decimal:* (decimal:decimal "19.99") 3))  ; "59.97"
(decimal:string (decimal:- (decimal:decimal "0.05")))     ; "-0.05"
(decimal:+ 1 0.5)                                         ; error: not of type :int or decimal: 0.5
```

### `(decimal:/ decimal divisor :places false :rounding :half-even)` {#decimal-/}

Divides. Without `:places` it gives the exact quotient, and a quotient whose digits never end is an error. With `:places` it rounds the quotient to that many places after the point, as [`decimal:round`](#decimal-round) does.

```ashly
(require (ashly decimal))                                   ; true
(decimal:string (decimal:/ 10 4))                           ; "2.5"
(decimal:string (decimal:/ 10 3 :places 2))                 ; "3.33"
(decimal:string (decimal:/ 2 3 :places 2))                  ; "0.67"
(decimal:string (decimal:/ 2 3 :places 2 :rounding :down))  ; "0.66"
(decimal:/ 10 3)                                            ; error: no exact quotient: 10 / 3
(decimal:/ 1 0)                                             ; error: division by zero
```

### `(decimal:round decimal :places 0 :rounding :half-even)` {#decimal-round}

Rounds to `:places` places after the point. `:rounding` says how: `:half-even` takes a half to the even neighbor, as core's [`round`](@/core-reference.md#floor) does, `:half-up` takes a half away from zero, `:down` goes toward zero, `:floor` toward negative infinity and `:ceiling` toward positive infinity.

```ashly
(require (ashly decimal))                                                    ; true
(decimal:string (decimal:round (decimal:decimal "2.5")))                     ; "2"
(decimal:string (decimal:round (decimal:decimal "2.5") :rounding :half-up))  ; "3"
(decimal:string (decimal:round (decimal:decimal "-2.7") :rounding :down))    ; "-2"
(decimal:string (decimal:round (decimal:decimal "1.015") :places 2))         ; "1.02"
(decimal:round 1 :rounding :up)                                              ; error: not a rounding: :up
```

### `(decimal:< decimal more...)`<br>`(decimal:<= decimal more...)`<br>`(decimal:> decimal more...)`<br>`(decimal:>= decimal more...)` {#decimal-less}

Compare decimals and integers by their exact values, each with the next, as core's [`<`](@/core-reference.md#less) compares numbers.

```ashly
(require (ashly decimal))                  ; true
(decimal:< 1 (decimal:decimal "1.5") 2)    ; true
(decimal:>= 2 (decimal:decimal "2.00") 1)  ; true
(decimal:> 2 1 1)                          ; false
```

### `(decimal:string decimal :places 0)` {#decimal-string}

Writes the decimal as text, with at least `:places` digits after the point, so prices show their cents. It never rounds, which is [`decimal:round`](#decimal-round)'s work.

```ashly
(require (ashly decimal))                             ; true
(decimal:string (decimal:decimal "1.5"))              ; "1.5"
(decimal:string (decimal:decimal "1.5") :places 2)    ; "1.50"
(decimal:string (decimal:decimal "1.234") :places 2)  ; "1.234"
(decimal:string 42 :places 2)                         ; "42.00"
```

### `(decimal:float64 decimal)`<br>`(decimal:int decimal)` {#decimal-float64}

`decimal:float64` gives the float nearest the decimal, and `decimal:int` its whole part, cut toward zero as [`int`](@/core-reference.md#int) cuts a float.

```ashly
(require (ashly decimal))                    ; true
(decimal:float64 (decimal:decimal "19.99"))  ; 19.99
(decimal:int (decimal:decimal "-7.9"))       ; -7
```

## ashly/deflate {#deflate}

`ashly/deflate` compresses and decompresses raw deflate, the compression inside ZIP files and of [`ashly/gzip`](#gzip) and [`ashly/zlib`](#zlib) without their headers or checksums. Use it when a format holds deflate data of its own, and gzip or zlib when you choose the format yourself, since raw deflate carries no checksum to catch damage.

```ashly-repl
user> (require (ashly deflate))
true
user> (deflate:compress "elf king")
[75 205 73 83 200 206 204 75 7 0]
user> (decode (deflate:decompress #1))
"elf king"
```

[`(deflate:compress data :level 6)`](#deflate-compress)
: The bytes compressed

[`(deflate:decompress data)`](#deflate-decompress)
: The bytes compressed data holds

[`(deflate:stream chunks)`](#deflate-stream)
: A stream of the bytes compressed data holds, read in chunks

### `(deflate:compress data :level 6)` {#deflate-compress}

Compresses a string, as its UTF-8 bytes, a `:uint8` vector, or a series of them run together, such as a list or the [stream](@/core-reference.md#streams) of a file's chunks, and gives the compressed bytes as a `:uint8` vector. `:level` runs from 0, which stores the bytes as they are, to 9, the smallest output and the slowest, and 6 is the balance zlib itself chooses. A level outside 0 to 9 is an error of kind `:value`.

```ashly
(require (ashly deflate))                                       ; true
(deflate:compress "elf king" :level 0)                          ; [1 8 0 247 255 101 108 102 32 107 105 110 103]
```

### `(deflate:decompress data)` {#deflate-decompress}

Gives the bytes compressed data holds as a `:uint8` vector, which [`decode`](@/core-reference.md#encode) turns into a string when they're text. The data is a `:uint8` vector or a series of chunks run together. A back reference to bytes before the start of the data is an error, as any decoder must refuse it. Data that isn't valid, that ends early, that has anything after its end or that holds nothing at all is an error of kind `:value`.

```ashly
(require (ashly deflate))                                       ; true
(decode (deflate:decompress (vector :uint8 75 205 73 3 0)))     ; "elf"
(deflate:decompress (vector :uint8 3 2 0))                      ; error: not valid deflate data
```

### `(deflate:stream chunks)` {#deflate-stream}

Gives a [stream](@/core-reference.md#streams) of the bytes compressed data holds, as `:uint8` vectors of at most 65,536 bytes each, from a series of chunks such as a file's from [`file:chunks`](#file-lines) or a response's body from [`http:request`](#http-request). It takes a chunk only when the next piece needs it, so compressed data of any size is read without holding it whole. It checks what [`deflate:decompress`](#deflate-decompress) checks, and a fault found as the chunks end is an error as the stream ends.

```ashly
(require (ashly deflate))                                       ; true
(collect (deflate:stream (list (deflate:compress "elf"))))      ; ([101 108 102])
```

## ashly/file {#file}

`ashly/file` reads and writes files, lists and walks directories, and makes, removes, renames and copies them. Its path functions join, take apart and match paths as text. A path is a string, and a relative one starts from the directory you run `ashly` in. Separate its parts with `/`, which every system takes, Windows included. With this file there, in a directory `songs`:

```text,name=songs/elf.txt
Elf
```

you can read its bytes one at a time or many at once:

```ashly-repl
user> (require (ashly file))
true
user> (file:list "songs")
("songs/elf.txt")
user> (file:size "songs/elf.txt")
3
user> (file:byte "songs/elf.txt" 0)
69
user> (file:read (fill :uint8 3) "songs/elf.txt" 0)
[69 108 102]
user> (join (map 'character #1))
"Elf"
```

or go through a file a line or a chunk at a time, however large it is:

```ashly-repl
user> (collect (file:lines "songs/elf.txt"))
("Elf")
user> (collect (file:chunks "songs/elf.txt"))
([69 108 102])
```

and write files of your own, from strings or bytes:

```ashly-repl
user> (file:write "Elf" "songs/copy.txt" 0)
"Elf"
user> (file:append " King" "songs/copy.txt")
" King"
user> (file:size "songs/copy.txt")
8
user> (file:replace "Erlking" "songs/copy.txt")
"Erlking"
user> (file:size "songs/copy.txt")
7
```

[`(file:read buffer path position)`](#file-read)
: Fills the buffer with the file's bytes

[`(file:byte path position)`](#file-byte)
: The file's byte at a position

[`(file:lines path)`](#file-lines)
: A stream of the file's lines

[`(file:chunks path)`](#file-lines)
: A stream of the file's bytes in vectors

[`(file:size path)`](#file-size)
: How many bytes the file holds

[`(file:list path)`](#file-list)
: The paths of a directory's entries

[`(file:directory? path)`](#file-directory?)
: Whether the path is a directory

[`(file:walk path :into (always true))`](#file-walk)
: A stream of every path below a directory

[`(file:info path)`](#file-info)
: What the path is, its size, time and permissions

[`(file:join path more...)`](#file-join)
: The paths joined with one `/` between each

[`(file:name path)`](#file-name)
: The path's last part

[`(file:parent path)`](#file-name)
: The path without its last part

[`(file:stem path)`](#file-name)
: The last part without its extension

[`(file:extension path)`](#file-name)
: What follows the last part's last `.`

[`(file:normalize path)`](#file-normalize)
: The path written plainly

[`(file:relative path base)`](#file-relative)
: The path naming it from another directory

[`(file:matches? path pattern)`](#file-matches?)
: Whether the path matches a glob

[`(file:write data path position)`](#file-write)
: Writes data into the file from a position

[`(file:append data path)`](#file-append)
: Writes data at the end of the file

[`(file:resize path size)`](#file-resize)
: Cuts the file short or lengthens it

[`(file:replace data path)`](#file-replace)
: Replaces the whole file safely

[`(file:make-directory path)`](#file-make-directory)
: Makes a directory and any missing above it

[`(file:remove path)`](#file-remove)
: Removes a file or a whole directory

[`(file:rename path new-path)`](#file-rename)
: Moves a file or directory to a new path

[`(file:copy path new-path)`](#file-copy)
: Copies a file to a new path

[`(file:temporary-file)`](#file-temporary)
: A new empty file, removed when you're done

[`(file:temporary-directory)`](#file-temporary)
: A new empty directory, removed when you're done

[`(file:granted? path :write false)`](#file-granted?)
: Tells whether the script may read or write a path

These functions are in `ashly/file`, a module of the standard library, so a file requires it with `(require (ashly file))` before calling them. They give the bytes of a file, and what those bytes mean is up to your script: [`character`](@/core-reference.md#character) turns a byte of Latin-1 text into its character, and [`ashly/bits`](#bits) combines bytes into larger numbers. What they write is a string, as its UTF-8 bytes, or a `:uint8` vector of bytes.

A position counts bytes from 0, and reading or writing before the start or past the end of a file is an error of kind `:missing`. A path that can't be read or written, or a directory given where a file is wanted, is an error of kind `:system` that names the path and the reason the system gives.

A script reaches only the files it has been granted. `ashly` grants every file unless you narrow it with [`--grant-read`](@/manual.md#getting-started) and the other `--grant` options, and a program embedding Ashly grants what it chooses. A path outside its grants is an error of kind `:system` whose reason is `not granted`, as `cannot read /etc/passwd: not granted`. A path is checked after its symbolic links are followed and its `..` parts are taken out, so neither can lead outside a grant, while [`file:info`](#file-info), [`file:remove`](#file-remove) and [`file:rename`](#file-rename) check where a link itself stands. The temporary files and directories a script makes are its own to read and write whatever it has been granted. `~` is a shell's shorthand that the system doesn't expand, so a path holding it names a directory called `~`.

A name that isn't valid text can't be a string, so [`file:list`](#file-list) and [`os:arguments`](#arguments) give such a name as a vector of the system's units. On Linux, macOS and the BSDs that is a `:uint8` vector of the name's bytes, which aren't valid UTF-8, and on Windows a `:uint16` vector of its UTF-16 units, which hold a lone surrogate. Every function here takes a path written that way too.

### `(file:read buffer path position)` {#file-read}

Fills the buffer, a `:uint8` [vector](@/core-reference.md#vectors), with the file's bytes from the position on, as many as the buffer holds, and gives it back. When nothing else holds the buffer, as when a variable is set to a read of itself, the bytes go over the buffer's own memory, so a loop reading a large file in pieces makes no new vector after its first. When something else holds it, that stays as it was and the read gives a new vector. A buffer reaching past the file's end is an error, so read the last piece into a shorter buffer, sized with [`file:size`](#file-size).

```ashly
(require (ashly file))                          ; true
(file:read (fill :uint8 2) "songs/elf.txt" 1)   ; [108 102]
(file:read (fill :uint8 2) "songs/elf.txt" 2)   ; error: no such byte in songs/elf.txt: 3
(file:read [1 2] "songs/elf.txt" 0)             ; error: not of type (vector :uint8): [1 2]
```

### `(file:byte path position)` {#file-byte}

Gives the file's byte at the position, an integer from 0 to 255, and makes no vector, so it suits formats read a few bytes at a time. A function of yours that reads a number from bytes can take the function that gives them, so it works over a file and over a vector alike.

```ashly
(require (ashly file))                              ; true
(file:byte "songs/elf.txt" 2)                       ; 102
(fn word (byte at)
  (+ (call byte at) (* 256 (call byte (+ at 1)))))  ; word
(word (partial 'file:byte "songs/elf.txt") 0)       ; 27_717
(word (partial 'get (vector :uint8 69 108)) 0)      ; 27_717
(file:byte "songs/elf.txt" 3)                       ; error: no such byte in songs/elf.txt: 3
```

### `(file:lines path)`<br>`(file:chunks path)` {#file-lines}

`file:lines` gives a [stream](@/core-reference.md#streams) of the file's lines, each without the `\n` or `\r\n` that ends it, and `file:chunks` a stream of its bytes as `:uint8` vectors of 65,536 bytes, the last one shorter. They read the file as you take from the stream, so a file of any size goes through in little memory, and [`json:stream`](#json-stream) reads JSON from the chunks as they come.

The file opens when you take the first item, and closes when the stream ends or nothing holds the stream any more. A stream goes on reading the file it opened even when its path is renamed or replaced. A line that isn't valid UTF-8 is an error of kind `:value`, so a file that isn't text is read by its chunks.

```ashly
(require (ashly file))                                     ; true
(length (file:write "Elf\nKing\n" "songs/two.txt" 0))      ; 9
(collect (file:lines "songs/two.txt"))                     ; ("Elf" "King")
(collect (file:chunks "songs/two.txt"))                    ; ([69 108 102 10 75 105 110 103 10])
(next (file:lines "songs/none.txt"))                       ; error: cannot read songs/none.txt: No such file or directory (os error 2)
```

### `(file:size path)` {#file-size}

Gives how many bytes the file holds. A directory isn't a file, so it is an error.

```ashly
(require (ashly file))         ; true
(file:size "songs/elf.txt")    ; 3
(file:size "songs")            ; error: cannot read songs: Is a directory (os error 21)
(file:size "songs/king.txt")   ; error: cannot read songs/king.txt: No such file or directory (os error 2)
```

### `(file:list path)` {#file-list}

Gives a list of the paths of the directory's entries, each the directory's path joined to the entry's name with `/` on every system, so each can go straight to another function here. The list holds every name but `.` and `..`, hidden ones included, sorted by the code points of their characters, so a directory lists in the same order on every system. A byte or unit that isn't part of a character sorts by its own value.

```ashly
(require (ashly file))                  ; true
(file:list "songs")                     ; ("songs/elf.txt")
(map 'file:size (file:list "songs"))    ; (3)
(file:list "songs/elf.txt")             ; error: cannot list songs/elf.txt: Not a directory (os error 20)
```

### `(file:directory? path)` {#file-directory?}

Tells whether the path is a directory, following a symbolic link to what it names. A path that names nothing, or that the system won't let you reach, isn't one, while a path the script hasn't been granted is an error.

```ashly
(require (ashly file))               ; true
(file:directory? "songs")            ; true
(file:directory? "songs/elf.txt")    ; false
(file:directory? "songs/king.txt")   ; false
```

### `(file:granted? path :write false)` {#file-granted?}

Tells whether the script may read the path, or write it when `:write` is true, checking it as [`file:read`](#file-read) and [`file:write`](#file-write) do, so a script run with too little can say what it needs before it starts. It is true of every path when the script has been granted every file, as `ashly` grants unless a `--grant` option narrows it.

```ashly
(require (ashly file))                          ; true
(file:granted? "songs/elf.txt")                 ; true
(file:granted? "songs" :write true)             ; true
(or (file:granted? "songs" :write true)
    (error "run me with --grant-write songs"))  ; true
```

### `(file:walk path :into (always true))` {#file-walk}

Gives a [stream](@/core-reference.md#streams) of every path below the directory, each written as [`file:list`](#file-list) writes one. A directory comes just before the paths inside it, and the paths within each directory come in `file:list`'s order. The walk reads a directory only when you take the path after it, so taking the first few paths of a large tree reads only what they need. A symbolic link is given as a path and never followed, even to a directory, so a walk can't loop or leave the tree.

Before going into a directory, the walk calls `:into` with its path, and when that gives `false` it leaves the directory's contents out without reading them, so `(fn (directory) (not (ends-with? directory "/.git")))` skips a repository's history. A path that isn't a directory, or a directory that can't be read, is an error when the walk reaches it.

```ashly
(require (ashly file))                                                ; true
(file:make-directory "songs/old")                                     ; "songs/old"
(file:write "Erlking" "songs/old/erlking.txt" 0)                      ; "Erlking"
(collect (file:walk "songs"))                                         ; ("songs/elf.txt" "songs/old" "songs/old/erlking.txt")
(collect (file:walk "songs" :into (fn (directory) false)))            ; ("songs/elf.txt" "songs/old")
(next (file:walk "songs/elf.txt"))                                    ; error: cannot list songs/elf.txt: Not a directory (os error 20)
```

### `(file:info path)` {#file-info}

Gives a table describing the path itself, such as `{:kind :file :size 3 :modified 1764950400000000 :permissions 420}`.

- `:kind` is `:file`, `:directory`, `:link` for a symbolic link, or `:other` for a device, a pipe or a socket.
- `:size` is how many bytes a file holds, and 0 for anything else.
- `:modified` is when the path last changed, in microseconds since 1970, as [`os:time`](#time) counts.
- `:permissions` holds the permission bits Linux, macOS and the BSDs keep, so 420 is `rw-r--r--`. Windows keeps only a read-only flag, so there it is 292 for a read-only path and 438 otherwise.

A symbolic link is described as itself, and its table also holds `:target`, the path it points to as the link writes it, relative to the link's directory unless it's absolute. The other functions here follow a link to what it points to, so ask `file:info` when the link itself matters.

```ashly
(require (ashly file))                       ; true
(get (file:info "songs/elf.txt") :kind)      ; :file
(get (file:info "songs/elf.txt") :size)      ; 3
(get (file:info "songs") :kind)              ; :directory
(file:info "songs/king.txt")                 ; error: cannot read songs/king.txt: No such file or directory (os error 2)
```

### `(file:join path more...)` {#file-join}

Joins the paths with exactly one `/` between each and the next, and gives the path they make. An empty path adds nothing. A path after the first that starts at a root, such as `/old`, can't go below the paths before it, so it's an error. Like the other path functions here, it works on the text alone and never looks at the files.

```ashly
(require (ashly file))                        ; true
(file:join "songs/" "old" "erlking.txt")      ; "songs/old/erlking.txt"
(file:join "songs" "/old")                    ; error: absolute after the first part: /old
```

### `(file:name path)`<br>`(file:parent path)`<br>`(file:stem path)`<br>`(file:extension path)` {#file-name}

`file:name` gives the path's last part, and `file:parent` the path before it, or `"."` when there's nothing before it, so the parent always names a directory. `file:extension` gives what follows the name's last `.`, and `file:stem` the name before that `.`. A name whose only `.` is its first character, such as `.bashrc`, has no extension, which gives `""`. A trailing `/` is passed over. A root, or a path whose last part is `.` or `..`, has no name, and a root alone has no parent, so asking for them is an error.

```ashly
(require (ashly file))                                                             ; true
(file:name "songs/elf.tar.gz")                                                     ; "elf.tar.gz"
(file:parent "songs/elf.tar.gz")                                                   ; "songs"
(file:stem "songs/elf.tar.gz")                                                     ; "elf.tar"
(file:extension "songs/elf.tar.gz")                                                ; "gz"
(file:parent "elf.txt")                                                            ; "."
(file:extension ".bashrc")                                                         ; ""
(file:join (file:parent "songs/elf.flac") (string (file:stem "songs/elf.flac") ".mp3"))   ; "songs/elf.mp3"
(file:name "/")                                                                    ; error: no name: /
```

### `(file:normalize path)` {#file-normalize}

Gives the path written plainly, with no doubled `/`, no `.` part and no trailing `/`, and with each part that a `..` follows removed along with the `..`. It reads only the text, so it works on a path you're about to create. A `..` after a symbolic link to a directory removes the link's name, though the system would go to the parent of the directory the link points to.

```ashly
(require (ashly file))                          ; true
(file:normalize "songs//./old/../elf.txt/")     ; "songs/elf.txt"
(file:normalize "../songs")                     ; "../songs"
(file:normalize "songs/..")                     ; "."
```

### `(file:relative path base)` {#file-relative}

Gives the path that names `path` starting from the directory `base`, both normalized first. The two have to be both relative, or both absolute from the same root, and `base` can't climb out with `..` past the parts it shares with `path`, since the text alone doesn't say where that leads.

```ashly
(require (ashly file))                                 ; true
(file:relative "songs/old/erlking.txt" "songs")        ; "old/erlking.txt"
(file:relative "songs/elf.txt" "songs/old")            ; "../elf.txt"
(file:relative "/songs" "songs")                       ; error: cannot relate /songs to songs
```

### `(file:matches? path pattern)` {#file-matches?}

Tells whether the whole path matches the pattern, a glob compared with the path one part at a time. Within a part, `*` matches any run of characters, `?` any one character, `[a-z]` one character in a class and `[!a-z]` one outside it. A part that is `**` alone matches any number of parts, none included. `*` and `?` match a leading `.` as any other character, and case counts on every system. No character escapes another, so to match `*`, `?` or `[` itself, put it in a class, as `[*]`. With [`file:walk`](#file-walk), it finds files:

```ashly
(require (ashly file))                                                                ; true
(file:matches? "songs/elf.txt" "songs/*.txt")                                         ; true
(file:matches? "songs/old/erlking.txt" "songs/*.txt")                                 ; false
(file:matches? "songs/old/erlking.txt" "songs/**/*.txt")                              ; true
(file:make-directory "songs/old")                                                     ; "songs/old"
(file:write "Erlking" "songs/old/erlking.txt" 0)                                      ; "Erlking"
(filter (fn (path) (file:matches? path "**/*.txt")) (collect (file:walk "songs")))    ; ("songs/elf.txt" "songs/old/erlking.txt")
(file:matches? "songs" "[songs")                                                      ; error: unclosed [ in pattern: [songs
```

### `(file:write data path position)` {#file-write}

Writes the data, a string or a `:uint8` vector, into the file from the position on, and gives the data back. A string is written as its UTF-8 bytes, a newline as the single byte 10 on every system. The bytes go over what the file held there, and the file grows when they reach past its end. A missing file is made, though its directory has to exist. The position can be anywhere from 0 to the file's size, so writing at the size adds to the end, and a position past the size is an error, so a file never gets a gap. Each write reaches the system before it returns, so a read after it, by your script or another program, sees it.

```ashly
(require (ashly file))                                          ; true
(file:write "Elf" "songs/elves.txt" 0)                          ; "Elf"
(file:write "ves" "songs/elves.txt" 2)                          ; "ves"
(join (map 'character (file:read (fill :uint8 5) "songs/elves.txt" 0)))   ; "Elves"
(file:write "!" "songs/elves.txt" 9)                            ; error: no such byte in songs/elves.txt: 9
(file:write 3 "songs/elves.txt" 0)                              ; error: not of type :string or (vector :uint8): 3
```

### `(file:append data path)` {#file-append}

Writes the data after the file's last byte and gives it back, making the file when it's missing. An append always goes to the end, even when another program is adding to the same file, so it suits a log.

```ashly
(require (ashly file))                  ; true
(file:append "Elf " "songs/log.txt")    ; "Elf "
(file:append "King" "songs/log.txt")    ; "King"
(file:size "songs/log.txt")             ; 8
```

### `(file:resize path size)` {#file-resize}

Makes the file the size given in bytes, cutting off the bytes past it or adding zero bytes to reach it, and gives the path back. A missing file is made.

```ashly
(require (ashly file))                           ; true
(file:resize "songs/elf.txt" 2)                  ; "songs/elf.txt"
(file:read (fill :uint8 2) "songs/elf.txt" 0)    ; [69 108]
(file:resize "songs/elf.txt" 4)                  ; "songs/elf.txt"
(file:read (fill :uint8 4) "songs/elf.txt" 0)    ; [69 108 0 0]
(file:resize "songs/elf.txt" -1)                 ; error: below 0: -1
```

### `(file:replace data path)` {#file-replace}

Replaces the whole file with one holding just the data, and gives the data back. It writes a new file beside the old one, waits until the disk holds it, and renames it over the old one, so a crash or another program reading meanwhile finds the old file or the new one whole. Use it to save a file that matters, such as a configuration or a game's progress. A missing file is made. The new file keeps the old one's permissions from its first byte, so nobody the old file kept out can read it while it's written, but not the set-user-ID, set-group-ID and sticky bits, which new contents shouldn't inherit. When the path is a symbolic link, the file the link points to is replaced and the link stays. A file you can't write is refused, and so is anything that isn't a file, such as a directory.

```ashly
(require (ashly file))                       ; true
(file:replace "Elf King" "songs/elf.txt")    ; "Elf King"
(file:size "songs/elf.txt")                  ; 8
(file:replace "Elf" "songs")                 ; error: cannot write songs: Is a directory (os error 21)
```

### `(file:make-directory path)` {#file-make-directory}

Makes the directory, along with any missing directories above it, and gives the path back. A directory that's already there is left as it is, so you can make sure one exists before writing into it. A file in its place is an error.

```ashly
(require (ashly file))                               ; true
(file:make-directory "songs/new/old")                ; "songs/new/old"
(file:directory? "songs/new")                        ; true
(file:make-directory "songs")                        ; "songs"
(file:make-directory "songs/elf.txt")                ; error: cannot make songs/elf.txt: File exists (os error 17)
```

### `(file:remove path)` {#file-remove}

Removes a file, a symbolic link or a directory with everything inside it, and gives the path back. A link is removed itself and never what it points to, so removing a directory never reaches past a link inside it. A path that names nothing is an error, which tells you about a mistyped name. A root directory, or a path ending in `.` or `..`, is refused, so `(file:remove ".")` can't empty the directory you're in.

```ashly
(require (ashly file))                ; true
(file:remove "songs/elf.txt")         ; "songs/elf.txt"
(file:list "songs")                   ; ()
(file:remove "songs")                 ; "songs"
(file:remove "songs")                 ; error: cannot remove songs: No such file or directory (os error 2)
(file:remove ".")                     ; error: cannot remove a root, . or ..: .
```

### `(file:rename path new-path)` {#file-rename}

Moves a file, a symbolic link or a directory to the new path and gives the new path back. A file already at the new path is replaced, and anyone reading it meanwhile finds the old file or the new one whole. Moving onto a directory, or moving a directory onto anything already there, is refused. A rename stays on one disk, so moving to another disk is an error, and you can [`file:copy`](#file-copy) and then [`file:remove`](#file-remove) instead.

```ashly
(require (ashly file))                                     ; true
(file:rename "songs/elf.txt" "songs/erlking.txt")          ; "songs/erlking.txt"
(file:list "songs")                                        ; ("songs/erlking.txt")
(file:rename "songs/erlking.txt" "songs")                  ; error: cannot rename songs/erlking.txt to songs: Is a directory (os error 21)
```

### `(file:copy path new-path)` {#file-copy}

Copies the file's bytes and permissions to the new path and gives the new path back, dropping the set-user-ID, set-group-ID and sticky bits as `cp` does. A file already at the new path is replaced whole, the way [`file:replace`](#file-replace) replaces one, so anyone reading it meanwhile finds the old file or the new one. When the path is a symbolic link, the file it points to is copied. A directory is refused, and so is a copy onto the file itself.

```ashly
(require (ashly file))                                ; true
(file:copy "songs/elf.txt" "songs/copy.txt")          ; "songs/copy.txt"
(file:size "songs/copy.txt")                          ; 3
(file:copy "songs/elf.txt" "songs/elf.txt")           ; error: cannot copy songs/elf.txt to songs/elf.txt: the same file
(file:copy "songs" "copy")                            ; error: cannot copy songs to copy: Is a directory (os error 21)
```

### `(file:temporary-file)`<br>`(file:temporary-directory)` {#file-temporary}

Makes a new, empty file or directory in [`os:temp-dir`](#os-dirs) and gives its path. Its name is `ashly-` and 16 random hexadecimal digits, so it never clashes with another, and only you can read or write it. A file that needs a name of its own, such as one ending in `.png` for another program, goes inside a temporary directory. Remove it with [`defer`](@/core-reference.md#defer) right after making it, so it goes however your code is left, an error included. Whatever is still there when the script ends is removed then, so a temporary you want to keep is one you rename elsewhere first.

```ashly
(require (ashly file))                                       ; true
(file:size (file:temporary-file))                            ; 0
(file:list (file:temporary-directory))                       ; ()
(starts-with? (file:name (file:temporary-file)) "ashly-")    ; true
(let ((dir (file:temporary-directory)))
  (defer (file:remove dir))
  (file:replace "Elf King" (file:join dir "elf.txt"))
  (file:size (file:join dir "elf.txt")))                     ; 8
```

## ashly/gzip {#gzip}

`ashly/gzip` compresses and decompresses gzip, the format of `.gz` files and of web servers' compressed responses. A gzip file holds one or more members, each the deflate compression of some bytes with a checksum, and reading one reads every member in turn, as `gzip -d` does. The zlib and raw deflate forms of the same compression are [`ashly/zlib`](#zlib) and [`ashly/deflate`](#deflate), and [`ashly/zstd`](#zstd) is a newer, faster format.

```ashly-repl
user> (require (ashly gzip))
true
user> (gzip:compress "elf king elf king elf king")
[31 139 8 0 0 0 0 0 0 255 75 205 73 83 200 206 204 75 87 72 69 103 0 0 185 163 55 221 26 0 0 0]
user> (decode (gzip:decompress #1))
"elf king elf king elf king"
```

[`(gzip:compress data :level 6)`](#gzip-compress)
: The bytes compressed

[`(gzip:decompress data)`](#gzip-decompress)
: The bytes compressed data holds

[`(gzip:stream chunks)`](#gzip-stream)
: A stream of the bytes compressed data holds, read in chunks

### `(gzip:compress data :level 6)` {#gzip-compress}

Compresses a string, as its UTF-8 bytes, a `:uint8` vector, or a series of them run together, such as a list or the [stream](@/core-reference.md#streams) of a file's chunks, and gives the compressed bytes as a `:uint8` vector. `:level` runs from 0, which stores the bytes as they are, to 9, the smallest output and the slowest, and 6 is the balance zlib itself chooses. A level outside 0 to 9 is an error of kind `:value`. The member written has no file name and a time of 0, so the same bytes always compress to the same output.

```ashly
(require (ashly gzip))                                          ; true
(length (gzip:compress (fill :uint8 100_000)))                  ; 132
(length (gzip:compress (fill :uint8 100_000) :level 0))         ; 100_038
(gzip:compress "elf" :level 10)                                 ; error: not a compression level: 10
```

### `(gzip:decompress data)` {#gzip-decompress}

Gives the bytes compressed data holds as a `:uint8` vector, which [`decode`](@/core-reference.md#encode) turns into a string when they're text. The data is a `:uint8` vector or a series of chunks run together. Every member's CRC-32 and length are checked, and a member's file name, comment and time are ignored. Data that isn't valid, that ends early, that has anything after its end or that holds nothing at all is an error of kind `:value`.

```ashly
(require (ashly gzip))                                          ; true
(decode (gzip:decompress (gzip:compress (list "elf " "king")))) ; "elf king"
(gzip:decompress (vector :uint8 1 2 3))                         ; error: not valid gzip data
```

### `(gzip:stream chunks)` {#gzip-stream}

Gives a [stream](@/core-reference.md#streams) of the bytes compressed data holds, as `:uint8` vectors of at most 65,536 bytes each, from a series of chunks such as a file's from [`file:chunks`](#file-lines) or a response's body from [`http:request`](#http-request). It takes a chunk only when the next piece needs it, so compressed data of any size is read without holding it whole. It checks what [`gzip:decompress`](#gzip-decompress) checks, and a fault found as the chunks end is an error as the stream ends.

```ashly
(require (ashly gzip))                                          ; true
(map 'length (collect (gzip:stream (gzip:compress (fill :uint8 100_000))))) ; (65_536 34_464)
```

## ashly/hash {#hash}

`ashly/hash` computes hashes of bytes: the cryptographic digests that check a download or name content, and the fast checksums that catch corruption or spread keys across buckets. Each hash takes a string, hashing its UTF-8 bytes, a `:uint8` vector, or a series of them, such as a list or the [stream](@/core-reference.md#streams) of a file's chunks, hashing their bytes one after another, so a file of any size is hashed without reading it into memory at once.

```ashly-repl
user> (require (ashly hash))
true
user> (require (ashly hex))
true
user> (hash:sha256 "abc")
[186 120 22 191 143 1 207 234 65 65 64 222 93 174 34 35 176 3 97 163 150 23 122 156 180 16 255 97
 242 0 21 173]
user> (hex:encode #1)
"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
user> (hash:crc32 "abc")
891_568_578
user> (= (hash:sha1 (list "a" "bc")) (hash:sha1 "abc"))
true
```

[`(hash:md5 data)`](#hash-md5)
: An MD5 or SHA-1 digest

[`(hash:sha1 data)`](#hash-md5)
: An MD5 or SHA-1 digest

[`(hash:sha224 data)`](#hash-sha256)
: A SHA-2 digest

[`(hash:sha256 data)`](#hash-sha256)
: A SHA-2 digest

[`(hash:sha384 data)`](#hash-sha256)
: A SHA-2 digest

[`(hash:sha512 data)`](#hash-sha256)
: A SHA-2 digest

[`(hash:sha512-224 data)`](#hash-sha256)
: A SHA-2 digest

[`(hash:sha512-256 data)`](#hash-sha256)
: A SHA-2 digest

[`(hash:sha3-224 data)`](#hash-sha3-256)
: A SHA-3 digest

[`(hash:sha3-256 data)`](#hash-sha3-256)
: A SHA-3 digest

[`(hash:sha3-384 data)`](#hash-sha3-256)
: A SHA-3 digest

[`(hash:sha3-512 data)`](#hash-sha3-256)
: A SHA-3 digest

[`(hash:blake2s data)`](#hash-blake3)
: A BLAKE2 or BLAKE3 digest

[`(hash:blake2b data)`](#hash-blake3)
: A BLAKE2 or BLAKE3 digest

[`(hash:blake3 data)`](#hash-blake3)
: A BLAKE2 or BLAKE3 digest

[`(hash:crc32 data)`](#hash-crc32)
: A CRC-32 or Adler-32 checksum

[`(hash:adler32 data)`](#hash-crc32)
: A CRC-32 or Adler-32 checksum

[`(hash:xxh32 data)`](#hash-xxh3)
: An xxHash hash

[`(hash:xxh64 data)`](#hash-xxh3)
: An xxHash hash

[`(hash:xxh3 data)`](#hash-xxh3)
: An xxHash hash

[`(hash:xxh128 data)`](#hash-xxh3)
: An xxHash hash

### `(hash:md5 data)`<br>`(hash:sha1 data)` {#hash-md5}

Give the 16-byte MD5 or the 20-byte SHA-1 digest as a `:uint8` vector. Both are broken for security, since anyone can make two inputs with the same digest, so use them only to check checksums already written with them, such as the MD5 sums published beside old downloads and the SHA-1 names of git's objects.

```ashly
(require (ashly hash))                                     ; true
(require (ashly hex))                                      ; true
(hex:encode (hash:md5 ""))                                 ; "d41d8cd98f00b204e9800998ecf8427e"
(hex:encode (hash:sha1 "abc"))                             ; "a9993e364706816aba3e25717850c26c9cd0d89d"
```

### `(hash:sha224 data)`<br>`(hash:sha256 data)`<br>`(hash:sha384 data)`<br>`(hash:sha512 data)`<br>`(hash:sha512-224 data)`<br>`(hash:sha512-256 data)` {#hash-sha256}

Give a SHA-2 digest as a `:uint8` vector, of 28, 32, 48 or 64 bytes as the name says, `sha512-224` and `sha512-256` being SHA-512 cut to 28 and 32 bytes. SHA-256 is the one most checksums and signatures use.

```ashly
(require (ashly hash))                                     ; true
(require (ashly hex))                                      ; true
(hex:encode (hash:sha224 "abc"))                           ; "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7"
(length (hash:sha512 "abc"))                               ; 64
```

### `(hash:sha3-224 data)`<br>`(hash:sha3-256 data)`<br>`(hash:sha3-384 data)`<br>`(hash:sha3-512 data)` {#hash-sha3-256}

Give a SHA-3 digest as a `:uint8` vector of 28, 32, 48 or 64 bytes. SHA-3 is built differently from SHA-2, so it stands if a flaw is ever found in SHA-2.

```ashly
(require (ashly hash))                                     ; true
(require (ashly hex))                                      ; true
(hex:encode (hash:sha3-256 ""))                            ; "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
```

### `(hash:blake2s data)`<br>`(hash:blake2b data)`<br>`(hash:blake3 data)` {#hash-blake3}

Give a BLAKE2s digest of 32 bytes, a BLAKE2b digest of 64 or a BLAKE3 digest of 32, as `:uint8` vectors. They're as secure as SHA-2 and faster, BLAKE3 most of all, and `b2sum` writes BLAKE2b's digest.

```ashly
(require (ashly hash))                                     ; true
(require (ashly hex))                                      ; true
(hex:encode (hash:blake3 "abc"))                           ; "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
(length (hash:blake2b "abc"))                              ; 64
```

### `(hash:crc32 data)`<br>`(hash:adler32 data)` {#hash-crc32}

Give the CRC-32 that zlib, gzip, ZIP and PNG use, or zlib's Adler-32, as an integer from 0 to 4294967295. They catch accidental changes only, since anyone can change data so that its checksum stays the same.

```ashly
(require (ashly hash))                                     ; true
(hash:crc32 "123456789")                                   ; 3_421_780_262
(hash:adler32 "Wikipedia")                                 ; 300_286_872
```

### `(hash:xxh32 data)`<br>`(hash:xxh64 data)`<br>`(hash:xxh3 data)`<br>`(hash:xxh128 data)` {#hash-xxh3}

Give an xxHash hash, the fastest here, for hash tables, caches and catching corruption, with the seed 0. `hash:xxh32` gives an integer from 0 to 4294967295. `hash:xxh64` and `hash:xxh3` give a 64-bit [word](#bits-words), below 0 when its highest bit is set, so [`uint64`](@/core-reference.md#uint8) gives the number `xxhsum` writes. `hash:xxh128` gives its 16 bytes as a `:uint8` vector, most significant first, as `xxhsum` writes them.

```ashly
(require (ashly hash))                                     ; true
(require (ashly hex))                                      ; true
(hash:xxh32 "abc")                                         ; 852_579_327
(hash:xxh64 "")                                            ; -1_205_034_819_632_174_695
(uint64 (hash:xxh64 ""))                                   ; 17_241_709_254_077_376_921
(hex:encode (hash:xxh128 "abc"))                           ; "06b05ab6733a618578af5f94892f3950"
```

## ashly/hex {#hex}

`ashly/hex` writes bytes as hexadecimal text, two digits a byte, as checksums and colors are often written, and reads them back.

```ashly-repl
user> (require (ashly hex))
true
user> (hex:encode "Elf")
"456c66"
user> (hex:decode "FF00aa")
[255 0 170]
```

[`(hex:encode data)`](#hex-encode)
: Bytes written as hexadecimal text

[`(hex:decode text)`](#hex-decode)
: The bytes hexadecimal text holds

### `(hex:encode data)` {#hex-encode}

Writes a `:uint8` vector, or a string as its UTF-8 bytes, as two lowercase hexadecimal digits a byte.

```ashly
(require (ashly hex))                                      ; true
(hex:encode (vector :uint8 0 15 171 255))                  ; "000fabff"
(hex:encode "é")                                           ; "c3a9"
```

### `(hex:decode text)` {#hex-decode}

Reads hexadecimal text, a string or a `:uint8` vector of its characters, two digits of either case a byte, and gives the bytes as a `:uint8` vector. A character that isn't a hexadecimal digit, or a last digit without its pair, is an error of kind `:value` naming its place, counted from 1.

```ashly
(require (ashly hex))                                      ; true
(hex:decode "000FabFF")                                    ; [0 15 171 255]
(hex:decode "0x12")                                        ; error: not valid hexadecimal at character 2
(hex:decode "abc")                                         ; error: not valid hexadecimal at character 3
```

## ashly/http {#http}

`ashly/http` asks web servers for pages and data. A request gives back a response table of the status, the headers and the body, which you read as you go, so a large download needn't fit in memory. `(http:text (http:request "https://example.com/"))` gives a page's text, and `(get (http:request url) :status)` its status. A request needs a server to answer it, so the examples here show the errors you get without one.

```ashly-repl
user> (require (ashly http))
true
user> (http:request "ftp://example.com/")
1:1: not an http or https URL: "ftp://example.com/"
```

[`(http:request url :method "GET" :headers {} :body () :timeout 30)`](#http-request)
: The server's response

[`(http:text response)`](#http-text)
: The rest of the body as a string

[`(http:lines response)`](#http-text)
: The rest of the body as a stream of lines

[`(http:serve listener handler)`](#http-serve)
: Answers requests with a handler

### `(http:request url :method "GET" :headers {} :body () :timeout 30)` {#http-request}

Sends a request and gives the response as a table of `:status`, an integer, `:headers`, a table with lowercase names, and `:body`, a [stream](@/core-reference.md#streams) of `:uint8` vectors that reads the body as you ask for it. Every status is a response, so a 404 is one you can read, and only failing to reach the server or read its answer is an error. A header the server sends twice has its values joined with `, `, except `set-cookie`, whose values come as a list.

The URL starts with `http:` or `https:`, and `https:` is encrypted with [`net:tls`](#net-tls). `:headers` is a table of names and values to send, and the client adds `host`, `user-agent`, `accept-encoding` and `connection` unless you give them yourself. A header or method holding a carriage return, a line feed or a NUL is an error of kind `:value` before anything is sent, so text from elsewhere can't add headers of its own. `:body` is a string, a `:uint8` vector, or a stream of them sent as it's read. `:timeout` is how many seconds to wait for the connection and for each piece of the answer, or `false` to wait as long as it takes. A redirect is followed for GET and HEAD, ten at most, without your `authorization` and `cookie` headers when it leads to another host or from `https` to `http`, and the connection closes once you have read the whole body. A response whose status line and headers pass 65,536 bytes is an error of kind `:system`, and so is a chunked body whose size line or trailers pass that many, so a server that never stops sending can't fill your memory.

```ashly
(require (ashly http))                                    ; true
(http:request "ftp://example.com/")                       ; error: not an http or https URL: "ftp://example.com/"
(http:request "http://127.0.0.1:1/")                      ; error: cannot connect to 127.0.0.1:1: Connection refused (os error 111)
```

### `(http:text response)`<br>`(http:lines response)` {#http-text}

`http:text` reads the rest of the response's body as a string, and `http:lines` as a stream of lines, each without the `\n` or `\r\n` that ends it. Bytes in the body that aren't UTF-8 are an error.

```ashly
(require (ashly http))                                                                 ; true
(http:text {:body (stream (list "Elf " (vector :uint8 75 105 110 103)))})              ; "Elf King"
(collect (http:lines {:body (stream (list "Elf" (vector :uint8 '(10 75)...) "ing"))})) ; ("Elf" "King")
```

### `(http:serve listener handler)` {#http-serve}

Answers each request that comes to a listener from [`net:listen`](#net-listen) with what the handler gives, one request at a time, until you stop the script, and closes the listener when it ends. Since you make the listener first, one on port 0 tells you its port through [`net:local`](#net-local) before any client connects. The handler gets a table of the request's `:method`, `:path`, `:fields` from its query, `:headers` and `:body`, which [`http:text`](#http-text) reads as it reads a response's. It gives back a table of `:status`, 200 if you leave it out, `:headers` and `:body`, a string, a `:uint8` vector or a stream of them. The server adds `date`, `connection` and `content-length` to the headers unless you give them. A header holding a carriage return, a line feed or a NUL counts as the handler failing.

If the handler fails, or gives back something other than a table, the client gets a 500 and the error goes to standard error, so one bad request doesn't stop the server. A request that isn't HTTP, or whose line and headers pass 65,536 bytes, gets a 400 without the handler being called. A client that keeps the server waiting 30 seconds is dropped. This file answers `/hello` and nothing else:

```text
(require (ashly http))
(require (ashly net))
(fn handle (request)
  (if (= (get request :path) "/hello")
      {:headers {"content-type" "text/plain"} :body "Hello!"}
      {:status 404 :body "not found"}))
(http:serve (net:listen "127.0.0.1" 8080) 'handle)
```

```ashly
(require (ashly http))                               ; true
(require (ashly net))                                ; true
(http:serve "127.0.0.1" 'handle)                     ; error: not of type :listener: "127.0.0.1"
(http:serve (net:listen "127.0.0.1" 70000) 'handle)  ; error: not a port: 70_000
```

## ashly/json {#json}

`ashly/json` reads and writes JSON, the text that web services and many programs exchange. An object reads as a table with string keys, an array as a vector and `null` as `()`, so [`get`](@/core-reference.md#get) reaches into what you read with a path of keys and positions. Writing turns tables, lists, vectors, sets and records back into JSON text.

```ashly-repl
user> (require (ashly json))
true
user> (json:parse "{\"name\": \"Elf\", \"songs\": [1, 2.5, null]}")
{"name" "Elf" "songs" [1 2.5 ()]}
user> (get #1 "songs" 1)
2.5
user> (json:string {"name" "Elf" "songs" [1 2]})
"{\"name\":\"Elf\",\"songs\":[1,2]}"
```

A large document, or a long run of them, reads as a stream a value at a time from the chunks a file, a response or a program gives:

```ashly-repl
user> (collect (json:stream (list "{\"n\": 1}\n{\"n\"" ": 2}\n")))
({"n" 1} {"n" 2})
user> (collect (json:stream (list "{\"rows\": [10, 20, 30]}") :at ["rows"]))
(10 20 30)
```

[`(json:parse text)`](#json-parse)
: The value JSON text holds

[`(json:string value :indent 0)`](#json-string)
: The value written as JSON text

[`(json:stream chunks :at false)`](#json-stream)
: A stream of the values in JSON text read in chunks

### `(json:parse text)` {#json-parse}

Reads the one JSON value in the text, a string or a `:uint8` vector of UTF-8 bytes, with white space allowed around it. An object is a [table](@/core-reference.md#mappings) whose keys are strings, in the order they're written, and a key written twice keeps its last value. An array is a [vector](@/core-reference.md#vectors) of any values. A number with a fraction or an exponent is a float and any other an integer, however large, and `true`, `false` and `null` are `true`, `false` and `()`.

The reader takes JSON exactly as its standard, RFC 8259, writes it. Comments, a comma after the last element, `NaN` and any other text JSON doesn't allow are an error of kind `:value` naming the line and column where the text goes wrong, both counted from 1. A number too large for Ashly is an error of kind `:arithmetic`.

```ashly
(require (ashly json))                                     ; true
(json:parse "{\"a\": [1, 2.5e1, true], \"b\": null}")       ; {"a" [1 25.0 true] "b" ()}
(json:parse (encode "[\"\\u00e9\"]"))                       ; ["é"]
(json:parse "[1, 2,]")                                     ; error: not valid JSON at line 1, column 7
```

### `(json:string value :indent 0)` {#json-string}

Writes the value as JSON text. A table is an object whose keys are strings, symbols or keywords, the last two written by their names. A list, a vector or a set is an array, a record is an object of its fields, and `()` is `null`, so an empty list is written as `null`. Symbols and keywords elsewhere are written as strings of their names, and numbers as [`string`](@/core-reference.md#string) writes them.

With `:indent` 0 the text has no white space, so it never breaks a line, and each value written makes one line of JSON Lines. A larger `:indent` puts each element and entry on a line of its own, indented that many spaces more at each level. Anything JSON can't hold, such as a function or a stream, is an error of kind `:type`, as is a table key that isn't a string, symbol or keyword.

```ashly
(require (ashly json))                                     ; true
(json:string {name "Elf" :songs (list 1 2) "kind" :king})  ; "{\"name\":\"Elf\",\"songs\":[1,2],\"kind\":\"king\"}"
(json:string [()])                                         ; "[null]"
(json:string {1 2})                                        ; error: not a JSON key: 1
```

### `(json:stream chunks :at false)` {#json-stream}

Gives a [stream](@/core-reference.md#streams) of the JSON values in a series of strings and `:uint8` vectors, read as one text run together. It takes a chunk only when the next value needs it, so a file's chunks from [`file:chunks`](#file-lines), a response's body from [`http:request`](#http-request) or a program's output is read a value at a time, whatever its size. White space may stand between values, so the stream reads JSON Lines and values written one after another.

`:at` is a list or vector of keys leading to an array inside each value, and the stream then gives that array's elements one at a time, so a document that is one huge array, or holds one under a key, never has to fit in memory. `:at []` gives the elements of an array that is the whole value. What lies outside the path is still read and checked, and a value without the path, or with something other than an array at its end, is an error of kind `:value`.

Each value is read as [`json:parse`](#json-parse) reads one, and the lines and columns an error names count from the start of the first chunk. JSON Lines that arrive as lines, from [`file:lines`](#file-lines) or [`os:input-lines`](#input-lines), read just as well with `(map 'json:parse lines)`.

```ashly
(require (ashly json))                                                         ; true
(collect (json:stream (list "1 [2" ", 3] {}")))                                ; (1 [2 3] {})
(collect (json:stream (list "{\"rows\": [{\"n\": 1}, {\"n\": 2}]}") :at ["rows"]))  ; ({"n" 1} {"n" 2})
(collect (json:stream (list "[1, 2] [3]") :at []))                             ; (1 2 3)
(collect (json:stream (list "{\"rows\": 3}") :at ["rows"]))                     ; error: no JSON array at ["rows"]
```

## ashly/math {#math}

`ashly/math` holds the trigonometric and hyperbolic functions, logarithms, `exp`, `hypot`, `fma` and `pi`. Its functions are core's own under names that read well after the module's name, so calling one costs no more than calling core's `sqrt`:

```ashly-repl
user> (require (ashly math))
true
user> (math:sin (/ math:pi 2))
1.0
user> (math:log 8 :base 2)
3.0
```

[`(math:log number :base 2.718281828459045)`](#log)
: The logarithm, natural by default

[`(math:exp power)`](#exp)
: e raised to the power

[`(math:hypot number more...)`](#hypot)
: The length of the line from 0 to a point

[`(math:fma number multiplier addend)`](#fma)
: A product and a sum rounded once

[`(math:sin angle)`](#sin)
: The sine

[`(math:cos angle)`](#sin)
: The cosine

[`(math:tan angle)`](#sin)
: The tangent

[`(math:asin number)`](#asin)
: The angle with that sine

[`(math:acos number)`](#asin)
: The angle with that cosine

[`(math:atan y :x 1)`](#atan)
: The angle with that tangent, or of a point

[`(math:sinh number)`](#sinh)
: The hyperbolic sine

[`(math:cosh number)`](#sinh)
: The hyperbolic cosine

[`(math:tanh number)`](#sinh)
: The hyperbolic tangent

[`(math:asinh number)`](#sinh)
: The number with that hyperbolic sine

[`(math:acosh number)`](#sinh)
: The number with that hyperbolic cosine

[`(math:atanh number)`](#sinh)
: The number with that hyperbolic tangent

[`math:pi`](#pi)
: The number 3.141592653589793

These are in `ashly/math`, a module of the standard library, so a file requires it with `(require (ashly math))` before using them. Each takes [vectors](@/core-reference.md#vector-numbers) in place of numbers, as core's arithmetic does. Ashly computes them with its own code on every system, so each gives the same float, to its last digit, wherever a script runs.

### `(math:log number :base 2.718281828459045)` {#log}

Gives a float. The number has to be above 0, and so does the base, which cannot be 1. Without a base it is the natural logarithm. A base of 2 or 10 has a routine of its own, closer than dividing one logarithm by another.

```ashly
(require (ashly math))     ; true
(math:log 1)               ; 0.0
(math:log 8 :base 2)       ; 3.0
(math:log 1000 :base 10)   ; 3.0
(math:log 10 :base 2)      ; 3.321928094887362
(math:log 0)               ; error: logarithm of 0
(math:log 8 :base 1)       ; error: logarithm to base 1
```

### `(math:exp power)` {#exp}

Gives e raised to the power, as a float. A result past the greatest float is an error, and one too small for a float is 0.0.

```ashly
(require (ashly math))  ; true
(math:exp 0)            ; 1.0
(math:exp 1)            ; 2.7182818284590455
(math:exp -1)           ; 0.36787944117144233
(math:exp 710)          ; error: float out of range: math:exp
```

### `(math:hypot number more...)` {#hypot}

Gives the square root of the sum of the numbers' squares, as a float: the length of the line from 0 to the point they make. No step on the way overflows when the result fits in a float. With more than two numbers, it measures the first two, then that length with the third, and so on.

```ashly
(require (ashly math))     ; true
(math:hypot 3 4)           ; 5.0
(math:hypot 1 2 2)         ; 3.0
(math:hypot -3)            ; 3.0
(math:hypot [3 5] [4 12])  ; [5.0 13.0]
```

### `(math:fma number multiplier addend)` {#fma}

Multiplies the number by the multiplier and adds the addend, rounding once at the end, where `*` and then `+` round twice. Integers alone give an exact integer.

```ashly
(require (ashly math))  ; true
(math:fma 2 3 4)        ; 10
(math:fma 0.1 10 -1)    ; 0.00000000000000005551115123125783
(+ (* 0.1 10) -1)       ; 0.0
```

### `(math:sin angle)`<br>`(math:cos angle)`<br>`(math:tan angle)` {#sin}

Take an angle in radians and give a float.

```ashly
(require (ashly math))               ; true
(math:sin (/ math:pi 2))             ; 1.0
(math:cos 0)                         ; 1.0
(math:tan (/ math:pi 4))             ; 0.9999999999999999
(math:sin (* 30 (/ math:pi 180)))    ; 0.49999999999999994
```

### `(math:asin number)`<br>`(math:acos number)` {#asin}

Take a number from -1 to 1 and give an angle in radians.

```ashly
(require (ashly math))  ; true
(math:asin 1)           ; 1.5707963267948966
(math:acos -1)          ; 3.141592653589793
(math:acos 2)           ; error: not between -1 and 1: 2
```

### `(math:atan y :x 1)` {#atan}

Gives an angle in radians: the one of the point `:x`, `y` as seen from 0, 0. When `:x` is left out, that is the angle with the tangent `y`.

```ashly
(require (ashly math))  ; true
(math:atan 1)           ; 0.7853981633974483
(math:atan 2 :x 0)      ; 1.5707963267948966
(math:atan 0 :x -1)     ; 3.141592653589793
(math:atan -1 :x -1)    ; -2.356194490192345
```

### `(math:sinh number)`<br>`(math:cosh number)`<br>`(math:tanh number)`<br>`(math:asinh number)`<br>`(math:acosh number)`<br>`(math:atanh number)` {#sinh}

The hyperbolic functions and their inverses. `math:acosh` takes a number of 1 or above, and `math:atanh` one between -1 and 1.

```ashly
(require (ashly math))  ; true
(math:cosh 0)           ; 1.0
(math:tanh 1)           ; 0.7615941559557649
(math:asinh 0)          ; 0.0
(math:acosh 0.5)        ; error: below 1: 0.5
```

### `math:pi` {#pi}

A constant, the float nearest to pi. [`set`](@/core-reference.md#set) cannot change it.

```ashly
(require (ashly math))  ; true
(* 2 math:pi)           ; 6.283185307179586
(set math:pi 3)         ; error: constant: math:pi
```

## ashly/net {#net}

`ashly/net` talks to other programs over a network through TCP and UDP sockets. A socket is a handle, a value that holds a connection open until you close it, so close each one with [`defer`](@/core-reference.md#defer) right after making it. This script listens on a free port, connects to itself, and sends a line across:

```ashly-repl
user> (require (ashly net))
true
user> (const server (net:listen "127.0.0.1" 0))
server
user> (const client (net:connect "127.0.0.1" (get (net:local server) :port)))
client
user> (const served (net:accept server))
served
user> (net:write client "ping")
"ping"
user> (net:read served 10)
[112 105 110 103]
user> (type served)
:socket
```

[`(net:connect host port)`](#net-connect)
: A socket connected to a host

[`(net:listen host port)`](#net-listen)
: A listener taking connections

[`(net:accept listener)`](#net-accept)
: The next connection's socket

[`(net:read socket count)`](#net-read)
: The bytes that have arrived

[`(net:write socket data)`](#net-write)
: Sends data

[`(net:lines socket)`](#net-lines)
: A stream of the lines that arrive

[`(net:tls socket)`](#net-tls)
: The socket, encrypted

[`(net:udp host port)`](#net-udp)
: A UDP socket

[`(net:send udp data host port)`](#net-send)
: Sends a packet

[`(net:receive udp count)`](#net-receive)
: The next packet and its sender

[`(net:local handle)`](#net-local)
: The address a handle stands on

[`(net:peer socket)`](#net-local)
: The address of a socket's other end

[`(net:lookup host)`](#net-lookup)
: A host's addresses

[`(net:close handle)`](#net-close)
: Closes a handle

[`(net:granted? host port)`](#net-granted?)
: Tells whether the script may reach a host's port

A host is a name or an address written as a string, an IPv6 one without brackets, as `"::1"`. A host holding a NUL character is an error of kind `:value`, and an empty host has no addresses. A port is an integer from 0 to 65535, and 0 asks the system for a free one. A handle prints as its type and addresses, as `#[socket 10.0.0.2:52344 to 93.184.216.34:80]`, and `=` is true only of a handle and itself.

Every call that waits, for a connection, a lookup, data or a packet, ends when you stop the script, so Ctrl-C ends a script waiting on the network. A failure the system reports is an error of kind `:system` naming what failed and why.

A script reaches only the hosts it has been granted, each on one port or on any. `ashly` grants every host unless you narrow it with [`--grant-net`](@/manual.md#getting-started) and the other `--grant` options. Connecting, listening, binding a UDP socket, sending a packet and looking up a name each check the host and port they are given, [`ashly/http`](#http) and [`ashly/websocket`](#websocket) included, and a host outside the grants is an error of kind `:system` whose reason is `not granted`, as `cannot connect to example.com:443: not granted`. A host matches its grant as it is written, a name in any case and an address however its digits are written, so `localhost` and `127.0.0.1` are granted apart.

A handle is closed when nothing will use it again, which is right after a variable's last read and can come before the end of its `let`. Close a handle with `defer`, which also keeps it open until the code around it ends.

### `(net:connect host port)` {#net-connect}

Gives a socket connected to the host's port, trying each address the host has in turn until one answers.

```ashly
(require (ashly net))                                                  ; true
(const server (net:listen "127.0.0.1" 0))                              ; server
(type (net:connect "127.0.0.1" (get (net:local server) :port)))        ; :socket
(net:connect "127.0.0.1" 70000)                                        ; error: not a port: 70_000
```

### `(net:listen host port)` {#net-listen}

Gives a listener on the host's address and port, which [`net:accept`](#net-accept) takes connections from. `"0.0.0.0"` or `"::"` listens on every address the machine has, and port 0 on a free port, which [`net:local`](#net-local) tells.

```ashly
(require (ashly net))                              ; true
(const server (net:listen "127.0.0.1" 0))          ; server
(type server)                                      ; :listener
(< 0 (get (net:local server) :port))               ; true
```

### `(net:accept listener)` {#net-accept}

Waits for the next connection to the listener and gives its socket.

```ashly
(require (ashly net))                                                  ; true
(const server (net:listen "127.0.0.1" 0))                              ; server
(const client (net:connect "127.0.0.1" (get (net:local server) :port)))  ; client
(= (get (net:peer (net:accept server)) :port) (get (net:local client) :port))   ; true
```

### `(net:read socket count)` {#net-read}

Waits until at least one byte has arrived and gives a `:uint8` vector of the bytes that have, at most `count` of them. Once the other end has closed and every byte it sent has been read, it gives an empty vector.

```ashly
(require (ashly net))                                                  ; true
(const server (net:listen "127.0.0.1" 0))                              ; server
(const client (net:connect "127.0.0.1" (get (net:local server) :port)))  ; client
(const served (net:accept server))                                     ; served
(net:write client "abc")                                               ; "abc"
(net:close client)                                                     ; ()
(net:read served 2)                                                    ; [97 98]
(net:read served 10)                                                   ; [99]
(net:read served 10)                                                   ; []
```

### `(net:write socket data)` {#net-write}

Sends all of the data, a string as its UTF-8 bytes or a `:uint8` vector, and gives it back.

```ashly
(require (ashly net))                                                  ; true
(const server (net:listen "127.0.0.1" 0))                              ; server
(const client (net:connect "127.0.0.1" (get (net:local server) :port)))  ; client
(net:write client (vector :uint8 1 2 3))                               ; [1 2 3]
(net:write client 3)                                                   ; error: not of type :string or (vector :uint8): 3
```

### `(net:lines socket)` {#net-lines}

Gives a [stream](@/core-reference.md#streams) of the lines that arrive on the socket, each without the `\n` or `\r\n` that ends it, reading each line only when you ask for it. The stream ends when the other end closes. Bytes read past a line wait for the next line or [`net:read`](#net-read), so a script can read a header by lines and the body after it by count.

```ashly
(require (ashly net))                                                  ; true
(const server (net:listen "127.0.0.1" 0))                              ; server
(const client (net:connect "127.0.0.1" (get (net:local server) :port)))  ; client
(const served (net:accept server))                                     ; served
(begin (net:write client "one\ntwo\nthree") (net:close client))       ; ()
(collect (net:lines served))                                           ; ("one" "two" "three")
```

### `(net:tls socket)` {#net-tls}

Encrypts a socket made by [`net:connect`](#net-connect) and gives it back, so `(net:tls (net:connect "example.com" 443))` is a socket to a web server's HTTPS port. The server's certificate has to be for the host you connected to and signed by an authority your system trusts, or the socket is closed and it's an error. The connection uses TLS 1.3, so a server that only knows an older version is an error too. Encrypting another connection to the same host later in the run resumes the earlier session if the server allows it, which skips checking the certificate again. Reading, lines and writing work on the socket as before, encrypted from then on. A protocol that starts in plain text and switches to TLS, as a mail server's does, encrypts the socket it already has. A socket from [`net:accept`](#net-accept) has no host to check, so it can't be encrypted.

```ashly
(require (ashly net))                                                  ; true
(const server (net:listen "127.0.0.1" 0))                              ; server
(const client (net:connect "127.0.0.1" (get (net:local server) :port)))  ; client
(try (net:tls (net:accept server)) (fn (e kind) kind))                 ; :value
```

### `(net:udp host port)` {#net-udp}

Gives a UDP socket on the host's address and port, which sends and receives packets with any other.

```ashly
(require (ashly net))                       ; true
(type (net:udp "127.0.0.1" 0))              ; :udp
```

### `(net:send udp data host port)` {#net-send}

Sends the data, a string or a `:uint8` vector, as one packet to the host's port, and gives it back.

```ashly
(require (ashly net))                                                 ; true
(const a (net:udp "127.0.0.1" 0))                                     ; a
(const b (net:udp "127.0.0.1" 0))                                     ; b
(net:send a "ping" "127.0.0.1" (get (net:local b) :port))             ; "ping"
(get (net:receive b 100) :data)                                       ; [112 105 110 103]
```

### `(net:receive udp count)` {#net-receive}

Waits for the next packet and gives a table of its `:data`, a `:uint8` vector, and the `:host` and `:port` it came from, so a reply goes straight back with [`net:send`](#net-send). A packet longer than `count` is cut to `count` bytes.

```ashly
(require (ashly net))                                                 ; true
(const a (net:udp "127.0.0.1" 0))                                     ; a
(const b (net:udp "127.0.0.1" 0))                                     ; b
(net:send a "ping" "127.0.0.1" (get (net:local b) :port))             ; "ping"
(const packet (net:receive b 2))                                      ; packet
(get packet :data)                                                    ; [112 105]
(= (get packet :port) (get (net:local a) :port))                      ; true
```

### `(net:local handle)`<br>`(net:peer socket)` {#net-local}

`net:local` gives the address a handle stands on, and `net:peer` the address of a socket's other end, each as a table of `:host` and `:port`.

```ashly
(require (ashly net))                                                  ; true
(const server (net:listen "127.0.0.1" 0))                              ; server
(get (net:local server) :host)                                         ; "127.0.0.1"
(const client (net:connect "127.0.0.1" (get (net:local server) :port)))  ; client
(= (get (net:peer client) :port) (get (net:local server) :port))       ; true
```

### `(net:lookup host)` {#net-lookup}

Gives a list of the host's addresses as strings, in the order the system gives them. A host that has none is an error.

```ashly
(require (ashly net))                       ; true
(net:lookup "127.0.0.1")                    ; ("127.0.0.1")
(net:lookup "no-such-host.invalid")         ; error: cannot look up no-such-host.invalid: failed to lookup address information: Name does not resolve
```

### `(net:close handle)` {#net-close}

Closes the handle and gives `()`. Closing a socket encrypted with [`net:tls`](#net-tls) first tells the other side that the connection ends here, which a socket that closes by itself doesn't do. Closing a closed handle does nothing, so [`defer`](@/core-reference.md#defer) and a close of your own may both close one, while using a closed handle any other way is an error.

```ashly
(require (ashly net))                                         ; true
(let ((udp (net:udp "127.0.0.1" 0)))
  (defer (net:close udp))
  (net:close udp)
  (type udp))                                                 ; :udp
(let ((udp (net:udp "127.0.0.1" 0)))
  (net:close udp)
  (try (net:receive udp 1) (fn (e kind) kind)))               ; :value
```

### `(net:granted? host port)` {#net-granted?}

Tells whether the script may connect to the host's port, checking it as [`net:connect`](#net-connect) does, so a script run with too little can say what it needs before it starts. It is true of every host when the script has been granted the whole network, as `ashly` grants unless a `--grant` option narrows it.

```ashly
(require (ashly net))                     ; true
(net:granted? "example.com" 443)          ; true
(net:granted? "127.0.0.1" 8080)           ; true
(net:granted? "127.0.0.1" 70000)          ; error: not a port: 70_000
```

## ashly/os {#os}

`ashly/os` holds what the operating system gives. Require it before you call it:

```ashly-repl
user> (require (ashly os))
true
user> (<= 0 (os:urandom 8) 255)
true
```

[`(os:arguments)`](#arguments)
: The words after `--` on the command line, or after the file `--script` runs

[`(os:input-lines)`](#input-lines)
: A stream of the lines of standard input

[`(os:input-bytes)`](#input-bytes)
: The rest of standard input as bytes

[`(os:print-error value :end "\n")`](#print-error)
: Writes a value to standard error

[`(os:exit status)`](#exit)
: Ends the run with a status your shell sees

[`(os:terminal? stream)`](#terminal?)
: Whether standard input, output or error is a terminal

[`(os:terminal-width stream)`](#terminal-width)
: How many columns wide the terminal is

[`(os:urandom count)`](#urandom)
: An integer of that many random bits

[`(os:time)`](#time)
: Microseconds since 1970

[`(os:monotonic)`](#monotonic)
: Nanoseconds by a clock that never jumps

[`os:home-dir`](#os-dirs) [`os:config-dir`](#os-dirs) [`os:data-dir`](#os-dirs) [`os:cache-dir`](#os-dirs) [`os:temp-dir`](#os-dirs)
: Your home, configuration, data, cache and temporary directories

[`os:runner-dir`](#os-runner) [`os:runner-file`](#os-runner) [`os:module-path`](#os-runner)
: Where the run started, the program running it and its module path

These functions and constants are in `ashly/os`, a module of the standard library, so a file requires it with `(require (ashly os))` before using them.

### `(os:arguments)` {#arguments}

Gives the words after `--` on the `ashly` command line as a list of strings, and `()` when there is no `--`. A script run with `--script` gets every word after its file the same way. A program embedding Ashly chooses the words itself, and gives `()` unless it passes some. `ashly` loads none of them, so `ashly scan.ash -- ~/music` runs `scan.ash` and gives it one word, the directory your shell expanded `~/music` to. A word that isn't valid text comes as a vector of its units, as [`ashly/file`](#file) gives such names, and its functions take it as a path. [Getting Started](@/manual.md#getting-started) shows a script using them.

```ashly
(require (ashly os))   ; true
(os:arguments)         ; ()
(os:arguments "elf")   ; error: wrong number of arguments: os:arguments
```

### `(os:input-lines)` {#input-lines}

Gives a stream of the lines of standard input, which is what you pipe to a script or type at its terminal. Each line comes without its ending, `\n` or `\r\n`, and a last line counts even when nothing ends it. The stream reads a line each time it is asked for one, so a script can answer each line as it arrives. Every stream it gives reads on from the same input, so `(next (os:input-lines))` reads one line and [`collect`](@/core-reference.md#collect) reads the rest.

A line that isn't valid UTF-8 is an error, and you read such input with [`os:input-bytes`](#input-bytes) instead. At the REPL, a read takes the lines you type after the entry, and Ctrl-D ends them without leaving the REPL. A program embedding Ashly gives its scripts their input, and reading is an error where it gives none, as in Emacs.

```ashly
(require (ashly os))         ; true
(stream? (os:input-lines))   ; true
(collect (os:input-lines))   ; ()
(os:input-lines 1)           ; error: wrong number of arguments: os:input-lines
```

### `(os:input-bytes)` {#input-bytes}

Gives the rest of standard input as a `:uint8` vector of its bytes, reading on from where [`os:input-lines`](#input-lines) left off. Once the input has ended it gives an empty vector.

```ashly
(require (ashly os))   ; true
(os:input-bytes)       ; []
(os:input-bytes 1)     ; error: wrong number of arguments: os:input-bytes
```

### `(os:print-error value :end "\n")` {#print-error}

Writes a value to standard error as [`print`](@/core-reference.md#print) writes to standard output, then the string `:end`, and gives the value back. When you send a script's output to a file or another program, what it writes here still reaches your terminal, so warnings and usage messages belong here. In Emacs it shows in the REPL as printed text does.

```ashly
(require (ashly os))                 ; true
(os:print-error 1 :end 2)            ; error: not of type :string: 2
(os:print-error "no files given")    ; "no files given"
(os:print-error 'careful :end "!")   ; careful
```

### `(os:exit status)` {#exit}

Ends the run with a status from 0 to 255, which your shell sees, 0 meaning success. Nothing catches it, [`try`](@/core-reference.md#try) included, and `ashly` prints nothing more and loads nothing after it, at the REPL too. In Emacs the entry ends with `exited with status` and the status, and the session goes on. A program embedding Ashly sees the exit as a stop that holds the status.

```ashly
(require (ashly os))   ; true
(os:exit 256)          ; error: not from 0 to 255: 256
(os:exit 1.0)          ; error: not of type :int: 1.0
(os:exit)              ; error: wrong number of arguments: os:exit
```

### `(os:terminal? stream)` {#terminal?}

Tells whether a standard stream is a terminal, `stream` being `:input`, `:output` or `:error`. A script might color its output only on a terminal, or ask a question only when someone is there to answer it. A program embedding Ashly answers for its own streams, and where it doesn't, as in Emacs, the answer is `false`.

```ashly
(require (ashly os))       ; true
(os:terminal? :output)     ; false
(os:terminal? :keyboard)   ; error: not :input, :output or :error: :keyboard
```

### `(os:terminal-width stream)` {#terminal-width}

Gives the width in columns of the terminal that standard output or standard error writes to, `stream` being `:output` or `:error`, or `false` when it isn't a terminal. It is read each time you ask, so it follows a window you resize.

```ashly
(require (ashly os))          ; true
(os:terminal-width :output)   ; false
(os:terminal-width :input)    ; error: not :output or :error: :input
```

### `(os:urandom count)` {#urandom}

Takes a count not below 0 and gives an integer made of that many random bits from the system's random source, so `(os:urandom 8)` is a byte from 0 to 255. Its numbers are fit for anything that must not be guessed, such as a secret or a seed. A count past a million is an error.

```ashly
(require (ashly os))     ; true
(os:urandom 0)           ; 0
(< (os:urandom 8) 256)   ; true
(os:urandom -1)          ; error: count below 0: -1
```

### `(os:time)` {#time}

Gives the system clock's time as an integer, the microseconds since the start of 1970 in UTC. It follows the clock as it is set, so it can jump when the clock is corrected, and tells when something happened rather than how long it took.

```ashly
(require (ashly os))                  ; true
(int? (os:time))                      ; true
(< 1_700_000_000_000_000 (os:time))   ; true
(os:time 1)                           ; error: wrong number of arguments: os:time
```

### `(os:monotonic)` {#monotonic}

Gives the nanoseconds since a start of its own as an integer, by a clock that never jumps when the system clock is set. A reading alone tells nothing of the date, but the difference between two readings is the real time that passed between them, so it measures how long work takes where [`os:time`](#time) could jump. It is the clock [`time`](@/core-reference.md#time) reads.

```ashly
(require (ashly os))                                  ; true
(int? (os:monotonic))                                 ; true
(let ((start (os:monotonic)))
  (sleep 0.01)
  (>= (- (os:monotonic) start) 10_000_000))           ; true
```

### `os:home-dir`<br>`os:config-dir`<br>`os:data-dir`<br>`os:cache-dir`<br>`os:temp-dir` {#os-dirs}

Constants holding your home directory, the base directories for configuration, data and caches, and the directory for temporary files. Each is an absolute path with no slash at its end, and [`set`](@/core-reference.md#set) cannot change one. They are the base directories, so a script keeps its files in a directory of its own name inside one, as in `(string os:config-dir "/mygame")`.

Each system keeps these directories in its own place:

| Constant | Linux and the BSDs | macOS | Windows |
|---|---|---|---|
| `home-dir` | `$HOME` | `$HOME` | `%USERPROFILE%` |
| `config-dir` | `.config` in your home | `Library/Application Support` in your home | `%APPDATA%` |
| `data-dir` | `.local/share` in your home | `Library/Application Support` in your home | `%APPDATA%` |
| `cache-dir` | `.cache` in your home | `Library/Caches` in your home | `%LOCALAPPDATA%` |
| `temp-dir` | `$TMPDIR`, else `/tmp` | `$TMPDIR`, else your own temporary directory | `%TMP%`, else `%TEMP%`, else `%USERPROFILE%` |

On every system, `config-dir`, `data-dir` and `cache-dir` are `$XDG_CONFIG_HOME`, `$XDG_DATA_HOME` and `$XDG_CACHE_HOME` when those hold absolute paths, so a setup that names them keeps them wherever it runs. A variable holding a relative path is passed over, and on Windows an unset `%APPDATA%` or `%LOCALAPPDATA%` gives `AppData/Roaming` or `AppData/Local` in your home. On macOS your own temporary directory is used only while `$TMPDIR` is unset, so a relative `$TMPDIR` gives `/tmp`.

Every path here is written with `/` between its parts, so on Windows `C:\Users\elf` is `"C:/Users/elf"`. A directory the system can't give, as a home for a user it doesn't know, is `false`. A directory whose name isn't valid text is a vector of its units, as [`file:list`](#file-list) gives such names.

```ashly
(require (ashly os))             ; true
(string? os:config-dir)          ; true
(starts-with? os:temp-dir "/")   ; true
(set os:home-dir "/home/elf")    ; error: constant: os:home-dir
```

### `os:runner-dir`<br>`os:runner-file`<br>`os:module-path` {#os-runner}

`runner-dir` is the directory `ashly` was started in, and `runner-file` the program running, as the system reports it. Linux gives the program with its links followed. OpenBSD knows it only by the name it was started with, so there `runner-file` is `false` when that name holds no `/`, as when a shell found the program on its path. `module-path` is the directory holding the packages that `(pkg ...)` finds, as [the manual](@/manual.md#module-paths) explains, and `false` when there is none. In a program embedding Ashly, they are that program's own directory and file and the module path it names, or the one `ashly` would have when it names none.

```ashly
(require (ashly os))                ; true
(string? os:runner-file)            ; true
(= os:module-path os:runner-dir)    ; true
```

## ashly/process {#process}

`ashly/process` runs other programs and reads your environment variables. You give a program as a list of words, its name and then its arguments. No shell reads them, so a word holding spaces or quotes stays one argument. [`process:run`](#process-run) runs a program to its end and gives you its output, and [`process:start`](#process-start) gives you a handle on a running program, which you read from and write to as it runs:

```ashly-repl
user> (require (ashly process))
true
user> (process:run (list "printf" "%s and %s" "salt" "pepper"))
"salt and pepper"
user> (process:run (list "sort") :input "pear\napple\n")
"apple
pear
"
user> (const p (process:start (list "cat")))
p
user> (process:write p "hello\n")
"hello
"
user> (next (process:lines p))
"hello"
user> (process:wait p)
{:status 0 :output ""}
```

[`(process:run command :input false :directory false :environment false)`](#process-run)
: Runs a program to its end and gives its output

[`(process:start command :input false :directory false :environment false)`](#process-start)
: A handle on a running program

[`(process:lines process)`](#process-lines)
: A stream of a program's output lines

[`(process:write process data)`](#process-write)
: Writes to a program's input

[`(process:wait process)`](#process-wait)
: Waits for a program to end and gives its status and the rest of its output

[`(process:kill process)`](#process-kill)
: Ends a program at once

[`process:environment`](#process-environment)
: Your environment variables

[`(process:granted?)`](#process-granted?)
: Tells whether the script may run programs

A program's name without a `/` is looked up on your `PATH`. `run` and `start` take three options. `:input` is a string or a `:uint8` vector to give the program as its input, or a process from `start`, whose output then goes straight into this program's input as a shell's `|` sends it. `start` writes as much of a string or vector as the program's input takes at once, and the rest while your script waits on the process. On Windows, a process's output reaches the program it feeds only while your script waits on one of the two. `:directory` is the directory the program runs in, and a program named with a relative path, as `./build.sh`, is found from there. `:environment` is a table of variable names and values that the program gets in place of your whole environment, so `(with process:environment {"CC" "clang"})` gives it yours with one more.

A script runs programs only when it has been granted them, as `ashly` grants unless you narrow it with [`--grant-run`](@/manual.md#getting-started) and the other `--grant` options. A program runs with everything you can reach, so granting programs grants as much as granting everything. Without the grant, `run` and `start` are errors of kind `:system` whose reason is `not granted`, as `cannot run git: not granted`, and `process:environment` is empty, since your environment can hold keys a script could send away.

What a program writes to its standard error shows on yours while your script waits on the program or on a program it feeds, so a build's warnings and progress appear as it runs. A program's status is the number it exits with, 0 when it worked. On Linux, macOS and the BSDs, a program killed by a signal has the status a shell reports for it, 128 and the signal's number.

A process is a handle, as a socket from [`ashly/net`](#net) is, and prints as its type, the system's id for it and its program, as `#[process 4242 cat]`. When nothing will use a process again, its program is killed, so end each one you start with [`process:wait`](#process-wait), or keep it running until the code around it ends with `(defer (process:kill p))`. Every call that waits on a program ends when you stop the script, and the program `run` waits on is killed then. Ctrl-C stops a script that `ashly` runs, so its deferred forms run before it ends, and a second Ctrl-C ends it at once.

### `(process:run command :input false :directory false :environment false)` {#process-run}

Runs the program to its end and gives what it wrote to its standard output as a string. A program that ends with a status other than 0 is an error naming it and its status, so a failure is never missed. The error carries the status in its data, so when you expect a failure, as from `grep` finding nothing, a [`try`](@/core-reference.md#try) handler reads it as `(get e :data :status)`. [`process:start`](#process-start) and [`process:wait`](#process-wait) give you the status without an error. Output that isn't UTF-8 is an error. Its input is empty unless `:input` gives one.

```ashly
(require (ashly process))                                        ; true
(process:run (list "printf" "%s-%s" "a b" "c"))                   ; "a b-c"
(process:run (list "tr" "a-z" "A-Z") :input "loud")               ; "LOUD"
(process:run (list "sh" "-c" "exit 3"))                           ; error: sh exited with status 3
(try (process:run (list "grep" "x" "/dev/null")) (fn (e k) (get e :data :status)))   ; 1
(process:run (list "no-such-program"))                           ; error: cannot run no-such-program: No such file or directory (os error 2)
(process:run (list "head" "-c" "3") :input (process:start (list "printf" "abcdef")))   ; "abc"
```

### `(process:start command :input false :directory false :environment false)` {#process-start}

Starts the program and gives a process, a handle on it while it runs beside your script. Read its output with [`process:lines`](#process-lines), write to its input with [`process:write`](#process-write) unless `:input` gave it one, and end it with [`process:wait`](#process-wait) or [`process:kill`](#process-kill). Output you haven't read waits for you, and a program that writes more than its pipe holds waits until you read some.

```ashly
(require (ashly process))                                        ; true
(type (process:start (list "printf" "hi")))                     ; :process
(let ((p (process:start (list "printf" "one\ntwo"))))
  (collect (process:lines p)))                                  ; ("one" "two")
```

### `(process:lines process)` {#process-lines}

Gives a [stream](@/core-reference.md#streams) of the program's output lines, each without the `\n` or `\r\n` that ends it, reading each line only when you ask for it. The stream ends when the program's output ends. The output of a process given to another program's `:input` goes there, so reading it here is an error.

```ashly
(require (ashly process))                                        ; true
(let ((p (process:start (list "printf" "a\nb\n\nc"))))
  (collect (process:lines p)))                                  ; ("a" "b" "" "c")
```

### `(process:write process data)` {#process-write}

Writes all of the data, a string as its UTF-8 bytes or a `:uint8` vector, to the program's input, and gives it back. It waits until the program has taken it. When a stop cuts that wait short, the rest is written the next time your script waits on the process. [`process:wait`](#process-wait) ends the input, so a program that reads to the end of its input, as `sort` does, answers once you wait for it.

```ashly
(require (ashly process))                                        ; true
(let ((p (process:start (list "tr" "a-z" "A-Z"))))
  (process:write p "pear ")
  (process:write p "apple")
  (get (process:wait p) :output))                               ; "PEAR APPLE"
(try (process:write (process:start (list "cat") :input "given") "more")
     (fn (e kind) kind))                                        ; :value
```

### `(process:wait process)` {#process-wait}

Ends the program's input, waits for it to end and gives a table of its `:status` and its `:output`, whatever of it you haven't read. It never raises an error for a status, so it's how you run a program that may fail. Waiting closes the process.

```ashly
(require (ashly process))                                        ; true
(process:wait (process:start (list "sh" "-c" "printf out; exit 3")))   ; {:status 3 :output "out"}
(let ((p (process:start (list "printf" "one\ntwo"))))
  (next (process:lines p))
  (process:wait p))                                             ; {:status 0 :output "two"}
```

### `(process:kill process)` {#process-kill}

Ends the program at once if it's still running, closes the process and gives `()`. Killing a closed process does nothing, so [`defer`](@/core-reference.md#defer) and a wait or kill of your own may both end one, while reading from or writing to a closed process is an error.

```ashly
(require (ashly process))                                        ; true
(let ((p (process:start (list "sleep" "30"))))
  (defer (process:kill p))
  (process:kill p)
  (type p))                                                     ; :process
(let ((p (process:start (list "sleep" "30"))))
  (process:kill p)
  (try (process:wait p) (fn (e kind) kind)))                    ; :value
```

### `process:environment` {#process-environment}

A table of your environment variables, their names to their values as strings, read when `ashly/process` loads, and empty when the script may not run programs. A variable that isn't set is an error to [`get`](@/core-reference.md#get), and [`has-key?`](@/core-reference.md#has-key?) tells you whether one is. On Windows the names are in capitals, since Windows ignores their case, so `"PATH"` finds your path everywhere.

```ashly
(require (ashly process))                                        ; true
(string? (get process:environment "PATH"))                      ; true
(has-key? process:environment "NO_SUCH_VARIABLE")               ; false
(process:run (list "sh" "-c" "printf $GREETING") :environment {"GREETING" "hi"})   ; "hi"
```

### `(process:granted?)` {#process-granted?}

Tells whether the script may run other programs, so a script run without them can say what it needs before it starts. `ashly` grants them unless a `--grant` option narrows what it grants.

```ashly
(require (ashly process))                                         ; true
(process:granted?)                                                ; true
(or (process:granted?) (error "run me with --grant-run"))         ; true
```

## ashly/property {#property}

`ashly/property` checks a rule over many inputs drawn at random, so a test finds the case you didn't think to write. You give [`property:check`](#property-check) two functions: one that makes an input from a generator of [`ashly/random`](#random), and one that checks that input, usually with [`assert`](@/core-reference.md#assert). When an input fails, `check` looks for a smaller one that fails the same way, and its error names the smallest it found:

```ashly-repl
user> (require (ashly random))
true
user> (require (ashly property))
true
user> (property:check (fn (rng) (random:range rng 1 100)) (fn (n) (assert (< (* n n) 2000))) :seed 3)
1:1: fails for 45, seed 3: assertion failed: (< (* n n) 2_000), as (< 2_025 2_000)
user> (property:check (fn (rng) (random:range rng 1 100)) (fn (n) (assert (< n 101))))
true
```

[`(property:check make check :runs 100 :seed seed)`](#property-check)
: Checks inputs drawn at random and names the smallest that fails

This function is in `ashly/property`, a module of the standard library, so a file requires it with `(require (ashly property))` before calling it.

### `(property:check make check :runs 100 :seed seed)` {#property-check}

Calls `make` with a generator to get an input, then `check` with that input, as many times as `:runs` says, and gives `true` when every call of `check` ran without an error. Both are functions, or the quoted names of functions as [`call`](@/core-reference.md#call) takes them. `make` draws its input with [`ashly/random`](#random)'s functions from the generator it is given, and a list holds several inputs, which `check`'s parameter can take apart as `(fn ((a b)) ...)`. An error in `make` is raised as it is.

The generators draw from one made from `:seed`, which is 64 random bits from the system when you give none, so each check draws differently and the same seed repeats a whole check. When `check` raises an error, `check` makes the input again from fewer and smaller random numbers, keeping each change after which it still fails with the same kind of error at the same place. So a list loses items, and its numbers fall toward 0, or toward the first of a [`random:range`](#random-range). Then it raises an error saying `fails for`, the smallest input, the seed and the message that input failed with, carrying the data of that input's error. It tries the input at most 2,000 times while making it smaller.

```ashly
(require (ashly random))                                    ; true
(require (ashly property))                                  ; true
(fn small-list (rng)
  (collect (take (produce (random:range rng 0 9)) (random:range rng 0 8))))  ; small-list
(property:check 'small-list (fn (xs) (assert (= (reverse (reverse xs)) xs))))  ; true
(property:check 'small-list (fn (xs) (assert (= (distinct xs) xs))) :seed 1)  ; error: fails for (0 0), seed 1: assertion failed: (= (distinct xs) xs), as (= (0) (0 0))
(property:check 'small-list 'identity :runs 0)              ; error: count below 1: 0
```

## ashly/random {#random}

`ashly/random` draws random numbers from a generator you make with a seed, and the same seed gives the same numbers on every run. The generator is xoshiro256++, which is fast and good enough for games and simulations. For secrets, use [`os:urandom`](#urandom) instead.

```ashly-repl
user> (require (ashly random))
true
user> (const dice (random:rng :seed 42))
dice
user> (random:range dice 1 6)
5
user> (random:shuffle dice '(a b c d))
(d a c b)
```

[`(random:rng :seed seed)`](#random-rng)
: A generator, from a seed or from the system

[`(random:uint8 rng)`](#random-integers) [`(random:uint16 rng)`](#random-integers) [`(random:uint32 rng)`](#random-integers) [`(random:uint64 rng)`](#random-integers)
: An integer from 0 to the largest of its width

[`(random:int8 rng)`](#random-integers) [`(random:int16 rng)`](#random-integers) [`(random:int32 rng)`](#random-integers) [`(random:int64 rng)`](#random-integers)
: An integer of its width, below 0 or not

[`(random:float32 rng)`](#random-floats) [`(random:float64 rng)`](#random-floats)
: A float from 0 up to but not including 1

[`(random:boolean rng)`](#random-boolean)
: `true` or `false`

[`(random:bounded rng bound)`](#random-bounded)
: An integer from 0 up to but not including the bound

[`(random:range rng first last)`](#random-range)
: An integer from the first to the last

[`(random:nth rng sequence)`](#random-nth)
: An element of a list or vector

[`(random:shuffle rng sequence)`](#random-shuffle)
: A list or vector in a random order

[`(random:normal rng :mean 0.0 :deviation 1.0)`](#random-normal)
: A float from a bell curve

[`(random:exponential rng :mean 1.0)`](#random-exponential)
: A waiting time that averages the mean

[`(random:weighted rng weights)`](#random-weighted)
: A key of a table, as likely as its weight says

[`(random:jump rng)`](#random-jump) [`(random:long-jump rng)`](#random-jump)
: Moves a generator far ahead, so streams never overlap

These functions are in `ashly/random`, a module of the standard library, so a file requires it with `(require (ashly random))` before calling them.

### `(random:rng :seed seed)` {#random-rng}

Makes a generator. The seed is any integer, and generators made from the same seed give the same numbers in the same order. Without a seed it takes 64 random bits from the system, as [`os:urandom`](#urandom) does, so each run draws differently. Only the seed's lowest 64 bits count, so a seed of 7 and one of 7 plus 2^64 give the same numbers. A generator is a record of type `random:rng`, and only this module's functions draw from it, so [`next`](@/core-reference.md#next) refuses it.

```ashly
(require (ashly random))                ; true
(type (random:rng))                     ; random:rng
(random:uint64 (random:rng :seed 7))    ; 1_021_219_803_524_665_661
(random:uint64 (random:rng :seed 7))    ; 1_021_219_803_524_665_661
(random:rng :seed 1.5)                  ; error: not of type :int: 1.5
```

### `(random:uint8 rng)`<br>`(random:int8 rng)`<br>`(random:uint16 rng)`<br>`(random:int16 rng)`<br>`(random:uint32 rng)`<br>`(random:int32 rng)`<br>`(random:uint64 rng)`<br>`(random:int64 rng)` {#random-integers}

Each draw takes the generator's next 64 random bits. `uint64` gives all of them as an integer from 0 to `uint64-max`, and `int64` reads them as one that may be below 0. The narrower ones keep the highest bits, so `uint8` gives an integer from 0 to 255 and `int8` one from -128 to 127.

```ashly
(require (ashly random))         ; true
(const r (random:rng :seed 7))   ; r
(random:uint8 r)                 ; 14
(random:int8 r)                  ; 44
(random:uint16 r)                ; 47_027
(random:int16 r)                 ; 27_997
(random:uint32 r)                ; 4_138_886_130
(random:int32 r)                 ; 2_000_182_114
(random:uint64 r)                ; 13_353_728_918_970_868_608
(random:int64 r)                 ; 6_084_463_542_373_836_072
```

### `(random:float32 rng)`<br>`(random:float64 rng)` {#random-floats}

Gives a float from 0 up to but not including 1. `float64` gives a multiple of 2^-53 and `float32` a `:float32` multiple of 2^-24, each multiple as likely as any other.

```ashly
(require (ashly random))         ; true
(const r (random:rng :seed 7))   ; r
(random:float64 r)               ; 0.05536043647833311
(random:float32 r)               ; 0.1721158f
```

### `(random:boolean rng)` {#random-boolean}

Gives `true` or `false`, each half the time.

```ashly
(require (ashly random))         ; true
(const r (random:rng :seed 3))   ; r
(random:boolean r)               ; false
(random:boolean r)               ; true
```

### `(random:bounded rng bound)` {#random-bounded}

Takes a bound from 1 to `uint64-max` and gives an integer from 0 up to but not including it. It draws twice, so every result is as likely as any other to within one part in 2^64.

```ashly
(require (ashly random))         ; true
(const r (random:rng :seed 7))   ; r
(random:bounded r 6)             ; 0
(random:bounded r 6)             ; 4
(random:bounded r 1)             ; 0
(random:bounded r 0)             ; error: not from 1 to 18446744073709551615: 0
```

### `(random:range rng first last)` {#random-range}

Gives an integer from the first to the last, both included, so a die roll is `(random:range rng 1 6)`. The two may be any integers, as long as the last is not below the first and there are no more than 2^64 integers from one to the other.

```ashly
(require (ashly random))         ; true
(const r (random:rng :seed 7))   ; r
(random:range r 1 6)             ; 1
(random:range r -10 10)          ; 5
(random:range r 5 5)             ; 5
(random:range r 6 1)             ; error: no integers from 6 to 1
```

### `(random:nth rng sequence)` {#random-nth}

Gives one element of a list or vector, or one character of a string, each as likely as the others. An empty one is an error.

```ashly
(require (ashly random))                ; true
(const r (random:rng :seed 7))          ; r
(random:nth r '(a b c))                 ; a
(random:nth r (vector :uint8 10 20 30)) ; 30
(random:nth r ())                       ; error: nth of ()
```

### `(random:shuffle rng sequence)` {#random-shuffle}

Gives the elements of a list or vector in a random order, every order as likely as any other, as a list or a vector of the same type. The one given is left as it was.

```ashly
(require (ashly random))                     ; true
(const r (random:rng :seed 7))               ; r
(random:shuffle r (list 1 2 3 4 5))          ; (1 4 5 3 2)
(random:shuffle r (vector :uint8 1 2 3 4 5)) ; [5 2 1 4 3]
(random:shuffle r "abc")                     ; error: not of type :sequence: "abc"
```

### `(random:normal rng :mean 0.0 :deviation 1.0)` {#random-normal}

Gives a float from the bell curve around `:mean`, about two thirds of them within `:deviation` of it and nearly all within three times that. Each takes two draws of the generator. A deviation below 0 is an error.

```ashly
(require (ashly random))                       ; true
(const r (random:rng :seed 7))                 ; r
(random:normal r)                              ; 0.15864398364230053
(random:normal r :mean 100 :deviation 15)      ; 78.59870115579201
(random:normal r :deviation -1)                ; error: below 0: -1
```

### `(random:exponential rng :mean 1.0)` {#random-exponential}

Gives a float of 0 or more, the time until the next of a run of events that come at random and on average once each `:mean`, such as monsters spawning about every 5 seconds. Each takes one draw of the generator. A mean of 0 or below is an error.

```ashly
(require (ashly random))                ; true
(const r (random:rng :seed 7))          ; r
(random:exponential r :mean 5)          ; 0.28475919254050763
(random:exponential r :mean 0)          ; error: not above 0: 0
```

### `(random:weighted rng weights)` {#random-weighted}

Gives a key of a table, each key as likely as its weight's share of all the weights, so a key of weight 0 never comes up. With integer weights the draw is exact. A weight below 0 is an error, and so is a table with no weight above 0.

```ashly
(require (ashly random))                                     ; true
(const r (random:rng :seed 7))                               ; r
(const loot {:common 70 :rare 25 :epic 5})                   ; loot
(random:weighted r loot)                                     ; :common
(collect (take (produce (random:weighted r loot)) 5))        ; (:rare :epic :rare :epic :common)
(random:weighted r {:a 0})                                   ; error: no weight above 0: {:a 0}
```

### `(random:jump rng)`<br>`(random:long-jump rng)` {#random-jump}

Moves a generator ahead in place, as if it had drawn 2^128 times, or 2^192 times for `long-jump`, and gives `false`. To give each part of a program numbers that no other part draws, make a generator for each part from one seed and jump each a different number of times. Their numbers can't overlap until one of them has drawn 2^128 times, which never happens in practice.

```ashly
(require (ashly random))         ; true
(const r (random:rng :seed 7))   ; r
(const s (random:rng :seed 7))   ; s
(random:jump s)                  ; false
(random:uint64 r)                ; 1_021_219_803_524_665_661
(random:uint64 s)                ; 17_670_575_670_617_547_464
```

## ashly/regex {#regex}

`ashly/regex` finds, splits and replaces text by patterns, written as Perl and most other languages write them. A [raw string](@/core-reference.md#strings) keeps its backslashes as they are written, so it is the easy way to write a pattern: `#"\d+"` is the pattern `\d+`, which an ordinary string writes as `"\\d+"`.

```ashly-repl
user> (require (ashly regex) :as re)
true
user> (re:find "paid 2026-12-03" #"(\d+)-(\d+)-(\d+)")
{:text "2026-12-03" :start 5 :end 15 :groups ("2026" "12" "03")}
user> (re:split "elf, orc;troll" #"[,;]\s*")
("elf" "orc" "troll")
user> (re:replace "elf orc" #"\w+" (fn (m) (up-case (get m :text))))
"ELF ORC"
```

[`(regex:find text pattern)`](#regex-find)
: The first match, or `false`

[`(regex:find-all text pattern)`](#regex-find-all)
: Every match, from the left

[`(regex:split text pattern)`](#regex-split)
: The pieces of text between the matches

[`(regex:replace text pattern new)`](#regex-replace)
: The text with something new in place of every match

[`(regex:escape text)`](#regex-escape)
: A pattern that matches the text exactly

These functions are in `ashly/regex`, a module of the standard library, so a file requires it with `(require (ashly regex))` before calling them. Each takes the text first and the pattern second, both strings. These are the pieces of a pattern you will use most:

| Written | Matches |
|---|---|
| `.` | Any character but a newline |
| `\d`, `\w`, `\s` | A digit, a letter, digit or underscore, and white space |
| `\D`, `\W`, `\S` | Any character but those |
| `[aeiou]`, `[a-z]`, `[^,]` | One of the characters listed, one in a range, one not listed |
| `*`, `+`, `?`, `{2,4}` | What stands before it any number of times, once or more, at most once, from 2 to 4 times |
| `*?`, `+?` | The same, as few times as will do |
| `^`, `$`, `\b` | The start of the text, its end, the edge of a word |
| `(...)` | A group, whose text the match keeps |
| `(?<name>...)` | A group with a name |
| `(?:...)` | A group that keeps nothing |
| `\1`, `\k<name>` | The text a group matched, again |
| `(?=...)`, `(?!...)` | Followed by that, or not, without matching it |
| `(?<=...)`, `(?<!...)` | Coming after that, or not |
| `(?i)` | Any case, from there on |
| `(?m)` | `^` and `$` at the start and end of each line |
| `(?s)` | `.` matching a newline too |
| `(?x)` | Spaces and `#` comments in the pattern left out |

A `|` between two patterns matches either one, as `#"elf|orc"` does. `\d` matches a digit of any script, such as `٢`, while `[0-9]` matches only 0 to 9. A `\` before any character that has a meaning in patterns matches that character itself, as `\.` and `\(` do, and [`regex:escape`](#regex-escape) puts one before each such character in a text.

A pattern without backreferences or lookaround takes time that grows with the text alone, whatever the pattern. One with them may try many ways to match, so a search that takes more than ten million steps stops with an error of kind `:value` instead of running on. A pattern that isn't valid is an error of kind `:value` that gives the reason. As in Perl, that includes a pattern that calls or tests a group it doesn't have, such as `\g<5>` or `(?(5)a|b)` without five groups, and one with `\K` inside a lookahead or lookbehind. Each interpreter keeps the patterns it has compiled lately, so a pattern used in a loop is compiled once.

### `(regex:find text pattern)` {#regex-find}

Gives the first match of the pattern in the text, or `false` when there is none, so it works as the test of an [`if`](@/core-reference.md#if). A match is a table of `:text`, the text it matched, `:start` and `:end`, the position where it starts and the one after it ends, and `:groups`, the text of each group in the order its `(` stands, with `false` for a group that took no part. Positions count characters, as [`slice`](@/core-reference.md#slice) does, so `(slice text :from start :to end)` gives the match's text.

```ashly
(require (ashly regex))                         ; true
(regex:find "paid 2026-12-03" #"(\d+)-(\d+)")   ; {:text "2026-12" :start 5 :end 12 :groups ("2026" "12")}
(regex:find "héllo wörld" #"w\w+")              ; {:text "wörld" :start 6 :end 11 :groups ()}
(regex:find "b" #"(a)|(b)")                     ; {:text "b" :start 0 :end 1 :groups (false "b")}
(regex:find "the the cat" #"(\w+) \1")          ; {:text "the the" :start 0 :end 7 :groups ("the")}
(regex:find "no dates" #"\d+")                  ; false
(regex:find "x" #"(")                           ; error: not a pattern: "(", opening parenthesis without closing parenthesis
```

### `(regex:find-all text pattern)` {#regex-find-all}

Gives a list of every match from the left, none overlapping, each a table as [`regex:find`](#regex-find) gives. A pattern that can match no text at all finds an empty match between characters, but never where another match ends.

```ashly
(require (ashly regex))                                              ; true
(map (fn (m) (get m :text)) (regex:find-all "a1 b22 c333" #"\d+"))   ; ("1" "22" "333")
(map (fn (m) (get m :start)) (regex:find-all "baaab" #"a*"))         ; (0 1 5)
(regex:find-all "abc" #"\d")                                         ; ()
```

### `(regex:split text pattern)` {#regex-split}

Gives the pieces of text between the matches [`regex:find-all`](#regex-find-all) finds, one more than there are matches, empty pieces included. The pattern's groups change nothing.

```ashly
(require (ashly regex))                     ; true
(regex:split "elf, orc;troll" #"[,;]\s*")   ; ("elf" "orc" "troll")
(regex:split ",a,,b" #",")                  ; ("" "a" "" "b")
(regex:split "abc" #"")                     ; ("" "a" "b" "c" "")
```

### `(regex:replace text pattern new)` {#regex-replace}

Gives the text with something new in place of every match [`regex:find-all`](#regex-find-all) finds. A string goes in exactly as it is written, so a `$` or `\` in it stands for itself. A function is called with each match and gives what goes in its place, written as [`join`](@/core-reference.md#join) writes an item, so it can use the match's groups.

```ashly
(require (ashly regex))                                             ; true
(regex:replace "a  b   c" #" +" " ")                                ; "a b c"
(regex:replace "cost: 5" #"\d+" "$1")                               ; "cost: $1"
(regex:replace "elf orc" #"\w+" (fn (m) (up-case (get m :text))))   ; "ELF ORC"
(regex:replace "x=1 y=22" #"\d+" (fn (m) (length (get m :text))))   ; "x=1 y=2"
(regex:replace "a" #"a" 3)                                          ; error: not of type :string or :fn: 3
```

### `(regex:escape text)` {#regex-escape}

Gives a pattern that matches the text exactly, with a `\` before each character that has a meaning in patterns, so text from data can stand in a pattern of your own.

```ashly
(require (ashly regex))                                ; true
(regex:escape "1+1=(2)")                               ; "1\\+1=\\(2\\)"
(regex:find "is 1+1=(2)?" (regex:escape "1+1=(2)"))    ; {:text "1+1=(2)" :start 3 :end 10 :groups ()}
```

## ashly/stats {#stats}

`ashly/stats` sums up a series of numbers: its average, its middle, how spread out it is and where a given share of it falls. Each function takes whatever [`for`](@/core-reference.md#for) takes, so a list, a vector or a stream of numbers.

```ashly-repl
user> (require (ashly stats))
true
user> (const frames [16.2 16.9 15.8 33.1 16.4 17.0 16.1])
frames
user> (stats:mean frames)
18.785714285714285
user> (stats:median frames)
16.4
user> (stats:percentile frames 95)
28.27
```

[`(stats:mean series)`](#stats-mean)
: The average

[`(stats:median series)`](#stats-median)
: The middle number

[`(stats:percentile series percent)`](#stats-percentile)
: The number that percent of the way through by rank

[`(stats:variance series :sample true)`](#stats-variance)
: How spread out the numbers are

[`(stats:deviation series :sample true)`](#stats-variance)
: The spread in the numbers' own units

A series with no numbers in it is an error, and so is an item that is no number.

### `(stats:mean series)` {#stats-mean}

Gives the sum of the numbers divided by how many there are, as a float. Integers are summed exactly, and floats with the rounding error of each addition carried along, so a long series of small numbers doesn't drift.

```ashly
(require (ashly stats))                            ; true
(stats:mean [1 2 3 4])                             ; 2.5
(stats:mean (collect (take (repeat 0.1) 100000)))  ; 0.1
(stats:mean ())                                    ; error: mean of ()
```

### `(stats:median series)` {#stats-median}

Gives the middle number once they're sorted, as it is, or halfway between the two middle numbers when there's an even count. It's the 50th [percentile](#stats-percentile).

```ashly
(require (ashly stats))   ; true
(stats:median [3 1 2])    ; 2
(stats:median [1 2 3 4])  ; 2.5
```

### `(stats:percentile series percent)` {#stats-percentile}

Sorts the numbers and goes `percent` of the way from the least to the greatest by rank, from 0 to 100, as NumPy and spreadsheets' `PERCENTILE.INC` do. A rank between two numbers gives a point between them by [`lerp`](@/core-reference.md#lerp), so the 95th percentile of frame times tells how slow the slowest frames run.

```ashly
(require (ashly stats))            ; true
(stats:percentile [1 2 3 4 5] 95)  ; 4.8
(stats:percentile [10 20 30] 0)    ; 10
(stats:percentile [10 20 30] 100)  ; 30
(stats:percentile [10 20 30] 101)  ; error: not from 0 to 100: 101
```

### `(stats:variance series :sample true)`<br>`(stats:deviation series :sample true)` {#stats-variance}

`stats:variance` gives the average squared distance of the numbers from their mean, and `stats:deviation`, its square root, gives that spread in the numbers' own units. They take the numbers as a sample of something larger and divide by one less than the count, as statistics usually does, unless `:sample` is `false`, which divides by the count.

```ashly
(require (ashly stats))                            ; true
(stats:variance [2 4 4 4 5 5 7 9])                 ; 4.571428571428571
(stats:variance [2 4 4 4 5 5 7 9] :sample false)   ; 4.0
(stats:deviation [2 4 4 4 5 5 7 9] :sample false)  ; 2.0
(stats:variance [5])                               ; error: a sample of one number: [5]
```

## ashly/time {#ashly-time}

`ashly/time` works with moments and with dates and times on the calendar. A moment is an `instant`, the nanoseconds since the start of 1970 in UTC. A reading of the calendar and clock with no zone, such as a birthday or a meeting at 9:00, is a `civil` reading, holding a date, a time of day or both. A zone, such as `"Europe/Paris"`, turns one into the other, and the functions that need one take `:zone`, your local zone unless you give another.

```ashly-repl
user> (require (ashly time))
true
user> (time:parse "2026-12-07T09:30:00-05:00")
#[time:instant :ns 1_796_653_800_000_000_000]
user> (time:string #1 :zone "Europe/Paris")
"2026-12-07T15:30:00+01:00"
user> (time:civil-of #2 :zone "Asia/Tokyo")
#[time:civil :year 2_026 :month 12 :day 7 :hour 23 :minute 30 :second 0 :ns 0]
user> (time:string (time:add (time:civil :year 2026 :month 1 :day 31) :months 1))
"2026-02-28"
user> (time:between (time:parse "2026-01-01") (time:parse "2026-12-07") :unit :days)
340
```

Zones come from your system's IANA time zone database, or, where the system has none, as on Windows, from a copy of it that ashly carries, so the same names work everywhere. A clock time that a change of offset skips moves forward by the change, and one it repeats is its first moment. `sort` orders instants, and civil readings of one shape, by `:by 'values`.

[`(time:now)`](#time-now)
: The current instant

[`(time:instant ns)`](#time-now)
: An instant of nanoseconds since 1970

[`(time:civil :year () :month () :day () :hour () :minute () :second () :ns ())`](#time-civil)
: A date, a time of day or both, with no zone

[`(time:civil-of instant :zone (local-zone))`](#time-civil-of)
: The instant's reading in a zone

[`(time:instant-of civil :zone (local-zone))`](#time-civil-of)
: The instant a dated reading names in a zone

[`(time:add value :years 0 :months 0 :weeks 0 :days 0 :hours 0 :minutes 0 :seconds 0 :ns 0 :zone (local-zone))`](#time-add)
: The instant or reading moved by amounts of time

[`(time:between from to :unit :ns :zone (local-zone))`](#time-between)
: The whole units from one to the other

[`(time:weekday civil)`](#time-weekday)
: The day of the week, from 1 for Monday

[`(time:days-in-month year month)`](#time-weekday)
: How many days the month has

[`(time:local-zone)`](#time-local-zone)
: The name of your local zone

[`(time:string value :zone (local-zone))`](#time-string)
: ISO 8601 text of an instant or reading

[`(time:parse text)`](#time-string)
: The instant or reading ISO 8601 text names

### `(time:now)`<br>`(time:instant ns)` {#time-now}

`time:now` gives the current moment as an instant, read from the system clock as [`os:time`](#time) reads it, so its last three digits of nanoseconds are 0. `time:instant` makes an instant of the nanoseconds since the start of 1970 in UTC, which its `:ns` holds, so a time from [`file:info`](#file-info), in microseconds, is `(time:instant (* modified 1_000))`.

```ashly
(require (ashly time))                           ; true
(time:instant 0)                                 ; #[time:instant :ns 0]
(time:string (time:instant 0) :zone "UTC")       ; "1970-01-01T00:00:00Z"
(type (time:now))                                ; time:instant
```

### `(time:civil :year () :month () :day () :hour () :minute () :second () :ns ())` {#time-civil}

Makes a civil reading of a date, a time of day or both. A date needs `:year`, `:month` and `:day`, and a time of day `:hour` and `:minute`, with `:second` and `:ns` 0 when you leave them out. The parts a reading lacks are `()`, and you read the others with [`get`](@/core-reference.md#get). Any year works, the calendar running back before it began and year 0 being 1 BC. A date or time no calendar has, such as February 29 of 2026, or 24:00, is an error of kind `:value`.

```ashly
(require (ashly time))                                       ; true
(time:string (time:civil :year 2026 :month 12 :day 7))       ; "2026-12-07"
(time:string (time:civil :hour 7 :minute 32))                ; "07:32:00"
(get (time:civil :year 2026 :month 12 :day 7) :month)        ; 12
(time:civil :year 2026 :month 2 :day 29)                     ; error: no such date: 2026-02-29
```

### `(time:civil-of instant :zone (local-zone))`<br>`(time:instant-of civil :zone (local-zone))` {#time-civil-of}

`time:civil-of` gives an instant's civil reading in a zone, its date and time of day as a clock there shows them. `time:instant-of` gives the instant a dated reading names in a zone, at midnight when it has no time of day. A zone is an IANA name such as `"America/New_York"`, `"UTC"`, a fixed offset such as `"+05:30"`, or a rule such as the `TZ` variable holds. A name no database knows is an error of kind `:missing`.

When clocks go forward, the times they skip move forward by the change, so 02:30 on such a night is read as 03:30. When clocks go back, a time they repeat names its first moment.

```ashly
(require (ashly time))                                                                       ; true
(time:string (time:civil-of (time:instant 0) :zone "Asia/Kolkata"))                      ; "1970-01-01T05:30:00"
(time:string (time:instant-of (time:civil :year 2026 :month 3 :day 8 :hour 2 :minute 30)
                              :zone "America/New_York")
             :zone "America/New_York")                                                       ; "2026-03-08T03:30:00-04:00"
(time:civil-of (time:now) :zone "Nowhere/Land")                                              ; error: no such zone: "Nowhere/Land"
```

### `(time:add value :years 0 :months 0 :weeks 0 :days 0 :hours 0 :minutes 0 :seconds 0 :ns 0 :zone (local-zone))` {#time-add}

Gives the instant or civil reading moved by the amounts, below 0 to move back, years and months first, then weeks and days, then the rest. A month keeps the day of its date when it can, and takes its last day when it can't, so one month after January 31 is the last day of February. A time of day carries over into its date, or wraps around midnight when it has none.

An instant moves by years, months, weeks and days as its reading in the zone does, so a day after noon is noon the next day even across a change of clocks, while 24 hours is exactly that. Years, months, weeks or days for a time of day alone, or hours and less for a date alone, are an error of kind `:value`.

```ashly
(require (ashly time))                                                              ; true
(time:string (time:add (time:civil :year 2024 :month 1 :day 31) :months 1))         ; "2024-02-29"
(time:string (time:add (time:civil :hour 23 :minute 0) :hours 2))                    ; "01:00:00"
(time:string (time:add (time:parse "2026-03-07T12:00:00-05:00") :days 1 :zone "America/New_York")
             :zone "America/New_York")                                              ; "2026-03-08T12:00:00-04:00"
(time:add (time:civil :hour 1 :minute 0) :days 1)                                    ; error: a time of day has no date to add years, months, weeks or days to
```

### `(time:between from to :unit :ns :zone (local-zone))` {#time-between}

Gives how many whole units [`time:add`](#time-add) can move `from` by without passing `to`, below 0 when `to` is earlier. The unit is `:years`, `:months`, `:weeks`, `:days`, `:hours`, `:minutes`, `:seconds` or `:ns`. It takes two instants, counting years, months, weeks and days by their readings in the zone, or two civil readings of the same shape, two dates counting years to days and two times of day hours and less.

```ashly
(require (ashly time))                                                              ; true
(time:between (time:parse "2000-01-31") (time:parse "2026-12-07") :unit :years)     ; 26
(time:between (time:parse "2026-01-31") (time:parse "2026-02-28") :unit :months)    ; 1
(time:between (time:parse "10:00") (time:parse "08:30") :unit :minutes)             ; -90
(time:between (time:parse "10:00") (time:parse "11:00") :unit :days)                ; error: a time of day holds no years, months, weeks or days
```

### `(time:weekday civil)`<br>`(time:days-in-month year month)` {#time-weekday}

`time:weekday` gives the day of the week of a dated civil reading, from 1 for Monday to 7 for Sunday, as ISO 8601 numbers them. `time:days-in-month` gives how many days a month of a year has.

```ashly
(require (ashly time))                                       ; true
(time:weekday (time:civil :year 2026 :month 12 :day 7))      ; 1
(time:days-in-month 2024 2)                                  ; 29
(time:days-in-month 2100 2)                                  ; 28
```

### `(time:local-zone)` {#time-local-zone}

Gives the name of your local zone: the one the `TZ` variable names, else the one your system's `/etc/localtime` points to, else `"UTC"`. Windows has no `/etc/localtime`, so there it is `TZ`'s zone or UTC.

```ashly
(require (ashly time))                 ; true
(string? (time:local-zone))            ; true
```

### `(time:string value :zone (local-zone))`<br>`(time:parse text)` {#time-string}

`time:string` writes an instant or civil reading as ISO 8601 text: a date as `2026-12-07`, a time of day as `07:32:00`, the two joined by `T`, and an instant as its reading in the zone followed by the zone's offset, `Z` for UTC. Nanoseconds follow the seconds after a point when there are any, and a year past 9999, or before 0, takes a sign and six digits.

`time:parse` reads that text, and the RFC 3339 text the internet uses, giving an instant when the text ends with an offset and a civil reading when it doesn't. The seconds may be left out, and a space or a lowercase `t` may join the date and time. Text of any other shape is an error of kind `:value`.

```ashly
(require (ashly time))                                                   ; true
(time:string (time:parse "1979-05-27 00:32:00.5-07:00") :zone "UTC")     ; "1979-05-27T07:32:00.5Z"
(time:parse "1979-05-27")                                                ; #[time:civil :year 1_979 :month 5 :day 27 :hour () :minute () :second () :ns ()]
(time:string (time:civil :year 12_345 :month 1 :day 1))                  ; "+012345-01-01"
(time:parse "27/05/1979")                                                ; error: not a date or time: "27/05/1979"
```

## ashly/toml {#toml}

`ashly/toml` reads and writes TOML, the configuration format of files such as `Cargo.toml` and `pyproject.toml`, as its version 1.1.0 lays it out. A table reads as a [table](@/core-reference.md#mappings) with string keys, an array as a [vector](@/core-reference.md#vectors), and dates and times as the records of [`ashly/time`](#ashly-time), so [`get`](@/core-reference.md#get) reaches into what you read with a path of keys and positions. Writing turns a table back into TOML text, its tables below the top written as sections.

```ashly-repl
user> (require (ashly toml))
true
user> (require (ashly time))
true
user> (toml:parse "name = \"Elf\"\n[server]\nport = 8080\nhosts = [\"a\", \"b\"]\nstarted = 2026-12-07T09:30:00Z\n")
{"name" "Elf"
 "server" {"port" 8_080 "hosts" ["a" "b"] "started" #[time:instant :ns 1_796_635_800_000_000_000]}}
user> (get #1 "server" "hosts" 0)
"a"
user> (toml:string {"name" "Elf" "server" {"port" 8080 "day" (time:civil :year 2026 :month 12 :day 7)}})
"name = \"Elf\"

[server]
port = 8080
day = 2026-12-07
"
```

[`(toml:parse text)`](#toml-parse)
: The table TOML text holds

[`(toml:string table)`](#toml-string)
: The table written as TOML text

### `(toml:parse text)` {#toml-parse}

Reads a TOML document, a string or a `:uint8` vector of UTF-8 bytes, into a [table](@/core-reference.md#mappings) whose keys are strings, in the order each is first defined. A `[section]` or a dotted key such as `server.port` makes a table inside another, an array is a [vector](@/core-reference.md#vectors) of any values, and the sections of an array of tables, each written `[[name]]`, read as a vector of tables. Integers can be any size, in decimal or with `0x`, `0o` or `0b`, and floats are 64-bit.

A date and time with an offset, such as `2026-12-07T09:30:00-05:00`, reads as the `time:instant` it names, and a local date, time of day or both as a `time:civil`, each as [`time:parse`](#time-string) reads the same text. Digits of a second past nanoseconds are dropped.

The reader takes TOML exactly as its standard writes it. A key or section defined twice, a date no calendar has, a control character TOML doesn't allow, a byte order mark and any other text TOML doesn't allow are an error of kind `:value` naming the line and column where the text goes wrong, both counted from 1. Ashly's floats are always finite, so `inf` and `nan` are an error of kind `:arithmetic`, as is a float too large for 64 bits.

```ashly
(require (ashly toml))                                     ; true
(toml:parse "a.b = 1\nc = [0x1f, 2.5, 'x']")               ; {"a" {"b" 1} "c" [31 2.5 "x"]}
(toml:parse "[[pet]]\nname = 'Rex'\n[[pet]]\nname = 'Tom'") ; {"pet" [{"name" "Rex"} {"name" "Tom"}]}
(toml:parse "a = 1\na = 2")                                ; error: not valid TOML at line 2, column 1
(toml:parse "a = inf")                                     ; error: float out of range: inf
```

### `(toml:string table)` {#toml-string}

Writes a [table](@/core-reference.md#mappings), or a [record](@/core-reference.md#records) as the table of its fields, as TOML text. Its keys are strings, symbols or keywords, the last two written by their names, and a key holding anything but letters, digits, `-` and `_` is written in quotes. The entries holding a value come first as `key = value` lines, then each table inside it as a `[section]` and each array whose elements are all tables as `[[section]]`s, in order, so a table holding tables writes the way people write configuration files.

A list, a vector or a set is an array on one line, and a table inside one an inline table such as `{ name = "Rex" }`. A `time:instant` is written in UTC, ending in `Z`, and a `time:civil` as [`time:string`](#time-string) writes it. Symbols and keywords elsewhere are written as strings of their names, and numbers as [`string`](@/core-reference.md#string) writes them. What `toml:string` writes, [`toml:parse`](#toml-parse) reads back as an equal table, and so does any reader of TOML 1.0.

TOML has no null, so `()` is an error of kind `:type`, as is anything else TOML can't hold, such as a function, and a key that isn't a string, symbol or keyword. An empty array is written from an empty vector, `[]`.

```ashly
(require (ashly toml))                                         ; true
(split (toml:string {:a 1 :b (list 1 "two")}) :separator "\n")  ; ("a = 1" "b = [1, \"two\"]" "")
(split (toml:string {"pet" [{"name" "Rex"}]}) :separator "\n")  ; ("[[pet]]" "name = \"Rex\"" "")
(toml:string {:a ()})                                          ; error: not a TOML value: ()
```

## ashly/url {#url}

`ashly/url` takes URLs apart, resolves links, and writes text into URLs and back. It reads URLs as RFC 3986 writes them:

```ashly-repl
user> (require (ashly url))
true
user> (const page (url:parse "https://example.com/songs/elf.txt?lang=en&size=small"))
page
user> (get page :host)
"example.com"
user> (get page :port)
443
user> (get (get page :fields) "lang")
"en"
user> (url:resolve "https://example.com/songs/elf.txt" "../covers/elf.png")
"https://example.com/covers/elf.png"
```

[`(url:parse text)`](#url-parse)
: The URL's parts as a table

[`(url:resolve base relative)`](#url-resolve)
: The URL a link names from a base

[`(url:encode text)`](#url-encode)
: The text with its special characters escaped

[`(url:decode text)`](#url-encode)
: The text with its escapes read back

[`(url:query mapping)`](#url-query)
: A form's query string

### `(url:parse text)` {#url-parse}

Gives a table of the URL's parts: `:scheme`, `:user`, `:host`, `:port`, `:path`, `:query`, `:fields` and `:fragment`. A part the URL leaves out is `""`, so a relative URL parses too. The scheme and the host are lowercased, and an IPv6 host comes without its brackets. `:port` is the URL's own, or its scheme's when it gives none: 80 for `http` and `ws`, 443 for `https` and `wss`, 21 for `ftp`, and `false` for any other. The path, query and fragment keep their `%` escapes, since decoding a path would turn an escaped `/` into a separator.

`:fields` gives the query's fields decoded, as a list of name and value pairs in order, so a name given twice keeps both, and [`get`](@/core-reference.md#get) gives the first. A `+` in a field is a space. A host with letters outside ASCII is refused for now, and so is any host the URL standard doesn't allow, such as one holding a space or `<`, or an IPv6 address followed by anything but a port.

```ashly
(require (ashly url))                                                ; true
(get (url:parse "http://[::1]:8080/a") :host)                        ; "::1"
(get (url:parse "http://example.com/a%2Fb") :path)                   ; "/a%2Fb"
(get (url:parse "/search?q=elf+king&q=erlking") :fields)             ; (("q" "elf king") ("q" "erlking"))
(get (url:parse "mailto:elf@example.com") :port)                     ; false
(url:parse "http://example.com:99999/")                              ; error: not a port: "99999"
```

### `(url:resolve base relative)` {#url-resolve}

Gives, as a string, the URL that a link names when it appears on the page at `base`, as a browser follows a link: a path relative to the base's directory, `.` and `..` removed, and a link with its own scheme or host standing as it is. The base has to have a scheme.

```ashly
(require (ashly url))                                                ; true
(url:resolve "https://example.com/a/b" "c")                          ; "https://example.com/a/c"
(url:resolve "https://example.com/a/b" "/c?d")                       ; "https://example.com/c?d"
(url:resolve "https://example.com/a/b" "//cdn.example.com/c")        ; "https://cdn.example.com/c"
(url:resolve "https://example.com/a/b" "../../c")                    ; "https://example.com/c"
(url:resolve "a/b" "c")                                              ; error: not an absolute URL: "a/b"
```

### `(url:encode text)`<br>`(url:decode text)` {#url-encode}

`url:encode` writes each byte of the text's UTF-8 as `%` and two hexadecimal digits, except letters, digits, `-`, `.`, `_` and `~`, so the result fits in any part of a URL. `url:decode` reads the escapes back. A `%` without two hexadecimal digits after it is an error, and so are escaped bytes that aren't UTF-8.

```ashly
(require (ashly url))                     ; true
(url:encode "elf king/é")                 ; "elf%20king%2F%C3%A9"
(url:decode "elf%20king%2F%C3%A9")        ; "elf king/é"
(url:decode "100%")                       ; error: not a percent escape: "%"
```

### `(url:query mapping)` {#url-query}

Gives the keys and values of a table or a list of pairs as a form's query string, each written as [`string`](@/core-reference.md#string) writes it and encoded, a space as `+`.

```ashly
(require (ashly url))                                         ; true
(url:query {"q" "elf king" :page 2})                          ; "q=elf+king&page=2"
(url:query (get (url:parse "?a=1&b=2&a=3") :fields))          ; "a=1&b=2&a=3"
```

## ashly/websocket {#websocket}

`ashly/websocket` keeps a conversation open with a web server, where either side sends a message whenever it likes. A message is text or bytes, and a connection is a handle like a socket of [`ashly/net`](#net), so [`net:close`](#net-close) closes it, and it closes by itself once your script no longer uses it. A `wss:` connection that closes by itself ends without a word to the server, so use `net:close` when the server should know you have left. This script greets a chat server and prints what comes back until the server closes the connection:

```text
(require (ashly websocket))
(let ((chat (websocket:connect "wss://chat.example.com/room?name=elf")))
  (websocket:send chat "hello")
  (let ((message (websocket:receive chat)))
    (while message
      (print message)
      (set message (websocket:receive chat)))))
```

[`(websocket:connect url)`](#websocket-connect)
: A connection to a WebSocket server

[`(websocket:send handle data)`](#websocket-send)
: Sends a message

[`(websocket:receive handle)`](#websocket-send)
: The next message, or `false` once the server has closed

### `(websocket:connect url)` {#websocket-connect}

Connects to the server the URL names and gives a handle of type `:websocket`. The URL starts with `ws:` or `wss:`, and `wss:` is encrypted with [`net:tls`](#net-tls). If the server won't take a WebSocket at that URL, the error tells what it answered instead.

```ashly
(require (ashly websocket))                                   ; true
(websocket:connect "https://example.com/")                    ; error: not a ws or wss URL: "https://example.com/"
(websocket:connect "ws://127.0.0.1:1/")                       ; error: cannot connect to 127.0.0.1:1: Connection refused (os error 111)
```

### `(websocket:send handle data)`<br>`(websocket:receive handle)` {#websocket-send}

`websocket:send` sends a string as a text message or a `:uint8` vector as a binary one, and gives it back. `websocket:receive` waits for the next message and gives a string for a text message or a `:uint8` vector for a binary one, however many pieces the server sent it in. Once the server has closed the connection, `websocket:receive` gives `false` each time you ask, so a loop reads until it gets `false`, and sending is an error.

```ashly
(require (ashly websocket))                                   ; true
(websocket:send "ws://example.com/" "hello")                  ; error: not of type :websocket: "ws://example.com/"
(websocket:receive "ws://example.com/")                       ; error: not of type :websocket: "ws://example.com/"
```

## ashly/yaml {#yaml}

`ashly/yaml` reads and writes YAML, the indented text of configuration files for many tools, as its version 1.2 lays it out. A mapping reads as a [table](@/core-reference.md#mappings) in the order written and a sequence as a [vector](@/core-reference.md#vectors), and a plain value reads as a number, a boolean or `()` when it looks like one and as a string otherwise. Writing turns a value back into YAML text, indented as people write it.

```ashly-repl
user> (require (ashly yaml))
true
user> (yaml:parse "name: Elf\nport: 8080\nhosts:\n  - a\n  - b\ndebug: no\n")
{"name" "Elf" "port" 8_080 "hosts" ["a" "b"] "debug" "no"}
user> (get #1 "hosts" 1)
"b"
user> (yaml:string {"name" "Elf" "songs" [{"title" "yes" "length" 3.5}]})
"name: Elf
songs:
  - title: \"yes\"
    length: 3.5
"
```

A file of several documents, each starting with `---`, reads as a stream a document at a time:

```ashly-repl
user> (collect (yaml:stream (list "a: 1\n---\na: " "2\n")))
({"a" 1} {"a" 2})
```

[`(yaml:parse text)`](#yaml-parse)
: The value of a YAML document

[`(yaml:string value)`](#yaml-string)
: The value written as YAML text

[`(yaml:stream chunks)`](#yaml-stream)
: A stream of the documents in YAML text read in chunks

### `(yaml:parse text)` {#yaml-parse}

Reads the one document of YAML text, a string or a `:uint8` vector of UTF-8 bytes. A mapping is a [table](@/core-reference.md#mappings) in the order written and a sequence a [vector](@/core-reference.md#vectors) of any values. A plain value follows YAML 1.2's core schema: `null`, `~` and nothing at all read as `()`, `true` and `false` as booleans, numbers in decimal, `0o` or `0x` as integers of any size and the rest with a point or an exponent as floats. Anything else is a string, `yes`, `no`, `on` and `off` included, and a quoted value or a block of text after `|` or `>` is always a string. A text with no document gives `()`.

A key reads as any value does, so `1: one` keys by the integer 1. An alias such as `*base` gives the value its anchor `&base` marks, and a `<<` key merges the mapping it holds, or each of a list of them, into its own mapping, the mapping's own keys winning. The tags `!!str`, `!!int`, `!!float`, `!!bool`, `!!null`, `!!seq` and `!!map` choose a value's type, so `!!str 12` is a string.

Text YAML doesn't allow is an error of kind `:value` naming the line and column, both counted from 1, and so are a key given twice in one mapping, a tag of another application such as `!Ref`, and a second document, which [`yaml:stream`](#yaml-stream) reads. Ashly's floats are always finite, so `.inf` and `.nan` are an error of kind `:arithmetic`.

```ashly
(require (ashly yaml))                                     ; true
(yaml:parse "[1, 0x1f, 2.5, ~, yes, '7']")                 ; [1 31 2.5 () "yes" "7"]
(yaml:parse "base: &b {x: 1}\nmore: {<<: *b, y: 2}")       ; {"base" {"x" 1} "more" {"x" 1 "y" 2}}
(yaml:parse "a: 1\na: 2")                                  ; error: a key given twice: "a"
(yaml:parse "a: !Ref Foo")                                 ; error: unknown YAML tag: !Ref
```

### `(yaml:string value)` {#yaml-string}

Writes a value as one YAML document. A table is a mapping of `key: value` lines and a list, a vector or a set a sequence of `- value` lines, a collection inside a mapping going on the lines below its key, two spaces deeper. A record is the mapping of its fields, `()` is `null`, and numbers are written as [`string`](@/core-reference.md#string) writes them. A key is a string, a symbol, a keyword, a number, a boolean or `()`.

A string is written as it is when YAML reads it back as that same string, and in double quotes otherwise, so `"yes"`, `"1"`, `""` and a string starting with a space or holding `: ` are quoted, and line breaks are written as `\n`. Symbols and keywords elsewhere are written as strings of their names. What `yaml:string` writes, [`yaml:parse`](#yaml-parse) reads back as an equal value, lists and sets coming back as vectors. Anything YAML can't hold, such as a function, is an error of kind `:type`.

```ashly
(require (ashly yaml))                                         ; true
(split (yaml:string {:a 1 :b (list "x" "no")}) :separator "\n")  ; ("a: 1" "b:" "  - x" "  - \"no\"" "")
(yaml:string (fn list))                                        ; error: not a YAML value: #[function list]
```

### `(yaml:stream chunks)` {#yaml-stream}

Gives a [stream](@/core-reference.md#streams) of the documents in a series of strings and `:uint8` vectors, read as one text run together. It takes a chunk only when the next document needs it, so a file's chunks from [`file:chunks`](#file-lines) or a response's body from [`http:request`](#http-request) is read a document at a time, whatever its size. Each document is read as [`yaml:parse`](#yaml-parse) reads one, and the lines and columns an error names count from the start of the first chunk.

```ashly
(require (ashly yaml))                                         ; true
(collect (yaml:stream (list "--- 1\n--- [2]\n---\n")))         ; (1 [2] ())
(collect (yaml:stream (list "a: 1\n---\nb: [")))               ; error: not valid YAML at line 3, column 5
```

## ashly/zlib {#zlib}

`ashly/zlib` compresses and decompresses zlib, the deflate compression with a small header and an Adler-32 checksum that PNG images and HTTP's `deflate` encoding hold. The same compression without the header is [`ashly/deflate`](#deflate), and in files of its own [`ashly/gzip`](#gzip).

```ashly-repl
user> (require (ashly zlib))
true
user> (zlib:compress "elf king")
[120 156 75 205 73 83 200 206 204 75 7 0 13 82 3 1]
user> (decode (zlib:decompress #1))
"elf king"
```

[`(zlib:compress data :level 6)`](#zlib-compress)
: The bytes compressed

[`(zlib:decompress data)`](#zlib-decompress)
: The bytes compressed data holds

[`(zlib:stream chunks)`](#zlib-stream)
: A stream of the bytes compressed data holds, read in chunks

### `(zlib:compress data :level 6)` {#zlib-compress}

Compresses a string, as its UTF-8 bytes, a `:uint8` vector, or a series of them run together, such as a list or the [stream](@/core-reference.md#streams) of a file's chunks, and gives the compressed bytes as a `:uint8` vector. `:level` runs from 0, which stores the bytes as they are, to 9, the smallest output and the slowest, and 6 is the balance zlib itself chooses. A level outside 0 to 9 is an error of kind `:value`.

```ashly
(require (ashly zlib))                                          ; true
(slice (zlib:compress "elf" :level 9) :from 0 :to 2)            ; [120 218]
```

### `(zlib:decompress data)` {#zlib-decompress}

Gives the bytes compressed data holds as a `:uint8` vector, which [`decode`](@/core-reference.md#encode) turns into a string when they're text. The data is a `:uint8` vector or a series of chunks run together. The Adler-32 checksum is checked, and data needing a preset dictionary is refused. Data that isn't valid, that ends early, that has anything after its end or that holds nothing at all is an error of kind `:value`.

```ashly
(require (ashly zlib))                                          ; true
(decode (zlib:decompress (zlib:compress "elf king")))           ; "elf king"
(zlib:decompress (vector :uint8 120 156 3 0 0 0 0 2))           ; error: not valid zlib data
```

### `(zlib:stream chunks)` {#zlib-stream}

Gives a [stream](@/core-reference.md#streams) of the bytes compressed data holds, as `:uint8` vectors of at most 65,536 bytes each, from a series of chunks such as a file's from [`file:chunks`](#file-lines) or a response's body from [`http:request`](#http-request). It takes a chunk only when the next piece needs it, so compressed data of any size is read without holding it whole. It checks what [`zlib:decompress`](#zlib-decompress) checks, and a fault found as the chunks end is an error as the stream ends.

```ashly
(require (ashly zlib))                                          ; true
(collect (zlib:stream (zlib:compress "elf")))                   ; ([101 108 102])
```

## ashly/zstd {#zstd}

`ashly/zstd` compresses and decompresses Zstandard, the format of `.zst` files, which decompresses faster than gzip and usually compresses smaller. Data holds one or more frames, and reading it reads every frame in turn and skips the skippable frames some programs add.

```ashly-repl
user> (require (ashly zstd))
true
user> (length (zstd:compress (fill :uint8 100_000)))
14
user> (decode (zstd:decompress (zstd:compress "elf king")))
"elf king"
```

[`(zstd:compress data)`](#zstd-compress)
: The bytes compressed

[`(zstd:decompress data)`](#zstd-decompress)
: The bytes compressed data holds

[`(zstd:stream chunks)`](#zstd-stream)
: A stream of the bytes compressed data holds, read in chunks

### `(zstd:compress data)` {#zstd-compress}

Compresses a string, as its UTF-8 bytes, a `:uint8` vector, or a series of them run together, such as a list or the [stream](@/core-reference.md#streams) of a file's chunks, and gives the compressed bytes as a `:uint8` vector. It compresses at one level, about as fast and as small as `zstd -1`, and writes a checksum of the content in the frame.

```ashly
(require (ashly zstd))                                          ; true
(slice (zstd:compress "elf") :from 0 :to 4)                     ; [40 181 47 253]
```

### `(zstd:decompress data)` {#zstd-decompress}

Gives the bytes compressed data holds as a `:uint8` vector, which [`decode`](@/core-reference.md#encode) turns into a string when they're text. The data is a `:uint8` vector or a series of chunks run together. Each frame's content checksum and size are checked where it holds them, and a frame needing a dictionary is refused. A frame without a checksum is checked by the decoding alone, which lets through some damage that the `zstd` program's decoder finds. Data that isn't valid, that ends early, that has anything after its end or that holds nothing at all is an error of kind `:value`.

```ashly
(require (ashly zstd))                                          ; true
(decode (zstd:decompress (zstd:compress (list "elf " "king")))) ; "elf king"
(zstd:decompress (vector :uint8 40 181 47))                     ; error: not valid zstd data
```

### `(zstd:stream chunks)` {#zstd-stream}

Gives a [stream](@/core-reference.md#streams) of the bytes compressed data holds, as `:uint8` vectors of at most 65,536 bytes each, from a series of chunks such as a file's from [`file:chunks`](#file-lines) or a response's body from [`http:request`](#http-request). It takes a chunk only when the next piece needs it, so compressed data of any size is read without holding it whole. It checks what [`zstd:decompress`](#zstd-decompress) checks, and a fault found as the chunks end is an error as the stream ends.

```ashly
(require (ashly zstd))                                          ; true
(collect (zstd:stream (zstd:compress "elf")))                   ; ([101 108 102])
```
