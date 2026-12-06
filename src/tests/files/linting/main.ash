(require (ashly os))
(require helper)

(fn greet (name punctuation)
  (print (string "hello " name)))

(helper:shout (greet (quote you) 1 2))
(print (quote never-runs))
