;;; ashly.el --- Major mode and REPL client for the ashly language  -*- lexical-binding: t; -*-

;; Author: AshySoft
;; Version: 0.2.0
;; Package-Requires: ((emacs "30.1"))
;; Keywords: languages, lisp
;; URL: https://github.com/AshySoft/ashly

;;; Commentary:

;; `ashly-mode' edits ashly scripts, files ending in .ash.  The command
;; `ashly' starts the ashly runner for the current project with a server
;; inside it, talks to it over its standard input and output and opens a REPL, as SLY
;; does for Common Lisp.  From a script's buffer, `ashly-load-file' loads
;; the file into that process, `ashly-compile-defun' compiles the top-level
;; form at point as text of the file's module, `ashly-sync' switches the
;; REPL to the file's module, xref finds definitions and macrostep expands
;; macro calls in place.  `ashly-inspect-defun' and
;; `ashly-inspect-last-expression' open a form's value in the inspector,
;; as RET does on a value or the last error the REPL shows.  An error no
;; `try' catches stops in a debugger with its frames alive, as SLY's does.
;; `ashly-toggle-trace' records the calls of a function, which
;; `ashly-show-trace' shows as a tree, as SLY's trace dialog does.
;; `ashly-toggle-profiling' samples where the time goes and counts the
;; values each function makes, which `ashly-show-profile' shows and
;; `ashly-write-flame-graph' writes as a flame graph.
;; `ashly-toggle-sticker' marks a form so each value it gives is recorded,
;; shown on the form and replayed by `ashly-replay-stickers', as SLY's
;; stickers do.

;;; Code:

