;;; ashly-tests.el --- Tests of ashly.el  -*- lexical-binding: t; -*-

;;; Commentary:

;; Run with: emacs --batch -L . -l ashly-tests.el -f ert-run-tests-batch-and-exit
;; The tests that talk to a running ashly use `ashly-tests-program', the
;; environment's ASHLY_PROGRAM or a debug build beside this checkout, and
;; are skipped when it is missing.

;;; Code:

(require 'ert)
(require 'ashly)

(defvar ashly-tests-program
  (or (getenv "ASHLY_PROGRAM")
      (expand-file-name "~/code/rust/ashyo/ashly/target/x86_64-unknown-linux-musl/debug/ashly")))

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
  (ashly-tests-with-text "(#user1/foo/same rest... :key)"
    (forward-char 1)
    (should (equal (thing-at-point 'symbol t) "#user1/foo/same"))
    (search-forward "rest")
    (should (equal (thing-at-point 'symbol t) "rest..."))
    (search-forward ":ke")
    (should (equal (thing-at-point 'symbol t) ":key"))))

(ert-deftest ashly-brackets-and-braces-are-delimiters ()
  (ashly-tests-with-text "[1 {a (b)} 2]"
    (forward-sexp 1)
    (should (eobp))
    (goto-char 4)
    (forward-sexp 1)
    (should (equal (buffer-substring 4 (point)) "{a (b)}"))))

(ert-deftest ashly-highlights-forms-names-and-literals ()
  (let ((text "(fn twice (x) (map 'first [1 2]) :size pi true #foo/bar 1_000 rest...) ; note"))
    (should (eq (ashly-tests-face-at text "fn") 'font-lock-keyword-face))
    (should (eq (ashly-tests-face-at text "twice") 'font-lock-function-name-face))
    (should (eq (ashly-tests-face-at text "map") 'font-lock-builtin-face))
    (should (eq (ashly-tests-face-at text ":size") 'font-lock-builtin-face))
    (should (eq (ashly-tests-face-at text "pi") 'font-lock-constant-face))
    (should (eq (ashly-tests-face-at text "true") 'font-lock-constant-face))
    (should (eq (ashly-tests-face-at text "#foo/") 'font-lock-preprocessor-face))
    (should (eq (ashly-tests-face-at text "1_000") 'font-lock-number-face))
    (should (eq (ashly-tests-face-at text "...") 'font-lock-keyword-face))
    (should (eq (ashly-tests-face-at text "; note") 'font-lock-comment-delimiter-face))))

(ert-deftest ashly-highlights-what-a-definition-names ()
  (should (eq (ashly-tests-face-at "(var hits 0)" "hits") 'font-lock-variable-name-face))
  (should (eq (ashly-tests-face-at "(record point x)" "point") 'font-lock-type-face))
  (should (eq (ashly-tests-face-at "(fn (x) x)" "fn") 'font-lock-keyword-face))
  (should-not (ashly-tests-face-at "(fn (x) x)" "x")))

(defun ashly-tests-indented (text)
  "TEXT with every line indented as `ashly-mode' indents it."
  (ashly-tests-with-text (replace-regexp-in-string "^ +" "" text)
    (indent-region (point-min) (point-max))
    (buffer-string)))

(ert-deftest ashly-indents-definitions-and-bodies ()
  (dolist (text '("(fn twice (x)\n  (* x 2))"
                  "(fn (x)\n  x)"
                  "(method hit ([orc a])\n  1)"
                  "(record point\n  x\n  (y :default 0))"
                  "(let ((a 1)\n      (b 2))\n  (+ a b))"
                  "(for (x xs)\n  (print x))"
                  "(case x\n  (a 1)\n  (b 2))"
                  "(flet ((helper (x)\n         (+ x 1)))\n  (helper 2))"
                  "(if a\n    1\n    b)"
                  "(list 1\n      2)"))
    (should (equal (ashly-tests-indented text) text))))

(ert-deftest ashly-indents-vectors-and-tables-under-their-first-element ()
  (should (equal (ashly-tests-indented "{name \"elf\"\n age 3}") "{name \"elf\"\n age 3}"))
  (should (equal (ashly-tests-indented "(f [1 2\n 3])") "(f [1 2\n    3])")))

