(shadow (list) :as base)

(export walk lines chunks granted?)

(fn lines (path)
  (let ((reader (inner file-reader path)))
    (stream (fn (end) (inner file-line reader end)))))

(fn granted? (path :write false)
  (inner file-granted path write))

(fn chunks (path)
  (let ((reader (inner file-reader path)))
    (stream (fn (end) (inner file-chunk reader end)))))

(fn walk (path :into (always true))
  (let ((pending ())
        (reached path)
        (root true))
    (stream (fn (end)
              (if (and reached
                       (or root
                           (and (= (get (info reached) :kind) :directory)
                                (call into reached))))
                  (set pending (cons (list reached) pending))
                  ())
              (set reached false)
              (set root false)
              (block found
                (while true
                  (if (empty? pending)
                      (return found end)
                      (empty? (first pending))
                      (set pending (rest pending))
                      (begin
                        (set reached (first (first pending)))
                        (set pending (cons (rest (first pending)) (rest pending)))
                        (return found reached)))))))))
