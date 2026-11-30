(const value1 ())
(const value2 ())
(const value3 ())

(fn history (number)
  (inner history number))

(macro in-module (module)
  `(inner in-module ',module))
