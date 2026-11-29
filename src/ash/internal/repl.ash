(var value1 ())
(var value2 ())
(var value3 ())

(fn history (number)
  (inner history number))

(macro in-module (module)
  `(inner in-module ',module))
