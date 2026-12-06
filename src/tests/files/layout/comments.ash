;;; A file's heading
; top comment

(fn f (x y) ; after the parameters
  ;; before the body
  (+ x y))

(list ; after the head
 1
 2)

(let ; after let
    ((a 1))
  ; before the body

  a)

(f a
   ; before b
   b)

(f a
   b ; after b
   )

(begin
  (first a)
  ; at the end
  )

{name "elf" ; the name
 age 3}

(require (ashly os)) ; the system
; last comment
