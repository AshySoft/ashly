(fn #/equal (x y) 'mine)
(macro same (x y) `(#/equal ,x ,y))
(macro both (x y) `(list (#/equal ,x ,y) (equal ,x ,y)))
