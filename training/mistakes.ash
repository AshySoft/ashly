(fn checked (n)
  (if (= 0 (mod n 5))
      (error "a multiple of five" :data {:n n})
      (= 0 (mod n 7))
      (first n)
      n))

(fn settled (n)
  (let ((state {:open true :n n}))
    (defer (set state (put state :open false)))
    (try (checked n)
         (fn (e kind)
           (case kind
             (:error (get e :data :n))
             (:type -1))))))

(fn searched (rows wanted)
  (block found
    (for (row rows)
      (for (value row)
        (if (= value wanted) (return found (list row value)) ())))
    ()))

(macro unless (test form more...) `(if ,test () (begin ,form ,@more)))

(let ((total 0)
      (rows (partition (range 1 100) 10)))
  (for (i 8_000)
    (inc total :by (settled i))
    (unless (empty? (searched rows (mod i 130))) (inc total)))
  (list total (try (assert (= 1 2)) (fn (e kind) kind))))
