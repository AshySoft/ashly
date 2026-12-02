(export ping)
(load pong)
(fn ping (n) (if (= n 0) (quote ping) (#pong/pong (- n 1))))
