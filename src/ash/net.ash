(require (ashly tls))

(export lines read write tls close)

(fn read (socket count)
  (tls:reading socket (fn (started) (inner net-read socket count started))))

(fn write (socket data)
  (tls:writing socket data (fn (started) (inner net-write socket data started))))

(fn lines (socket)
  (stream (fn (end)
            (tls:reading socket (fn (started) (inner net-line socket end started))))))

(fn tls (socket)
  (tls:start socket))

(fn close (handle)
  (let ((goodbye (inner net-close handle)))
    (if (empty? goodbye)
        ()
        (begin
          (defer (inner net-close handle))
          (tls:leave handle (first goodbye))
          ()))))
