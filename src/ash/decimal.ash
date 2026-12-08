(shadow (+ - * / < <= > >= round string int float64) :as base)

(export decimal + - * / round < <= > >= string float64 int)

(record (decimal :maker %decimal) (digits :int) (places :int))

(fn refuse (message value kind)
  (error (base:string message ": " (inner written value)) :kind kind))

(fn made (digits places)
  (if (and (plus? places) (zero? (mod digits 10)))
      (made (base:/ digits 10) (base:- places 1))
      (%decimal :digits digits :places places)))

(fn parsed (given)
  (let ((text (trim given))
        (negative (starts-with? text "-"))
        (parts (split (if negative (slice text :from 1) text) :separator ".")))
    (if (and (base:<= (length parts) 2) (every? 'digit? parts))
        (let ((digits (number (join parts))))
          (made (if negative (base:- digits) digits)
                (if (= (length parts) 2) (length (nth parts 1)) 0)))
        (refuse "not a decimal" given :value))))

(fn decimal-of (value)
  (if (type? value 'decimal)
      value
      (int? value)
      (%decimal :digits value :places 0)
      (refuse "not of type :int or decimal" value :type)))

(fn decimal (value)
  (if (string? value)
      (parsed value)
      (or (int? value) (type? value 'decimal))
      (decimal-of value)
      (refuse "not of type :int, :string or decimal" value :type)))

(fn scaled (x places)
  (base:* (get x :digits) (pow 10 (base:- places (get x :places)))))

(fn sum (left right)
  (let ((places (max (get left :places) (get right :places))))
    (made (base:+ (scaled left places) (scaled right places)) places)))

(fn negated (x)
  (%decimal :digits (base:- (get x :digits)) :places (get x :places)))

(fn + (values...)
  (reduce (fn (total value) (sum total (decimal-of value))) values (%decimal :digits 0 :places 0)))

(fn - (value more...)
  (let ((start (decimal-of value)))
    (if (empty? more)
        (negated start)
        (reduce (fn (total other) (sum total (negated (decimal-of other)))) more start))))

(fn * (values...)
  (reduce (fn (product value)
            (let ((other (decimal-of value)))
              (made (base:* (get product :digits) (get other :digits))
                    (base:+ (get product :places) (get other :places)))))
          values
          (%decimal :digits 1 :places 0)))

(fn counted (places)
  (if (not (int? places))
      (refuse "not of type :int" places :type)
      (minus? places)
      (refuse "below 0" places :value)
      places))

(fn rounding-of (rounding)
  (if (has? '(:half-even :half-up :down :floor :ceiling) rounding)
      rounding
      (refuse "not a rounding" rounding :value)))

(fn rounded (n d rounding)
  (let ((q (div n d))
        (r (mod n d)))
    (case rounding
      (:floor q)
      (:ceiling (if (zero? r) q (base:+ q 1)))
      (:down (if (or (zero? r) (not (minus? n))) q (base:+ q 1)))
      ((:half-even :half-up)
       (let ((twice (base:* 2 r)))
         (if (base:< twice d)
             q
             (base:> twice d)
             (base:+ q 1)
             (= rounding :half-up)
             (if (minus? n) q (base:+ q 1))
             (even? q)
             q
             (base:+ q 1)))))))

(fn round (value :places 0 :rounding :half-even)
  (let ((x (decimal-of value))
        (wanted (counted places))
        (how (rounding-of rounding)))
    (if (base:<= (get x :places) wanted)
        x
        (made (rounded (get x :digits) (pow 10 (base:- (get x :places) wanted)) how) wanted))))

(fn factors (d twos fives)
  (if (zero? (mod d 2))
      (factors (base:/ d 2) (base:+ twos 1) fives)
      (zero? (mod d 5))
      (factors (base:/ d 5) twos (base:+ fives 1))
      (list d twos fives)))

(fn exact (n d a b)
  (let ((common (gcd n d))
        (top (base:/ n common))
        (bottom (base:/ d common))
        ((left twos fives) (factors bottom 0 0)))
    (if (= left 1)
        (let ((places (max twos fives)))
          (made (base:/ (base:* top (pow 10 places)) bottom) places))
        (error (base:string "no exact quotient: " (string a) " / " (string b)) :kind :arithmetic))))

(fn / (dividend divisor :places false :rounding :half-even)
  (let ((a (decimal-of dividend))
        (b (decimal-of divisor))
        (wanted (if (false? places) false (counted places)))
        (how (rounding-of rounding)))
    (if (zero? (get b :digits))
        (error "division by zero" :kind :arithmetic)
        (let ((n (base:* (get a :digits) (pow 10 (get b :places))))
              (d (base:* (get b :digits) (pow 10 (get a :places))))
              (top (if (minus? d) (base:- n) n))
              (bottom (abs d)))
          (if (false? wanted)
              (exact top bottom a b)
              (made (rounded (base:* top (pow 10 wanted)) bottom how) wanted))))))

(fn order (left right)
  (let ((places (max (get left :places) (get right :places))))
    (base:- (scaled left places) (scaled right places))))

(fn compared (test values)
  (let ((all (map (fn (value) (decimal-of value)) values)))
    (every? (fn ((left right)) (call test (order left right) 0)) (zip all (rest all)))))

(fn < (value more...)
  (compared 'base:< (cons value more)))

(fn <= (value more...)
  (compared 'base:<= (cons value more)))

(fn > (value more...)
  (compared 'base:> (cons value more)))

(fn >= (value more...)
  (compared 'base:>= (cons value more)))

(fn string (value :places 0)
  (let ((x (decimal-of value))
        (shown (max (get x :places) (counted places)))
        (text (pad (abs (scaled x shown)) :start (base:+ shown 1) :with "0"))
        (point (base:- (length text) shown)))
    (base:string (if (minus? (get x :digits)) "-" "")
                 (slice text :from 0 :to point)
                 (if (zero? shown) "" (base:string "." (slice text :from point))))))

(fn float64 (value)
  (let ((x (decimal-of value))
        (read (number (string x))))
    (flet ((out-of-range ()
             (error (base:string "float out of range: " (string x)) :kind :arithmetic)))
      (if (false? read)
          (out-of-range)
          (try (base:float64 read) (fn (_ _) (out-of-range)))))))

(fn int (value)
  (let ((x (decimal-of value)))
    (base:/ (get x :digits) (pow 10 (get x :places)))))
