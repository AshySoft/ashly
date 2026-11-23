(var hits 0)
(fn same (x y) (#/both x y))
(fn both (x y) (equal x y))
(macro hit () '(set #/hits (+ #/hits 1)))
