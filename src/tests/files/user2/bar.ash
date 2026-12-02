(export same?)
(require user1/foo :as f)
(macro same? (a b) `(#f/same ,a ,b))
