(const value-operands
       {:constant 0
        :argument 0
        :rest-arguments 0
        :argument-keywords 0
        :element 1
        :elements 1
        :element-keywords 1
        :match 1
        :match-table 1
        :entry 1
        :check-keywords 1
        :passed? 1
        :passed 1
        :whole 1
        :fill 2
        :check 1
        :check-result 1
        :captured 0
        :own-group 0
        :make-cell 1
        :get-cell 1
        :set-cell 2
        :get-slot 0
        :set-slot 1
        :closure false
        :group false
        :member 1
        :call false
        :make false
        :build false
        :markers 1
        :record false
        :missing 0
        :path 2
        :define-fn 1
        :define-macro 1
        :define-method 1
        :define-const 1
        :defer 1
        :enter-region 0
        :leave-region 0
        :uncatch 0
        :unstick 0
        :reach 0
        :stick 1
        :tag 0
        :thrown 0
        :caught 0
        :walk 1
        :next 1
        :item 1})

(const exit-shapes
       {:jump '(0 1)
        :branch '(1 2)
        :switch '(1 false)
        :return '(1 0)
        :throw '(2 0)
        :try '(1 2)
        :catch '(1 2)})

(fn broken (rule detail)
  (error (string rule ": " detail)))

(fn check-ssa (function)
  (let ((blocks (collect (get function :blocks))))
    (check-edges blocks)
    (check-reached blocks)
    (check-ops function blocks)
    (let ((defined (check-once blocks)))
      (check-phis blocks)
      (check-uses blocks defined (dominators blocks)))
    (check-tails blocks)
    (for (block blocks)
      (for (instruction (get block :instructions))
        (for (nested (nested-functions instruction))
          (check-ssa nested))))
    true))

(fn nested-functions (instruction)
  (let ((op (get instruction :op)))
    (if (= op :closure) (list (get instruction :data)) (= op :group) (get instruction :data) ())))

(fn check-edges (blocks)
  (for ((index block) (zip (collect (length blocks)) blocks))
    (if (= (get block :number) index)
        ()
        (broken "edges" (format "block %d is numbered %s" index (get block :number))))
    (for (successor (get block :successors))
      (if (and (int? successor) (< -1 successor (length blocks)))
          ()
          (broken "edges" (format "b%d goes to %s" index successor)))))
  (for (block blocks)
    (let ((number (get block :number))
          (named (chain (map (fn (other)
                               (map (always (get other :number))
                                    (filter (is number) (get other :successors))))
                             blocks))))
      (if (= (sort named) (sort (get block :predecessors)))
          ()
          (broken "edges"
                  (format "b%d lists %s, entered from %s"
                          number
                          (get block :predecessors)
                          named))))))

(fn check-reached (blocks)
  (if (empty? (get (first blocks) :predecessors))
      ()
      (broken "reached" "the entry has a predecessor"))
  (let ((seen #{0})
        (waiting '(0)))
    (until (empty? waiting)
      (let ((block (get (nth blocks (first waiting)) :successors)))
        (set waiting (rest waiting))
        (for (successor block)
          (if (has? seen successor)
              ()
              (set seen (append seen successor)
                   waiting (cons successor waiting))))))
    (for (block blocks)
      (if (has? seen (get block :number))
          ()
          (broken "reached" (format "b%d is not reached" (get block :number)))))))

(fn check-ops (function blocks)
  (for (block blocks)
    (for (phi (get block :phis))
      (if (= (get phi :op) :phi) () (broken "ops" (format "%s among the phis" (get phi :op)))))
    (for (instruction (get block :instructions))
      (let ((op (get instruction :op))
            (operands (length (get instruction :operands)))
            (data (get instruction :data)))
        (if (not (has-key? value-operands op))
            (broken "ops" (format "%s is no instruction" op))
            (let ((wanted (if (= op :closure)
                              (length (get data :captures))
                              (and (= op :captured) (>= data (length (get function :captures))))
                              (broken "ops"
                                      (format "capture %d of %d"
                                              data
                                              (length (get function :captures))))
                              (get value-operands op))))
              (if (or (= wanted false) (= wanted operands))
                  ()
                  (broken "ops" (format "%s takes %d operands, given %d" op wanted operands)))))))
    (let ((exit (get block :exit))
          (op (get exit :op)))
      (if (not (has-key? exit-shapes op))
          (broken "ops" (format "%s ends no block" op))
          (let (((operands successors) (get exit-shapes op))
                (successors (if successors successors (length (get exit :data)))))
            (if (and (= operands (length (get exit :operands)))
                     (= successors (length (get block :successors))))
                ()
                (broken "ops"
                        (format "%s in b%d has the wrong operands or successors"
                                op
                                (get block :number)))))))))

(fn check-once (blocks)
  (let ((defined {}))
    (for (block blocks)
      (for (phi (get block :phis))
        (set defined (defined-once defined (get phi :number) (list (get block :number) -1))))
      (for ((place instruction)
            (zip (collect (length (get block :instructions))) (get block :instructions)))
        (set defined (defined-once defined
                                   (get instruction :number)
                                   (list (get block :number) place))))
      (if (= (get block :exit :number) false)
          ()
          (broken "assigned once" "an exit assigns a value")))
    defined))

(fn defined-once (defined number place)
  (if (not (int? number))
      (broken "assigned once" (format "%s is no value" number))
      (has-key? defined number)
      (broken "assigned once" (format "v%d is assigned twice" number))
      (put defined number place)))

(fn check-phis (blocks)
  (for (block blocks)
    (for (phi (get block :phis))
      (let ((operands (get phi :operands))
            (number (get phi :number)))
        (if (= (length operands) (length (get block :predecessors)))
            ()
            (broken "phi operands"
                    (format "v%d has %d operands for %d predecessors"
                            number
                            (length operands)
                            (length (get block :predecessors)))))
        (if (< (length (distinct (remove (is number) operands))) 2)
            (broken "trivial phi" (format "v%d is %s" number operands))
            ())))))

(fn dominators (blocks)
  (let ((all (collect (map (fn (block) (get block :number)) blocks) :as #{}))
        (dominated (cons #{0} (map (always all) (rest blocks))))
        (changed true))
    (while changed
      (set changed false)
      (for (block (rest blocks))
        (let ((number (get block :number))
              (above (map (fn (predecessor) (nth dominated predecessor)) (get block :predecessors)))
              (now (append (if (empty? above) #{} (intersection (first above) (rest above)...))
                           number)))
          (if (= now (nth dominated number))
              ()
              (set dominated (put-nth dominated number now)
                   changed true)))))
    dominated))

(fn check-uses (blocks defined dominated)
  (for (block blocks)
    (let ((number (get block :number))
          (instructions (get block :instructions)))
      (for (phi (get block :phis))
        (for ((operand predecessor) (zip (get phi :operands) (get block :predecessors)))
          (reaches defined dominated operand predecessor false)))
      (for ((place instruction) (zip (collect (length instructions)) instructions))
        (for (operand (get instruction :operands))
          (reaches defined dominated operand number place)))
      (for (operand (get block :exit :operands))
        (reaches defined dominated operand number (length instructions))))))

(fn reaches (defined dominated operand block place)
  (if (not (has-key? defined operand))
      (broken "defined" (format "v%s is used in b%d and assigned nowhere" operand block))
      (let (((home at) (get defined operand)))
        (if (if (= home block) (or (= place false) (< at place)) (has? (nth dominated block) home))
            ()
            (broken "dominates"
                    (format "v%d is used in b%d where its assignment in b%d does not reach"
                            operand
                            block
                            home))))))

(fn check-tails (blocks)
  (for (block blocks)
    (let ((instructions (get block :instructions)))
      (for ((place instruction) (zip (collect (length instructions)) instructions))
        (if (and (has? '(:call :make) (get instruction :op)) (get instruction :data :tail))
            (if (and (= place (- (length instructions) 1))
                     (= (get block :exit :op) :return)
                     (= (get block :exit :operands) (list (get instruction :number))))
                ()
                (broken "tail call" (format "v%d is no tail call" (get instruction :number))))
            ())))))

(fn ssa-text (function)
  (join (map 'block-text (get function :blocks)) :separator "\n"))

(fn block-text (block)
  (let ((predecessors (get block :predecessors))
        (exit (get block :exit))
        (parts (append (map 'instruction-text (get block :phis))
                       (map 'instruction-text (get block :instructions))...
                       (join (cons (string (get exit :op))
                                   (append (map 'value-text (get exit :operands))
                                           (map 'block-label (get block :successors))...))
                             :separator " "))))
    (string (block-label (get block :number))
            (if (empty? predecessors)
                ""
                (string " (" (join (map 'block-label predecessors) :separator " ") ")"))
            ": "
            (join parts :separator "; "))))

(fn instruction-text (instruction)
  (let ((op (get instruction :op))
        (data (get instruction :data)))
    (join (append (if (get instruction :number)
                      (list (value-text (get instruction :number)) "=")
                      ())
                  (string op)
                  (map 'value-text (get instruction :operands))...
                  (if (has? '(:constant :argument :element :captured :member :entry :passed?
                                        :passed)
                            op)
                      (list (format "%s" data))
                      (= op :call)
                      (cons (if (has-key? (get data :callee) :name)
                                (format "%s" (get data :callee :name))
                                "local")
                            (if (get data :tail) '("tail") ()))
                      (has? '(:get-slot :set-slot) op)
                      (list (format "%s" (get data :name)))
                      (= op :check)
                      (list (format "%s" (get data :local :name)))
                      ())...)
          :separator " ")))

(fn value-text (number)
  (string "v" number))

(fn block-label (number)
  (string "b" number))

(fn nested (function index)
  (nth (chain (map 'nested-functions
                   (chain (map (fn (block) (get block :instructions)) (get function :blocks)))))
       index))
