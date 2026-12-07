(shadow (stream) :as base)

(export compress decompress stream)

(fn pieces (data)
  (if (or (string? data)
          (int? data)
          (and (vector? data) (= (vector-type data) :uint8))
          (not (type? data :series)))
      (list data)
      data))

(fn compress (data :level 6)
  (let ((state (inner encoder :deflate level)))
    (for (chunk (pieces data))
      (inner encoder-feed state chunk))
    (inner encoder-end state)))

(fn stream (chunks)
  (let ((source (base:stream (pieces chunks)))
        (reader (inner decoder :deflate)))
    (base:stream (fn (end)
                   (block found
                     (while true
                       (let ((got (inner reader-next reader end)))
                         (if (= got reader)
                             (inner reader-feed reader (call source end) end)
                             (return found got)))))))))

(fn decompress (data)
  (inner bytes-joined (collect (stream data))))
