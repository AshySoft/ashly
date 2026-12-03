(require ./util :as util)
(require /bits :as b)
(export roll)
(fn roll () (list #util/n (#b/and 6 3)))
