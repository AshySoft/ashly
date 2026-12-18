;;; ashly-tests.el --- Tests of ashly.el  -*- lexical-binding: t; -*-

;;; Commentary:

;; Run with: emacs --batch -L . -l ashly-tests.el -f ert-run-tests-batch-and-exit
;; The tests that talk to a running ashly use `ashly-tests-program', the
;; environment's ASHLY_PROGRAM or a debug build beside this checkout, and
;; are skipped when it is missing.

;;; Code:

(require 'ert)
(require 'ashly)

(defvar highlight-numbers-modelist)

(defvar ashly-tests-program
  (or (getenv "ASHLY_PROGRAM")
      (expand-file-name "../../target/x86_64-unknown-linux-musl/debug/ashly"
                        (file-name-directory (or load-file-name buffer-file-name)))))

(defmacro ashly-tests-with-text (text &rest body)
  "Run BODY in an `ashly-mode' buffer holding TEXT, point at its start."
  (declare (indent 1))
  `(with-temp-buffer
     (ashly-mode)
     (setq indent-tabs-mode nil)
     (insert ,text)
     (goto-char (point-min))
     ,@body))

(defun ashly-tests-face-at (text word)
  "The face of the first WORD in TEXT, fontified as `ashly-mode' does."
  (ashly-tests-with-text text
    (font-lock-ensure)
    (search-forward word)
    (get-text-property (match-beginning 0) 'face)))

(ert-deftest ashly-names-are-whole-symbols ()
  (ashly-tests-with-text "(foo:same rest... :key #:g1)"
    (forward-char 1)
    (should (equal (thing-at-point 'symbol t) "foo:same"))
    (search-forward "rest")
    (should (equal (thing-at-point 'symbol t) "rest..."))
    (search-forward ":ke")
    (should (equal (thing-at-point 'symbol t) ":key"))
    (search-forward "#:")
    (should (equal (thing-at-point 'symbol t) "#:g1"))))

(ert-deftest ashly-brackets-and-braces-are-delimiters ()
  (ashly-tests-with-text "[1 {a (b)} 2]"
    (forward-sexp 1)
    (should (eobp))
    (goto-char 4)
    (forward-sexp 1)
    (should (equal (buffer-substring 4 (point)) "{a (b)}"))))

(ert-deftest ashly-a-raw-string-is-one-expression-in-the-string-face ()
  (ashly-tests-with-text "(f #\"\\d+\\\"x\" os:time \"#\")"
    (goto-char 4)
    (forward-sexp 1)
    (should (equal (buffer-substring 4 (point)) "#\"\\d+\\\"x\""))
    (backward-sexp 1)
    (should (eql (point) 4))
    (font-lock-ensure)
    (should (eq (get-text-property 4 'face) 'font-lock-string-face))
    (should (eq (get-text-property 5 'face) 'font-lock-string-face))
    (search-forward "os:")
    (should (eq (get-text-property (match-beginning 0) 'face) 'ashly-module-face))))

(ert-deftest ashly-a-first-line-starting-with-hash-bang-is-a-comment ()
  (ashly-tests-with-text "#!/usr/bin/env -S ashly --script\n(print 'x) #!y"
    (forward-comment (buffer-size))
    (should (looking-at "(print"))
    (font-lock-ensure)
    (should (eq (get-text-property 3 'face) 'font-lock-comment-face))
    (search-forward "#!y")
    (should-not (nth 4 (syntax-ppss)))))

(ert-deftest ashly-a-function-reference-is-one-expression ()
  (ashly-tests-with-text "(map #'first xs)"
    (goto-char 6)
    (forward-sexp 1)
    (should (equal (buffer-substring 6 (point)) "#'first"))
    (backward-sexp 1)
    (should (eql (point) 6))))

(ert-deftest ashly-a-buffer-runs-at-its-projects-root-and-else-at-its-own-directory ()
  (let* ((top (file-name-as-directory (make-temp-file "ashly-project" t)))
         (game (file-name-as-directory (expand-file-name "game" top)))
         (loose (file-name-as-directory (make-temp-file "ashly-loose" t))))
    (unwind-protect
        (progn
          (make-directory game)
          (cl-letf (((symbol-function 'project-current)
                     (lambda (&rest _) (and (string-prefix-p top default-directory) (cons 'transient top)))))
            (with-environment-variables (("ASHLY_MODULE_PATH" (directory-file-name game)))
              (let ((default-directory game))
                (should (equal (ashly--root) top))))
            (let ((default-directory loose))
              (should (equal (ashly--root) loose)))))
      (delete-directory top t)
      (delete-directory loose t))))

(ert-deftest ashly-a-buffers-commands-go-to-the-ashly-started-at-its-root ()
  (let* ((top (ashly--make-connection :root "/work/game/"))
         (inner (ashly--make-connection :root "/work/game/inner/"))
         (ashly--connections (list inner top)))
    (cl-letf (((symbol-function 'ashly--root) (lambda () "/work/game/")))
      (should (eq (ashly--find-connection) top)))
    (cl-letf (((symbol-function 'ashly--root) (lambda () "/work/")))
      (should-not (ashly--find-connection)))))

(ert-deftest ashly-the-repl-history-keeps-entries-that-start-with-a-hash ()
  (let* ((file (make-temp-file "ashly-history"))
         (ashly-repl-history-file file)
         (entries '("(+ 1 2)" "#:g1" "#x" "##2")))
    (unwind-protect
        (progn
          (with-temp-buffer
            (ashly-repl-mode)
            (dolist (entry entries)
              (ring-insert comint-input-ring entry))
            (ashly--write-history))
          (with-temp-buffer
            (ashly-repl-mode)
            (comint-read-input-ring t)
            (should (equal (ring-elements comint-input-ring) (reverse entries)))))
      (delete-file file))))

(ert-deftest ashly-highlights-forms-names-and-literals ()
  (let ((text "(fn twice (x) (map 'first [1 2]) :size float64-max true foo:bar 1_000 0.5f rest...) ; note"))
    (should (eq (ashly-tests-face-at text "fn") 'font-lock-keyword-face))
    (should (eq (ashly-tests-face-at text "twice") 'ashly-definition-face))
    (should (eq (ashly-tests-face-at text "map") 'ashly-core-function-face))
    (should (eq (ashly-tests-face-at text ":size") 'font-lock-builtin-face))
    (should (eq (ashly-tests-face-at text "float64-max") 'font-lock-constant-face))
    (should (eq (ashly-tests-face-at text "true") 'font-lock-constant-face))
    (should (eq (ashly-tests-face-at text "foo:") 'ashly-module-face))
    (should-not (ashly-tests-face-at text "bar"))
    (should (eq (ashly-tests-face-at text "1_000") 'font-lock-number-face))
    (should (eq (ashly-tests-face-at text "f rest") 'font-lock-number-face))
    (should (eq (ashly-tests-face-at text "...") 'font-lock-keyword-face))
    (should (eq (ashly-tests-face-at text "; note") 'font-lock-comment-delimiter-face))))

(defun ashly-tests-number-faces (token)
  "The faces of TOKEN's characters standing alone, quoted, in a list and quoted in a list."
  (let ((text (format "%s '%s (%s) '(%s)" token token token token)))
    (ashly-tests-with-text text
      (font-lock-ensure)
      (let ((faces nil))
        (while (search-forward token nil t)
          (dotimes (i (length token))
            (push (get-text-property (+ (match-beginning 0) i) 'face) faces)))
        (delete-dups faces)))))

(ert-deftest ashly-highlights-numbers-as-the-reader-reads-them ()
  (dolist (number '("7" "-1.5" "+5" "1_000" "1_000.5f" "0x89_abcd" "0x8_9a_bc" "0xFF" "0b11_0000" "0b1_0110"))
    (should (equal (ashly-tests-number-faces number) '(font-lock-number-face))))
  (dolist (other '("1foo" "1_" "1__2" "10_00" "0.000_1" "0Xff" "-0xff" "0x89a_bc" "0b12" "1.5ff" "1.f" "1e5"))
    (should (equal (ashly-tests-number-faces other) '(nil)))))

(ert-deftest ashly-tells-highlight-numbers-what-a-number-is ()
  (let ((features features))
    (setq highlight-numbers-modelist (make-hash-table :test 'eq))
    (provide 'highlight-numbers)
    (should (eq (gethash 'ashly-mode highlight-numbers-modelist) ashly--number))))

(ert-deftest ashly-highlights-a-modules-name-before-its-symbol-alone ()
  (should (eq (ashly-tests-face-at "(random:int64 x)" "random:") 'ashly-module-face))
  (should-not (ashly-tests-face-at "(random:int64 x)" "int64"))
  (should-not (ashly-tests-face-at "(base:if a b c)" "if"))
  (should-not (ashly-tests-face-at "(list base:float64-max)" "float64-max"))
  (should-not (ashly-tests-face-at "(list #:g1 :as)" "#:"))
  (should (eq (ashly-tests-face-at "(list #:g1 :as)" ":as") 'font-lock-builtin-face)))

(ert-deftest ashly-highlights-cores-names-after-the-buffers-shadow-prefix ()
  (let ((shadow "(shadow (max) :as base)\n"))
    (should (equal (ashly-tests-faces-of (concat shadow "(fn max (xs) (base:max xs...)) (max 1)") "max")
                   '(nil ashly-definition-face ashly-core-function-face nil)))
    (should (eq (ashly-tests-face-at (concat shadow "(base:max 1)") "base:") 'ashly-module-face))
    (should (eq (ashly-tests-face-at (concat shadow "(base:if a b c)") "if") 'font-lock-keyword-face))
    (should (eq (ashly-tests-face-at (concat shadow "(base:with-gensyms (a) a)") "with-gensyms")
                'font-lock-keyword-face))
    (should (eq (ashly-tests-face-at (concat shadow "(list base:float64-max)") "float64-max")
                'font-lock-constant-face))
    (should (eq (ashly-tests-face-at (concat shadow "(base:fn twice (x) x)") "twice") 'ashly-definition-face))
    (should (equal (ashly-tests-faces-of (concat shadow "(base:let ((list 1)) (list list))") "list")
                   '(nil ashly-core-function-face nil)))
    (should-not (ashly-tests-face-at (concat shadow "(other:max 1)") "max 1"))
    (should-not (ashly-tests-face-at (concat shadow "(list other:float64-max)") "float64-max"))
    (should-not (ashly-tests-face-at (concat shadow "'(base:max 1)") "max 1")))
  (ashly-tests-with-text "(base:max 1)\n"
    (font-lock-ensure)
    (should-not (get-text-property 7 'face))
    (goto-char (point-max))
    (insert "(shadow (max) :as base)\n")
    (font-lock-ensure (line-beginning-position 0) (point-max))
    (accept-process-output nil 0.05)
    (font-lock-ensure)
    (should (eq (get-text-property 7 'face) 'ashly-core-function-face))))

(ert-deftest ashly-highlights-shadow-as-a-form-and-the-names-it-lists-as-data ()
  (should (equal (ashly-tests-faces-of "(shadow (int8 length) :as base)" "shadow") '(font-lock-keyword-face)))
  (should (equal (ashly-tests-faces-of "(shadow (int8 length) :as base)" "int8") '(nil)))
  (should-not (ashly-tests-face-at "(shadow (int8 length) :as base)" "base")))

(ert-deftest ashly-highlights-declare-as-a-form-and-what-it-holds-as-data ()
  (let ((text "(fn f () (declare (list :int) :result (vector :int)) (let ((list 1)) (vector list)))"))
    (should (equal (ashly-tests-faces-of text "declare") '(font-lock-keyword-face)))
    (should (equal (ashly-tests-faces-of text "vector") '(nil ashly-core-function-face)))
    (should (equal (ashly-tests-faces-of text "list") '(nil nil nil)))))

(defun ashly-tests-faces-of (text word)
  "The faces of each WORD in TEXT, fontified as `ashly-mode' does."
  (ashly-tests-with-text text
    (font-lock-ensure)
    (let ((faces nil))
      (while (search-forward word nil t)
        (push (get-text-property (match-beginning 0) 'face) faces))
      (nreverse faces))))

(ert-deftest ashly-highlights-a-name-the-file-defines-as-its-own ()
  (should (equal (ashly-tests-faces-of "(shadow (int64) :as base) (fn int64 (x) (base:int64 x))\n(int64 2)" "int64")
                 '(nil ashly-definition-face ashly-core-function-face nil)))
  (should (equal (ashly-tests-faces-of "(int64 2) (fn int64 (x) x)" "int64") '(nil ashly-definition-face)))
  (should (equal (ashly-tests-faces-of "(macro and (a b) a) (and 1 2)" "and") '(ashly-definition-face nil)))
  (should (equal (ashly-tests-faces-of "(method + ([a :string] b) a) (+ \"a\" 1)" "+") '(ashly-definition-face nil)))
  (should (equal (ashly-tests-faces-of "(record vector x) (vector :x 1)" "vector") '(font-lock-type-face nil)))
  (should (equal (ashly-tests-faces-of "(record (vector) x) (vector :x 1)" "vector") '(font-lock-type-face nil)))
  (should (equal (ashly-tests-faces-of "(record (vector :maker vec) x) (vector :uint8 [1])" "vector")
                 '(font-lock-type-face ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(record (p :maker vector) x) (vector :x 1)" "vector") '(ashly-definition-face nil)))
  (should (equal (ashly-tests-faces-of "\"(fn int64 () 1)\" ; (fn int64 () 1)\n(int64 2)" "int64 2")
                 '(ashly-core-function-face))))

(ert-deftest ashly-highlights-a-name-flet-binds-as-its-own-inside-it ()
  (should (equal (ashly-tests-faces-of "(flet ((int64 (x) x) (g () (int64 1))) (int64 2)) (int64 3)" "int64")
                 '(nil nil nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(flet (; note\n (map (f) f)) (map 1)) (map 2)" "map")
                 '(nil nil ashly-core-function-face))))

(ert-deftest ashly-highlights-again-when-the-files-definitions-change ()
  (ashly-tests-with-text "(int64 1)\n"
    (font-lock-ensure)
    (should (eq (get-text-property 2 'face) 'ashly-core-function-face))
    (goto-char (point-max))
    (insert "(fn int64 (x) x)\n")
    (font-lock-ensure (line-beginning-position 0) (point-max))
    (accept-process-output nil 0.05)
    (font-lock-ensure)
    (should-not (get-text-property 2 'face))))

(ert-deftest ashly-highlights-a-forms-name-the-file-defines-as-the-files-own ()
  (should (equal (ashly-tests-faces-of "(fn if (a) a) (if 1)" "if") '(ashly-definition-face nil)))
  (should (equal (ashly-tests-faces-of "(flet ((let (x) x)) (let (list 1))) (let ((a 1)) (list a))" "list")
                 '(ashly-core-function-face ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(flet ((let (x) x)) (let 1)) (let ((a 1)) a)" "let")
                 '(font-lock-keyword-face nil nil font-lock-keyword-face))))

(ert-deftest ashly-highlights-no-call-where-a-list-binds-names ()
  (should (equal (ashly-tests-faces-of "(fn f (list) (list list))" "list") '(nil ashly-core-function-face nil)))
  (should (equal (ashly-tests-faces-of "(fn f ((list x) :z (list 3)) z)" "list") '(nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(let ((count 1) ((count n) xs)) (count n))" "count")
                 '(nil nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(for (map xs) (map f map))" "map") '(nil ashly-core-function-face nil)))
  (should (equal (ashly-tests-faces-of "(flet ((g (list) (list 1))) (g 1))" "list") '(nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(method m ([list :int] (list)) list)" "list") '(nil nil nil)))
  (should (equal (ashly-tests-faces-of "(fn f ({:a (list b)}) b)" "list") '(nil)))
  (should (equal (ashly-tests-faces-of "(fn f ((v : (vector :uint8)) (:by : (vector :int8)) (vector 1)) v)" "vector")
                 '(nil nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(let ((float64-max 3)) (list float64-max))" "float64-max")
                 '(nil font-lock-constant-face))))

(ert-deftest ashly-highlights-a-template-as-the-code-it-builds ()
  (should (equal (ashly-tests-faces-of "`(+ ,(+ 2 3) 4)" "+") '(ashly-core-function-face ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "`(map ,(map 1) '(map ,(map 2)) ,@(map 3))" "map")
                 '(ashly-core-function-face ashly-core-function-face nil ashly-core-function-face
                   ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "`(map `(map ,(map ,(map 1))) '(map `(map ,(map 2))))" "map")
                 '(ashly-core-function-face ashly-core-function-face ashly-core-function-face
                   ashly-core-function-face nil nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(backquote (map (quote (map ,(map 1)))))" "map")
                 '(ashly-core-function-face nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "`(let ((list ,x)) (list 1 ',(list 2) ,'(list 3)))" "list")
                 '(nil ashly-core-function-face ashly-core-function-face nil)))
  (should (equal (ashly-tests-faces-of "`(fn ,name (x) ,(list float64-max) float64-max)" "fn") '(font-lock-keyword-face)))
  (should (equal (ashly-tests-faces-of "`(fn ,name (x) ,(list float64-max) float64-max)" "float64-max")
                 '(font-lock-constant-face font-lock-constant-face)))
  (should (equal (ashly-tests-faces-of "'(a `(map ,(map 1)))" "map") '(nil nil))))

(ert-deftest ashly-highlights-no-call-in-data ()
  (should (equal (ashly-tests-faces-of "'(fn twice (x) (+ x x))" "fn") '(nil)))
  (should (equal (ashly-tests-faces-of "(quote (map f))" "map") '(nil)))
  (should (equal (ashly-tests-faces-of "(case x (list 'a) ((map count) 'b) (int64 (list 1)))" "list")
                 '(nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(typecase x ((vector :uint8) (vector 1)))" "vector")
                 '(nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(record r (count :uint8) (m (vector :float64 a) :default (vector 1)))" "vector")
                 '(nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(with-gensyms (list) (list 1))" "list") '(nil ashly-core-function-face)))
  (should (equal (ashly-tests-faces-of "(list 'float64-max '(true) float64-max)" "float64-max")
                 '(nil font-lock-constant-face)))
  (should (eq (ashly-tests-face-at "'(true)" "true") 'font-lock-constant-face)))

(ert-deftest ashly-highlights-what-a-definition-names ()
  (should (eq (ashly-tests-face-at "(const hits 0)" "hits") 'font-lock-constant-face))
  (should (eq (ashly-tests-face-at "(record point x)" "point") 'font-lock-type-face))
  (should (eq (ashly-tests-face-at "(record (point :maker new) x)" "point") 'font-lock-type-face))
  (should (eq (ashly-tests-face-at "(record (point :maker new) x)" "new") 'ashly-definition-face))
  (should (eq (ashly-tests-face-at "(record (point :maker new) x)" ":maker") 'font-lock-builtin-face))
  (should (eq (ashly-tests-face-at "(fn (x) x)" "fn") 'font-lock-keyword-face))
  (should-not (ashly-tests-face-at "(fn (x) x)" "x"))
  (should (eq (ashly-tests-face-at "(test rolls (assert true))" "test") 'font-lock-keyword-face))
  (should (eq (ashly-tests-face-at "(test rolls (assert true))" "rolls") 'ashly-definition-face))
  (should (eq (ashly-tests-face-at "(test rolls (assert true))" "assert") 'font-lock-keyword-face))
  (should (equal (ashly-tests-faces-of "(test rolls 1) (rolls)" "rolls") '(ashly-definition-face nil))))

(ert-deftest ashly-highlights-the-name-fn-refers-to-as-after-a-hash-and-quote ()
  (dolist (name '("twice" "first" "os:time" "int64-max" "true"))
    (let ((faces (ashly-tests-faces-of (format "(list (fn %s) #'%s)" name name) name)))
      (should (equal (car faces) (cadr faces)))))
  (should (equal (ashly-tests-faces-of "(fn first) (first 1)" "first") '(nil ashly-core-function-face)))
  (should-not (ashly-tests-face-at "(list (fn twice ; the function\n))" "twice"))
  (should (eq (ashly-tests-face-at "(list (fn twice))" "fn") 'font-lock-keyword-face))
  (should (eq (ashly-tests-face-at "(fn twice\n  (x) x)" "twice") 'ashly-definition-face)))

(defun ashly-tests-indented (text)
  "TEXT with every line indented as `ashly-mode' indents it."
  (ashly-tests-with-text (replace-regexp-in-string "^ +" "" text)
    (indent-region (point-min) (point-max))
    (buffer-string)))

(ert-deftest ashly-indents-definitions-and-bodies ()
  (dolist (text '("(fn twice (x)\n  (* x 2))"
                  "(fn (x)\n  x)"
                  "(method hit ([a orc])\n  1)"
                  "(test rolls\n  (assert true))"
                  "(record point\n  x\n  (y :default 0))"
                  "(let ((a 1)\n      (b 2))\n  (+ a b))"
                  "(for (x xs)\n  (print x))"
                  "(case x\n  (a 1)\n  (b 2))"
                  "(typecase x\n  (:int 1)\n  (:string 2))"
                  "(flet ((helper (x)\n         (+ x 1)))\n  (helper 2))"
                  "(if a\n    1\n    b)"
                  "(list 1\n      2)"))
    (should (equal (ashly-tests-indented text) text))))

(ert-deftest ashly-indents-a-form-after-the-buffers-shadow-prefix-as-cores ()
  (dolist (text '("(base:fn twice (x)\n  (* x 2))"
                  "(base:let ((a 1)\n           (b 2))\n  (+ a b))"
                  "(base:flet ((helper (x)\n              (+ x 1)))\n  (helper 2))"
                  "(base:case x\n  (a 1)\n  (b 2))"
                  "(other:let ((a 1)\n            (b 2))\n           (+ a b))"
                  "(other:flet ((helper (x)\n                     (+ x 1)))\n            (helper 2))"))
    (let ((shadowed (concat "(shadow (max) :as base)\n" text)))
      (should (equal (ashly-tests-indented shadowed) shadowed))))
  (should (equal (ashly-tests-indented "(base:let ((a 1))\n  (+ a 1))") "(base:let ((a 1))\n          (+ a 1))")))

(ert-deftest ashly-indents-vectors-and-tables-under-their-first-element ()
  (should (equal (ashly-tests-indented "{name \"elf\"\n age 3}") "{name \"elf\"\n age 3}"))
  (should (equal (ashly-tests-indented "(f [1 2\n 3])") "(f [1 2\n    3])"))
  (should (equal (ashly-tests-indented "(f #{a b\n c}\n x)") "(f #{a b\n     c}\n   x)")))

(ert-deftest ashly-takes-a-set-with-its-hash-as-one-expression ()
  (ashly-tests-with-text "(list #{a b} c)"
    (search-forward "#")
    (backward-char)
    (forward-sexp)
    (should (looking-at " c)"))
    (backward-sexp)
    (should (looking-at "#{a b}"))))

(ert-deftest ashly-indents-a-declare-form-as-fmt-lays-its-data ()
  (dolist (text '("(fn f (w)\n  (declare (scaled-width scaled-height :float64) (count :int) :result :float64 :inline true :debug\n           false)\n  w)"
                  "(fn f (w)\n  (declare (alpha\n            beta :int)\n           (count :int)\n           :result\n           :int :inline true)\n  w)"))
    (should (equal (ashly-tests-indented text) text))))

(ert-deftest ashly-indents-a-line-holding-a-comment-as-the-code-after-it ()
  (dolist (text '("; top\n(f a\n   ; why\n   b)"
                  "(fn f ()\n  ;;; heading\n  (g))"))
    (should (equal (ashly-tests-indented text) text))))

(ert-deftest ashly-indents-a-list-after-flet-as-bindings-only-when-it-holds-bindings ()
  (dolist (text '("(flet (let ((a 1)\n            (b 2))\n        a))"
                  "(flet ((helper (x)\n         (+ x 1)))\n  (helper 2))"))
    (should (equal (ashly-tests-indented text) text))))

(ert-deftest ashly-format-buffer-lays-out-the-buffer-through-ashly-fmt ()
  (skip-unless (file-executable-p ashly-tests-program))
  (let ((ashly-program ashly-tests-program))
    (ashly-tests-with-text "( f  a )\n(g\n b)"
      (search-forward "g")
      (ashly-format-buffer)
      (should (equal (buffer-string) "(f a)\n(g b)\n"))
      (should (looking-at " b")))
    (ashly-tests-with-text "(f"
      (let ((said nil))
        (cl-letf (((symbol-function 'message)
                   (lambda (format &rest arguments) (setq said (apply #'format-message format arguments)))))
          (ashly-format-buffer))
        (should (equal (buffer-string) "(f"))
        (should (equal said "Not laid out: 1:1: unclosed list"))))))

(ert-deftest ashly-a-files-module-is-named-by-its-whole-path ()
  (with-temp-buffer
    (dolist (file '("/work/game/user1/combat.ash" "/work/elsewhere/Big One.ash" "/work/game/user.ash"))
      (setq buffer-file-name file)
      (should (equal (ashly--file-module) file)))
    (setq buffer-file-name "/work/game/a.lisp")
    (should-error (ashly--file-module) :type 'user-error)
    (setq buffer-file-name nil)
    (should-error (ashly--file-module) :type 'user-error)))

(ert-deftest ashly-the-prompt-names-a-files-module-by-its-path ()
  (dolist (named '(("user" . "user") ("pkg/game/main" . "pkg/game/main") ("{/work/a b}" . "/work/a b")))
    (should (equal (ashly--shown-module (car named)) (cdr named)))))

(defconst ashly-tests-framed
  (let ((text (encode-coding-string "(:output \"é\")" 'utf-8)))
    (concat (format "%08x" (length text)) text))
  "A whole message as ashly sends it.")

(ert-deftest ashly-takes-each-whole-message-from-what-arrives ()
  (let ((connection (ashly--make-connection))
        (framed ashly-tests-framed))
    (setf (ashly--connection-inbox connection) (substring framed 0 10))
    (should-not (ashly--take connection))
    (let ((inbox (concat framed framed)))
      (setf (ashly--connection-inbox connection) inbox)
      (should (equal (ashly--take connection) '(:output "é")))
      (should (equal (ashly--take connection) '(:output "é")))
      (should-not (ashly--take connection))
      (should (eq (ashly--connection-inbox connection) inbox)))))

(ert-deftest ashly-a-message-arriving-in-many-pieces-is-joined-once-whole ()
  (let ((connection (ashly--make-connection))
        (process (make-pipe-process :name "ashly-pieces" :noquery t))
        (framed ashly-tests-framed)
        (taken nil))
    (unwind-protect
        (cl-letf (((symbol-function 'ashly--dispatch) (lambda (_ message) (push message taken))))
          (process-put process 'ashly-connection connection)
          (dotimes (at (1- (length framed)))
            (ashly--filter process (substring framed at (1+ at)))
            (should (equal (length (ashly--connection-inbox connection)) (if (< at 7) 0 8))))
          (should-not taken)
          (ashly--filter process (concat (substring framed -1) framed (substring framed 0 3)))
          (should (equal taken '((:output "é") (:output "é"))))
          (ashly--filter process (substring framed 3 8))
          (should (equal (length (ashly--connection-inbox connection)) 8))
          (ashly--filter process (substring framed 8))
          (should (equal (length taken) 3)))
      (delete-process process))))

(defun ashly-tests-call (text)
  "The call `ashly--call-at-point' finds in TEXT, point at its |."
  (ashly-tests-with-text (replace-regexp-in-string "|" "" text)
    (goto-char (1+ (string-search "|" text)))
    (ashly--call-at-point)))

(ert-deftest ashly-the-call-around-point-is-its-operator-arguments-and-the-one-at-point ()
  (should (equal (ashly-tests-call "(map f |series)") '("map" ("f" "series") 1)))
  (should (equal (ashly-tests-call "(map f se|ries)") '("map" ("f" "series") 1)))
  (should (equal (ashly-tests-call "(map f|)") '("map" ("f") 0)))
  (should (equal (ashly-tests-call "(get t k |)") '("get" ("t" "k") 2)))
  (should (equal (ashly-tests-call "(ma|p f)") '("map" ("f") -1)))
  (should (equal (ashly-tests-call "(map (list 1 |2) xs)") '("list" ("1" "2") 1)))
  (should-not (ashly-tests-call "[1 |2]"))
  (should-not (ashly-tests-call "(print \"a |b\")")))

(defun ashly-tests-filled (signature call)
  "The text of SIGNATURE's parameter CALL fills."
  (when-let* ((filled (ashly--filled signature call)))
    (substring signature (car filled) (cdr filled))))

(ert-deftest ashly-an-argument-fills-its-parameter-the-rest-or-a-keyword ()
  (let ((get "(get holder key more...)")
        (sort "(sort series :by false :reverse false)"))
    (should (equal (ashly-tests-filled get '("get" ("t") 0)) "holder"))
    (should (equal (ashly-tests-filled get '("get" ("t" "a" "b" "c") 3)) "more..."))
    (should-not (ashly-tests-filled get '("get" () -1)))
    (should (equal (ashly-tests-filled sort '("sort" ("xs") 0)) "series"))
    (should (equal (ashly-tests-filled sort '("sort" ("xs" ":by") 1)) ":by false"))
    (should (equal (ashly-tests-filled sort '("sort" ("xs" ":reverse" "true") 2)) ":reverse false"))
    (should-not (ashly-tests-filled sort '("sort" ("xs" ":nope" "1") 2)))
    (should (equal (ashly-tests-filled "(table [key value]...)" '("table" ("a" "1" "b") 2)) "[key value]..."))))

(ert-deftest ashly-an-argument-fills-its-name-in-a-typed-group-or-a-typed-keyword ()
  (let ((area "(area (w h : :float64) n (:scale : :float64) 1.0)"))
    (should (equal (ashly-tests-filled area '("area" ("1.0") 0)) "w"))
    (should (equal (ashly-tests-filled area '("area" ("1.0" "2.0") 1)) "h"))
    (should (equal (ashly-tests-filled area '("area" ("1.0" "2.0" "3") 2)) "n"))
    (should (equal (ashly-tests-filled area '("area" ("1.0" "2.0" "3" ":scale") 3)) "(:scale : :float64) 1.0"))
    (should-not (ashly-tests-filled area '("area" ("1.0" "2.0" "3" ":by") 3)))))

(ert-deftest ashly-a-signature-shows-its-name-and-the-parameter-at-point ()
  (let ((shown (ashly--signature-text '("(map function series)") '("map" ("f") 0))))
    (should (equal shown "(map function series)"))
    (should (equal (get-text-property 1 'face shown) 'font-lock-function-name-face))
    (should (equal (get-text-property 5 'face shown) 'eldoc-highlight-function-argument))
    (should-not (get-text-property 14 'face shown))))

(ert-deftest ashly-eldoc-shows-core-signatures-without-a-process ()
  (ashly-tests-with-text "(fn (x) (map f x))"
    (let ((ashly--connections nil) shown)
      (search-forward "map f")
      (ashly-eldoc-function (lambda (text &rest _) (setq shown text)))
      (should (equal shown "(map function series)"))
      (goto-char 2)
      (ashly-eldoc-function (lambda (text &rest _) (setq shown text)))
      (should (equal shown "(fn name (parameter...) form more...)\n(fn (parameter...) form more...)\n(fn name)")))))

(ert-deftest ashly-eldoc-shows-core-signatures-when-the-process-gives-none ()
  (ashly-tests-with-text "(map f x)"
    (let (shown)
      (cl-letf (((symbol-function 'ashly--find-connection) (lambda () 'connection))
                ((symbol-function 'ashly--module) (lambda (_) "user"))
                ((symbol-function 'ashly--send) (lambda (_ _ callback) (funcall callback t nil))))
        (search-forward "map f")
        (ashly-eldoc-function (lambda (text &rest _) (setq shown text)))
        (should (equal shown "(map function series)"))))))

(ert-deftest ashly-eldoc-shows-a-builtin-modules-signatures-by-any-of-its-names ()
  (ashly-tests-with-text "(bits:and 1 2) (b:and 1 2)"
    (let (shown)
      (let ((ashly--connections nil))
        (search-forward "and 1")
        (ashly-eldoc-function (lambda (text &rest _) (setq shown text)))
        (should (equal shown "(bits:and integer...)")))
      (cl-letf (((symbol-function 'ashly--find-connection) (lambda () 'connection))
                ((symbol-function 'ashly--module) (lambda (_) "user"))
                ((symbol-function 'ashly--send)
                 (lambda (_ _ callback) (funcall callback t '(:core "ashly/bits:and")))))
        (setq shown nil)
        (search-forward "b:and 1")
        (ashly-eldoc-function (lambda (text &rest _) (setq shown text)))
        (should (equal shown "(bits:and integer...)"))))))

(defun ashly-tests-completions (prefix)
  "What `ashly-completion-at-point' offers for PREFIX at point, with annotations."
  (pcase-let* ((`(,_ ,_ ,table . ,properties) (ashly-completion-at-point))
               (annotate (plist-get properties :annotation-function)))
    (mapcar (lambda (name) (concat (substring-no-properties name) (funcall annotate name)))
            (let ((found (completion-all-completions prefix table nil (length prefix))))
              (when found (setcdr (last found) nil))
              (sort found #'string<)))))

(ert-deftest ashly-completion-offers-core-names-by-flex-without-a-process ()
  (ashly-tests-with-text "(take-wh \"tw\" float64-max"
    (let ((ashly--connections nil))
      (search-forward "take-wh")
      (should (member "take-while fn" (ashly-tests-completions "tw")))
      (should (member "float64-max constant" (ashly-tests-completions "float64-m")))
      (should (member "with-gensyms macro" (ashly-tests-completions "with-g")))
      (search-forward "tw")
      (should-not (ashly-completion-at-point)))))

(ert-deftest ashly-completion-offers-in-module-as-cores-function ()
  (let ((ashly--connections nil))
    (ashly-tests-with-text "(in-mod"
      (should (member "in-module fn" (ashly-tests-completions "in-mod"))))
    (with-temp-buffer
      (ashly-repl-mode)
      (insert "(in-mod")
      (should (member "in-module fn" (ashly-tests-completions "in-mod"))))))

;;;; With a running ashly

(defvar ashly-tests-root nil)

(defmacro ashly-tests-running (&rest body)
  "Run BODY with an ashly started for a scratch project of two modules."
  (declare (indent 0))
  `(progn
     (skip-unless (file-executable-p ashly-tests-program))
     (let* ((ashly-program ashly-tests-program)
            (ashly-repl-history-file nil)
            (ashly-tests-root (file-name-as-directory (make-temp-file "ashly-tests" t)))
            (default-directory ashly-tests-root)
            (process-environment (cons (concat "ASHLY_MODULE_PATH=" (directory-file-name ashly-tests-root))
                                       process-environment))
            (project-find-functions
             (list (lambda (directory)
                     (and (string-prefix-p ashly-tests-root (expand-file-name directory))
                          (cons 'transient ashly-tests-root)))))
            connection)
       (make-directory (expand-file-name "user1" ashly-tests-root))
       (with-temp-file (expand-file-name "user1/dice.ash" ashly-tests-root)
         (insert "(export double twice) (fn double (n)\n  (* n 2))\n(macro twice (form) `(double ,form))\n"))
       (with-temp-file (expand-file-name "user1/game.ash" ashly-tests-root)
         (insert "(require dice)\n(export play)\n(fn play () (dice:twice 3))\n"))
       (unwind-protect
           (progn
             (setq connection (ashly--start ashly-tests-root))
             ,@body)
         (when connection
           (with-current-buffer (ashly--connection-buffer connection)
             (ashly-repl-quit)))
         (delete-directory ashly-tests-root t)))))

(defun ashly-tests-wait (connection)
  "Wait until CONNECTION's REPL shows its prompt again, aborting each level an error stops."
  (let ((deadline (+ (float-time) 5))
        aborted)
    (while (and (ashly--connection-busy connection) (< (float-time) deadline))
      (let ((levels (ashly--connection-levels connection)))
        (when (and levels (not (eq levels aborted)))
          (setq aborted levels)
          (with-current-buffer (ashly--connection-debugger connection)
            (ashly-debugger-abort))))
      (accept-process-output (ashly--connection-process connection) 0.02))))

(defun ashly-tests-stopped (connection)
  "Wait until CONNECTION's debugger shows a level, giving the buffer's text."
  (let ((deadline (+ (float-time) 5)))
    (while (and (not (ashly--connection-levels connection)) (< (float-time) deadline))
      (accept-process-output (ashly--connection-process connection) 0.02))
    (with-current-buffer (ashly--debugger-buffer connection)
      (buffer-substring-no-properties (point-min) (point-max)))))

(defun ashly-tests-answered (connection)
  "Wait until CONNECTION's REPL shows its prompt again, giving its text."
  (ashly-tests-wait connection)
  (with-current-buffer (ashly--connection-buffer connection)
    (buffer-substring-no-properties (point-min) (point-max))))

(defun ashly-tests-settle (connection)
  "Let CONNECTION's answers arrive until a moment passes with none."
  (while (accept-process-output (ashly--connection-process connection) 0.1)))

(defun ashly-tests-enter (connection input)
  "Type INPUT at CONNECTION's REPL, return it and wait for the answer."
  (with-current-buffer (ashly--connection-buffer connection)
    (goto-char (point-max))
    (insert input)
    (ashly-repl-return))
  (ashly-tests-wait connection)
  (with-current-buffer (ashly--connection-buffer connection)
    (buffer-substring-no-properties (point-min) (point-max))))

(defmacro ashly-tests-visiting (file &rest body)
  "Run BODY in a buffer visiting FILE of the scratch project."
  (declare (indent 1))
  `(let ((visited (find-file-noselect (expand-file-name ,file ashly-tests-root))))
     (unwind-protect (with-current-buffer visited ,@body)
       (with-current-buffer visited
         (set-buffer-modified-p nil))
       (kill-buffer visited))))

(ert-deftest ashly-the-repl-shows-values-errors-and-printed-text ()
  (ashly-tests-running
    (should (string-suffix-p "user> (+ 1 2)\n3\nuser> " (ashly-tests-enter connection "(+ 1 2)")))
    (should (string-suffix-p "(list 1\n2)\n(1 2)\nuser> " (ashly-tests-enter connection "(list 1\n2)")))
    (should (string-suffix-p "(first ())\n1:1: first of ()\nuser> " (ashly-tests-enter connection "(first ())")))
    (should (string-suffix-p "(print 'hi)\nhi\nhi\nuser> " (ashly-tests-enter connection "(print 'hi)")))))

(ert-deftest ashly-the-repl-remembers-the-last-values ()
  (ashly-tests-running
    (ashly-tests-enter connection "(+ 1 2)")
    (ashly-tests-enter connection "(first ())")
    (should (string-suffix-p "(* #1 10)\n30\nuser> " (ashly-tests-enter connection "(* #1 10)")))
    (should (string-suffix-p "(list #1 #2)\n(30 3)\nuser> " (ashly-tests-enter connection "(list #1 #2)")))))

(ert-deftest ashly-printed-text-is-no-code ()
  (ashly-tests-running
    (should (string-suffix-p "(print \"(a \\\"b\")\n(a \"b\n\"(a \\\"b\"\nuser> "
                             (ashly-tests-enter connection "(print \"(a \\\"b\")")))
    (with-current-buffer (ashly--connection-buffer connection)
      (goto-char (point-max))
      (search-backward "(a \"b")
      (should (eq (get-text-property (point) 'font-lock-face) 'ashly-repl-output-face))
      (forward-char 3)
      (should (nth 4 (syntax-ppss)))
      (should-not (nth 3 (syntax-ppss)))
      (goto-char (point-max))
      (should (= (car (syntax-ppss)) 0))
      (should-not (nth 4 (syntax-ppss))))))

(ert-deftest ashly-return-on-earlier-output-does-nothing-and-on-an-earlier-entry-takes-it-to-the-prompt ()
  (ashly-tests-running
    (ashly-tests-enter connection "(print 'hi)")
    (with-current-buffer (ashly--connection-buffer connection)
      (should (eq (command-remapping #'comint-send-input) #'ashly-repl-return))
      (let ((before (buffer-string)))
        (dolist (shown '("\nhi\n" "user> "))
          (goto-char (point-min))
          (search-forward shown)
          (backward-char 2)
          (ashly-repl-return)
          (should-not (ashly--connection-busy connection))
          (should (equal (buffer-string) before))))
      (goto-char (point-max))
      (insert "(list 2)")
      (goto-char (point-min))
      (search-forward "(print")
      (ashly-repl-return)
      (should-not (ashly--connection-busy connection))
      (should (string-suffix-p "hi\nuser> (print 'hi)" (buffer-substring-no-properties (point-min) (point-max))))
      (should (looking-at-p " 'hi)\\'"))
      (goto-char (point-min))
      (search-forward "(print 'hi)")
      (ashly-repl-return)
      (should (string-suffix-p "hi\nuser> (print 'hi)" (buffer-substring-no-properties (point-min) (point-max))))
      (should (eobp)))))

(ert-deftest ashly-return-in-an-unfinished-entry-starts-a-line ()
  (ashly-tests-running
    (with-current-buffer (ashly--connection-buffer connection)
      (goto-char (point-max))
      (insert "(list 1")
      (ashly-repl-return)
      (should-not (ashly--connection-busy connection))
      (should (string-match-p "(list 1\n[ \t]+\\'" (buffer-string))))))

(ert-deftest ashly-a-file-loads-and-the-repl-switches-to-its-module ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/game.ash"
      (should (equal (ashly--request connection (list :load (ashly--file-module))) "play"))
      (ashly-sync)
      (should (equal (ashly--connection-module connection) "pkg/user1/game")))
    (should (string-suffix-p "pkg/user1/game> (play)\n6\npkg/user1/game> " (ashly-tests-enter connection "(play)")))
    (should (string-suffix-p "user> " (ashly-tests-enter connection "(in-module)")))))

(ert-deftest ashly-a-file-outside-the-module-path-is-a-module-by-its-path ()
  (ashly-tests-running
    (let ((elsewhere (file-name-as-directory (make-temp-file "ashly-elsewhere" t))))
      (unwind-protect
          (progn
            (with-temp-file (expand-file-name "tool.ash" elsewhere)
              (insert "(fn tool () 'tool)\n"))
            (let ((visited (find-file-noselect (expand-file-name "tool.ash" elsewhere))))
              (unwind-protect
                  (with-current-buffer visited
                    (let ((module (concat "{" (file-name-sans-extension (ashly--file-module)) "}")))
                      (should (equal (ashly--request connection (list :load (ashly--file-module)))
                                     "tool"))
                      (ashly--request connection (list :in-module (ashly--file-module)))
                      (should (equal (ashly--connection-module connection) module))))
                (kill-buffer visited)))
            (let ((shown (file-name-sans-extension (expand-file-name "tool.ash" elsewhere))))
              (should (string-suffix-p (format "%s> (tool)\ntool\n%s> " shown shown)
                                       (ashly-tests-enter connection "(tool)")))))
        (delete-directory elsewhere t)))))

(ert-deftest ashly-a-form-compiles-at-its-place-in-the-file ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/dice.ash"
      (goto-char (point-max))
      (insert "(fn broken ()\n  (first ()))\n")
      (search-backward "first")
      (let* ((bounds (ashly--top-level-bounds))
             (start (car bounds)))
        (should (equal (ashly--request connection
                                       (list :compile (ashly--file-module) (line-number-at-pos start) 1
                                             (buffer-substring-no-properties start (cdr bounds))))
                       "broken")))
      (ashly-tests-enter connection "(in-module \"user1/dice.ash\")")
      (should (string-match-p "user1/dice.ash:5:3: first of ()"
                              (ashly-tests-enter connection "(broken)"))))))

(ert-deftest ashly-definitions-are-found-as-the-file-reads-names ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/game.ash"
      (ashly--request connection (list :load (ashly--file-module)))
      (let ((found (xref-backend-definitions 'ashly "dice:double")))
        (should (= (length found) 1))
        (should (equal (xref-location-group (xref-item-location (car found)))
                       (expand-file-name "user1/dice.ash" ashly-tests-root)))
        (should (= (xref-location-line (xref-item-location (car found))) 1)))
      (let ((rust (xref-item-location (car (xref-backend-definitions 'ashly "first")))))
        (should (equal (xref-bogus-location-message rust) "first is written in Rust"))))))

(ert-deftest ashly-a-definition-core-writes-in-ashly-opens-its-text ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/game.ash"
      (ashly--request connection (list :load (ashly--file-module)))
      (let* ((location (xref-item-location (car (xref-backend-definitions 'ashly "map"))))
             (buffer (xref-buffer-location-buffer location)))
        (should (equal (buffer-name buffer) "*ashly core.ash*"))
        (with-current-buffer buffer
          (goto-char (xref-buffer-location-position location))
          (should (looking-at-p "(fn map "))
          (should buffer-read-only)
          (should (equal (ashly--module connection) "ashly"))
          (let ((inner (xref-item-location (car (xref-backend-definitions 'ashly "filter")))))
            (should (eq (xref-buffer-location-buffer inner) buffer))))
        (kill-buffer buffer)))))

(ert-deftest ashly-eldoc-asks-the-process-for-a-files-own-signatures ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/game.ash"
      (ashly--request connection (list :load (ashly--file-module)))
      (goto-char (point-max))
      (insert "(dice:double ")
      (let (shown)
        (should (ashly-eldoc-function (lambda (text &rest _) (setq shown text))))
        (while (not shown)
          (accept-process-output (ashly--connection-process connection) 0.02))
        (should (equal shown "(double n)"))))))

(ert-deftest ashly-completion-asks-the-process-for-the-names-a-file-writes ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/game.ash"
      (ashly--request connection (list :load (ashly--file-module)))
      (goto-char (point-max))
      (insert "(dice:dou")
      (should (equal (ashly-tests-completions "dice:dou") '("dice:double fn")))
      (should (member "play fn" (ashly-tests-completions "pla")))
      (should (member "dice:twice macro" (ashly-tests-completions "dice:tw"))))))

(ert-deftest ashly-completion-offers-core-names-alone-while-a-load-or-compile-runs ()
  (ashly-tests-running
    (with-temp-file (expand-file-name "user1/slow.ash" ashly-tests-root)
      (insert "(fn slow-play () 1)\n(sleep 0.3)\n"))
    (ashly-tests-visiting "user1/slow.ash"
      (let ((settled (lambda ()
                       (let ((deadline (+ (float-time) 5)))
                         (while (and (> (ashly--connection-running connection) 0) (< (float-time) deadline))
                           (accept-process-output (ashly--connection-process connection) 0.02))))))
        (ashly-load-file)
        (goto-char (point-max))
        (should (member "take-while fn" (ashly-tests-completions "tw")))
        (should-not (member "slow-play fn" (ashly-tests-completions "slow-p")))
        (should (= (ashly--connection-running connection) 1))
        (funcall settled)
        (should (member "slow-play fn" (ashly-tests-completions "slow-p")))
        (search-backward "(sleep")
        (ashly-compile-defun)
        (goto-char (point-max))
        (should-not (member "slow-play fn" (ashly-tests-completions "slow-p")))
        (should (= (ashly--connection-running connection) 1))
        (funcall settled)
        (should (member "slow-play fn" (ashly-tests-completions "slow-p")))))))

(ert-deftest ashly-macrostep-expands-a-call-as-the-file-reads-it ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/game.ash"
      (ashly--request connection (list :load (ashly--file-module)))
      (let ((environment (ashly--macrostep-environment)))
        (should (ashly--macrostep-macro-form-p "(dice:twice 3)" environment))
        (should-not (ashly--macrostep-macro-form-p "(play)" environment))
        (should (equal (ashly--macrostep-expand-1 "(dice:twice 3)" environment) "(dice:double 3)"))))))

(ert-deftest ashly-an-expansion-is-broken-into-lines-that-fit ()
  (ashly-tests-with-text "(f "
    (setq fill-column 30)
    (goto-char (point-max))
    (ashly--macrostep-print "(if (= a b) (print \"the same\") (print \"not the same\"))" nil)
    (should (eobp))
    (should (equal (buffer-string) "(f (if (= a b)\n       (print \"the same\")\n       (print \"not the same\"))"))))

(ert-deftest ashly-an-interrupt-stops-the-entry-running-in-the-debugger-which-continues-it ()
  (ashly-tests-running
    (with-current-buffer (ashly--connection-buffer connection)
      (goto-char (point-max))
      (insert "(print 'go) (let ((n 0)) (while (< n 2_000_000) (set n (+ n 1))) n)")
      (ashly-repl-return)
      (should (ashly--connection-busy connection))
      (let ((deadline (+ (float-time) 5)))
        (while (and (not (string-match-p "\ngo\n" (buffer-string))) (< (float-time) deadline))
          (accept-process-output (ashly--connection-process connection) 0.02)))
      (ashly-repl-interrupt))
    (should (string-match-p "\\`Level 1\n1:[0-9:]+ stopped\n\nRestarts:\n  0: \\[abort\\] Return to the top level\n  1: \\[continue\\] Continue from the stop\n"
                            (ashly-tests-stopped connection)))
    (with-current-buffer (ashly--debugger-buffer connection)
      (ashly-debugger-continue))
    (should (string-suffix-p "go\n2_000_000\nuser> " (ashly-tests-answered connection)))))

(ert-deftest ashly-an-error-stops-in-the-debugger-where-frames-show-variables-and-return-values ()
  (ashly-tests-running
    (ashly-tests-enter connection "(fn f (x) (let ((n 3)) (first x) n))")
    (with-current-buffer (ashly--connection-buffer connection)
      (goto-char (point-max))
      (insert "(list (f 5))")
      (ashly-repl-return))
    (should (equal (ashly-tests-stopped connection)
                   "Level 1\n1:24: not of type :list: 5\n\nRestarts:\n  0: [abort] Return to the top level\n\nBacktrace:\n  0: (f 5)\n  1: top level\n"))
    (with-current-buffer (ashly--debugger-buffer connection)
      (should (equal (ashly--debugger-frame-at) 0))
      (ashly-debugger-toggle-details)
      (ashly-tests-settle connection)
      (should (string-match-p "  0: (f 5)\n      place: an entry in user, 1:24\n      x = gone\n      n = 3\n  1: top level"
                              (buffer-string)))
      (ashly-debugger-next-frame)
      (should (equal (ashly--debugger-frame-at) 1))
      (ashly-debugger-previous-frame)
      (let (shown)
        (cl-letf (((symbol-function 'ashly--report) (lambda (_ value) (setq shown value))))
          (ashly-debugger-eval "(* n 2)")
          (ashly-tests-settle connection))
        (should (equal shown "6")))
      (ashly-debugger-return "(+ n 4)" 0))
    (ashly-tests-wait connection)
    (should-not (buffer-live-p (ashly--connection-debugger connection)))
    (should (string-suffix-p "(list (f 5))\n(7)\nuser> " (ashly-tests-answered connection)))))

(ert-deftest ashly-a-frame-is-retried-once-its-function-is-fixed ()
  (ashly-tests-running
    (ashly-tests-enter connection "(fn f (x) (first x))")
    (with-current-buffer (ashly--connection-buffer connection)
      (goto-char (point-max))
      (insert "(list (f 5))")
      (ashly-repl-return))
    (ashly-tests-stopped connection)
    (should (equal (ashly--request connection (list :compile "user" 1 1 "(fn f (x) (* x 2))")) "f"))
    (with-current-buffer (ashly--debugger-buffer connection)
      (ashly-debugger-retry 0))
    (ashly-tests-wait connection)
    (should (string-suffix-p "(list (f 5))\n(10)\nuser> " (ashly-tests-answered connection)))))

(ert-deftest ashly-the-repl-restarts-and-clears ()
  (ashly-tests-running
    (ashly-tests-enter connection "(const a 1)")
    (with-current-buffer (ashly--connection-buffer connection)
      (ashly-repl-restart)
      (should-not (text-property-not-all (point-min) (point-max) 'ashly-history nil))
      (setq connection ashly--repl-connection))
    (should (string-match-p "(const a 1)\na\n; restarted\nuser> 1\n1\nuser> \\'" (ashly-tests-enter connection "1")))
    (should (string-suffix-p "a\n1:1: undefined variable: a\nuser> " (ashly-tests-enter connection "a")))
    (with-current-buffer (ashly--connection-buffer connection)
      (ashly-repl-clear)
      (should (equal (buffer-substring-no-properties (point-min) (point-max)) "user> ")))))

(ert-deftest ashly-core-frames-starts-ashly-listing-cores-frames ()
  (let ((ashly-program "ashly"))
    (should (equal (let ((ashly-core-frames nil)) (ashly--command)) '("ashly" "--server")))
    (should (equal (let ((ashly-core-frames t)) (ashly--command)) '("ashly" "--core-frames" "--server"))))
  (let ((entry "(fn f (x) (first x))\n(list (map 'f '(1)))"))
    (let ((ashly-core-frames nil))
      (ashly-tests-running
        (should (string-suffix-p "  in f at 1:11\n  in top level at 2:7\nuser> " (ashly-tests-enter connection entry)))))
    (let ((ashly-core-frames t))
      (ashly-tests-running
        (should (string-match-p "  in f at 1:11\n  in map at ashly:[0-9]+:[0-9]+\n  in top level at 2:7\nuser> \\'"
                                (ashly-tests-enter connection entry)))))))

(ert-deftest ashly-an-answer-the-repl-cannot-show-leaves-it-ready ()
  (ashly-tests-running
    (cl-letf (((symbol-function 'ashly--send) (lambda (_ _ callback) (funcall callback t "3"))))
      (should (string-suffix-p "1\nashly.el: An answer it cannot show: \"3\"\nuser> " (ashly-tests-enter connection "1"))))
    (cl-letf (((symbol-function 'ashly--send) (lambda (_ _ callback) (funcall callback t '(5 0)))))
      (should (string-suffix-p "2\nashly.el: Wrong type argument: stringp, 5\nuser> " (ashly-tests-enter connection "2"))))
    (should-not (ashly--connection-busy connection))
    (should (string-suffix-p "(+ 1 2)\n3\nuser> " (ashly-tests-enter connection "(+ 1 2)")))))

(defun ashly-tests-hints ()
  "The numbers the REPL's hints show, each with its face, from the first."
  (let ((shown (seq-filter (lambda (overlay) (overlay-get overlay 'before-string)) ashly--repl-hints)))
    (mapcar (lambda (overlay)
              (let ((text (overlay-get overlay 'before-string)))
                (cons (substring-no-properties text) (get-text-property 0 'face text))))
            (sort shown (lambda (one other) (< (overlay-start one) (overlay-start other)))))))

(defun ashly-tests-typed-face ()
  "The face the REPL gives the `##' and digits typed, if any."
  (seq-some (lambda (overlay) (and (not (overlay-get overlay 'before-string)) (overlay-get overlay 'face)))
            ashly--repl-hints))

(ert-deftest ashly-hash-hash-shows-the-values-numbers-and-the-one-its-digits-complete ()
  (ashly-tests-running
    (ashly-tests-enter connection "(+ 1 2)")
    (ashly-tests-enter connection "(first ())")
    (ashly-tests-enter connection "'a")
    (with-current-buffer (ashly--connection-buffer connection)
      (goto-char (point-max))
      (insert "(list ##")
      (ashly--repl-hint)
      (should (equal (ashly-tests-hints) '(("0 " . ashly-repl-hint-face) ("1 " . ashly-repl-hint-face))))
      (should-not (ashly-tests-typed-face))
      (insert "1")
      (ashly--repl-hint)
      (should (equal (ashly-tests-hints) '(("0 " . ashly-repl-hint-face) ("1 " . ashly-repl-hint-match-face))))
      (should (eq (ashly-tests-typed-face) 'ashly-repl-hint-match-face))
      (insert "2")
      (ashly--repl-hint)
      (should (eq (ashly-tests-typed-face) 'font-lock-warning-face))
      (insert " a##")
      (ashly--repl-hint)
      (should-not ashly--repl-hints)
      (delete-region (ashly--repl-mark) (point-max)))
    (should (string-suffix-p "(list ##1 ##0)\n(a 3)\nuser> " (ashly-tests-enter connection "(list ##1 ##0)")))))

(ert-deftest ashly-a-clear-starts-the-values-numbers-over ()
  (ashly-tests-running
    (ashly-tests-enter connection "(+ 1 2)")
    (with-current-buffer (ashly--connection-buffer connection)
      (ashly-repl-clear))
    (should (string-suffix-p "##0\n1:1: not in the history: 0\nuser> " (ashly-tests-enter connection "##0")))
    (ashly-tests-enter connection "'b")
    (should (string-suffix-p "(list ##0 #1 #2)\n(b b ())\nuser> " (ashly-tests-enter connection "(list ##0 #1 #2)")))))

(defun ashly-tests-shown (connection action)
  "Call ACTION and wait until CONNECTION's inspector shows a view, giving its text."
  (let ((buffer (ashly--inspector-buffer connection))
        (deadline (+ (float-time) 5)))
    (with-current-buffer buffer
      (let ((inhibit-read-only t))
        (erase-buffer)))
    (funcall action)
    (while (and (zerop (buffer-size buffer)) (< (float-time) deadline))
      (accept-process-output (ashly--connection-process connection) 0.02))
    (with-current-buffer buffer
      (buffer-substring-no-properties (point-min) (point-max)))))

(defun ashly-tests-push (connection label)
  "Push the button on the line LABEL names in CONNECTION's inspector, giving the view it shows."
  (with-current-buffer (ashly--inspector-buffer connection)
    (goto-char (point-min))
    (search-forward (concat "\n" label ": "))
    (let* ((button (button-at (point)))
           (action (button-get button 'action)))
      (ashly-tests-shown connection (lambda () (funcall action button))))))

(ert-deftest ashly-a-repl-value-opens-in-the-inspector-and-its-parts-in-turn ()
  (ashly-tests-running
    (ashly-tests-enter connection "(list 1 (vector :uint8 2 3))")
    (let ((list "(1 [2 3])\n:list\n\n0: 1\n1: [2 3]\n")
          (vector "[2 3]\n(vector :uint8)\n\nelement type: :uint8\nlength: 2\n0: 2\n1: 3\n"))
      (should (equal (ashly-tests-shown connection
                                        (lambda ()
                                          (with-current-buffer (ashly--connection-buffer connection)
                                            (goto-char (point-max))
                                            (search-backward "(1 [")
                                            (should (eq (lookup-key (get-text-property (point) 'keymap) (kbd "RET"))
                                                        #'ashly-inspect-at-point))
                                            (ashly-inspect-at-point))))
                     list))
      (should (equal (ashly-tests-push connection "1") vector))
      (with-current-buffer (ashly--inspector-buffer connection)
        (should (equal (ashly-tests-shown connection #'ashly-inspector-back) list))
        (should (equal (ashly-tests-shown connection #'ashly-inspector-forward) vector))
        (search-forward "0: ")
        (ashly-inspector-keep))
      (with-current-buffer (ashly--connection-buffer connection)
        (let ((deadline (+ (float-time) 5)))
          (while (and (< (length (ashly--repl-values)) 2) (< (float-time) deadline))
            (accept-process-output (ashly--connection-process connection) 0.02)))
        (should (string-suffix-p "(1 [2 3])\n2\nuser> " (buffer-substring-no-properties (point-min) (point-max))))
        (goto-char (point-max))
        (search-backward "\n2\n")
        (forward-char 2)
        (should (eq (key-binding (kbd "RET")) #'ashly-repl-return))
        (should (equal (ashly-tests-shown connection #'ashly-repl-return)
                       "2\n:uint8\n\nhexadecimal: 0x2\nbinary: 0b10\n")))
      (should (string-suffix-p "(list ##1 #1)\n(2 2)\nuser> " (ashly-tests-enter connection "(list ##1 #1)"))))))

(ert-deftest ashly-the-last-error-the-repl-shows-opens-as-its-table ()
  (ashly-tests-running
    (ashly-tests-enter connection "(first ())")
    (ashly-tests-enter connection "(rest 1)")
    (with-current-buffer (ashly--connection-buffer connection)
      (goto-char (point-max))
      (search-backward "1:1: first of ()")
      (should-not (get-text-property (point) 'ashly-inspect))
      (search-forward "1:1: not of type :list: 1")
      (should (eq (get-text-property (match-beginning 0) 'ashly-inspect) 'error))
      (goto-char (match-end 0)))
    (let ((shown (ashly-tests-shown connection
                                    (lambda ()
                                      (with-current-buffer (ashly--connection-buffer connection)
                                        (ashly-repl-return))))))
      (should (string-match-p "\\`{:kind :type :message \"not of type :list: 1\"" shown))
      (should (string-match-p "\n:frames: ({:function \"top level\"" shown)))
    (with-current-buffer (ashly--connection-buffer connection)
      (ashly-repl-restart)
      (should-not (text-property-not-all (point-min) (point-max) 'ashly-inspect nil)))))

(ert-deftest ashly-a-forms-value-opens-in-the-inspector-from-its-file ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/dice.ash"
      (ashly--request connection (list :load (ashly--file-module)))
      (search-forward "(* n 2)")
      (should (equal (ashly-tests-shown connection #'ashly-inspect-defun)
                     "double\n:symbol\n\nmodule: pkg/user1/dice\nfunction: #[function double]\n"))
      (let ((shown (ashly-tests-push connection "function")))
        (should (string-prefix-p "#[function double]\n:fn\n\nname: double\nplace: " shown))
        (should (string-match-p "user1/dice.ash:1:23\nparameters: (n)\n\\'" shown)))
      (with-current-buffer (ashly--inspector-buffer connection)
        (goto-char (point-min))
        (search-forward "user1/dice.ash:1:23")
        (push-button (match-beginning 0))
        (should (equal (buffer-file-name) (expand-file-name "user1/dice.ash" ashly-tests-root)))
        (should (looking-at-p "(fn double")))
      (goto-char (point-max))
      (insert "(list 1 2)")
      (should (string-prefix-p "(1 2)\n:list\n" (ashly-tests-shown connection #'ashly-inspect-last-expression))))
    (with-current-buffer (ashly--inspector-buffer connection)
      (goto-char (point-min))
      (search-forward "1: 2")
      (should (eql (get-text-property (1- (point)) 'ashly-part) 1)))))

(ert-deftest ashly-the-inspector-shows-a-page-at-a-time-and-notes-its-ashly-ending ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/game.ash"
      (goto-char (point-max))
      (insert "(range 1 205)")
      (should (string-suffix-p "99: 100\nmore, 105 left\n" (ashly-tests-shown connection #'ashly-inspect-last-expression))))
    (with-current-buffer (ashly--inspector-buffer connection)
      (goto-char (point-min))
      (search-forward "more, 105 left")
      (push-button (match-beginning 0))
      (let ((deadline (+ (float-time) 5)))
        (while (and (not (string-match-p "more, 5 left" (buffer-string))) (< (float-time) deadline))
          (accept-process-output (ashly--connection-process connection) 0.02)))
      (should (string-suffix-p "\n100: 101\n" (buffer-substring-no-properties (point-min) (search-forward "100: 101\n"))))
      (should (string-suffix-p "199: 200\nmore, 5 left\n" (buffer-string))))
    (let ((inspector (ashly--inspector-buffer connection)))
      (with-current-buffer (ashly--connection-buffer connection)
        (ashly-repl-quit))
      (setq connection nil)
      (with-current-buffer inspector
        (should (string-suffix-p "; ashly ended\n" (buffer-string)))
        (should-error (ashly-inspector-back) :type 'user-error)
        (kill-buffer)))))

(ert-deftest ashly-a-test-forms-name-is-read-after-test-or-cores-prefix ()
  (dolist (case '(("(test rolls 1)" . "rolls") ("(base:test rolls\n 1)" . "rolls") ("(fn rolls () 1)") ("(test)")))
    (ashly-tests-with-text (concat "(shadow (fn) :as base)\n" (car case))
      (forward-line 1)
      (should (equal (ashly--test-name (point)) (cdr case))))))

(defun ashly-tests-said (connection command)
  "Call COMMAND, then wait until CONNECTION has no request waiting.
Gives the last message shown meanwhile."
  (let ((said nil))
    (cl-letf (((symbol-function 'message)
               (lambda (format &rest arguments)
                 (setq said (substring-no-properties (apply #'format-message format arguments))))))
      (funcall command)
      (let ((deadline (+ (float-time) 5)))
        (while (and (> (hash-table-count (ashly--connection-pending connection)) 0) (< (float-time) deadline))
          (accept-process-output (ashly--connection-process connection) 0.02))))
    said))

(defconst ashly-tests-tested
  "(test adds\n  (assert (= (+ 1 2) 3)))\n\n(test breaks\n  (assert (= (+ 1 1) 3)))\n"
  "A file of one passing test and one failing test.")

(ert-deftest ashly-the-test-at-point-and-a-files-tests-run-and-failures-go-to-their-places ()
  (ashly-tests-running
    (with-temp-file (expand-file-name "user1/tested.ash" ashly-tests-root)
      (insert ashly-tests-tested))
    (ashly-tests-visiting "user1/tested.ash"
      (search-forward "assert")
      (should (equal (ashly-tests-said connection #'ashly-test-at-point) "1 passed"))
      (search-forward "breaks")
      (should (equal (ashly-tests-said connection #'ashly-test-at-point) "0 passed, 1 failed"))
      (goto-char (point-max))
      (insert "(fn other () 1)\n")
      (search-backward "other")
      (should-error (ashly-test-at-point) :type 'user-error)
      (should (equal (ashly-tests-said connection #'ashly-test-file) "1 passed, 1 failed")))
    (with-current-buffer "*ashly tests*"
      (let ((file (expand-file-name "user1/tested.ash" ashly-tests-root)))
        (should (equal (buffer-string)
                       (format "breaks failed\n%s:5:3: assertion failed: (= (+ 1 1) 3), as (= 2 3)\n  in breaks at %s:5:3\n\n1 passed, 1 failed\n"
                               file file)))
        (goto-char (point-min))
        (compilation-next-error 1)
        (should (looking-at (regexp-quote file)))
        (let ((place (compilation--message->loc (get-text-property (point) 'compilation-message))))
          (should (equal (caar (compilation--loc->file-struct place)) file))
          (should (equal (compilation--loc->line place) 5))))
      (kill-buffer))))

(defun ashly-tests-diagnostics ()
  "The text and position of each warning `ashly-flymake' reports in the buffer."
  (let (reported)
    (ashly-flymake (lambda (diagnostics) (setq reported diagnostics)))
    (sort (mapcar (lambda (diagnostic)
                    (list (flymake-diagnostic-text diagnostic) (flymake-diagnostic-beg diagnostic)))
                  reported)
          (lambda (one other) (< (cadr one) (cadr other))))))

(ert-deftest ashly-warnings-of-a-load-replace-the-buffers-and-a-compiles-those-in-its-form ()
  (let ((connection (ashly--make-connection)))
    (ashly-tests-with-text "(fn f (a b) a)\n(fn g (c d) c)\n"
      (ashly--watch connection 1 nil)
      (ashly--mark connection 1 '((1 7 "unused local: b") (2 7 "unused local: d")))
      (should (equal (ashly-tests-diagnostics) '(("unused local: b" 7) ("unused local: d" 22))))
      (ashly--watch connection 2 '(16 . 30))
      (ashly--mark connection 2 nil)
      (should (equal (ashly-tests-diagnostics) '(("unused local: b" 7))))
      (goto-char (point-min))
      (insert "\n")
      (should (equal (ashly-tests-diagnostics) '(("unused local: b" 8))))
      (ashly--watch connection 3 nil)
      (ashly--mark connection 3 nil)
      (should-not (ashly-tests-diagnostics)))))

(ert-deftest ashly-a-load-and-a-compile-mark-their-warnings-on-the-code ()
  (ashly-tests-running
    (with-temp-file (expand-file-name "user1/linted.ash" ashly-tests-root)
      (insert "(fn f (a b)\n  a)\n"))
    (ashly-tests-visiting "user1/linted.ash"
      (let ((settled (lambda ()
                       (let ((deadline (+ (float-time) 5)))
                         (while (and (> (ashly--connection-running connection) 0) (< (float-time) deadline))
                           (accept-process-output (ashly--connection-process connection) 0.02))))))
        (ashly-load-file)
        (funcall settled)
        (should (equal (ashly-tests-diagnostics) '(("unused local: b" 7))))
        (goto-char (point-max))
        (insert "(fn g (c) (let ((d 1)) c))\n")
        (backward-char 2)
        (ashly-compile-defun)
        (funcall settled)
        (should (equal (ashly-tests-diagnostics) '(("unused local: b" 7) ("unused local: d" 34))))))))

(ert-deftest ashly-a-projects-tests-run-in-a-buffer-of-their-own ()
  (ashly-tests-running
    (with-temp-file (expand-file-name "user1/tested.ash" ashly-tests-root)
      (insert ashly-tests-tested))
    (ashly-tests-visiting "user1/tested.ash"
      (ashly-test-project))
    (with-current-buffer "*ashly test*"
      (let ((deadline (+ (float-time) 10)))
        (while (and (get-buffer-process (current-buffer)) (< (float-time) deadline))
          (accept-process-output nil 0.05)))
      (should (eq major-mode 'ashly-tests-mode))
      (should (string-match-p "^user1/tested.ash:5:3: assertion failed" (buffer-string)))
      (should (string-match-p "^1 passed, 1 failed$" (buffer-string)))
      (goto-char (point-min))
      (compilation-next-error 1)
      (should (looking-at "user1/tested.ash:5:3"))
      (kill-buffer))))

(defun ashly-tests-trace (connection)
  "Let CONNECTION's answers arrive, then give its trace buffer's text."
  (ashly-tests-settle connection)
  (with-current-buffer (ashly--trace-buffer connection)
    (buffer-substring-no-properties (point-min) (point-max))))

(ert-deftest ashly-traced-calls-show-as-a-tree-whose-parts-open-in-the-inspector ()
  (ashly-tests-running
    (ashly-tests-enter connection "(fn fact (n) (if (= n 0) 1 (* n (fact (- n 1)))))")
    (with-current-buffer (ashly--connection-buffer connection)
      (should (equal (ashly-tests-said connection (lambda () (ashly-toggle-trace "fact"))) "fact is traced"))
      (should (equal (ashly-tests-said connection (lambda () (ashly-toggle-trace "map"))) "not traceable: map"))
      (ashly-show-trace))
    (ashly-tests-enter connection "(fact 2)")
    (should (equal (ashly-tests-trace connection)
                   (concat "Traced: fact \nEntries: 3\n\n    0 (fact 2) => 2\n    1   (fact 1) => 1\n"
                           "    2     (fact 0) => 1\n")))
    (with-current-buffer (ashly--trace-buffer connection)
      (ashly-trace-toggle-details 1)
      (should (string-match-p (concat "    1   (fact 1) => 1\n          place: an entry in user, 1:1\n"
                                      "          > 1\n          < 1\n    2     (fact 0)")
                              (ashly-tests-trace connection)))
      (goto-char (point-min))
      (search-forward "          > ")
      (should (string-prefix-p "1\n:uint8\n" (ashly-tests-shown connection #'push-button)))
      (ashly-trace-toggle-details 1)
      (should (string-suffix-p "Entries: 3\n\n    0 (fact 2) => 2\n    1   (fact 1) => 1\n    2     (fact 0) => 1\n"
                               (ashly-tests-trace connection)))
      (ashly-trace-clear)
      (should (equal (ashly-tests-trace connection) "Traced: fact \nEntries: 0\n\n"))
      (should (equal (ashly-tests-said connection #'ashly-untrace-all) "Nothing is traced"))
      (should (equal (ashly-tests-trace connection) "Traced: nothing\nEntries: 0\n\n")))
    (let ((trace (ashly--trace-buffer connection)))
      (with-current-buffer (ashly--connection-buffer connection)
        (ashly-repl-quit))
      (setq connection nil)
      (with-current-buffer trace
        (should (string-suffix-p "; ashly ended\n" (buffer-string)))
        (should-error (ashly-trace-refresh) :type 'user-error)
        (kill-buffer)))))

(defun ashly-tests-profile (connection)
  "Let CONNECTION's answers arrive, then give its profile buffer's text."
  (ashly-tests-settle connection)
  (with-current-buffer (ashly--profile-buffer connection)
    (buffer-substring-no-properties (point-min) (point-max))))

(ert-deftest ashly-a-profile-shows-each-functions-time-and-what-it-made-and-writes-a-flame-graph ()
  (ashly-tests-running
    (ashly-tests-enter connection "(fn nap () (sleep 0.03) (list 1))")
    (with-current-buffer (ashly--connection-buffer connection)
      (should (equal (ashly-tests-said connection #'ashly-toggle-profiling) "Profiling is on"))
      (ashly-show-profile))
    (should (equal (ashly-tests-profile connection) "Profiling is on\n\n0 ms profiled\n"))
    (ashly-tests-enter connection "(nap)")
    (let ((shown (ashly-tests-profile connection)))
      (should (string-match-p "\\`Profiling is on\n\n[0-9,]+ ms profiled\nown ms +own % +total ms +total % +function +place\n"
                              shown))
      (should (string-match-p "  sleep +ashly:[0-9]+:1\n" shown))
      (should (string-match-p "  nap +an entry in user, 1:1\n" shown))
      (should (string-suffix-p "\n\ncount  kind  function  place\n    1  list  list      written in Rust\n" shown)))
    (with-current-buffer (ashly--profile-buffer connection)
      (goto-char (point-min))
      (search-forward "  nap")
      (should (equal (ashly-tests-said connection (lambda () (push-button (1- (point)))))
                     "It was defined in an entry in user, 1:1"))
      (let ((flame (make-temp-file "ashly-flame" nil ".folded")))
        (unwind-protect
            (progn
              (should (string-prefix-p "Wrote " (ashly-tests-said connection (lambda () (ashly-write-flame-graph flame)))))
              (with-temp-buffer
                (insert-file-contents flame)
                (should (string-match-p "^top level 1:1;nap 1:1;sleep ashly:[0-9]+:1 [0-9]+$" (buffer-string)))))
          (delete-file flame)))
      (ashly-profile-clear)
      (should (equal (ashly-tests-profile connection) "Profiling is on\n\n0 ms profiled\n")))
    (with-current-buffer (ashly--connection-buffer connection)
      (should (equal (ashly-tests-said connection #'ashly-toggle-profiling) "Profiling is off")))
    (should (equal (ashly-tests-profile connection) "Profiling is off\n\n0 ms profiled\n"))
    (let ((profile (ashly--profile-buffer connection)))
      (with-current-buffer (ashly--connection-buffer connection)
        (ashly-repl-quit))
      (setq connection nil)
      (with-current-buffer profile
        (should (string-suffix-p "; ashly ended\n" (buffer-string)))
        (should-error (ashly-profile-refresh) :type 'user-error)
        (kill-buffer)))))

(defun ashly-tests-stickers ()
  "Each sticker in the buffer as its number, its text, its level and its face."
  (mapcar (lambda (sticker)
            (list (overlay-get sticker 'ashly-sticker)
                  (buffer-substring-no-properties (overlay-start sticker) (overlay-end sticker))
                  (overlay-get sticker 'priority)
                  (let ((face (overlay-get sticker 'face)))
                    (if (consp face) (plist-get face :inherit) face))))
          (ashly--stickers-in (point-min) (point-max))))

(ert-deftest ashly-a-sticker-goes-on-the-form-at-point-and-comes-off-when-its-text-changes ()
  (ashly-tests-with-text "(fn f (x)\n  (+ x \"s\" 1)) ; note"
    (search-forward "1)")
    (backward-char 1)
    (ashly-toggle-sticker)
    (should (equal (mapcar #'cadr (ashly-tests-stickers)) '("(+ x \"s\" 1)")))
    (search-backward "(+")
    (ashly-toggle-sticker)
    (should-not (ashly-tests-stickers))
    (ashly-toggle-sticker)
    (search-forward "x")
    (backward-char 1)
    (ashly-toggle-sticker)
    (let ((first ashly--sticker-count))
      (should (equal (ashly-tests-stickers)
                     `((,(1- first) "(+ x \"s\" 1)" 0 ashly-sticker-placed-face)
                       (,first "x" 1 ashly-sticker-placed-face))))
      (search-forward "\"s")
      (should-error (ashly-toggle-sticker) :type 'user-error)
      (search-forward "note")
      (should-error (ashly-toggle-sticker) :type 'user-error)
      (search-backward "1")
      (ashly-toggle-sticker)
      (should (equal (mapcar #'car (ashly-tests-stickers)) (list (1- first) first (1+ first))))
      (search-backward "x")
      (ashly-toggle-sticker)
      (should (equal (mapcar #'car (ashly-tests-stickers)) (list (1- first) (1+ first))))
      (search-backward "+")
      (forward-char 1)
      (insert "  ")
      (should (equal (mapcar #'car (ashly-tests-stickers)) (list (1- first) (1+ first))))
      (insert "y")
      (should (equal (mapcar #'car (ashly-tests-stickers)) (list (1+ first))))
      (should-not (gethash (1- first) ashly--stickers))
      (ashly-clear-buffer-stickers)
      (should-not (ashly-tests-stickers)))))

(ert-deftest ashly-stickers-arm-when-compiled-record-each-value-and-replay-in-order ()
  (ashly-tests-running
    (with-temp-file (expand-file-name "user1/grow.ash" ashly-tests-root)
      (insert "(fn grow (n)\n  (+ (* n 2) 1))\n"))
    (ashly-tests-visiting "user1/grow.ash"
      (dolist (form '("(n)" "(+" "(*"))
        (search-forward form)
        (goto-char (match-beginning 0))
        (ashly-toggle-sticker))
      (pcase-let ((`(,unarmed ,outer ,inner) (mapcar #'car (ashly-tests-stickers))))
        (should (equal (ashly-tests-said connection #'ashly-compile-defun) "grow (1 sticker did not arm)"))
        (should (equal (mapcar #'cdr (ashly-tests-stickers))
                       '(("(n)" 0 ashly-sticker-placed-face) ("(+ (* n 2) 1)" 0 ashly-sticker-empty-face)
                         ("(* n 2)" 1 ashly-sticker-empty-face))))
        (ashly-tests-enter connection "(in-module \"user1/grow.ash\")")
        (should (string-suffix-p "(list (grow 1) (grow 2))\n(3 5)\npkg/user1/grow> "
                                 (ashly-tests-enter connection "(list (grow 1) (grow 2))")))
        (ashly-tests-settle connection)
        (should (equal (mapcar (lambda (sticker) (nth 3 sticker)) (ashly-tests-stickers))
                       '(ashly-sticker-placed-face ashly-sticker-recordings-face ashly-sticker-recordings-face)))
        (goto-char (point-min))
        (should (equal (ashly-tests-said connection #'ashly-next-sticker) (format "Sticker %d is not armed" unarmed)))
        (should (equal (ashly-tests-said connection #'ashly-next-sticker)
                       (format "Sticker %d has 2 recordings, the newest 5" outer)))
        (should (string-prefix-p "5\n:uint8\n" (ashly-tests-shown connection #'ashly-inspect-sticker)))
        (ashly-replay-stickers)
        (ashly-tests-settle connection)
        (with-current-buffer (ashly--replay-buffer connection)
          (let ((shown (lambda () (buffer-substring-no-properties (point-min) (line-end-position 3)))))
            (should (equal (funcall shown) (format "Recording 0 of 4\nSticker %d on line 2 of grow.ash\n=> 2" inner)))
            (ashly-replay-next)
            (should (equal (funcall shown) (format "Recording 1 of 4\nSticker %d on line 2 of grow.ash\n=> 3" outer)))
            (ashly-replay-next-of-sticker)
            (should (equal (funcall shown) (format "Recording 3 of 4\nSticker %d on line 2 of grow.ash\n=> 5" outer)))
            (should-error (ashly-replay-next) :type 'user-error)
            (ashly-replay-toggle-skip)
            (should (equal (funcall shown) (format "Recording 2 of 4\nSticker %d on line 2 of grow.ash\n=> 4" inner)))
            (should (string-match-p (format "Skipping sticker %d\n" outer) (buffer-string)))
            (ashly-replay-first)
            (should (equal (funcall shown) (format "Recording 0 of 4\nSticker %d on line 2 of grow.ash\n=> 2" inner)))
            (ashly-replay-skip-none)
            (ashly-replay-last)
            (should (string-prefix-p "Recording 3 of 4" (funcall shown)))
            (ashly-replay-clear)
            (ashly-tests-settle connection)
            (should (string-prefix-p "No recordings" (buffer-string)))))
        (should (equal (ashly-tests-said connection #'ashly-toggle-break-on-stickers) "Breaking on stickers is on"))
        (with-current-buffer (ashly--connection-buffer connection)
          (goto-char (point-max))
          (insert "(grow 1)")
          (ashly-repl-return))
        (should (string-match-p (format "\\`Level 1\n.*/user1/grow.ash:2:3: sticker reached: %d\n" outer)
                                (ashly-tests-stopped connection)))
        (should (eq (window-buffer (get-buffer-window (current-buffer))) (current-buffer)))
        (with-current-buffer (ashly--debugger-buffer connection)
          (ashly-debugger-continue))
        (ashly-tests-settle connection)
        (should (string-match-p (format "sticker reached: %d\n" inner) (ashly-tests-stopped connection)))
        (with-current-buffer (ashly--debugger-buffer connection)
          (ashly-debugger-continue))
        (ashly-tests-settle connection)
        (should (string-suffix-p "(grow 1)\n3\npkg/user1/grow> " (ashly-tests-answered connection)))
        (ashly-tests-said connection #'ashly-toggle-break-on-stickers)
        (search-backward "(+")
        (ashly-toggle-sticker)
        (ashly-tests-enter connection "(grow 3)")
        (ashly-tests-settle connection)
        (should (equal (ashly-tests-said connection #'ashly-fetch-stickers) "Fetched the recordings of 1 sticker"))
        (should (equal (ashly-tests-stickers) `((,unarmed "(n)" 0 ashly-sticker-placed-face)
                                                (,inner "(* n 2)" 0 ashly-sticker-recordings-face))))
        (with-current-buffer (ashly--connection-buffer connection)
          (ashly-repl-quit))
        (setq connection nil)
        (should (equal (mapcar (lambda (sticker) (nth 3 sticker)) (ashly-tests-stickers))
                       '(ashly-sticker-placed-face ashly-sticker-placed-face)))))))

(ert-deftest ashly-a-load-arms-the-files-stickers-and-killing-its-buffer-drops-them ()
  (ashly-tests-running
    (let ((visited (find-file-noselect (expand-file-name "user1/dice.ash" ashly-tests-root))))
      (with-current-buffer visited
        (search-forward "(* n 2)")
        (goto-char (match-beginning 0))
        (ashly-toggle-sticker)
        (should (equal (ashly-tests-said connection #'ashly-load-file) "twice"))
        (should (equal (mapcar #'cdr (ashly-tests-stickers)) '(("(* n 2)" 0 ashly-sticker-empty-face)))))
      (ashly-tests-enter connection "(in-module \"user1/dice.ash\")")
      (ashly-tests-enter connection "(double 4)")
      (ashly-tests-settle connection)
      (with-current-buffer visited
        (should (equal (mapcar #'cdr (ashly-tests-stickers)) '(("(* n 2)" 0 ashly-sticker-recordings-face)))))
      (kill-buffer visited)
      (should (equal (ashly--request connection (list :stickers-fetch)) nil)))))

(provide 'ashly-tests)
;;; ashly-tests.el ends here
