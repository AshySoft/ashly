(export same check)
(load user2/bar)
(fn same (x y) false)
(fn check () (list (same 1 1) (#bar/same? 1 1)))
