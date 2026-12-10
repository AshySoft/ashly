(record item name (kind :default 'tool) (price :int64) (stock :int64))
(const kinds [tool food cloth book])

(fn stocked (n)
  (let ((items {}))
    (for (i n)
      (set items (put items
                      i
                      (item :name (string "item-" i)
                            :kind (nth kinds (mod i 4))
                            :price (+ 5 (mod (* i 37) 90))
                            :stock (mod i 12)))))
    items))

(fn sold (items id count)
  (let ((held (get items id)))
    (if (< (get held :stock) count)
        items
        (put items id (put held :stock (- (get held :stock) count))))))

(fn worth (items)
  (let ((by {}))
    (for (it (values items))
      (let ((kind (get it :kind)))
        (set by (put by
                     kind
                     (+ (* (get it :price) (get it :stock))
                        (if (has-key? by kind) (get by kind) 0))))))
    by))

(let ((items (stocked 800)))
  (for (day 60)
    (for (order 250)
      (let ((id (mod (+ (* day 31) (* order 7)) 800)))
        (set items (sold items id (+ 1 (mod order 3))))
        (if (< (get items id :stock) 2) (set items (put items id :stock 9)) ()))))
  (for ((kind total) (sort (worth items)))
    (print (string (pad kind :end 8) (pad total :start 10)))))
