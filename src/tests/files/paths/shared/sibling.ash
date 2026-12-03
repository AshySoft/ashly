(require ./json :as json)
(export p)
(fn p () (#json/parse 1))
