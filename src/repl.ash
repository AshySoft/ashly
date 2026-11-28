(var value1 ())
(var value2 ())
(var value3 ())

(macro in-module (module)
  `(inner in-module ',module))
