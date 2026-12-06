(shadow (find split replace) :as base)

(export find find-all split replace escape)

(fn find (text pattern)
  (inner regex-find text pattern))

(fn find-all (text pattern)
  (inner regex-find-all text pattern))

(fn split (text pattern)
  (inner regex-split text pattern))

(fn replace (text pattern new)
  (let ((parts (inner regex-split text pattern))
        (matches (inner regex-find-all text pattern)))
    (if (or (string? new) (fn? new))
        (join (cons (first parts)
                    (chain (map (fn ((found part))
                                  (list (if (string? new) new (call new found)) part))
                                (zip matches (rest parts))))))
        (error (string "not of type :string or :fn: " (inner culprit new)) :kind :type))))

(fn escape (text)
  (inner regex-escape text))
