(shadow (time) :as base)

(export urandom time monotonic arguments input-lines input-bytes print-error exit
        terminal? terminal-width
        home-dir config-dir data-dir cache-dir temp-dir runner-dir runner-file module-path)

(fn urandom (count)
  (inner urandom count))

(fn time ()
  (inner time))

(fn monotonic ()
  (inner clock))

(fn arguments ()
  (inner arguments))

(fn input-lines ()
  (stream (fn (end) (inner input-line end))))

(fn input-bytes ()
  (inner input-bytes))

(fn print-error (value :end "\n")
  (inner print-error value end))

(fn exit (status)
  (inner exit status))

(fn terminal? (stream)
  (inner terminal stream))

(fn terminal-width (stream)
  (inner terminal-width stream))

(const home-dir (inner place :home))
(const config-dir (inner place :config))
(const data-dir (inner place :data))
(const cache-dir (inner place :cache))
(const temp-dir (inner place :temp))
(const runner-dir (inner place :runner-dir))
(const runner-file (inner place :runner-file))
(const module-path (inner place :module-path))
