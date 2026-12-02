(export #max same both)
(fn #max (x y) 'mine)
(macro same (x y) `(#max ,x ,y))
(macro both (x y) `(list (#max ,x ,y) (max ,x ,y)))
