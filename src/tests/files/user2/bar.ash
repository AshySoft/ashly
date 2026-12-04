(require (ashly bits) :as f)
(export masks?)
(macro masks? (a b) `(= (#f/and ,a ,b) ,b))
