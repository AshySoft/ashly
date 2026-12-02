(export pong)
(fn pong (n) (if (= n 0) (quote pong) (#ping/ping (- n 1))))
