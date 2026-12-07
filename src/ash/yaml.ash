(shadow (string stream) :as base)

(export parse string stream)

(fn parse (text)
  (inner yaml-parse text))

(fn string (value)
  (inner yaml-string value))

(fn stream (chunks)
  (let ((source (base:stream chunks))
        (reader (inner yaml-reader)))
    (base:stream (fn (end)
                   (block found
                     (while true
                       (let ((got (inner reader-next reader end)))
                         (if (= got reader)
                             (inner reader-feed reader (call source end) end)
                             (return found got)))))))))
