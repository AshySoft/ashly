(export roll)

(fn clamp-face (n)
  (min n 6))

(fn roll (n)
  (+ n 1))

(test roll-stays-in-range
  (assert (<= 1 (roll 6) 6)))

(test clamp-keeps-six
  (assert (= (clamp-face 9) 6)))

(fn checked (n)
  (assert (= n 2)))

(test checks-by-a-helper
  (checked (roll 6)))
