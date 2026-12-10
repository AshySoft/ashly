(const text
       "The old lighthouse keeper climbed the stairs twice a day, once at dusk and once at dawn. Nobody in the village knew how long the keeper had lived there; some said forty years, others said the keeper came with the stones.")

(fn cleaned (word)
  (down-case (trim word :of (fn (letter) (has? ".,;:!?" letter)))))

(fn counted (words)
  (let ((counts {}))
    (for (word words)
      (if (empty? word)
          ()
          (set counts (put counts word (+ 1 (if (has-key? counts word) (get counts word) 0))))))
    counts))

(fn wrapped (words width)
  (let ((lines ())
        (line ())
        (used 0))
    (for (word words)
      (let ((size (length word)))
        (if (> (+ used size 1) width)
            (begin
              (set lines (cons (join (reverse line) :separator " ") lines))
              (set line (list word)
                   used size))
            (begin (set line (cons word line)) (inc used :by (+ size 1))))))
    (reverse (cons (join (reverse line) :separator " ") lines))))

(fn vowels (word)
  (count (fn (letter) (has? "aeiou" letter)) word))

(let ((longest 0)
      (seen 0))
  (for (i 500)
    (let ((words (map 'cleaned (split text))))
      (set seen (+ seen (length (counted words)) (reduce '+ (map 'vowels words) 0)))
      (set longest (max longest (reduce 'max (map 'length (wrapped words (+ 30 (mod i 30)))) 0)))))
  (list seen
        longest
        (replace (up-case (slice text :to 24)) "OLD" "NEW")
        (starts-with? text "The")))
