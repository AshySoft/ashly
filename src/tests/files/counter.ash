(export loaded loads)
(let ((n 0))
  (fn loaded () (set n (+ n 1)))
  (fn loads () n))
