;;; ashly.el --- Major mode and REPL client for the ashly language  -*- lexical-binding: t; -*-

;; Author: AshyoAI
;; Version: 0.1.0
;; Package-Requires: ((emacs "30.1"))
;; Keywords: languages, lisp
;; URL: https://github.com/ashyo-ai/ashly.el

;;; Commentary:

;; `ashly-mode' edits ashly scripts, files ending in .ash.  The command
;; `ashly' starts the ashly runner for the current project with a server
;; inside it, connects to it over a Unix socket and opens a REPL, as SLY
;; does for Common Lisp.  From a script's buffer, `ashly-load-file' loads
;; the file into that process, `ashly-compile-defun' compiles the top-level
;; form at point as text of the file's module, `ashly-sync' switches the
;; REPL to the file's module, xref finds definitions and macrostep expands
;; macro calls in place.

;;; Code:

(require 'cl-lib)
(require 'comint)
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

(defcustom ashly-repl-history-file (locate-user-emacs-file "ashly-repl-history")
  "File the REPL's input history is read from and saved to, or nil for none."
  :type '(choice file (const nil)))

(defcustom ashly-connect-timeout 5
  "Seconds to wait for a started runner to listen on its socket."
  :type 'number)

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
  "Face of a name's `#module/' prefix, `#/' included.")

;;;; Names

(defconst ashly-special-forms
  '("backquote" "begin" "block" "case" "export" "flet" "for" "if" "let" "quote" "require" "return"
    "set" "try" "vector-of" "while")
  "Special forms of the language, kept current by the ashly names check.")

(defconst ashly-defining-forms
  '("const" "fn" "macro" "method" "record" "type-group")
  "Defining forms of the language, kept current by the ashly names check.")

(defconst ashly-core-macros
  '("and" "compose" "dec" "inc" "once-only" "or" "partial" "produce" "time" "typecase" "until"
    "with-gensyms")
  "Macros of core, kept current by the ashly names check.")

(defconst ashly-core-functions
  '("*" "+" "-" "/" "<" "<=" "=" ">" ">=" "abs" "alist?" "alpha?" "alphanumeric?" "always" "any?"
    "append" "ascii?" "boolean?" "broadcast" "call" "ceiling" "chain" "character" "code" "collect"
    "cons" "count" "cut" "cycle" "decimals" "digit?" "distinct" "down-case" "drop" "drop-until"
    "drop-while" "empty?" "ends-with?" "error" "even?" "every?" "expand" "expand-all" "false?" "fill"
    "filter" "find" "first" "flatten" "float32" "float64" "float?" "floor" "fn?" "format" "gcd"
    "gensym" "get" "get-each" "group-types" "has-key?" "has?" "identity" "int" "int16" "int32"
    "int64" "int8" "int?" "interleave" "is" "join" "keys" "keyword" "keyword?" "lcm" "length" "list"
    "list?" "listed" "lowercase?" "map" "max" "min" "minus?" "mismatch" "mod" "next" "not" "nth"
    "number" "number?" "odd?" "once" "only" "pad" "pairs" "partition" "plist?" "plus?" "position"
    "pow" "print" "put" "put-nth" "range" "reduce" "rem" "remove" "repeat" "replace" "rest" "reverse"
    "round" "search" "separate" "sign" "sleep" "slice" "sort" "split" "sqrt" "starts-with?" "stream"
    "stream?" "string" "string?" "symbol" "symbol?" "table" "table?" "take" "take-until" "take-while"
    "title-case" "trim" "true?" "type" "type-group?" "type-groups" "type?" "uint16" "uint32" "uint64"
    "uint8" "up-case" "uppercase?" "values" "vector" "vector-type" "vector?" "whitespace?" "with"
    "without" "zero?" "zip" "~=")
  "Functions of core, kept current by the ashly names check.")

(defconst ashly-core-constants
  '("float32-max" "float32-min" "float64-max" "float64-min" "int16-max" "int16-min" "int32-max"
    "int32-min" "int64-max" "int64-min" "int8-max" "int8-min" "uint16-max" "uint16-min" "uint32-max"
    "uint32-min" "uint64-max" "uint64-min" "uint8-max" "uint8-min")
  "Constants of core, kept current by the ashly names check.")

(defconst ashly-repl-macros
  '("in-module")
  "Macros of the REPL's module /repl, kept current by the ashly names check.")

(defconst ashly-repl-functions
  '("history")
  "Functions of the REPL's module /repl, kept current by the ashly names check.")

