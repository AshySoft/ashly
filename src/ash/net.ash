(export lines read write)

(fn read (socket count)
  (inner net-read socket count (inner net-started)))

(fn write (socket data)
  (inner net-write socket data (inner net-started)))

(fn lines (socket)
  (stream (fn (end) (inner net-line socket end (inner net-started)))))
