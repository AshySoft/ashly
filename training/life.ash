(const row 1000)
(const beside [-1001 -1000 -999 -1 1 999 1000 1001])

(fn stepped (cells)
  (let ((near {})
        (next #{}))
    (for (cell cells)
      (for (step beside)
        (let ((other (+ cell step)))
          (set near (put near other (+ 1 (if (has-key? near other) (get near other) 0)))))))
    (for ((cell count) near)
      (if (or (= count 3) (and (= count 2) (has? cells cell)))
          (set next (append next cell))
          ()))
    next))

(fn placed (shape x y)
  (map (fn ((across down)) (+ (* row (+ down y)) across x)) shape))

(let ((cells (set-of (placed '((1 0) (2 1) (0 2) (1 2) (2 2)) 100 100)...
                     (placed '((0 0) (1 0) (2 0) (1 1)) 200 200)...)))
  (for (i 220) (set cells (stepped cells)))
  (length cells))