(defconst ashly-core-signatures
  '(("#/bits/*" "(#/bits/* integer...)")
    ("#/bits/+" "(#/bits/+ integer...)")
    ("#/bits/-" "(#/bits/- integer more...)")
    ("#/bits/<<" "(#/bits/<< integer count :length false)")
    ("#/bits/>>" "(#/bits/>> integer count :length false)")
    ("#/bits/and" "(#/bits/and integer...)")
    ("#/bits/count" "(#/bits/count integer)")
    ("#/bits/field" "(#/bits/field integer :from 0 :to 64)")
    ("#/bits/length" "(#/bits/length integer)")
    ("#/bits/not" "(#/bits/not integer)")
    ("#/bits/or" "(#/bits/or integer...)")
    ("#/bits/rotate-left" "(#/bits/rotate-left integer count :length 64)")
    ("#/bits/rotate-right" "(#/bits/rotate-right integer count :length 64)")
    ("#/bits/set?" "(#/bits/set? integer position)")
    ("#/bits/string" "(#/bits/string integer :length 1)")
    ("#/bits/wide*" "(#/bits/wide* a b :length 64)")
    ("#/bits/xor" "(#/bits/xor integer...)")
    ("#/file/byte" "(#/file/byte path position)")
    ("#/file/directory?" "(#/file/directory? path)")
    ("#/file/list" "(#/file/list path)")
    ("#/file/read" "(#/file/read buffer path position)")
    ("#/file/size" "(#/file/size path)")
    ("#/math/acos" "(#/math/acos number)")
    ("#/math/acosh" "(#/math/acosh number)")
    ("#/math/asin" "(#/math/asin number)")
    ("#/math/asinh" "(#/math/asinh number)")
    ("#/math/atan" "(#/math/atan y :x 1)")
    ("#/math/atanh" "(#/math/atanh number)")
    ("#/math/cos" "(#/math/cos angle)")
    ("#/math/cosh" "(#/math/cosh number)")
    ("#/math/log" "(#/math/log number :base 2.718281828459045)")
    ("#/math/sin" "(#/math/sin angle)")
    ("#/math/sinh" "(#/math/sinh number)")
    ("#/math/tan" "(#/math/tan angle)")
    ("#/math/tanh" "(#/math/tanh number)")
    ("#/os/arguments" "(#/os/arguments)")
    ("#/os/time" "(#/os/time)")
    ("#/os/urandom" "(#/os/urandom count)")
    ("#/random/boolean" "(#/random/boolean rng)")
    ("#/random/bounded" "(#/random/bounded rng bound)")
    ("#/random/float32" "(#/random/float32 rng)")
    ("#/random/float64" "(#/random/float64 rng)")
    ("#/random/int16" "(#/random/int16 rng)")
    ("#/random/int32" "(#/random/int32 rng)")
    ("#/random/int64" "(#/random/int64 rng)")
    ("#/random/int8" "(#/random/int8 rng)")
    ("#/random/jump" "(#/random/jump rng)")
    ("#/random/long-jump" "(#/random/long-jump rng)")
    ("#/random/nth" "(#/random/nth rng sequence)")
    ("#/random/range" "(#/random/range rng first last)")
    ("#/random/rng" "(#/random/rng :seed seed)")
    ("#/random/shuffle" "(#/random/shuffle rng sequence)")
    ("#/random/uint16" "(#/random/uint16 rng)")
    ("#/random/uint32" "(#/random/uint32 rng)")
    ("#/random/uint64" "(#/random/uint64 rng)")
    ("#/random/uint8" "(#/random/uint8 rng)")
    ("#/regex/escape" "(#/regex/escape text)")
    ("#/regex/find" "(#/regex/find text pattern)")
    ("#/regex/find-all" "(#/regex/find-all text pattern)")
    ("#/regex/replace" "(#/regex/replace text pattern new)")
    ("#/regex/split" "(#/regex/split text pattern)")
    ("*" "(* number...)")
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
    ("backquote" "(backquote form)")
    ("begin" "(begin form more...)")
    ("block" "(block name form more...)")
    ("boolean?" "(boolean? value)")
    ("broadcast" "(broadcast function value more...)")
    ("call" "(call function argument...)")
    ("case" "(case key clause more...)")
    ("ceiling" "(ceiling number)")
    ("chain" "(chain series)")
    ("character" "(character code-point)")
    ("code" "(code string)")
    ("collect" "(collect series :as ())")
    ("compose" "(compose function more...)")
    ("cons" "(cons value list)")
    ("const" "(const name value)")
    ("count" "(count function series)")
    ("cut" "(cut series :at false)")
    ("cycle" "(cycle series)")
    ("dec" "(dec name :by 1)")
    ("decimals" "(decimals number count)")
    ("digit?" "(digit? string)")
    ("distinct" "(distinct series)")
    ("down-case" "(down-case string)")
    ("drop" "(drop series count)")
    ("drop-until" "(drop-until function series)")
    ("drop-while" "(drop-while function series)")
    ("empty?" "(empty? collection)")
    ("ends-with?" "(ends-with? series part)")
    ("error" "(error message :kind :error)")
    ("even?" "(even? integer)")
    ("every?" "(every? function series)")
    ("expand" "(expand form)")
    ("expand-all" "(expand-all form)")
    ("export" "(export name...)")
    ("false?" "(false? value)")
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
    ("fn" "(fn name (parameter...) form more...)" "(fn (parameter...) form more...)")
    ("fn?" "(fn? value)")
    ("for" "(for (target series) form more...)")
    ("format" "(format template value...)")
    ("gcd" "(gcd integer...)")
    ("gensym" "(gensym :prefix 'g)")
    ("get" "(get holder key more...)")
    ("get-each" "(get-each holder key...)")
    ("group-types" "(group-types group)")
    ("has-key?" "(has-key? holder key more...)")
    ("has?" "(has? collection value)")
    ("history" "(history number)")
    ("identity" "(identity value)")
    ("if" "(if test value [test value]... else)")
    ("in-module" "(in-module module)")
    ("inc" "(inc name :by 1)")
    ("int" "(int number)")
    ("int16" "(int16 integer)")
    ("int32" "(int32 integer)")
    ("int64" "(int64 integer)")
    ("int8" "(int8 integer)")
    ("int?" "(int? value)")
    ("interleave" "(interleave series more...)")
    ("is" "(is value)")
    ("join" "(join series :separator \"\")")
    ("keys" "(keys holder)")
    ("keyword" "(keyword name)")
    ("keyword?" "(keyword? value)")
    ("lcm" "(lcm integer...)")
    ("length" "(length collection)")
    ("let" "(let ((target value)...) form more...)")
    ("list" "(list value...)")
    ("list?" "(list? value)")
    ("listed" "(listed value)")
    ("lowercase?" "(lowercase? string)")
    ("macro" "(macro name (parameter...) form more...)")
    ("map" "(map function series)")
    ("max" "(max value more...)")
    ("method" "(method name (parameter...) form more...)")
    ("min" "(min value more...)")
    ("minus?" "(minus? number)")
    ("mismatch" "(mismatch a b)")
    ("mod" "(mod number divisor)")
    ("next" "(next stream)")
    ("not" "(not value)")
    ("nth" "(nth sequence index)")
    ("number" "(number string)")
    ("number?" "(number? value)")
    ("odd?" "(odd? integer)")
    ("once" "(once function)")
    ("once-only" "(once-only (name...) form more...)")
    ("only" "(only mapping key...)")
    ("or" "(or form form more...)")
    ("pad" "(pad value :start 0 :end 0 :with \" \")")
    ("pairs" "(pairs holder)")
    ("partial" "(partial function argument...)")
    ("partition" "(partition series count :even false)")
    ("plist?" "(plist? value)")
    ("plus?" "(plus? number)")
    ("position" "(position function series)")
    ("pow" "(pow base power)")
    ("print" "(print value :end \"\\n\")")
    ("produce" "(produce form)")
    ("put" "(put holder key more... value)")
    ("put-nth" "(put-nth sequence index value)")
    ("quote" "(quote form)")
    ("range" "(range first last :by 1)")
    ("record" "(record name field...)" "(record (name :maker maker) field...)")
    ("reduce" "(reduce function series start)")
    ("rem" "(rem number divisor)")
    ("remove" "(remove function series)")
    ("repeat" "(repeat value)")
    ("replace" "(replace series part new)")
    ("require" "(require module)" "(require module :as nickname)" "(require module :reload true)")
    ("rest" "(rest list)")
    ("return" "(return name value)")
    ("reverse" "(reverse collection)")
    ("round" "(round number)")
    ("search" "(search series part)")
    ("separate" "(separate function series)")
    ("set" "(set name value [name value]...)")
    ("sign" "(sign number)")
    ("sleep" "(sleep seconds)")
    ("slice" "(slice series :from 0 :to false)")
    ("sort" "(sort series :by 'identity :reverse false)")
    ("split" "(split string :separator \" \")")
    ("sqrt" "(sqrt number)")
    ("starts-with?" "(starts-with? series part)")
    ("stream" "(stream source)")
    ("stream?" "(stream? value)")
    ("string" "(string value...)")
    ("string?" "(string? value)")
    ("symbol" "(symbol name)")
    ("symbol?" "(symbol? value)")
    ("table" "(table [key value]...)")
    ("table?" "(table? value)")
    ("take" "(take series count)")
    ("take-until" "(take-until function series)")
    ("take-while" "(take-while function series)")
    ("time" "(time form)")
    ("title-case" "(title-case string)")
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
    ("until" "(until test form more...)")
    ("up-case" "(up-case string)")
    ("uppercase?" "(uppercase? string)")
    ("values" "(values holder)")
    ("vector" "(vector type series)")
    ("vector-of" "(vector-of element more...)")
    ("vector-type" "(vector-type vector)")
    ("vector?" "(vector? value)")
    ("while" "(while test form more...)")
    ("whitespace?" "(whitespace? string)")
    ("with" "(with mapping more...)")
    ("with-gensyms" "(with-gensyms (name...) form more...)")
    ("without" "(without mapping key...)")
    ("zero?" "(zero? number)")
    ("zip" "(zip series more...)")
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

(defconst ashly--definition
  (let ((own "#?\\(?:[^][(){}\"'`,; \t\n/]*/\\)?"))
    (concat "(\\(?:#/\\)?\\(?:\\(?:fn\\|macro\\|method\\|record\\)[ \t\n]+" own "\\(?1:" ashly--name "\\)"
            "\\|record[ \t\n]+([ \t\n]*" own "\\(?2:" ashly--name "\\)"
            "\\(?:[ \t\n]+:maker[ \t\n]+" own "\\(?1:" ashly--name "\\)\\)?[ \t\n]*)\\)"))
  "A regular expression matching a definition.
The name of the operator it defines is in group 1, or in group 2 for a
record whose name is written in a list without a maker.")

(defconst ashly--core-macro-call
  (concat "(\\(#/\\)?\\(" (regexp-opt ashly-core-macros) "\\)\\_>")
  "A regular expression matching a call of core's macro, any `#/' in group 1.")

(defconst ashly--core-function-call
  (concat "(\\(#/\\)?\\(" (regexp-opt ashly-core-functions) "\\)\\_>")
  "A regular expression matching a call of core's function, any `#/' in group 1.")

(defvar-local ashly--own-names nil
  "The names the buffer's `fn', `macro', `method' and `record' forms define.")

(defvar-local ashly--flet-scopes nil
  "Each `flet' in the buffer as its start, its end and the names it binds.")

(defvar-local ashly--own-names-tick nil
  "The `buffer-chars-modified-tick' at which `ashly--own-names' was found.")

(defun ashly--own-names ()
  "The names the buffer defines, which its plain names mean in place of core's."
  (unless (eql ashly--own-names-tick (buffer-chars-modified-tick))
    (let ((names nil) (scopes nil))
      (save-excursion
        (save-match-data
          (goto-char (point-min))
          (while (re-search-forward ashly--definition nil t)
            (unless (save-excursion (nth 8 (syntax-ppss (match-beginning 0))))
              (push (or (match-string-no-properties 1) (match-string-no-properties 2)) names)))
          (goto-char (point-min))
          (while (re-search-forward "(\\(?:#/\\)?flet\\_>" nil t)
            (let ((open (match-beginning 0)))
              (unless (save-excursion (nth 8 (syntax-ppss open)))
                (let ((bound (ashly--flet-names open))
                      (close (or (ignore-errors (scan-sexps open 1)) (point-max))))
                  (when bound
                    (push (list open close bound) scopes))))))))
      (setq names (sort (delete-dups names) #'string<))
      (when (and ashly--own-names-tick
                 (not (and (equal names ashly--own-names)
                           (equal (mapcar #'caddr scopes) (mapcar #'caddr ashly--flet-scopes)))))
        (run-at-time 0 nil #'ashly--refontify (current-buffer)))
      (setq ashly--own-names names
            ashly--flet-scopes scopes
            ashly--own-names-tick (buffer-chars-modified-tick))))
  ashly--own-names)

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
A name written with `#/' always does.  A plain one does unless the buffer
defines it or a `flet' around the call binds it."
  (let ((own (ashly--own-names)) (found nil))
    (while (and (not found) (re-search-forward regexp limit t))
      (setq found (and (ashly--evaluated-p (match-beginning 0))
                       (or (match-beginning 1)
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
  "Whether the element of ELEMENTS before INDEX is a keyword.
With KEYWORD, whether it is that one."
  (let ((before (and index (> index 0) (nth (1- index) elements))))
    (and before
         (let ((text (buffer-substring-no-properties (car before) (cdr before))))
           (if keyword (equal text keyword) (string-prefix-p ":" text))))))

(defun ashly--form-name (head open)
  "HEAD as the special form it names in the list at OPEN, else nil.
Written with `#/' it always names one, and plainly unless the file defines
it or an `flet' around OPEN binds it."
  (cond ((string-prefix-p "#/" head) (substring head 2))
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
           'code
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
             ("type-group" (if (eql index 0) 'code 'data))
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

(defun ashly--match-evaluated (regexp limit)
  "Find the next match of REGEXP before LIMIT that is evaluated."
  (let ((found nil))
    (while (and (not found) (re-search-forward regexp limit t))
      (setq found (ashly--evaluated-p (match-beginning 0))))
    found))

(defconst ashly--definition-form
  (concat "(\\(#/\\)?\\(fn\\|macro\\|method\\)\\_>[ \t\n]+\\(" ashly--name "\\)")
  "A regular expression matching a function's definition and its name.")

(defconst ashly--constant-form
  (concat "(\\(#/\\)?\\(const\\)\\_>[ \t\n]+\\(" ashly--name "\\)")
  "A regular expression matching a constant's definition and its name.")

(defconst ashly--type-form
  (concat "(\\(#/\\)?\\(record\\|type-group\\)\\_>[ \t\n]+\\(" ashly--name "\\)")
  "A regular expression matching a type's definition and its name.")

(defconst ashly--record-form
  (concat "(\\(#/\\)?\\(record\\)\\_>[ \t\n]+([ \t\n]*\\(" ashly--name "\\)"
          "\\(?:[ \t\n]+:maker[ \t\n]+\\(" ashly--name "\\)\\)?")
  "A regular expression matching a record's name written in a list and its maker.")

(defconst ashly--special-form
  (concat "(\\(#/\\)?\\(" (regexp-opt (append ashly-special-forms ashly-defining-forms)) "\\)\\_>")
  "A regular expression matching a special or defining form, any `#/' in group 1.")

(defconst ashly--core-constant
  (concat "\\_<\\(?:#/\\)?\\(" (regexp-opt ashly-core-constants) "\\)\\_>")
  "A regular expression matching a core constant's name, its `#/' allowed.")

(defun ashly--match-definition-form (limit)
  "Find the next evaluated function definition before LIMIT."
  (ashly--match-core-call ashly--definition-form limit))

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
  "Find the next core constant read as a value before LIMIT."
  (ashly--match-evaluated ashly--core-constant limit))

(defalias 'ashly--syntax-propertize
  (syntax-propertize-rules ("\\(#\\)\"" (1 "'")))
  "Give a raw string's `#' a prefix's syntax, so it and its string are one.")

(defconst ashly-font-lock-keywords
  `(("\\(#\\)\"" (1 'font-lock-string-face))
    (ashly--match-definition-form (2 'font-lock-keyword-face) (3 'ashly-definition-face))
    (ashly--match-constant-form (2 'font-lock-keyword-face) (3 'font-lock-constant-face))
    (ashly--match-type-form (2 'font-lock-keyword-face) (3 'font-lock-type-face))
    (ashly--match-record-form (2 'font-lock-keyword-face) (3 'font-lock-type-face) (4 'ashly-definition-face nil t))
    (ashly--match-special-form (2 'font-lock-keyword-face))
    (ashly--match-core-macro (2 'font-lock-keyword-face))
    (ashly--match-core-function (2 'ashly-core-function-face))
    (ashly--match-core-constant (1 'font-lock-constant-face))
    (,(regexp-opt '("true" "false") 'symbols) (0 'font-lock-constant-face))
    ("\\_<:[^][(){}\"'`,; \t\n]+" (0 'font-lock-builtin-face))
    ("\\_<\\(#\\(?:[^][(){}\"'`,; \t\n/]*/\\)*\\)" (1 'ashly-module-face))
    (,ashly--number (0 'font-lock-number-face))
    ("[^ \t\n(]\\(\\.\\.\\.\\)\\_>" (1 'font-lock-keyword-face)))
  "Highlighting of `ashly-mode'.")

(with-eval-after-load 'highlight-numbers
  (puthash 'ashly-mode ashly--number highlight-numbers-modelist))

;;;; Indentation

(defconst ashly-indent-specs
  '(("fn" . defun) ("macro" . defun) ("method" . defun)
    ("record" . 1) ("type-group" . 1) ("let" . 1) ("flet" . 1) ("for" . 1) ("while" . 1)
    ("until" . 1) ("block" . 1) ("case" . 1) ("typecase" . 1) ("with-gensyms" . 1) ("once-only" . 1)
    ("begin" . 0))
  "How forms indent: `defun' as a definition, N to indent N arguments specially.")

(defun ashly--local-function-p (state)
  "Whether STATE is inside a local function an `flet' binds."
  (let* ((opens (reverse (nth 9 state)))
         (bindings (nth 1 opens))
         (form (nth 2 opens)))
    (and form
         (save-excursion
           (goto-char (1+ form))
           (and (looking-at "flet\\_>")
                (progn (forward-sexp 1)
                       (forward-comment (buffer-size))
                       (= (point) bindings)))))))

(defun ashly-indent-function (indent-point state)
  "The `lisp-indent-function' of ashly, at INDENT-POINT with STATE.
Vectors and tables line up with their first element, an `flet' binding
indents as a definition, and `ashly-indent-specs' gives the rest."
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
               (method (cdr (assoc (string-remove-prefix "#/" name) ashly-indent-specs))))
          (cond ((eq method 'defun) (lisp-indent-defform state indent-point))
                ((integerp method) (lisp-indent-specform method state indent-point normal-indent)))))))))

;;;; Connections

(cl-defstruct (ashly--connection (:constructor ashly--make-connection) (:copier nil))
  root process network socket buffer prompt
  (pending (make-hash-table)) (next 0) (module "user") (inbox "") busy (running 0))

(defvar ashly--connections nil
  "The connections to running ashly processes, one for each project root.")

(defvar ashly--sockets 0
  "How many sockets this Emacs has named.")

(defvar-local ashly--repl-connection nil
  "The connection a REPL buffer belongs to.")

(defun ashly--root ()
  "The module path for the buffer's directory.
It is the user directory `ASHLY_MODULE_PATH' names when the directory lies
inside it, else the current project's root, else `default-directory'."
  (let ((here (file-name-as-directory (expand-file-name default-directory)))
        (user (getenv "ASHLY_MODULE_PATH")))
    (file-name-as-directory
     (expand-file-name
      (cond ((and user (file-name-absolute-p user)
                  (string-prefix-p (file-name-as-directory (expand-file-name user)) here))
             user)
            ((project-current) (project-root (project-current)))
            (t default-directory))))))

(defun ashly--find-connection ()
  "The connection of the current REPL, or of the deepest root above the buffer."
  (if (ashly--connection-p ashly--repl-connection)
      (car (memq ashly--repl-connection ashly--connections))
    (let ((here (file-name-as-directory (expand-file-name default-directory)))
          found)
      (dolist (connection ashly--connections found)
        (let ((root (ashly--connection-root connection)))
          (when (and (string-prefix-p root here)
                     (or (not found) (> (length root) (length (ashly--connection-root found)))))
            (setq found connection)))))))

(defun ashly--live-connection ()
  "The connection the current buffer's commands go to, or an error."
  (or (ashly--find-connection)
      (user-error "No ashly runs for %s, start one with `ashly'" (abbreviate-file-name (ashly--root)))))

(defun ashly--socket ()
  "A fresh socket path in a directory only this user reaches."
  (expand-file-name (format "ashly-%d-%d.sock" (emacs-pid) (cl-incf ashly--sockets))
                    (or (getenv "XDG_RUNTIME_DIR") temporary-file-directory)))

(defun ashly--start (root &optional buffer)
  "Start ashly for ROOT, connect to it and open its REPL, in BUFFER if given."
  (let* ((name (file-name-nondirectory (directory-file-name root)))
         (socket (ashly--socket))
         (output (with-current-buffer (get-buffer-create (format " *ashly process %s*" name))
                   (erase-buffer)
                   (current-buffer)))
         (process (let ((default-directory root))
                    (make-process :name (format "ashly %s" name) :buffer output :connection-type 'pipe
                                  :command (list ashly-program "-M" (directory-file-name root)
                                                 "--server" socket)
                                  :noquery t :sentinel #'ashly--process-sentinel)))
         (network (ashly--connect process socket))
         (connection (ashly--make-connection :root root :process process :network network :socket socket)))
    (process-put process 'ashly-connection connection)
    (process-put network 'ashly-connection connection)
    (push connection ashly--connections)
    (ashly--repl-open connection (or buffer (get-buffer-create (format "*ashly %s*" name))))
    connection))

(defun ashly--connect (process socket)
  "Connect to PROCESS's SOCKET once it listens."
  (let ((deadline (+ (float-time) ashly-connect-timeout))
        network)
    (while (not network)
      (unless (process-live-p process)
        (error "Ashly ended: %s" (with-current-buffer (process-buffer process) (string-trim (buffer-string)))))
      (when (> (float-time) deadline)
        (delete-process process)
        (error "Ashly did not listen on %s" socket))
      (setq network (and (file-exists-p socket)
                         (ignore-errors
                           (make-network-process :name "ashly connection" :family 'local :service socket
                                                 :coding 'binary :noquery t :filter #'ashly--filter
                                                 :sentinel #'ashly--network-sentinel))))
      (unless network
        (accept-process-output process 0.02)))
    network))

(defun ashly--close (connection &optional reason)
  "End CONNECTION's process, telling its REPL REASON when given."
  (setq ashly--connections (delq connection ashly--connections))
  (let ((process (ashly--connection-process connection))
        (network (ashly--connection-network connection)))
    (process-put process 'ashly-connection nil)
    (process-put network 'ashly-connection nil)
    (delete-process network)
    (delete-process process))
  (when (file-exists-p (ashly--connection-socket connection))
    (delete-file (ashly--connection-socket connection)))
  (when-let* ((buffer (ashly--connection-buffer connection))
              ((buffer-live-p buffer))
              (reason reason))
    (ashly--repl-note connection reason)))

(defun ashly--process-sentinel (process event)
  "Close PROCESS's connection when it ends with EVENT."
  (when-let* ((connection (process-get process 'ashly-connection))
              ((not (process-live-p process))))
    (ashly--close connection (format "ashly %s" (string-trim event)))))

(defun ashly--network-sentinel (network event)
  "Close NETWORK's connection when it ends with EVENT."
  (when-let* ((connection (process-get network 'ashly-connection))
              ((not (process-live-p network))))
    (ashly--close connection (format "connection %s" (string-trim event)))))

;;;; Messages

(defun ashly--filter (network bytes)
  "Take BYTES from NETWORK and act on each whole message."
  (when-let* ((connection (process-get network 'ashly-connection)))
    (setf (ashly--connection-inbox connection) (concat (ashly--connection-inbox connection) bytes))
    (let (message)
      (while (setq message (ashly--take connection))
        (condition-case problem
            (ashly--dispatch connection message)
          (error (message "ashly: %s" (error-message-string problem))))))))

(defun ashly--take (connection)
  "Take the next whole message from CONNECTION's inbox, or nil."
  (let ((inbox (ashly--connection-inbox connection)))
    (when (>= (length inbox) 8)
      (let ((end (+ 8 (string-to-number (substring inbox 0 8) 16))))
        (when (>= (length inbox) end)
          (setf (ashly--connection-inbox connection) (substring inbox end))
          (car (read-from-string (decode-coding-string (substring inbox 8 end) 'utf-8))))))))

(defun ashly--dispatch (connection message)
  "Act on MESSAGE from CONNECTION's server."
  (pcase message
    (`(:ok ,id ,value) (ashly--answer connection id t value))
    (`(:error ,id ,text) (ashly--answer connection id nil text))
    (`(:output ,text) (ashly--repl-insert connection (ashly--outside-code text) 'ashly-repl-output-face))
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
    (process-send-string (ashly--connection-network connection)
                         (concat (encode-coding-string (format "%08x" (length bytes)) 'utf-8) bytes))))

(defun ashly--send (connection request &optional callback)
  "Send REQUEST, a keyword and its arguments, calling CALLBACK with OK and VALUE."
  (let ((id (cl-incf (ashly--connection-next connection))))
    (when callback
      (puthash id callback (ashly--connection-pending connection)))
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
      (unless (process-live-p (ashly--connection-network connection))
        (user-error "Ashly's connection ended"))
      (accept-process-output (ashly--connection-network connection) 0.05))
    (if (car answer) (cdr answer) (user-error "%s" (cdr answer)))))

;;;; REPL

(defvar ashly-repl-mode-map
  (let ((map (make-sparse-keymap)))
    (define-key map (kbd "RET") #'ashly-repl-return)
    (define-key map (kbd "C-c C-c") #'ashly-repl-interrupt)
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
  (setq-local indent-line-function #'lisp-indent-line)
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

(defun ashly--prompt-text (connection)
  "The prompt of CONNECTION's module."
  (propertize (format "%s> " (ashly--connection-module connection))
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
                              (ashly--repl-insert connection (concat value "\n") 'ashly-repl-error-face))
                             (`(,shown ,number)
                              (ashly--repl-insert connection (concat (propertize shown 'ashly-history number) "\n")))
                             ('nil nil)
                             (_ (error "An answer it cannot show: %S" value)))
                         (error (ashly--repl-insert connection (format "ashly.el: %s\n" (error-message-string failure))
                                                    'ashly-repl-error-face)))
                     (ashly--repl-prompt connection))))))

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
  "Send the input as an entry when its forms are whole, else start a new line."
  (interactive)
  (let ((mark (ashly--repl-mark)))
    (cond ((< (point) mark) (comint-send-input))
          ((and ashly--repl-connection (ashly--connection-busy ashly--repl-connection))
           (user-error "An entry is still running, interrupt it with C-c C-c"))
          ((ashly--input-whole-p mark)
           (goto-char (point-max))
           (comint-send-input))
          (t (newline-and-indent)))))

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
        (remove-text-properties (point-min) (point-max) '(ashly-history nil))))
    (ashly--start root (current-buffer))))

(defun ashly-repl-clear ()
  "Empty the REPL buffer up to its prompt, and the process's history of values."
  (interactive)
  (when-let* ((connection ashly--repl-connection))
    (let ((inhibit-read-only t))
      (delete-region (point-min) (ashly--connection-prompt connection)))
    (when (memq connection ashly--connections)
      (ashly--send connection (list :clear) #'ignore))))

(defun ashly--repl-killed ()
  "Save the REPL's history and end its ashly as its buffer is killed."
  (when (and comint-input-ring-file-name (> (ring-length comint-input-ring) 0))
    (comint-write-input-ring))
  (when (and ashly--repl-connection (memq ashly--repl-connection ashly--connections))
    (ashly--close ashly--repl-connection)))

(defun ashly--save-histories ()
  "Save every REPL's history as Emacs ends."
  (dolist (connection ashly--connections)
    (when-let* ((buffer (ashly--connection-buffer connection))
                ((buffer-live-p buffer)))
      (with-current-buffer buffer
        (when comint-input-ring-file-name
          (comint-write-input-ring))))))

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

(defun ashly--file-module (connection)
  "The module of the visited file under CONNECTION's root, or a `user-error'."
  (let* ((file (or buffer-file-name (user-error "This buffer visits no file")))
         (path (file-relative-name (expand-file-name file) (ashly--connection-root connection)))
         (module (string-remove-suffix ".ash" path)))
    (unless (and (string-suffix-p ".ash" path)
                 (let ((case-fold-search nil))
                   (string-match-p "\\`[a-z][a-z0-9_-]*\\(?:/[a-z][a-z0-9_-]*\\)*\\'" module))
                 (not (equal module "user")))
      (user-error "%s is no module under %s" (abbreviate-file-name file)
                  (abbreviate-file-name (ashly--connection-root connection))))
    module))

(defvar-local ashly--core-module nil
  "The module of core's whose text a buffer holds, as \"/\" or \"/os\".")

(defun ashly--module (connection)
  "The module the current buffer's text is read in for CONNECTION."
  (cond ((derived-mode-p 'ashly-repl-mode) (ashly--connection-module connection))
        (ashly--core-module)
        (t (ashly--file-module connection))))

(defun ashly--report (ok value)
  "Show a request's VALUE in the echo area, as an error unless OK."
  (if ok
      (message "%s" (or value ""))
    (message "%s" (propertize value 'face 'error))))

(defun ashly--run (connection request)
  "Send REQUEST, which runs code, to CONNECTION and report its value.
Until the answer comes, completion asks the process for nothing."
  (cl-incf (ashly--connection-running connection))
  (ashly--send connection request
               (lambda (ok value)
                 (cl-decf (ashly--connection-running connection))
                 (ashly--report ok value))))

(defun ashly-load-file ()
  "Save the visited file when changed and load it into ashly."
  (interactive)
  (let* ((connection (ashly--live-connection))
         (module (ashly--file-module connection)))
    (when (buffer-modified-p)
      (save-buffer))
    (ashly--run connection (list :load module))))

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
         (module (ashly--file-module connection))
         (bounds (ashly--top-level-bounds))
         (start (car bounds)))
    (pulse-momentary-highlight-region start (cdr bounds))
    (ashly--run connection
                (list :compile module (line-number-at-pos start t)
                      (1+ (- start (save-excursion (goto-char start) (line-beginning-position))))
                      (buffer-substring-no-properties start (cdr bounds))))))

(defun ashly-sync ()
  "Switch the REPL to the visited file's module and show it."
  (interactive)
  (let* ((connection (ashly--live-connection))
         (module (ashly--file-module connection)))
    (ashly--request connection (list :in-module module))
    (pop-to-buffer (ashly--connection-buffer connection))))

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
                 (format "*ashly %s.ash*" (if (equal module "/") "core" (substring module 1))))))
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
  "The start and end in SIGNATURE of its name and of each parameter after it."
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
              (push (cons (1- start) (1- (point))) parts)))
        (scan-error nil))
      (nreverse parts))))

(defun ashly--filled (signature call)
  "Which of SIGNATURE's parameters the argument at point of CALL fills, or nil.
CALL is what `ashly--call-at-point' gives.  The value is a start and an end."
  (pcase-let* ((`(,_ ,arguments ,index) call)
               (parameters (cdr (ashly--parameters signature)))
               (text (lambda (part) (substring signature (car part) (cdr part))))
               (keyword-p (lambda (part) (string-prefix-p ":" (funcall text part))))
               (positional (cl-position-if keyword-p parameters)))
    (cond
     ((< index 0) nil)
     ((and positional (>= index positional))
      (let* ((pair (- index positional))
             (keyword (nth (if (cl-evenp pair) index (1- index)) arguments))
             (at (and keyword (cl-position keyword parameters
                                            :test (lambda (keyword part) (equal keyword (funcall text part)))))))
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
  "The signatures of core's OPERATOR, written plainly or after #/, or of a
standard module's by its full name, as #/bits/and."
  (cdr (assoc (if (string-match "\\`#/\\([^/]+\\)\\'" operator) (match-string 1 operator) operator)
              ashly-core-signatures)))

(defun ashly-eldoc-function (callback &rest _)
  "Give CALLBACK the signatures of the call around point.
Those of a name the process knows come from it, and core's, those of
a standard module the process names, or any the process gives none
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
  "Core's names and their kinds, from the package's own lists.
In the REPL's buffer the names of the module /repl join them."
  (let ((repl (derived-mode-p 'ashly-repl-mode))
        names)
    (pcase-dolist (`(,kind ,written . ,listed)
                   `(("special" nil ,@ashly-special-forms) ("special" nil ,@ashly-defining-forms)
                     ("macro" t ,@ashly-core-macros) ("fn" t ,@ashly-core-functions)
                     ("constant" t ,@ashly-core-constants)
                     ("macro" nil ,@(and repl ashly-repl-macros)) ("fn" nil ,@(and repl ashly-repl-functions))))
      (dolist (name listed)
        (push (cons name kind) names)
        (when written
          (push (cons (concat "#/" name) kind) names))))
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
  (setq-local indent-line-function #'lisp-indent-line)
  (setq-local lisp-indent-function #'ashly-indent-function)
  (setq-local parse-sexp-ignore-comments t)
  (setq-local font-lock-defaults '(ashly-font-lock-keywords nil nil))
  (setq-local syntax-propertize-function #'ashly--syntax-propertize)
  (add-hook 'xref-backend-functions #'ashly--xref-backend nil t)
  (add-hook 'eldoc-documentation-functions #'ashly-eldoc-function nil t)
  (add-hook 'completion-at-point-functions #'ashly-completion-at-point nil t)
  (ashly--macrostep-setup))

;;;###autoload
(add-to-list 'auto-mode-alist '("\\.ash\\'" . ashly-mode))

(provide 'ashly)
;;; ashly.el ends here