(ert-deftest ashly-a-files-module-is-its-path-from-the-root ()
  (let ((connection (ashly--make-connection :root "/work/game/")))
    (with-temp-buffer
      (setq buffer-file-name "/work/game/user1/combat.ash")
      (should (equal (ashly--file-module connection) "user1/combat"))
      (dolist (file '("/work/elsewhere/a.ash" "/work/game/Big.ash" "/work/game/a.lisp" "/work/game/user.ash"))
        (setq buffer-file-name file)
        (should-error (ashly--file-module connection) :type 'user-error)))))

(ert-deftest ashly-takes-each-whole-message-from-what-arrives ()
  (let* ((connection (ashly--make-connection))
         (text (encode-coding-string "(:output \"é\")" 'utf-8))
         (framed (concat (format "%08x" (length text)) text)))
    (setf (ashly--connection-inbox connection) (substring framed 0 10))
    (should-not (ashly--take connection))
    (setf (ashly--connection-inbox connection) (concat framed framed))
    (should (equal (ashly--take connection) '(:output "é")))
    (should (equal (ashly--take connection) '(:output "é")))
    (should-not (ashly--take connection))))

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
            connection)
       (make-directory (expand-file-name "user1" ashly-tests-root))
       (with-temp-file (expand-file-name "user1/dice.ash" ashly-tests-root)
         (insert "(fn double (n)\n  (* n 2))\n(macro twice (form) `(double ,form))\n"))
       (with-temp-file (expand-file-name "user1/game.ash" ashly-tests-root)
         (insert "(load ./dice)\n(fn play () (#dice/twice 3))\n"))
       (unwind-protect
           (progn
             (setq connection (ashly--start ashly-tests-root))
             ,@body)
         (when connection
           (with-current-buffer (ashly--connection-buffer connection)
             (ashly-repl-quit)))
         (delete-directory ashly-tests-root t)))))

(defun ashly-tests-wait (connection)
  "Wait until CONNECTION's REPL shows its prompt again."
  (let ((deadline (+ (float-time) 5)))
    (while (and (ashly--connection-busy connection) (< (float-time) deadline))
      (accept-process-output (ashly--connection-network connection) 0.02))))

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
      (should (equal (ashly--request connection (list :load (ashly--file-module connection))) "#user1/game/play"))
      (ashly-sync)
      (should (equal (ashly--connection-module connection) "user1/game")))
    (should (string-suffix-p "user1/game> (play)\n6\nuser1/game> " (ashly-tests-enter connection "(play)")))
    (should (string-suffix-p "user> " (ashly-tests-enter connection "(in-module user)")))))

(ert-deftest ashly-a-form-compiles-at-its-place-in-the-file ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/dice.ash"
      (goto-char (point-max))
      (insert "(fn broken ()\n  (first ()))\n")
      (search-backward "first")
      (let* ((bounds (ashly--top-level-bounds))
             (start (car bounds)))
        (should (equal (ashly--request connection
                                       (list :compile "user1/dice" (line-number-at-pos start) 1
                                             (buffer-substring-no-properties start (cdr bounds))))
                       "#user1/dice/broken")))
      (should (string-match-p "user1/dice.ash:5:3: first of ()"
                              (ashly-tests-enter connection "(#user1/dice/broken)"))))))

(ert-deftest ashly-definitions-are-found-as-the-file-reads-names ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/game.ash"
      (ashly--request connection (list :load "user1/game"))
      (let ((found (xref-backend-definitions 'ashly "#dice/double")))
        (should (= (length found) 1))
        (should (equal (xref-location-group (xref-item-location (car found)))
                       (expand-file-name "user1/dice.ash" ashly-tests-root)))
        (should (= (xref-location-line (xref-item-location (car found))) 1)))
      (let ((core (xref-item-location (car (xref-backend-definitions 'ashly "map")))))
        (should (equal (xref-bogus-location-message core) "map is core's"))))))

(ert-deftest ashly-macrostep-expands-a-call-as-the-file-reads-it ()
  (ashly-tests-running
    (ashly-tests-visiting "user1/game.ash"
      (ashly--request connection (list :load "user1/game"))
      (let ((environment (ashly--macrostep-environment)))
        (should (ashly--macrostep-macro-form-p "(#dice/twice 3)" environment))
        (should-not (ashly--macrostep-macro-form-p "(play)" environment))
        (should (equal (ashly--macrostep-expand-1 "(#dice/twice 3)" environment) "(#user1/dice/double 3)"))))))

(ert-deftest ashly-an-expansion-is-broken-into-lines-that-fit ()
  (ashly-tests-with-text "(f "
    (setq fill-column 30)
    (goto-char (point-max))
    (ashly--macrostep-print "(if (= a b) (print \"the same\") (print \"not the same\"))" nil)
    (should (eobp))
    (should (equal (buffer-string) "(f (if (= a b)\n       (print \"the same\")\n       (print \"not the same\"))"))))

(ert-deftest ashly-an-interrupt-stops-the-entry-running ()
  (ashly-tests-running
    (with-current-buffer (ashly--connection-buffer connection)
      (goto-char (point-max))
      (insert "(while true 1)")
      (ashly-repl-return)
      (should (ashly--connection-busy connection))
      (ashly-repl-interrupt))
    (ashly-tests-wait connection)
    (should (string-suffix-p "stopped\nuser> " (with-current-buffer (ashly--connection-buffer connection)
                                                 (buffer-substring-no-properties (point-min) (point-max)))))))

(ert-deftest ashly-the-repl-restarts-and-clears ()
  (ashly-tests-running
    (ashly-tests-enter connection "(var a 1)")
    (with-current-buffer (ashly--connection-buffer connection)
      (ashly-repl-restart)
      (setq connection ashly--repl-connection))
    (should (string-match-p "(var a 1)\n#user/a\n; restarted\nuser> 1\n1\nuser> \\'" (ashly-tests-enter connection "1")))
    (should (string-suffix-p "a\n1:1: undefined variable: a\nuser> " (ashly-tests-enter connection "a")))
    (with-current-buffer (ashly--connection-buffer connection)
      (ashly-repl-clear)
      (should (equal (buffer-substring-no-properties (point-min) (point-max)) "user> ")))))

(provide 'ashly-tests)
;;; ashly-tests.el ends here
