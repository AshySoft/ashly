(require dice)

(print "main ran")

(test rolls-from-main
  (assert (= (dice:roll 1) 2)))
