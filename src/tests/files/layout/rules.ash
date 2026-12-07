#!/usr/bin/env -S ashly --script
(require (ashly process))
(require (ashly http) :as web)
(shadow (int8 int16 int32 int64 uint8 uint16 uint32 uint64 float32 float64 vector fill broadcast
              first)
        :as base)

(export f g alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho
        sigma tau upsilon phi chi psi omega)

(fn f (x y :by 1) (+ x y by))
(fn g (a) (f a a :by 2))
(macro twice (form) `(begin ,form ,form))
(record point (x :int64) (y :int64 :default 0))

(fn shapes (item)
  (if (int? item)
      'integer
      (string? item)
      'string
      'other))

(fn walk (items)
  (let ((seen 0)
        (total 0))
    (for (item items)
      (set seen (+ seen 1)
           total (+ total item)))
    (list seen total)))

(fn calls (path)
  (process:run "git"
               "status"
               :directory "/home/someone/projects/a-rather-long-name"
               :environment {path "/usr/bin"})
  (web:request "https://example.com/some/long/path/that/goes/on" :method :post :body "hello there")
  (collect (map (fn (x) (* x x)) (range 1 1000))
           :as :vector
           :more "padding text that runs past the width")
  (get {name "elf" age 3 home "a very long place name that goes on" kind :wood-elf origin "far"}
       :name)
  (f 1
     2
     :by 3)
  (g (base:first (list (f 1 2 :by 3)
                       (f 4 5 :by 6)
                       (f 7 8 :by 9)
                       (f 10 11 :by 12)
                       (f 13 14 :by 15))))
  (stream (fn (end)
            (call path end)))
  (flet ((step (a b :by 1) (+ a b by))
         (other (x) (step x x :by 22222222222222222 :again 33333333333333333333333333)))
    (step 1 2 :by 3))
  (case path
    ((a b)
     (if (= path 'a)
         (first (list 'a-rather-long-value 'another-long-value))
         (second (list 'more 'values))))
    (c 'c))
  (begin (twice (print path)) path))

(const table '(alpha beta gamma
                     delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma
                     tau upsilon phi))
(const numbers [1 2 3
                4 5 6])
(const kinds #{elf orc
               troll})
(fn seen (x) (has? `#{,x ,@(list x)} x))
(walk (list 1 2 3)...)
