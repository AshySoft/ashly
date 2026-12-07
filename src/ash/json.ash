(shadow (string stream) :as base)

(export parse string stream)

(fn parse (text)
  (inner json-parse text))

(fn string (value :indent 0)
  (inner json-string value indent))

(fn stream (chunks :at false)
  (let ((source (base:stream chunks))
        (reader (inner json-reader at)))
    (base:stream (fn (end)
                   (block found
                     (while true
                       (let ((got (inner reader-next reader end)))
                         (if (= got reader)
                             (inner reader-feed reader (call source end) end)
                             (return found got)))))))))
