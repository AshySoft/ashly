(export lines)

(fn lines (socket)
  (stream (fn (end) (inner net-line socket end))))
