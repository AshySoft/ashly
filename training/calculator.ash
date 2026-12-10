(fn found (name scope)
  (if (empty? scope)
      (error (string "unbound " name))
      (= (first (first scope)) name)
      (nth (first scope) 1)
      (found name (rest scope))))

(fn applied (operator left right)
  (case operator
    (+ (+ left right))
    (- (- left right))
    (* (* left right))
    (< (if (< left right) 1 0))))

(fn value (form scope)
  (typecase form
    (:number form)
    (:symbol (found form scope))
    (:list (case (first form)
             (if (if (= 0 (value (nth form 1) scope))
                     (value (nth form 3) scope)
                     (value (nth form 2) scope)))
             (let (let
                   (((_ (name made) body) form))
                   (value body (cons (list name (value made scope)) scope))))
             ((+ - * <)
              (applied (first form) (value (nth form 1) scope) (value (nth form 2) scope)))))))

(const program '(let (a (+ x 3)) (let (b (* a a)) (if (< a b) (- b (* 2 a)) (+ a b)))))

(let ((total 0))
  (for (i 12_000) (inc total :by (value program (list (list 'x i)))))
  (list total (try (value '(+ y 1) ()) (fn (e kind) (get e :message)))))
