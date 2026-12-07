(shadow (string stream) :as base)

(export parse string stream)

(fn parse (text :header false)
  (inner csv-parse text header))

(fn string (rows)
  (inner csv-string (collect rows)))

(fn stream (chunks :header false)
  (let ((source (base:stream chunks))
        (reader (inner csv-reader header)))
    (base:stream (fn (end)
                   (block found
                     (while true
                       (let ((got (inner reader-next reader end)))
                         (if (= got reader)
                             (inner reader-feed reader (call source end) end)
                             (return found got)))))))))
