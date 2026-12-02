(export same check)
(require user2/bar :as bar)
(fn same (x y) false)
(fn check () (list (same 1 1) (#bar/same? 1 1)))
