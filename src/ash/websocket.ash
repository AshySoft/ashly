(require (ashly tls))

(export connect send receive)

(fn connect (url)
  (let (((encrypted host port) (inner websocket-url url))
        (socket (inner net-connect host port)))
    (if encrypted (tls:start socket) ())
    (let (((websocket request) (inner websocket-open socket url)))
      (written websocket request)
      (tls:reading websocket (fn (started) (inner websocket-accepted websocket started)))
      websocket)))

(fn written (websocket frame)
  (tls:writing websocket frame (fn (started) (inner websocket-write websocket frame started))))

(fn send (websocket data)
  (written websocket (inner websocket-frame websocket data))
  data)

(fn receive (websocket)
  (let ((got (tls:reading websocket (fn (started) (inner websocket-next websocket started)))))
    (if (list? got)
        (let (((frame last) got))
          (if last (try (written websocket frame) (fn (e kind) ())) (written websocket frame))
          (receive websocket))
        got)))