(require 'cl-lib)
(require 'color)
(require 'comint)
(require 'compile)
(require 'flymake)
(require 'hi-lock)
(require 'lisp-mode)
(require 'pp)
(require 'project)
(require 'pulse)
(require 'subr-x)
(require 'xref)

(defvar calculate-lisp-indent-last-sexp)
(defvar macrostep-sexp-at-point-function)
(defvar macrostep-environment-at-point-function)
(defvar macrostep-expand-1-function)
(defvar macrostep-print-function)
(defvar macrostep-macro-form-p-function)
(defvar highlight-numbers-modelist)

;;;; Customization

(defgroup ashly nil
  "Ashly scripts and the ashly runner."
  :group 'languages
  :prefix "ashly-")

(defcustom ashly-program "ashly"
  "The ashly runner, a file name or a command found on `exec-path'."
  :type 'string)

(defcustom ashly-core-frames nil
  "Non-nil to start ashly with --core-frames, so errors list core's frames too.
A process already running keeps what it was started with until a restart."
  :type 'boolean)

(defcustom ashly-repl-history-file (locate-user-emacs-file "ashly-repl-history")
  "File the REPL's input history is read from and saved to, or nil for none."
  :type '(choice file (const nil)))

(defface ashly-repl-error-face '((t :inherit error))
  "Face of an error the REPL shows.")

(defface ashly-repl-hint-face '((t :inherit highlight))
  "Face of a value's number shown while a `##' is typed in the REPL.")

(defface ashly-repl-hint-match-face '((t :inherit match))
  "Face of the number a typed `##' completes, and of the `##' itself.")

(defface ashly-repl-output-face
  '((((class color) (background dark)) :foreground "VioletRed1")
    (((class color) (background light)) :foreground "steel blue")
    (t :inherit font-lock-string-face))
  "Face of the text a script prints in the REPL, as SLY's REPL shows it.")

(defface ashly-core-function-face '((t :inherit font-lock-builtin-face))
  "Face of a call's name when it calls one of core's functions.")

(defface ashly-definition-face '((t :inherit font-lock-function-name-face))
  "Face of the name `fn', `macro' or `method' defines.")

(defface ashly-module-face '((t :inherit font-lock-preprocessor-face))
  "Face of a name's `module:' prefix.")

;;;; Names

(defconst ashly-special-forms
  '("backquote" "begin" "block" "case" "declare" "defer" "export" "flet" "for" "if" "let" "quote"
    "require" "return" "set" "shadow" "try" "while")
  "Special forms of the language, kept current by the ashly names check.")

(defconst ashly-defining-forms
  '("const" "fn" "macro" "method" "record" "test" "type-group")
  "Defining forms of the language, kept current by the ashly names check.")

(defconst ashly-core-macros
  '("and" "assert" "compose" "dec" "inc" "once-only" "or" "partial" "produce" "time" "typecase"
    "until" "with-gensyms")
  "Macros of core, kept current by the ashly names check.")

(defconst ashly-core-functions
  '("*" "+" "-" "/" "<" "<=" "=" ">" ">=" "abs" "alist?" "alpha?" "alphanumeric?" "always" "any?"
    "append" "ascii?" "boolean?" "broadcast" "call" "ceiling" "chain" "character" "clamp" "code"
    "collect" "cons" "count" "cut" "cycle" "decimals" "decode" "difference" "digit?" "distinct" "div"
    "down-case" "drop" "drop-until" "drop-while" "empty?" "encode" "ends-with?" "error" "even?"
    "every?" "expand" "expand-all" "false?" "fill" "filter" "find" "first" "flatten" "float32"
    "float64" "float?" "floor" "fn?" "fold-case" "format" "gcd" "gensym" "get" "get-each" "graphemes"
    "group-types" "has-key?" "has?" "identity" "in-module" "int" "int16" "int32" "int64" "int8"
    "int?" "interleave" "intersection" "is" "isqrt" "join" "keys" "keyword" "keyword?" "lcm" "length"
    "lerp" "list" "list?" "listed" "lowercase?" "map" "max" "min" "minus?" "mismatch" "mod" "next"
    "normalize" "not" "nth" "number" "number?" "odd?" "once" "only" "pad" "pairs" "partition"
    "plist?" "plus?" "position" "pow" "print" "put" "put-nth" "range" "reduce" "rem" "remove"
    "repeat" "replace" "rest" "reverse" "round" "search" "sentences" "separate" "set-of" "set?"
    "sign" "sleep" "slice" "sort" "split" "sqrt" "starts-with?" "stream" "stream?" "string" "string?"
    "subset?" "symbol" "symbol?" "table" "table?" "take" "take-until" "take-while" "title-case"
    "trim" "true?" "type" "type-group?" "type-groups" "type?" "uint16" "uint32" "uint64" "uint8"
    "union" "up-case" "uppercase?" "values" "vector" "vector-type" "vector?" "whitespace?" "with"
    "without" "words" "zero?" "zip" "~=")
  "Functions of core, kept current by the ashly names check.")

(defconst ashly-core-constants
  '("float32-max" "float32-min" "float64-max" "float64-min" "int16-max" "int16-min" "int32-max"
    "int32-min" "int64-max" "int64-min" "int8-max" "int8-min" "uint16-max" "uint16-min" "uint32-max"
    "uint32-min" "uint64-max" "uint64-min" "uint8-max" "uint8-min" "version")
  "Constants of core, kept current by the ashly names check.")

(defconst ashly-core-signatures
  '(("*" "(* number...)")
    ("+" "(+ number...)")
    ("-" "(- number more...)")
    ("/" "(/ number more...)")
    ("<" "(< value more...)")
    ("<=" "(<= value more...)")
    ("=" "(= value more...)")
    (">" "(> value more...)")
    (">=" "(>= value more...)")
    ("abs" "(abs number)")
    ("alist?" "(alist? value)")
    ("alpha?" "(alpha? string)")
    ("alphanumeric?" "(alphanumeric? string)")
    ("always" "(always value)")
    ("and" "(and form form more...)")
    ("any?" "(any? function series)")
    ("append" "(append sequence value...)")
    ("ascii?" "(ascii? string)")
    ("assert" "(assert form)")
    ("backquote" "(backquote form)")
    ("base64:decode" "(base64:decode text :url false)")
    ("base64:encode" "(base64:encode data :url false)")
    ("begin" "(begin form more...)")
    ("bits:*" "(bits:* integer...)")
    ("bits:+" "(bits:+ integer...)")
    ("bits:-" "(bits:- integer more...)")
    ("bits:<<" "(bits:<< integer count :length false)")
    ("bits:>>" "(bits:>> integer count :length false)")
    ("bits:and" "(bits:and integer...)")
    ("bits:count" "(bits:count integer)")
    ("bits:field" "(bits:field integer :from 0 :to 64)")
    ("bits:length" "(bits:length integer)")
    ("bits:not" "(bits:not integer)")
    ("bits:or" "(bits:or integer...)")
    ("bits:rotate-left" "(bits:rotate-left integer count :length 64)")
    ("bits:rotate-right" "(bits:rotate-right integer count :length 64)")
    ("bits:set?" "(bits:set? integer position)")
    ("bits:string" "(bits:string integer :length 1)")
    ("bits:wide*" "(bits:wide* a b :length 64)")
    ("bits:xor" "(bits:xor integer...)")
    ("block" "(block name form more...)")
    ("boolean?" "(boolean? value)")
    ("broadcast" "(broadcast function value more...)")
    ("bytes:read" "(bytes:read bytes type position :order :little)")
    ("bytes:write" "(bytes:write bytes type position value :order :little)")
    ("call" "(call function argument...)")
    ("case" "(case key clause more...)")
    ("ceiling" "(ceiling number)")
    ("chain" "(chain series)")
    ("character" "(character code-point)")
    ("clamp" "(clamp value low high)")
    ("code" "(code string)")
    ("collect" "(collect series :as ())")
    ("compose" "(compose function more...)")
    ("cons" "(cons value list)")
    ("const" "(const name value)")
    ("count" "(count function series)")
    ("csv:parse" "(csv:parse text :header false)")
    ("csv:stream" "(csv:stream chunks :header false)")
    ("csv:string" "(csv:string rows)")
    ("cut" "(cut series :at false)")
    ("cycle" "(cycle series)")
    ("dec" "(dec name :by 1)")
    ("decimal:*" "(decimal:* decimal...)")
    ("decimal:+" "(decimal:+ decimal...)")
    ("decimal:-" "(decimal:- decimal more...)")
    ("decimal:/" "(decimal:/ decimal divisor :places false :rounding :half-even)")
    ("decimal:<" "(decimal:< decimal more...)")
    ("decimal:<=" "(decimal:<= decimal more...)")
    ("decimal:>" "(decimal:> decimal more...)")
    ("decimal:>=" "(decimal:>= decimal more...)")
    ("decimal:decimal" "(decimal:decimal value)")
    ("decimal:float64" "(decimal:float64 decimal)")
    ("decimal:int" "(decimal:int decimal)")
    ("decimal:round" "(decimal:round decimal :places 0 :rounding :half-even)")
    ("decimal:string" "(decimal:string decimal :places 0)")
    ("decimals" "(decimals number count)")
    ("declare" "(declare (name... type)... :inline false :debug true)" "(declare (name... type)... :result type :inline false :debug true)")
    ("decode" "(decode bytes)")
    ("defer" "(defer form more...)")
    ("deflate:compress" "(deflate:compress data :level 6)")
    ("deflate:decompress" "(deflate:decompress data)")
    ("deflate:stream" "(deflate:stream chunks)")
    ("difference" "(difference set more...)")
    ("digit?" "(digit? string)")
    ("distinct" "(distinct series)")
    ("div" "(div number divisor)")
    ("down-case" "(down-case string)")
    ("drop" "(drop series count)")
    ("drop-until" "(drop-until function series)")
    ("drop-while" "(drop-while function series)")
    ("empty?" "(empty? collection)")
    ("encode" "(encode string)")
    ("ends-with?" "(ends-with? series part)")
    ("error" "(error message :kind :error :data {})")
    ("even?" "(even? integer)")
    ("every?" "(every? function series)")
    ("expand" "(expand form)")
    ("expand-all" "(expand-all form)")
    ("export" "(export name...)")
    ("false?" "(false? value)")
    ("file:append" "(file:append data path)")
    ("file:byte" "(file:byte path position)")
    ("file:chunks" "(file:chunks path)")
    ("file:copy" "(file:copy path new-path)")
    ("file:directory?" "(file:directory? path)")
    ("file:extension" "(file:extension path)")
    ("file:granted?" "(file:granted? path :write false)")
    ("file:info" "(file:info path)")
    ("file:join" "(file:join path more...)")
    ("file:lines" "(file:lines path)")
    ("file:list" "(file:list path)")
    ("file:make-directory" "(file:make-directory path)")
    ("file:matches?" "(file:matches? path pattern)")
    ("file:name" "(file:name path)")
    ("file:normalize" "(file:normalize path)")
    ("file:parent" "(file:parent path)")
    ("file:read" "(file:read buffer path position)")
    ("file:relative" "(file:relative path base)")
    ("file:remove" "(file:remove path)")
    ("file:rename" "(file:rename path new-path)")
    ("file:replace" "(file:replace data path)")
    ("file:resize" "(file:resize path size)")
    ("file:size" "(file:size path)")
    ("file:stem" "(file:stem path)")
    ("file:temporary-directory" "(file:temporary-directory)")
    ("file:temporary-file" "(file:temporary-file)")
    ("file:walk" "(file:walk path :into (always true))")
    ("file:write" "(file:write data path position)")
    ("fill" "(fill type n :with 0)")
    ("filter" "(filter function series)")
    ("find" "(find function series)")
    ("first" "(first list)")
    ("flatten" "(flatten series)")
    ("flet" "(flet ((name (parameter...) form more...)...) form more...)")
    ("float32" "(float32 number)")
    ("float64" "(float64 number)")
    ("float?" "(float? value)")
    ("floor" "(floor number)")
    ("fn" "(fn name (parameter...) form more...)" "(fn (parameter...) form more...)" "(fn name)")
    ("fn?" "(fn? value)")
    ("fold-case" "(fold-case string)")
    ("for" "(for (target series) form more...)")
    ("format" "(format template value...)")
    ("gcd" "(gcd integer...)")
    ("gensym" "(gensym :prefix 'g)")
    ("get" "(get holder key more...)")
    ("get-each" "(get-each holder key...)")
    ("graphemes" "(graphemes string)")
    ("group-types" "(group-types group)")
    ("gzip:compress" "(gzip:compress data :level 6)")
    ("gzip:decompress" "(gzip:decompress data)")
    ("gzip:stream" "(gzip:stream chunks)")
    ("has-key?" "(has-key? holder key more...)")
    ("has?" "(has? collection value)")
    ("hash:adler32" "(hash:adler32 data)")
    ("hash:blake2b" "(hash:blake2b data)")
    ("hash:blake2s" "(hash:blake2s data)")
    ("hash:blake3" "(hash:blake3 data)")
    ("hash:crc32" "(hash:crc32 data)")
    ("hash:md5" "(hash:md5 data)")
    ("hash:sha1" "(hash:sha1 data)")
    ("hash:sha224" "(hash:sha224 data)")
    ("hash:sha256" "(hash:sha256 data)")
    ("hash:sha3-224" "(hash:sha3-224 data)")
    ("hash:sha3-256" "(hash:sha3-256 data)")
    ("hash:sha3-384" "(hash:sha3-384 data)")
    ("hash:sha3-512" "(hash:sha3-512 data)")
    ("hash:sha384" "(hash:sha384 data)")
    ("hash:sha512" "(hash:sha512 data)")
    ("hash:sha512-224" "(hash:sha512-224 data)")
    ("hash:sha512-256" "(hash:sha512-256 data)")
    ("hash:xxh128" "(hash:xxh128 data)")
    ("hash:xxh3" "(hash:xxh3 data)")
    ("hash:xxh32" "(hash:xxh32 data)")
    ("hash:xxh64" "(hash:xxh64 data)")
    ("hex:decode" "(hex:decode text)")
    ("hex:encode" "(hex:encode data)")
    ("http:lines" "(http:lines response)")
    ("http:request" "(http:request url :method \"GET\" :headers {} :body () :timeout 30)")
    ("http:serve" "(http:serve listener handler)")
    ("http:text" "(http:text response)")
    ("identity" "(identity value)")
    ("if" "(if test value [test value]... else)")
    ("in-module" "(in-module name)" "(in-module path)" "(in-module)")
    ("inc" "(inc name :by 1)")
    ("int" "(int number)")
    ("int16" "(int16 integer)")
    ("int32" "(int32 integer)")
    ("int64" "(int64 integer)")
    ("int8" "(int8 integer)")
    ("int?" "(int? value)")
    ("interleave" "(interleave series more...)")
    ("intersection" "(intersection set more...)")
    ("is" "(is value)")
    ("isqrt" "(isqrt integer)")
    ("join" "(join series :separator \"\")")
    ("json:parse" "(json:parse text)")
    ("json:stream" "(json:stream chunks :at false)")
    ("json:string" "(json:string value :indent 0)")
    ("keys" "(keys holder)")
    ("keyword" "(keyword name)")
    ("keyword?" "(keyword? value)")
    ("lcm" "(lcm integer...)")
    ("length" "(length collection)")
    ("lerp" "(lerp from to fraction)")
    ("let" "(let ((target value)...) form more...)")
    ("list" "(list value...)")
    ("list?" "(list? value)")
    ("listed" "(listed value)")
    ("lowercase?" "(lowercase? string)")
    ("macro" "(macro name (parameter...) form more...)")
    ("map" "(map function series)")
    ("math:acos" "(math:acos number)")
    ("math:acosh" "(math:acosh number)")
    ("math:asin" "(math:asin number)")
    ("math:asinh" "(math:asinh number)")
    ("math:atan" "(math:atan y :x 1)")
    ("math:atanh" "(math:atanh number)")
    ("math:cos" "(math:cos angle)")
    ("math:cosh" "(math:cosh number)")
    ("math:exp" "(math:exp power)")
    ("math:fma" "(math:fma number multiplier addend)")
    ("math:hypot" "(math:hypot number more...)")
    ("math:log" "(math:log number :base 2.718281828459045)")
    ("math:sin" "(math:sin angle)")
    ("math:sinh" "(math:sinh number)")
    ("math:tan" "(math:tan angle)")
    ("math:tanh" "(math:tanh number)")
    ("max" "(max value more...)")
    ("method" "(method name (parameter...) form more...)")
    ("min" "(min value more...)")
    ("minus?" "(minus? number)")
    ("mismatch" "(mismatch a b)")
    ("mod" "(mod number divisor)")
    ("net:accept" "(net:accept listener)")
    ("net:close" "(net:close handle)")
    ("net:connect" "(net:connect host port)")
    ("net:granted?" "(net:granted? host port)")
    ("net:lines" "(net:lines socket)")
    ("net:listen" "(net:listen host port)")
    ("net:local" "(net:local handle)")
    ("net:lookup" "(net:lookup host)")
    ("net:peer" "(net:peer socket)")
    ("net:read" "(net:read socket count)")
    ("net:receive" "(net:receive udp count)")
    ("net:send" "(net:send udp data host port)")
    ("net:tls" "(net:tls socket)")
    ("net:udp" "(net:udp host port)")
    ("net:write" "(net:write socket data)")
    ("next" "(next stream)")
    ("normalize" "(normalize string :form :nfc)")
    ("not" "(not value)")
    ("nth" "(nth sequence index)")
    ("number" "(number string)")
    ("number?" "(number? value)")
    ("odd?" "(odd? integer)")
    ("once" "(once function)")
    ("once-only" "(once-only (name...) form more...)")
    ("only" "(only mapping key...)")
    ("or" "(or form form more...)")
    ("os:arguments" "(os:arguments)")
    ("os:exit" "(os:exit status)")
    ("os:input-bytes" "(os:input-bytes)")
    ("os:input-lines" "(os:input-lines)")
    ("os:monotonic" "(os:monotonic)")
    ("os:print-error" "(os:print-error value :end \"\\n\")")
    ("os:terminal-width" "(os:terminal-width stream)")
    ("os:terminal?" "(os:terminal? stream)")
    ("os:time" "(os:time)")
    ("os:urandom" "(os:urandom count)")
    ("pad" "(pad value :start 0 :end 0 :with \" \")")
    ("pairs" "(pairs holder)")
    ("partial" "(partial function argument...)")
    ("partition" "(partition series count :even false)")
    ("plist?" "(plist? value)")
    ("plus?" "(plus? number)")
    ("position" "(position function series)")
    ("pow" "(pow base power)")
    ("print" "(print value :end \"\\n\")")
    ("process:granted?" "(process:granted?)")
    ("process:kill" "(process:kill process)")
    ("process:lines" "(process:lines process)")
    ("process:run" "(process:run command :input false :directory false :environment false)")
    ("process:start" "(process:start command :input false :directory false :environment false)")
    ("process:wait" "(process:wait process)")
    ("process:write" "(process:write process data)")
    ("produce" "(produce form)")
    ("property:check" "(property:check make check :runs 100 :seed seed)")
    ("put" "(put holder key more... value)")
    ("put-nth" "(put-nth sequence index value)")
    ("quote" "(quote form)")
    ("random:boolean" "(random:boolean rng)")
    ("random:bounded" "(random:bounded rng bound)")
    ("random:exponential" "(random:exponential rng :mean 1.0)")
    ("random:float32" "(random:float32 rng)")
    ("random:float64" "(random:float64 rng)")
    ("random:int16" "(random:int16 rng)")
    ("random:int32" "(random:int32 rng)")
    ("random:int64" "(random:int64 rng)")
    ("random:int8" "(random:int8 rng)")
    ("random:jump" "(random:jump rng)")
    ("random:long-jump" "(random:long-jump rng)")
    ("random:normal" "(random:normal rng :mean 0.0 :deviation 1.0)")
    ("random:nth" "(random:nth rng sequence)")
    ("random:range" "(random:range rng first last)")
    ("random:rng" "(random:rng :seed seed)")
    ("random:shuffle" "(random:shuffle rng sequence)")
    ("random:uint16" "(random:uint16 rng)")
    ("random:uint32" "(random:uint32 rng)")
    ("random:uint64" "(random:uint64 rng)")
    ("random:uint8" "(random:uint8 rng)")
    ("random:weighted" "(random:weighted rng weights)")
    ("range" "(range first last :by 1)")
    ("record" "(record name field...)" "(record (name :maker maker) field...)")
    ("reduce" "(reduce function series start)")
    ("regex:escape" "(regex:escape text)")
    ("regex:find" "(regex:find text pattern)")
    ("regex:find-all" "(regex:find-all text pattern)")
    ("regex:replace" "(regex:replace text pattern new)")
    ("regex:split" "(regex:split text pattern)")
    ("rem" "(rem number divisor)")
    ("remove" "(remove function series)")
    ("repeat" "(repeat value)")
    ("replace" "(replace series part new)")
    ("require" "(require path)" "(require path :as name)")
    ("rest" "(rest list)")
    ("return" "(return name value)")
    ("reverse" "(reverse collection)")
    ("round" "(round number)")
    ("search" "(search series part)")
    ("sentences" "(sentences string)")
    ("separate" "(separate function series)")
    ("set" "(set name value [name value]...)")
    ("set-of" "(set-of member...)")
    ("set?" "(set? value)")
    ("shadow" "(shadow (name...) :as name)")
    ("sign" "(sign number)")
    ("sleep" "(sleep seconds)")
    ("slice" "(slice series :from 0 :to false)")
    ("sort" "(sort series :by 'identity :reverse false)")
    ("split" "(split string :separator \" \")")
    ("sqrt" "(sqrt number)")
    ("starts-with?" "(starts-with? series part)")
    ("stats:deviation" "(stats:deviation series :sample true)")
    ("stats:mean" "(stats:mean series)")
    ("stats:median" "(stats:median series)")
    ("stats:percentile" "(stats:percentile series percent)")
    ("stats:variance" "(stats:variance series :sample true)")
    ("stream" "(stream source)")
    ("stream?" "(stream? value)")
    ("string" "(string value...)")
    ("string?" "(string? value)")
    ("subset?" "(subset? set other)")
    ("symbol" "(symbol name)")
    ("symbol?" "(symbol? value)")
    ("table" "(table [key value]...)")
    ("table?" "(table? value)")
    ("take" "(take series count)")
    ("take-until" "(take-until function series)")
    ("take-while" "(take-while function series)")
    ("test" "(test name form more...)")
    ("time" "(time form)")
    ("time:add" "(time:add value :years 0 :months 0 :weeks 0 :days 0 :hours 0 :minutes 0 :seconds 0 :ns 0 :zone (local-zone))")
    ("time:between" "(time:between from to :unit :ns :zone (local-zone))")
    ("time:civil" "(time:civil :year () :month () :day () :hour () :minute () :second () :ns ())")
    ("time:civil-of" "(time:civil-of instant :zone (local-zone))")
    ("time:days-in-month" "(time:days-in-month year month)")
    ("time:instant" "(time:instant ns)")
    ("time:instant-of" "(time:instant-of civil :zone (local-zone))")
    ("time:local-zone" "(time:local-zone)")
    ("time:now" "(time:now)")
    ("time:parse" "(time:parse text)")
    ("time:string" "(time:string value :zone (local-zone))")
    ("time:weekday" "(time:weekday civil)")
    ("title-case" "(title-case string)")
    ("toml:parse" "(toml:parse text)")
    ("toml:string" "(toml:string table)")
    ("trim" "(trim string :of false :start true :end true)")
    ("true?" "(true? value)")
    ("try" "(try form handler)")
    ("type" "(type value)")
    ("type-group" "(type-group name type...)")
    ("type-group?" "(type-group? name)")
    ("type-groups" "(type-groups type)")
    ("type?" "(type? value type)")
    ("typecase" "(typecase key clause more...)")
    ("uint16" "(uint16 integer)")
    ("uint32" "(uint32 integer)")
    ("uint64" "(uint64 integer)")
    ("uint8" "(uint8 integer)")
    ("union" "(union set more...)")
    ("until" "(until test form more...)")
    ("up-case" "(up-case string)")
    ("uppercase?" "(uppercase? string)")
    ("url:decode" "(url:decode text)")
    ("url:encode" "(url:encode text)")
    ("url:parse" "(url:parse text)")
    ("url:query" "(url:query mapping)")
    ("url:resolve" "(url:resolve base relative)")
    ("values" "(values holder)")
    ("vector" "(vector type element...)")
    ("vector-type" "(vector-type vector)")
    ("vector?" "(vector? value)")
    ("websocket:connect" "(websocket:connect url)")
    ("websocket:receive" "(websocket:receive handle)")
    ("websocket:send" "(websocket:send handle data)")
    ("while" "(while test form more...)")
    ("whitespace?" "(whitespace? string)")
    ("with" "(with mapping more...)")
    ("with-gensyms" "(with-gensyms (name...) form more...)")
    ("without" "(without mapping key...)")
    ("words" "(words string)")
    ("yaml:parse" "(yaml:parse text)")
    ("yaml:stream" "(yaml:stream chunks)")
    ("yaml:string" "(yaml:string value)")
    ("zero?" "(zero? number)")
    ("zip" "(zip series more...)")
    ("zlib:compress" "(zlib:compress data :level 6)")
    ("zlib:decompress" "(zlib:decompress data)")
    ("zlib:stream" "(zlib:stream chunks)")
    ("zstd:compress" "(zstd:compress data)")
    ("zstd:decompress" "(zstd:decompress data)")
    ("zstd:stream" "(zstd:stream chunks)")
    ("~=" "(~= x y :rel 0.000001 :abs 0.000001)"))
  "Signatures of core's operators by name, as the Core Reference writes them.
The ashly names check keeps them current.")

;;;; Syntax

(defvar ashly-mode-syntax-table
  (let ((table (make-syntax-table lisp-data-mode-syntax-table)))
    (modify-syntax-entry ?\[ "(]  " table)
    (modify-syntax-entry ?\] ")[  " table)
    (modify-syntax-entry ?\{ "(}  " table)
    (modify-syntax-entry ?\} "){  " table)
    (modify-syntax-entry ?# "_   " table)
    (modify-syntax-entry ?| "_   " table)
    (modify-syntax-entry ?. "_   " table)
    table)
  "Syntax table of `ashly-mode' and the REPL.")

(defconst ashly--name "[^][(){}\"'`,; \t\n]+"
  "A regular expression matching a name's characters.")

(defconst ashly--number
  (rx symbol-start
      (or (seq (? (any "-+"))
               (or (+ (any "0-9")) (seq (** 1 3 (any "0-9")) (+ "_" (= 3 (any "0-9")))))
               (? "." (+ (any "0-9")) (? "f")))
          (seq "0x" (or (+ (any "0-9a-fA-F"))
                        (seq (** 1 2 (any "0-9a-fA-F")) (+ "_" (= 2 (any "0-9a-fA-F"))))
                        (seq (** 1 4 (any "0-9a-fA-F")) (+ "_" (= 4 (any "0-9a-fA-F"))))))
          (seq "0b" (or (+ (any "01"))
                        (seq (** 1 4 (any "01")) (+ "_" (= 4 (any "01"))))
                        (seq (** 1 8 (any "01")) (+ "_" (= 8 (any "01")))))))
      symbol-end)
  "A regular expression matching a number as the reader reads one.")

(defconst ashly--module-prefix "\\([^][(){}\"'`,; \t\n:#]+:\\)"
  "A regular expression matching a module's name and its colon, in group 1.")

(defconst ashly--shadow-form
  (concat "(shadow\\_>[ \t\n]+([^()]*)[ \t\n]+:as[ \t\n]+\\(" ashly--name "\\)")
  "A regular expression matching a `shadow' form, its `:as' name in group 1.")

(defconst ashly--definition
  (concat "\\(?:\\(?:\\(?3:fn\\)\\|macro\\|method\\|record\\|test\\)[ \t\n]+\\(?1:" ashly--name "\\)"
          "\\|record[ \t\n]+([ \t\n]*\\(?2:" ashly--name "\\)"
          "\\(?:[ \t\n]+:maker[ \t\n]+\\(?1:" ashly--name "\\)\\)?[ \t\n]*)\\)")
  "A regular expression matching a definition after its parenthesis and prefix.
The name of the operator it defines is in group 1, or in group 2 for a
record whose name is written in a list without a maker.  Group 3 holds
`fn', whose name alone is a reference rather than a definition.")

(defun ashly--closes-after-p (position)
  "Whether the list around POSITION ends after it, past blanks and comments."
  (save-excursion
    (goto-char position)
    (forward-comment (buffer-size))
    (eq (char-after) ?\))))

(defconst ashly--core-macro-call
  (concat "(" ashly--module-prefix "?\\(" (regexp-opt ashly-core-macros) "\\)\\_>")
  "A regular expression matching a call of core's macro, any prefix in group 1.")

(defconst ashly--core-function-call
  (concat "(" ashly--module-prefix "?\\(" (regexp-opt ashly-core-functions) "\\)\\_>")
  "A regular expression matching a call of core's function, any prefix in group 1.")

(defvar-local ashly--own-names nil
  "The names the buffer's `fn', `macro', `method' and `record' forms define.")

(defvar-local ashly--flet-scopes nil
  "Each `flet' in the buffer as its start, its end and the names it binds.")

(defvar-local ashly--core-prefix nil
  "The name the buffer's `shadow' gives core, with its colon, or nil.")

(defvar-local ashly--own-names-tick nil
  "The `buffer-chars-modified-tick' at which `ashly--own-names' was found.")

(defun ashly--own-names ()
  "The names the buffer defines, which its plain names mean in place of core's."
  (unless (eql ashly--own-names-tick (buffer-chars-modified-tick))
    (let ((names nil) (scopes nil) (prefix nil))
      (save-excursion
        (save-match-data
          (goto-char (point-min))
          (while (and (not prefix) (re-search-forward ashly--shadow-form nil t))
            (unless (save-excursion (nth 8 (syntax-ppss (match-beginning 0))))
              (setq prefix (concat (match-string-no-properties 1) ":"))))
          (let ((head (concat "(" (and prefix (concat "\\(?:" (regexp-quote prefix) "\\)?")))))
            (goto-char (point-min))
            (while (re-search-forward (concat head ashly--definition) nil t)
              (unless (or (save-excursion (nth 8 (syntax-ppss (match-beginning 0))))
                          (and (match-beginning 3) (ashly--closes-after-p (match-end 1))))
                (push (or (match-string-no-properties 1) (match-string-no-properties 2)) names)))
            (goto-char (point-min))
            (while (re-search-forward (concat head "flet\\_>") nil t)
              (let ((open (match-beginning 0)))
                (unless (save-excursion (nth 8 (syntax-ppss open)))
                  (let ((bound (ashly--flet-names open))
                        (close (or (ignore-errors (scan-sexps open 1)) (point-max))))
                    (when bound
                      (push (list open close bound) scopes)))))))))
      (setq names (sort (delete-dups names) #'string<))
      (when (and ashly--own-names-tick
                 (not (and (equal names ashly--own-names)
                           (equal prefix ashly--core-prefix)
                           (equal (mapcar #'caddr scopes) (mapcar #'caddr ashly--flet-scopes)))))
        (run-at-time 0 nil #'ashly--refontify (current-buffer)))
      (setq ashly--own-names names
            ashly--flet-scopes scopes
            ashly--core-prefix prefix
            ashly--own-names-tick (buffer-chars-modified-tick))))
  ashly--own-names)

(defun ashly--core-prefix ()
  "The name the buffer's `shadow' gives core, with its colon, or nil."
  (ashly--own-names)
  ashly--core-prefix)

(defun ashly--refontify (buffer)
  "Highlight BUFFER again, its own names having changed."
  (when (buffer-live-p buffer)
    (with-current-buffer buffer
      (font-lock-flush))))

(defun ashly--flet-names (open)
  "The names the `flet' form at OPEN binds."
  (condition-case nil
      (save-excursion
        (goto-char open)
        (down-list)
        (forward-sexp)
        (skip-chars-forward " \t\n")
        (when (eq (char-after) ?\()
          (let ((end (1- (scan-sexps (point) 1))) (names nil))
            (down-list)
            (while (progn (forward-comment (buffer-size)) (< (point) end))
              (when (eq (char-after) ?\()
                (save-excursion
                  (down-list)
                  (when (looking-at ashly--name)
                    (push (match-string-no-properties 0) names))))
              (forward-sexp))
            names)))
    (scan-error nil)))

(defun ashly--flet-binds-p (name position)
  "Whether a `flet' around POSITION binds NAME."
  (seq-some (lambda (scope)
              (and (< (car scope) position (cadr scope)) (member name (caddr scope))))
            ashly--flet-scopes))

(defun ashly--match-core-call (regexp limit)
  "Find the next call before LIMIT that REGEXP matches and that reaches core.
A name after the buffer's `shadow' prefix always does, and one after another
module's never does.  A plain one does unless the buffer defines it or a
`flet' around the call binds it."
  (let ((own (ashly--own-names)) (found nil))
    (while (and (not found) (re-search-forward regexp limit t))
      (setq found (and (ashly--evaluated-p (match-beginning 0))
                       (if (match-beginning 1)
                           (equal (match-string 1) (ashly--core-prefix))
                         (not (or (member (match-string 2) own)
                                  (ashly--flet-binds-p (match-string 2) (match-beginning 0))))))))
    found))

(defun ashly--match-core-macro (limit)
  "Find the next call of core's macro before LIMIT."
  (ashly--match-core-call ashly--core-macro-call limit))

(defun ashly--match-core-function (limit)
  "Find the next call of core's function before LIMIT."
  (ashly--match-core-call ashly--core-function-call limit))

(defun ashly--elements (open limit &optional most)
  "The start and end of each element of the list at OPEN before LIMIT.
With MOST, at most that many."
  (save-excursion
    (goto-char (1+ open))
    (let ((elements nil))
      (while (progn (forward-comment (buffer-size))
                    (and (< (point) limit)
                         (not (eobp))
                         (not (memq (char-after) '(?\) ?\] ?\})))
                         (or (null most) (< (length elements) most))))
        (let ((start (point)))
          (forward-sexp)
          (push (cons start (point)) elements)))
      (nreverse elements))))

(defun ashly--index (elements position)
  "The index of the element of ELEMENTS holding POSITION, nil past them."
  (seq-position elements position (lambda (element position)
                                    (and (<= (car element) position) (< position (cdr element))))))

(defun ashly--keyword-before-p (elements index &optional keyword)
  "Whether the element of ELEMENTS before INDEX is a keyword, alone or typed.
With KEYWORD, whether it is that one."
  (let ((before (and index (> index 0) (nth (1- index) elements))))
    (and before
         (let ((text (buffer-substring-no-properties (car before) (cdr before))))
           (if keyword (equal text keyword) (ashly--keyword-of text))))))

(defun ashly--keyword-of (text)
  "The keyword a parameter written as TEXT names, alone or typed in a group
of it, a lone colon and a type, or nil."
  (and (string-match "\\`(?\\(:[^ \t\n()]+\\)\\(?:\\'\\|[ \t\n]+:[ \t\n]\\)" text)
       (match-string 1 text)))

(defun ashly--after-core-prefix (name)
  "NAME after the buffer's `shadow' prefix, or nil when it has none."
  (let ((prefix (ashly--core-prefix)))
    (and prefix (string-prefix-p prefix name) (substring name (length prefix)))))

(defun ashly--form-name (head open)
  "HEAD as the special form it names in the list at OPEN, else nil.
After the buffer's `shadow' prefix it always names one, and plainly unless
the file defines it or an `flet' around OPEN binds it."
  (cond ((ashly--after-core-prefix head))
        ((or (member head (ashly--own-names)) (ashly--flet-binds-p head open)) nil)
        (t head)))

(defun ashly--child-context (context open child)
  "The context of the form at CHILD in the list at OPEN, whose own is CONTEXT."
  (let ((bracket (/= (char-after open) ?\()))
    (pcase context
      ('data 'data)
      (`(template ,depth . ,inner) (ashly--template depth (ashly--child-context inner open child)))
      ('code
       (if bracket
           (if (eq (char-before open) ?#) 'data 'code)
         (let* ((elements (ashly--elements open (1+ child) 4))
                (index (ashly--index elements child))
                (head (car elements))
                (name (and head (ashly--form-name (buffer-substring-no-properties (car head) (cdr head))
                                                  open))))
           (pcase name
             ("quote" (if (eql index 0) 'code 'data))
             ("backquote" (if (eql index 0) 'code '(template 1 . code)))
             ("let" (if (eql index 1) 'bindings 'code))
             ("for" (if (eql index 1) 'binding 'code))
             ("flet" (if (eql index 1) 'functions 'code))
             ("fn" (let ((params (if (and (nth 1 elements) (eq (char-after (car (nth 1 elements))) ?\()) 1 2)))
                     (cond ((eql index params) 'params) ((eql index 1) 'data) (t 'code))))
             ((or "macro" "method") (cond ((eql index 2) 'params) ((eql index 1) 'data) (t 'code)))
             ((or "case" "typecase") (if (memql index '(0 1)) 'code 'clause))
             ("record" (cond ((eql index 0) 'code) ((eql index 1) 'data) (t 'field)))
             ((or "type-group" "shadow" "declare") (if (eql index 0) 'code 'data))
             ((or "with-gensyms" "once-only" "const" "block" "return") (if (eql index 1) 'data 'code))
             (_ 'code)))))
      ('bindings 'binding)
      ('functions 'function)
      ((or 'binding 'clause 'function)
       (let ((index (ashly--index (ashly--elements open (1+ child) 3) child)))
         (pcase context
           ('binding (if (eql index 0) 'params 'code))
           ('clause (if (eql index 0) 'data 'code))
           (_ (pcase index (0 'data) (1 'params) (_ 'code))))))
      ('params
       (let ((elements (ashly--elements open (1+ child))))
         (if (and (not bracket) (ashly--keyword-before-p elements (ashly--index elements child)))
             'code
           'params)))
      ('field
       (let ((elements (ashly--elements open (1+ child))))
         (if (ashly--keyword-before-p elements (ashly--index elements child) ":default") 'code 'data)))
      (_ 'code))))

(defun ashly--template (depth context)
  "CONTEXT inside DEPTH more backquotes, as `(template N . inner)'."
  (pcase context
    ((guard (zerop depth)) context)
    (`(template ,more . ,inner) `(template ,(+ depth more) . ,inner))
    (_ `(template ,depth . ,context))))

(defun ashly--inner (context)
  "CONTEXT without the backquotes around it."
  (if (eq (car-safe context) 'template) (cddr context) context))

(defun ashly--prefix (context prefix)
  "CONTEXT after PREFIX, a quote, backquote or comma.
A backquote's template is the code it builds, a quote inside one is data,
and a comma takes a backquote away, what it unquotes being code."
  (let ((depth (if (eq (car-safe context) 'template) (cadr context) 0)))
    (cond ((eq context 'data) 'data)
          ((eq prefix ?') (ashly--template depth 'data))
          ((eq prefix ?`) (ashly--template (1+ depth) (if (eq (ashly--inner context) 'data) 'data 'code)))
          ((zerop depth) context)
          (t (ashly--template (1- depth) 'code)))))

(defun ashly--prefixed (context position)
  "CONTEXT as the quotes, backquotes and commas before POSITION change it."
  (let ((prefixes nil) (at position))
    (while (pcase (char-before at)
             ((or ?' ?` ?,) (push (char-before at) prefixes) (setq at (1- at)))
             (?@ (when (eq (char-before (1- at)) ?,) (push ?, prefixes) (setq at (- at 2))))))
    (seq-reduce #'ashly--prefix prefixes context)))

(defvar-local ashly--contexts nil
  "The context of each list `ashly--context' has asked about, by its start.")

(defvar-local ashly--contexts-tick nil
  "The `buffer-chars-modified-tick' at which `ashly--contexts' holds.")

(defun ashly--list-context (open)
  "The context of the list at OPEN, kept until the buffer changes."
  (unless (eql ashly--contexts-tick (buffer-chars-modified-tick))
    (setq ashly--contexts (make-hash-table)
          ashly--contexts-tick (buffer-chars-modified-tick)))
  (or (gethash open ashly--contexts)
      (puthash open (ashly--form-context open) ashly--contexts)))

(defun ashly--form-context (position)
  "The context of the form at POSITION, found from the list around it."
  (let ((parent (nth 1 (save-excursion (syntax-ppss position)))))
    (ashly--prefixed (if parent
                         (ashly--child-context (ashly--list-context parent) parent position)
                       'code)
                     position)))

(defun ashly--context (position)
  "Where the form at POSITION stands: `code' where it is evaluated, `data'
where it is quoted, a `case' value or a definition's name, and otherwise
the part of a binding it is: `params', `binding', `bindings', `function',
`functions', `clause' or `field'.  Inside a backquote it is `(template N
. inner)', N backquotes deep and standing as inner in the code it builds."
  (save-excursion
    (save-match-data
      (condition-case nil
          (if (eq (char-after position) ?\()
              (ashly--list-context position)
            (ashly--form-context position))
        (scan-error 'code)))))

(defun ashly--evaluated-p (position)
  "Whether the form at POSITION is evaluated."
  (eq (ashly--inner (ashly--context position)) 'code))

(defconst ashly--definition-form
  (concat "(" ashly--module-prefix "?\\(fn\\|macro\\|method\\|test\\)\\_>[ \t\n]+\\(" ashly--name "\\)")
  "A regular expression matching a function's definition and its name.")

(defconst ashly--constant-form
  (concat "(" ashly--module-prefix "?\\(const\\)\\_>[ \t\n]+\\(" ashly--name "\\)")
  "A regular expression matching a constant's definition and its name.")

(defconst ashly--type-form
  (concat "(" ashly--module-prefix "?\\(record\\|type-group\\)\\_>[ \t\n]+\\(" ashly--name "\\)")
  "A regular expression matching a type's definition and its name.")

(defconst ashly--record-form
  (concat "(" ashly--module-prefix "?\\(record\\)\\_>[ \t\n]+([ \t\n]*\\(" ashly--name "\\)"
          "\\(?:[ \t\n]+:maker[ \t\n]+\\(" ashly--name "\\)\\)?")
  "A regular expression matching a record's name written in a list and its maker.")

(defconst ashly--special-form
  (concat "(" ashly--module-prefix "?\\(" (regexp-opt (append ashly-special-forms ashly-defining-forms)) "\\)\\_>")
  "A regular expression matching a special or defining form, any prefix in group 1.")

(defconst ashly--core-constant
  (concat "\\_<" ashly--module-prefix "?\\(" (regexp-opt ashly-core-constants) "\\)\\_>")
  "A regular expression matching a core constant's name, any prefix in group 1.")

(defun ashly--match-definition-form (limit)
  "Find the next evaluated function definition before LIMIT.
A name alone after `fn' is a reference to a function, not a definition."
  (let ((found nil))
    (while (and (not found) (ashly--match-core-call ashly--definition-form limit))
      (setq found (not (and (equal (match-string 2) "fn") (ashly--closes-after-p (match-end 3))))))
    found))

(defun ashly--match-constant-form (limit)
  "Find the next evaluated constant definition before LIMIT."
  (ashly--match-core-call ashly--constant-form limit))

(defun ashly--match-type-form (limit)
  "Find the next evaluated type definition before LIMIT."
  (ashly--match-core-call ashly--type-form limit))

(defun ashly--match-record-form (limit)
  "Find the next evaluated record whose name is written in a list before LIMIT."
  (ashly--match-core-call ashly--record-form limit))

(defun ashly--match-special-form (limit)
  "Find the next evaluated special or defining form before LIMIT."
  (ashly--match-core-call ashly--special-form limit))

(defun ashly--match-core-constant (limit)
  "Find the next core constant read as a value before LIMIT.
It is written plainly or after the buffer's `shadow' prefix."
  (let ((found nil))
    (while (and (not found) (re-search-forward ashly--core-constant limit t))
      (setq found (and (or (not (match-beginning 1)) (equal (match-string 1) (ashly--core-prefix)))
                       (ashly--evaluated-p (match-beginning 0)))))
    found))

(defalias 'ashly--syntax-propertize
  (syntax-propertize-rules ("\\`\\(#\\)!" (1 "<")) ("\\(#\\)[\"'{]" (1 "'")))
  "Give a first line's `#!' a comment's start, as the reader skips the line,
and the `#' of a raw string, of `#'name' or of a set's `#{' a prefix's syntax,
so it and what follows it are one expression.")

(defconst ashly-font-lock-keywords
  `(("\\(#\\)\"" (1 'font-lock-string-face))
    (ashly--match-definition-form (2 'font-lock-keyword-face) (3 'ashly-definition-face))
    (ashly--match-constant-form (2 'font-lock-keyword-face) (3 'font-lock-constant-face))
    (ashly--match-type-form (2 'font-lock-keyword-face) (3 'font-lock-type-face))
    (ashly--match-record-form (2 'font-lock-keyword-face) (3 'font-lock-type-face) (4 'ashly-definition-face nil t))
    (ashly--match-special-form (2 'font-lock-keyword-face))
    (ashly--match-core-macro (2 'font-lock-keyword-face))
    (ashly--match-core-function (2 'ashly-core-function-face))
    (ashly--match-core-constant (2 'font-lock-constant-face))
    (,(regexp-opt '("true" "false") 'symbols) (0 'font-lock-constant-face))
    ("\\_<:[^][(){}\"'`,; \t\n]+" (0 'font-lock-builtin-face))
    (,(concat "\\_<" ashly--module-prefix "[^][(){}\"'`,; \t\n]") (1 'ashly-module-face))
    (,ashly--number (0 'font-lock-number-face))
    ("[^ \t\n(]\\(\\.\\.\\.\\)\\_>" (1 'font-lock-keyword-face)))
  "Highlighting of `ashly-mode'.")

(with-eval-after-load 'highlight-numbers
  (puthash 'ashly-mode ashly--number highlight-numbers-modelist))

;;;; Indentation

(defconst ashly-indent-specs
  '(("fn" . defun) ("macro" . defun) ("method" . defun) ("test" . defun)
    ("record" . 1) ("type-group" . 1) ("let" . 1) ("flet" . 1) ("for" . 1) ("while" . 1)
    ("until" . 1) ("block" . 1) ("case" . 1) ("typecase" . 1) ("with-gensyms" . 1) ("once-only" . 1)
    ("begin" . 0) ("defer" . 0))
  "How forms indent: `defun' as a definition, N to indent N arguments specially.")

(defun ashly--bindings-p (open)
  "Whether the list opening at OPEN holds only bindings of local functions.
Each is a list of a name and a parameter list, as `flet' takes them and
`ashly fmt' lays them out."
  (save-excursion
    (goto-char (1+ open))
    (condition-case nil
        (catch 'done
          (while t
            (forward-comment (buffer-size))
            (cond ((memq (char-after) '(?\) nil)) (throw 'done t))
                  ((not (and (eq (char-after) ?\()
                             (save-excursion
                               (forward-char 1)
                               (forward-comment (buffer-size))
                               (and (looking-at ashly--name)
                                    (progn (goto-char (match-end 0))
                                           (forward-comment (buffer-size))
                                           (eq (char-after) ?\())))))
                   (throw 'done nil))
                  (t (forward-sexp 1)))))
      (scan-error nil))))

(defun ashly--local-function-p (state)
  "Whether STATE is inside a local function an `flet' binds."
  (let* ((opens (reverse (nth 9 state)))
         (bindings (nth 1 opens))
         (form (nth 2 opens)))
    (and form
         (save-excursion
           (goto-char (1+ form))
           (and (looking-at ashly--name)
                (equal (or (ashly--after-core-prefix (match-string-no-properties 0)) (match-string 0)) "flet")
                (progn (forward-sexp 1)
                       (forward-comment (buffer-size))
                       (= (point) bindings))
                (ashly--bindings-p bindings))))))

(defun ashly-indent-line (&optional indent)
  "Indent the current line as ashly code, as `ashly fmt' lays it out.
A line holding only a comment indents as the code after it would,
however many semicolons begin it.  INDENT is the indentation the line
takes, computed when not given."
  (interactive)
  (let ((pos (- (point-max) (point)))
        (indent (progn (beginning-of-line)
                       (or indent (calculate-lisp-indent (lisp-ppss))))))
    (skip-chars-forward " \t")
    (when indent
      (indent-line-to (if (listp indent) (car indent) indent)))
    (when (> (- (point-max) pos) (point))
      (goto-char (- (point-max) pos)))))

(defun ashly-indent-region (start end)
  "Indent each line from START to END as `ashly-indent-line' does."
  (save-excursion
    (setq end (copy-marker end))
    (goto-char start)
    (beginning-of-line)
    (let ((state (lisp-indent-initial-state)))
      (let ((ppss (lisp-indent-state-ppss state)))
        (unless (or (and (bolp) (eolp)) (nth 3 ppss))
          (ashly-indent-line (calculate-lisp-indent ppss))))
      (let ((indent nil))
        (while (progn (setq indent (lisp-indent-calc-next state))
                      (< (point) end))
          (unless (or (and (bolp) (eolp)) (not indent))
            (ashly-indent-line indent)))))
    (move-marker end nil)))

(defun ashly-indent-function (indent-point state)
  "The `lisp-indent-function' of ashly, at INDENT-POINT with STATE.
Vectors and tables line up with their first element, an `flet' binding
indents as a definition, and `ashly-indent-specs' gives the rest.  A form
whose head is core's name after the buffer's `shadow' prefix indents as
core's form of that name."
  (let ((normal-indent (current-column))
        (open (nth 1 state)))
    (cond
     ((memq (char-after open) '(?\[ ?\{))
      (goto-char (1+ open))
      (skip-chars-forward " \t")
      (current-column))
     ((ashly--local-function-p state)
      (lisp-indent-defform state indent-point))
     (t
      (goto-char (1+ open))
      (parse-partial-sexp (point) calculate-lisp-indent-last-sexp 0 t)
      (if (and (nth 2 state) (not (looking-at "\\sw\\|\\s_")))
          (progn
            (unless (> (save-excursion (forward-line 1) (point)) calculate-lisp-indent-last-sexp)
              (goto-char calculate-lisp-indent-last-sexp)
              (beginning-of-line)
              (parse-partial-sexp (point) calculate-lisp-indent-last-sexp 0 t))
            (backward-prefix-chars)
            (current-column))
        (let* ((name (buffer-substring-no-properties (point) (progn (forward-sexp 1) (point))))
               (method (cdr (assoc (or (ashly--after-core-prefix name) name) ashly-indent-specs))))
          (cond ((eq method 'defun) (lisp-indent-defform state indent-point))
                ((integerp method) (lisp-indent-specform method state indent-point normal-indent)))))))))

;;;; Connections

(cl-defstruct (ashly--connection (:constructor ashly--make-connection) (:copier nil))
  root process buffer prompt inspector debugger trace profile replay levels windows reached dropped
  (pending (make-hash-table)) (marking (make-hash-table)) (arming (make-hash-table)) (unarmed (make-hash-table))
  (next 0) (module "user") (inbox "") (taken 0) pieces (short 8) busy (running 0))

(defvar ashly--connections nil
  "The connections to running ashly processes, one for each project root.")

(defvar-local ashly--repl-connection nil
  "The connection a REPL buffer belongs to.")

(defun ashly--root ()
  "The directory the buffer's ashly runs in.
It is the current project's root, else `default-directory'."
  (let ((project (project-current)))
    (file-name-as-directory (expand-file-name (if project (project-root project) default-directory)))))

(defun ashly--find-connection ()
  "The connection of the current REPL, or the one started at the buffer's root."
  (if (ashly--connection-p ashly--repl-connection)
      (car (memq ashly--repl-connection ashly--connections))
    (let ((root (ashly--root)))
      (seq-find (lambda (connection) (equal (ashly--connection-root connection) root)) ashly--connections))))

(defun ashly--live-connection ()
  "The connection the current buffer's commands go to, or an error."
  (or (ashly--find-connection)
      (user-error "No ashly runs for %s, start one with `ashly'" (abbreviate-file-name (ashly--root)))))

(defun ashly--start (root &optional buffer)
  "Start ashly for ROOT and open its REPL, in BUFFER if given."
  (let* ((name (file-name-nondirectory (directory-file-name root)))
         (errors (make-pipe-process :name (format "ashly %s errors" name) :noquery t :sentinel #'ignore
                                    :buffer (with-current-buffer
                                                (get-buffer-create (format " *ashly process %s*" name))
                                              (erase-buffer)
                                              (current-buffer))))
         (process (let ((default-directory root))
                    (make-process :name (format "ashly %s" name) :connection-type 'pipe :coding 'binary
                                  :command (ashly--command)
                                  :stderr errors :noquery t :filter #'ashly--filter
                                  :sentinel #'ashly--process-sentinel)))
         (connection (ashly--make-connection :root root :process process)))
    (process-put process 'ashly-connection connection)
    (push connection ashly--connections)
    (ashly--repl-open connection (or buffer (get-buffer-create (format "*ashly %s*" name))))
    connection))

(defun ashly--command ()
  "The command starting ashly's server, as `ashly-core-frames' asks."
  `(,ashly-program ,@(and ashly-core-frames '("--core-frames")) "--server"))

(defun ashly--close (connection &optional reason)
  "End CONNECTION's process, telling its REPL REASON when given."
  (setq ashly--connections (delq connection ashly--connections))
  (let ((process (ashly--connection-process connection)))
    (process-put process 'ashly-connection nil)
    (delete-process process))
  (setf (ashly--connection-levels connection) nil)
  (ashly--disarm-stickers connection)
  (dolist (buffer (list (ashly--connection-inspector connection) (ashly--connection-debugger connection)
                        (ashly--connection-trace connection) (ashly--connection-profile connection)
                        (ashly--connection-replay connection)))
    (when (buffer-live-p buffer)
      (with-current-buffer buffer
        (let ((inhibit-read-only t))
          (save-excursion
            (goto-char (point-max))
            (insert (propertize "\n; ashly ended\n" 'face 'font-lock-comment-face)))))))
  (when-let* ((buffer (ashly--connection-buffer connection))
              ((buffer-live-p buffer))
              (reason reason))
    (ashly--repl-note connection reason)))

(defun ashly--process-sentinel (process event)
  "Close PROCESS's connection when it ends with EVENT."
  (when-let* ((connection (process-get process 'ashly-connection))
              ((not (process-live-p process))))
    (ashly--close connection (format "ashly %s" (string-trim event)))))

;;;; Messages

(defun ashly--filter (process bytes)
  "Take BYTES from PROCESS and act on each whole message."
  (when-let* ((connection (process-get process 'ashly-connection)))
    (push bytes (ashly--connection-pieces connection))
    (cl-decf (ashly--connection-short connection) (length bytes))
    (let (message)
      (while (setq message (ashly--take connection))
        (condition-case problem
            (ashly--dispatch connection message)
          (error (message "ashly: %s" (error-message-string problem))))))))

(defun ashly--take (connection)
  "Take the next whole message from CONNECTION's inbox, or nil.
The pieces that arrive join what is left of the inbox once they hold all it
is short of."
  (when (and (ashly--connection-pieces connection) (<= (ashly--connection-short connection) 0))
    (setf (ashly--connection-inbox connection)
          (apply #'concat
                 (substring (ashly--connection-inbox connection) (ashly--connection-taken connection))
                 (reverse (ashly--connection-pieces connection)))
          (ashly--connection-taken connection) 0
          (ashly--connection-pieces connection) nil))
  (unless (ashly--connection-pieces connection)
    (let* ((inbox (ashly--connection-inbox connection))
           (start (ashly--connection-taken connection))
           (text (+ start 8))
           (end (if (< (length inbox) text) text (+ text (string-to-number (substring inbox start text) 16)))))
      (setf (ashly--connection-short connection) (- end (length inbox)))
      (when (>= (length inbox) end)
        (setf (ashly--connection-taken connection) end)
        (car (read-from-string (decode-coding-string (substring inbox text end) 'utf-8)))))))

(defun ashly--dispatch (connection message)
  "Act on MESSAGE from CONNECTION's server."
  (pcase message
    (`(:ok ,id ,value) (ashly--answer connection id t value))
    (`(:error ,id ,text) (ashly--answer connection id nil text))
    (`(:output ,text) (ashly--repl-insert connection (ashly--outside-code text) 'ashly-repl-output-face))
    (`(:warnings ,id ,warnings) (ashly--mark connection id warnings))
    (`(:debug ,level ,error ,restarts ,frames ,left) (ashly--debug-stop connection level error restarts frames left))
    (`(:debug-end ,level) (ashly--debug-end connection level))
    (`(:stickers ,id ,armed) (ashly--armed connection id armed))
    (`(:sticker-reached ,number) (setf (ashly--connection-reached connection) number))
    (`(:module ,module)
     (setf (ashly--connection-module connection) module)
     (ashly--repl-reprompt connection))))

(defun ashly--answer (connection id ok value)
  "Call the callback waiting on request ID of CONNECTION with OK and VALUE."
  (let ((pending (ashly--connection-pending connection)))
    (when-let* ((callback (gethash id pending)))
      (remhash id pending)
      (funcall callback ok value))))

(defun ashly--write (connection text)
  "Send TEXT to CONNECTION's server as one message."
  (let ((bytes (encode-coding-string text 'utf-8)))
    (process-send-string (ashly--connection-process connection)
                         (concat (encode-coding-string (format "%08x" (length bytes)) 'utf-8) bytes))))

(defun ashly--send (connection request &optional callback)
  "Send REQUEST, a keyword and its arguments, calling CALLBACK with OK and VALUE."
  (let ((id (cl-incf (ashly--connection-next connection))))
    (when callback
      (puthash id callback (ashly--connection-pending connection)))
    (when-let* ((dropped (ashly--connection-dropped connection)))
      (setf (ashly--connection-dropped connection) nil)
      (ashly--write connection (format "(:stickers-drop %d %S)" (cl-incf (ashly--connection-next connection))
                                       (sort dropped #'<))))
    (ashly--write connection (let ((print-escape-newlines nil)
                                   (print-escape-control-characters nil)
                                   (print-escape-nonascii nil)
                                   (print-escape-multibyte nil)
                                   (print-length nil)
                                   (print-level nil))
                               (prin1-to-string (cons (car request) (cons id (cdr request))))))
    id))

(defun ashly--request (connection request)
  "Send REQUEST to CONNECTION and wait for its value.
An error the server answers with is a `user-error'."
  (let (answer)
    (ashly--send connection request (lambda (ok value) (setq answer (cons ok value))))
    (while (not answer)
      (unless (process-live-p (ashly--connection-process connection))
        (user-error "Ashly ended"))
      (accept-process-output (ashly--connection-process connection) 0.05))
    (if (car answer) (cdr answer) (user-error "%s" (cdr answer)))))

;;;; REPL

(defvar ashly-repl-mode-map
  (let ((map (make-sparse-keymap)))
    (define-key map (kbd "RET") #'ashly-repl-return)
    (define-key map [remap comint-send-input] #'ashly-repl-return)
    (define-key map (kbd "C-c C-c") #'ashly-repl-interrupt)
    (define-key map (kbd "C-c C-t") #'ashly-toggle-trace)
    (define-key map (kbd "C-c T") #'ashly-show-trace)
    (define-key map (kbd ",") #'ashly-repl-shortcut)
    map)
  "Keys of the ashly REPL.")

(define-derived-mode ashly-repl-mode comint-mode "ashly REPL"
  "The REPL of a running ashly, its entries going over the connection."
  (setq-local mode-line-process nil)
  (setq-local comint-use-prompt-regexp nil)
  (setq-local comint-input-sender #'ashly--repl-send)
  (setq-local comint-prompt-read-only t)
  (setq-local comint-process-echoes nil)
  (setq-local comint-input-ignoredups t)
  (setq-local comint-input-ring-separator "####\n")
  (setq-local comint-input-ring-file-name ashly-repl-history-file)
  (setq-local comint-input-history-ignore regexp-unmatchable)
  (setq-local indent-line-function #'ashly-indent-line)
  (setq-local indent-region-function #'ashly-indent-region)
  (setq-local lisp-indent-function #'ashly-indent-function)
  (setq-local comment-start ";")
  (setq-local parse-sexp-ignore-comments t)
  (setq-local parse-sexp-lookup-properties t)
  (set-syntax-table ashly-mode-syntax-table)
  (add-hook 'xref-backend-functions #'ashly--xref-backend nil t)
  (add-hook 'eldoc-documentation-functions #'ashly-eldoc-function nil t)
  (add-hook 'completion-at-point-functions #'ashly-completion-at-point nil t)
  (add-hook 'post-command-hook #'ashly--repl-hint nil t)
  (ashly--macrostep-setup)
  (add-hook 'kill-buffer-hook #'ashly--repl-killed nil t)
  (add-hook 'kill-emacs-hook #'ashly--save-histories))

(defun ashly--repl-open (connection buffer)
  "Make BUFFER CONNECTION's REPL and show its first prompt."
  (with-current-buffer buffer
    (unless (derived-mode-p 'ashly-repl-mode)
      (ashly-repl-mode)
      (when comint-input-ring-file-name
        (comint-read-input-ring t)))
    (setq ashly--repl-connection connection)
    (let ((pty (or (get-buffer-process buffer) (start-process "ashly repl" buffer nil))))
      (set-process-query-on-exit-flag pty nil)
      (set-marker (process-mark pty) (point-max)))
    (setf (ashly--connection-buffer connection) buffer)
    (setf (ashly--connection-prompt connection) (copy-marker (point-max)))
    (ashly--repl-prompt connection)))

(defun ashly--repl-mark ()
  "The current REPL's process mark, where its input begins."
  (process-mark (get-buffer-process (current-buffer))))

(defmacro ashly--in-repl (connection &rest body)
  "Run BODY in CONNECTION's REPL buffer, keeping point at its end when it was."
  (declare (indent 1))
  `(when-let* ((buffer (ashly--connection-buffer ,connection))
               ((buffer-live-p buffer)))
     (with-current-buffer buffer
       (let ((at-end (= (point) (point-max)))
             (inhibit-read-only t))
         (save-excursion ,@body)
         (when at-end
           (goto-char (point-max))
           (dolist (window (get-buffer-window-list buffer nil t))
             (set-window-point window (point-max))))))))

(defun ashly--repl-insert (connection text &optional face)
  "Show TEXT in CONNECTION's REPL with FACE.
It goes after the entry running, or before the prompt when none runs."
  (ashly--in-repl connection
    (let ((text (propertize text 'field 'output 'font-lock-face face 'rear-nonsticky t))
          (prompt (ashly--connection-prompt connection)))
      (if (ashly--connection-busy connection)
          (let ((mark (ashly--repl-mark)))
            (goto-char mark)
            (insert text)
            (set-marker mark (point)))
        (goto-char prompt)
        (insert text)
        (unless (bolp)
          (insert (propertize "\n" 'field 'output)))
        (set-marker prompt (point))))))

(defun ashly--outside-code (text)
  "TEXT marked as a comment, so that nothing in it is read as code."
  (let ((text (copy-sequence text))
        (end (length text)))
    (if (< end 2)
        (put-text-property 0 end 'syntax-table (string-to-syntax ".") text)
      (put-text-property 0 1 'syntax-table (string-to-syntax "!") text)
      (put-text-property (1- end) end 'syntax-table (string-to-syntax "!") text))
    text))

(defun ashly--repl-prompt (connection)
  "Show CONNECTION's prompt after what its REPL holds."
  (ashly--in-repl connection
    (let ((mark (ashly--repl-mark)))
      (goto-char mark)
      (unless (bolp)
        (insert (propertize "\n" 'field 'output)))
      (set-marker (ashly--connection-prompt connection) (point))
      (insert (ashly--prompt-text connection))
      (set-marker mark (point))))
  (setf (ashly--connection-busy connection) nil))

(defun ashly--shown-module (module)
  "MODULE's name as the prompt shows it, a file's path without its braces."
  (if (string-match "\\`{\\(.*\\)}\\'" module) (match-string 1 module) module))

(defun ashly--prompt-text (connection)
  "The prompt of CONNECTION's module."
  (propertize (format "%s> " (ashly--shown-module (ashly--connection-module connection)))
              'font-lock-face 'comint-highlight-prompt 'field 'output 'read-only t
              'rear-nonsticky t 'front-sticky '(read-only field)))

(defun ashly--repl-reprompt (connection)
  "Name CONNECTION's module in the prompt waiting for input."
  (unless (ashly--connection-busy connection)
    (ashly--in-repl connection
      (let ((prompt (ashly--connection-prompt connection))
            (mark (ashly--repl-mark)))
        (goto-char prompt)
        (delete-region prompt mark)
        (insert (ashly--prompt-text connection))
        (set-marker mark (point))))))

(defun ashly--repl-note (connection text)
  "Show TEXT in CONNECTION's REPL as a note of its own."
  (ashly--repl-insert connection (format "; %s\n" text) 'font-lock-comment-face))

(defun ashly--repl-send (_process input)
  "Send INPUT to the current REPL's server as an entry."
  (let ((connection ashly--repl-connection))
    (unless (and connection (memq connection ashly--connections))
      (user-error "This REPL's ashly has ended, restart it with `,'"))
    (setf (ashly--connection-busy connection) t)
    (ashly--send connection (list :entry (substring-no-properties input))
                 (lambda (ok value)
                   (unwind-protect
                       (condition-case failure
                           (pcase value
                             ((guard (not ok))
                              (ashly--repl-forget-error connection)
                              (ashly--repl-insert connection (concat (ashly--inspectable value 'error) "\n")
                                                  'ashly-repl-error-face))
                             (`(,shown ,number) (ashly--repl-value connection shown number))
                             ('nil nil)
                             (_ (error "An answer it cannot show: %S" value)))
                         (error (ashly--repl-insert connection (format "ashly.el: %s\n" (error-message-string failure))
                                                    'ashly-repl-error-face)))
                     (ashly--repl-prompt connection)
                     (ashly--trace-after connection)
                     (ashly--profile-after connection)
                     (ashly--stickers-after connection))))))

(defun ashly--repl-value (connection shown number)
  "Show SHOWN, the value numbered NUMBER in the history, in CONNECTION's REPL."
  (ashly--repl-insert connection (concat (ashly--inspectable (propertize shown 'ashly-history number) number) "\n")))

(defvar ashly-inspectable-map
  (let ((map (make-sparse-keymap)))
    (define-key map (kbd "RET") #'ashly-inspect-at-point)
    (define-key map [mouse-2] #'ashly-inspect-at-point)
    (define-key map [follow-link] 'mouse-face)
    map)
  "Keys on a value or the last error the REPL shows, which inspect it.")

(defconst ashly--inspectable-properties '(ashly-inspect nil keymap nil mouse-face nil help-echo nil)
  "The properties that make a value or an error the REPL shows a button.")

(defun ashly--inspectable (text what)
  "TEXT as a button inspecting WHAT, a value's history number or `error'."
  (propertize text 'ashly-inspect what 'keymap ashly-inspectable-map 'mouse-face 'highlight
              'help-echo "RET or mouse-2: inspect"))

(defun ashly--inspectable-at (position)
  "What the value or error at POSITION inspects, or the one just before it.
Evil leaves point past the end of a line, so RET there takes the value
the line ends with."
  (or (get-text-property position 'ashly-inspect)
      (and (> position (point-min)) (get-text-property (1- position) 'ashly-inspect))))

(defun ashly--repl-forget-error (connection)
  "Make the error CONNECTION's REPL shows no button, as a newer one replaces it."
  (ashly--in-repl connection
    (let ((at (point-min)))
      (while (setq at (text-property-any at (point-max) 'ashly-inspect 'error))
        (let ((end (next-single-property-change at 'ashly-inspect nil (point-max))))
          (remove-text-properties at end ashly--inspectable-properties)
          (setq at end))))))

(defvar-local ashly--repl-hints nil
  "The overlays showing the REPL's values' numbers while a `##' is typed.")

(defun ashly--repl-reference ()
  "The start, end and digits of the `##' around point in the REPL's input."
  (when-let* ((process (get-buffer-process (current-buffer)))
              (mark (process-mark process))
              ((>= (point) mark)))
    (let* ((start (save-excursion (skip-chars-backward "#0-9" mark) (point)))
           (end (save-excursion (skip-chars-forward "#0-9") (point)))
           (text (buffer-substring-no-properties start end)))
      (save-match-data
        (when (and (string-match "\\`##\\([0-9]*\\)\\'" text)
                   (not (memq (char-syntax (or (char-before start) ?\s)) '(?w ?_))))
          (list start end (match-string 1 text)))))))

(defun ashly--repl-values ()
  "The values the REPL shows, each as its start, end and number."
  (let ((at (point-min))
        values)
    (while (setq at (text-property-not-all at (point-max) 'ashly-history nil))
      (let ((end (next-single-property-change at 'ashly-history nil (point-max))))
        (push (list at end (get-text-property at 'ashly-history)) values)
        (setq at end)))
    (nreverse values)))

(defun ashly--repl-hint ()
  "Show each value's number while point is in a `##' typed in the REPL's input.
The number the digits complete, and the `##' itself, take the match face."
  (mapc #'delete-overlay ashly--repl-hints)
  (setq ashly--repl-hints nil)
  (pcase (ashly--repl-reference)
    (`(,start ,end ,digits)
     (let ((wanted (and (string-match-p "\\`\\(0\\|[1-9][0-9]*\\)\\'" digits) (string-to-number digits)))
           matched)
       (pcase-dolist (`(,from ,_ ,number) (ashly--repl-values))
         (let ((overlay (make-overlay from from))
               (face (if (eql number wanted) 'ashly-repl-hint-match-face 'ashly-repl-hint-face)))
           (when (eql number wanted)
             (setq matched t))
           (overlay-put overlay 'before-string (concat (propertize (number-to-string number) 'face face) " "))
           (push overlay ashly--repl-hints)))
       (unless (string-empty-p digits)
         (let ((overlay (make-overlay start end)))
           (overlay-put overlay 'face (if matched 'ashly-repl-hint-match-face 'font-lock-warning-face))
           (push overlay ashly--repl-hints)))))))

(defun ashly--input-whole-p (start)
  "Whether the input from START to the end holds whole forms."
  (let ((state (save-excursion (parse-partial-sexp start (point-max)))))
    (and (<= (nth 0 state) 0) (not (nth 3 state)))))

(defun ashly-repl-return ()
  "Send the input as an entry when its forms are whole, else start a new line.
Above the input, inspect the value or error at point, put an earlier
entry at the prompt, and do nothing on other output or a prompt."
  (interactive)
  (let ((mark (ashly--repl-mark)))
    (cond ((and (< (point) mark) (ashly--inspectable-at (point))) (ashly-inspect-at-point))
          ((< (point) mark) (ashly--repl-take-entry (point)))
          ((and ashly--repl-connection (ashly--connection-busy ashly--repl-connection))
           (user-error "An entry is still running, interrupt it with C-c C-c"))
          ((ashly--input-whole-p mark)
           (goto-char (point-max))
           (comint-send-input))
          (t (newline-and-indent)))))

(defun ashly--repl-take-entry (position)
  "Put the earlier entry at POSITION, or ending just before it, at the prompt.
It replaces the input there, unsent, with point at the same place in it.
Output and prompts hold no entry, so nothing happens on them."
  (let ((at (if (and (eq (get-text-property position 'field) 'boundary) (> position (point-min)))
                (1- position)
              position)))
    (unless (get-text-property at 'field)
      (let* ((start (field-beginning at))
             (entry (string-trim (field-string-no-properties at)))
             (offset (min (- (point) start) (length entry)))
             (mark (ashly--repl-mark)))
        (delete-region mark (point-max))
        (goto-char mark)
        (insert entry)
        (goto-char (+ mark offset))))))

(defun ashly-repl-interrupt ()
  "Stop what the REPL's ashly is running."
  (interactive)
  (ashly--write (ashly--live-connection) "(:interrupt)"))

(defun ashly-repl-shortcut ()
  "At an empty prompt, choose to quit, restart or clear, else insert a comma."
  (interactive)
  (let ((mark (ashly--repl-mark)))
    (if (and (= (point) mark) (= mark (point-max)))
        (pcase (completing-read "REPL command: " '("quit" "restart" "clear") nil t)
          ("quit" (ashly-repl-quit))
          ("restart" (ashly-repl-restart))
          ("clear" (ashly-repl-clear)))
      (self-insert-command 1 ?,))))

(defun ashly-repl-quit ()
  "End this REPL's ashly and close its buffer."
  (interactive)
  (when-let* ((connection ashly--repl-connection))
    (ashly--close connection))
  (kill-buffer (current-buffer)))

(defun ashly-repl-restart ()
  "End this REPL's ashly and start a fresh one in its buffer."
  (interactive)
  (let ((connection ashly--repl-connection)
        (root (if ashly--repl-connection (ashly--connection-root ashly--repl-connection) (ashly--root))))
    (when (and connection (memq connection ashly--connections))
      (ashly--close connection))
    (when connection
      (ashly--repl-note connection "restarted")
      (let ((inhibit-read-only t))
        (delete-region (ashly--connection-prompt connection) (point-max))
        (remove-text-properties (point-min) (point-max) `(ashly-history nil ,@ashly--inspectable-properties))))
    (ashly--start root (current-buffer))))

(defun ashly-repl-clear ()
  "Empty the REPL buffer up to its prompt, and the process's history of values."
  (interactive)
  (when-let* ((connection ashly--repl-connection))
    (let ((inhibit-read-only t))
      (delete-region (point-min) (ashly--connection-prompt connection)))
    (when (memq connection ashly--connections)
      (ashly--send connection (list :clear) #'ignore))))

(defun ashly--write-history ()
  "Write the REPL's history with the separator Emacs 30 misses."
  (cl-letf (((default-value 'comint-input-ring-separator) comint-input-ring-separator))
    (comint-write-input-ring)))

(defun ashly--repl-killed ()
  "Save the REPL's history and end its ashly as its buffer is killed."
  (when (and comint-input-ring-file-name (> (ring-length comint-input-ring) 0))
    (ashly--write-history))
  (when (and ashly--repl-connection (memq ashly--repl-connection ashly--connections))
    (ashly--close ashly--repl-connection)))

(defun ashly--save-histories ()
  "Save every REPL's history as Emacs ends."
  (dolist (connection ashly--connections)
    (when-let* ((buffer (ashly--connection-buffer connection))
                ((buffer-live-p buffer)))
      (with-current-buffer buffer
        (when comint-input-ring-file-name
          (ashly--write-history))))))

;;;; Commands

;;;###autoload
(defun ashly ()
  "Start ashly for the current project, or show the REPL of the one running."
  (interactive)
  (pop-to-buffer (ashly-repl-buffer)))

(defun ashly-repl-buffer ()
  "The REPL buffer of the current project's ashly, started when none runs."
  (let ((connection (or (ashly--find-connection) (ashly--start (ashly--root)))))
    (ashly--connection-buffer connection)))

(defun ashly--file-module ()
  "The visited file's whole path, which names its module, or a `user-error'."
  (let ((file (or buffer-file-name (user-error "This buffer visits no file"))))
    (unless (string-suffix-p ".ash" file)
      (user-error "%s is no .ash file" (abbreviate-file-name file)))
    (expand-file-name file)))

(defvar-local ashly--core-module nil
  "The module of core's whose text a buffer holds, as \"ashly\" or \"ashly/os\".")

(defun ashly--module (connection)
  "The module the current buffer's text is read in for CONNECTION.
A REPL's is the name ashly reported, and a file's its path, which ashly
resolves to the module's name."
  (cond ((derived-mode-p 'ashly-repl-mode) (ashly--connection-module connection))
        (ashly--core-module)
        (t (ashly--file-module))))

(defun ashly--report (ok value)
  "Show a request's VALUE in the echo area, as an error unless OK."
  (if ok
      (message "%s" (or value ""))
    (message "%s" (propertize value 'face 'error))))

(defun ashly--run (connection request)
  "Send REQUEST, which runs code, to CONNECTION and report its value.
Until the answer comes, completion asks the process for nothing.  The
report adds how many of the stickers REQUEST carries did not arm."
  (cl-incf (ashly--connection-running connection))
  (let (id)
    (setq id (ashly--send connection request
                          (lambda (ok value)
                            (cl-decf (ashly--connection-running connection))
                            (let ((missed (gethash id (ashly--connection-unarmed connection))))
                              (remhash id (ashly--connection-unarmed connection))
                              (if (and ok missed)
                                  (message "%s (%s did not arm)" (or value "")
                                           (if (= missed 1) "1 sticker" (format "%d stickers" missed)))
                                (ashly--report ok value)))
                            (ashly--trace-after connection)
                            (ashly--profile-after connection)
                            (ashly--stickers-after connection))))))

(defun ashly-load-file ()
  "Save the visited file when changed and load it into ashly."
  (interactive)
  (let* ((connection (ashly--live-connection))
         (module (ashly--file-module)))
    (when (buffer-modified-p)
      (save-buffer))
    (ashly--watch connection
                  (ashly--run connection (ashly--stuck connection (list :load module) (point-min) (point-max) t))
                  nil)))

(defun ashly--top-level-bounds ()
  "The start and end of the top-level form at or after point."
  (save-excursion
    (let ((outermost (car (nth 9 (syntax-ppss)))))
      (if outermost
          (goto-char outermost)
        (forward-comment (buffer-size))
        (when (eobp)
          (user-error "No form at point")))
      (cons (point) (progn (forward-sexp 1) (point))))))

(defun ashly-compile-defun ()
  "Compile the top-level form at point as text of the file's module, at its place."
  (interactive)
  (let* ((connection (ashly--live-connection))
         (module (ashly--file-module))
         (bounds (ashly--top-level-bounds))
         (start (car bounds)))
    (pulse-momentary-highlight-region start (cdr bounds))
    (ashly--watch connection
                  (ashly--run connection
                              (ashly--stuck connection
                                            (list :compile module (line-number-at-pos start t)
                                                  (1+ (- start (save-excursion (goto-char start)
                                                                               (line-beginning-position))))
                                                  (buffer-substring-no-properties start (cdr bounds)))
                                            start (cdr bounds) t))
                  bounds)))

(defun ashly-sync ()
  "Switch the REPL to the visited file's module and show it."
  (interactive)
  (let* ((connection (ashly--live-connection))
         (module (ashly--file-module)))
    (ashly--request connection (list :in-module module))
    (pop-to-buffer (ashly--connection-buffer connection))))

;;;; Warnings

(defvar-local ashly--warnings nil
  "The warnings of the buffer's code, each its start and end markers and text.")

(defun ashly--watch (connection id bounds)
  "Mark in the current buffer the warnings CONNECTION sends for request ID.
BOUNDS are the start and end of the form it compiled, or nil for the
whole buffer, whose earlier warnings the new ones replace."
  (puthash id (cons (current-buffer) (and bounds (cons (copy-marker (car bounds)) (copy-marker (cdr bounds) t))))
           (ashly--connection-marking connection)))

(defun ashly--mark (connection id warnings)
  "Keep WARNINGS for the buffer request ID of CONNECTION compiled.
Each is a line, a column and a text."
  (pcase (gethash id (ashly--connection-marking connection))
    (`(,buffer . ,bounds)
     (remhash id (ashly--connection-marking connection))
     (when (buffer-live-p buffer)
       (with-current-buffer buffer
         (setq ashly--warnings
               (seq-remove (pcase-lambda (`(,start ,end ,_))
                             (when (or (not bounds) (and (>= start (car bounds)) (< start (cdr bounds))))
                               (set-marker start nil)
                               (set-marker end nil)
                               t))
                           ashly--warnings))
         (pcase-dolist (`(,line ,column ,text) warnings)
           (when-let* ((region (flymake-diag-region buffer line column)))
             (push (list (copy-marker (car region)) (copy-marker (cdr region)) text) ashly--warnings)))
         (when bounds
           (set-marker (car bounds) nil)
           (set-marker (cdr bounds) nil))
         (when (bound-and-true-p flymake-mode)
           (flymake-start)))))))

(defun ashly-flymake (report &rest _)
  "Give REPORT the warnings of the buffer's last load and its compiles since."
  (funcall report
           (mapcar (pcase-lambda (`(,start ,end ,text))
                     (flymake-make-diagnostic (current-buffer) (marker-position start)
                                              (max (marker-position end) (1+ (marker-position start)))
                                              :warning text))
                   ashly--warnings)))

;;;; Tests

(defconst ashly--test-places
  (let ((place "\\(\\(?:[A-Za-z]:\\)?[^ \t\n:][^:\n]*\\.ash\\):\\([0-9]+\\):\\([0-9]+\\)"))
    `((ashly-error ,(concat "^" place ": ") 1 2 3 2)
      (ashly-frame ,(concat "^  in .*? at " place) 1 2 3 0)))
  "How `ashly-tests-mode' finds the places of an error and of its frames.")

(define-derived-mode ashly-tests-mode compilation-mode "ashly tests"
  "A buffer of ashly's failed tests, each place in it a link to its file."
  (setq-local compilation-error-regexp-alist-alist
              (append ashly--test-places compilation-error-regexp-alist-alist))
  (setq-local compilation-error-regexp-alist (mapcar #'car ashly--test-places)))

(defun ashly--test-counts (passed failed)
  "The counts `ashly test' prints for PASSED and FAILED tests."
  (cond ((= 0 passed failed) "no tests")
        ((= failed 0) (format "%d passed" passed))
        (t (format "%d passed, %d failed" passed failed))))

(defun ashly--show-tests (connection results)
  "Show RESULTS of a `:test' request of CONNECTION.
The counts go to the echo area, and the failures to `*ashly tests*'."
  (let* ((failures (seq-filter #'cdr results))
         (counts (ashly--test-counts (- (length results) (length failures)) (length failures))))
    (if (null failures)
        (message "%s" counts)
      (let ((buffer (get-buffer-create "*ashly tests*")))
        (with-current-buffer buffer
          (unless (derived-mode-p 'ashly-tests-mode)
            (ashly-tests-mode))
          (setq default-directory (ashly--connection-root connection))
          (let ((inhibit-read-only t))
            (erase-buffer)
            (dolist (failure failures)
              (insert (car failure) " failed\n" (cadr failure) "\n\n"))
            (insert counts "\n"))
          (goto-char (point-min)))
        (setq next-error-last-buffer buffer)
        (display-buffer buffer)
        (message "%s" (propertize counts 'face 'error))))))

(defun ashly--run-tests (connection module names)
  "Run the tests NAMES of MODULE in CONNECTION's ashly, all of them for nil."
  (cl-incf (ashly--connection-running connection))
  (ashly--send connection `(:test ,module ,@names)
               (lambda (ok value)
                 (cl-decf (ashly--connection-running connection))
                 (if ok (ashly--show-tests connection value) (ashly--report nil value))
                 (ashly--trace-after connection)
                 (ashly--profile-after connection)
                 (ashly--stickers-after connection))))

(defun ashly--then-run-tests (connection request module names)
  "Send REQUEST to CONNECTION, then run the tests NAMES of MODULE if it succeeds."
  (cl-incf (ashly--connection-running connection))
  (ashly--send connection request
               (lambda (ok value)
                 (cl-decf (ashly--connection-running connection))
                 (if ok (ashly--run-tests connection module names) (ashly--report nil value)))))

(defun ashly--test-name (start)
  "The name the `test' form at START defines, or nil when it is none."
  (save-excursion
    (goto-char start)
    (and (looking-at (concat "(\\(" ashly--name "\\)[ \t\n]+\\(" ashly--name "\\)"))
         (equal (or (ashly--after-core-prefix (match-string-no-properties 1)) (match-string-no-properties 1))
                "test")
         (match-string-no-properties 2))))

(defun ashly-test-at-point ()
  "Compile the `test' form at point at its place, then run that test."
  (interactive)
  (let* ((connection (ashly--live-connection))
         (module (ashly--file-module))
         (bounds (ashly--top-level-bounds))
         (start (car bounds))
         (name (or (ashly--test-name start) (user-error "Not a test"))))
    (pulse-momentary-highlight-region start (cdr bounds))
    (ashly--then-run-tests connection
                           (ashly--stuck connection
                                         (list :compile module (line-number-at-pos start t)
                                               (1+ (- start (save-excursion (goto-char start)
                                                                            (line-beginning-position))))
                                               (buffer-substring-no-properties start (cdr bounds)))
                                         start (cdr bounds))
                           module (list name))))

(defun ashly-test-file ()
  "Save the visited file when changed, load it into ashly and run its tests."
  (interactive)
  (let* ((connection (ashly--live-connection))
         (module (ashly--file-module)))
    (when (buffer-modified-p)
      (save-buffer))
    (ashly--then-run-tests connection (ashly--stuck connection (list :load module) (point-min) (point-max))
                           module nil)))

(defun ashly-test-project ()
  "Run `ashly test' at the project's root in the buffer `*ashly test*'."
  (interactive)
  (let ((default-directory (ashly--root)))
    (compilation-start (mapconcat #'shell-quote-argument
                                  `(,ashly-program ,@(and ashly-core-frames '("--core-frames")) "test")
                                  " ")
                       #'ashly-tests-mode
                       (lambda (_) "*ashly test*"))))

;;;; Formatting

(defun ashly-format-buffer ()
  "Lay out the buffer as `ashly fmt' lays out a file, keeping point at its place.
A buffer whose text does not read is left as it is, and the echo area
says why."
  (interactive)
  (let ((text (current-buffer))
        (laid (generate-new-buffer " *ashly fmt*"))
        (errors (make-temp-file "ashly-fmt")))
    (unwind-protect
        (let ((status (let ((coding-system-for-read 'utf-8-unix)
                            (coding-system-for-write 'utf-8-unix))
                        (call-process-region (point-min) (point-max) ashly-program nil (list laid errors) nil "fmt"))))
          (cond ((not (eq status 0))
                 (message "Not laid out: %s"
                          (string-trim (with-temp-buffer (insert-file-contents errors) (buffer-string)))))
                ((= (compare-buffer-substrings text nil nil laid nil nil) 0)
                 (message "Already laid out"))
                (t (replace-region-contents (point-min) (point-max)
                                            (if (< emacs-major-version 31) (lambda () laid) laid))
                   (message "Laid out"))))
      (kill-buffer laid)
      (delete-file errors))))

;;;; Inspector

(defvar-local ashly--inspector-connection nil
  "The connection whose values an inspector buffer shows.")

(defvar ashly-inspector-mode-map
  (let ((map (make-sparse-keymap)))
    (define-key map (kbd "l") #'ashly-inspector-back)
    (define-key map (kbd "n") #'ashly-inspector-forward)
    (define-key map (kbd "g") #'ashly-inspector-refresh)
    (define-key map (kbd "q") #'ashly-inspector-quit)
    (define-key map (kbd "M-RET") #'ashly-inspector-keep)
    (define-key map (kbd "TAB") #'forward-button)
    (define-key map (kbd "<backtab>") #'backward-button)
    map)
  "Keys of the ashly inspector.")

(define-derived-mode ashly-inspector-mode special-mode "ashly inspector"
  "Browse a value of a running ashly part by part.
\\{ashly-inspector-mode-map}"
  (setq-local revert-buffer-function (lambda (&rest _) (ashly-inspector-refresh)))
  (add-hook 'kill-buffer-hook #'ashly--inspector-killed nil t))

(defun ashly--inspector-buffer (connection)
  "CONNECTION's inspector buffer, made when it has none."
  (let ((buffer (ashly--connection-inspector connection)))
    (unless (buffer-live-p buffer)
      (setq buffer (get-buffer-create
                    (format "*ashly inspector %s*"
                            (file-name-nondirectory (directory-file-name (ashly--connection-root connection))))))
      (with-current-buffer buffer
        (ashly-inspector-mode)
        (setq ashly--inspector-connection connection))
      (setf (ashly--connection-inspector connection) buffer))
    buffer))

(defun ashly--inspect (connection request &optional runs)
  "Send REQUEST, which answers a view, to CONNECTION and show the view.
RUNS says the request runs code, so completion asks the process nothing
until it is answered."
  (when runs
    (cl-incf (ashly--connection-running connection)))
  (ashly--send connection request
               (lambda (ok value)
                 (when runs
                   (cl-decf (ashly--connection-running connection)))
                 (cond ((not ok) (ashly--report nil value))
                       ((null value) (message "No view there"))
                       (t (ashly--inspector-show connection value)))
                 (when runs
                   (ashly--stickers-after connection)))))

(defun ashly--inspector-show (connection view)
  "Show VIEW in CONNECTION's inspector.
VIEW is a title, a type, the first lines and how many are left."
  (pcase-let ((`(,title ,kind ,lines ,left) view)
              (buffer (ashly--inspector-buffer connection)))
    (with-current-buffer buffer
      (let ((inhibit-read-only t))
        (erase-buffer)
        (insert (propertize title 'face 'bold) "\n" (propertize kind 'face 'font-lock-type-face) "\n\n")
        (ashly--inspector-lines connection lines left)
        (goto-char (point-min))))
    (pop-to-buffer buffer)))

(defun ashly--inspector-lines (connection lines left)
  "Insert LINES of CONNECTION's view, then a button fetching the LEFT after."
  (pcase-dolist (`(,label ,text ,opens) lines)
    (insert (propertize label 'face 'font-lock-keyword-face) ": ")
    (pcase opens
      ((pred integerp)
       (insert-text-button text 'action (lambda (_) (ashly--inspect connection (list :inspect-part opens)))
                           'ashly-part opens 'follow-link t 'help-echo "RET: inspect, M-RET: copy to the REPL"))
      (`(:file ,path ,line ,column)
       (insert-text-button text 'action (lambda (_) (ashly--inspector-visit connection path line column))
                           'follow-link t 'help-echo "RET: visit"))
      (_ (insert text)))
    (insert "\n"))
  (when (> left 0)
    (insert-text-button (format "more, %d left" left) 'action #'ashly--inspector-more 'follow-link t
                        'help-echo "RET: show the next page")
    (insert "\n")))

(defun ashly--inspector-more (button)
  "Replace BUTTON with the next page of the view it ends."
  (let ((connection (ashly--inspector-live))
        (buffer (current-buffer))
        (start (copy-marker (button-start button))))
    (ashly--send connection (list :inspect-more)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (pcase-let ((`(,lines ,left) value))
                       (with-current-buffer buffer
                         (let ((inhibit-read-only t))
                           (save-excursion
                             (goto-char start)
                             (delete-region start (line-beginning-position 2))
                             (ashly--inspector-lines connection lines left))))))))))

(defun ashly--inspector-visit (connection path line column)
  "Visit PATH, relative to CONNECTION's root, at LINE and COLUMN."
  (find-file-other-window (expand-file-name path (ashly--connection-root connection)))
  (goto-char (point-min))
  (forward-line (1- line))
  (move-to-column (1- column)))

(defun ashly--inspector-live ()
  "The connection of the current inspector, or an error when it has ended."
  (let ((connection ashly--inspector-connection))
    (unless (and connection (memq connection ashly--connections))
      (user-error "This inspector's ashly has ended"))
    connection))

(defun ashly-inspector-back ()
  "Show the view opened before this one."
  (interactive)
  (ashly--inspect (ashly--inspector-live) (list :inspect-back)))

(defun ashly-inspector-forward ()
  "Show the view opened after this one."
  (interactive)
  (ashly--inspect (ashly--inspector-live) (list :inspect-forward)))

(defun ashly-inspector-refresh ()
  "Show this view again, read afresh from its value."
  (interactive)
  (ashly--inspect (ashly--inspector-live) (list :inspect-refresh)))

(defun ashly-inspector-quit ()
  "Close the inspector, which lets ashly drop the values it holds."
  (interactive)
  (kill-buffer (current-buffer)))

(defun ashly--inspector-killed ()
  "Let ashly drop the inspector's values as its buffer is killed."
  (when-let* ((connection ashly--inspector-connection)
              ((memq connection ashly--connections)))
    (ashly--send connection (list :inspect-quit) #'ignore)))

(defun ashly-inspector-keep ()
  "Add the part at point to the REPL as its newest value, with its number."
  (interactive)
  (let ((connection (ashly--inspector-live))
        (part (get-text-property (point) 'ashly-part)))
    (unless part
      (user-error "No part at point"))
    (ashly--send connection (list :inspect-keep part)
                 (lambda (ok value)
                   (pcase value
                     ((guard (not ok)) (ashly--report nil value))
                     (`(,shown ,number) (ashly--repl-value connection shown number)))))))

(defun ashly-inspect-at-point (&optional event)
  "Inspect the REPL's value or last error at or just before point.
With EVENT, a click, inspect the one clicked."
  (interactive (list last-nonmenu-event))
  (when (mouse-event-p event)
    (posn-set-point (event-end event)))
  (let ((what (ashly--inspectable-at (point)))
        (connection ashly--repl-connection))
    (unless (and connection (memq connection ashly--connections))
      (user-error "This REPL's ashly has ended, restart it with `,'"))
    (ashly--inspect connection (if (eq what 'error) (list :inspect-error) (list :inspect-value what)))))

(defun ashly--inspect-text (start end)
  "Inspect the value of the text from START to END.
It runs as the file's forms at their place."
  (let ((connection (ashly--live-connection)))
    (ashly--inspect connection
                    (ashly--stuck connection
                                  (list :inspect (ashly--file-module) (line-number-at-pos start t)
                                        (1+ (- start (save-excursion (goto-char start) (line-beginning-position))))
                                        (buffer-substring-no-properties start end))
                                  start end)
                    t)))

(defun ashly-inspect-defun ()
  "Inspect the value of the top-level form at point.
It runs as `ashly-compile-defun' runs it."
  (interactive)
  (let ((bounds (ashly--top-level-bounds)))
    (pulse-momentary-highlight-region (car bounds) (cdr bounds))
    (ashly--inspect-text (car bounds) (cdr bounds))))

(defun ashly-inspect-last-expression ()
  "Inspect the value of the form before point, run at its place in the file."
  (interactive)
  (let ((start (save-excursion (backward-sexp 1) (point))))
    (ashly--inspect-text start (point))))

;;;; Debugger

(defvar-local ashly--debugger-connection nil
  "The connection whose stopped levels a debugger buffer shows.")

(defvar ashly-debugger-mode-map
  (let ((map (make-sparse-keymap)))
    (dotimes (number 10)
      (define-key map (number-to-string number) #'ashly-debugger-restart))
    (define-key map (kbd "a") #'ashly-debugger-abort)
    (define-key map (kbd "q") #'ashly-debugger-abort)
    (define-key map (kbd "Q") #'ashly-debugger-quit)
    (define-key map (kbd "c") #'ashly-debugger-continue)
    (define-key map (kbd "C") #'ashly-debugger-inspect-error)
    (define-key map (kbd "n") #'ashly-debugger-next-frame)
    (define-key map (kbd "p") #'ashly-debugger-previous-frame)
    (define-key map (kbd "M-n") #'ashly-debugger-details-down)
    (define-key map (kbd "M-p") #'ashly-debugger-details-up)
    (define-key map (kbd "<") #'ashly-debugger-first-frame)
    (define-key map (kbd ">") #'ashly-debugger-last-frame)
    (define-key map (kbd "t") #'ashly-debugger-toggle-details)
    (define-key map (kbd "v") #'ashly-debugger-show-source)
    (define-key map (kbd "e") #'ashly-debugger-eval)
    (define-key map (kbd "d") #'ashly-debugger-pprint-eval)
    (define-key map (kbd "i") #'ashly-debugger-inspect)
    (define-key map (kbd "r") #'ashly-debugger-retry)
    (define-key map (kbd "R") #'ashly-debugger-return)
    (define-key map (kbd "TAB") #'forward-button)
    (define-key map (kbd "<backtab>") #'backward-button)
    map)
  "Keys of the ashly debugger, SLY's debugger's.")

(define-derived-mode ashly-debugger-mode special-mode "ashly debugger"
  "Look through the frames of an error that stopped ashly, and choose how to go on.
\\{ashly-debugger-mode-map}"
  (setq-local truncate-lines t))

(defun ashly--debugger-buffer (connection)
  "CONNECTION's debugger buffer, made when it has none."
  (let ((buffer (ashly--connection-debugger connection)))
    (unless (buffer-live-p buffer)
      (setq buffer (get-buffer-create
                    (format "*ashly debugger %s*"
                            (file-name-nondirectory (directory-file-name (ashly--connection-root connection))))))
      (with-current-buffer buffer
        (ashly-debugger-mode)
        (setq ashly--debugger-connection connection))
      (setf (ashly--connection-debugger connection) buffer))
    buffer))

(defun ashly--debug-stop (connection level error restarts frames left)
  "Show LEVEL, stopped by ERROR, in CONNECTION's debugger with RESTARTS and FRAMES.
LEFT counts the frames not yet sent."
  (unless (ashly--connection-levels connection)
    (setf (ashly--connection-windows connection) (current-window-configuration)))
  (push (list level error restarts frames left) (ashly--connection-levels connection))
  (ashly--debugger-show connection)
  (pop-to-buffer (ashly--debugger-buffer connection))
  (when-let* ((sticker (ashly--connection-reached connection)))
    (setf (ashly--connection-reached connection) nil)
    (ashly--sticker-show sticker)))

(defun ashly--debug-end (connection level)
  "Drop LEVEL and those above it from CONNECTION's debugger.
The level below shows again, or the buffer goes and the windows come back
as they were when the first level stopped."
  (setf (ashly--connection-levels connection)
        (seq-drop-while (lambda (stopped) (>= (car stopped) level)) (ashly--connection-levels connection)))
  (if (ashly--connection-levels connection)
      (ashly--debugger-show connection)
    (let ((buffer (ashly--connection-debugger connection))
          (windows (ashly--connection-windows connection)))
      (setf (ashly--connection-windows connection) nil)
      (when (buffer-live-p buffer)
        (kill-buffer buffer))
      (when windows
        (set-window-configuration windows)))))

(defun ashly--debugger-show (connection)
  "Show the innermost level stopped in CONNECTION's debugger."
  (pcase-let ((`(,level ,error ,restarts ,frames ,left) (car (ashly--connection-levels connection))))
    (with-current-buffer (ashly--debugger-buffer connection)
      (let ((inhibit-read-only t))
        (erase-buffer)
        (insert (propertize (format "Level %d" level) 'face 'bold) "\n"
                (propertize error 'face 'ashly-repl-error-face) "\n\nRestarts:\n")
        (seq-do-indexed
         (pcase-lambda (`(,name ,said) number)
           (insert (format "%3d: " number))
           (insert-text-button (format "[%s]" name) 'action (lambda (_) (ashly-debugger-restart number))
                               'follow-link t 'help-echo "RET: choose this restart")
           (insert " " said "\n"))
         restarts)
        (insert "\nBacktrace:\n")
        (ashly--debugger-frames frames left)
        (goto-char (point-min))
        (when-let* ((first (text-property-any (point-min) (point-max) 'ashly-frame 0)))
          (goto-char first))))))

(defun ashly--debugger-frames (frames left)
  "Insert FRAMES, each a button showing its details, then one fetching LEFT more."
  (pcase-dolist (`(,number ,call) frames)
    (let ((start (point)))
      (insert (format "%3d: " number))
      (insert-text-button call 'action (lambda (_) (ashly-debugger-toggle-details number))
                          'follow-link t 'help-echo "RET: show or hide the frame's place and variables")
      (insert "\n")
      (put-text-property start (point) 'ashly-frame number)))
  (when (> left 0)
    (insert-text-button (format "more, %d left" left) 'action #'ashly--debugger-more 'follow-link t
                        'help-echo "RET: show the next frames")
    (insert "\n")))

(defun ashly--debugger-live ()
  "The current debugger's connection and its innermost level, or an error."
  (let ((connection ashly--debugger-connection))
    (unless (and connection (memq connection ashly--connections))
      (user-error "This debugger's ashly has ended"))
    (unless (ashly--connection-levels connection)
      (user-error "Nothing is stopped"))
    (cons connection (car (ashly--connection-levels connection)))))

(defun ashly--debugger-more (button)
  "Replace BUTTON with the next frames of the level it ends."
  (pcase-let* ((`(,connection ,level . ,_) (ashly--debugger-live))
               (buffer (current-buffer))
               (start (copy-marker (button-start button)))
               (from (1+ (ashly--debugger-last-number))))
    (ashly--send connection (list :debug-frames level from)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (pcase-let ((`(,frames ,left) value))
                       (with-current-buffer buffer
                         (let ((inhibit-read-only t))
                           (save-excursion
                             (goto-char start)
                             (delete-region start (line-beginning-position 2))
                             (ashly--debugger-frames frames left))))))))))

(defun ashly--debugger-last-number ()
  "The number of the last frame the debugger shows."
  (let ((at (point-max))
        number)
    (while (and (not number) (> at (point-min)))
      (setq at (1- at)
            number (get-text-property at 'ashly-frame)))
    (or number -1)))

(defun ashly--debugger-frame-at (&optional position)
  "The number of the frame at POSITION or point, or an error when there is none."
  (or (get-text-property (or position (point)) 'ashly-frame)
      (user-error "No frame at point")))

(defun ashly--debugger-frame-start (number)
  "Where frame NUMBER's line starts, or nil."
  (let ((at (point-min))
        found)
    (while (and (not found) (setq at (text-property-not-all at (point-max) 'ashly-frame nil)))
      (if (and (eql (get-text-property at 'ashly-frame) number) (not (get-text-property at 'ashly-details)))
          (setq found at)
        (setq at (or (next-single-property-change at 'ashly-frame) (point-max)))))
    found))

(defun ashly--debugger-details-end (start)
  "Where the details below the frame line at START end, or nil when none show."
  (let ((line (save-excursion (goto-char start) (line-beginning-position 2))))
    (when (and (< line (point-max)) (get-text-property line 'ashly-details))
      (or (next-single-property-change line 'ashly-details) (point-max)))))

(defun ashly-debugger-toggle-details (&optional number)
  "Show or hide the place and variables of frame NUMBER or the frame at point."
  (interactive)
  (pcase-let* ((`(,connection ,level . ,_) (ashly--debugger-live))
               (number (or number (ashly--debugger-frame-at)))
               (start (ashly--debugger-frame-start number))
               (buffer (current-buffer)))
    (if-let* ((end (ashly--debugger-details-end start)))
        (let ((inhibit-read-only t))
          (delete-region (save-excursion (goto-char start) (line-beginning-position 2)) end))
      (ashly--send connection (list :debug-frame level number)
                   (lambda (ok value)
                     (if (not ok)
                         (ashly--report nil value)
                       (with-current-buffer buffer
                         (ashly--debugger-insert-details connection level number value))))))))

(defun ashly--debugger-insert-details (connection level number details)
  "Insert DETAILS, the place and variables of frame NUMBER at LEVEL of CONNECTION."
  (pcase-let ((`(,place ,variables) details)
              (inhibit-read-only t))
    (when-let* ((start (ashly--debugger-frame-start number))
                ((not (ashly--debugger-details-end start))))
      (save-excursion
        (goto-char start)
        (forward-line 1)
        (let ((from (point)))
          (insert "      " (propertize "place" 'face 'font-lock-keyword-face) ": "
                  (ashly--debugger-place place) "\n")
          (if (null variables)
              (insert "      " (propertize "no variables" 'face 'font-lock-comment-face) "\n")
            (pcase-dolist (`(,name ,text ,opens) variables)
              (insert "      " (propertize name 'face 'font-lock-variable-name-face) " = ")
              (if (integerp opens)
                  (insert-text-button text 'action (lambda (_) (ashly--inspect connection
                                                                               (list :debug-inspect-variable level number opens)))
                                      'follow-link t 'help-echo "RET: inspect")
                (insert (propertize text 'face 'font-lock-comment-face)))
              (insert "\n")))
          (add-text-properties from (point) (list 'ashly-details t 'ashly-frame number 'ashly-place place)))))))

(defun ashly--debugger-place (place)
  "PLACE, a frame's place as the server sends it, written for its details."
  (pcase place
    (`(:file ,path ,line ,column) (format "%s:%d:%d" path line column))
    (`(:prompt ,module ,line ,column) (format "an entry in %s, %d:%d" (ashly--shown-module module) line column))
    (`(:core ,module ,line ,column) (format "%s:%d:%d" module line column))
    (_ "written in Rust")))

(defun ashly--debugger-move (step)
  "Move point to the frame STEP frames on, or say there is none."
  (let* ((number (+ (or (get-text-property (point) 'ashly-frame) (if (> step 0) -1 (1+ (ashly--debugger-last-number))))
                    step))
         (start (and (>= number 0) (ashly--debugger-frame-start number))))
    (unless start
      (user-error "No frame %s" (if (> step 0) "below" "above")))
    (goto-char start)
    (skip-chars-forward " 0-9:")
    number))

(defun ashly-debugger-next-frame ()
  "Move to the frame below the one at point."
  (interactive)
  (ashly--debugger-move 1))

(defun ashly-debugger-previous-frame ()
  "Move to the frame above the one at point."
  (interactive)
  (ashly--debugger-move -1))

(defun ashly--debugger-details-move (step)
  "Move STEP frames on, hiding the details of the frame left for those reached."
  (let ((left (get-text-property (point) 'ashly-frame)))
    (when left
      (when-let* ((start (ashly--debugger-frame-start left))
                  (end (ashly--debugger-details-end start))
                  (inhibit-read-only t))
        (delete-region (save-excursion (goto-char start) (line-beginning-position 2)) end)))
    (ashly-debugger-toggle-details (ashly--debugger-move step))))

(defun ashly-debugger-details-down ()
  "Move to the frame below, showing its details in place of those left."
  (interactive)
  (ashly--debugger-details-move 1))

(defun ashly-debugger-details-up ()
  "Move to the frame above, showing its details in place of those left."
  (interactive)
  (ashly--debugger-details-move -1))

(defun ashly-debugger-first-frame ()
  "Move to the innermost frame."
  (interactive)
  (goto-char (or (ashly--debugger-frame-start 0) (point)))
  (skip-chars-forward " 0-9:"))

(defun ashly-debugger-last-frame ()
  "Move to the outermost frame shown."
  (interactive)
  (goto-char (or (ashly--debugger-frame-start (ashly--debugger-last-number)) (point)))
  (skip-chars-forward " 0-9:"))

(defun ashly-debugger-restart (number)
  "Make restart NUMBER of the innermost level, by default the digit typed.
A restart that calls another function asks for the form giving it."
  (interactive (list (- last-command-event ?0)))
  (pcase-let* ((`(,connection ,level ,_ ,restarts . ,_) (ashly--debugger-live))
               (restart (or (nth number restarts) (user-error "No restart %d" number))))
    (ashly--send connection
                 (if (equal (car restart) "use")
                     (list :debug-restart level number (read-string (format "%s: " (cadr restart))))
                   (list :debug-restart level number))
                 (lambda (ok value)
                   (unless ok
                     (ashly--report nil value))))))

(defun ashly--debugger-named (name)
  "The number of the innermost level's restart NAME, or nil."
  (pcase-let ((`(,_ ,_ ,_ ,restarts . ,_) (ashly--debugger-live)))
    (seq-position restarts name (lambda (restart wanted) (equal (car restart) wanted)))))

(defun ashly-debugger-abort ()
  "Let the error go on, back to the level below or the top level."
  (interactive)
  (ashly-debugger-restart (ashly--debugger-named "abort")))

(defun ashly-debugger-continue ()
  "Go on from where a stop from `C-c C-c' was noticed."
  (interactive)
  (ashly-debugger-restart (or (ashly--debugger-named "continue") (user-error "No stop to continue from"))))

(defun ashly-debugger-quit ()
  "Abort every level stopped, the innermost first."
  (interactive)
  (pcase-let ((`(,connection . ,_) (ashly--debugger-live)))
    (ashly--send connection (list :debug-quit) #'ignore)))

(defun ashly-debugger-inspect-error ()
  "Inspect the table of the error that stopped the innermost level."
  (interactive)
  (pcase-let ((`(,connection ,level . ,_) (ashly--debugger-live)))
    (ashly--inspect connection (list :debug-inspect-error level))))

(defun ashly--debugger-form (prompt)
  "Read a form's text with PROMPT and the frame at point."
  (let ((number (ashly--debugger-frame-at)))
    (cons number (read-string (format prompt number)))))

(defun ashly-debugger-eval (text &optional number)
  "Run TEXT in frame NUMBER or the frame at point, its value in the echo area."
  (interactive (pcase-let ((`(,number . ,text) (ashly--debugger-form "Run in frame %d: "))) (list text number)))
  (pcase-let ((`(,connection ,level . ,_) (ashly--debugger-live)))
    (ashly--send connection (list :debug-eval level (or number (ashly--debugger-frame-at)) text) #'ashly--report)))

(defun ashly-debugger-pprint-eval (text &optional number)
  "Run TEXT in frame NUMBER or the frame at point, its value in a buffer."
  (interactive (pcase-let ((`(,number . ,text) (ashly--debugger-form "Run in frame %d: "))) (list text number)))
  (pcase-let ((`(,connection ,level . ,_) (ashly--debugger-live)))
    (ashly--send connection (list :debug-eval level (or number (ashly--debugger-frame-at)) text)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (with-current-buffer (get-buffer-create "*ashly value*")
                       (let ((inhibit-read-only t))
                         (erase-buffer)
                         (insert value)
                         (unless (derived-mode-p 'ashly-mode)
                           (ashly-mode))
                         (setq buffer-read-only t)
                         (goto-char (point-min)))
                       (display-buffer (current-buffer))))))))

(defun ashly-debugger-inspect (text &optional number)
  "Inspect the value of TEXT run in frame NUMBER, or the frame at point."
  (interactive (pcase-let ((`(,number . ,text) (ashly--debugger-form "Inspect in frame %d: "))) (list text number)))
  (pcase-let ((`(,connection ,level . ,_) (ashly--debugger-live)))
    (ashly--inspect connection (list :debug-inspect level (or number (ashly--debugger-frame-at)) text) t)))

(defun ashly-debugger-retry (&optional number)
  "Call frame NUMBER's function, or that of the frame at point, again."
  (interactive)
  (pcase-let ((`(,connection ,level . ,_) (ashly--debugger-live))
              (number (or number (ashly--debugger-frame-at))))
    (ashly--send connection (list :debug-retry level number)
                 (lambda (ok _)
                   (unless ok
                     (message "%s" (propertize (format "Frame %d cannot be retried" number) 'face 'error)))))))

(defun ashly-debugger-return (text &optional number)
  "Return TEXT's value, run in frame NUMBER or the frame at point, from that frame."
  (interactive (pcase-let ((`(,number . ,text) (ashly--debugger-form "Return from frame %d the value of: ")))
                 (list text number)))
  (pcase-let ((`(,connection ,level . ,_) (ashly--debugger-live)))
    (ashly--send connection (list :debug-return level (or number (ashly--debugger-frame-at)) text)
                 (lambda (ok value)
                   (unless ok
                     (ashly--report nil value))))))

(defun ashly-debugger-show-source ()
  "Show the place of the frame at point in its file."
  (interactive)
  (pcase-let* ((`(,connection ,level . ,_) (ashly--debugger-live))
               (number (ashly--debugger-frame-at))
               (place (or (get-text-property (point) 'ashly-place)
                          (car (ashly--request connection (list :debug-frame level number))))))
    (pcase place
      (`(:file ,path ,line ,column) (ashly--inspector-visit connection path line column))
      (`(:core ,module ,line ,column)
       (let ((location (ashly--core-location connection module line column)))
         (pop-to-buffer (marker-buffer (xref-location-marker location)))
         (goto-char (xref-location-marker location))))
      (`(:prompt ,module ,line ,column)
       (message "Frame %d is in an entry in %s, %d:%d" number (ashly--shown-module module) line column))
      (_ (message "Frame %d is written in Rust" number)))))

;;;; Tracing

(defvar-local ashly--trace-connection nil
  "The connection whose traced calls a trace buffer shows.")

(defvar-local ashly--trace-depths nil
  "The depth in the tree of each entry a trace buffer has shown, by its number.")

(defvar ashly-trace-mode-map
  (let ((map (make-sparse-keymap)))
    (define-key map (kbd "g") #'ashly-trace-refresh)
    (define-key map (kbd "C-k") #'ashly-trace-clear)
    (define-key map (kbd "q") #'quit-window)
    (define-key map (kbd "TAB") #'forward-button)
    (define-key map (kbd "<backtab>") #'backward-button)
    map)
  "Keys of the ashly trace buffer, SLY's trace dialog's.")

(define-derived-mode ashly-trace-mode special-mode "ashly trace"
  "Browse the recorded calls of a running ashly's traced functions as a tree.
\\{ashly-trace-mode-map}"
  (setq-local truncate-lines t)
  (setq-local revert-buffer-function (lambda (&rest _) (ashly-trace-refresh))))

(defun ashly--trace-buffer (connection)
  "CONNECTION's trace buffer, made when it has none."
  (let ((buffer (ashly--connection-trace connection)))
    (unless (buffer-live-p buffer)
      (setq buffer (get-buffer-create
                    (format "*ashly trace %s*"
                            (file-name-nondirectory (directory-file-name (ashly--connection-root connection))))))
      (with-current-buffer buffer
        (ashly-trace-mode)
        (setq ashly--trace-connection connection)
        (ashly--trace-empty))
      (setf (ashly--connection-trace connection) buffer))
    buffer))

(defun ashly--trace-empty ()
  "Empty the current trace buffer of its entries."
  (let ((inhibit-read-only t))
    (erase-buffer)
    (insert (propertize "Traced: " 'face 'bold) "\n" (propertize "Entries: " 'face 'bold) "0\n\n")
    (setq ashly--trace-depths (make-hash-table))))

(defun ashly--trace-live ()
  "The connection of the current trace buffer, or an error when it has ended."
  (let ((connection ashly--trace-connection))
    (unless (and connection (memq connection ashly--connections))
      (user-error "This trace's ashly has ended"))
    connection))

(defun ashly--trace-after (connection)
  "Read CONNECTION's entries afresh when its trace buffer shows in a window."
  (when-let* ((buffer (ashly--connection-trace connection))
              ((buffer-live-p buffer))
              ((get-buffer-window buffer t))
              ((memq connection ashly--connections)))
    (with-current-buffer buffer
      (ashly-trace-refresh))))

(defun ashly--trace-entry-start (number)
  "Where entry NUMBER's line starts, or nil."
  (let ((at (point-min))
        found)
    (while (and (not found) (setq at (text-property-not-all at (point-max) 'ashly-entry nil)))
      (if (and (eql (get-text-property at 'ashly-entry) number) (not (get-text-property at 'ashly-details)))
          (setq found at)
        (setq at (or (next-single-property-change at 'ashly-entry) (point-max)))))
    found))

(defun ashly--trace-from ()
  "The number of the first entry to read afresh.
It is the first entry still running, else the one after the last shown."
  (let ((at (point-min))
        (next 0)
        running)
    (while (and (not running) (setq at (text-property-not-all at (point-max) 'ashly-entry nil)))
      (let ((number (get-text-property at 'ashly-entry)))
        (if (and (eq (get-text-property at 'ashly-end) :running) (not (get-text-property at 'ashly-details)))
            (setq running number)
          (setq next (max next (1+ number)))
          (setq at (or (next-single-property-change at 'ashly-entry) (point-max))))))
    (or running next)))

(defun ashly-trace-refresh ()
  "Read the traced functions and the entries afresh.
The entries are read from the first still running, else after the last."
  (interactive)
  (let ((connection (ashly--trace-live))
        (buffer (current-buffer))
        (from (ashly--trace-from)))
    (ashly--send connection (list :trace-entries from)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (when (buffer-live-p buffer)
                       (with-current-buffer buffer
                         (ashly--trace-show connection from value))))))))

(defun ashly--trace-show (connection from page)
  "Show PAGE of CONNECTION's entries from entry FROM.
They replace the entries shown from FROM on, and the header is read afresh."
  (pcase-let ((`(,traced ,stopped ,entries ,left) page)
              (inhibit-read-only t))
    (save-excursion
      (goto-char (point-min))
      (delete-region (point) (line-beginning-position 3))
      (insert (propertize "Traced: " 'face 'bold))
      (if (null traced)
          (insert (propertize "nothing" 'face 'font-lock-comment-face))
        (pcase-dolist (`(,name ,module) traced)
          (insert-text-button name 'action (lambda (_) (ashly--untrace connection module name))
                              'follow-link t 'help-echo (format "RET: untrace %s of %s" name (ashly--shown-module module)))
          (insert " ")))
      (insert "\n" (propertize "Entries: " 'face 'bold) (number-to-string (+ from (length entries) left))
              (if (eq stopped t) (propertize ", recording stopped" 'face 'warning) "")
              "\n")
      (delete-region (or (ashly--trace-entry-start from)
                         (text-property-any (point-min) (point-max) 'ashly-more t)
                         (point-max))
                     (point-max))
      (goto-char (point-max))
      (ashly--trace-entries entries left))))

(defun ashly--trace-entries (entries left)
  "Insert ENTRIES, then a button fetching the LEFT after them."
  (pcase-dolist (`(,number ,parent ,call ,end) entries)
    (let ((depth (if parent (1+ (gethash parent ashly--trace-depths 0)) 0))
          (start (point)))
      (puthash number depth ashly--trace-depths)
      (insert (format "%5d " number) (make-string (* 2 depth) ?\s))
      (insert-text-button call 'action (lambda (_) (ashly-trace-toggle-details number))
                          'follow-link t 'help-echo "RET: show or hide the entry's place, arguments and value")
      (insert " => " (pcase end
                       (:running (propertize "running" 'face 'font-lock-comment-face))
                       (:left (propertize "left" 'face 'font-lock-comment-face))
                       (_ end))
              "\n")
      (add-text-properties start (point) (list 'ashly-entry number 'ashly-end end))))
  (when (> left 0)
    (let ((start (point)))
      (insert-text-button (format "more, %d left" left) 'action #'ashly--trace-more 'follow-link t
                          'help-echo "RET: show the next entries")
      (insert "\n")
      (put-text-property start (point) 'ashly-more t))))

(defun ashly--trace-more (button)
  "Replace BUTTON with the next entries."
  (let ((connection (ashly--trace-live))
        (buffer (current-buffer))
        (start (copy-marker (button-start button)))
        (from (ashly--trace-from)))
    (ashly--send connection (list :trace-entries from)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (with-current-buffer buffer
                       (let ((inhibit-read-only t))
                         (save-excursion
                           (goto-char start)
                           (delete-region start (line-beginning-position 2))
                           (ashly--trace-entries (nth 2 value) (nth 3 value))))))))))

(defun ashly-trace-toggle-details (number)
  "Show or hide the place, arguments and value of entry NUMBER."
  (let* ((connection (ashly--trace-live))
         (start (or (ashly--trace-entry-start number) (user-error "No entry %d" number)))
         (line (save-excursion (goto-char start) (line-beginning-position 2)))
         (buffer (current-buffer)))
    (if (and (< line (point-max)) (get-text-property line 'ashly-details))
        (let ((inhibit-read-only t))
          (delete-region line (or (next-single-property-change line 'ashly-details) (point-max))))
      (ashly--send connection (list :trace-entry number)
                   (lambda (ok value)
                     (if (not ok)
                         (ashly--report nil value)
                       (with-current-buffer buffer
                         (ashly--trace-insert-details connection number value))))))))

(defun ashly--trace-insert-details (connection number details)
  "Insert DETAILS of CONNECTION's entry NUMBER below its line.
DETAILS are its place and arguments, and its value follows them."
  (pcase-let ((`(,place ,arguments) details)
              (inhibit-read-only t))
    (when-let* ((start (ashly--trace-entry-start number))
                (line (save-excursion (goto-char start) (line-beginning-position 2)))
                ((not (and (< line (point-max)) (get-text-property line 'ashly-details)))))
      (let ((end (get-text-property start 'ashly-end))
            (indent (make-string (+ 8 (* 2 (gethash number ashly--trace-depths 0))) ?\s)))
        (save-excursion
          (goto-char line)
          (insert indent (propertize "place" 'face 'font-lock-keyword-face) ": ")
          (insert-text-button (ashly--debugger-place place) 'action (lambda (_) (ashly--trace-visit connection place))
                              'follow-link t 'help-echo "RET: go to the definition")
          (insert "\n")
          (seq-do-indexed
           (lambda (text at)
             (insert indent "> ")
             (insert-text-button text 'action (lambda (_) (ashly--inspect connection (list :trace-inspect number at)))
                                 'follow-link t 'help-echo "RET: inspect")
             (insert "\n"))
           arguments)
          (when (stringp end)
            (insert indent "< ")
            (insert-text-button end 'action (lambda (_) (ashly--inspect connection (list :trace-inspect-value number)))
                                'follow-link t 'help-echo "RET: inspect")
            (insert "\n"))
          (add-text-properties line (point) (list 'ashly-details t 'ashly-entry number)))))))

(defun ashly--trace-visit (connection place)
  "Go to PLACE, an entry's place as CONNECTION's server sends it."
  (pcase place
    (`(:file ,path ,line ,column) (ashly--inspector-visit connection path line column))
    (`(:core ,module ,line ,column)
     (let ((location (ashly--core-location connection module line column)))
       (pop-to-buffer (marker-buffer (xref-location-marker location)))
       (goto-char (xref-location-marker location))))
    (`(:prompt ,module ,line ,column)
     (message "It was defined in an entry in %s, %d:%d" (ashly--shown-module module) line column))
    (_ (message "It is written in Rust"))))

(defun ashly-trace-clear ()
  "Clear the entries recorded so far, numbering them from 0 again."
  (interactive)
  (let ((connection (ashly--trace-live))
        (buffer (current-buffer)))
    (ashly--send connection (list :trace-clear)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (with-current-buffer buffer
                       (ashly--trace-empty)
                       (ashly-trace-refresh)))))))

(defun ashly--untrace (connection module name)
  "Untrace NAME of MODULE in CONNECTION's ashly."
  (ashly--send connection (list :trace module name)
               (lambda (ok value)
                 (cond ((not ok) (ashly--report nil value))
                       (value (ashly--send connection (list :trace module name) #'ignore)))
                 (ashly--trace-traced connection))))

(defun ashly--trace-traced (connection)
  "Show what CONNECTION traces in its trace buffer, when it has one."
  (when-let* ((buffer (ashly--connection-trace connection))
              ((buffer-live-p buffer)))
    (with-current-buffer buffer
      (ashly-trace-refresh))))

(defun ashly-toggle-trace (name)
  "Trace the function NAME, or untrace it when it is traced.
NAME is read as the buffer's module reads it, the name at point offered."
  (interactive
   (let ((at (thing-at-point 'symbol t)))
     (list (read-string (format-prompt "Trace or untrace" at) nil nil at))))
  (let ((connection (ashly--live-connection)))
    (ashly--send connection (list :trace (ashly--module connection) name)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (message "%s is %s" name (if value "traced" "untraced"))
                     (ashly--trace-traced connection))))))

(defun ashly-untrace-all ()
  "Untrace every function."
  (interactive)
  (let ((connection (ashly--live-connection)))
    (ashly--send connection (list :untrace-all)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (message "Nothing is traced")
                     (ashly--trace-traced connection))))))

(defun ashly-show-trace ()
  "Show the trace buffer of the current project's ashly, its entries read afresh."
  (interactive)
  (let ((buffer (ashly--trace-buffer (ashly--live-connection))))
    (pop-to-buffer buffer)
    (with-current-buffer buffer
      (ashly-trace-refresh))))

;;;; Profiling

(defvar-local ashly--profile-connection nil
  "The connection whose profile a profile buffer shows.")

(defvar ashly-profile-mode-map
  (let ((map (make-sparse-keymap)))
    (define-key map (kbd "g") #'ashly-profile-refresh)
    (define-key map (kbd "C-k") #'ashly-profile-clear)
    (define-key map (kbd "q") #'quit-window)
    (define-key map (kbd "TAB") #'forward-button)
    (define-key map (kbd "<backtab>") #'backward-button)
    map)
  "Keys of the ashly profile buffer, the trace buffer's.")

(define-derived-mode ashly-profile-mode special-mode "ashly profile"
  "Show where a running ashly's time went and what each function made.
\\{ashly-profile-mode-map}"
  (setq-local truncate-lines t)
  (setq-local revert-buffer-function (lambda (&rest _) (ashly-profile-refresh))))

(defun ashly--profile-buffer (connection)
  "CONNECTION's profile buffer, made when it has none."
  (let ((buffer (ashly--connection-profile connection)))
    (unless (buffer-live-p buffer)
      (setq buffer (get-buffer-create
                    (format "*ashly profile %s*"
                            (file-name-nondirectory (directory-file-name (ashly--connection-root connection))))))
      (with-current-buffer buffer
        (ashly-profile-mode)
        (setq ashly--profile-connection connection))
      (setf (ashly--connection-profile connection) buffer))
    buffer))

(defun ashly--profile-live ()
  "The connection of the current profile buffer, or an error when it has ended."
  (let ((connection ashly--profile-connection))
    (unless (and connection (memq connection ashly--connections))
      (user-error "This profile's ashly has ended"))
    connection))

(defun ashly--profile-after (connection)
  "Read CONNECTION's profile afresh when its profile buffer shows in a window."
  (when-let* ((buffer (ashly--connection-profile connection))
              ((buffer-live-p buffer))
              ((get-buffer-window buffer t))
              ((memq connection ashly--connections)))
    (with-current-buffer buffer
      (ashly-profile-refresh))))

(defun ashly-profile-refresh ()
  "Read the profile afresh."
  (interactive)
  (let ((connection (ashly--profile-live))
        (buffer (current-buffer)))
    (ashly--send connection (list :profile-report)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (when (buffer-live-p buffer)
                       (with-current-buffer buffer
                         (ashly--profile-show connection value))))))))

(defun ashly--profile-milliseconds (microseconds)
  "MICROSECONDS as whole milliseconds, grouped by thousands."
  (ashly--profile-thousands (/ (+ microseconds 500) 1000)))

(defun ashly--profile-thousands (number)
  "NUMBER written with commas between its thousands."
  (let ((digits (number-to-string number))
        (grouped ""))
    (while (> (length digits) 3)
      (setq grouped (concat "," (substring digits -3) grouped)
            digits (substring digits 0 -3)))
    (concat digits grouped)))

(defun ashly--profile-percent (part whole)
  "PART of WHOLE as a percent with one decimal."
  (if (zerop whole)
      "0.0%"
    (let ((tenths (/ (+ (* part 1000) (/ whole 2)) whole)))
      (format "%d.%d%%" (/ tenths 10) (% tenths 10)))))

(defun ashly--profile-table (headers rows numbers)
  "Insert ROWS under HEADERS, the first NUMBERS columns right-aligned.
A cell is a string or a cons of its text and the place its button goes to."
  (let* ((text (lambda (cell) (if (consp cell) (car cell) cell)))
         (widths (apply #'cl-mapcar
                        (lambda (&rest cells) (apply #'max (mapcar (lambda (cell) (string-width (funcall text cell))) cells)))
                        headers rows))
         (last (1- (length headers))))
    (dolist (row (cons (mapcar (lambda (header) (propertize header 'face 'bold)) headers) rows))
      (cl-loop for cell in row
               for width in widths
               for column from 0
               do (let* ((shown (funcall text cell))
                         (pad (make-string (- width (string-width shown)) ?\s)))
                    (when (< column numbers) (insert pad))
                    (if (consp cell)
                        (let ((place (cdr cell))
                              (connection ashly--profile-connection))
                          (insert-text-button shown 'action (lambda (_) (ashly--trace-visit connection place))
                                              'follow-link t 'help-echo "RET: go to the definition"))
                      (insert shown))
                    (when (and (>= column numbers) (< column last)) (insert pad))
                    (when (< column last) (insert "  "))))
      (insert "\n"))))

(defun ashly--profile-show (connection report)
  "Show REPORT, CONNECTION's profile as the server sends it."
  (pcase-let ((`(,on ,stopped ,time ,functions) report)
              (inhibit-read-only t)
              (line (line-number-at-pos)))
    (erase-buffer)
    (setq ashly--profile-connection connection)
    (insert (propertize "Profiling is " 'face 'bold) (if on "on" "off") "\n\n")
    (insert (ashly--profile-milliseconds time) " ms profiled"
            (if (eq stopped t) (propertize " before sampling stopped" 'face 'warning) "") "\n")
    (let ((named (lambda (name place) (if (equal place '(:core)) name (cons name place))))
          timed made)
      (pcase-dolist (`(,name ,place ,own ,total ,kinds) functions)
        (when (> total 0)
          (push (list (ashly--profile-milliseconds own) (ashly--profile-percent own time)
                      (ashly--profile-milliseconds total) (ashly--profile-percent total time)
                      (funcall named name place) (ashly--debugger-place place))
                timed))
        (pcase-dolist (`(,kind ,count) kinds)
          (push (list count (substring (symbol-name kind) 1) name (funcall named name place) (ashly--debugger-place place))
                made)))
      (when timed
        (ashly--profile-table '("own ms" "own %" "total ms" "total %" "function" "place") (nreverse timed) 4))
      (when made
        (setq made (sort made (lambda (left right)
                                (or (> (car left) (car right))
                                    (and (= (car left) (car right))
                                         (or (string< (nth 2 left) (nth 2 right))
                                             (and (string= (nth 2 left) (nth 2 right))
                                                  (string< (nth 1 left) (nth 1 right)))))))))
        (insert "\n")
        (ashly--profile-table '("count" "kind" "function" "place")
                              (mapcar (lambda (row) (list (ashly--profile-thousands (car row)) (nth 1 row) (nth 3 row) (nth 4 row)))
                                      made)
                              1)))
    (goto-char (point-min))
    (forward-line (1- line))))

(defun ashly-profile-clear ()
  "Clear the profile, so it starts again from nothing."
  (interactive)
  (let ((connection (ashly--profile-live))
        (buffer (current-buffer)))
    (ashly--send connection (list :profile-clear)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (with-current-buffer buffer
                       (ashly-profile-refresh)))))))

(defun ashly-toggle-profiling ()
  "Turn profiling on in the current project's ashly, or off when it is on."
  (interactive)
  (let ((connection (ashly--live-connection)))
    (ashly--send connection (list :profile)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (message "Profiling is %s" (if value "on" "off"))
                     (when-let* ((buffer (ashly--connection-profile connection))
                                 ((buffer-live-p buffer)))
                       (with-current-buffer buffer
                         (ashly-profile-refresh))))))))

(defun ashly-show-profile ()
  "Show the profile buffer of the current project's ashly, read afresh."
  (interactive)
  (let ((buffer (ashly--profile-buffer (ashly--live-connection))))
    (pop-to-buffer buffer)
    (with-current-buffer buffer
      (ashly-profile-refresh))))

(defun ashly-write-flame-graph (file)
  "Write the flame graph of the current project's ashly to FILE, as folded stacks."
  (interactive (list (read-file-name "Write flame graph to: " nil nil nil "profile.folded")))
  (let ((connection (ashly--live-connection))
        (file (expand-file-name file)))
    (ashly--send connection (list :profile-flame)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (let ((coding-system-for-write 'utf-8-unix))
                       (write-region value nil file nil 'silent))
                     (message "Wrote %s" (abbreviate-file-name file)))))))

;;;; Stickers

(defface ashly-sticker-placed-face
  '((((background dark)) :background "light grey" :foreground "black")
    (t :background "light grey"))
  "Face of a sticker not armed, as SLY's `sly-stickers-placed-face'.")

(defface ashly-sticker-armed-face '((t :inherit hi-blue))
  "Face of an armed sticker whose recordings are not yet fetched.")

(defface ashly-sticker-recordings-face '((t :inherit hi-green))
  "Face of an armed sticker with recordings.")

(defface ashly-sticker-empty-face '((t :inherit hi-pink))
  "Face of an armed sticker with no recordings.")

(defface ashly-sticker-left-face '((t :strike-through t :inherit ashly-sticker-empty-face))
  "Face of a sticker whose newest recording is of its form left early.")

(defconst ashly--sticker-levels 4
  "The nesting at which a sticker's color is darkest.")

(defvar ashly--sticker-count 0
  "The number the last sticker placed took.")

(defvar ashly--stickers (make-hash-table)
  "Each sticker placed, an overlay, by its number.")

(defun ashly--sticker-p (overlay)
  "Whether OVERLAY is a sticker."
  (overlay-get overlay 'ashly-sticker))

(defun ashly--stickers-in (start end)
  "The stickers wholly from START to END, by where they start."
  (sort (seq-filter (lambda (overlay)
                      (and (ashly--sticker-p overlay)
                           (>= (overlay-start overlay) start)
                           (<= (overlay-end overlay) end)))
                    (overlays-in start end))
        (lambda (left right) (< (overlay-start left) (overlay-start right)))))

(defun ashly--sticker-place (sticker)
  "STICKER's number and the line and column where its form starts."
  (save-excursion
    (goto-char (overlay-start sticker))
    (list (overlay-get sticker 'ashly-sticker) (line-number-at-pos nil t) (1+ (current-column)))))

(defun ashly--stuck (connection request start end &optional note)
  "REQUEST, loading or compiling the text from START to END, with its stickers.
The stickers are added as its last argument and await the numbers that
arm, which CONNECTION reports for the request about to be sent.  NOTE has
`ashly--run' say how many did not arm.  REQUEST goes unchanged when the
text holds none."
  (let ((stickers (ashly--stickers-in start end)))
    (if (null stickers)
        request
      (puthash (1+ (ashly--connection-next connection)) (cons note stickers) (ashly--connection-arming connection))
      (append request (list (mapcar #'ashly--sticker-place stickers))))))

(defun ashly--armed (connection id armed)
  "Arm the stickers request ID of CONNECTION carried whose numbers are ARMED."
  (pcase (gethash id (ashly--connection-arming connection))
    (`(,note . ,stickers)
     (remhash id (ashly--connection-arming connection))
     (dolist (sticker stickers)
       (when (overlay-buffer sticker)
         (overlay-put sticker 'ashly-recorded nil)
         (overlay-put sticker 'ashly-connection (and (memq (overlay-get sticker 'ashly-sticker) armed) connection))
         (ashly--sticker-paint sticker)))
     (let ((missed (seq-count (lambda (sticker) (not (overlay-get sticker 'ashly-connection))) stickers)))
       (when (and note (> missed 0))
         (puthash id missed (ashly--connection-unarmed connection)))))))

(defun ashly--sticker-said (sticker)
  "What STICKER's tooltip and the echo area say of it."
  (let ((number (overlay-get sticker 'ashly-sticker)))
    (pcase (overlay-get sticker 'ashly-recorded)
      ((guard (not (overlay-get sticker 'ashly-connection))) (format "Sticker %d is not armed" number))
      ('nil (format "Sticker %d is armed" number))
      (`(0 . ,_) (format "Sticker %d has no recordings" number))
      (`(,count ,_ ,value)
       (format "Sticker %d has %d recording%s, the newest %s" number count (if (= count 1) "" "s")
               (if (eq value :left) "left" value))))))

(defun ashly--sticker-paint (sticker)
  "Give STICKER the face and tooltip its state calls for, darker as it nests."
  (let* ((face (pcase (overlay-get sticker 'ashly-recorded)
                 ((guard (not (overlay-get sticker 'ashly-connection))) 'ashly-sticker-placed-face)
                 ('nil 'ashly-sticker-armed-face)
                 (`(0 . ,_) 'ashly-sticker-empty-face)
                 (`(,_ ,_ :left) 'ashly-sticker-left-face)
                 (_ 'ashly-sticker-recordings-face)))
         (level (or (overlay-get sticker 'priority) 0))
         (color (face-attribute face :background nil t))
         (darker (and (stringp color) (color-defined-p color)
                      (color-darken-name color (* 25 (/ (min level ashly--sticker-levels)
                                                        (float ashly--sticker-levels)))))))
    (overlay-put sticker 'face (if darker `(:inherit ,face :background ,darker) face))
    (overlay-put sticker 'help-echo (ashly--sticker-said sticker))))

(defun ashly--stickers-relevel ()
  "Set each sticker's level in the buffer to the number of stickers around it."
  (let ((stickers (ashly--stickers-in (point-min) (point-max))))
    (dolist (sticker stickers)
      (overlay-put sticker 'priority
                   (seq-count (lambda (other)
                                (and (not (eq other sticker))
                                     (<= (overlay-start other) (overlay-start sticker))
                                     (>= (overlay-end other) (overlay-end sticker))))
                              stickers))
      (ashly--sticker-paint sticker))))

(defun ashly--sticker-remove (sticker)
  "Remove STICKER, dropping it from the process that armed it."
  (let ((number (overlay-get sticker 'ashly-sticker))
        (connection (overlay-get sticker 'ashly-connection))
        (buffer (overlay-buffer sticker)))
    (remhash number ashly--stickers)
    (delete-overlay sticker)
    (when (and connection (memq connection ashly--connections))
      (push number (ashly--connection-dropped connection)))
    (when (buffer-live-p buffer)
      (with-current-buffer buffer
        (ashly--stickers-relevel)))))

(defun ashly--sticker-modified (sticker _after start end &optional _length)
  "Remove STICKER when the text changing from START to END is not all blank."
  (when (and (overlay-buffer sticker)
             (save-excursion (goto-char start) (skip-chars-forward " \t\n" end) (< (point) end)))
    (let ((inhibit-modification-hooks t))
      (ashly--sticker-remove sticker))))

(defun ashly--stickers-killed ()
  "Drop the stickers of the buffer being killed."
  (mapc #'ashly--sticker-remove (ashly--stickers-in (point-min) (point-max))))

(defun ashly--disarm-stickers (connection)
  "Leave every sticker CONNECTION armed placed and unarmed."
  (maphash (lambda (_ sticker)
             (when (eq (overlay-get sticker 'ashly-connection) connection)
               (overlay-put sticker 'ashly-connection nil)
               (overlay-put sticker 'ashly-recorded nil)
               (ashly--sticker-paint sticker)))
           ashly--stickers))

(defun ashly--form-bounds ()
  "The start and end of the form at point.
It is the name at point, else the form starting at point, else the
innermost list around point."
  (let ((name (bounds-of-thing-at-point 'symbol))
        (around (nth 1 (syntax-ppss))))
    (cond ((and name (< (point) (cdr name))) name)
          ((and (not (eobp)) (memq (char-syntax (char-after)) '(?\( ?\" ?' ?_ ?w)))
           (cons (point) (scan-sexps (point) 1)))
          (around (cons around (scan-sexps around 1)))
          (t (user-error "No form at point")))))

(defun ashly-toggle-sticker ()
  "Place a sticker on the form at point, or remove the sticker on it.
The form is the name at point, else the one starting at point, else the
innermost list around point.  A load or compile of the form arms the
sticker, and each value the form gives is recorded from then on."
  (interactive)
  (when (nth 8 (syntax-ppss))
    (user-error "No sticker goes in a string or comment"))
  (pcase-let* ((`(,start . ,end) (ashly--form-bounds))
               (stickers (seq-filter #'ashly--sticker-p (overlays-in start end)))
               (same (seq-find (lambda (sticker) (and (= (overlay-start sticker) start) (= (overlay-end sticker) end)))
                               stickers)))
    (cond (same
           (ashly--sticker-remove same)
           (message "Removed sticker %d" (overlay-get same 'ashly-sticker)))
          ((seq-some (lambda (sticker)
                       (let ((from (overlay-start sticker)) (to (overlay-end sticker)))
                         (not (or (and (<= from start) (>= to end)) (and (>= from start) (<= to end))
                                  (<= to start) (>= from end)))))
                     stickers)
           (user-error "A sticker cannot go partly over another"))
          (t
           (let ((sticker (make-overlay start end nil t nil))
                 (number (cl-incf ashly--sticker-count)))
             (overlay-put sticker 'ashly-sticker number)
             (overlay-put sticker 'modification-hooks '(ashly--sticker-modified))
             (puthash number sticker ashly--stickers)
             (ashly--stickers-relevel)
             (message "Placed sticker %d" number))))))

(defun ashly--clear-stickers (start end)
  "Remove the stickers from START to END, saying how many."
  (let ((stickers (ashly--stickers-in start end)))
    (mapc #'ashly--sticker-remove stickers)
    (message (pcase (length stickers)
               (0 "No stickers to remove")
               (1 "Removed 1 sticker")
               (count (format "Removed %d stickers" count))))))

(defun ashly-clear-defun-stickers ()
  "Remove the stickers in the top-level form at point."
  (interactive)
  (let ((bounds (ashly--top-level-bounds)))
    (ashly--clear-stickers (car bounds) (cdr bounds))))

(defun ashly-clear-buffer-stickers ()
  "Remove the stickers in the buffer."
  (interactive)
  (ashly--clear-stickers (point-min) (point-max)))

(defun ashly--armed-stickers (connection)
  "The stickers CONNECTION armed."
  (let (armed)
    (maphash (lambda (_ sticker)
               (when (eq (overlay-get sticker 'ashly-connection) connection)
                 (push sticker armed)))
             ashly--stickers)
    armed))

(defun ashly--fetch-stickers (connection &optional then)
  "Read CONNECTION's recordings afresh and show them on their stickers' forms.
THEN is called with the number of stickers read."
  (ashly--send connection (list :stickers-fetch)
               (lambda (ok value)
                 (if (not ok)
                     (ashly--report nil value)
                   (pcase-dolist (`(,number ,count ,newest) value)
                     (when-let* ((sticker (gethash number ashly--stickers))
                                 ((overlay-buffer sticker))
                                 ((eq (overlay-get sticker 'ashly-connection) connection)))
                       (overlay-put sticker 'ashly-recorded (cons count newest))
                       (ashly--sticker-paint sticker)))
                   (when then
                     (funcall then (length value)))))))

(defun ashly--stickers-after (connection)
  "Read CONNECTION's recordings afresh when it has armed a sticker."
  (when (and (memq connection ashly--connections) (ashly--armed-stickers connection))
    (ashly--fetch-stickers connection)))

(defun ashly-fetch-stickers ()
  "Show the newest recording of each armed sticker on its form."
  (interactive)
  (ashly--fetch-stickers (ashly--live-connection)
                         (lambda (count) (message "Fetched the recordings of %d sticker%s" count
                                                  (if (= count 1) "" "s")))))

(defun ashly--sticker-search (forward)
  "Go to the next sticker, the previous unless FORWARD, saying what it holds."
  (let* ((starts (mapcar #'overlay-start (ashly--stickers-in (point-min) (point-max))))
         (start (if forward
                    (seq-find (lambda (start) (> start (point))) starts)
                  (seq-find (lambda (start) (< start (point))) (reverse starts)))))
    (unless start
      (user-error (if forward "No later sticker" "No earlier sticker")))
    (goto-char start)
    (message "%s" (ashly--sticker-said (ashly--sticker-at start)))))

(defun ashly--sticker-at (position)
  "The innermost sticker at POSITION, or nil."
  (car (sort (seq-filter #'ashly--sticker-p (overlays-at position))
             (lambda (left right) (> (overlay-get left 'priority) (overlay-get right 'priority))))))

(defun ashly-next-sticker ()
  "Go to the next sticker, saying how many recordings it has and the newest."
  (interactive)
  (ashly--sticker-search t))

(defun ashly-previous-sticker ()
  "Go to the previous sticker, saying how many recordings it has and the newest."
  (interactive)
  (ashly--sticker-search nil))

(defun ashly-inspect-sticker ()
  "Inspect the newest value of the sticker at point."
  (interactive)
  (let ((sticker (or (ashly--sticker-at (point)) (user-error "No sticker at point")))
        (connection (ashly--live-connection)))
    (pcase (overlay-get sticker 'ashly-recorded)
      ((guard (not (eq (overlay-get sticker 'ashly-connection) connection)))
       (user-error "Sticker %d is not armed" (overlay-get sticker 'ashly-sticker)))
      (`(,_ ,newest ,value)
       (if (eq value :left)
           (user-error "Sticker %d's form was left" (overlay-get sticker 'ashly-sticker))
         (ashly--inspect connection (list :sticker-inspect newest))))
      (_ (user-error "Sticker %d has no recordings" (overlay-get sticker 'ashly-sticker))))))

(defun ashly-toggle-break-on-stickers ()
  "Turn breaking on stickers on or off.
While it is on, reaching an armed sticker's form stops in the debugger
before the form runs."
  (interactive)
  (ashly--send (ashly--live-connection) (list :stickers-break)
               (lambda (ok value)
                 (if ok
                     (message "Breaking on stickers is %s" (if value "on" "off"))
                   (ashly--report nil value)))))

(defun ashly--sticker-show (number &optional select)
  "Show sticker NUMBER in its buffer and flash it, selecting it when SELECT.
Return nil when it is no longer placed."
  (when-let* ((sticker (gethash number ashly--stickers))
              (buffer (overlay-buffer sticker))
              (window (if select (progn (pop-to-buffer buffer) (selected-window)) (display-buffer buffer t))))
    (set-window-point window (overlay-start sticker))
    (when select
      (goto-char (overlay-start sticker)))
    (with-current-buffer buffer
      (pulse-momentary-highlight-region (overlay-start sticker) (overlay-end sticker)))
    t))

;;;; Replaying stickers

(defvar-local ashly--replay-connection nil
  "The connection whose recordings a replay buffer steps through.")

(defvar-local ashly--replay-recordings []
  "The recordings a replay buffer read, each its number, sticker and value.")

(defvar-local ashly--replay-at nil
  "The index of the recording a replay buffer shows, or nil.")

(defvar-local ashly--replay-stopped nil
  "Whether recording had stopped when the replay buffer read its recordings.")

(defvar-local ashly--replay-skipped nil
  "The numbers of the stickers whose recordings a replay buffer skips.")

(defvar ashly-stickers-replay-mode-map
  (let ((map (make-sparse-keymap)))
    (define-key map (kbd "n") #'ashly-replay-next)
    (define-key map (kbd "SPC") #'ashly-replay-next)
    (define-key map (kbd "p") #'ashly-replay-previous)
    (define-key map (kbd "DEL") #'ashly-replay-previous)
    (define-key map (kbd "N") #'ashly-replay-next-of-sticker)
    (define-key map (kbd "P") #'ashly-replay-previous-of-sticker)
    (define-key map (kbd "<") #'ashly-replay-first)
    (define-key map (kbd ">") #'ashly-replay-last)
    (define-key map (kbd "v") #'ashly-replay-show-sticker)
    (define-key map (kbd "x") #'ashly-replay-toggle-skip)
    (define-key map (kbd "R") #'ashly-replay-skip-none)
    (define-key map (kbd "g") #'ashly-replay-refresh)
    (define-key map (kbd "F") #'ashly-replay-clear)
    (define-key map (kbd "q") #'quit-window)
    (define-key map (kbd "TAB") #'forward-button)
    (define-key map (kbd "<backtab>") #'backward-button)
    map)
  "Keys of the ashly sticker replay, SLY's sticker replay's.")

(define-derived-mode ashly-stickers-replay-mode special-mode "ashly stickers"
  "Step through the values a running ashly's stickers recorded, in order.
\\{ashly-stickers-replay-mode-map}"
  (setq-local revert-buffer-function (lambda (&rest _) (ashly-replay-refresh))))

(defun ashly--replay-buffer (connection)
  "CONNECTION's replay buffer, made when it has none."
  (let ((buffer (ashly--connection-replay connection)))
    (unless (buffer-live-p buffer)
      (setq buffer (get-buffer-create
                    (format "*ashly stickers %s*"
                            (file-name-nondirectory (directory-file-name (ashly--connection-root connection))))))
      (with-current-buffer buffer
        (ashly-stickers-replay-mode)
        (setq ashly--replay-connection connection))
      (setf (ashly--connection-replay connection) buffer))
    buffer))

(defun ashly--replay-live ()
  "The connection of the current replay buffer, or an error when it has ended."
  (let ((connection ashly--replay-connection))
    (unless (and connection (memq connection ashly--connections))
      (user-error "This replay's ashly has ended"))
    connection))

(defun ashly--replay-read (connection buffer then &optional from read)
  "Read CONNECTION's recordings into BUFFER by pages from FROM, then call THEN.
READ holds the recordings read so far, newest first."
  (ashly--send connection (list :sticker-recordings (or from 0))
               (lambda (ok value)
                 (if (not ok)
                     (ashly--report nil value)
                   (pcase-let* ((`(,stopped ,recordings ,left) value)
                                (read (append (reverse recordings) read)))
                     (cond ((> left 0)
                            (ashly--replay-read connection buffer then (+ (or from 0) (length recordings)) read))
                           ((buffer-live-p buffer)
                            (with-current-buffer buffer
                              (setq ashly--replay-recordings (vconcat (nreverse read))
                                    ashly--replay-stopped (eq stopped t))
                              (funcall then)))))))))

(defun ashly--replay-shown-p (index)
  "Whether the recording at INDEX is one the replay steps through."
  (not (memq (nth 1 (aref ashly--replay-recordings index)) ashly--replay-skipped)))

(defun ashly--replay-find (from step &optional sticker)
  "The index of the first recording from FROM going by STEP not skipped, or nil.
With STICKER, the first of that sticker's."
  (let ((index from)
        found)
    (while (and (not found) (>= index 0) (< index (length ashly--replay-recordings)))
      (when (if sticker
                (eql (nth 1 (aref ashly--replay-recordings index)) sticker)
              (ashly--replay-shown-p index))
        (setq found index))
      (cl-incf index step))
    found))

(defun ashly--replay-show (&optional quiet)
  "Show the recording the replay is at, and unless QUIET its sticker."
  (let ((connection ashly--replay-connection)
        (inhibit-read-only t)
        (total (length ashly--replay-recordings)))
    (erase-buffer)
    (if (not ashly--replay-at)
        (insert (if (= total 0) "No recordings" (format "None of the %d recordings is shown" total)))
      (pcase-let* ((`(,number ,sticker ,value) (aref ashly--replay-recordings ashly--replay-at))
                   (placed (gethash sticker ashly--stickers)))
        (insert (propertize (format "Recording %d of %d" number total) 'face 'bold)
                (if ashly--replay-stopped (propertize ", recording stopped" 'face 'warning) "")
                "\n"
                (if (and placed (overlay-buffer placed))
                    (with-current-buffer (overlay-buffer placed)
                      (format "Sticker %d on line %d of %s" sticker (line-number-at-pos (overlay-start placed) t)
                              (buffer-name)))
                  (format "Sticker %d, removed" sticker))
                "\n=> ")
        (if (eq value :left)
            (insert (propertize "left" 'face 'font-lock-comment-face))
          (insert-text-button value 'action (lambda (_) (ashly--inspect connection (list :sticker-inspect number)))
                              'follow-link t 'help-echo "RET: inspect"))
        (insert "\n")
        (unless quiet
          (ashly--sticker-show sticker))))
    (when ashly--replay-skipped
      (insert "\n" (format "Skipping sticker%s %s" (if (cdr ashly--replay-skipped) "s" "")
                           (string-join (mapcar #'number-to-string (sort (copy-sequence ashly--replay-skipped) #'<))
                                        ", "))
              "\n"))
    (insert "\n" (propertize "n next, p previous, x skip this sticker, q quit" 'face 'font-lock-comment-face))
    (goto-char (point-min))))

(defun ashly--replay-move (index nothing)
  "Show the recording at INDEX, or say NOTHING when INDEX is nil."
  (unless index
    (user-error "%s" nothing))
  (setq ashly--replay-at index)
  (ashly--replay-show))

(defun ashly--replay-from (step)
  "Where a move by STEP starts: beside the recording shown, else at an end."
  (cond (ashly--replay-at (+ ashly--replay-at step))
        ((> step 0) 0)
        (t (1- (length ashly--replay-recordings)))))

(defun ashly-replay-next ()
  "Show the next recording."
  (interactive)
  (ashly--replay-move (ashly--replay-find (ashly--replay-from 1) 1) "No later recording"))

(defun ashly-replay-previous ()
  "Show the previous recording."
  (interactive)
  (ashly--replay-move (ashly--replay-find (ashly--replay-from -1) -1) "No earlier recording"))

(defun ashly--replay-sticker ()
  "The number of the sticker whose recording the replay shows."
  (nth 1 (aref ashly--replay-recordings (or ashly--replay-at (user-error "No recording shown")))))

(defun ashly-replay-next-of-sticker ()
  "Show the next recording of the sticker whose recording shows."
  (interactive)
  (ashly--replay-move (ashly--replay-find (1+ ashly--replay-at) 1 (ashly--replay-sticker))
                      "No later recording of this sticker"))

(defun ashly-replay-previous-of-sticker ()
  "Show the previous recording of the sticker whose recording shows."
  (interactive)
  (ashly--replay-move (ashly--replay-find (1- ashly--replay-at) -1 (ashly--replay-sticker))
                      "No earlier recording of this sticker"))

(defun ashly-replay-first ()
  "Show the first recording."
  (interactive)
  (ashly--replay-move (ashly--replay-find 0 1) "No recording"))

(defun ashly-replay-last ()
  "Show the last recording."
  (interactive)
  (ashly--replay-move (ashly--replay-find (1- (length ashly--replay-recordings)) -1) "No recording"))

(defun ashly-replay-show-sticker ()
  "Go to the sticker whose recording shows."
  (interactive)
  (let ((sticker (ashly--replay-sticker)))
    (unless (ashly--sticker-show sticker t)
      (user-error "Sticker %d is removed" sticker))))

(defun ashly-replay-toggle-skip ()
  "Skip the shown recording's sticker's recordings, or stop skipping them."
  (interactive)
  (let ((sticker (ashly--replay-sticker)))
    (if (memq sticker ashly--replay-skipped)
        (progn (setq ashly--replay-skipped (delq sticker ashly--replay-skipped))
               (ashly--replay-show t))
      (push sticker ashly--replay-skipped)
      (setq ashly--replay-at (or (ashly--replay-find ashly--replay-at 1) (ashly--replay-find ashly--replay-at -1)))
      (ashly--replay-show))))

(defun ashly-replay-skip-none ()
  "Stop skipping any sticker's recordings."
  (interactive)
  (setq ashly--replay-skipped nil)
  (ashly--replay-show t))

(defun ashly-replay-refresh ()
  "Read the recordings afresh, staying at the recording shown."
  (interactive)
  (let ((connection (ashly--replay-live))
        (buffer (current-buffer))
        (at ashly--replay-at))
    (ashly--replay-read connection buffer
                        (lambda ()
                          (setq ashly--replay-at (and (> (length ashly--replay-recordings) 0)
                                                      (ashly--replay-find
                                                       (min (or at 0) (1- (length ashly--replay-recordings))) 1)))
                          (ashly--replay-show t)))))

(defun ashly-replay-clear ()
  "Clear the recordings, numbering them from 0 again."
  (interactive)
  (let ((connection (ashly--replay-live))
        (buffer (current-buffer)))
    (ashly--send connection (list :stickers-clear)
                 (lambda (ok value)
                   (if (not ok)
                       (ashly--report nil value)
                     (with-current-buffer buffer
                       (setq ashly--replay-at nil)
                       (ashly-replay-refresh))
                     (ashly--stickers-after connection))))))

(defun ashly-replay-stickers ()
  "Step through the values the stickers recorded, from the first, in order."
  (interactive)
  (let* ((connection (ashly--live-connection))
         (buffer (ashly--replay-buffer connection)))
    (ashly--replay-read connection buffer
                        (lambda ()
                          (setq ashly--replay-at (and (> (length ashly--replay-recordings) 0)
                                                      (ashly--replay-find 0 1)))
                          (pop-to-buffer buffer)
                          (ashly--replay-show)))))

;;;; Definitions

(defun ashly--xref-backend ()
  "The xref backend of ashly buffers."
  'ashly)

(cl-defmethod xref-backend-identifier-at-point ((_backend (eql ashly)))
  (when-let* ((bounds (bounds-of-thing-at-point 'symbol)))
    (buffer-substring-no-properties (car bounds) (cdr bounds))))

(cl-defmethod xref-backend-identifier-completion-table ((_backend (eql ashly)))
  nil)

(defun ashly--core-buffer (connection module)
  "A read-only buffer of core's MODULE, its text as CONNECTION's process has it."
  (let ((text (ashly--request connection (list :source module)))
        (buffer (get-buffer-create
                 (format "*ashly %s.ash*" (if (equal module "ashly") "core" (string-remove-prefix "ashly/" module))))))
    (with-current-buffer buffer
      (unless (equal (buffer-string) text)
        (let ((inhibit-read-only t))
          (erase-buffer)
          (insert text))
        (unless (derived-mode-p 'ashly-mode)
          (ashly-mode))
        (setq ashly--core-module module
              default-directory (ashly--connection-root connection)
              buffer-read-only t)
        (set-buffer-modified-p nil)))
    buffer))

(defun ashly--core-location (connection module line column)
  "An xref location at LINE and COLUMN of core's MODULE, in its read-only buffer."
  (let ((buffer (ashly--core-buffer connection module)))
    (with-current-buffer buffer
      (save-excursion
        (goto-char (point-min))
        (forward-line (1- line))
        (move-to-column (1- column))
        (xref-make-buffer-location buffer (point))))))

(cl-defmethod xref-backend-definitions ((_backend (eql ashly)) identifier)
  (let* ((connection (ashly--live-connection))
         (places (ashly--request connection (list :definitions (ashly--module connection) identifier))))
    (mapcar (lambda (place)
              (xref-make identifier
                         (pcase place
                           (`(:file ,path ,line ,column) (xref-make-file-location path line (1- column)))
                           (`(:prompt ,module ,line ,_)
                            (xref-make-bogus-location
                             (format "%s was defined at the REPL in %s, line %d of its entry" identifier module line)))
                           (`(:core ,module ,line ,column) (ashly--core-location connection module line column))
                           (_ (xref-make-bogus-location (format "%s is written in Rust" identifier))))))
            places)))

;;;; Signatures

(defun ashly--call-at-point ()
  "The call around point: its operator, its arguments' texts and the one at point.
The index is -1 on the operator, or as many as there are past the last."
  (let* ((input (and (derived-mode-p 'ashly-repl-mode) (ashly--repl-mark)))
         (state (if (and input (>= (point) input)) (parse-partial-sexp input (point)) (syntax-ppss)))
         (open (nth 1 state))
         (here (point)))
    (when (and open (eq (char-after open) ?\() (not (nth 3 state)) (not (nth 4 state)))
      (save-excursion
        (goto-char (1+ open))
        (forward-comment (buffer-size))
        (when (looking-at "\\(?:\\sw\\|\\s_\\)+")
          (let ((operator (match-string-no-properties 0))
                (index (if (<= here (match-end 0)) -1 nil))
                arguments)
            (goto-char (match-end 0))
            (condition-case nil
                (while (progn (forward-comment (buffer-size)) (not (or (eobp) (looking-at "\\s)"))))
                  (let ((start (point)))
                    (forward-sexp 1)
                    (when (and (not index) (<= here (point)) (<= start here))
                      (setq index (length arguments)))
                    (when (and (not index) (< here start))
                      (setq index (length arguments)))
                    (push (buffer-substring-no-properties start (point)) arguments)))
              (scan-error nil))
            (list operator (reverse arguments) (or index (length arguments)))))))))

(defun ashly--parameters (signature)
  "The start and end in SIGNATURE of its name and of each parameter after it.
Each name of a group typing names, as `(w h : :float64)', is a parameter."
  (with-temp-buffer
    (set-syntax-table ashly-mode-syntax-table)
    (insert signature)
    (goto-char 2)
    (let (parts)
      (condition-case nil
          (while (progn (forward-comment (buffer-size)) (not (looking-at "\\s)\\|\\'")))
            (let ((start (point)))
              (forward-sexp 1)
              (when (looking-at "\\.\\.\\.")
                (goto-char (match-end 0)))
              (if (string-match-p "\\`([^:][^\0]*[ \t\n]:[ \t\n]" (buffer-substring-no-properties start (point)))
                  (save-excursion
                    (goto-char (1+ start))
                    (while (progn (forward-comment (buffer-size)) (not (looking-at ":[ \t\n]")))
                      (let ((name (point)))
                        (forward-sexp 1)
                        (push (cons (1- name) (1- (point))) parts))))
                (push (cons (1- start) (1- (point))) parts))))
        (scan-error nil))
      (nreverse parts))))

(defun ashly--filled (signature call)
  "Which of SIGNATURE's parameters the argument at point of CALL fills, or nil.
CALL is what `ashly--call-at-point' gives.  The value is a start and an end."
  (pcase-let* ((`(,_ ,arguments ,index) call)
               (parameters (cdr (ashly--parameters signature)))
               (text (lambda (part) (substring signature (car part) (cdr part))))
               (keyword-p (lambda (part) (ashly--keyword-of (funcall text part))))
               (positional (cl-position-if keyword-p parameters)))
    (cond
     ((< index 0) nil)
     ((and positional (>= index positional))
      (let* ((pair (- index positional))
             (keyword (nth (if (cl-evenp pair) index (1- index)) arguments))
             (at (and keyword
                      (cl-position keyword parameters
                                   :test (lambda (keyword part) (equal keyword (funcall keyword-p part)))))))
        (when at
          (cons (car (nth at parameters)) (cdr (or (nth (1+ at) parameters) (nth at parameters)))))))
     (t
      (cl-loop for part in (cl-subseq parameters 0 positional)
               for at from 0
               when (or (= at index) (and (< at index) (string-suffix-p "..." (funcall text part))))
               return part)))))

(defun ashly--signature-text (signatures call)
  "SIGNATURES shown for CALL, each name and the parameter at point highlighted."
  (when signatures
    (mapconcat (lambda (signature)
                 (let ((shown (copy-sequence signature))
                       (name (car (ashly--parameters signature)))
                       (filled (ashly--filled signature call)))
                   (when name
                     (add-face-text-property (car name) (cdr name) 'font-lock-function-name-face nil shown))
                   (when filled
                     (add-face-text-property (car filled) (cdr filled) 'eldoc-highlight-function-argument nil shown))
                   shown))
               signatures "\n")))

(defun ashly--core-signatures (operator)
  "The signatures of core's OPERATOR, or of a builtin module's by the name
its plain require gives, as bits:and, or by its module's name, as
ashly/bits:and."
  (cdr (assoc (string-remove-prefix "ashly/" operator) ashly-core-signatures)))

(defun ashly-eldoc-function (callback &rest _)
  "Give CALLBACK the signatures of the call around point.
Those of a name the process knows come from it, and core's, those of
a builtin module the process names, or any the process gives none
for, from `ashly-core-signatures'."
  (when-let* ((call (ashly--call-at-point)))
    (let* ((operator (car call))
           (connection (ashly--find-connection))
           (module (and connection (ignore-errors (ashly--module connection))))
           (show (lambda (signatures)
                   (funcall callback (ashly--signature-text signatures call)))))
      (if (not module)
          (funcall show (ashly--core-signatures operator))
        (ashly--send connection (list :signature module operator)
                     (lambda (ok value)
                       (funcall show (pcase value
                                       ((guard (not ok)) (ashly--core-signatures operator))
                                       (`(:core ,name) (ashly--core-signatures name))
                                       ((pred consp) value)
                                       (_ (ashly--core-signatures operator))))))
        t))))

;;;; Completion

(add-to-list 'completion-category-defaults '(ashly-name (styles flex)))

(defun ashly--core-completions ()
  "Core's names and their kinds, from the package's own lists."
  (let (names)
    (pcase-dolist (`(,kind . ,listed)
                   `(("special" ,@ashly-special-forms) ("special" ,@ashly-defining-forms)
                     ("macro" ,@ashly-core-macros) ("fn" ,@ashly-core-functions)
                     ("constant" ,@ashly-core-constants)))
      (dolist (name listed)
        (push (cons name kind) names)))
    names))

(defun ashly--completions ()
  "A table of the names the current buffer's module can write, to their kinds.
Core's come from the package's lists, and the rest from the process when
it is idle and the buffer's module is begun in it, a module's own name
taking the place of core's.  The process is busy while a REPL entry, a
file load or a form compiled at its place runs."
  (let ((names (make-hash-table :test #'equal))
        (connection (ashly--find-connection)))
    (pcase-dolist (`(,name . ,kind) (ashly--core-completions))
      (puthash name kind names))
    (when-let* ((connection)
                ((not (ashly--connection-busy connection)))
                ((zerop (ashly--connection-running connection)))
                (module (ignore-errors (ashly--module connection))))
      (pcase-dolist (`(,name ,kind) (ignore-errors (ashly--request connection (list :completions module))))
        (puthash name (substring (symbol-name kind) 1) names)))
    names))

(defun ashly-completion-at-point ()
  "Complete the name at point from those the buffer's module can write.
The candidates are of the category `ashly-name', matched by `flex'."
  (let ((bounds (or (bounds-of-thing-at-point 'symbol) (cons (point) (point))))
        names)
    (unless (or (nth 8 (syntax-ppss))
                (string-prefix-p ":" (buffer-substring-no-properties (car bounds) (cdr bounds))))
      (let ((known (lambda () (or names (setq names (ashly--completions))))))
        (list (car bounds) (cdr bounds)
              (lambda (string predicate action)
                (if (eq action 'metadata)
                    '(metadata (category . ashly-name))
                  (complete-with-action action (hash-table-keys (funcall known)) string predicate)))
              :annotation-function (lambda (name) (concat " " (gethash name (funcall known) ""))))))))

;;;; Macro expansion

(defun ashly--macrostep-setup ()
  "Make `macrostep' expand through ashly in the current buffer."
  (setq-local macrostep-sexp-at-point-function #'ashly--macrostep-sexp-at-point)
  (setq-local macrostep-environment-at-point-function #'ashly--macrostep-environment)
  (setq-local macrostep-expand-1-function #'ashly--macrostep-expand-1)
  (setq-local macrostep-print-function #'ashly--macrostep-print)
  (setq-local macrostep-macro-form-p-function #'ashly--macrostep-macro-form-p))

(defun ashly--macrostep-sexp-at-point (&optional start end)
  "The text of the form from START to END, or of the one at point."
  (let ((start (or start (point))))
    (buffer-substring-no-properties start (or end (scan-sexps start 1)))))

(defun ashly--macrostep-environment ()
  "The connection and module a form at point is expanded in."
  (let ((connection (ashly--live-connection)))
    (cons connection (ashly--module connection))))

(defun ashly--macrostep-macro-form-p (text environment)
  "Whether TEXT is a macro call in ENVIRONMENT."
  (ashly--request (car environment) (list :macro-p (cdr environment) text)))

(defun ashly--macrostep-expand-1 (text environment)
  "The expansion of TEXT once in ENVIRONMENT."
  (ashly--request (car environment) (list :expand (cdr environment) text)))

(defun ashly--macrostep-print (expansion _environment)
  "Insert EXPANSION at point, broken into lines that fit `fill-column'."
  (let ((column (current-column))
        (width fill-column))
    (insert (with-temp-buffer
              (delay-mode-hooks (ashly-mode))
              (setq-local fill-column width)
              (setq-local indent-tabs-mode nil)
              (insert (make-string column ?\s))
              (insert expansion)
              (pp-fill (1+ column) (point-max))
              (buffer-substring (1+ column) (point-max))))))

;;;; Mode

(defvar ashly-mode-map
  (let ((map (make-sparse-keymap)))
    (define-key map (kbd "C-c C-c") #'ashly-compile-defun)
    (define-key map (kbd "C-c C-t") #'ashly-toggle-trace)
    (define-key map (kbd "C-c T") #'ashly-show-trace)
    (define-key map (kbd "C-c C-s C-s") #'ashly-toggle-sticker)
    (define-key map (kbd "C-c C-s C-d") #'ashly-clear-defun-stickers)
    (define-key map (kbd "C-c C-s C-k") #'ashly-clear-buffer-stickers)
    (define-key map (kbd "C-c C-s S") #'ashly-fetch-stickers)
    (define-key map (kbd "C-c C-s C-r") #'ashly-replay-stickers)
    map)
  "Keys of `ashly-mode'.")

;;;###autoload
(define-derived-mode ashly-mode lisp-data-mode "Ashly"
  "Major mode for ashly scripts."
  :syntax-table ashly-mode-syntax-table
  (setq-local comment-start ";")
  (setq-local comment-start-skip ";+ *")
  (setq-local comment-end "")
  (setq-local comment-add 1)
  (setq-local indent-line-function #'ashly-indent-line)
  (setq-local indent-region-function #'ashly-indent-region)
  (setq-local lisp-indent-function #'ashly-indent-function)
  (setq-local parse-sexp-ignore-comments t)
  (setq-local font-lock-defaults '(ashly-font-lock-keywords nil nil))
  (setq-local syntax-propertize-function #'ashly--syntax-propertize)
  (add-hook 'xref-backend-functions #'ashly--xref-backend nil t)
  (add-hook 'eldoc-documentation-functions #'ashly-eldoc-function nil t)
  (add-hook 'completion-at-point-functions #'ashly-completion-at-point nil t)
  (add-hook 'flymake-diagnostic-functions #'ashly-flymake nil t)
  (add-hook 'kill-buffer-hook #'ashly--stickers-killed nil t)
  (ashly--macrostep-setup))

;;;###autoload
(add-to-list 'auto-mode-alist '("\\.ash\\'" . ashly-mode))

(provide 'ashly)
;;; ashly.el ends here
