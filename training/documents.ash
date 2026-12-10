(require (ashly json))
(require (ashly csv))
(require (ashly regex))

(fn person (i)
  {"id" i
   "name" (string "Person " i)
   "tags" (list "a" (string "t" (mod i 5)))
   "score" (/ i 4.0)
   "active" (even? i)})

(fn report (rows)
  (csv:string (cons '("name" "score")
                    (map (fn (row) (list (get row "name") (string (get row "score")))) rows))))

(let ((text (json:string (map 'person (range 1 120))))
      (found 0))
  (for (round 25)
    (let ((rows (json:parse text)))
      (let ((best (sort (filter (fn (row) (get row "active")) rows)
                        :by (fn (row) (get row "score"))
                        :reverse true)))
        (inc found :by (length (csv:parse (report best))))
        (inc found
             :by (length (regex:find-all (string (get best 0 "name")
                                                 ", tel 555-01"
                                                 round
                                                 " or 555-0199")
                                         "[0-9]{3}-[0-9]{4}"))))))
  (list found (length text) (regex:replace "2026-12-09" #"\d+" (fn (found) (length (get found :text))))))
