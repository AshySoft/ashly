(fn squares (n)
  (map (fn (x) (* x x)) (range 1 n)))

(fn primes (n)
  (let ((seen 2))
    (take (produce (block found
                     (while true
                       (let ((x seen))
                         (inc seen)
                         (if (every? (fn (d) (not (= 0 (mod x d))))
                                     (take-while (fn (d) (<= (* d d) x)) (range 2 x)))
                             (return found x)
                             ())))))
          n)))

(let ((total 0))
  (for (round 60)
    (set total (+ total
                  (reduce '+ (filter 'odd? (squares 300)) 0)
                  (reduce '+ (map (fn ((a b)) (* a b)) (zip (range 1 200) (range 200 1 :by -1))) 0)
                  (length (collect (partition (stream (range 1 500)) 7)))
                  (length (distinct (map (partial mod 1000) (range 1 80))))
                  (first (find (fn ((x y)) (> y 50)) (zip (range 0 100) (stream (squares 100))))))))
  (for (round 6) (inc total :by (reduce '+ (collect (primes 120)) 0)))
  (list total
        (collect (drop (take (cycle '(a b c)) 8) 3))
        (flatten (interleave '(1 2) '((3) (4))))))
