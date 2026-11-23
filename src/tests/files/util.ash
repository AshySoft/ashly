(set loads (+ loads 1))
(fn util () 'util)
(macro twice (form) `(list ,form ,form))
