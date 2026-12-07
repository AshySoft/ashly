(require (ashly time))
(shadow (string) :as base)

(export parse string)

(fn parse (text)
  (let (((document stamps) (inner toml-parse text)))
    (if (empty? stamps)
        document
        (inner toml-dated document stamps (map 'time:parse stamps)))))

(fn stamp (value)
  (if (type? value 'time:instant)
      (time:string value :zone "+00:00")
      (time:string value)))

(fn string (table)
  (let ((times (inner toml-times table)))
    (inner toml-string table times (map (fn (time) (stamp time)) times))))
