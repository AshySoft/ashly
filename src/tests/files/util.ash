(export util twice)
(#main/loaded)
(fn util () 'util)
(macro twice (form) `(list ,form ,form))
