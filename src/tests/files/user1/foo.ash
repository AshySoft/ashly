(const hits 0)
(fn same (x y) (#both x y))
(fn both (x y) (= x y))
(macro hit () '(+ #hits 1))
